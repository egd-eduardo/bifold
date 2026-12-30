//! Copy, move, delete, rename and attribute changes.
//!
//! Rules that hold everywhere in this file:
//! * A file is written under a temporary name and renamed into place only once
//!   complete, so a crash or cancel never leaves a half-written file under the
//!   real name and never damages the file being replaced.
//! * "Does the target exist?" is decided by the kernel (`rename_noreplace`), not
//!   by an earlier check, so a file that appears in between is not overwritten.
//! * Symbolic links are copied as links and never followed out of the tree.
//! * A move across volumes deletes a source only after its copy is on disk and
//!   the source is confirmed unchanged.

use crate::t;
use crate::admin::{self, Refused, Task};
use crate::error::{At, Error, Kind, Result};
use crate::history::{self, What};
use crate::job::{Action, JobCtl, Question};
use crate::remote::{self, is_remote};
use crate::platform::{self, rename_noreplace, same_file};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const CHUNK: usize = 1 << 20;
/// How many cross-volume moves may share one full drive flush.
const MOVE_BATCH: usize = 256;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Conflict {
    #[default]
    Ask,
    Replace,
    ReplaceOlder,
    KeepBoth,
    Skip,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub conflict: Conflict,
    /// Read the copy back and compare it with the source.
    pub verify: bool,
    /// Skip items that fail instead of asking (for unattended work).
    pub skip_errors: bool,
    /// Leave this out of the history, for example a copy made only to look at it.
    pub private: bool,
    /// What an earlier attempt has done; see [`history::resume`].
    #[serde(skip)]
    pub done: Option<std::sync::Arc<history::Done>>,
    /// Collect what needs an administrator instead of asking about each.
    #[serde(skip)]
    pub collect: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub done: u64,
    pub skipped: u64,
    pub errors: Vec<Error>,
    /// What an administrator could still do; also counted in `errors`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub admin: Vec<Task>,
}
impl Report {
    pub(crate) fn add(&mut self, o: Report) {
        self.done += o.done;
        self.skipped += o.skipped;
        self.errors.extend(o.errors);
        self.admin.extend(o.admin);
    }
}

pub fn mtime_secs(m: &Metadata) -> i64 {
    m.modified().map(unix_secs).unwrap_or(0)
}
pub fn unix_secs(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}
fn lossy(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}
fn file_name(p: &Path) -> Result<OsString> {
    p.file_name().map(OsString::from).ok_or_else(|| Error::invalid("This item cannot be copied or moved").at(p))
}

/// A sibling path nobody else will pick.
pub(crate) fn temp_sibling(target: &Path) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    let name = format!(".bifold-{}-{nanos:x}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
    target.with_file_name(name)
}

/// Removes a temporary file unless it was successfully moved into place.
pub(crate) struct TempGuard(Option<PathBuf>);
impl TempGuard {
    pub(crate) fn new(p: PathBuf) -> Self {
        Self(Some(p))
    }
    pub(crate) fn path(&self) -> &Path {
        self.0.as_deref().unwrap()
    }
    pub(crate) fn persist(&mut self, target: &Path, replace: bool) -> io::Result<()> {
        let p = self.path();
        if replace { fs::rename(p, target)? } else { rename_noreplace(p, target)? }
        self.0 = None;
        Ok(())
    }
}
impl Drop for TempGuard {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

/// `report.pdf` → `report copy.pdf`, `report copy 2.pdf`, …
pub fn free_name(target: &Path, is_dir: bool) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = if is_dir { (name.as_str(), "") } else { split_ext(&name) };
    (1u32..)
        .map(|n| {
            let suffix = if n == 1 { t!(" copy") } else { format!("{} {n}", t!(" copy")) };
            target.with_file_name(format!("{stem}{suffix}{ext}"))
        })
        .find(|p| !exists(p))
        .unwrap()
}
/// Split into stem and extension including its dot; `.tar.gz` stays together.
pub fn split_ext(name: &str) -> (&str, &str) {
    let lower = name.to_ascii_lowercase();
    for e in [".tar.gz", ".tar.bz2", ".tar.xz"] {
        if lower.ends_with(e) && name.len() > e.len() {
            return name.split_at(name.len() - e.len());
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// Reject names that would escape the directory or cannot exist on this system.
pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." {
        return Err(Error::invalid("Enter a valid name"));
    }
    if name.contains(['/', '\0']) || (cfg!(windows) && !windows_safe(name)) {
        return Err(Error::invalid(t!("“{}” contains characters that are not allowed in a name", name)));
    }
    if name.len() > 255 {
        return Err(Error::invalid("The name is too long"));
    }
    Ok(())
}
/// Names Windows would reinterpret: devices, streams, trailing dots and spaces.
pub fn windows_safe(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    !device && !name.ends_with(['.', ' ']) && !name.chars().any(|c| (c as u32) < 32 || "<>:\"/\\|?*".contains(c))
}

/// Count what is below `path` without following links.
pub fn measure(ctl: &JobCtl, path: &Path) -> Result<(u64, u64)> {
    survey(ctl, path).map(|(items, bytes, _)| (items, bytes))
}
/// Items, bytes, and the space those bytes really take up on the drive.
fn survey(ctl: &JobCtl, path: &Path) -> Result<(u64, u64, u64)> {
    if is_remote(path) {
        return remote::measure(ctl, path).map(|(i, b)| (i, b, b));
    }
    let m = fs::symlink_metadata(path).at(path)?;
    if !m.is_dir() {
        return Ok((1, m.len(), platform::space_used(&m)));
    }
    let (mut items, mut bytes, mut used, mut stack) = (1, 0, 0, vec![path.to_path_buf()]);
    while let Some(dir) = stack.pop() {
        ctl.checkpoint()?;
        // Unreadable folders are reported when they are actually processed.
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            items += 1;
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                _ => {
                    if let Ok(m) = e.metadata() {
                        bytes += m.len();
                        used += platform::space_used(&m);
                    }
                }
            }
        }
    }
    Ok((items, bytes, used))
}

enum Decision {
    Replace,
    Skip,
    Rename(PathBuf),
}

struct Moved {
    src: PathBuf,
    meta: Metadata,
    dst: PathBuf,
}

pub(crate) struct Run<'a> {
    ctl: &'a JobCtl,
    opts: Options,
    pub report: Report,
    skip_all_errors: bool,
    pending: Vec<Moved>,
    refused: Vec<Refused>,
    buf: Vec<u8>,
}

impl<'a> Run<'a> {
    pub(crate) fn new(ctl: &'a JobCtl, opts: &Options) -> Self {
        Self { ctl, opts: opts.clone(), report: Report::default(), skip_all_errors: opts.skip_errors, pending: vec![], refused: vec![], buf: vec![] }
    }

    fn decide(&mut self, src: &Path, sm: &Metadata, dst: &Path) -> Result<Decision> {
        let dm = match fs::symlink_metadata(dst) {
            Ok(m) => m,
            // It vanished again; a plain retry through "replace" is harmless.
            Err(_) => return Ok(Decision::Replace),
        };
        let can_replace = !sm.is_dir() && !dm.is_dir();
        let mut policy = self.opts.conflict;
        if policy == Conflict::Ask || (!can_replace && matches!(policy, Conflict::Replace | Conflict::ReplaceOlder)) {
            let a = self.ctl.ask(Question {
                kind: "conflict",
                source: lossy(src),
                target: lossy(dst),
                source_size: sm.len(),
                target_size: dm.len(),
                source_mtime: mtime_secs(sm),
                target_mtime: mtime_secs(&dm),
                message: if can_replace {
                    t!("An item with this name already exists")
                } else {
                    t!("A folder and a file have the same name, so one cannot replace the other")
                },
                can_replace,
            })?;
            policy = match a.action {
                Action::Replace => Conflict::Replace,
                Action::ReplaceOlder => Conflict::ReplaceOlder,
                Action::KeepBoth => Conflict::KeepBoth,
                _ => Conflict::Skip,
            };
            if a.all {
                self.opts.conflict = policy;
            }
        }
        Ok(match policy {
            Conflict::Replace if can_replace => Decision::Replace,
            Conflict::ReplaceOlder if can_replace && mtime_secs(sm) > mtime_secs(&dm) => Decision::Replace,
            Conflict::KeepBoth => Decision::Rename(free_name(dst, sm.is_dir())),
            _ => Decision::Skip,
        })
    }

    /// Run one step, offering retry/skip/cancel if it fails.
    /// `Ok(None)` means the user chose to skip it.
    pub(crate) fn guarded<T>(&mut self, src: &Path, dst: &Path, mut f: impl FnMut(&mut Self) -> Result<T>) -> Result<Option<T>> {
        loop {
            self.ctl.checkpoint()?;
            let e = match f(self) {
                Ok(v) => return Ok(Some(v)),
                Err(e) if e.is_cancelled() => return Err(e),
                Err(e) => e.at(src),
            };
            if e.admin && self.opts.collect {
                self.refused.push(Refused { source: src.into(), target: dst.into(), copied: false });
            } else if !self.skip_all_errors {
                let a = self.ctl.ask(Question {
                    kind: "error",
                    source: lossy(src),
                    target: lossy(dst),
                    source_size: 0,
                    target_size: 0,
                    source_mtime: 0,
                    target_mtime: 0,
                    message: e.message.clone(),
                    can_replace: false,
                })?;
                if a.action == Action::Retry {
                    continue;
                }
                self.skip_all_errors = a.all;
            }
            self.report.errors.push(e);
            return Ok(None);
        }
    }

    /// Returns true when everything below `src` was transferred.
    pub(crate) fn transfer(&mut self, src: &Path, dst: &Path, moving: bool) -> Result<bool> {
        let complete = self.guarded(src, dst, |s| {
            let meta = fs::symlink_metadata(src).at(src)?;
            s.ctl.current(&lossy(src));
            if moving
                && let Some(done) = s.try_rename(src, &meta, dst)? { return Ok(Some(done)) }
            if meta.is_dir() { Ok(None) } else { s.transfer_leaf(src, &meta, dst, moving).map(Some) }
        })?;
        match complete {
            None => Ok(false),
            Some(Some(done)) => Ok(done),
            // Folders run outside `guarded` so that a problem deep inside asks once,
            // for the item concerned, and not again for every parent.
            Some(None) => self.transfer_dir(src, dst, moving),
        }
    }

    /// Fast path for moves within a volume. `None` means "do it the long way".
    fn try_rename(&mut self, src: &Path, meta: &Metadata, dst: &Path) -> Result<Option<bool>> {
        if same_file(src, dst) {
            self.report.skipped += 1;
            return Ok(Some(false));
        }
        match rename_noreplace(src, dst) {
            Ok(()) => {
                self.ctl.moved(src, dst);
                self.report.done += 1;
                self.ctl.tick(1, meta.len());
                Ok(Some(true))
            }
            Err(e) if platform::is_cross_device(&e) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if meta.is_dir() && fs::symlink_metadata(dst).is_ok_and(|d| d.is_dir()) {
                    return Ok(None); // merge folder contents
                }
                // The kernel may report the existing name before the different
                // volume. The copying path settles the conflict in that case.
                if !same_volume(src, dst) {
                    return Ok(None);
                }
                match self.decide(src, meta, dst)? {
                    Decision::Skip => {
                        self.report.skipped += 1;
                        Ok(Some(false))
                    }
                    Decision::Replace => match self.replace(src, dst) {
                        Ok(()) => {
                            self.ctl.moved(src, dst);
                            self.report.done += 1;
                            self.ctl.tick(1, meta.len());
                            Ok(Some(true))
                        }
                        Err(e) if platform::is_cross_device(&e) => Ok(None),
                        Err(e) => Err(Error::from(e).at(dst)),
                    },
                    Decision::Rename(p) => self.try_rename(src, meta, &p),
                }
            }
            Err(e) => Err(Error::from(e).at(src)),
        }
    }

    /// Put `new` in the place of `old`, which the history may keep.
    fn replace(&self, new: &Path, old: &Path) -> io::Result<()> {
        self.ctl.keep(old);
        fs::rename(new, old).inspect_err(|_| self.ctl.not_replaced())
    }

    fn transfer_dir(&mut self, src: &Path, dst: &Path, moving: bool) -> Result<bool> {
        let made = self.guarded(src, dst, |s| s.prepare_dir(src, dst))?;
        let Some(Some((dst, created))) = made else { return Ok(false) };
        let listing = self.guarded(src, &dst, |_| {
            fs::read_dir(src).at(src)?.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>().at(src)
        })?;
        let Some(mut names) = listing else { return Ok(false) };
        names.sort();
        if platform::has_companion_files(src) {
            let all: std::collections::HashSet<OsString> = names.iter().cloned().collect();
            names.retain(|n| n.to_str().and_then(|n| n.strip_prefix("._")).is_none_or(|main| !all.contains(std::ffi::OsStr::new(main))));
        }
        let mut complete = true;
        for n in names {
            complete &= self.transfer(&src.join(&n), &dst.join(&n), moving)?;
        }
        if moving {
            complete &= self.release_sources()?;
        }
        if created {
            // Last, because adding children changes the folder's timestamp and
            // a read-only folder could not have been filled.
            if admin::serving() {
                admin::finish_dir(src, &dst);
            } else if let Ok(m) = fs::symlink_metadata(src) {
                platform::copy_metadata(src, &dst, &m);
            }
        }
        if moving && complete {
            complete = self.guarded(src, &dst, |s| {
                let mode = fs::symlink_metadata(src).map_or(0, |m| platform::mode(&m));
                fs::remove_dir(src).at(src)?;
                s.ctl.emptied(src, mode);
                Ok(())
            })?.is_some();
        }
        self.report.done += 1;
        self.ctl.tick(1, 0);
        Ok(complete)
    }

    /// Make or accept the destination folder. `None` means the user skipped it.
    fn prepare_dir(&mut self, src: &Path, dst: &Path) -> Result<Option<(PathBuf, bool)>> {
        if let (Ok(s), Some(Ok(d))) = (fs::canonicalize(src), dst.parent().map(fs::canonicalize))
            && d.starts_with(&s) {
                return Err(Error::new(Kind::Unsafe, "A folder cannot be placed inside itself").at(src));
            }
        if let Some(p) = self.opts.done.as_ref().and_then(|d| d.folder_of(src)) {
            return Ok(Some((p, true)));
        }
        if same_file(src, dst) {
            let p = free_name(dst, true);
            fs::create_dir(&p).at(&p)?;
            admin::hand_over(&p);
            self.ctl.made_from(&p, Some(src));
            return Ok(Some((p, true)));
        }
        match fs::create_dir(dst) {
            Ok(()) => {
                admin::hand_over(dst);
                self.ctl.made(dst);
                Ok(Some((dst.into(), true)))
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                // Deliberately not following links: merging through one would
                // write somewhere the user never saw.
                if fs::symlink_metadata(dst).at(dst)?.is_dir() {
                    return Ok(Some((dst.into(), self.opts.done.as_ref().is_some_and(|d| d.made(dst)))));
                }
                let sm = fs::symlink_metadata(src).at(src)?;
                match self.decide(src, &sm, dst)? {
                    Decision::Rename(p) => {
                        fs::create_dir(&p).at(&p)?;
                        admin::hand_over(&p);
                        self.ctl.made_from(&p, Some(src));
                        Ok(Some((p, true)))
                    }
                    _ => {
                        self.report.skipped += 1;
                        Ok(None)
                    }
                }
            }
            Err(e) => Err(Error::from(e).at(dst)),
        }
    }

    fn transfer_leaf(&mut self, src: &Path, meta: &Metadata, dst: &Path, moving: bool) -> Result<bool> {
        let ft = meta.file_type();
        if !ft.is_file() && !ft.is_symlink() {
            return Err(Error::new(Kind::Unsupported, "Sockets, pipes and devices cannot be copied").at(src));
        }
        if let Some(at) = self.opts.done.as_ref().and_then(|d| d.copy_of(src, meta, dst)) {
            self.ctl.tick(1, meta.len());
            if moving {
                self.pending.push(Moved { src: src.into(), meta: meta.clone(), dst: at });
            }
            return Ok(true);
        }
        // Settle conflicts first, so nobody waits for a long copy only to skip it.
        let mut target = if same_file(src, dst) { free_name(dst, false) } else { dst.to_path_buf() };
        let mut replace = false;
        if exists(&target) && !self.settle(src, meta, &mut target, &mut replace)? {
            return Ok(false);
        }
        let mut tmp = TempGuard::new(temp_sibling(&target));
        if ft.is_symlink() {
            let to = fs::read_link(src).at(src)?;
            platform::create_symlink(&to, tmp.path()).at(&target)?;
            admin::in_place(tmp.path())?;
            admin::hand_over(tmp.path());
        } else {
            self.copy_data(src, meta, tmp.path(), &target)?;
        }
        loop {
            if replace && exists(&target) {
                self.ctl.keep(&target);
            }
            let Err(e) = tmp.persist(&target, replace) else { break };
            self.ctl.not_replaced();
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(Error::from(e).at(&target));
            }
            // Something appeared under this name while we were copying.
            if !self.settle(src, meta, &mut target, &mut replace)? {
                return Ok(false);
            }
        }
        self.ctl.wrote_from(&target, (target != dst).then_some(src));
        self.report.done += 1;
        self.ctl.tick(1, 0);
        if moving {
            self.pending.push(Moved { src: src.into(), meta: meta.clone(), dst: target });
            if self.pending.len() >= MOVE_BATCH {
                return self.release_sources();
            }
        }
        Ok(true)
    }

    /// Returns false if the item is to be skipped.
    fn settle(&mut self, src: &Path, meta: &Metadata, target: &mut PathBuf, replace: &mut bool) -> Result<bool> {
        match self.decide(src, meta, target)? {
            Decision::Skip => {
                self.report.skipped += 1;
                self.ctl.tick(1, meta.len());
                return Ok(false);
            }
            Decision::Rename(p) => *target = p,
            Decision::Replace => *replace = true,
        }
        Ok(true)
    }

    fn copy_data(&mut self, src: &Path, meta: &Metadata, tmp: &Path, dst: &Path) -> Result<()> {
        if !admin::serving() && platform::try_clone(src, tmp) {
            self.ctl.tick(0, meta.len());
            return Ok(());
        }
        let mut input = if admin::serving() { admin::open_same(src, meta)? } else { File::open(src).at(src)? };
        let mut create = OpenOptions::new();
        create.write(true).create_new(true);
        // Private until the original's permissions are applied at the end.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut create, 0o600);
        let mut out = create.open(tmp).at(dst)?;
        // Before anything is written to it
        admin::in_place(tmp)?;
        self.buf.resize(CHUNK, 0);
        let mut copied = 0u64;
        let sparse = platform::space_used(meta) < meta.len();
        let r = (|| -> Result<()> {
            loop {
                self.ctl.checkpoint()?;
                // Step over parts that take no space, as in virtual machine disks.
                let mut limit = CHUNK as u64;
                if sparse {
                    let part = platform::next_data(&input, copied).at(src)?;
                    let (start, end) = part.unwrap_or((meta.len().max(copied), u64::MAX));
                    if start > copied {
                        input.seek(SeekFrom::Start(start)).at(src)?;
                        out.set_len(start).at(dst)?;
                        out.seek(SeekFrom::Start(start)).at(dst)?;
                        self.ctl.tick(0, start - copied);
                        copied = start;
                    }
                    limit = limit.min(end - start);
                }
                let n = match input.read(&mut self.buf[..limit as usize]) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(Error::from(e).at(src)),
                };
                out.write_all(&self.buf[..n]).at(dst)?;
                copied += n as u64;
                self.ctl.tick(0, n as u64);
            }
            platform::sync_file(&out, false).at(dst)?;
            if copied != fs::symlink_metadata(tmp).at(dst)?.len() {
                return Err(Error::new(Kind::Io, "The copy has a different size from the original").at(dst));
            }
            if self.opts.verify && !same_content(self.ctl, src, tmp)? {
                return Err(Error::new(Kind::Corrupt, "Verification failed: the copy differs from the original").at(dst));
            }
            Ok(())
        })();
        #[cfg(unix)]
        if r.is_ok() && admin::serving() {
            platform::copy_metadata_open(&input, &out, meta);
            admin::hand_over_open(&out);
            return Ok(());
        }
        drop(out);
        if let Err(e) = r {
            self.ctl.rewind(copied);
            return Err(e);
        }
        platform::copy_metadata(src, tmp, meta);
        Ok(())
    }

    /// Delete the originals of files copied to another volume.
    pub(crate) fn release_sources(&mut self) -> Result<bool> {
        let batch = std::mem::take(&mut self.pending);
        // Flushing the drive cache once covers every write before it.
        if let Some(last) = batch.iter().rev().find(|m| m.meta.is_file()) {
            File::open(&last.dst).and_then(|f| platform::sync_file(&f, true)).at(&last.dst)?;
        }
        let mut all = true;
        for m in batch {
            let (src, dst, before) = (m.src.clone(), m.dst.clone(), self.refused.len());
            let gone = self
                .guarded(&src, &dst, |s| {
                    let now = fs::symlink_metadata(&m.src).at(&m.src)?;
                    if now.len() != m.meta.len() || now.modified().ok() != m.meta.modified().ok() {
                        return Err(Error::new(Kind::Unsafe, "The original changed while it was being moved, so it was kept").at(&m.src));
                    }
                    fs::remove_file(&m.src).at(&m.src)?;
                    s.ctl.released(&m.src, &m.dst);
                    Ok(())
                })?
                .is_some();
            self.refused[before..].iter_mut().for_each(|r| r.copied = true);
            all &= gone;
        }
        Ok(all)
    }
}

pub fn same_content(ctl: &JobCtl, a: &Path, b: &Path) -> Result<bool> {
    Ok(first_difference(ctl, a, b)?.is_none())
}
/// Offset of the first differing byte, or `None` if the files are identical.
pub fn first_difference(ctl: &JobCtl, a: &Path, b: &Path) -> Result<Option<u64>> {
    let (mut fa, mut fb) = (File::open(a).at(a)?, File::open(b).at(b)?);
    let (mut ba, mut bb) = (vec![0; CHUNK], vec![0; CHUNK]);
    let mut pos = 0u64;
    loop {
        ctl.checkpoint()?;
        let (na, nb) = (read_full(&mut fa, &mut ba).at(a)?, read_full(&mut fb, &mut bb).at(b)?);
        let n = na.min(nb);
        if ba[..n] != bb[..n] {
            return Ok(Some(pos + ba[..n].iter().zip(&bb[..n]).position(|(x, y)| x != y).unwrap() as u64));
        }
        if na != nb {
            return Ok(Some(pos + n as u64));
        }
        if na == 0 {
            return Ok(None);
        }
        pos += n as u64;
    }
}
pub(crate) fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Space that a copy will take up on one volume.
pub(crate) struct Need {
    pub dir: PathBuf,
    pub bytes: u64,
}
impl Need {
    /// Say so before starting if it will not fit. Only a warning, because the
    /// system may free more, and files that are replaced give theirs back.
    pub(crate) fn check(&self, ctl: &JobCtl, free: impl Fn(&Path) -> Option<u64>) -> Result<()> {
        while let Some(free) = free(&self.dir).filter(|f| *f < self.bytes) {
            let a = ctl.ask(Question {
                kind: "space",
                source: String::new(),
                target: lossy(&self.dir),
                source_size: self.bytes,
                target_size: free,
                source_mtime: 0,
                target_mtime: 0,
                message: t!("There may not be enough free space"),
                can_replace: false,
            })?;
            match a.action {
                Action::Retry => {}
                Action::Cancel => return Err(Error::cancelled()),
                _ => break,
            }
        }
        Ok(())
    }
}

pub(crate) fn run_transfer(ctl: &JobCtl, pairs: &[(PathBuf, PathBuf)], opts: &Options, moving: bool) -> Result<Report> {
    if pairs.iter().any(|(s, d)| is_remote(s) || is_remote(d)) {
        return remote::transfer(ctl, pairs, opts, moving);
    }
    ctl.phase("Preparing");
    let (mut items, mut bytes) = (0, 0);
    let mut needs: Vec<Need> = Vec::new();
    for (s, d) in pairs {
        // A rename within a volume needs no byte count, and counting could take longer than the move.
        let near = same_volume(s, d);
        let (i, b, used) = if moving && near { (1, 0, 0) } else { survey(ctl, s).unwrap_or((1, 0, 0)) };
        ctl.checkpoint()?;
        items += i;
        bytes += b;
        let dir = d.parent().unwrap_or(d);
        // Copies within such a volume share their content with the original.
        let space = if platform::keeps_gaps(dir) { used } else { b };
        if space > 0 && !(near && platform::shares_copies(dir)) {
            match needs.iter_mut().find(|n| n.dir == dir || same_volume(&n.dir, d)) {
                Some(n) => n.bytes += space,
                None => needs.push(Need { dir: dir.into(), bytes: space }),
            }
        }
    }
    if !opts.skip_errors {
        needs.iter().try_for_each(|n| n.check(ctl, platform::free_space))?;
    }
    ctl.totals(items, bytes);
    ctl.phase(if moving { "Moving" } else { "Copying" });
    let mut run = Run::new(ctl, opts);
    let mut result = Ok(());
    for (s, d) in pairs {
        if let Err(e) = run.transfer(s, d, moving) {
            result = Err(e);
            break;
        }
    }
    // Also after a cancel: files already copied in full finish their move.
    let released = run.release_sources();
    ctl.flush();
    result?;
    released.or_else(|e| if e.is_cancelled() { Ok(false) } else { Err(e) })?;
    if !run.refused.is_empty() {
        run.report.admin.push(Task::Transfer { items: run.refused, moving, options: opts.clone() });
    }
    Ok(run.report)
}
#[cfg(unix)]
pub(crate) fn same_volume(src: &Path, dst: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let dev = |p: &Path| fs::symlink_metadata(p).ok().map(|m| m.dev());
    dev(src).is_some() && dev(src) == dst.parent().and_then(dev)
}
#[cfg(not(unix))]
pub(crate) fn same_volume(src: &Path, dst: &Path) -> bool {
    let root = |p: &Path| p.components().next().map(|c| c.as_os_str().to_ascii_lowercase());
    root(src) == root(dst)
}

fn pairs_into(sources: &[PathBuf], dest_dir: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    if !is_remote(dest_dir) && !fs::metadata(dest_dir).at(dest_dir)?.is_dir() {
        return Err(Error::invalid("The destination is not a folder").at(dest_dir));
    }
    sources.iter().map(|s| Ok((s.clone(), if is_remote(dest_dir) { remote::join(dest_dir, &file_name(s)?.to_string_lossy()) } else { dest_dir.join(file_name(s)?) }))).collect()
}

pub fn copy(ctl: &JobCtl, sources: &[PathBuf], dest_dir: &Path, opts: &Options) -> Result<Report> {
    recorded(ctl, &pairs_into(&crate::found::outermost(sources), dest_dir)?, opts, false)
}
pub fn move_items(ctl: &JobCtl, sources: &[PathBuf], dest_dir: &Path, opts: &Options) -> Result<Report> {
    sources.iter().try_for_each(|s| guard_destructive(s))?;
    recorded(ctl, &pairs_into(&crate::found::outermost(sources), dest_dir)?, opts, true)
}
/// Copy or move each source to an exact new path (rename on the way, sync).
pub fn transfer_to(ctl: &JobCtl, pairs: &[(PathBuf, PathBuf)], opts: &Options, moving: bool) -> Result<Report> {
    if moving {
        pairs.iter().try_for_each(|(s, _)| guard_destructive(s))?;
    }
    recorded(ctl, pairs, opts, moving)
}
/// A transfer that people asked for, as opposed to a part of something else.
fn recorded(ctl: &JobCtl, pairs: &[(PathBuf, PathBuf)], opts: &Options, moving: bool) -> Result<Report> {
    if opts.private {
        return into_places(ctl, pairs, opts, moving);
    }
    let mut opts = Options { collect: true, ..opts.clone() };
    // Found files of the same name from several folders must not replace each other unasked.
    let mut names = std::collections::HashSet::new();
    if matches!(opts.conflict, Conflict::Replace | Conflict::ReplaceOlder) && !pairs.iter().all(|(_, d)| names.insert(lossy(d).to_lowercase())) {
        opts.conflict = Conflict::Ask;
    }
    let work = || into_places(ctl, pairs, &opts, moving);
    let entry = || {
        let sources: Vec<&Path> = pairs.iter().map(|(s, _)| s.as_path()).collect();
        let mut e = history::describe(if moving { What::Move } else { What::Copy }, &sources, pairs.first().and_then(|(_, d)| d.parent()));
        e.far = pairs.iter().any(|(s, d)| is_remote(s) || is_remote(d));
        e.plan = (!e.far).then(|| history::Plan { pairs: pairs.to_vec(), moving });
        e
    };
    history::record(ctl, entry, work, |r| Some(r))
}

pub(crate) fn into_places(ctl: &JobCtl, pairs: &[(PathBuf, PathBuf)], opts: &Options, moving: bool) -> Result<Report> {
    let (mut open, mut items, mut errors) = (vec![], vec![], vec![]);
    for (s, d) in pairs {
        match d.parent().filter(|_| !is_remote(d)).map_or(Ok(()), |p| history::make_dirs(ctl, p)) {
            Err(e) if e.admin && opts.collect => {
                items.push(Refused { source: s.clone(), target: d.clone(), copied: false });
                errors.push(e);
            }
            r => {
                r?;
                open.push((s.clone(), d.clone()));
            }
        }
    }
    let mut r = if open.is_empty() { Report::default() } else { run_transfer(ctl, &open, opts, moving)? };
    if !items.is_empty() {
        r.errors.extend(errors);
        r.admin.push(Task::Transfer { items, moving, options: opts.clone() });
    }
    Ok(r)
}
/// The end of a move whose copies are all there: remove the originals, if the
/// copies are still like them.
pub(crate) fn remove_copied(ctl: &JobCtl, pairs: &[(PathBuf, PathBuf)], opts: &Options) -> Result<Report> {
    let mut run = Run::new(ctl, opts);
    for (s, d) in pairs {
        run.guarded(s, d, |_| {
            let link = fs::symlink_metadata(s).at(s)?.file_type().is_symlink();
            let same = if link { fs::read_link(s).ok() == fs::read_link(d).ok() } else { same_content(ctl, s, d)? };
            if !same {
                return Err(Error::new(Kind::Unsafe, "The original changed while it was being moved, so it was kept").at(s));
            }
            fs::remove_file(s).at(s)
        })?.is_some().then(|| run.report.done += 1);
    }
    Ok(run.report)
}

/// Refuse to delete or move a volume, the home folder or a top-level system folder.
pub fn guard_destructive(p: &Path) -> Result<()> {
    if is_remote(p) {
        // `remote` has its own rules, and checks them itself.
        return Ok(());
    }
    let refuse = || Err(Error::new(Kind::Unsafe, "Bifold will not delete or move this essential folder").at(p));
    if !p.is_absolute() || p.components().any(|c| c == Component::ParentDir) {
        return Err(Error::invalid("An absolute path is required").at(p));
    }
    // Resolve the parent only: a link itself may always be removed.
    let real = match (p.parent().map(fs::canonicalize), p.file_name()) {
        (Some(Ok(d)), Some(n)) => d.join(n),
        (_, None) => return refuse(),
        _ => p.to_path_buf(),
    };
    let home = std::env::home_dir().and_then(|h| fs::canonicalize(h).ok());
    let depth = real.components().filter(|c| matches!(c, Component::Normal(_))).count();
    let parent = real.parent().map(lossy).unwrap_or_default();
    let protected = home.is_some_and(|h| h.starts_with(&real))
        || (cfg!(target_os = "macos") && (depth == 1 || matches!(parent.as_str(), "/System" | "/Volumes")))
        || (cfg!(windows) && depth == 1 && ["windows", "program files", "program files (x86)", "users"].contains(&real.file_name().unwrap_or_default().to_string_lossy().to_lowercase().as_str()));
    if protected { refuse() } else { Ok(()) }
}

pub fn delete(ctl: &JobCtl, paths: &[PathBuf], permanent: bool, opts: &Options) -> Result<Report> {
    if paths.iter().any(|p| is_remote(p)) {
        // The user was shown that this is permanent, or it does not happen.
        return if permanent && paths.iter().all(|p| is_remote(p)) { remote::delete(ctl, paths, opts) } else { Err(Error::invalid("Items on a server can only be deleted permanently")) };
    }
    let paths = &crate::found::outermost(paths);
    paths.iter().try_for_each(|p| guard_destructive(p))?;
    let entry = || history::describe(if permanent { What::Delete } else { What::Trash }, &paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(), None);
    history::record(ctl, entry, || delete_local(ctl, paths, permanent, opts), |r| Some(r))
}
fn delete_local(ctl: &JobCtl, paths: &[PathBuf], permanent: bool, opts: &Options) -> Result<Report> {
    ctl.totals(paths.len() as u64, 0);
    ctl.phase(if permanent { "Deleting" } else { "Moving to Trash" });
    let mut run = Run::new(ctl, &Options { collect: true, ..opts.clone() });
    for p in paths {
        ctl.current(&lossy(p));
        let ok = run.guarded(p, p, |s| {
            if permanent {
                return remove_tree(s.ctl, p);
            }
            let at = platform::trash(p).map_err(|e| Error { admin: platform::lacks_rights(p), ..e })?;
            s.ctl.trashed(p, at);
            Ok(())
        })?;
        if ok.is_some() {
            run.report.done += 1;
        }
        ctl.tick(1, 0);
    }
    ctl.flush();
    if !run.refused.is_empty() {
        let paths = run.refused.into_iter().map(|r| r.source).collect();
        run.report.admin.push(if permanent || cfg!(unix) { Task::Delete { paths } } else { Task::Trash { paths } });
    }
    Ok(run.report)
}
fn remove_tree(ctl: &JobCtl, p: &Path) -> Result<()> {
    let m = fs::symlink_metadata(p).at(p)?;
    if !m.is_dir() {
        #[cfg(windows)]
        if m.file_type().is_symlink() && fs::remove_dir(p).is_ok() {
            return Ok(());
        }
        return fs::remove_file(p).at(p);
    }
    for e in fs::read_dir(p).at(p)? {
        ctl.checkpoint()?;
        let e = e.at(p)?;
        let c = e.path();
        ctl.current(&lossy(&c));
        // std's remove_dir_all works on open handles, so a folder swapped for a
        // link while it runs cannot redirect the deletion.
        if e.file_type().at(&c)?.is_dir() { fs::remove_dir_all(&c).at(&c)? } else { fs::remove_file(&c).at(&c)? }
    }
    fs::remove_dir(p).at(p)
}

pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf> {
    if is_remote(path) {
        return remote::rename(path, new_name);
    }
    validate_name(new_name)?;
    guard_destructive(path)?;
    let target = path.with_file_name(new_name);
    if target == path {
        return Ok(target);
    }
    // `readme` → `README` on a case-insensitive volume is the same file.
    let case_only = same_file(path, &target) && path.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == new_name.to_lowercase());
    let ctl = JobCtl::silent();
    history::record(&ctl, || history::describe(What::Rename, &[path], Some(&target)), || {
        if case_only { fs::rename(path, &target) } else { rename_noreplace(path, &target) }.at(&target)?;
        ctl.moved(path, &target);
        Ok(())
    }, |_| None)?;
    crate::found::renamed(path, &target);
    Ok(target)
}

pub fn make_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    if is_remote(parent) {
        return remote::make_dir(parent, name);
    }
    let parts: Vec<_> = name.split(|c| c == '/' || cfg!(windows) && c == '\\').collect();
    parts.iter().try_for_each(|n| validate_name(n))?;
    let mut p = parent.to_path_buf();
    p.extend(parts);
    if exists(&p) {
        return Err(Error::new(Kind::AlreadyExists, "An item with this name already exists").at(&p));
    }
    let ctl = JobCtl::silent();
    history::record(&ctl, || history::describe(What::NewFolder, &[&p], Some(parent)), || history::make_dirs(&ctl, &p), |_| None)?;
    Ok(p)
}
pub fn make_file(parent: &Path, name: &str) -> Result<PathBuf> {
    if is_remote(parent) {
        return remote::make_file(parent, name);
    }
    validate_name(name)?;
    let p = parent.join(name);
    let ctl = JobCtl::silent();
    history::record(&ctl, || history::describe(What::NewFile, &[&p], Some(parent)), || {
        admin::hand_over_open(&File::create_new(&p).at(&p)?);
        ctl.wrote(&p);
        Ok(())
    }, |_| None)?;
    Ok(p)
}
pub fn make_link(parent: &Path, name: &str, target: &Path) -> Result<PathBuf> {
    validate_name(name)?;
    let p = parent.join(name);
    let ctl = JobCtl::silent();
    history::record(&ctl, || history::describe(What::NewFile, &[&p], Some(parent)), || {
        platform::create_symlink(target, &p).at(&p)?;
        admin::hand_over(&p);
        ctl.wrote(&p);
        Ok(())
    }, |_| None)?;
    Ok(p)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AttrChange {
    pub mode: Option<u32>,
    pub mtime: Option<i64>,
    pub hidden: Option<bool>,
}
pub fn set_attributes(path: &Path, c: &AttrChange) -> Result<()> {
    change_attributes(path, c).map_err(|e| Error { admin: e.admin || platform::is_anothers(path), ..e })
}
fn change_attributes(path: &Path, c: &AttrChange) -> Result<()> {
    if let Some(t) = c.mtime {
        platform::set_mtime(path, t).at(path)?;
    }
    if let Some(h) = c.hidden {
        platform::set_hidden(path, h).at(path)?;
    }
    if let Some(m) = c.mode {
        platform::set_mode(path, m).at(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job::{Answer, Event};
    use std::sync::{Arc, Mutex, Weak};

    /// Ask with the given answers and report how often the question came.
    fn check(free: &[u64], answers: &'static [Action]) -> (Result<()>, usize) {
        let asked = Arc::new(Mutex::new(0));
        let n = asked.clone();
        let ctl = Arc::new_cyclic(|w: &Weak<JobCtl>| {
            let w = w.clone();
            JobCtl::new(move |e| {
                if let Event::Ask(q) = e {
                    assert_eq!((q.kind, q.source_size), ("space", 100));
                    let mut n = n.lock().unwrap();
                    w.upgrade().unwrap().answer(Answer { action: answers[*n], all: false });
                    *n += 1;
                }
            })
        });
        let left = Mutex::new(free.iter().copied());
        let r = Need { dir: "/x".into(), bytes: 100 }.check(&ctl, |_| left.lock().unwrap().next());
        let n = *asked.lock().unwrap();
        (r, n)
    }

    #[test]
    fn warns_when_a_copy_will_not_fit() {
        assert!(matches!(check(&[100], &[]), (Ok(()), 0)));
        // An unknown amount is no reason to ask.
        assert!(matches!(check(&[], &[]), (Ok(()), 0)));
        assert!(matches!(check(&[99], &[Action::Replace]), (Ok(()), 1)));
        // Room was made before trying again.
        assert!(matches!(check(&[10, 100], &[Action::Retry]), (Ok(()), 1)));
        let (r, n) = check(&[10, 20], &[Action::Retry, Action::Cancel]);
        assert!(r.unwrap_err().is_cancelled() && n == 2);
    }
}
