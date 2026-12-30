//! Steps that the system refuses to an ordinary account.
//!
//! Bifold itself never runs with more rights than the person has. When a step
//! was refused and they agree, a second copy of the program starts through the
//! system's own password dialog and does just such steps. The two talk over a
//! private socket, and each makes sure who is at the other end. The helper
//! ends with Bifold, when it is told to, or after some minutes without work.
//!
//! On Windows the whole program starts again as administrator instead, which
//! is what the system is made for; see the app. It finds the refused step in a
//! note and finishes it.

use crate::error::{At, Error, Kind, Result};
use crate::job::JobCtl;
use crate::ops::{self, AttrChange, Options, Report};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};

/// One item that could not be copied or moved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Refused {
    pub source: PathBuf,
    pub target: PathBuf,
    /// Only the original is left to be removed.
    #[serde(default)]
    pub copied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Task {
    Transfer { items: Vec<Refused>, moving: bool, #[serde(default)] options: Options },
    /// For good: the Trash of an administrator is not the person's.
    Delete { paths: Vec<PathBuf> },
    /// Only on Windows, where it is the same person's Recycle Bin.
    Trash { paths: Vec<PathBuf> },
    RenameAll { pairs: Vec<(PathBuf, PathBuf)> },
    Rename { path: PathBuf, name: String },
    MakeDir { parent: PathBuf, name: String },
    MakeFile { parent: PathBuf, name: String },
    MakeLink { parent: PathBuf, name: String, target: PathBuf },
    SetAttributes { path: PathBuf, change: AttrChange },
    List { path: PathBuf },
}

fn perform(ctl: &JobCtl, t: Task) -> Result<Value> {
    let json = |v: std::result::Result<Value, serde_json::Error>| v.map_err(|e| Error::invalid(e.to_string()));
    let report = match t {
        Task::Transfer { items, moving, options } => {
            let (copied, rest): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.copied && moving);
            let pair = |v: Vec<Refused>| v.into_iter().map(|i| (i.source, i.target)).collect::<Vec<_>>();
            let mut r = if rest.is_empty() { Report::default() } else { ops::transfer_to(ctl, &pair(rest), &options, moving)? };
            r.add(ops::remove_copied(ctl, &pair(copied), &options)?);
            r
        }
        Task::Delete { paths } => ops::delete(ctl, &paths, true, &Options::default())?,
        Task::Trash { paths } => ops::delete(ctl, &paths, false, &Options::default())?,
        Task::RenameAll { pairs } => return json(serde_json::to_value(crate::tools::rename_all(pairs)?)),
        Task::Rename { path, name } => return json(serde_json::to_value(ops::rename(&path, &name)?)),
        Task::MakeDir { parent, name } => return json(serde_json::to_value(ops::make_dir(&parent, &name)?)),
        Task::MakeFile { parent, name } => return json(serde_json::to_value(ops::make_file(&parent, &name)?)),
        Task::MakeLink { parent, name, target } => return json(serde_json::to_value(ops::make_link(&parent, &name, &target)?)),
        Task::SetAttributes { path, change } => return json(serde_json::to_value(ops::set_attributes(&path, &change)?)),
        Task::List { path } => return json(serde_json::to_value(crate::listing::read_dir(&path)?)),
    };
    json(serde_json::to_value(report))
}
/// The path without links, as far as this account can see. Settled when
/// the person agrees, so that a link made later leads nowhere.
fn settled(p: &Path) -> PathBuf {
    let Some(dir) = p.parent() else { return p.into() };
    let real = dir.ancestors().find_map(|a| Some(a.canonicalize().ok()?.join(dir.strip_prefix(a).ok()?)));
    match (real, p.file_name()) {
        (Some(d), Some(n)) => plain(d).join(n),
        _ => p.into(),
    }
}
/// Windows gives such paths a beginning that few programs understand.
fn plain(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(s) = p.to_str() {
        if let Some(r) = s.strip_prefix("\\\\?\\UNC\\") {
            return format!("\\\\{r}").into();
        }
        if let Some(r) = s.strip_prefix("\\\\?\\").filter(|r| r.as_bytes().get(1) == Some(&b':')) {
            return r.into();
        }
    }
    p
}
fn settle(task: &Task) -> Task {
    let mut t = task.clone();
    match &mut t {
        Task::Transfer { items, .. } => items.iter_mut().for_each(|i| (i.source, i.target) = (settled(&i.source), settled(&i.target))),
        Task::Delete { paths } | Task::Trash { paths } => paths.iter_mut().for_each(|p| *p = settled(p)),
        Task::Rename { path, .. } | Task::SetAttributes { path, .. } => *path = settled(path),
        // The letters of network drives are unknown to an administrator.
        #[cfg(windows)]
        Task::MakeDir { parent, .. } | Task::MakeFile { parent, .. } => *parent = parent.canonicalize().map_or(parent.clone(), plain),
        Task::RenameAll { pairs } => pairs.iter_mut().for_each(|(a, b)| (*a, *b) = (settled(a), settled(b))),
        _ => {}
    }
    t
}
/// Leave these steps for the Bifold that opens again as administrator. It is
/// told where they are and their checksum, so that nobody can slip in others.
pub fn leave_note(tasks: &[Task]) -> Result<(PathBuf, String)> {
    let b = serde_json::to_vec(&tasks.iter().map(settle).collect::<Vec<_>>()).map_err(|e| Error::invalid(e.to_string()))?;
    let mut f = tempfile::Builder::new().prefix("bifold-step-").suffix(".json").tempfile()?;
    f.write_all(&b)?;
    let (_, path) = f.keep().map_err(|e| e.error)?;
    Ok((path, seal(&b)))
}
/// What was left there, once; an error if it is not what the checksum says.
pub fn take_note(path: &Path, sum: &str) -> Result<Vec<Task>> {
    let b = std::fs::read(path).at(path)?;
    if seal(&b) != sum {
        return Err(Error::new(Kind::Unsafe, "Something changed here while Bifold was working, so this step was stopped"));
    }
    let _ = std::fs::remove_file(path);
    serde_json::from_slice(&b).map_err(|e| Error::invalid(e.to_string()))
}
fn seal(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
}
/// This Bifold has the rights itself.
#[cfg(not(unix))]
pub fn run_all(ctl: &JobCtl, tasks: &[Task]) -> Result<Report> {
    let mut all = Report::default();
    for t in tasks {
        all.add(serde_json::from_value(perform(ctl, t.clone())?).unwrap_or_default());
    }
    Ok(all)
}

#[cfg(unix)]
pub use helper::*;
#[cfg(unix)]
mod helper {
    use super::*;
    use crate::job::{Action, Answer, Progress, Question};
    use crate::listing::Entry;
    use crate::{i18n, platform, t};
    use serde_json::json;
    use std::fs::{File, Metadata};
    use std::io::{BufRead, BufReader};
    use std::os::fd::AsRawFd;
    #[cfg(target_os = "macos")]
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
    use std::sync::{Arc, Mutex, TryLockError};
    use std::time::Duration;

    /// The first argument that makes the program a helper.
    pub const ARGUMENT: &str = "--admin-helper";
    const IDLE: Duration = Duration::from_secs(5 * 60);

    struct Session {
        child: Child,
        out: UnixStream,
        heard: Receiver<Value>,
    }
    impl Session {
        fn alive(&mut self) -> bool {
            matches!(self.child.try_wait(), Ok(None))
        }
        fn say(&mut self, v: Value) -> Result<()> {
            writeln!(self.out, "{v}").map_err(|_| cut_off())
        }
    }
    impl Drop for Session {
        fn drop(&mut self) {
            ON.store(false, Ordering::Relaxed);
            // The helper stops when nobody is there any more.
            let _ = self.out.shutdown(std::net::Shutdown::Both);
            for _ in 0..40 {
                if !self.alive() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    static SESSION: Mutex<Option<Session>> = Mutex::new(None);
    /// The helper has answered. Says so also while somebody holds the session.
    static ON: AtomicBool = AtomicBool::new(false);
    static SERVING: AtomicBool = AtomicBool::new(false);

    fn cut_off() -> Error {
        Error::new(Kind::Io, "The step with administrator rights was cut off")
    }
    /// This is the helper.
    pub fn serving() -> bool {
        SERVING.load(Ordering::Relaxed)
    }
    /// A helper is running, so that no password is needed.
    pub fn active() -> bool {
        match SESSION.try_lock() {
            Ok(mut s) => s.as_mut().is_some_and(Session::alive),
            // At work, or the password dialog is still open
            Err(e) => matches!(e, TryLockError::WouldBlock) && ON.load(Ordering::Relaxed),
        }
    }
    /// Give the rights back. False while something is still being done with them.
    pub fn leave() -> bool {
        SESSION.try_lock().map(|mut s| *s = None).is_ok()
    }
    /// Ask the system for the rights, which shows its password dialog.
    pub fn enter(ctl: &JobCtl) -> Result<()> {
        let mut s = lock(ctl)?;
        if !s.as_mut().is_some_and(Session::alive) {
            *s = None;
            *s = Some(start(ctl)?);
        }
        Ok(())
    }
    fn lock(ctl: &JobCtl) -> Result<std::sync::MutexGuard<'static, Option<Session>>> {
        loop {
            match SESSION.try_lock() {
                Ok(s) => return Ok(s),
                Err(TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    ctl.checkpoint()?;
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }

    /// Never asks for the rights: looking into a folder is no reason to.
    pub fn list(path: &Path) -> Result<Vec<Entry>> {
        let ctl = JobCtl::silent();
        let mut s = lock(&ctl)?;
        let s = s.as_mut().ok_or_else(cut_off)?;
        serde_json::from_value(talk(&ctl, s, &Task::List { path: path.into() })?).map_err(|_| cut_off())
    }
    pub fn run_all(ctl: &JobCtl, tasks: &[Task]) -> Result<Report> {
        let mut all = Report::default();
        for t in tasks {
            all.add(serde_json::from_value(run(ctl, t)?).unwrap_or_default());
        }
        Ok(all)
    }
    /// Do this with the rights of an administrator.
    pub fn run(ctl: &JobCtl, task: &Task) -> Result<Value> {
        run_with(ctl, task, || ())
    }
    /// `meanwhile` is for tests: what happens between agreeing and doing.
    #[doc(hidden)]
    pub fn run_with(ctl: &JobCtl, task: &Task, meanwhile: impl FnOnce()) -> Result<Value> {
        // Checked here, because the helper's home folder is another one.
        match task {
            Task::Transfer { items, moving: true, .. } => items.iter().try_for_each(|i| ops::guard_destructive(&i.source))?,
            Task::Delete { paths } => paths.iter().try_for_each(|p| ops::guard_destructive(p))?,
            Task::Rename { path, .. } => ops::guard_destructive(path)?,
            _ => {}
        }
        let task = &settle(task);
        meanwhile();
        enter(ctl)?;
        let mut guard = lock(ctl)?;
        let s = guard.as_mut().ok_or_else(cut_off)?;
        let r = talk(ctl, s, task);
        if !s.alive() {
            *guard = None;
        }
        r
    }
    fn talk(ctl: &JobCtl, s: &mut Session, task: &Task) -> Result<Value> {
        s.say(json!({ "task": task, "language": i18n::current().code }))?;
        let (mut paused, mut cancelled) = (false, false);
        loop {
            let (p, c) = ctl.wishes();
            if p != paused {
                paused = p;
                s.say(json!({ "pause": p }))?;
            }
            if c && !cancelled {
                cancelled = true;
                s.say(json!({ "cancel": true }))?;
            }
            let mut v = match s.heard.recv_timeout(Duration::from_millis(50)) {
                Ok(v) => v,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(cut_off()),
            };
            let data = v["data"].take();
            match v["event"].as_str() {
                Some("progress") => serde_json::from_value::<Progress>(data).into_iter().for_each(|p| ctl.relay(p)),
                Some("ask") => match ctl.ask(question(&data)) {
                    Ok(a) => s.say(json!({ "answer": a }))?,
                    Err(_) => {
                        cancelled = true;
                        s.say(json!({ "cancel": true }))?;
                    }
                },
                Some("done") => return Ok(data),
                Some("failed") => return Err(serde_json::from_value(data).unwrap_or_else(|_| cut_off())),
                _ => {}
            }
        }
    }
    fn question(d: &Value) -> Question {
        let s = |k: &str| d[k].as_str().unwrap_or_default().to_string();
        let kind = ["conflict", "space"].into_iter().find(|k| d["kind"] == *k).unwrap_or("error");
        Question {
            kind,
            source: s("source"),
            target: s("target"),
            source_size: d["source_size"].as_u64().unwrap_or(0),
            target_size: d["target_size"].as_u64().unwrap_or(0),
            source_mtime: d["source_mtime"].as_i64().unwrap_or(0),
            target_mtime: d["target_mtime"].as_i64().unwrap_or(0),
            message: s("message"),
            can_replace: d["can_replace"] == true,
        }
    }

    /// Tests start a helper without rights by naming it here; it can do no
    /// more than whoever set the variable.
    fn stand_in() -> Option<PathBuf> {
        std::env::var_os("BIFOLD_ADMIN_TEST").filter(|v| !v.is_empty()).map(PathBuf::from)
    }
    fn command(socket: &Path) -> Result<Command> {
        let me = std::process::id().to_string();
        if let Some(exe) = stand_in() {
            let mut c = Command::new(exe);
            c.arg(ARGUMENT).arg(socket).arg(me);
            return Ok(c);
        }
        let exe = std::env::current_exe()?;
        #[cfg(target_os = "macos")]
        {
            // The words are arguments, never part of the script.
            let mut c = Command::new("/usr/bin/osascript");
            c.args(["-e", "on run {exe, socket, me, why}"])
                .args(["-e", &format!("do shell script quoted form of exe & \" {ARGUMENT} \" & quoted form of socket & \" \" & quoted form of me with prompt why with administrator privileges")])
                .args(["-e", "end run"])
                .arg(exe).arg(socket).arg(me)
                .arg(t!("Bifold needs an administrator for a step that the system refused."));
            Ok(c)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let tool = ["/usr/bin/pkexec", "/bin/pkexec", "/usr/local/bin/pkexec"].iter().map(Path::new).find(|p| p.exists());
            let tool = tool.ok_or_else(|| Error::new(Kind::Unsupported, "This needs “pkexec”, which is part of polkit and is not installed"))?;
            let mut c = Command::new(tool);
            c.arg(exe).arg(ARGUMENT).arg(socket).arg(me);
            Ok(c)
        }
    }
    fn start(ctl: &JobCtl) -> Result<Session> {
        // Only this account may enter the folder, so nobody else can connect.
        let dir = tempfile::Builder::new().prefix("bifold").tempdir()?;
        let socket = dir.path().join("s");
        let door = UnixListener::bind(&socket).at(&socket)?;
        door.set_nonblocking(true)?;
        ctl.phase("Waiting for the administrator password");
        let mut child = command(&socket)?.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
        let out = loop {
            match door.accept() {
                Ok((s, _)) if stand_in().is_some() || peer(&s).is_some_and(|(uid, _)| uid == 0) => break s,
                Ok(_) => continue, // somebody else
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
            if let Some(end) = child.try_wait()? {
                let mut said = String::new();
                let _ = child.stderr.take().map(|mut e| std::io::Read::read_to_string(&mut e, &mut said));
                // The person closed the dialog.
                if said.contains("-128") || end.code() == Some(126) {
                    return Err(Error::cancelled());
                }
                return Err(Error::new(Kind::PermissionDenied, t!("The system did not give administrator rights. {}", said.trim())));
            }
            if let Err(e) = ctl.checkpoint() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        out.set_nonblocking(false)?;
        // If the helper dies, writing to it must fail and not end the app.
        #[cfg(target_os = "macos")]
        // SAFETY: the descriptor is open and the value is of the size given.
        unsafe {
            let on = 1i32;
            libc::setsockopt(out.as_raw_fd(), libc::SOL_SOCKET, libc::SO_NOSIGPIPE, (&raw const on).cast(), size_of::<i32>() as libc::socklen_t);
        }
        let (tell, heard) = channel();
        let input = out.try_clone()?;
        std::thread::spawn(move || {
            for l in BufReader::new(input).lines().map_while(|l| l.ok()) {
                if serde_json::from_str(&l).is_ok_and(|v: Value| tell.send(v).is_err()) {
                    return;
                }
            }
        });
        ON.store(true, Ordering::Relaxed);
        Ok(Session { child, out, heard })
    }

    /// Account and process at the other end.
    fn peer(s: &UnixStream) -> Option<(u32, i32)> {
        #[cfg(target_os = "macos")]
        {
            let (mut uid, mut gid, mut pid) = (0, 0, 0i32);
            let mut len = size_of::<i32>() as libc::socklen_t;
            // SAFETY: the descriptor is open and the outputs are live and of the right size.
            unsafe {
                (libc::getpeereid(s.as_raw_fd(), &mut uid, &mut gid) == 0
                    && libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) == 0)
                    .then_some((uid, pid))
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut c = libc::ucred { pid: 0, uid: u32::MAX, gid: 0 };
            let mut len = size_of::<libc::ucred>() as libc::socklen_t;
            // SAFETY: as above.
            (unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut c).cast(), &mut len) } == 0).then_some((c.uid, c.pid))
        }
    }

    /// The helper itself: call it first in `main`. `None` if this is no helper.
    pub fn serve() -> Option<i32> {
        let mut a = std::env::args_os().skip(1);
        if a.next()? != ARGUMENT {
            return None;
        }
        let (socket, pid) = (a.next().map(PathBuf::from), a.next().and_then(|p| p.to_str()?.parse::<i32>().ok()));
        let (Some(socket), Some(pid)) = (socket, pid) else { return Some(2) };
        SERVING.store(true, Ordering::Relaxed);
        let Ok(s) = UnixStream::connect(socket) else { return Some(1) };
        // Take orders from the Bifold that asked for this and from nobody else.
        if peer(&s).is_none_or(|(_, p)| p != pid) {
            return Some(1);
        }
        Some(attend(s).is_err() as i32)
    }
    fn attend(s: UnixStream) -> std::io::Result<()> {
        let out = Arc::new(Mutex::new(s.try_clone()?));
        let say = move |v: Value| _ = writeln!(out.lock().unwrap(), "{v}");
        let now: Arc<Mutex<Option<Arc<JobCtl>>>> = Arc::default();
        s.set_read_timeout(Some(IDLE))?;
        let (mut input, mut line, mut worker) = (BufReader::new(s), String::new(), None);
        loop {
            match input.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {}
                // Nothing to do for some time: give the rights back.
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    if now.lock().unwrap().is_none() { break } else { continue }
                }
                Err(_) => break,
            }
            let v: Value = serde_json::from_str(&line).unwrap_or_default();
            line.clear();
            let current = now.lock().unwrap().clone();
            if let Some(c) = &current {
                if let Ok(a) = serde_json::from_value::<Answer>(v["answer"].clone()) {
                    c.answer(a);
                }
                match v["pause"].as_bool() {
                    Some(true) => c.pause(),
                    Some(false) => c.resume(),
                    None => {}
                }
                if v["cancel"] == true {
                    c.cancel();
                }
                continue;
            }
            let Ok(task) = serde_json::from_value::<Task>(v["task"].clone()) else { continue };
            i18n::choose(v["language"].as_str());
            let (tell, done, say) = (say.clone(), now.clone(), say.clone());
            let ctl = Arc::new(JobCtl::new(move |e| tell(serde_json::to_value(e).unwrap_or_default())));
            *now.lock().unwrap() = Some(ctl.clone());
            worker = Some(std::thread::spawn(move || {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| perform(&ctl, task))).unwrap_or_else(|_| Err(cut_off()));
                // Before the answer, after which the next task may come at once
                *done.lock().unwrap() = None;
                say(match r {
                    Ok(v) => json!({ "event": "done", "data": v }),
                    Err(e) => json!({ "event": "failed", "data": e }),
                });
            }));
        }
        // Bifold is gone. Leave no half-written file behind.
        if let Some(c) = now.lock().unwrap().take() {
            c.answer(Answer { action: Action::Cancel, all: true });
            c.cancel();
        }
        worker.map(|w| w.join());
        Ok(())
    }
    // With these rights, a path is not enough: a hostile program could put a
    // link in its place between two steps. So the helper holds what it made
    // open, and asks the system where that really is.

    /// The thing itself, also if it is a link.
    fn hold(p: &Path) -> std::io::Result<File> {
        #[cfg(target_os = "macos")]
        let how = libc::O_SYMLINK | libc::O_NONBLOCK;
        #[cfg(not(target_os = "macos"))]
        let how = libc::O_PATH | libc::O_NOFOLLOW;
        std::fs::OpenOptions::new().read(true).custom_flags(how).open(p)
    }
    /// Where something open is, without any link on the way.
    fn place_of(f: &File) -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            let mut b = vec![0u8; libc::PATH_MAX as usize];
            // SAFETY: the descriptor is open, and the buffer has the size that the system asks for.
            if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETPATH, b.as_mut_ptr()) } != 0 {
                return None;
            }
            b.truncate(b.iter().position(|c| *c == 0)?);
            Some(PathBuf::from(std::ffi::OsString::from_vec(b)))
        }
        #[cfg(not(target_os = "macos"))]
        std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())).ok()
    }
    fn give(f: &File, uid: u32, gid: u32) {
        #[cfg(target_os = "macos")]
        // SAFETY: the descriptor is open.
        let _ = unsafe { libc::fchown(f.as_raw_fd(), uid, gid) };
        #[cfg(not(target_os = "macos"))]
        // SAFETY: the descriptor is open, and the empty name means the thing itself.
        let _ = unsafe { libc::fchownat(f.as_raw_fd(), c"".as_ptr(), uid, gid, libc::AT_EMPTY_PATH) };
    }
    /// Something made here belongs to whoever owns the folder it is in, as if
    /// they had made it; otherwise only an administrator could change it later.
    pub(crate) fn hand_over(p: &Path) {
        if serving() && platform::is_admin() && let Ok(f) = hold(p) && let Ok(m) = f.metadata() {
            // A second name would mean that it is not what was just made.
            if m.uid() == 0 && (m.is_dir() || m.nlink() == 1) {
                hand_over_open(&f);
            }
        }
    }
    /// The same for a file that has been open since it was made.
    pub(crate) fn hand_over_open(f: &File) {
        if serving() && platform::is_admin()
            && let Some(m) = place_of(f).and_then(|p| std::fs::symlink_metadata(p.parent()?).ok()) {
            give(f, m.uid(), m.gid());
        }
    }
    /// Whether what was just made at `p` is really there and not behind a link.
    pub(crate) fn in_place(p: &Path) -> Result<()> {
        if !serving() || hold(p).ok().and_then(|f| place_of(&f)).is_some_and(|at| at.parent() == p.parent()) { Ok(()) } else { Err(moved_away(p)) }
    }
    fn moved_away(p: &Path) -> Error {
        Error::new(Kind::Unsafe, "Something changed here while Bifold was working, so this step was stopped").at(p)
    }
    /// Open the file that `meta` tells about, and no other.
    pub(crate) fn open_same(p: &Path, meta: &Metadata) -> Result<File> {
        let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(p).at(p)?;
        let m = f.metadata().at(p)?;
        if m.is_file() && (m.dev(), m.ino()) == (meta.dev(), meta.ino()) { Ok(f) } else { Err(moved_away(p)) }
    }
    /// Permissions and dates of a folder, once it has been filled.
    pub(crate) fn finish_dir(from: &Path, to: &Path) {
        let dir = |p| std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY).open(p);
        if let (Ok(a), Ok(b)) = (dir(from), dir(to)) && let (Ok(m), Ok(was)) = (a.metadata(), b.metadata()) {
            platform::copy_metadata_open(&a, &b, &m);
            if platform::is_admin() {
                give(&b, was.uid(), was.gid());
            }
        }
    }
}
#[cfg(not(unix))]
pub(crate) fn hand_over(_: &std::path::Path) {}
#[cfg(not(unix))]
pub(crate) fn hand_over_open(_: &std::fs::File) {}
#[cfg(not(unix))]
pub(crate) fn in_place(_: &std::path::Path) -> crate::error::Result<()> {
    Ok(())
}
#[cfg(not(unix))]
pub(crate) fn finish_dir(_: &std::path::Path, _: &std::path::Path) {}
#[cfg(not(unix))]
pub(crate) fn open_same(p: &std::path::Path, _: &std::fs::Metadata) -> crate::error::Result<std::fs::File> {
    crate::error::At::at(std::fs::File::open(p), p)
}
#[cfg(not(unix))]
pub fn serving() -> bool {
    false
}
