//! The small set of things that differ between operating systems.

use crate::error::{Error, Kind, Result};
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Moves an item to the Trash / Recycle Bin. Supplied by the front end because
/// the native implementations live in UI frameworks (AppKit, Shell).
pub type Trasher = Box<dyn Fn(&Path) -> Result<()> + Send + Sync>;
static TRASHER: OnceLock<Trasher> = OnceLock::new();

pub fn set_trasher(t: Trasher) {
    let _ = TRASHER.set(t);
}
pub fn trash(path: &Path) -> Result<()> {
    match TRASHER.get() {
        Some(t) => t(path),
        None => Err(Error::new(Kind::Unsupported, "The Trash is not available").at(path)),
    }
}

#[cfg(unix)]
fn cpath(p: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}
#[cfg(unix)]
fn check(rc: i32) -> io::Result<()> {
    if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Atomic rename that fails with `AlreadyExists` instead of overwriting.
#[cfg(target_os = "macos")]
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (cpath(from)?, cpath(to)?);
    // SAFETY: both pointers are valid NUL-terminated strings for the call.
    match check(unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) }) {
        Err(e) if e.raw_os_error() == Some(libc::ENOTSUP) => fallback_noreplace(from, to),
        r => r,
    }
}
#[cfg(target_os = "linux")]
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (cpath(from)?, cpath(to)?);
    // SAFETY: both pointers are valid NUL-terminated strings for the call.
    let rc = unsafe {
        libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, f.as_ptr(), libc::AT_FDCWD, t.as_ptr(), 1u32)
    };
    match check(rc as i32) {
        Err(e) if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) => fallback_noreplace(from, to),
        r => r,
    }
}
/// For file systems without an exclusive rename (FAT, some network shares).
/// Hard links give the same guarantee for files; otherwise check, then rename.
#[cfg(unix)]
fn fallback_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(from)?.is_file() && fs::hard_link(from, to).is_ok() {
        return fs::remove_file(from);
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}
#[cfg(windows)]
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let w = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    // SAFETY: both buffers are NUL-terminated and outlive the call. Flags are 0,
    // so an existing target makes it fail and it never copies across volumes.
    if unsafe { MoveFileExW(w(from).as_ptr(), w(to).as_ptr(), 0) } != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

pub fn is_cross_device(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::CrossesDevices
}

/// Copy-on-write clone; instant on APFS. `to` must not exist.
#[cfg(target_os = "macos")]
pub fn try_clone(from: &Path, to: &Path) -> bool {
    let (Ok(f), Ok(t)) = (cpath(from), cpath(to)) else { return false };
    const CLONE_NOFOLLOW: u32 = 1;
    // SAFETY: both pointers are valid NUL-terminated strings for the call.
    unsafe { libc::clonefile(f.as_ptr(), t.as_ptr(), CLONE_NOFOLLOW) == 0 }
}
#[cfg(not(target_os = "macos"))]
pub fn try_clone(_: &Path, _: &Path) -> bool {
    false
}

/// Carry over permissions, timestamps and, on macOS, ACLs, tags and other
/// extended attributes. Best effort: many destinations cannot hold them all.
pub fn copy_metadata(from: &Path, to: &Path, meta: &Metadata) {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn copyfile(from: *const libc::c_char, to: *const libc::c_char, state: *mut libc::c_void, flags: u32) -> i32;
        }
        const METADATA_NOFOLLOW: u32 = 0b111 | (3 << 18);
        if let (Ok(f), Ok(t)) = (cpath(from), cpath(to)) {
            // SAFETY: valid C strings; a null state is documented as allowed.
            if unsafe { copyfile(f.as_ptr(), t.as_ptr(), std::ptr::null_mut(), METADATA_NOFOLLOW) } == 0 {
                return;
            }
        }
    }
    let _ = from;
    if !meta.file_type().is_symlink() {
        if let Ok(t) = meta.modified() {
            let _ = fs::set_times(to, fs::FileTimes::new().set_modified(t));
        }
        let _ = fs::set_permissions(to, meta.permissions());
    }
}

/// FAT volumes cannot hold extended attributes, so macOS keeps those of `x` in
/// `._x` and maintains that file itself. It must not be copied as a file of its own.
#[cfg(target_os = "macos")]
pub fn has_companion_files(dir: &Path) -> bool {
    volume(dir).is_some_and(|s| matches!(volume_type(&s).as_slice(), b"exfat" | b"msdos"))
}
#[cfg(not(target_os = "macos"))]
pub fn has_companion_files(_: &Path) -> bool {
    false
}

/// What a file really takes up, which is less than its length if parts are empty.
pub fn space_used(m: &Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Compressed files report less than a copy of them will take.
        #[cfg(target_os = "macos")]
        if std::os::macos::fs::MetadataExt::st_flags(m) & 0x20 != 0 {
            return m.len();
        }
        (m.blocks() * 512).min(m.len())
    }
    #[cfg(not(unix))]
    m.len()
}

/// The next part of a file, at or after `from`, that holds data.
#[cfg(unix)]
pub fn next_data(f: &File, from: u64) -> io::Result<Option<(u64, u64)>> {
    use std::os::fd::AsRawFd;
    let seek = |to: u64, how| match unsafe { libc::lseek(f.as_raw_fd(), to as libc::off_t, how) } {
        // SAFETY (of the call above): the descriptor is open while `f` is borrowed.
        -1 => Err(io::Error::last_os_error()),
        n => Ok(n as u64),
    };
    let r = match seek(from, libc::SEEK_DATA) {
        Err(e) if e.raw_os_error() == Some(libc::ENXIO) => Ok(None),
        // Not every file system can tell; then all of it counts as data.
        Err(_) => Ok(Some((from, u64::MAX))),
        Ok(start) => Ok(Some((start, seek(start, libc::SEEK_HOLE).unwrap_or(u64::MAX)))),
    };
    // Looking moved the position the caller reads from.
    seek(from, libc::SEEK_SET)?;
    r
}
#[cfg(not(unix))]
pub fn next_data(_: &File, from: u64) -> io::Result<Option<(u64, u64)>> {
    Ok(Some((from, u64::MAX)))
}

/// Free space on the volume of `dir`, or of the nearest folder that exists.
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = dir.ancestors().find(|p| p.is_dir())?;
    #[cfg(target_os = "macos")]
    {
        // Not statvfs, whose block counts overflow on very large volumes.
        volume(dir).map(|s| s.f_bavail * s.f_bsize as u64)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let c = cpath(dir).ok()?;
        // SAFETY: an all-zero statvfs is valid, and the kernel fills it in.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        #[allow(clippy::unnecessary_cast)]
        (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0u64;
        // SAFETY: a valid wide string and a live output; the other outputs are optional.
        let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
}

/// Whether a copy within this volume takes no space until one of the two changes.
pub fn shares_copies(dir: &Path) -> bool {
    #[cfg(target_os = "macos")]
    return volume(dir).is_some_and(|s| volume_type(&s) == b"apfs");
    #[cfg(not(target_os = "macos"))]
    {
        let _ = dir;
        false
    }
}

/// Whether files on this volume can have parts that take no space.
pub fn keeps_gaps(dir: &Path) -> bool {
    if cfg!(target_os = "macos") { shares_copies(dir) } else { cfg!(unix) }
}

#[cfg(target_os = "macos")]
fn volume(dir: &Path) -> Option<libc::statfs> {
    let c = cpath(dir).ok()?;
    // SAFETY: an all-zero statfs is valid, and the kernel fills it in.
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statfs(c.as_ptr(), &mut s) } == 0).then_some(s)
}
#[cfg(target_os = "macos")]
fn volume_type(s: &libc::statfs) -> Vec<u8> {
    s.f_fstypename.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect()
}

/// Push a file to the drive. `durable` also flushes the drive's own cache,
/// which matters before a source is deleted.
pub fn sync_file(f: &File, durable: bool) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if !durable {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is open for as long as `f` is borrowed.
        return check(unsafe { libc::fsync(f.as_raw_fd()) });
    }
    let _ = durable;
    f.sync_all()
}

/// Push a finished file to the drive. Windows does that only for a file that is
/// open for writing.
pub fn sync_path(p: &Path) -> io::Result<()> {
    File::options().read(true).write(cfg!(windows)).open(p)?.sync_all()
}

#[cfg(unix)]
pub fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
        _ => false,
    }
}
#[cfg(not(unix))]
pub fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

pub fn create_symlink(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    {
        let base = link.parent().unwrap_or(Path::new("."));
        if base.join(target).is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }
}

pub fn set_mtime(p: &Path, unix_secs: i64) -> io::Result<()> {
    let d = std::time::Duration::from_secs(unix_secs.unsigned_abs());
    let t = if unix_secs >= 0 { std::time::UNIX_EPOCH.checked_add(d) } else { std::time::UNIX_EPOCH.checked_sub(d) };
    let t = t.ok_or(io::ErrorKind::InvalidInput)?;
    fs::set_times(p, fs::FileTimes::new().set_modified(t))
}

pub fn mode(m: &Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        m.mode()
    }
    #[cfg(not(unix))]
    {
        if m.permissions().readonly() { 0o444 } else { 0o644 }
    }
}
pub fn set_mode(p: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(p, fs::Permissions::from_mode(mode & 0o7777))
    }
    #[cfg(not(unix))]
    {
        let mut perm = fs::metadata(p)?.permissions();
        perm.set_readonly(mode & 0o200 == 0);
        fs::set_permissions(p, perm)
    }
}

/// Hidden by name or by the platform's hidden flag.
pub fn is_hidden(name: &str, m: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        name.starts_with('.') || m.st_flags() & libc::UF_HIDDEN != 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        name.starts_with('.') || m.file_attributes() & HIDDEN_OR_SYSTEM != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = m;
        name.starts_with('.')
    }
}
pub fn set_hidden(p: &Path, hidden: bool) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        let old = fs::symlink_metadata(p)?.st_flags();
        let new = if hidden { old | libc::UF_HIDDEN } else { old & !libc::UF_HIDDEN };
        let c = cpath(p)?;
        // SAFETY: valid NUL-terminated string.
        Ok(check(unsafe { libc::lchflags(c.as_ptr(), new) })?)
    }
    #[cfg(windows)]
    {
        use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
        use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;
        let old = fs::symlink_metadata(p)?.file_attributes();
        let new = if hidden { old | 2 } else { old & !2 };
        let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: NUL-terminated buffer that outlives the call.
        if unsafe { SetFileAttributesW(w.as_ptr(), new) } != 0 { Ok(()) } else { Err(io::Error::last_os_error().into()) }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (p, hidden);
        Err(Error::new(Kind::Unsupported, "Hidden files are named with a leading dot on this system"))
    }
}

/// The "downloaded from the internet" marker. Copied from an archive to what
/// comes out of it, so Gatekeeper still checks extracted programs.
#[cfg(target_os = "macos")]
pub fn quarantine(p: &Path) -> Option<Vec<u8>> {
    let c = cpath(p).ok()?;
    let mut buf = vec![0u8; 1024];
    // SAFETY: `buf` is writable for the length passed.
    let n = unsafe {
        libc::getxattr(c.as_ptr(), c"com.apple.quarantine".as_ptr(), buf.as_mut_ptr().cast(), buf.len(), 0, 0)
    };
    (n > 0).then(|| {
        buf.truncate(n as usize);
        buf
    })
}
#[cfg(target_os = "macos")]
pub fn set_quarantine(p: &Path, value: &[u8]) {
    if let Ok(c) = cpath(p) {
        // SAFETY: `value` is readable for the length passed.
        unsafe {
            libc::setxattr(c.as_ptr(), c"com.apple.quarantine".as_ptr(), value.as_ptr().cast(), value.len(), 0, libc::XATTR_NOFOLLOW);
        }
    }
}
/// Mark a file that came from a server, as browsers do.
pub fn mark_downloaded(p: &Path) {
    #[cfg(target_os = "macos")]
    {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        set_quarantine(p, format!("0081;{now:08x};Bifold;").as_bytes());
    }
    #[cfg(not(target_os = "macos"))]
    set_quarantine(p, b"[ZoneTransfer]\r\nZoneId=3\r\n");
}
/// Windows keeps the same marker ("Mark of the Web") in an alternate stream.
#[cfg(windows)]
pub fn quarantine(p: &Path) -> Option<Vec<u8>> {
    fs::read(zone_stream(p)).ok()
}
#[cfg(windows)]
pub fn set_quarantine(p: &Path, value: &[u8]) {
    let _ = fs::write(zone_stream(p), value);
}
#[cfg(windows)]
fn zone_stream(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(":Zone.Identifier");
    s.into()
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn quarantine(_: &Path) -> Option<Vec<u8>> {
    None
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn set_quarantine(_: &Path, _: &[u8]) {}

/// The operating system's own libarchive tool, used for RAR and other formats
/// that have no open source library with a compatible licence.
pub fn system_bsdtar() -> Option<PathBuf> {
    #[cfg(windows)]
    let candidates = [PathBuf::from(std::env::var_os("SystemRoot")?).join("System32").join("tar.exe")];
    #[cfg(not(windows))]
    let candidates = [PathBuf::from("/usr/bin/bsdtar")];
    candidates.into_iter().find(|p| p.is_file())
}
