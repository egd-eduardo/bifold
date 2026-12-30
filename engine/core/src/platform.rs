//! The small set of things that differ between operating systems.

use crate::error::{Error, Kind, Result};
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Moves an item to the Trash / Recycle Bin. Supplied by the front end because
/// the native implementations live in UI frameworks (AppKit, Shell).
/// Answers with the place it went to, if the system says so.
pub type Trasher = Box<dyn Fn(&Path) -> Result<Option<PathBuf>> + Send + Sync>;
static TRASHER: OnceLock<Trasher> = OnceLock::new();

pub fn set_trasher(t: Trasher) {
    let _ = TRASHER.set(t);
}
pub fn trash(path: &Path) -> Result<Option<PathBuf>> {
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

/// Whether this program has the rights of an administrator.
pub fn is_admin() -> bool {
    #[cfg(unix)]
    // SAFETY: always succeeds.
    return unsafe { libc::geteuid() } == 0;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        let (mut token, mut e, mut n) = (std::ptr::null_mut(), TOKEN_ELEVATION { TokenIsElevated: 0 }, 0);
        // SAFETY: live outputs of the sizes given; the token is closed after use.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let ok = GetTokenInformation(token, TokenElevation, (&raw mut e).cast(), size_of::<TOKEN_ELEVATION>() as u32, &mut n);
            CloseHandle(token);
            ok != 0 && e.TokenIsElevated != 0
        }
    }
}
/// Whether the system refused something that it allows an administrator.
pub fn admin_could(e: &io::Error) -> bool {
    let refused = match e.raw_os_error() {
        #[cfg(unix)]
        Some(libc::EACCES) => true,
        // On a Mac this is its own protection, which holds for administrators too.
        #[cfg(all(unix, not(target_os = "macos")))]
        Some(libc::EPERM) => true,
        // Access denied; elevation required
        #[cfg(windows)]
        Some(5 | 740) => true,
        _ => false,
    };
    refused && !is_admin() && !crate::admin::serving()
}
/// Whether taking `p` out of its folder is not allowed to this account.
pub fn lacks_rights(p: &Path) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: a valid C string.
        let shut = |p: &Path| cpath(p).is_ok_and(|c| check(unsafe { libc::access(c.as_ptr(), libc::W_OK) }).is_err_and(|e| admin_could(&e)));
        // A folder that moves gets another parent, which is a change to itself.
        p.parent().is_some_and(shut) || fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) && shut(p)
    }
    #[cfg(windows)]
    {
        let _ = p;
        false
    }
}
/// Only its owner and an administrator may change the attributes of a file.
pub fn is_anothers(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: always succeeds.
        let me = unsafe { libc::geteuid() };
        me != 0 && !crate::admin::serving() && fs::symlink_metadata(p).is_ok_and(|m| m.uid() != me)
    }
    #[cfg(windows)]
    {
        let _ = p;
        false
    }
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
/// The same between open files, for the helper with administrator rights. A
/// file that would run with the rights of its owner loses that: the owner
/// may be the administrator now.
#[cfg(unix)]
pub(crate) fn copy_metadata_open(from: &File, to: &File, meta: &Metadata) {
    use std::os::{fd::AsRawFd, unix::fs::PermissionsExt};
    let mode = meta.permissions().mode() & if meta.is_dir() { 0o7777 } else { 0o1777 };
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn fcopyfile(from: i32, to: i32, state: *mut libc::c_void, flags: u32) -> i32;
        }
        // Lists of access and extended attributes; the rest follows for every system.
        // SAFETY: both descriptors are open; a null state is documented as allowed.
        unsafe { fcopyfile(from.as_raw_fd(), to.as_raw_fd(), std::ptr::null_mut(), 0b101) };
    }
    let _ = from.as_raw_fd();
    if let Ok(t) = meta.modified() {
        let _ = to.set_times(fs::FileTimes::new().set_modified(t));
    }
    let _ = to.set_permissions(fs::Permissions::from_mode(mode));
    #[cfg(target_os = "macos")]
    if std::os::macos::fs::MetadataExt::st_flags(meta) & libc::UF_HIDDEN != 0 {
        // SAFETY: the descriptor is open.
        unsafe { libc::fchflags(to.as_raw_fd(), libc::UF_HIDDEN) };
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

/// A file whose content is in the cloud, so that reading it would download it.
pub fn is_elsewhere(m: &Metadata) -> bool {
    // SF_DATALESS
    #[cfg(target_os = "macos")]
    return std::os::macos::fs::MetadataExt::st_flags(m) & 0x4000_0000 != 0;
    // Offline, or recalled when opened or read
    #[cfg(windows)]
    return std::os::windows::fs::MetadataExt::file_attributes(m) & 0x44_1000 != 0;
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = m;
        false
    }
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

/// The top folder of the drive that holds `p`; none for one on the network,
/// where others would find what we leave there.
pub fn local_volume(p: &Path) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let s = volume(p.parent()?).filter(|s| s.f_flags & libc::MNT_LOCAL as u32 != 0)?;
        let name: Vec<u8> = s.f_mntonname.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
        String::from_utf8(name).ok().map(PathBuf::from)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::fs::MetadataExt;
        let c = cpath(p.parent()?).ok()?;
        // SAFETY: an all-zero statfs is valid, and the kernel fills it in.
        let mut s: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
            return None;
        }
        // NFS, SMB, SMB 2, CIFS, FUSE (also sshfs) and 9P
        if [0x6969, 0x517b, 0xfe53_4d42, 0xff53_4d42, 0x6573_5546, 0x0102_1997].contains(&(s.f_type as u32)) {
            return None;
        }
        let real = fs::canonicalize(p.parent()?).ok()?;
        let dev = fs::metadata(&real).ok()?.dev();
        real.ancestors().take_while(|a| fs::metadata(a).is_ok_and(|m| m.dev() == dev)).last().map(PathBuf::from)
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(Component::Prefix(x)) = p.components().next() else { return None };
        let (Prefix::Disk(d) | Prefix::VerbatimDisk(d)) = x.kind() else { return None };
        let root = format!("{}:\\", d as char);
        let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
        // SAFETY: a valid wide string. 4 is a network drive.
        (unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(w.as_ptr()) } != 4).then(|| root.into())
    }
}

/// Where something that was at `path` lies in the Trash, if the system did not
/// say. Of several, the one deleted closest to `time`.
pub fn find_in_trash(path: &Path, time: i64) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let found: Vec<(PathBuf, i64)> = {
        let _ = path;
        vec![]
    };
    #[cfg(windows)]
    let found: Vec<(PathBuf, i64)> = {
        // One folder for each user; those of others cannot be read.
        let bin = path.ancestors().last()?.join("$Recycle.Bin");
        fs::read_dir(bin).ok()?.flatten().flat_map(|d| in_recycle_bin(&d.path(), path)).collect()
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let found: Vec<(PathBuf, i64)> = {
        // SAFETY: always succeeds.
        let uid = unsafe { libc::getuid() };
        let home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(std::env::home_dir()?.join(".local/share")));
        let mut found = home.map(|h| in_trash_folder(&h.join("Trash"), Path::new("/"), path)).unwrap_or_default();
        if let Some(top) = local_volume(path) {
            for t in [top.join(".Trash").join(uid.to_string()), top.join(format!(".Trash-{uid}"))] {
                found.extend(in_trash_folder(&t, &top, path));
            }
        }
        found
    };
    found.into_iter().min_by_key(|(_, t)| t.abs_diff(time)).map(|(p, _)| p)
}
/// The freedesktop.org Trash: `info/x.trashinfo` says where `files/x` was.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn in_trash_folder(trash: &Path, top: &Path, path: &Path) -> Vec<(PathBuf, i64)> {
    let decode = |s: &str| {
        let (mut out, mut b) = (vec![], s.bytes());
        while let Some(c) = b.next() {
            let hex = |c: Option<u8>| (c? as char).to_digit(16);
            out.push(if c == b'%' && let (Some(h), Some(l)) = (hex(b.next()), hex(b.next())) { (h * 16 + l) as u8 } else { c });
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    fs::read_dir(trash.join("info")).into_iter().flatten().flatten().filter_map(|e| {
        let info = e.path();
        let name = e.file_name().to_str()?.strip_suffix(".trashinfo")?.to_string();
        let was = fs::read_to_string(&info).ok()?.lines().find_map(|l| l.strip_prefix("Path=").map(decode))?;
        let file = trash.join("files").join(name);
        (top.join(was) == path && fs::symlink_metadata(&file).is_ok()).then(|| (file, crate::ops::mtime_secs(&e.metadata().unwrap())))
    }).collect()
}
/// The Recycle Bin: `$Ixyz.txt` says where `$Rxyz.txt` was.
#[cfg_attr(not(windows), allow(dead_code))]
fn in_recycle_bin(bin: &Path, path: &Path) -> Vec<(PathBuf, i64)> {
    let want = path.to_string_lossy().to_lowercase();
    fs::read_dir(bin).into_iter().flatten().flatten().filter_map(|e| {
        let id = e.file_name().to_str()?.strip_prefix("$I")?.to_string();
        let d = fs::read(e.path()).ok()?;
        let num = |i: usize| d.get(i..i + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
        // Version 2 has the length of the name before it, version 1 a fixed size.
        let name = if num(0)? == 2 { d.get(28..)? } else { d.get(24..)? };
        let was: Vec<u16> = name.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|c| *c != 0).collect();
        let file = bin.join(format!("$R{id}"));
        // From 100 ns since 1601 to seconds since 1970
        let time = (num(16)? / 10_000_000) as i64 - 11_644_473_600;
        (String::from_utf16_lossy(&was).to_lowercase() == want && fs::symlink_metadata(&file).is_ok()).then_some((file, time))
    }).collect()
}
/// Something came back from the Trash: its note there goes too.
pub fn left_trash(at: &Path) {
    let (Some(dir), Some(name)) = (at.parent(), at.file_name().and_then(|n| n.to_str())) else { return };
    if cfg!(windows) {
        if let Some(id) = name.strip_prefix("$R") {
            let _ = fs::remove_file(dir.join(format!("$I{id}")));
        }
    } else if !cfg!(target_os = "macos") && dir.file_name().is_some_and(|n| n == "files") {
        let _ = fs::remove_file(dir.with_file_name("info").join(format!("{name}.trashinfo")));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_things_in_the_linux_trash() {
        let t = tempfile::tempdir().unwrap();
        for d in ["info", "files"] {
            fs::create_dir(t.path().join(d)).unwrap();
        }
        fs::write(t.path().join("files/a b.txt.2"), "x").unwrap();
        fs::write(t.path().join("info/a b.txt.2.trashinfo"), "[Trash Info]\nPath=/home/me/%C3%A9/a%20b.txt\nDeletionDate=2026-12-25T10:00:00\n").unwrap();
        fs::write(t.path().join("info/gone.trashinfo"), "[Trash Info]\nPath=/home/me/gone\n").unwrap();
        let find = |p: &str| in_trash_folder(t.path(), Path::new("/"), Path::new(p)).into_iter().map(|f| f.0).collect::<Vec<_>>();
        assert_eq!(find("/home/me/é/a b.txt"), [t.path().join("files/a b.txt.2")]);
        assert!(find("/home/me/gone").is_empty() && find("/home/me/other").is_empty());
    }

    #[test]
    fn finds_things_in_the_recycle_bin() {
        let t = tempfile::tempdir().unwrap();
        let note = |id: &str, name: &str, secs: u64| {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let mut d = vec![];
            for n in [2, 5, (secs + 11_644_473_600) * 10_000_000] {
                d.extend(u64::to_le_bytes(n));
            }
            d.extend((name.len() as u32).to_le_bytes());
            d.extend(name.iter().flat_map(|c| c.to_le_bytes()));
            fs::write(t.path().join(format!("$I{id}")), d).unwrap();
            fs::write(t.path().join(format!("$R{id}")), "x").unwrap();
        };
        note("AAAAAA.txt", r"C:\Users\me\Notes.txt", 1000);
        note("BBBBBB.txt", r"C:\Users\me\Other.txt", 2000);
        assert_eq!(in_recycle_bin(t.path(), Path::new(r"c:\users\me\notes.TXT")), [(t.path().join("$RAAAAAA.txt"), 1000)]);
        fs::write(t.path().join("$Ibroken"), [2, 0]).unwrap();
        assert!(in_recycle_bin(t.path(), Path::new(r"C:\x")).is_empty());
    }
}
