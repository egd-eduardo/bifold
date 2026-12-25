//! Compare two folders and carry out exactly the changes the user approved.

use crate::error::{At, Error, Kind, Result};
use crate::job::JobCtl;
use crate::history;
use crate::ops::{self, Conflict, Options, Report, mtime_secs};
use crate::platform;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CompareOptions {
    pub recursive: bool,
    /// Compare bytes instead of trusting size and time.
    pub content: bool,
    /// FAT stores times in steps of two seconds.
    pub tolerance_secs: i64,
    pub include_hidden: bool,
    pub ignore_time: bool,
}
impl Default for CompareOptions {
    fn default() -> Self {
        Self { recursive: true, content: false, tolerance_secs: 2, include_hidden: false, ignore_time: false }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Side {
    pub size: u64,
    pub mtime: i64,
    pub is_dir: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Same,
    LeftNewer,
    RightNewer,
    /// Differs, but the times give no direction.
    Different,
    LeftOnly,
    RightOnly,
    /// A file on one side and a folder on the other.
    TypeMismatch,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pair {
    pub rel: String,
    pub left: Option<Side>,
    pub right: Option<Side>,
    pub state: State,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    None,
    CopyRight,
    CopyLeft,
    DeleteLeft,
    DeleteRight,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Newer and missing files go both ways; nothing is deleted.
    Both,
    /// Make the right side identical to the left.
    MirrorRight,
    MirrorLeft,
    /// Bring the right side up to date without deleting.
    UpdateRight,
    UpdateLeft,
}
#[derive(Debug, Clone, Deserialize)]
pub struct Step {
    pub pair: Pair,
    pub change: Change,
}

fn side(m: &fs::Metadata) -> Side {
    Side { size: if m.is_dir() { 0 } else { m.len() }, mtime: mtime_secs(m), is_dir: m.is_dir() }
}
fn children(dir: &Path, o: &CompareOptions) -> Result<BTreeMap<String, Side>> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).at(dir)? {
        let e = e.at(dir)?;
        let m = e.metadata().at(e.path())?;
        let name = e.file_name().to_string_lossy().into_owned();
        if (o.include_hidden || !platform::is_hidden(&name, &m)) && name != ".DS_Store" && (m.is_file() || m.is_dir()) {
            out.insert(name, side(&m));
        }
    }
    Ok(out)
}

pub fn compare_dirs(ctl: &JobCtl, left: &Path, right: &Path, o: &CompareOptions) -> Result<Vec<Pair>> {
    ctl.phase("Comparing");
    if platform::same_file(left, right) {
        return Err(Error::invalid("Both panels show the same folder"));
    }
    let mut out = vec![];
    level(ctl, left, right, "", o, &mut out)?;
    ctl.flush();
    Ok(out)
}
fn level(ctl: &JobCtl, l: &Path, r: &Path, rel: &str, o: &CompareOptions, out: &mut Vec<Pair>) -> Result<()> {
    ctl.checkpoint()?;
    ctl.current(rel);
    let (a, mut b) = (children(&l.join(rel), o)?, children(&r.join(rel), o)?);
    let mut names: Vec<(String, Option<Side>, Option<Side>)> = a.into_iter().map(|(n, s)| {
        let other = b.remove(&n);
        (n, Some(s), other)
    }).collect();
    names.extend(b.into_iter().map(|(n, s)| (n, None, Some(s))));
    names.sort_by(|x, y| crate::listing::natural_cmp(&x.0, &y.0));
    for (n, a, b) in names {
        let rel = if rel.is_empty() { n } else { format!("{rel}/{n}") };
        ctl.tick(1, 0);
        let state = match (a, b) {
            (Some(_), None) => State::LeftOnly,
            (None, Some(_)) => State::RightOnly,
            (Some(a), Some(b)) if a.is_dir != b.is_dir => State::TypeMismatch,
            (Some(a), Some(_)) if a.is_dir => {
                if o.recursive {
                    level(ctl, l, r, &rel, o, out)?;
                }
                continue;
            }
            (Some(a), Some(b)) => {
                let dt = a.mtime - b.mtime;
                let time_same = o.ignore_time || dt.abs() <= o.tolerance_secs;
                let same = if o.content {
                    a.size == b.size && ops::same_content(ctl, &l.join(&rel), &r.join(&rel))?
                } else {
                    a.size == b.size && time_same
                };
                match () {
                    _ if same => State::Same,
                    _ if dt.abs() <= o.tolerance_secs => State::Different,
                    _ if dt > 0 => State::LeftNewer,
                    _ => State::RightNewer,
                }
            }
            (None, None) => continue,
        };
        out.push(Pair { rel, left: a, right: b, state });
    }
    Ok(())
}

pub fn propose(state: State, d: Direction) -> Change {
    use {Change::*, Direction::*, State::*};
    match (d, state) {
        (_, Same | TypeMismatch) => None,
        (Both, LeftNewer | LeftOnly) => CopyRight,
        (Both, RightNewer | RightOnly) => CopyLeft,
        (Both, Different) => None,
        (MirrorRight, RightOnly) => DeleteRight,
        (MirrorRight, _) => CopyRight,
        (MirrorLeft, LeftOnly) => DeleteLeft,
        (MirrorLeft, _) => CopyLeft,
        (UpdateRight, LeftNewer | LeftOnly) => CopyRight,
        (UpdateLeft, RightNewer | RightOnly) => CopyLeft,
        (UpdateRight | UpdateLeft, _) => None,
    }
}

/// Apply approved steps. Each one is checked against what the preview showed,
/// and skipped with an error if either side has changed since.
pub fn synchronise(ctl: &JobCtl, left: &Path, right: &Path, steps: &[Step], permanent: bool) -> Result<Report> {
    let entry = || {
        let items = steps.iter().filter(|s| s.change != Change::None).count() as u64;
        let mut e = history::describe(history::What::Synchronise, &[], Some(right));
        (e.items, e.from) = (items, left.to_string_lossy().into());
        e
    };
    history::record(ctl, entry, || apply(ctl, left, right, steps, permanent), |r| Some(r))
}
fn apply(ctl: &JobCtl, left: &Path, right: &Path, steps: &[Step], permanent: bool) -> Result<Report> {
    let mut report = Report::default();
    let (mut to_right, mut to_left, mut deletes): (Vec<_>, Vec<_>, Vec<_>) = Default::default();
    for s in steps.iter().filter(|s| s.change != Change::None) {
        ctl.checkpoint()?;
        let rel = Path::new(&s.pair.rel);
        if !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            return Err(Error::new(Kind::Unsafe, "Invalid path in synchronisation plan").at(rel));
        }
        let (l, r) = (left.join(rel), right.join(rel));
        let now = |p: &Path| fs::symlink_metadata(p).ok().map(|m| side(&m));
        // A folder's time changes as its contents do, so only its kind counts.
        let unchanged = |was: Option<Side>, is: Option<Side>| match (was, is) {
            (Some(a), Some(b)) if a.is_dir => b.is_dir,
            (a, b) => a == b,
        };
        if !unchanged(s.pair.left, now(&l)) || !unchanged(s.pair.right, now(&r)) {
            report.errors.push(Error::new(Kind::Unsafe, "Skipped: this item changed after the comparison").at(rel));
            continue;
        }
        match s.change {
            Change::CopyRight => to_right.push((l, r)),
            Change::CopyLeft => to_left.push((r, l)),
            Change::DeleteLeft => deletes.push(l),
            Change::DeleteRight => deletes.push(r),
            Change::None => {}
        }
    }
    let opts = Options { conflict: Conflict::Replace, ..Options::default() };
    let mut merge = |r: Report| {
        report.done += r.done;
        report.skipped += r.skipped;
        report.errors.extend(r.errors);
    };
    to_right.extend::<Vec<(PathBuf, PathBuf)>>(to_left);
    if !to_right.is_empty() {
        merge(ops::transfer_to(ctl, &to_right, &opts, false)?);
    }
    if !deletes.is_empty() {
        merge(ops::delete(ctl, &deletes, permanent, &opts)?);
    }
    Ok(report)
}
