//! A directory (or archive folder) as shown in a panel: loaded once, then
//! sorted, filtered and selected in memory. Front ends read single rows on
//! demand, so a panel over a million files stays cheap to draw.

use crate::archive;
use crate::criteria::{Criteria, Subject};
use crate::error::{At, Result};
use crate::ops::{mtime_secs, unix_secs};
use crate::{disguise, found, platform};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const DIR: u32 = 1;
pub const SYMLINK: u32 = 2;
pub const HIDDEN: u32 = 4;
pub const READ_ONLY: u32 = 8;
pub const PARENT: u32 = 16;
pub const BROKEN: u32 = 32;
pub const ENCRYPTED: u32 = 64;
pub const SIZE_KNOWN: u32 = 128;
pub const EXECUTABLE: u32 = 256;
/// The name was made to mislead; see [`crate::disguise`].
pub const DISGUISED: u32 = 512;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub packed: u64,
    pub mtime: i64,
    pub btime: i64,
    pub mode: u32,
    pub flags: u32,
    /// Where the file's own name begins; not at 0 only for found files.
    #[serde(skip)]
    pub base: usize,
}
impl Entry {
    /// Without the folder that found files have before it.
    pub fn own_name(&self) -> &str {
        &self.name[self.base..]
    }
    pub fn is(&self, f: u32) -> bool {
        self.flags & f != 0
    }
    pub fn subject(&self) -> Subject<'_> {
        Subject {
            name: self.own_name(),
            is_dir: self.is(DIR),
            size: self.size,
            mtime: self.mtime,
            hidden: self.is(HIDDEN),
            read_only: self.is(READ_ONLY),
            symlink: self.is(SYMLINK),
        }
    }
    fn ext(&self) -> &str {
        let name = self.own_name();
        match name.rfind('.') {
            Some(i) if i > 0 && !self.is(DIR) => &name[i + 1..],
            _ => "",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Name,
    Ext,
    Size,
    Modified,
    Created,
    Mode,
    Unsorted,
}

/// Where a panel is: a real folder, or a folder inside an archive.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    /// The folder, or the archive file when `inner` is set.
    pub path: PathBuf,
    /// Path within the archive, `""` for its root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<String>,
    /// Search results: a list of [`crate::found`] with files below `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<u64>,
}
impl Location {
    /// What to remember for the next start: lists of found files end with the program.
    pub fn lasting(&self) -> Self {
        Self { found: None, ..self.clone() }
    }
}

pub struct Listing {
    pub location: Location,
    entries: Vec<Entry>,
    view: Vec<u32>,
    selected: Vec<bool>,
    show_hidden: bool,
    filter: Criteria,
    sort: SortKey,
    descending: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Stats {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub selected_files: u64,
    pub selected_dirs: u64,
    pub selected_bytes: u64,
    pub hidden_by_filter: u64,
}

/// Choosing the drive that the other panel is on leads to the other panel's
/// folder, unless this panel is already there. `None`: to the drive itself.
pub fn beside(drive: &Path, drives: &[PathBuf], here: &Location, other: &Location) -> Option<PathBuf> {
    // An archive is a file, and its folder is meant.
    let at = |l: &Location| if l.inner.is_some() { l.path.parent().unwrap_or(&l.path).to_path_buf() } else { l.path.clone() };
    let to = at(other);
    let its = drives.iter().filter(|d| to.starts_with(d)).max_by_key(|d| d.components().count())?;
    (its == drive && !crate::remote::is_remote(&to) && (at(here) != to || here.inner.is_some() || here.found.is_some())).then_some(to)
}

/// Case-insensitive, with runs of digits compared as numbers: `img2` < `img10`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < x.len() && j < y.len() {
        if x[i].is_ascii_digit() && y[j].is_ascii_digit() {
            let run = |s: &[u8], mut k: usize| {
                while k < s.len() && s[k] == b'0' {
                    k += 1;
                }
                let start = k;
                while k < s.len() && s[k].is_ascii_digit() {
                    k += 1;
                }
                (start, k)
            };
            let ((s, e), (t, f)) = (run(x, i), run(y, j));
            let o = (e - s).cmp(&(f - t)).then_with(|| x[s..e].cmp(&y[t..f]));
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (e, f);
        } else if x[i].is_ascii() && y[j].is_ascii() {
            let o = x[i].to_ascii_lowercase().cmp(&y[j].to_ascii_lowercase());
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (i + 1, j + 1);
        } else {
            // Both indices sit on character boundaries here.
            let (c, d) = (a[i..].chars().next().unwrap(), b[j..].chars().next().unwrap());
            let o = c.to_lowercase().cmp(d.to_lowercase());
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (i + c.len_utf8(), j + d.len_utf8());
        }
    }
    (x.len() - i).cmp(&(y.len() - j)).then_with(|| a.cmp(b))
}

fn read_entry(e: &fs::DirEntry) -> Entry {
    let name = e.file_name().to_string_lossy().into_owned();
    let Ok(m) = e.metadata() else {
        return Entry { name, flags: BROKEN, ..Entry::default() };
    };
    entry_from(name, &m, || fs::metadata(e.path()).ok())
}
pub fn entry_from(name: String, m: &fs::Metadata, follow: impl FnOnce() -> Option<fs::Metadata>) -> Entry {
    let mut flags = 0;
    let mut size = m.len();
    let mode = platform::mode(m);
    let mut dir = m.is_dir();
    if m.file_type().is_symlink() {
        flags |= SYMLINK;
        match follow() {
            Some(t) => (dir, size) = (t.is_dir(), t.len()),
            None => flags |= BROKEN,
        }
    }
    if dir {
        (flags, size) = (flags | DIR, 0);
    } else {
        flags |= SIZE_KNOWN;
        if cfg!(unix) && mode & 0o111 != 0 {
            flags |= EXECUTABLE;
        }
    }
    if disguise::suspicious(&name) {
        flags |= DISGUISED;
    }
    if platform::is_hidden(&name, m) {
        flags |= HIDDEN;
    }
    if mode & 0o222 == 0 {
        flags |= READ_ONLY;
    }
    Entry { name, size, packed: 0, mtime: mtime_secs(m), btime: m.created().map(unix_secs).unwrap_or(0), mode, flags, base: 0 }
}

pub(crate) fn read_dir(path: &Path) -> Result<Vec<Entry>> {
    let list: Vec<_> = fs::read_dir(path).at(path)?.collect::<std::io::Result<_>>().at(path)?;
    Ok(on_all_cores(&list, read_entry))
}
/// Those that still exist.
fn read_found(root: &Path, names: &[String]) -> Vec<Entry> {
    let read = |n: &String| {
        let (path, base) = (root.join(n), found::base(n));
        let m = fs::symlink_metadata(&path).ok()?;
        let e = entry_from(n[base..].into(), &m, || fs::metadata(&path).ok());
        Some(Entry { name: n.clone(), base, ..e })
    };
    on_all_cores(names, read).into_iter().flatten().collect()
}
/// Reading attributes dominates in large folders and parallelises well.
fn on_all_cores<T: Sync, R: Send>(list: &[T], read: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    if list.len() < 2_000 {
        return list.iter().map(read).collect();
    }
    let mut out = Vec::with_capacity(list.len());
    let read = &read;
    std::thread::scope(|s| {
        let parts: Vec<_> = list
            .chunks(list.len().div_ceil(threads))
            .map(|c| s.spawn(move || c.iter().map(read).collect::<Vec<_>>()))
            .collect();
        for p in parts {
            out.extend(p.join().unwrap());
        }
    });
    out
}

impl Listing {
    pub fn open(location: Location, password: Option<&str>) -> Result<Self> {
        let entries = Self::load(&location, password)?;
        let n = entries.len();
        let mut l = Self {
            location,
            entries,
            view: vec![],
            selected: vec![false; n],
            show_hidden: false,
            filter: Criteria::default(),
            sort: SortKey::Name,
            descending: false,
        };
        l.rebuild()?;
        Ok(l)
    }
    fn load(loc: &Location, password: Option<&str>) -> Result<Vec<Entry>> {
        let mut entries = match &loc.inner {
            Some(inner) => archive::list_dir(&loc.path, inner, password)?,
            None if crate::remote::is_remote(&loc.path) => crate::remote::list(&loc.path)?,
            None if loc.found.is_some() => read_found(&loc.path, &found::names(loc.found.unwrap_or_default())?),
            None => match read_dir(&loc.path) {
                // Allowed by the person for as long as this lasts
                #[cfg(unix)]
                Err(e) if e.admin && crate::admin::active() => crate::admin::list(&loc.path)?,
                r => r?,
            },
        };
        if loc.inner.is_some() || loc.found.is_some() || loc.path.parent().is_some_and(|p| !p.as_os_str().is_empty()) {
            entries.insert(0, Entry { name: "..".into(), flags: DIR | PARENT, ..Entry::default() });
        }
        Ok(entries)
    }

    /// Re-read from disk, keeping the selection and known folder sizes.
    pub fn reload(&mut self, password: Option<&str>) -> Result<()> {
        let entries = Self::load(&self.location, password)?;
        let sel: HashSet<&str> = self.selected_entries().map(|e| e.name.as_str()).collect();
        let sizes: HashMap<&str, u64> = self
            .entries
            .iter()
            .filter(|e| e.is(DIR) && e.is(SIZE_KNOWN))
            .map(|e| (e.name.as_str(), e.size))
            .collect();
        let mut entries = entries;
        let selected = entries
            .iter_mut()
            .map(|e| {
                if let (true, Some(s)) = (e.is(DIR), sizes.get(e.name.as_str())) {
                    e.size = *s;
                    e.flags |= SIZE_KNOWN;
                }
                sel.contains(e.name.as_str())
            })
            .collect();
        (self.entries, self.selected) = (entries, selected);
        self.rebuild()
    }

    fn rebuild(&mut self) -> Result<()> {
        let m = self.filter.matcher()?;
        let mut v: Vec<u32> = (0..self.entries.len() as u32)
            .filter(|&i| {
                let e = &self.entries[i as usize];
                e.is(PARENT) || ((self.show_hidden || self.location.found.is_some() || !e.is(HIDDEN)) && (e.is(DIR) || m.matches(&e.subject())))
            })
            .collect();
        let (es, key, desc) = (&self.entries, self.sort, self.descending);
        v.sort_unstable_by(|&a, &b| {
            let (x, y) = (&es[a as usize], &es[b as usize]);
            let group = |e: &Entry| (!e.is(PARENT), !e.is(DIR));
            group(x).cmp(&group(y)).then_with(|| {
                let o = match key {
                    SortKey::Name => Ordering::Equal,
                    SortKey::Ext => natural_cmp(x.ext(), y.ext()),
                    SortKey::Size => x.size.cmp(&y.size),
                    SortKey::Modified => x.mtime.cmp(&y.mtime),
                    SortKey::Created => x.btime.cmp(&y.btime),
                    SortKey::Mode => x.mode.cmp(&y.mode),
                    SortKey::Unsorted => a.cmp(&b),
                };
                let o = o.then_with(|| natural_cmp(x.own_name(), y.own_name())).then_with(|| natural_cmp(&x.name, &y.name));
                if desc { o.reverse() } else { o }
            })
        });
        // An item that disappears from view must not stay selected: the user
        // could no longer see what an operation is about to touch.
        let mut visible = vec![false; self.entries.len()];
        v.iter().for_each(|&i| visible[i as usize] = true);
        self.selected.iter_mut().zip(&visible).for_each(|(s, v)| *s &= v);
        self.view = v;
        Ok(())
    }

    pub fn set_sort(&mut self, key: SortKey, descending: bool) -> Result<()> {
        (self.sort, self.descending) = (key, descending);
        self.rebuild()
    }
    pub fn set_filter(&mut self, filter: Criteria, show_hidden: bool) -> Result<()> {
        filter.matcher()?;
        (self.filter, self.show_hidden) = (filter, show_hidden);
        self.rebuild()
    }

    pub fn len(&self) -> usize {
        self.view.len()
    }
    pub fn is_empty(&self) -> bool {
        self.view.is_empty()
    }
    pub fn row(&self, row: usize) -> Option<(&Entry, bool)> {
        let i = *self.view.get(row)? as usize;
        Some((&self.entries[i], self.selected[i]))
    }
    pub fn find(&self, name: &str) -> Option<usize> {
        self.view.iter().position(|&i| self.entries[i as usize].name == name)
    }
    /// Next row whose name starts with `prefix`, wrapping around from `from`.
    pub fn find_prefix(&self, prefix: &str, from: usize) -> Option<usize> {
        let p = prefix.to_lowercase();
        let n = self.view.len();
        (0..n).map(|k| (from + k) % n).find(|&r| self.entries[self.view[r] as usize].own_name().to_lowercase().starts_with(&p))
    }

    pub fn select_row(&mut self, row: usize, on: bool) {
        if let Some(&i) = self.view.get(row) {
            self.selected[i as usize] = on && !self.entries[i as usize].is(PARENT);
        }
    }
    pub fn select_all(&mut self, on: bool) {
        (0..self.view.len()).for_each(|r| self.select_row(r, on));
    }
    pub fn invert(&mut self) {
        for r in 0..self.view.len() {
            let on = !self.selected[self.view[r] as usize];
            self.select_row(r, on);
        }
    }
    pub fn select_matching(&mut self, c: &Criteria, on: bool) -> Result<()> {
        let m = c.matcher()?;
        for r in 0..self.view.len() {
            if m.matches(&self.entries[self.view[r] as usize].subject()) {
                self.select_row(r, on);
            }
        }
        Ok(())
    }
    pub fn select_names(&mut self, names: &HashSet<String>) {
        for r in 0..self.view.len() {
            if names.contains(&self.entries[self.view[r] as usize].name) {
                self.select_row(r, true);
            }
        }
    }
    fn selected_entries(&self) -> impl Iterator<Item = &Entry> {
        self.view.iter().map(|&i| i as usize).filter(|&i| self.selected[i]).map(|i| &self.entries[i])
    }
    pub fn selected_names(&self) -> Vec<&str> {
        self.selected_entries().map(|e| e.name.as_str()).collect()
    }
    pub fn set_dir_size(&mut self, name: &str, size: u64) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.name == name && e.is(DIR)) {
            (e.size, e.flags) = (size, e.flags | SIZE_KNOWN);
        }
    }
    pub fn stats(&self) -> Stats {
        let mut s = Stats { hidden_by_filter: (self.entries.len() - self.view.len()) as u64, ..Stats::default() };
        for &i in &self.view {
            let (e, sel) = (&self.entries[i as usize], self.selected[i as usize]);
            if e.is(PARENT) {
                continue;
            }
            if e.is(DIR) { s.dirs += 1 } else { s.files += 1 }
            s.bytes += e.size;
            if sel {
                if e.is(DIR) { s.selected_dirs += 1 } else { s.selected_files += 1 }
                s.selected_bytes += e.size;
            }
        }
        s
    }
}
