//! Finding a newer Bifold, and putting it in the place of this one.
//!
//! Each release has a small file, `update.txt`: a minisign signature, four
//! lines, followed by the version and the size and SHA-256 of every file. The
//! private half of the key is only with the author, not on GitHub, so nothing
//! is used that somebody else has put there. Then a download has to be exactly
//! the file that was signed.

use crate::error::{Error, Kind, Result};
use crate::job::JobCtl;
use crate::tools::{Algorithm, checksum};
#[cfg(unix)]
use crate::platform;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Four parts, which Cargo does not allow, so it has a file of its own.
pub const VERSION: &str = include_str!("../../../VERSION").trim_ascii_end();
/// The last page for people, where every version can be found.
pub const PAGE: &str = "https://github.com/egd-eduardo/bifold/releases/latest";
const ARCH: &str = if cfg!(target_arch = "aarch64") { "arm64" } else if cfg!(target_os = "linux") { "amd64" } else { "x64" };
/// Far more than the signed list needs, and than an answer in its place may have.
const LIST_LIMIT: u64 = 64 << 10;

/// Where versions are looked for, and whose signature counts.
#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    pub base: String,
    pub key: String,
}
impl Default for Source {
    fn default() -> Self {
        // Set only while building, for tests of a whole update. A finished program cannot be led elsewhere.
        match option_env!("BIFOLD_TEST_UPDATES").and_then(|s| s.split_once('|')) {
            Some((base, key)) => Source { base: base.into(), key: key.into() },
            None => Source { base: "https://github.com/egd-eduardo/bifold/releases".into(), key: "RWTFU3xd76rJz4cBCJqjgAtBhSInFU+Xmd7ijWw5o5dBw1oaYFv79W/O".into() },
        }
    }
}

/// How this copy came to be here decides how a newer one gets here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// A Mac app is exchanged as a whole.
    App,
    /// The Windows installer
    Setup,
    /// The files of the portable Windows version
    Portable,
    /// `install.sh`, for one person on Linux
    Home,
    /// A Linux package: only the system may install it.
    Package,
    /// Not from one of our files, or in a place that cannot be changed.
    ByHand,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Update {
    pub version: String,
    pub way: Way,
    pub size: u64,
    file: String,
    sha256: String,
}
#[derive(Deserialize)]
struct List {
    product: String,
    version: String,
    files: HashMap<String, Item>,
}
#[derive(Deserialize)]
struct Item {
    size: u64,
    sha256: String,
}

/// Up to 0.7.0 versions had three parts; such a one counts as "….0".
fn number(v: &str) -> Option<[u32; 4]> {
    let mut p = v.split('.').map(|n| if n.bytes().all(|b| b.is_ascii_digit()) { n.parse().ok() } else { None });
    let n = [p.next()??, p.next()??, p.next()??, p.next().unwrap_or(Some(0))?];
    p.next().is_none().then_some(n)
}
fn bundle(exe: &Path) -> Option<&Path> {
    let b = exe.parent().filter(|d| d.ends_with("Contents/MacOS"))?.parent()?.parent()?;
    (b.extension()? == "app").then_some(b)
}
/// Whether files can be made there; permissions alone do not tell.
fn writable(dir: &Path) -> bool {
    tempfile::Builder::new().prefix(".bifold-").tempfile_in(dir).is_ok()
}
pub fn way(exe: &Path) -> Way {
    let dir = exe.parent().unwrap_or(exe);
    if cfg!(target_os = "macos") {
        // macOS runs an app that was never moved from a hidden copy.
        let moved = !exe.to_string_lossy().contains("/AppTranslocation/");
        if ARCH == "arm64" && moved && bundle(exe).and_then(Path::parent).is_some_and(writable) { Way::App } else { Way::ByHand }
    } else if cfg!(windows) {
        if !writable(dir) {
            Way::ByHand
        } else if dir.join("portable.txt").is_file() {
            Way::Portable
        } else if dir.join("unins000.exe").is_file() {
            Way::Setup
        } else {
            Way::ByHand
        }
    } else if std::env::var_os("HOME").is_some_and(|h| exe == Path::new(&h).join(".local/bin/bifold")) {
        Way::Home
    } else if exe == Path::new("/usr/bin/bifold") && Path::new("/var/lib/dpkg/info/bifold.list").is_file() {
        Way::Package
    } else {
        Way::ByHand
    }
}
fn ending(w: Way) -> String {
    match w {
        Way::App => format!("macos-{ARCH}.dmg"),
        Way::Setup => format!("windows-{ARCH}-setup.exe"),
        Way::Portable => format!("windows-{ARCH}-portable.zip"),
        Way::Home => format!("linux-{ARCH}.tar.gz"),
        Way::Package => format!("linux-{ARCH}.deb"),
        Way::ByHand => String::new(),
    }
}

/// Look for a version above `now`. `None`: this is the newest.
pub fn check(ctl: &JobCtl, from: &Source, now: &str, exe: &Path) -> Result<Option<Update>> {
    // Nothing that belongs into the history of the person's files
    ctl.recorded.store(true, Ordering::Relaxed);
    ctl.phase("Looking for a new version");
    let work = tempfile::tempdir()?;
    let at = work.path().join("update.txt");
    download(ctl, &format!("{}/latest/download/update.txt", from.base), &at, LIST_LIMIT)?;
    let list = signed(&std::fs::read(&at)?, &from.key)?;
    let (Some(new), Some(own)) = (number(&list.version), number(now)) else { return Err(not_ours()) };
    // An older one is never offered, whoever puts it there.
    if new <= own {
        return Ok(None);
    }
    let by_hand = Update { version: list.version.clone(), way: Way::ByHand, size: 0, file: String::new(), sha256: String::new() };
    let (way, end) = (way(exe), ending(way(exe)));
    Ok(Some(match list.files.get(&end) {
        Some(f) => Update { way, size: f.size, file: format!("Bifold-{}-{end}", list.version), sha256: f.sha256.clone(), ..by_hand },
        None => by_hand,
    }))
}
fn not_ours() -> Error {
    Error::new(Kind::Unsafe, "The information about new versions does not carry Bifold’s signature, so it was not used")
}
fn signed(all: &[u8], key: &str) -> Result<List> {
    let text = std::str::from_utf8(all).map_err(|_| not_ours())?;
    let end = text.match_indices('\n').nth(3).ok_or_else(not_ours)?.0 + 1;
    let (head, body) = text.split_at(end);
    let key = minisign_verify::PublicKey::from_base64(key).map_err(|_| not_ours())?;
    let signature = minisign_verify::Signature::decode(head).map_err(|_| not_ours())?;
    key.verify(body.as_bytes(), &signature, true).map_err(|_| not_ours())?;
    let list: List = serde_json::from_str(body).map_err(|_| not_ours())?;
    if list.product == "bifold" { Ok(list) } else { Err(not_ours()) }
}

fn quiet(p: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(p);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c
}
#[cfg(windows)]
fn curl() -> Option<PathBuf> {
    std::env::var_os("SystemRoot").map(|d| Path::new(&d).join("System32").join("curl.exe")).filter(|p| p.is_file())
}
#[cfg(not(windows))]
fn curl() -> Option<PathBuf> {
    let path = if cfg!(target_os = "macos") { "/usr/bin".into() } else { std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into()) };
    std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join("curl")).find(|p| p.is_file())
}
/// Every system has curl or can have it, and with it the system's own certificates and proxies.
fn download(ctl: &JobCtl, url: &str, to: &Path, limit: u64) -> Result<()> {
    let curl = curl().ok_or_else(|| Error::new(Kind::NotFound, "The program “curl” is needed for the download. Install it with your system’s software manager"))?;
    let only = if url.starts_with("file:") { "=file" } else { "=https" };
    // The person's own settings for curl may weaken or redirect it.
    let mut p = quiet(curl)
        .args(["--disable", "--proto", only, "--proto-redir", only, "--fail", "--location", "--silent", "--user-agent", "Bifold", "--connect-timeout", "20", "--speed-time", "60", "--speed-limit", "1", "--max-filesize", &limit.to_string(), "--output"])
        .arg(to).arg(url).spawn()?;
    let mut seen = 0;
    let done = loop {
        let end = p.try_wait()?;
        let now = to.metadata().map_or(0, |m| m.len());
        ctl.tick(0, now.saturating_sub(seen));
        seen = seen.max(now);
        if let Some(s) = end {
            break s;
        }
        // Not every server says beforehand how much it sends.
        let stop = if now > limit { Err(changed()) } else { ctl.checkpoint() };
        if let Err(e) = stop {
            let _ = p.kill();
            let _ = p.wait();
            return Err(e);
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    if seen > limit {
        return Err(changed());
    }
    if done.success() { Ok(()) } else { Err(Error::new(Kind::Io, "The download is not available at the moment. Check the internet connection")) }
}
fn changed() -> Error {
    Error::new(Kind::Unsafe, "The download is not the expected file, so it was not used")
}
/// Download the file and check it. One that is there from before is not fetched again.
pub fn fetch(ctl: &JobCtl, from: &Source, u: &Update, dir: &Path) -> Result<PathBuf> {
    let to = dir.join(&u.file);
    ctl.recorded.store(true, Ordering::Relaxed);
    ctl.totals(0, u.size);
    ctl.phase("Downloading");
    if to.is_file() && fits(u, &to) {
        return Ok(to);
    }
    tidy(dir);
    std::fs::create_dir_all(dir)?;
    let part = tempfile::Builder::new().prefix("download-").tempfile_in(dir)?.into_temp_path();
    download(ctl, &format!("{}/download/v{}/{}", from.base, u.version, u.file), &part, u.size)?;
    if !fits(u, &part) {
        return Err(changed());
    }
    #[cfg(unix)]
    platform::set_mode(&part, 0o644)?;
    part.persist(&to).map_err(|e| e.error)?;
    Ok(to)
}
fn fits(u: &Update, p: &Path) -> bool {
    p.metadata().is_ok_and(|m| m.len() == u.size) && checksum(&JobCtl::silent(), p, Algorithm::Sha256).is_ok_and(|s| s == u.sha256)
}
/// Remove what an earlier update left in its folder.
pub fn tidy(dir: &Path) {
    let Ok(all) = std::fs::read_dir(dir) else { return };
    for f in all.flatten().filter(|f| f.file_name().to_str().is_some_and(|n| n.starts_with("Bifold-") || n.starts_with("download-"))) {
        let _ = std::fs::remove_file(f.path());
    }
    let _ = std::fs::remove_dir(dir);
}
/// At the start: the program that was replaced could not be removed while it ran.
pub fn started(exe: &Path, dir: &Path) {
    tidy(dir);
    if cfg!(windows) {
        let _ = std::fs::remove_file(exe.with_file_name(OLD));
    }
}
const OLD: &str = "Bifold.old.exe";

/// Put the new version in place, or start what does it once Bifold has closed.
/// The caller then closes Bifold; it opens again by itself.
pub fn install(ctl: &JobCtl, u: &Update, file: &Path, exe: &Path) -> Result<()> {
    ctl.recorded.store(true, Ordering::Relaxed);
    ctl.phase("Installing");
    // It may have lain there for a while.
    if !fits(u, file) {
        return Err(changed());
    }
    match u.way {
        #[cfg(target_os = "macos")]
        Way::App => exchange_app(u, file, bundle(exe).ok_or_else(|| Error::invalid("There is no app to replace"))?),
        #[cfg(target_os = "linux")]
        Way::Home => install_for_one(u, file, exe),
        #[cfg(windows)]
        Way::Portable => exchange_files(file, exe),
        // It waits for this program to close, and opens the new one.
        #[cfg(windows)]
        Way::Setup => {
            let to = format!("/DIR={}", exe.parent().unwrap_or(exe).display());
            Command::new(file).args(["/SILENT", "/SP-", "/NORESTART", "/CURRENTUSER", &to, &format!("/waitfor={}", std::process::id()), "/reopen=1"]).spawn()?;
            Ok(())
        }
        _ => Err(Error::new(Kind::Unsupported, "This copy of Bifold cannot replace itself")),
    }
}
/// Open the version that is in place now, as soon as this one has closed.
pub fn reopen(exe: &Path) -> Result<()> {
    #[cfg(windows)]
    quiet(exe).args(["--after", &std::process::id().to_string()]).spawn()?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let (open, what) = match bundle(exe) {
            Some(b) => ("/usr/bin/open", b),
            None => ("", exe),
        };
        // After a minute somebody has decided not to close it.
        let wait = r#"n=0; while kill -0 "$1" 2>/dev/null; do n=$((n+1)); [ $n -gt 300 ] && exit; sleep 0.2; done; if [ -n "$2" ]; then exec "$2" "$3"; else exec "$3"; fi"#;
        quiet("/bin/sh").args(["-c", wait, "sh", &std::process::id().to_string(), open]).arg(what).process_group(0).spawn()?;
    }
    Ok(())
}
/// Wait until the program that was replaced has closed and saved its settings.
#[cfg(windows)]
pub fn wait_for(process: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    // SAFETY: the handle is ours and closed once.
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
        if !h.is_null() {
            WaitForSingleObject(h, 60_000);
            CloseHandle(h);
        }
    }
}

#[cfg(target_os = "macos")]
fn exchange_app(u: &Update, image: &Path, app: &Path) -> Result<()> {
    let ok = |c: &mut Command| c.status().is_ok_and(|s| s.success());
    let damaged = || Error::new(Kind::Corrupt, "The new version could not be unpacked, so nothing was changed");
    // Beside the app: two folders can only be exchanged on the same disk.
    let work = tempfile::Builder::new().prefix(".Bifold-update-").tempdir_in(app.parent().unwrap_or(app))?;
    let (disk, new) = (work.path().join("disk"), work.path().join("Bifold.app"));
    std::fs::create_dir(&disk)?;
    if !ok(quiet("/usr/bin/hdiutil").args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]).arg(&disk).arg(image)) {
        return Err(damaged());
    }
    let copied = ok(quiet("/usr/bin/ditto").arg(disk.join("Bifold.app")).arg(&new));
    if !ok(quiet("/usr/bin/hdiutil").arg("detach").arg(&disk)) {
        ok(quiet("/usr/bin/hdiutil").args(["detach", "-force"]).arg(&disk));
    }
    let version = quiet("/usr/bin/plutil").args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"]).arg(new.join("Contents/Info.plist")).stdout(Stdio::piped()).output()?;
    if !copied || !ok(quiet("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&new)) || String::from_utf8_lossy(&version.stdout).trim() != u.version {
        return Err(damaged());
    }
    // In one step, so that there is always a whole app in this place.
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| damaged());
    let (a, b) = (c(&new)?, c(app)?);
    // SAFETY: both are valid, NUL-terminated paths.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(Error::from(std::io::Error::last_os_error()).at(app));
    }
    // The old one stays in the Trash, for whoever wants it back.
    let _ = platform::trash(&new);
    Ok(())
}

#[cfg(any(windows, target_os = "linux"))]
fn unpack(file: &Path, near: &Path) -> Result<(tempfile::TempDir, PathBuf)> {
    use crate::archive::{Extract, extract};
    let work = tempfile::Builder::new().prefix(".bifold-update-").tempdir_in(near)?;
    let x = Extract { archive: file.into(), dest: work.path().into(), ..Extract::default() };
    if let Some(e) = extract(&JobCtl::silent().unrecorded(), &x, &Default::default())?.errors.into_iter().next() {
        return Err(e);
    }
    let top = std::fs::read_dir(work.path())?.flatten().map(|d| d.path()).find(|p| p.is_dir()).ok_or_else(|| Error::new(Kind::Corrupt, "The new version could not be unpacked, so nothing was changed"))?;
    Ok((work, top))
}
#[cfg(target_os = "linux")]
fn install_for_one(u: &Update, file: &Path, exe: &Path) -> Result<()> {
    let (_work, top) = unpack(file, file.parent().unwrap_or(file))?;
    // It needs a system library that is too old here, for instance.
    let says = |p: &Path| quiet(p).arg("--version").stdout(Stdio::piped()).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == format!("Bifold {}", u.version));
    if !says(&top.join("bin/bifold")) {
        return Err(Error::new(Kind::Unsupported, "The new version does not start on this system, so nothing was changed"));
    }
    let done = quiet("/bin/sh").arg(top.join("install.sh")).status()?.success();
    if done && says(exe) { Ok(()) } else { Err(Error::new(Kind::Io, "The new version could not be put in place")) }
}
#[cfg(windows)]
fn exchange_files(file: &Path, exe: &Path) -> Result<()> {
    let dir = exe.parent().unwrap_or(exe);
    let (_work, top) = unpack(file, dir)?;
    let new = top.join("Bifold.exe");
    if !new.is_file() {
        return Err(Error::new(Kind::Corrupt, "The new version could not be unpacked, so nothing was changed"));
    }
    // A running program can be renamed, but not replaced.
    let old = exe.with_file_name(OLD);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e.into());
    }
    // Licences; the settings are not among these files.
    for f in std::fs::read_dir(&top)?.flatten().filter(|f| f.file_name() != "portable.txt") {
        let _ = std::fs::rename(f.path(), dir.join(f.file_name()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_numbers() {
        assert!(number("0.10.0") > number("0.9.9"));
        assert!(number("1.0.0") > number("0.99.99"));
        assert!(number("0.7.0.1") > number("0.7.0") && number("0.7.1.0") > number("0.7.0.9"));
        assert!(number("0.7.0.10") > number("0.7.0.9") && number("0.7.0.0") == number("0.7.0"));
        assert!(number(VERSION).is_some_and(|n| n > [0, 7, 0, 0]) && VERSION.split('.').count() == 4, "{VERSION:?}");
        assert_eq!(VERSION.rsplit_once('.').map(|v| v.0), Some(env!("CARGO_PKG_VERSION")), "VERSION and Cargo.toml");
        for bad in ["", "1", "1.2", "1.2.3.4.5", "1.2.3.", "1.2.3.x", "1.2.x", "1.2.3-beta", "+1.2.3", "1..3", "../..", "1.2.99999999999"] {
            assert_eq!(number(bad), None, "{bad}");
        }
    }
}
