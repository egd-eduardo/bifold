//! Servers and cloud storage, through a private rclone process.
//!
//! A place on a server is written `remote://Connection/folder/file`, so it fits
//! wherever a path does. rclone listens only on a socket inside a folder that
//! nobody else can enter, and its settings are encrypted with a secret that the
//! front end keeps in the system's own password store.

use crate::t;
use crate::error::{At, Error, Kind, Result};
use crate::job::{Action, JobCtl, Question};
use crate::listing::{DIR, Entry, HIDDEN, SIZE_KNOWN};
use crate::ops::{self, Conflict, Need, Options, Report, TempGuard};
use crate::platform;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[cfg(windows)]
#[path = "remote_windows.rs"]
mod windows;
#[cfg(windows)]
use windows::{Leash, connect as dial, quiet};
#[cfg(unix)]
use std::{os::unix::net::UnixStream, process::ChildStdin as Leash};
#[cfg(unix)]
fn quiet(c: &mut Command) -> &mut Command {
    c
}
#[cfg(unix)]
fn dial(p: &Path) -> std::io::Result<UnixStream> {
    UnixStream::connect(p)
}

pub const SCHEME: &str = "remote://";
/// The oldest rclone that can pin the key of an SFTP server.
const OLDEST: (u32, u32) = (1, 74);
const AT_ONCE: usize = 4;
/// Storage whose top level is made of buckets, which are not ordinary folders.
const BUCKETS: [&str; 5] = ["s3", "b2", "google cloud storage", "azureblob", "swift"];

pub fn is_remote(p: &Path) -> bool {
    p.to_str().is_some_and(|s| s.starts_with(SCHEME))
}
pub fn elsewhere() -> Error {
    Error::new(Kind::Unsupported, "This does not work on a server. Copy the items to this computer first.")
}

// ---------------------------------------------------------------- names

/// Windows cannot have some names that servers can, and would take others for
/// a drive or for a way through folders. Those characters are moved to a range
/// that nobody writes with, as WSL and Cygwin do, and back again.
const SHIFT: u32 = 0xF000;
const FORBIDDEN: &str = "<>:\"|?*\\";
fn shifted(name: &str) -> String {
    let end = name.trim_end_matches([' ', '.']).len();
    name.char_indices().map(|(i, c)| if (c as u32) < 32 || FORBIDDEN.contains(c) || i >= end { char::from_u32(SHIFT + c as u32).unwrap_or(c) } else { c }).collect()
}
fn unshifted(name: &str) -> String {
    let back = |c: char| (c as u32).checked_sub(SHIFT).filter(|n| *n < 128).map(|n| n as u8 as char);
    let end = name.trim_end_matches(|c| matches!(back(c), Some(' ' | '.'))).len();
    name.char_indices().map(|(i, c)| back(c).filter(|b| (*b as u32) < 32 || FORBIDDEN.contains(*b) || i >= end).unwrap_or(c)).collect()
}
/// A server's name for an item as this computer writes it, and the reverse.
fn to_here(name: &str) -> String {
    if cfg!(windows) { shifted(name) } else { name.into() }
}
fn to_there(name: &str) -> String {
    if cfg!(windows) { unshifted(name) } else { name.into() }
}
/// The name as the server has it, to show it.
pub fn readable(name: &str) -> String {
    to_there(name)
}
/// The same for a whole path, with `/` between its parts.
fn all_here(rel: &str) -> String {
    rel.split('/').map(to_here).collect::<Vec<_>>().join("/")
}
fn unusable() -> Error {
    Error::invalid("Windows cannot use this name")
}
/// Between the parts of a path. On Windows, `Path` writes its own.
fn is_separator(c: char) -> bool {
    c == '/' || cfg!(windows) && c == '\\'
}
/// `Path::join` for places on servers, the same on every system.
pub fn join(p: &Path, name: &str) -> PathBuf {
    let s = p.to_string_lossy();
    PathBuf::from(format!("{}{}{name}", s, if s.ends_with('/') { "" } else { "/" }))
}

// ---------------------------------------------------------------- rclone

struct Setup {
    program: PathBuf,
    dir: PathBuf,
    secret: String,
}
struct Server {
    child: Mutex<Child>,
    /// Closing this ends rclone, also when this process is killed.
    leash: Mutex<Option<Leash>>,
    /// Holds the socket.
    dir: tempfile::TempDir,
    /// Kind and starting folder of each connection.
    known: Mutex<Option<HashMap<String, (String, String)>>>,
}
static SETUP: Mutex<Option<Setup>> = Mutex::new(None);
static SERVER: Mutex<Option<Arc<Server>>> = Mutex::new(None);

/// Say which rclone to use and where its settings live. Nothing starts yet.
pub fn configure(program: PathBuf, dir: PathBuf, secret: String) -> Result<String> {
    let out = quiet(&mut Command::new(&program)).arg("version").stdin(Stdio::null()).output().at(&program)?;
    let text = String::from_utf8_lossy(&out.stdout);
    let version = text.lines().next().unwrap_or("").trim_start_matches("rclone v").to_string();
    let mut n = version.split(['.', '-']).map(|p| p.parse().unwrap_or(0));
    if (n.next().unwrap_or(0), n.next().unwrap_or(0)) < OLDEST {
        return Err(Error::new(Kind::Unsupported, t!("rclone {}.{} or newer is needed", OLDEST.0, OLDEST.1)).at(&program));
    }
    if secret.len() < 16 {
        return Err(Error::invalid("The secret is too short"));
    }
    *SETUP.lock().unwrap() = Some(Setup { program, dir, secret });
    stop();
    Ok(version)
}
/// End the rclone process; it starts again when it is needed.
pub fn stop() {
    let old = SERVER.lock().unwrap().take();
    drop(old);
}
impl Drop for Server {
    fn drop(&mut self) {
        // The shell ends rclone, then itself. Killing the shell would leave rclone behind.
        self.leash.lock().unwrap().take();
        let _ = self.child.lock().unwrap().wait();
    }
}

/// rclone keeps a file encrypted but does not start one that way, so do that
/// before anything secret goes in, and never carry on without.
fn encrypted_settings(s: &Setup) -> Result<PathBuf> {
    let file = s.dir.join("connections.conf");
    let locked = || fs::read(&file).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(|l| l.starts_with("RCLONE_ENCRYPT_V")));
    if !locked() {
        // It prints the secret from its surroundings, so that no command line shows it.
        #[cfg(unix)]
        let print = "/usr/bin/printenv BIFOLD_SECRET";
        #[cfg(windows)]
        let print = format!("\"{}\" /d /c echo %BIFOLD_SECRET%", windows::system("cmd.exe").display());
        let _ = quiet(&mut Command::new(&s.program))
            .args(["config", "encryption", "set", "--password-command", print.as_ref(), "--config"])
            .arg(&file)
            .env("BIFOLD_SECRET", &s.secret)
            // No pipe: another program that starts at this moment could inherit it and keep us waiting.
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !locked() {
            return Err(Error::new(Kind::Unsafe, "The sign-in details could not be protected, so connections are switched off").at(&file));
        }
    }
    Ok(file)
}

const SERVE: [&str; 9] = ["--contimeout", "15s", "--timeout", "60s", "--low-level-retries", "3", "--ask-password=false", "--use-json-log=false", "--rc-no-auth"];
#[cfg(unix)]
fn begin(s: &Setup, file: &Path, dir: &Path) -> Result<(Child, Leash)> {
    let mut child = Command::new("/bin/sh")
        // The shell outlives neither us nor its use: `read` returns once our end closes.
        .args(["-c", "d=$1; shift; \"$@\" </dev/null >/dev/null 2>&1 & p=$!; read -r _; kill $p; wait $p; rm -f \"$d/s\"; rmdir \"$d\"", "sh"])
        .arg(dir)
        .arg(&s.program)
        .args(["rcd", "--rc-addr"])
        .arg(format!("unix://{}", dir.join("s").display()))
        .arg("--config")
        .arg(file)
        .args(SERVE)
        .env("RCLONE_CONFIG_PASS", &s.secret)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let leash = child.stdin.take().ok_or_else(|| Error::new(Kind::Io, "rclone could not be started"))?;
    Ok((child, leash))
}
#[cfg(windows)]
fn begin(s: &Setup, file: &Path, dir: &Path) -> Result<(Child, Leash)> {
    let mut child = quiet(&mut Command::new(&s.program))
        .args(["rcd", "--rc-addr"])
        .arg(format!("unix://{}", dir.join("s").display()))
        .arg("--config")
        .arg(file)
        .args(SERVE)
        .env("RCLONE_CONFIG_PASS", &s.secret)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    match Leash::new(&child) {
        Ok(l) => Ok((child, l)),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(e.into())
        }
    }
}
fn launch() -> Result<Server> {
    let setup = SETUP.lock().unwrap();
    let s = setup.as_ref().ok_or_else(|| Error::new(Kind::Unsupported, "Connections to servers are not set up yet"))?;
    let (mut own, mut temporary) = (fs::DirBuilder::new(), tempfile::Builder::new());
    own.recursive(true);
    temporary.prefix("bifold-");
    // On Windows, both are below folders that belong to this person alone.
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        own.mode(0o700);
        temporary.permissions(fs::Permissions::from_mode(0o700));
    }
    own.create(&s.dir).at(&s.dir)?;
    let file = encrypted_settings(s)?;
    let dir = temporary.tempdir()?;
    let socket = dir.path().join("s");
    let (child, leash) = begin(s, &file, dir.path())?;
    let server = Server { child: Mutex::new(child), leash: Mutex::new(Some(leash)), dir, known: Mutex::new(None) };
    let start = Instant::now();
    while dial(&socket).is_err() {
        if start.elapsed() > Duration::from_secs(15) || server.child.lock().unwrap().try_wait()?.is_some() {
            return Err(Error::new(Kind::Io, "rclone did not start"));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(server)
}

fn server() -> Result<Arc<Server>> {
    let mut s = SERVER.lock().unwrap();
    if let Some(s) = &*s {
        return Ok(s.clone());
    }
    let new = Arc::new(launch()?);
    *s = Some(new.clone());
    Ok(new)
}

impl Server {
    /// Whether it went well, and the answer.
    fn exchange(&self, command: &str, body: &[u8]) -> std::io::Result<(bool, Vec<u8>)> {
        let mut c = dial(&self.dir.path().join("s"))?;
        write!(c, "POST /{command} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len())?;
        c.write_all(body)?;
        answer(&mut std::io::BufReader::new(c))
    }
}
/// Read one answer by the length that it states. Its end must not be told from
/// the other side closing: Windows sometimes loses that signal on these sockets,
/// and the wait would never end.
fn answer(r: &mut dyn std::io::BufRead) -> std::io::Result<(bool, Vec<u8>)> {
    use std::io::{BufRead, Read};
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let line = |r: &mut dyn BufRead| -> std::io::Result<String> {
        let mut s = String::new();
        r.take(64 << 10).read_line(&mut s)?;
        s.strip_suffix("\r\n").map(String::from).ok_or_else(bad)
    };
    let ok = line(r)?.split(' ').nth(1) == Some("200");
    let (mut length, mut chunked) = (None, false);
    loop {
        let l = line(r)?.to_ascii_lowercase();
        match l.split_once(':').map(|(k, v)| (k, v.trim())) {
            Some(("content-length", v)) => length = Some(v.parse::<u64>().map_err(|_| bad())?),
            Some(("transfer-encoding", v)) => chunked = v == "chunked",
            None if l.is_empty() => break,
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut piece = |r: &mut dyn BufRead, n: u64| if r.take(n).read_to_end(&mut out)? as u64 == n { Ok(()) } else { Err(bad()) };
    if !chunked {
        piece(r, length.ok_or_else(bad)?)?;
        return Ok((ok, out));
    }
    loop {
        let n = u64::from_str_radix(line(r)?.split(';').next().unwrap_or("").trim(), 16).map_err(|_| bad())?;
        piece(r, n)?;
        if !line(r)?.is_empty() {
            return Err(bad());
        }
        if n == 0 {
            return Ok((ok, out));
        }
    }
}

/// One request to rclone. Blocks until it is answered.
fn call(command: &str, args: Value) -> Result<Value> {
    let s = server()?;
    let (ok, raw) = s.exchange(command, args.to_string().as_bytes()).map_err(|_| {
        // It ended by itself; the next request starts a new one.
        let mut now = SERVER.lock().unwrap();
        if now.as_ref().is_some_and(|n| Arc::ptr_eq(n, &s)) {
            *now = None;
        }
        Error::new(Kind::Io, "The connection was interrupted. Try again.")
    })?;
    let v: Value = serde_json::from_slice(&raw).map_err(|e| Error::new(Kind::Io, t!("rclone's answer was not understood: {}", e)))?;
    if ok { Ok(v) } else { Err(explain(v["error"].as_str().unwrap_or("Unknown error"))) }
}

/// Like `call`, but stops when the job is cancelled.
fn call_for(ctl: &JobCtl, command: &str, mut args: Value) -> Result<Value> {
    let group = new_group();
    args["_group"] = json!(group);
    let (tx, rx) = mpsc::channel();
    let c = command.to_string();
    std::thread::spawn(move || tx.send(call(&c, args)));
    loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(r) => return r,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Err(e) = ctl.checkpoint() {
                    let _ = call("job/stopgroup", json!({ "group": group }));
                    return Err(e);
                }
            }
            Err(_) => return Err(Error::new(Kind::Io, "Internal error")),
        }
    }
}
fn new_group() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!("bifold-{}", N.fetch_add(1, Ordering::Relaxed))
}

fn explain(e: &str) -> Error {
    if std::env::var_os("BIFOLD_TRACE").is_some() {
        eprintln!("rclone: {e}");
    }
    let l = e.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    let (kind, m) = if has(&["knownhosts", "host key"]) {
        (Kind::Unsafe, "The server's identity has changed since you first connected, so nothing was sent. If its owner confirms the change, remove the connection and add it again.")
    } else if has(&["unable to authenticate", "invalidaccesskeyid", "signaturedoesnotmatch", "401 ", "login incorrect", "530 ", "nt_status_logon_failure"]) {
        (Kind::PermissionDenied, "The server did not accept the sign-in details")
    } else if has(&["invalid_grant", "token expired", "couldn't fetch token", "empty token"]) {
        (Kind::PermissionDenied, "The sign-in has expired. Remove the connection and add it again.")
    } else if has(&["no such host", "connection refused", "i/o timeout", "network is unreachable", "no route to host", "couldn't connect", "actively refused it", "unreachable network", "unreachable host", "did not properly respond"]) {
        (Kind::Io, "The server cannot be reached")
    } else if has(&["permission denied", "accessdenied", "403 "]) {
        (Kind::PermissionDenied, "Permission denied by the server")
    } else if has(&["directory not found", "object not found", "nosuchbucket", "nosuchkey"]) {
        (Kind::NotFound, "The item no longer exists")
    } else if has(&["context canceled"]) {
        return Error::cancelled();
    } else if has(&["no space left", "not enough space on the disk", "quota", "insufficient storage"]) {
        (Kind::NoSpace, "There is not enough free space")
    } else {
        return Error::new(Kind::Io, t!("The server reported: {}", e));
    };
    Error::new(kind, m)
}

// ---------------------------------------------------------------- places

/// A place that rclone can reach: on a server, or a file on this computer.
#[derive(Debug, Clone)]
struct Spot {
    name: String,
    kind: String,
    base: String,
    /// Path below the connection's starting folder.
    rel: String,
}

/// Kind and starting folder of a connection. No lock is held while rclone works.
fn known(name: &str) -> Result<(String, String)> {
    let s = server()?;
    let get = |k: &HashMap<String, (String, String)>| k.get(name).cloned();
    let missing = || Error::new(Kind::NotFound, t!("There is no connection named “{}”", name));
    if let Some(c) = s.known.lock().unwrap().as_ref().and_then(get) {
        return Ok(c);
    }
    let v = call("config/dump", json!({}))?;
    let text = |c: &Value, k: &str| c[k].as_str().unwrap_or("").to_string();
    let k: HashMap<_, _> = v.as_object().into_iter().flatten().map(|(n, c)| (n.clone(), (text(c, "type"), text(c, "bifold_folder")))).collect();
    let found = get(&k);
    // Keep a complete answer only: a connection may have been added meanwhile.
    if found.is_some() {
        *s.known.lock().unwrap() = Some(k);
    }
    found.ok_or_else(missing)
}
fn forget() {
    let s = SERVER.lock().unwrap().clone();
    if let Some(s) = s {
        *s.known.lock().unwrap() = None;
    }
}

impl Spot {
    fn new(p: &Path) -> Result<Self> {
        let s = p.to_str().and_then(|s| s.strip_prefix(SCHEME)).ok_or_else(|| Error::invalid("Not a place on a server").at(p))?;
        let mut parts = s.split(is_separator).filter(|p| !p.is_empty()).map(to_there);
        let name = parts.next().ok_or_else(|| Error::new(Kind::Unsupported, "Open a connection first").at(p))?;
        let rel: Vec<String> = parts.collect();
        if rel.iter().any(|p| matches!(p.as_str(), "." | "..")) {
            return Err(Error::invalid("This is not a valid path").at(p));
        }
        let (kind, base) = known(&name).at(p)?;
        Ok(Self { name, kind, base, rel: rel.join("/") })
    }
    fn fs(&self) -> String {
        format!("{}:{}", self.name, self.base)
    }
    /// The same place with links left out, so that nothing behind one is touched.
    fn no_links(&self) -> String {
        if self.has_links() { format!("{},skip_links=true:{}", self.name, self.base) } else { self.fs() }
    }
    fn has_links(&self) -> bool {
        self.kind == "sftp"
    }
    fn has_buckets(&self) -> bool {
        BUCKETS.contains(&self.kind.as_str())
    }
    fn at(&self, rel: &str) -> Self {
        let rel = match (self.rel.as_str(), rel) {
            (a, "") => a.to_string(),
            ("", b) => b.to_string(),
            (a, b) => format!("{a}/{b}"),
        };
        Self { rel, ..self.clone() }
    }
    fn path(&self) -> PathBuf {
        PathBuf::from(format!("{SCHEME}{}{}{}", self.name, if self.rel.is_empty() { "" } else { "/" }, all_here(&self.rel)))
    }
    fn args(&self) -> Value {
        json!({ "fs": self.fs(), "remote": self.rel })
    }
    fn stat_in(&self, fs: String) -> Result<Option<Item>> {
        if self.rel.is_empty() {
            return Ok(Some(Item { rel: String::new(), dir: true, size: 0, mtime: 0 }));
        }
        let v = match call("operations/stat", json!({ "fs": fs, "remote": self.rel, "opt": { "noMimeType": true } })) {
            Err(e) if e.kind == Kind::NotFound => return Ok(None),
            r => r.at(self.path())?,
        };
        Ok((!v["item"].is_null()).then(|| Item { rel: String::new(), ..item(&v["item"]) }))
    }
    fn stat(&self) -> Result<Option<Item>> {
        self.stat_in(self.fs())
    }
    /// What is here, refusing links: working on one would reach what it points to.
    fn own(&self) -> Result<Item> {
        let i = self.stat()?.ok_or_else(|| Error::new(Kind::NotFound, "The item no longer exists").at(self.path()))?;
        if self.has_links() && self.stat_in(self.no_links())?.is_none() {
            return Err(link(&self.path()));
        }
        Ok(i)
    }
    /// Refuse what must not be moved, renamed or deleted as a whole.
    fn guard(&self) -> Result<()> {
        if self.rel.is_empty() {
            return Err(Error::new(Kind::Unsafe, "A connection as a whole cannot be changed this way").at(self.path()));
        }
        if self.base.trim_matches('/').is_empty() && !self.rel.contains('/') && self.has_buckets() {
            return Err(Error::new(Kind::Unsafe, "Buckets can only be changed with the provider's own tools").at(self.path()));
        }
        Ok(())
    }
}
fn link(p: &Path) -> Error {
    Error::new(Kind::Unsupported, "This is a link on the server. Links are left as they are.").at(p)
}

/// Something in a tree, with its path relative to the tree's root.
#[derive(Debug, Clone)]
struct Item {
    rel: String,
    dir: bool,
    /// Negative if the server cannot tell, as for Google documents.
    size: i64,
    mtime: i64,
}
fn item(v: &Value) -> Item {
    let mtime = v["ModTime"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map_or(0, |t| t.timestamp());
    Item { rel: v["Path"].as_str().unwrap_or("").into(), dir: v["IsDir"].as_bool().unwrap_or(false), size: v["Size"].as_i64().unwrap_or(-1), mtime }
}
fn list_in(ctl: &JobCtl, fs: String, rel: &str, recurse: bool) -> Result<Vec<Item>> {
    let v = call_for(ctl, "operations/list", json!({
        "fs": fs, "remote": rel, "opt": { "recurse": recurse, "noMimeType": true },
        // Without this some servers need one more request for every file.
        "_config": { "UseServerModTime": true },
    }))?;
    Ok(v["list"].as_array().into_iter().flatten().map(item).collect())
}

/// The contents of a folder for a panel. `remote://` itself lists the connections.
pub fn list(p: &Path) -> Result<Vec<Entry>> {
    if p.to_str().is_some_and(|s| s.trim_end_matches('/') == SCHEME.trim_end_matches('/')) {
        return Ok(connections()?.into_iter().map(|c| Entry { name: c.name, flags: DIR, ..Entry::default() }).collect());
    }
    let s = Spot::new(p)?;
    let items = list_in(&JobCtl::silent(), s.fs(), &s.rel, false).at(p)?;
    Ok(items
        .into_iter()
        .filter_map(|i| {
            let name = i.rel.rsplit('/').next().filter(|n| !n.is_empty()).map(to_here)?;
            let mut flags = if i.dir { DIR } else { 0 };
            if !i.dir && i.size >= 0 {
                flags |= SIZE_KNOWN;
            }
            if name.starts_with('.') {
                flags |= HIDDEN;
            }
            Some(Entry { size: if i.dir { 0 } else { i.size.max(0) as u64 }, mtime: i.mtime, name, flags, ..Entry::default() })
        })
        .collect())
}

/// Everything below a folder, parents first, and the links that were left out.
fn walk(ctl: &JobCtl, s: &Spot) -> Result<(Vec<Item>, Vec<PathBuf>)> {
    let strip = |mut i: Item| -> Result<Item> {
        if !s.rel.is_empty() {
            i.rel = i.rel.strip_prefix(&s.rel).and_then(|r| r.strip_prefix('/')).unwrap_or(&i.rel).to_string();
        }
        // These names become paths on this computer, so none may lead elsewhere.
        if i.rel.split('/').any(|n| matches!(n, "" | "." | "..")) {
            return Err(Error::new(Kind::Unsafe, "The server sent an invalid file name").at(s.path()));
        }
        Ok(i)
    };
    let (mut out, mut links) = (Vec::new(), Vec::new());
    if s.has_links() {
        let mut stack = vec![s.rel.clone()];
        while let Some(dir) = stack.pop() {
            let real: HashSet<String> = list_in(ctl, s.no_links(), &dir, false)?.into_iter().map(|i| i.rel).collect();
            for i in list_in(ctl, s.fs(), &dir, false)? {
                if !real.contains(&i.rel) {
                    links.push(Spot { rel: i.rel, ..s.clone() }.path());
                    continue;
                }
                if i.dir {
                    stack.push(i.rel.clone());
                }
                out.push(strip(i)?);
            }
        }
    } else {
        for i in list_in(ctl, s.fs(), &s.rel, true)? {
            out.push(strip(i)?);
        }
    }
    out.sort_by(|a, b| a.rel.split('/').cmp(b.rel.split('/')));
    Ok((out, links))
}
pub fn measure(ctl: &JobCtl, p: &Path) -> Result<(u64, u64)> {
    let s = Spot::new(p)?;
    let i = s.own()?;
    if !i.dir {
        return Ok((1, i.size.max(0) as u64));
    }
    let all = walk(ctl, &s).at(p)?.0;
    Ok((all.len() as u64 + 1, all.iter().filter(|i| !i.dir).map(|i| i.size.max(0) as u64).sum()))
}

// ---------------------------------------------------------------- changes

pub fn delete(ctl: &JobCtl, paths: &[PathBuf], opts: &Options) -> Result<Report> {
    let spots = paths.iter().map(|p| Spot::new(p).and_then(|s| s.guard().map(|_| s))).collect::<Result<Vec<_>>>()?;
    ctl.totals(paths.len() as u64, 0);
    ctl.phase("Deleting");
    let mut run = ops::Run::new(ctl, opts);
    for s in &spots {
        let p = s.path();
        ctl.current(&p.to_string_lossy());
        let ok = run.guarded(&p, &p, |_| {
            if !s.own()?.dir {
                return call_for(ctl, "operations/deletefile", s.args()).map(drop);
            }
            if s.has_links()
                && let Some(l) = walk(ctl, s)?.1.first()
            {
                return Err(Error::new(Kind::Unsupported, "This folder contains a link. Nothing in it was deleted.").at(l));
            }
            call_for(ctl, "operations/purge", json!({ "fs": s.no_links(), "remote": s.rel })).map(drop)
        })?;
        run.report.done += ok.is_some() as u64;
        ctl.tick(1, 0);
    }
    ctl.flush();
    Ok(run.report)
}

pub fn rename(p: &Path, name: &str) -> Result<PathBuf> {
    ops::validate_name(name)?;
    let target = p.with_file_name(name);
    let (from, to) = (Spot::new(p)?, Spot::new(&target)?);
    from.guard()?;
    if from.rel != to.rel {
        relocate(&JobCtl::silent(), &from, &to)?;
    }
    Ok(to.path())
}
/// Move within one connection, without the data passing through this computer
/// where the server can do that. `to` must not exist.
fn relocate(ctl: &JobCtl, from: &Spot, to: &Spot) -> Result<()> {
    let i = from.own()?;
    // For whole folders, rclone on Windows takes this for a way through folders.
    if cfg!(windows) && i.dir && (from.rel.contains('\\') || to.rel.contains('\\')) {
        return Err(unusable().at(from.path()));
    }
    if to.stat()?.is_some() {
        return Err(Error::new(Kind::AlreadyExists, "An item with this name already exists").at(to.path()));
    }
    let r = if i.dir {
        let sub = |s: &Spot| format!("{}{}{}", s.fs(), if s.base.is_empty() || s.base.ends_with('/') { "" } else { "/" }, s.rel);
        call_for(ctl, "sync/move", json!({ "srcFs": sub(from), "dstFs": sub(to), "createEmptySrcDirs": true, "deleteEmptySrcDirs": true }))
    } else {
        call_for(ctl, "operations/movefile", json!({ "srcFs": from.fs(), "srcRemote": from.rel, "dstFs": to.fs(), "dstRemote": to.rel }))
    };
    r.at(from.path())?;
    // Storage without real folders keeps the old one, empty. This fails if anything is left in it.
    if i.dir && from.stat()?.is_some() {
        call("operations/rmdir", from.args()).at(from.path())?;
    }
    Ok(())
}
pub fn make_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    let parts: Vec<_> = name.split(is_separator).collect();
    parts.iter().try_for_each(|n| ops::validate_name(n))?;
    let p = join(parent, &parts.join("/"));
    let s = Spot::new(&p)?;
    if s.stat()?.is_some() {
        return Err(Error::new(Kind::AlreadyExists, "An item with this name already exists").at(&p));
    }
    call("operations/mkdir", s.args()).at(&p)?;
    Ok(p)
}
pub fn make_file(parent: &Path, name: &str) -> Result<PathBuf> {
    ops::validate_name(name)?;
    let p = join(parent, name);
    let s = Spot::new(&p)?;
    if s.stat()?.is_some() {
        return Err(Error::new(Kind::AlreadyExists, "An item with this name already exists").at(&p));
    }
    let empty = tempfile::NamedTempFile::new()?;
    copy_file(&Side::Here(empty.path().into()), &Side::There(s), &new_group()).at(&p)?;
    Ok(p)
}

// ---------------------------------------------------------------- transfers

#[derive(Debug, Clone)]
enum Side {
    Here(PathBuf),
    There(Spot),
}
impl Side {
    fn new(p: &Path) -> Result<Self> {
        if is_remote(p) { Spot::new(p).map(Self::There) } else { Ok(Self::Here(p.into())) }
    }
    fn at(&self, rel: &str) -> Self {
        match self {
            Self::Here(p) if rel.is_empty() => Self::Here(p.clone()),
            Self::Here(p) => {
                let mut p = p.clone();
                p.extend(rel.split('/').map(to_here));
                Self::Here(p)
            }
            Self::There(s) => Self::There(s.at(rel)),
        }
    }
    fn path(&self) -> PathBuf {
        match self {
            Self::Here(p) => p.clone(),
            Self::There(s) => s.path(),
        }
    }
    fn args(&self) -> Result<(String, String)> {
        match self {
            Self::Here(p) => {
                let s = p.to_str().ok_or_else(|| Error::invalid("This name cannot be sent to a server").at(p))?;
                #[cfg(windows)]
                return split_drive(p).filter(|_| !s.contains('\0')).ok_or_else(|| Error::invalid("An absolute path is required").at(p));
                #[cfg(unix)]
                Ok(("/".into(), s.trim_start_matches('/').into()))
            }
            Self::There(s) => Ok((s.fs(), s.rel.clone())),
        }
    }
    fn stat(&self) -> Result<Option<Item>> {
        match self {
            Self::Here(p) => match fs::symlink_metadata(p) {
                Ok(m) => Ok(Some(Item { rel: String::new(), dir: m.is_dir(), size: m.len() as i64, mtime: ops::mtime_secs(&m) })),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(Error::from(e).at(p)),
            },
            Self::There(s) => s.stat(),
        }
    }
    /// The item and everything below it. Links are reported, not followed.
    fn tree(&self, ctl: &JobCtl, report: &mut Report) -> Result<Vec<Item>> {
        let mut out = Vec::new();
        match self {
            Self::There(s) => {
                let root = s.own()?;
                let dir = root.dir;
                out.push(root);
                if dir {
                    let (items, links) = walk(ctl, s).at(s.path())?;
                    out.extend(items);
                    report.errors.extend(links.iter().map(|l| link(l)));
                }
            }
            Self::Here(root) => {
                let mut stack = vec![(root.clone(), String::new())];
                while let Some((p, rel)) = stack.pop() {
                    ctl.checkpoint()?;
                    let m = fs::symlink_metadata(&p).at(&p)?;
                    if !m.is_dir() && !m.is_file() {
                        report.errors.push(Error::new(Kind::Unsupported, "Links and special files are not copied to servers").at(&p));
                        continue;
                    }
                    if m.is_dir() {
                        for e in fs::read_dir(&p).at(&p)? {
                            let e = e.at(&p)?;
                            let Some(n) = e.file_name().to_str().map(to_there).filter(|n| *to_here(n) == *e.file_name()) else {
                                report.errors.push(Error::invalid("This name cannot be sent to a server").at(e.path()));
                                continue;
                            };
                            stack.push((e.path(), if rel.is_empty() { n } else { format!("{rel}/{n}") }));
                        }
                    }
                    out.push(Item { rel, dir: m.is_dir(), size: m.len() as i64, mtime: ops::mtime_secs(&m) });
                }
                out.sort_by(|a, b| a.rel.split('/').cmp(b.rel.split('/')));
            }
        }
        Ok(out)
    }
}

/// How rclone names a place on this computer: the drive or shared folder, and
/// what is below it. The names are ours already, so rclone must not adapt them.
#[cfg(windows)]
fn split_drive(p: &Path) -> Option<(String, String)> {
    use std::path::{Component, Prefix};
    let mut c = p.components();
    let Some(Component::Prefix(x)) = c.next() else { return None };
    let root = match x.kind() {
        Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:/", d as char),
        Prefix::UNC(s, d) | Prefix::VerbatimUNC(s, d) => format!("//{}/{}/", s.to_str()?, d.to_str()?),
        _ => return None,
    };
    if c.next() != Some(Component::RootDir) {
        return None;
    }
    let rest = c.map(|c| if let Component::Normal(n) = c { n.to_str() } else { None }).collect::<Option<Vec<_>>>()?;
    Some((format!(":local,encoding=Raw:{root}"), rest.join("/")))
}

struct Task {
    from: Side,
    to: Side,
    item: Item,
    replace: bool,
}
#[derive(Default)]
struct Plan {
    tasks: Vec<Task>,
    /// Folders to create, parents first.
    dirs: Vec<Side>,
    /// Folders that a move leaves empty, parents first.
    leave: Vec<Side>,
    done: u64,
}

/// Copy or move where at least one side is on a server. Every question is asked
/// before the first byte is sent.
pub fn transfer(ctl: &JobCtl, pairs: &[(PathBuf, PathBuf)], opts: &Options, moving: bool) -> Result<Report> {
    ctl.phase("Preparing");
    let (mut report, mut plan, mut opts) = (Report::default(), Plan::default(), opts.clone());
    for (s, d) in pairs {
        ctl.current(&s.to_string_lossy());
        if let Err(e) = prepare(ctl, s, d, &mut opts, moving, &mut plan, &mut report) {
            if e.is_cancelled() {
                return Err(e);
            }
            report.errors.push(e.at(s));
        }
    }
    let bytes = |t: &Task| t.item.size.max(0) as u64;
    if !opts.skip_errors {
        let mut needs: BTreeMap<PathBuf, u64> = BTreeMap::new();
        for t in &plan.tasks {
            if let Side::Here(p) = &t.to {
                let dir = p.ancestors().skip(1).find(|p| p.is_dir()).unwrap_or(p);
                *needs.entry(dir.into()).or_default() += bytes(t);
            }
        }
        for (dir, bytes) in needs {
            Need { dir, bytes }.check(ctl, platform::free_space)?;
        }
    }
    ctl.totals(plan.tasks.len() as u64 + plan.done, plan.tasks.iter().map(bytes).sum());
    ctl.phase(if moving { "Moving" } else { "Copying" });
    ctl.tick(plan.done, 0);
    report.done += plan.done;
    for d in &plan.dirs {
        ctl.checkpoint()?;
        let r = match d {
            Side::Here(p) => fs::create_dir_all(p).at(p),
            Side::There(s) => call("operations/mkdir", s.args()).map(drop).at(s.path()),
        };
        if let Err(e) = r {
            report.errors.push(e);
        }
    }
    let result = run(ctl, &plan.tasks, moving, &mut report);
    if moving && result.is_ok() {
        for d in plan.leave.iter().rev() {
            // Only ever removes empty folders; whatever stayed behind keeps its own.
            let r = match d {
                Side::Here(p) => fs::remove_dir(p).at(p),
                Side::There(s) => call("operations/rmdir", json!({ "fs": s.no_links(), "remote": s.rel })).map(drop).at(s.path()),
            };
            if let (Err(e), true) = (r, report.errors.is_empty() && report.skipped == 0) {
                report.errors.push(e);
            }
        }
    }
    ctl.flush();
    result.map(|_| report)
}

fn prepare(ctl: &JobCtl, src: &Path, dst: &Path, opts: &mut Options, moving: bool, plan: &mut Plan, report: &mut Report) -> Result<()> {
    let (from, to) = (Side::new(src)?, Side::new(dst)?);
    if let (Side::There(a), Side::There(b)) = (&from, &to)
        && a.name == b.name
    {
        if a.rel == b.rel {
            return Err(Error::invalid("Source and destination are the same item"));
        }
        if format!("{}/", b.rel).starts_with(&format!("{}/", a.rel)) {
            return Err(Error::invalid("A folder cannot be placed inside itself"));
        }
    }
    match &from {
        Side::There(s) if moving => s.guard()?,
        _ => {}
    }
    let there = to.stat()?;
    if let (true, None, Side::There(a), Side::There(b)) = (moving, &there, &from, &to)
        && a.name == b.name
    {
        relocate(ctl, a, b)?;
        plan.done += 1;
        return Ok(());
    }
    let items = from.tree(ctl, report)?;
    let mut exists: HashMap<String, Item> = HashMap::new();
    if let Some(i) = there {
        if i.dir {
            let mut ignored = Report::default();
            match &to {
                Side::There(s) => exists.extend(walk(ctl, s)?.0.into_iter().map(|i| (i.rel.clone(), i))),
                Side::Here(_) => {
                    // A link at the destination counts as something that is in the way.
                    exists.extend(to.tree(ctl, &mut ignored)?.into_iter().map(|i| (i.rel.clone(), i)));
                    for e in ignored.errors {
                        if let Some(rel) = e.path.as_deref().and_then(|p| Some(Path::new(p).strip_prefix(dst).ok()?.to_str()?.split(is_separator).map(to_there).collect::<Vec<_>>().join("/"))) {
                            exists.insert(rel.clone(), Item { rel, dir: false, size: 0, mtime: 0 });
                        }
                    }
                }
            }
        }
        exists.insert(String::new(), i);
    }
    // Where each source folder goes; missing means it was skipped.
    let mut placed: HashMap<String, String> = HashMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    let has_files: HashSet<&str> = items.iter().filter(|i| !i.dir).filter_map(|i| i.rel.rsplit_once('/').map(|p| p.0).or(Some(""))).collect();
    for i in &items {
        let mut rel = match i.rel.rsplit_once('/') {
            Some((parent, name)) => match placed.get(parent) {
                Some(p) if p.is_empty() => name.to_string(),
                Some(p) => format!("{p}/{name}"),
                None => continue,
            },
            None if i.rel.is_empty() => String::new(),
            None => match placed.get("") {
                Some(p) if p.is_empty() => i.rel.clone(),
                Some(p) => format!("{p}/{}", i.rel),
                None => continue,
            },
        };
        if moving && i.size < 0 && !i.dir {
            report.errors.push(Error::new(Kind::Unsupported, "Online documents can be copied, but not moved").at(from.at(&i.rel).path()));
            continue;
        }
        // Such as "aux", which no program expects as a file on Windows
        if cfg!(windows)
            && let Side::Here(p) = to.at(&rel)
            && !p.file_name().and_then(|n| n.to_str()).is_some_and(ops::windows_safe)
        {
            report.errors.push(unusable().at(from.at(&i.rel).path()));
            continue;
        }
        let mut replace = false;
        if let Some(old) = exists.get(&rel).filter(|o| !(o.dir && i.dir)) {
            match decide(ctl, opts, &from.at(&i.rel).path(), i, &to.at(&rel).path(), old)? {
                Choice::Skip => {
                    report.skipped += 1;
                    continue;
                }
                Choice::Replace => replace = true,
                Choice::KeepBoth if rel.is_empty() => {
                    // The whole item gets a new name, next to the one that is there.
                    let name = dst.file_name().unwrap_or_default().to_string_lossy();
                    let to = dst.with_file_name(free_name(&name, i.dir, |n| Ok(Side::new(&dst.with_file_name(n))?.stat()?.is_some()))?);
                    let mut quiet = opts.clone();
                    return prepare(ctl, src, &to, &mut quiet, moving, plan, report);
                }
                Choice::KeepBoth => {
                    let (parent, name) = rel.rsplit_once('/').map_or((String::new(), rel.as_str()), |(p, n)| (format!("{p}/"), n));
                    let free = free_name(name, i.dir, |n| {
                        let n = format!("{parent}{n}");
                        Ok(exists.contains_key(&n) || taken.contains(&n))
                    })?;
                    rel = format!("{parent}{free}");
                }
            }
        }
        if !taken.insert(rel.clone()) {
            report.errors.push(Error::new(Kind::AlreadyExists, "The server has two items with this name").at(from.at(&i.rel).path()));
            continue;
        }
        if i.dir {
            // Before any file, so that parallel uploads never race to create one.
            // In buckets, folders exist through their files.
            let implied = matches!(&to, Side::There(s) if s.has_buckets()) && has_files.contains(i.rel.as_str());
            if !exists.contains_key(&rel) && !implied {
                plan.dirs.push(to.at(&rel));
            }
            plan.leave.push(from.at(&i.rel));
            placed.insert(i.rel.clone(), rel);
        } else {
            plan.tasks.push(Task { from: from.at(&i.rel), to: to.at(&rel), item: i.clone(), replace });
        }
    }
    Ok(())
}
/// `a.txt` → `a copy.txt`, `a copy 2.txt`, … until one is free.
fn free_name(name: &str, dir: bool, mut taken: impl FnMut(&str) -> Result<bool>) -> Result<String> {
    let (stem, ext) = if dir { (name, "") } else { ops::split_ext(name) };
    let mut n = 1;
    loop {
        let try_this = if n == 1 { format!("{stem}{}{ext}", t!(" copy")) } else { format!("{stem}{} {n}{ext}", t!(" copy")) };
        if !taken(&try_this)? {
            return Ok(try_this);
        }
        n += 1;
    }
}

enum Choice {
    Replace,
    Skip,
    KeepBoth,
}
fn decide(ctl: &JobCtl, opts: &mut Options, src: &Path, s: &Item, dst: &Path, d: &Item) -> Result<Choice> {
    let can_replace = !s.dir && !d.dir;
    let mut policy = opts.conflict;
    if policy == Conflict::Ask || (!can_replace && matches!(policy, Conflict::Replace | Conflict::ReplaceOlder)) {
        let a = ctl.ask(Question {
            kind: "conflict",
            source: src.to_string_lossy().into(),
            target: dst.to_string_lossy().into(),
            source_size: s.size.max(0) as u64,
            target_size: d.size.max(0) as u64,
            source_mtime: s.mtime,
            target_mtime: d.mtime,
            message: t!("An item with this name already exists"),
            can_replace,
        })?;
        policy = match a.action {
            Action::Replace => Conflict::Replace,
            Action::ReplaceOlder => Conflict::ReplaceOlder,
            Action::KeepBoth => Conflict::KeepBoth,
            _ => Conflict::Skip,
        };
        if a.all {
            opts.conflict = policy;
        }
    }
    Ok(match policy {
        Conflict::Replace if can_replace => Choice::Replace,
        Conflict::ReplaceOlder if can_replace && s.mtime > d.mtime => Choice::Replace,
        Conflict::KeepBoth => Choice::KeepBoth,
        _ => Choice::Skip,
    })
}

fn run(ctl: &JobCtl, tasks: &[Task], moving: bool, report: &mut Report) -> Result<()> {
    let (group, next, left, stop) = (new_group(), AtomicUsize::new(0), AtomicUsize::new(AT_ONCE), AtomicBool::new(false));
    let shared = Mutex::new(report);
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            scope.spawn(|| {
                while let Some(t) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if stop.load(Ordering::Relaxed) || ctl.checkpoint().is_err() {
                        break;
                    }
                    ctl.current(&t.from.path().to_string_lossy());
                    let r = one(t, moving, &group);
                    if stop.load(Ordering::Relaxed) && r.is_err() {
                        break;
                    }
                    let mut rep = shared.lock().unwrap();
                    match r {
                        Ok(()) => rep.done += 1,
                        Err(e) => rep.errors.push(e.at(t.from.path())),
                    }
                    ctl.tick(1, 0);
                }
                left.fetch_sub(1, Ordering::Relaxed);
            });
        }
        let mut seen = 0;
        let mut looked = Instant::now();
        while left.load(Ordering::Relaxed) > 0 {
            std::thread::sleep(Duration::from_millis(10));
            // Files that are under way finish while a job is paused.
            if let Err(e) = ctl.checkpoint() {
                stop.store(true, Ordering::Relaxed);
                let _ = call("job/stopgroup", json!({ "group": group }));
                while left.load(Ordering::Relaxed) > 0 {
                    std::thread::sleep(Duration::from_millis(50));
                    let _ = call("job/stopgroup", json!({ "group": group }));
                }
                return Err(e);
            }
            if looked.elapsed() > Duration::from_millis(200) {
                looked = Instant::now();
                if let Ok(n) = call("core/stats", json!({ "group": group })).map(|v| v["bytes"].as_u64().unwrap_or(0)) {
                    ctl.tick(0, n.saturating_sub(seen));
                    seen = seen.max(n);
                }
            }
        }
        if !tasks.is_empty() {
            let _ = call("core/stats-delete", json!({ "group": group }));
        }
        Ok(())
    })
}

fn one(t: &Task, moving: bool, group: &str) -> Result<()> {
    let changed = || Error::new(Kind::Io, "The file changed while it was being copied");
    match &t.to {
        Side::Here(to) => {
            let mut part = TempGuard::new(ops::temp_sibling(to));
            copy_file(&t.from, &Side::Here(part.path().into()), group)?;
            if t.item.size >= 0 && fs::metadata(part.path()).at(to)?.len() != t.item.size as u64 {
                return Err(changed());
            }
            platform::mark_downloaded(part.path());
            #[cfg(unix)]
            platform::sync_file(&fs::File::open(part.path()).at(to)?, moving).at(to)?;
            #[cfg(windows)]
            platform::sync_path(part.path()).at(to)?;
            part.persist(to, t.replace).at(to)?;
        }
        Side::There(to) => {
            copy_file(&t.from, &t.to, group)?;
            // The original goes only if the copy is there and nothing changed meanwhile.
            if moving {
                let (now, copy) = (t.from.stat()?, to.stat()?);
                if copy.is_none_or(|c| c.size != t.item.size) || now.is_none_or(|n| (n.size, n.mtime) != (t.item.size, t.item.mtime)) {
                    return Err(Error::new(Kind::Io, "The copy could not be confirmed, so the original was kept"));
                }
            }
        }
    }
    if moving {
        match &t.from {
            Side::Here(p) => fs::remove_file(p).at(p)?,
            Side::There(s) => call("operations/deletefile", s.args()).map(drop)?,
        }
    }
    Ok(())
}
/// rclone compares size and, where the server offers one, a checksum afterwards.
fn copy_file(from: &Side, to: &Side, group: &str) -> Result<()> {
    let ((sf, sr), (df, dr)) = (from.args()?, to.args()?);
    call("operations/copyfile", json!({
        "srcFs": sf, "srcRemote": sr, "dstFs": df, "dstRemote": dr, "_group": group,
        // Always send: some servers cannot tell a changed file of the same size.
        "_config": { "IgnoreTimes": true, "Inplace": matches!(to, Side::Here(_)) },
    }))
    .map(drop)
}

// ---------------------------------------------------------------- connections

#[derive(Debug, Clone, Serialize)]
pub struct Connection {
    pub name: String,
    pub kind: String,
}
pub fn connections() -> Result<Vec<Connection>> {
    let v = call("config/dump", json!({}))?;
    let mut all: Vec<_> = v.as_object().into_iter().flatten().map(|(n, c)| Connection { name: n.clone(), kind: c["type"].as_str().unwrap_or("").into() }).collect();
    all.sort_by(|a, b| crate::listing::natural_cmp(&a.name, &b.name));
    Ok(all)
}

/// Add a connection and try it. Services with a sign-in page open it in the
/// user's browser and wait. A connection that does not work is not kept.
pub fn connect(ctl: &JobCtl, name: &str, kind: &str, params: Map<String, Value>, folder: &str) -> Result<PathBuf> {
    let plain = |c: char| c.is_alphanumeric() || "_.+@-".contains(c);
    if name.is_empty() || name.starts_with([' ', '-']) || name.ends_with(' ') || !name.chars().all(|c| plain(c) || c == ' ') {
        return Err(Error::invalid("Use letters, digits, spaces and - _ . + @ in the name"));
    }
    if folder.chars().any(|c| c.is_control()) {
        return Err(Error::invalid("The folder is not valid"));
    }
    if connections()?.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
        return Err(Error::new(Kind::AlreadyExists, t!("There already is a connection named “{}”", name)));
    }
    ctl.phase("Connecting");
    let mut params = params;
    if !folder.is_empty() {
        params.insert("bifold_folder".into(), json!(folder));
    }
    let r = sign_in(ctl, name, kind, params).and_then(|_| {
        forget();
        let s = Spot::new(Path::new(&format!("{SCHEME}{name}")))?;
        list_in(ctl, s.fs(), "", false).map(|_| s.path())
    });
    if let Err(e) = &r {
        if e.is_cancelled() {
            // Waiting for the browser cannot be interrupted otherwise.
            stop();
        }
        let _ = call("config/delete", json!({ "name": name }));
        forget();
    }
    r
}
fn sign_in(ctl: &JobCtl, name: &str, kind: &str, params: Map<String, Value>) -> Result<()> {
    let opt = json!({ "obscure": true, "nonInteractive": true });
    let mut v = call_for(ctl, "config/create", json!({ "name": name, "type": kind, "parameters": params, "opt": opt }))?;
    for _ in 0..40 {
        let state = v["State"].as_str().unwrap_or("").to_string();
        if let Some(e) = v["Error"].as_str().filter(|e| !e.is_empty()) {
            return Err(explain(e));
        }
        if state.is_empty() {
            return Ok(());
        }
        let o = &v["Option"];
        let first = o["Examples"].as_array().filter(|_| o["Exclusive"].as_bool() == Some(true)).and_then(|e| e.first()).map(|e| &e["Value"]);
        let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), String::from);
        let result = match o["Name"].as_str().unwrap_or("") {
            // The browser is on this computer.
            "config_is_local" => "true".into(),
            // Bifold has no client ID of its own and offers the user a field for one.
            n if n.contains("client_id") => "true".into(),
            _ => match (&o["Default"], first) {
                (Value::Null, None) => String::new(),
                (Value::Null, Some(f)) => text(f),
                (Value::String(s), Some(f)) if s.is_empty() => text(f),
                (d, _) => text(d),
            },
        };
        v = call_for(ctl, "config/update", json!({ "name": name, "parameters": {}, "opt": { "nonInteractive": true, "continue": true, "state": state, "result": result } }))?;
    }
    Err(Error::new(Kind::Io, "The sign-in did not come to an end"))
}
/// Forget a connection and its sign-in details. Nothing on the server changes.
pub fn disconnect(name: &str) -> Result<()> {
    call("config/delete", json!({ "name": name }))?;
    forget();
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct HostKey {
    /// For the connection's `host_keys`.
    pub key: String,
    pub algorithms: String,
    /// What the server's owner can compare, as OpenSSH shows it.
    pub fingerprint: String,
}
/// Ask an SFTP server for its key, so the user can confirm it before anything secret is sent.
pub fn host_key(host: &str, port: u16) -> Result<HostKey> {
    if host.is_empty() || host.starts_with('-') || host.chars().any(|c| c.is_whitespace() || c.is_control() || ",/".contains(c)) {
        return Err(Error::invalid("The server address is not valid"));
    }
    #[cfg(unix)]
    let program = PathBuf::from("ssh-keyscan");
    #[cfg(windows)]
    let program = windows::system(r"OpenSSH\ssh-keyscan.exe");
    #[cfg(windows)]
    if !program.is_file() {
        return Err(Error::new(Kind::NotFound, "Windows needs its OpenSSH client for this. Add it in Settings › System › Optional features"));
    }
    let out = quiet(&mut Command::new(program)).args(["-T", "10", "-t", "ed25519,ecdsa,rsa", "-p", &port.to_string(), host]).stdin(Stdio::null()).stderr(Stdio::null()).output()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let keys: Vec<Vec<&str>> = text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split_whitespace().collect()).filter(|p: &Vec<_>| p.len() == 3).collect();
    let k = ["ssh-ed25519", "ecdsa-", "ssh-rsa"].iter().find_map(|a| keys.iter().find(|k| k[1].starts_with(a))).ok_or_else(|| Error::new(Kind::Io, "The server cannot be reached"))?;
    let fingerprint = fingerprint(k[2]).ok_or_else(|| Error::new(Kind::Io, "The server's key was not understood"))?;
    let algorithms = if k[1] == "ssh-rsa" { "rsa-sha2-512 rsa-sha2-256 ssh-rsa" } else { k[1] };
    Ok(HostKey { key: format!("{} {}", k[1], k[2]), algorithms: algorithms.into(), fingerprint })
}

/// The SHA-256 of a key in Base64, both ways as OpenSSH writes them.
fn fingerprint(key: &str) -> Option<String> {
    use sha2::Digest;
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut bytes, mut now, mut n) = (vec![], 0u32, 0);
    for c in key.trim_end_matches('=').bytes() {
        now = now << 6 | LETTERS.iter().position(|l| *l == c)? as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            bytes.push((now >> n) as u8);
        }
    }
    let hash = sha2::Sha256::digest(&bytes);
    let mut out = String::from("SHA256:");
    for c in hash.chunks(3) {
        let v = (0..3).fold(0u32, |v, i| v << 8 | *c.get(i).unwrap_or(&0) as u32);
        (0..=c.len()).for_each(|i| out.push(LETTERS[(v >> (18 - 6 * i) & 63) as usize] as char));
    }
    (!bytes.is_empty()).then_some(out)
}

/// A person's own access to Google, from the file that Google gives for it.
#[derive(Debug, Clone, Serialize)]
pub struct GoogleClient {
    pub client_id: String,
    pub client_secret: String,
}
/// Read the JSON file of a “Desktop app” client. Only these two values are
/// used: the file also names addresses for signing in, and those are ignored.
pub fn google_client(path: &Path) -> Result<GoogleClient> {
    let wrong = || Error::invalid("This is not the file that Google gives for a client ID. Its name usually begins with client_secret and ends in .json");
    let m = std::fs::metadata(path)?;
    if !m.is_file() || m.len() > 65536 {
        return Err(wrong());
    }
    let mut b = vec![];
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(path)?, 65536), &mut b)?;
    let v: Value = serde_json::from_slice(&b).map_err(|_| wrong())?;
    if v.get("web").is_some() || v["type"] == "service_account" {
        return Err(Error::invalid("This file is for another type of client. Create one of the type “Desktop app” at Google"));
    }
    let part = |k: &str| v["installed"][k].as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() < 512 && s.chars().all(|c| c.is_ascii_graphic())).map(String::from);
    match (part("client_id"), part("client_secret")) {
        (Some(client_id), Some(client_secret)) if client_id.ends_with(".apps.googleusercontent.com") => Ok(GoogleClient { client_id, client_secret }),
        _ => Err(wrong()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_end_where_they_say() {
        let read = |s: &str| answer(&mut s.as_bytes()).map(|(ok, b)| (ok, String::from_utf8(b).unwrap())).ok();
        // What follows is not waited for.
        assert_eq!(read("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}more"), Some((true, "{}".into())));
        assert_eq!(read("HTTP/1.1 500 No\r\ntransfer-encoding: Chunked\r\n\r\n3\r\n{\"a\r\n1;x=y\r\n\"\r\n0\r\n\r\n"), Some((false, "{\"a\"".into())));
        for cut in ["", "HTTP/1.1 200 OK\r\n", "HTTP/1.1 200 OK\r\n\r\n{}", "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n{}", "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n"] {
            assert_eq!(read(cut), None, "{cut}");
        }
    }
    #[test]
    fn names_that_windows_cannot_have_come_back_as_they_were() {
        for n in ["a", "a:b", r"..\..\x", "what?", "end.", "end .. ", "...", "a\u{1}b", "tab\t", "CON", "第１章：はじめ.txt", ".hidden", "a b.c", "<>\"|*"] {
            let s = shifted(n);
            assert!(s == "CON" || ops::windows_safe(&s), "{n}");
            assert!(!s.contains(['\\', ':']));
            assert_eq!(unshifted(&s), n);
        }
        assert_eq!(shifted("a b.txt"), "a b.txt");
        // These two would lead out of a folder, so the caller must see what they are.
        assert_eq!(unshifted("\u{f02e}\u{f02e}"), "..");
        assert_eq!(unshifted("a\u{f020}b"), "a\u{f020}b");
    }
    #[test]
    fn fingerprints_are_those_of_openssh() {
        let k = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
        assert_eq!(fingerprint(k).unwrap(), "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU");
        assert!(fingerprint("").is_none() && fingerprint("no key!").is_none());
    }
    #[cfg(windows)]
    #[test]
    fn places_on_drives_and_shared_folders() {
        let s = |p: &str| split_drive(Path::new(p)).map(|(a, b)| format!("{a} {b}"));
        assert_eq!(s(r"C:\a\b c").unwrap(), ":local,encoding=Raw:C:/ a/b c");
        assert_eq!(s(r"\\?\C:\a").unwrap(), ":local,encoding=Raw:C:/ a");
        assert_eq!(s(r"\\server\share\a\b").unwrap(), ":local,encoding=Raw://server/share/ a/b");
        assert!(s("C:a").is_none() && s(r"\a").is_none() && s("a").is_none());
    }
}
