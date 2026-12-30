//! What was done, on disk, so that it can be taken back, also after a restart.
//!
//! Each operation has two files: `<id>.json` says what it was and how it ended,
//! `<id>.steps` lists every change in the order it happened. A file that is
//! about to be replaced is first kept on the same drive, as a clone or under a
//! second name, which copies nothing.
//!
//! Undoing walks the steps backwards. It never overwrites and never deletes for
//! good: what it takes away goes to the Trash, and whatever changed in the
//! meantime is left alone and reported. A step that is already undone is passed
//! over, so an undo that was stopped can simply be run again. Undoing is itself
//! an operation with steps, and undoing that one is "redo".

use crate::error::{At, Error, Kind, Result};
use crate::i18n::count;
use crate::job::JobCtl;
use crate::ops::{self, Conflict, Options, Report, mtime_secs};
use crate::{platform, store, t};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

pub const KEEP_DAYS: u64 = 30;
/// All replaced files together; the oldest go first.
pub const KEEP_BYTES: u64 = 5_000_000_000;
const KEEP_ENTRIES: usize = 500;
const KEPT: &str = ".bifold-kept";
const DAY: u64 = 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Copy,
    Move,
    Trash,
    Delete,
    Rename,
    NewFolder,
    NewFile,
    Synchronise,
    Extract,
    Split,
    Undo,
    /// Something without steps, described by the front end.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Done,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub what: What,
    pub items: u64,
    /// The item, if there was only one; for `Other`, the whole title.
    pub name: String,
    pub from: String,
    pub to: String,
    /// The operation that this one took back.
    #[serde(default)]
    pub undoes: Option<u64>,
    #[serde(default)]
    pub end: Option<End>,
    #[serde(default)]
    pub skipped: u64,
    #[serde(default)]
    pub problems: Vec<String>,
    #[serde(default)]
    pub undone: bool,
    /// Space taken by replaced files, and where they are.
    #[serde(default)]
    kept: u64,
    #[serde(default)]
    kept_in: Vec<PathBuf>,
    /// Done on a server, where nothing can be taken back.
    #[serde(default)]
    pub far: bool,
    /// The replaced files were cleared away.
    #[serde(default)]
    cleared: bool,
    /// Kept in a file of its own until the operation is complete.
    #[serde(skip)]
    pub(crate) plan: Option<Plan>,
}
/// What a copy or move was asked to do, so that the rest can follow later.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Plan {
    pub pairs: Vec<(PathBuf, PathBuf)>,
    pub moving: bool,
}
/// What an interrupted copy or move has done already.
#[derive(Debug, Default)]
pub struct Done {
    files: HashMap<PathBuf, (u64, i64)>,
    folders: HashSet<PathBuf>,
    /// Copies under another name, by their original.
    renamed: HashMap<PathBuf, PathBuf>,
}
impl Done {
    /// Where the finished copy of `src` is, if both are still as they were.
    pub(crate) fn copy_of(&self, src: &Path, m: &fs::Metadata, dst: &Path) -> Option<PathBuf> {
        let at = self.renamed.get(src).map_or(dst, PathBuf::as_path);
        let (len, time) = *self.files.get(at)?;
        let fits = if m.is_symlink() { fs::read_link(src).ok()? == fs::read_link(at).ok()? } else {
            // Some drives keep times to two seconds.
            m.len() == len && (mtime_secs(m) - time).abs() <= 2 && same(at, len, time)
        };
        fits.then(|| at.to_path_buf())
    }
    pub(crate) fn folder_of(&self, src: &Path) -> Option<PathBuf> {
        self.renamed.get(src).filter(|p| self.folders.contains(*p) && p.is_dir()).cloned()
    }
    pub(crate) fn made(&self, folder: &Path) -> bool {
        self.folders.contains(folder)
    }
}

/// An operation as shown to people.
#[derive(Debug, Clone, Serialize)]
pub struct Shown {
    pub id: u64,
    pub time: i64,
    pub title: String,
    pub result: String,
    pub problems: Vec<String>,
    pub from: String,
    pub to: String,
    pub kept: u64,
    pub can_undo: bool,
    /// What undoing it is called: “Undo: Copy “a””
    pub undo_title: String,
    pub undone: bool,
    /// Stopped before it was complete, and the rest can follow.
    pub can_continue: bool,
    /// An undo, so that taking it back is a redo.
    pub is_undo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "s", rename_all = "snake_case")]
enum Step {
    /// Renamed on the same drive.
    Moved { from: PathBuf, to: PathBuf },
    /// A folder was made.
    Made {
        path: PathBuf,
        /// What it is a copy of, if that is not clear from the name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<PathBuf>,
    },
    /// A file or link was written, and looked like this.
    Wrote {
        path: PathBuf,
        len: u64,
        time: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<PathBuf>,
    },
    /// The original was removed after its copy was safe.
    Released { from: PathBuf, to: PathBuf },
    /// A folder was removed because everything in it had been moved.
    Emptied { path: PathBuf, mode: u32 },
    /// `path` is about to be replaced; the old one is at `at`.
    Kept { path: PathBuf, at: PathBuf },
    /// `path` is about to be replaced, and the old one could not be kept.
    Lost { path: PathBuf },
    Trashed { path: PathBuf, at: Option<PathBuf> },
}

#[derive(Clone)]
struct Place {
    dir: PathBuf,
    keep: bool,
}
static PLACE: Mutex<Option<Place>> = Mutex::new(None);
static RUNNING: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn place() -> Option<Place> {
    PLACE.lock().unwrap().clone()
}
/// Until this is called nothing is recorded. `keep` is whether replaced files are kept.
pub fn configure(dir: &Path, keep: bool) -> Result<()> {
    fs::create_dir_all(dir).at(dir)?;
    private(dir);
    *PLACE.lock().unwrap() = Some(Place { dir: dir.into(), keep });
    prune();
    Ok(())
}
fn private(dir: &Path) {
    #[cfg(unix)]
    let _ = fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    #[cfg(windows)]
    if dir.file_name().is_some_and(|n| n == KEPT) {
        let _ = platform::set_hidden(dir, true);
    }
    #[cfg(not(any(unix, windows)))]
    let _ = dir;
}
fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

// ---------------------------------------------------------------- recording

/// The record of the operation that a job is carrying out.
pub(crate) struct Journal {
    place: Place,
    entry: Entry,
    steps: File,
    kept_files: u64,
    /// The last file kept by renaming, while its place is still empty.
    vacated: Option<(PathBuf, PathBuf)>,
}
impl Journal {
    fn start(mut entry: Entry) -> Option<Journal> {
        let place = place()?;
        entry.id = now_ms();
        let steps = loop {
            match File::create_new(place.dir.join(format!("{}.steps", entry.id))) {
                Ok(f) => break f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => entry.id += 1,
                Err(_) => return None,
            }
        };
        // Tells other copies of the program that this is not an interrupted operation.
        let _ = steps.try_lock();
        RUNNING.lock().unwrap().push(entry.id);
        if let Some(p) = &entry.plan {
            let _ = fs::write(plan_file(&place.dir, entry.id), serde_json::to_vec(p).unwrap_or_default());
        }
        let j = Journal { place, entry, steps, kept_files: 0, vacated: None };
        j.save();
        Some(j)
    }
    /// Go on with the record of an operation that was not completed.
    fn reopen(mut entry: Entry, list: &[Step]) -> Result<Journal> {
        let gone = || Error::invalid("This operation is no longer in the history");
        let place = place().ok_or_else(gone)?;
        let p = place.dir.join(format!("{}.steps", entry.id));
        let mut steps = File::options().read(true).append(true).open(&p).at(&p)?;
        if steps.try_lock().is_err() {
            return Err(Error::invalid("This operation is still running"));
        }
        // A last line cut off by a crash must not swallow the next one.
        let mut end = [b'\n'];
        if steps.seek(SeekFrom::End(-1)).is_ok() {
            let _ = steps.read_exact(&mut end);
        }
        if end != [b'\n'] {
            let _ = steps.write_all(b"\n");
        }
        RUNNING.lock().unwrap().push(entry.id);
        (entry.end, entry.skipped) = (None, 0);
        entry.problems.clear();
        let number = |s: &Step| if let Step::Kept { at, .. } = s { at.file_name()?.to_str()?.parse().ok() } else { None };
        let j = Journal { kept_files: list.iter().filter_map(number).max().unwrap_or(0), place, entry, steps, vacated: None };
        j.save();
        Ok(j)
    }
    fn save(&self) {
        let _ = write(&self.place.dir, &self.entry);
    }
    fn log(&mut self, s: &Step) {
        // The operation matters more than its record, so problems here stop nothing.
        if let Ok(mut line) = serde_json::to_vec(s) {
            line.push(b'\n');
            let _ = self.steps.write_all(&line);
        }
    }
    /// Something new is at `path`, with everything in it.
    fn arrived(&mut self, path: &Path) {
        match fs::symlink_metadata(path) {
            Ok(m) if m.is_dir() => {
                self.log(&Step::Made { path: path.into(), of: None });
                for e in fs::read_dir(path).into_iter().flatten().flatten() {
                    self.arrived(&e.path());
                }
            }
            Ok(m) => self.log(&Step::Wrote { path: path.into(), len: m.len(), time: mtime_secs(&m), of: None }),
            Err(_) => {}
        }
    }
    fn keep(&mut self, path: &Path) {
        let at = fs::symlink_metadata(path).ok().filter(|m| self.place.keep && !m.is_dir() && self.entry.kept + m.len() <= KEEP_BYTES).and_then(|m| {
            let dir = self.kept_dir(path)?;
            self.kept_files += 1;
            Some((dir.join(self.kept_files.to_string()), m.len()))
        });
        let Some((at, len)) = at else { return self.log(&Step::Lost { path: path.into() }) };
        self.log(&Step::Kept { path: path.into(), at: at.clone() });
        // With a clone or a second name there is never a moment without the file.
        // Some drives, such as most USB sticks, can do neither.
        if !platform::try_clone(path, &at) && fs::hard_link(path, &at).is_err() {
            if platform::rename_noreplace(path, &at).is_err() {
                return self.log(&Step::Lost { path: path.into() });
            }
            self.vacated = Some((path.into(), at));
        }
        self.entry.kept += len;
    }
    /// A private folder on the drive that holds `path`.
    fn kept_dir(&mut self, path: &Path) -> Option<PathBuf> {
        let base = if ops::same_volume(path, &self.place.dir.join("x")) {
            self.place.dir.join("kept")
        } else {
            platform::local_volume(path)?.join(KEPT)
        };
        let dir = base.join(self.entry.id.to_string());
        if !self.entry.kept_in.contains(&dir) {
            let fresh = fs::create_dir(&base).is_ok();
            fs::create_dir(&dir).ok()?;
            if fresh {
                private(&base);
            }
            sweep(&base);
            self.entry.kept_in.push(dir.clone());
            self.save();
        }
        Some(dir)
    }
}

impl JobCtl {
    fn note(&self, f: impl FnOnce(&mut Journal)) {
        if let Some(j) = self.journal.lock().unwrap().as_mut().filter(|j| !j.entry.far) {
            f(j);
        }
    }
    pub(crate) fn moved(&self, from: &Path, to: &Path) {
        self.note(|j| {
            j.vacated = None;
            if j.entry.what == What::Extract {
                // It comes from a private folder, where nobody wants it back.
                return j.arrived(to);
            }
            j.log(&Step::Moved { from: from.into(), to: to.into() });
        });
    }
    pub(crate) fn made(&self, path: &Path) {
        self.made_from(path, None);
    }
    /// `of` only if the name does not say it.
    pub(crate) fn made_from(&self, path: &Path, of: Option<&Path>) {
        self.note(|j| j.log(&Step::Made { path: path.into(), of: of.map(Into::into) }));
    }
    pub(crate) fn wrote_from(&self, path: &Path, of: Option<&Path>) {
        let Some(of) = of else { return self.wrote(path) };
        self.note(|j| {
            j.vacated = None;
            if let Ok(m) = fs::symlink_metadata(path) {
                j.log(&Step::Wrote { path: path.into(), len: m.len(), time: mtime_secs(&m), of: Some(of.into()) });
            }
        });
    }
    pub(crate) fn wrote(&self, path: &Path) {
        self.note(|j| {
            j.vacated = None;
            j.arrived(path);
        });
    }
    pub(crate) fn released(&self, from: &Path, to: &Path) {
        self.note(|j| if j.entry.what != What::Extract { j.log(&Step::Released { from: from.into(), to: to.into() }) });
    }
    pub(crate) fn emptied(&self, path: &Path, mode: u32) {
        self.note(|j| if j.entry.what != What::Extract { j.log(&Step::Emptied { path: path.into(), mode }) });
    }
    pub(crate) fn trashed(&self, path: &Path, at: Option<PathBuf>) {
        self.note(|j| j.log(&Step::Trashed { path: path.into(), at }));
    }
    /// Call right before `path` is replaced.
    pub(crate) fn keep(&self, path: &Path) {
        self.note(|j| j.keep(path));
    }
    /// Call when the replacement failed after `keep`.
    pub(crate) fn not_replaced(&self) {
        self.note(|j| {
            if let Some((path, at)) = j.vacated.take() {
                let _ = platform::rename_noreplace(&at, &path);
            }
        });
    }
}

/// What an operation is, before it starts.
pub(crate) fn describe(what: What, paths: &[&Path], to: Option<&Path>) -> Entry {
    let one = if let [p] = paths { p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { String::new() };
    let from = paths.first().and_then(|p| p.parent());
    Entry {
        id: 0, what, items: paths.len() as u64, name: one,
        from: from.map(text).unwrap_or_default(),
        to: to.filter(|t| Some(*t) != from).map(text).unwrap_or_default(),
        undoes: None, end: None, skipped: 0, problems: vec![], undone: false, kept: 0, kept_in: vec![], far: false, cleared: false, plan: None,
    }
}
/// Run `work` and record it. Inside another recorded operation it becomes part of that one.
pub(crate) fn record<T>(ctl: &JobCtl, entry: impl FnOnce() -> Entry, work: impl FnOnce() -> Result<T>, report: impl FnOnce(&T) -> Option<&Report>) -> Result<T> {
    if ctl.unrecorded || ctl.journal.lock().unwrap().is_some() {
        return work();
    }
    let j = Journal::start(entry());
    recording(ctl, j, work, report)
}
fn recording<T>(ctl: &JobCtl, j: Option<Journal>, work: impl FnOnce() -> Result<T>, report: impl FnOnce(&T) -> Option<&Report>) -> Result<T> {
    ctl.recorded.store(j.is_some(), Ordering::Relaxed);
    *ctl.journal.lock().unwrap() = j;
    let r = work();
    if let Some(mut j) = ctl.journal.lock().unwrap().take() {
        let problems = |v: &[Error]| v.iter().take(100).map(|e| e.to_string()).collect();
        j.entry.end = Some(match &r {
            Ok(v) => {
                if let Some(r) = report(v) {
                    (j.entry.skipped, j.entry.problems) = (r.skipped + r.errors.len() as u64, problems(&r.errors));
                }
                End::Done
            }
            Err(e) if e.is_cancelled() => End::Cancelled,
            Err(e) => {
                j.entry.problems = problems(std::slice::from_ref(e));
                End::Failed
            }
        });
        j.save();
        let (id, dir) = (j.entry.id, j.place.dir.clone());
        if j.entry.end == Some(End::Done) {
            let _ = fs::remove_file(plan_file(&dir, id));
        }
        // Asking for the password is not an operation that failed.
        let asks = r.as_ref().is_err_and(|e| matches!(e.kind, Kind::PasswordRequired | Kind::WrongPassword));
        let nothing = asks.then(|| j.entry.clone());
        drop(j);
        RUNNING.lock().unwrap().retain(|i| *i != id);
        if let Some(e) = nothing.filter(|_| !has_steps(&dir, id)) {
            forget(&dir, &e);
        }
        prune();
    }
    r
}
/// For front ends, when a job ends: remember work that is not in the history by
/// itself, under the title that people saw.
pub fn finish(ctl: &JobCtl, title: &str, failed: Option<&Error>, report: Option<&Report>) {
    if ctl.recorded.load(Ordering::Relaxed) || failed.is_some_and(|e| matches!(e.kind, Kind::PasswordRequired | Kind::WrongPassword)) {
        return;
    }
    let inside = ctl.failed.lock().unwrap().take();
    let end = failed.map_or(if inside.is_some() { End::Failed } else { End::Done }, |e| if e.is_cancelled() { End::Cancelled } else { End::Failed });
    let errors = report.map_or(&[][..], |r| &r.errors);
    let problems = failed.filter(|e| !e.is_cancelled()).into_iter().chain(errors).take(100).map(|e| e.to_string()).chain(inside).collect();
    note(title, end, report.map_or(0, |r| r.skipped) + errors.len() as u64, problems);
}
/// Remember work that cannot be undone, in the words of the front end.
pub fn note(title: &str, end: End, skipped: u64, problems: Vec<String>) {
    let entry = Entry { name: title.into(), end: Some(end), skipped, problems, ..describe(What::Other, &[], None) };
    if let Some(j) = Journal::start(entry) {
        let id = j.entry.id;
        drop(j);
        RUNNING.lock().unwrap().retain(|i| *i != id);
    }
}

// ---------------------------------------------------------------- the list

fn plan_file(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("{id}.plan"))
}
fn write(dir: &Path, e: &Entry) -> Result<()> {
    store::write_atomic(&dir.join(format!("{}.json", e.id)), &serde_json::to_vec(e).unwrap_or_default())
}
fn read(dir: &Path, id: u64) -> Option<Entry> {
    serde_json::from_slice::<Entry>(&fs::read(dir.join(format!("{id}.json"))).ok()?).ok().filter(|e| e.id == id)
}
/// Newest first.
fn entries(dir: &Path) -> Vec<Entry> {
    let mut ids: Vec<u64> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".json")?.parse().ok()).collect();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.into_iter().filter_map(|i| read(dir, i)).collect()
}
fn running(dir: &Path, id: u64) -> bool {
    RUNNING.lock().unwrap().contains(&id) || File::open(dir.join(format!("{id}.steps"))).is_ok_and(|f| matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock)))
}
fn title(e: &Entry, dir: &Path) -> String {
    let what = if e.name.is_empty() { count(e.items, &e.items.to_string(), "item") } else { t!("“{}”", e.name) };
    match e.what {
        What::Copy => t!("Copy {}", what),
        What::Move => t!("Move {}", what),
        What::Trash if cfg!(windows) => t!("Move {} to the Recycle Bin", what),
        What::Trash => t!("Move {} to Trash", what),
        What::Delete => t!("Delete {}", what),
        What::Rename => t!("Rename {}", what),
        What::NewFolder | What::NewFile => t!("Create “{}”", e.name),
        What::Synchronise => t!("Synchronise folders"),
        What::Extract => t!("Extract from “{}”", e.name),
        What::Split => t!("Split “{}”", e.name),
        What::Undo => {
            e.undoes.and_then(|i| read(dir, i)).map_or_else(|| t!("Undo"), |o| undo_title(&o, dir))
        }
        What::Other => e.name.clone(),
    }
}
/// Taking back an undo is doing it again.
fn undo_title(of: &Entry, dir: &Path) -> String {
    let (mut undo, mut e) = (true, of.clone());
    while e.what == What::Undo && let Some(o) = e.undoes.and_then(|i| read(dir, i)) {
        (undo, e) = (!undo, o);
    }
    if undo { t!("Undo: {}", title(&e, dir)) } else { t!("Redo: {}", title(&e, dir)) }
}
fn has_steps(dir: &Path, id: u64) -> bool {
    fs::metadata(dir.join(format!("{id}.steps"))).is_ok_and(|m| m.len() > 0)
}
pub fn list() -> Vec<Shown> {
    let Some(Place { dir, .. }) = place() else { return vec![] };
    entries(&dir).into_iter().map(|e| {
        let busy = e.end.is_none() && running(&dir, e.id);
        Shown {
            id: e.id,
            time: (e.id / 1000) as i64,
            title: title(&e, &dir),
            result: match e.end {
                _ if e.undone => t!("Undone"),
                None if busy => t!("Running"),
                None => t!("Interrupted"),
                Some(End::Cancelled) => t!("Cancelled"),
                Some(End::Failed) => t!("Failed"),
                Some(End::Done) if e.skipped > 0 => t!("Completed, {} skipped", count(e.skipped, &e.skipped.to_string(), "item")),
                Some(End::Done) => t!("Completed"),
            },
            can_undo: !busy && !e.undone && has_steps(&dir, e.id),
            can_continue: !busy && !e.undone && e.end != Some(End::Done) && plan_file(&dir, e.id).exists(),
            undone: e.undone,
            undo_title: undo_title(&e, &dir),
            is_undo: e.what == What::Undo,
            problems: e.problems, from: e.from, to: e.to, kept: e.kept,
        }
    }).collect()
}
/// The operation that "Undo" or "Redo" in the menu means.
pub fn next(redo: bool) -> Option<Shown> {
    let l = list();
    if redo {
        // Only right after an undo, as in a text editor. A redo undoes an undo and is one itself.
        let mut undos = l.into_iter().take_while(|e| e.is_undo);
        undos.find(|e| e.can_undo && !is_redo(e.id))
    } else {
        l.into_iter().find(|e| e.can_undo && !e.is_undo)
    }
}
fn is_redo(id: u64) -> bool {
    let of = |i| place().and_then(|p| read(&p.dir, i));
    of(id).and_then(|e| e.undoes).and_then(of).is_some_and(|e| e.what == What::Undo)
}

/// Remove old entries, and replaced files beyond the limit.
fn prune() {
    let Some(Place { dir, .. }) = place() else { return };
    let (now, mut bytes) = (now_ms(), 0);
    for (i, mut e) in entries(&dir).into_iter().enumerate() {
        if e.end.is_none() && running(&dir, e.id) {
            continue;
        }
        bytes += e.kept;
        if i >= KEEP_ENTRIES || e.id + KEEP_DAYS * DAY < now {
            forget(&dir, &e);
        } else if bytes > KEEP_BYTES && e.kept > 0 {
            bytes -= e.kept;
            clear_kept(&dir, &mut e);
            let _ = write(&dir, &e);
        }
    }
    sweep(&dir.join("kept"));
}
/// Leftovers without an entry, for example of a drive that was not connected.
fn sweep(base: &Path) {
    for e in fs::read_dir(base).into_iter().flatten().flatten() {
        let old = e.file_name().to_str().and_then(|n| n.parse::<u64>().ok()).is_some_and(|id| id + KEEP_DAYS * DAY < now_ms());
        if old {
            remove_kept(&e.path());
        }
    }
}
/// Whether this is `<somewhere>/.bifold-kept/<number>`, or the same in our own
/// folder. Nothing else is ever removed, whatever an entry says.
fn is_kept_folder(p: &Path, own: &Path) -> bool {
    let plain = p.is_absolute() && !p.components().any(|c| c == std::path::Component::ParentDir);
    let number = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    plain && number && p.parent().is_some_and(|b| b == own || b.file_name().is_some_and(|n| n == KEPT))
}
fn remove_kept(p: &Path) {
    let Some(own) = place().map(|h| h.dir.join("kept")) else { return };
    if is_kept_folder(p, &own) {
        let _ = fs::remove_dir_all(p);
        // The folder around it goes only when it is empty.
        if let Some(base) = p.parent().filter(|b| *b != own) {
            let _ = fs::remove_dir(base);
        }
    }
}
fn clear_kept(_: &Path, e: &mut Entry) {
    e.kept_in.iter().for_each(|p| remove_kept(p));
    (e.kept, e.cleared) = (0, true);
    e.kept_in.clear();
}
fn forget(dir: &Path, e: &Entry) {
    clear_kept(dir, &mut e.clone());
    for x in ["json", "steps", "plan"] {
        let _ = fs::remove_file(dir.join(format!("{}.{x}", e.id)));
    }
}
/// Forget everything that is not running, with all replaced files.
pub fn clear() {
    if let Some(Place { dir, .. }) = place() {
        entries(&dir).iter().filter(|e| e.end.is_some() || !running(&dir, e.id)).for_each(|e| forget(&dir, e));
    }
}

// ---------------------------------------------------------------- taking back

fn steps(dir: &Path, id: u64) -> Result<Vec<Step>> {
    let p = dir.join(format!("{id}.steps"));
    // A last line cut off by a crash is not a step.
    Ok(BufReader::new(File::open(&p).at(&p)?).lines().map_while(std::result::Result::ok).filter_map(|l| serde_json::from_str(&l).ok()).collect())
}
fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}
fn find(id: u64) -> Result<(PathBuf, Entry)> {
    let gone = || Error::invalid("This operation is no longer in the history");
    let dir = place().ok_or_else(gone)?.dir;
    let e = read(&dir, id).ok_or_else(gone)?;
    if e.undone {
        return Err(Error::invalid("This has already been undone"));
    }
    if e.end.is_none() && running(&dir, id) {
        return Err(Error::invalid("This operation is still running"));
    }
    if !has_steps(&dir, id) {
        return Err(Error::invalid("This operation cannot be undone"));
    }
    Ok((dir, e))
}

/// A copy or move that was cut off, by a power failure for example, if nothing
/// was done since. Bifold offers to continue it when it starts.
pub fn interrupted() -> Option<Shown> {
    let dir = place()?.dir;
    let first = list().into_iter().next()?;
    (first.can_continue && read(&dir, first.id)?.end.is_none()).then_some(first)
}
/// Do not offer it again. It can still be continued from the history.
pub fn leave_interrupted(id: u64) {
    if let Some(p) = place()
        && let Some(mut e) = read(&p.dir, id).filter(|e| e.end.is_none() && !running(&p.dir, id))
    {
        e.end = Some(End::Cancelled);
        let _ = write(&p.dir, &e);
    }
}

/// Do the rest of a copy or move that was cancelled, failed or cut off. Files
/// that arrived are not copied again, and one undo takes back everything.
pub fn resume(ctl: &JobCtl, id: u64, opts: &Options) -> Result<Report> {
    let no = || Error::invalid("This operation cannot be continued");
    let dir = place().ok_or_else(no)?.dir;
    let e = read(&dir, id).filter(|e| !e.undone && e.end != Some(End::Done)).ok_or_else(no)?;
    if running(&dir, id) {
        return Err(Error::invalid("This operation is still running"));
    }
    let Plan { mut pairs, moving } = serde_json::from_slice(&fs::read(plan_file(&dir, id)).map_err(|_| no())?).map_err(|_| no())?;
    let list = steps(&dir, id)?;
    let (mut done, mut gone) = (Done::default(), HashSet::new());
    for s in &list {
        match s {
            Step::Wrote { path, len, time, of } => {
                done.files.insert(path.clone(), (*len, *time));
                of.iter().for_each(|o| drop(done.renamed.insert(o.clone(), path.clone())));
            }
            Step::Made { path, of } => {
                done.folders.insert(path.clone());
                of.iter().for_each(|o| drop(done.renamed.insert(o.clone(), path.clone())));
            }
            Step::Moved { from, .. } | Step::Released { from, .. } | Step::Emptied { path: from, .. } => drop(gone.insert(from.as_path())),
            _ => {}
        }
    }
    // What has moved already is not missing.
    pairs.retain(|(s, _)| exists(s) || !gone.contains(s.as_path()));
    if moving {
        pairs.iter().try_for_each(|(s, _)| ops::guard_destructive(s))?;
    }
    let opts = Options { done: Some(std::sync::Arc::new(done)), private: false, ..opts.clone() };
    let j = Journal::reopen(e, &list)?;
    recording(ctl, Some(j), || ops::into_places(ctl, &pairs, &opts, moving), |r| Some(r))
}

/// What undoing would do, in sentences, for the question before it.
pub fn preview(id: u64) -> Result<Vec<String>> {
    let (dir, _) = find(id)?;
    let steps = steps(&dir, id)?;
    let away: HashSet<&Path> = steps.iter().filter_map(|s| if let Step::Released { to, .. } = s { Some(to.as_path()) } else { None }).collect();
    let (mut back, mut trash, mut older, mut lost) = (0, 0, 0, 0);
    for s in &steps {
        match s {
            // Renaming many items goes through temporary names.
            Step::Moved { to, .. } => back += u64::from(!is_temporary(to)),
            Step::Released { .. } | Step::Trashed { .. } => back += 1,
            Step::Wrote { path, .. } => trash += u64::from(!away.contains(path.as_path())),
            Step::Kept { at, .. } => if exists(at) { older += 1 } else { lost += 1 },
            Step::Lost { .. } => lost += 1,
            Step::Made { .. } | Step::Emptied { .. } => {}
        }
    }
    let n = |n: u64, one| count(n, &n.to_string(), one);
    let mut v = vec![];
    if back > 0 {
        v.push(t!("Back where it was: {}", n(back, "item")));
    }
    if trash > 0 {
        v.push(if cfg!(windows) { t!("To the Recycle Bin: {}", n(trash, "file")) } else { t!("To the Trash: {}", n(trash, "file")) });
    }
    if older > 0 {
        v.push(t!("Replaced version comes back: {}", n(older, "file")));
    }
    if lost > 0 {
        v.push(t!("Replaced version was not kept: {}", n(lost, "file")));
    }
    Ok(v)
}
fn is_temporary(p: &Path) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(".bifold-") && n.ends_with(".part"))
}

pub fn undo(ctl: &JobCtl, id: u64) -> Result<Report> {
    let (dir, e) = find(id)?;
    let list = steps(&dir, id)?;
    let head = Entry { undoes: Some(id), items: e.items, name: e.name.clone(), from: e.to.clone(), to: e.from.clone(), ..describe(What::Undo, &[], None) };
    let r = record(ctl, || head, || {
        ctl.phase("Undoing");
        ctl.totals(list.len() as u64, 0);
        let mut b = Back { ctl, report: Report::default(), run: None, whole: HashSet::new(), left: HashSet::new(), returned: HashSet::new(), new_folder: e.what == What::NewFolder, time: (id / 1000) as i64 };
        b.plan(&list, e.cleared);
        for s in list.iter().rev() {
            ctl.checkpoint()?;
            b.step(s)?;
            ctl.tick(1, 0);
        }
        b.settle()?;
        ctl.flush();
        Ok(b.report)
    }, |r| Some(r))?;
    // With something left over it can be tried again, once the reason is gone.
    if r.errors.is_empty() && let Some(mut e) = read(&dir, id) {
        e.undone = true;
        let _ = write(&dir, &e);
        // Undoing an undo brings the first operation back to life.
        if let Some(mut first) = e.undoes.and_then(|i| read(&dir, i)) {
            first.undone = false;
            let _ = write(&dir, &first);
        }
    }
    Ok(r)
}

struct Back<'a> {
    ctl: &'a JobCtl,
    report: Report,
    /// Files on their way back from another drive.
    run: Option<ops::Run<'a>>,
    /// Folders made by the operation in which nothing changed; they go in one piece.
    whole: HashSet<PathBuf>,
    /// Paths that stay as they are, already reported.
    left: HashSet<PathBuf>,
    /// Copies that went back to where they came from.
    returned: HashSet<PathBuf>,
    new_folder: bool,
    time: i64,
}
impl Back<'_> {
    fn plan(&mut self, list: &[Step], cleared: bool) {
        let mut files = HashMap::new();
        let mut folders = HashSet::new();
        let mut released = false;
        for s in list {
            match s {
                Step::Wrote { path, len, time, .. } => drop(files.insert(path.as_path(), (*len, *time))),
                Step::Made { path, .. } => drop(folders.insert(path.as_path())),
                Step::Released { .. } | Step::Moved { .. } => released = true,
                // Without the old version, taking away the new one would leave nothing.
                Step::Kept { path, at } if !exists(at) => {
                    // An earlier, interrupted undo may have brought it back.
                    if cleared { self.left.insert(path.clone()) } else { self.returned.insert(path.clone()) };
                }
                Step::Lost { path } => drop(self.left.insert(path.clone())),
                _ => {}
            }
        }
        for p in &self.left {
            self.report.errors.push(Error::new(Kind::NotFound, "The version that was replaced is no longer available, so the new one stays").at(p));
        }
        if released || files.is_empty() {
            return;
        }
        for p in &folders {
            if p.parent().is_some_and(|d| !folders.contains(d)) && untouched(p, &files, &folders) {
                self.whole.insert(p.to_path_buf());
            }
        }
    }
    fn inside_whole(&self, p: &Path) -> bool {
        !self.whole.is_empty() && p.ancestors().skip(1).any(|a| self.whole.contains(a))
    }
    fn fail(&mut self, e: Error, path: &Path) {
        self.left.insert(path.into());
        self.report.errors.push(e.at(path));
    }
    /// Finish what is on its way from another drive.
    fn settle(&mut self) -> Result<()> {
        if let Some(mut run) = self.run.take() {
            run.release_sources()?;
            self.report.errors.append(&mut run.report.errors);
        }
        Ok(())
    }
    fn step(&mut self, s: &Step) -> Result<()> {
        if !matches!(s, Step::Released { .. } | Step::Wrote { .. }) {
            self.settle()?;
        }
        match s {
            // Where the replaced version is gone, the new one stays.
            Step::Moved { to, .. } | Step::Released { to, .. } if self.left.contains(to) => {}
            Step::Moved { from, to } => self.put_back(to, from),
            Step::Kept { path, at } => {
                if !self.left.contains(path) {
                    self.put_back(at, path);
                }
            }
            Step::Trashed { path, at } => {
                let at = at.clone().filter(|p| exists(p)).or_else(|| platform::find_in_trash(path, self.time));
                match at {
                    Some(at) => {
                        self.put_back(&at, path);
                        if !exists(&at) {
                            platform::left_trash(&at);
                        }
                    }
                    None if exists(path) => {}
                    None if cfg!(windows) => self.fail(Error::new(Kind::NotFound, "It is no longer in the Recycle Bin"), path),
                    None => self.fail(Error::new(Kind::NotFound, "It is no longer in the Trash"), path),
                }
            }
            Step::Wrote { path, len, time, .. } => {
                if self.left.contains(path) || self.returned.contains(path) || self.inside_whole(path) || !exists(path) {
                } else if !same(path, *len, *time) {
                    self.fail(Error::new(Kind::Unsafe, "This file changed after the operation, so it stays"), path);
                } else {
                    self.trash(path);
                }
            }
            Step::Made { path, .. } => {
                if self.whole.contains(path) {
                    self.trash(path);
                } else if !self.inside_whole(path) && exists(path) {
                    // Works only when it is empty.
                    let mode = fs::symlink_metadata(path).map_or(0, |m| platform::mode(&m));
                    if fs::remove_dir(path).is_ok() {
                        self.ctl.emptied(path, mode);
                        self.report.done += 1;
                    } else if self.new_folder {
                        self.fail(Error::new(Kind::Unsafe, "The folder is no longer empty, so it stays"), path);
                    }
                }
            }
            Step::Emptied { path, mode } => {
                if !exists(path) {
                    match make_dirs(self.ctl, path) {
                        Ok(()) => drop(platform::set_mode(path, *mode)),
                        Err(e) => self.fail(e, path),
                    }
                }
            }
            Step::Released { from, to } => {
                if exists(from) {
                    if exists(to) {
                        self.fail(occupied(), from);
                        self.left.insert(to.clone());
                    }
                } else if !exists(to) {
                    self.fail(Error::new(Kind::NotFound, "The item no longer exists"), to);
                } else {
                    if let Some(d) = from.parent() && let Err(e) = make_dirs(self.ctl, d) {
                        self.fail(e, from);
                        return Ok(());
                    }
                    let ctl = self.ctl;
                    let run = self.run.get_or_insert_with(|| ops::Run::new(ctl, &Options { conflict: Conflict::Skip, skip_errors: true, ..Options::default() }));
                    if run.transfer(to, from, true)? {
                        self.report.done += 1;
                        self.returned.insert(to.clone());
                    } else {
                        self.left.insert(to.clone());
                    }
                }
            }
            Step::Lost { .. } => {}
        }
        Ok(())
    }
    fn trash(&mut self, path: &Path) {
        self.ctl.current(&text(path));
        match platform::trash(path) {
            Ok(at) => {
                self.ctl.trashed(path, at);
                self.report.done += 1;
            }
            Err(e) => self.fail(e, path),
        }
    }
    fn put_back(&mut self, now: &Path, before: &Path) {
        self.ctl.current(&text(before));
        if !exists(now) {
            if !exists(before) {
                self.fail(Error::new(Kind::NotFound, "The item no longer exists"), now);
            }
            return;
        }
        let r = (|| {
            if let Some(d) = before.parent() {
                make_dirs(self.ctl, d)?;
            }
            // `readme` and `README` are one file on many drives.
            let case_only = platform::same_file(now, before) && now.parent() == before.parent() && text(now).to_lowercase() == text(before).to_lowercase();
            if case_only { fs::rename(now, before) } else { platform::rename_noreplace(now, before) }
                .map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { occupied() } else { e.into() })
        })();
        match r {
            Ok(()) => {
                self.ctl.moved(now, before);
                self.report.done += 1;
            }
            Err(e) => self.fail(e, before),
        }
    }
}
fn occupied() -> Error {
    Error::new(Kind::AlreadyExists, "Something else has this name now, so nothing was replaced")
}
/// Like `create_dir_all`, but remembers what was made.
pub(crate) fn make_dirs(ctl: &JobCtl, dir: &Path) -> Result<()> {
    if fs::metadata(dir).is_ok() {
        return Ok(());
    }
    if let Some(p) = dir.parent() {
        make_dirs(ctl, p)?;
    }
    fs::create_dir(dir).at(dir)?;
    crate::admin::hand_over(dir);
    ctl.made(dir);
    Ok(())
}
fn same(p: &Path, len: u64, time: i64) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir() && m.len() == len && mtime_secs(&m) == time)
}
/// Nothing in the folder but what the operation put there, as it was then.
fn untouched(dir: &Path, files: &HashMap<&Path, (u64, i64)>, folders: &HashSet<&Path>) -> bool {
    let Ok(list) = fs::read_dir(dir) else { return false };
    list.into_iter().all(|e| {
        let Ok(e) = e else { return false };
        let p = e.path();
        // Written by the system when someone looks at the folder.
        if [".DS_Store", "Thumbs.db", "desktop.ini"].iter().any(|n| e.file_name() == *n) {
            return true;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() => folders.contains(p.as_path()) && untouched(&p, files, folders),
            Ok(_) => files.get(p.as_path()).is_some_and(|(len, time)| same(&p, *len, *time)) || platform::has_companion_files(dir) && e.file_name().to_string_lossy().starts_with("._"),
            Err(_) => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks only; nothing is removed here.
    #[test]
    #[cfg(unix)]
    fn only_our_own_folders_may_be_cleared() {
        let ask = |p: &str| is_kept_folder(Path::new(p), Path::new("/data/history/kept"));
        assert!(ask("/data/history/kept/17") && ask("/Volumes/Stick/.bifold-kept/17"));
        for p in ["/data/history/kept", "/data/history/kept/x", "/data/history/17", "/other/17", "17", ".bifold-kept/17", "/a/.bifold-kept/../17", "/a/.bifold-kept/1/2", "/a/.bifold-kept"] {
            assert!(!ask(p), "{p}");
        }
    }
}
