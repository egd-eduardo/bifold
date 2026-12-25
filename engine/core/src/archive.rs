//! Reading and writing archives.
//!
//! Every format is reduced to one operation, [`visit`]: walk the entries in
//! order and offer each one's data as a stream. Listing, extraction, search and
//! repacking are all built on it.
//!
//! Extraction treats archives as hostile. Entries are written to a new private
//! folder next to the destination, names are cleaned so nothing can climb out of
//! it, links are created last and only if they stay inside, and the result is
//! then moved into place with the same conflict handling as any other move.

use crate::t;
use crate::error::{At, Error, Kind, Result};
use crate::job::JobCtl;
use crate::listing::{self, Entry};
use crate::ops::{self, Options, Report};
use crate::platform;
use bzip2::read::MultiBzDecoder;
use chrono::{Datelike, Local, TimeZone, Timelike};
use flate2::read::MultiGzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// Output beyond this size *and* ratio needs the user's explicit consent.
const BOMB_BYTES: u64 = 1 << 30;
const BOMB_RATIO: u64 = 200;
const MAX_ENTRIES: usize = 5_000_000;
const XZ_MEMORY_KB: u32 = 1 << 20;
/// The largest dictionary 7-Zip offers in its own window is 1.5 GB.
const SEVENZ_MEMORY_KB: usize = 2 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    Gz,
    Bz2,
    Xz,
    /// RAR, CAB, ISO, CPIO and XAR through the system's libarchive. Read-only.
    System,
}
use Format::*;

impl Format {
    pub fn from_name(path: &Path) -> Option<Self> {
        let mut n = path.file_name()?.to_string_lossy().to_lowercase();
        if n.ends_with(".001") {
            n.truncate(n.len() - 4);
        }
        let table: [(&[&str], Format); 10] = [
            (&[".tar.gz", ".tgz"], TarGz),
            (&[".tar.bz2", ".tbz", ".tbz2"], TarBz2),
            (&[".tar.xz", ".txz"], TarXz),
            (&[".zip"], Zip),
            (&[".7z"], SevenZ),
            (&[".tar"], Tar),
            (&[".gz"], Gz),
            (&[".bz2"], Bz2),
            (&[".xz"], Xz),
            (&[".rar", ".cab", ".iso", ".cpio", ".xar"], System),
        ];
        table.into_iter().find(|(e, _)| e.iter().any(|e| n.ends_with(e) && n.len() > e.len())).map(|t| t.1)
    }
    /// By name, then by content, so `.jar` or `.docx` can be opened on request.
    pub fn detect(path: &Path) -> Option<Self> {
        Self::from_name(path).or_else(|| {
            let mut head = [0u8; 512];
            let n = ops::read_full(&mut File::open(path).ok()?, &mut head).ok()?;
            let h = &head[..n];
            Some(match h {
                _ if h.starts_with(b"PK\x03\x04") || h.starts_with(b"PK\x05\x06") => Zip,
                _ if h.starts_with(b"7z\xbc\xaf\x27\x1c") => SevenZ,
                _ if h.starts_with(b"Rar!\x1a\x07") => System,
                _ if h.starts_with(b"\x1f\x8b") => Gz,
                _ if h.starts_with(b"BZh") => Bz2,
                _ if h.starts_with(b"\xfd7zXZ\0") => Xz,
                _ if h.get(257..262) == Some(b"ustar") => Tar,
                _ => return None,
            })
        })
    }
    pub fn can_modify(self) -> bool {
        matches!(self, Zip | SevenZ | Tar | TarGz | TarBz2 | TarXz)
    }
}
fn format_of(path: &Path) -> Result<Format> {
    Format::detect(path).ok_or_else(|| Error::new(Kind::Unsupported, "This is not a supported archive").at(path))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    File,
    Dir,
    Symlink,
    Hardlink(String),
    Other,
}
#[derive(Debug, Clone, Serialize)]
pub struct Item {
    /// Exactly as stored, but with `/` separators. Not safe to use as a path.
    pub name: String,
    pub what: What,
    pub size: u64,
    pub packed: u64,
    pub mtime: i64,
    pub mode: Option<u32>,
    pub encrypted: bool,
}

/// The entry's path as safe components, or `None` if it points outside.
fn clean(name: &str) -> Option<Vec<&str>> {
    let mut out = vec![];
    for c in name.split('/') {
        match c {
            "" | "." => {}
            ".." => return None,
            c if c.contains('\0') || (cfg!(windows) && !ops::windows_safe(c)) => return None,
            c => out.push(c),
        }
    }
    (!out.is_empty()).then_some(out)
}

// ---------------------------------------------------------------- volumes

trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// `name.7z.001`, `.002`, … presented as one file.
struct Volumes {
    parts: Vec<(File, u64)>,
    pos: u64,
    len: u64,
}
impl Read for Volumes {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut start = 0;
        for (f, len) in &mut self.parts {
            if self.pos < start + *len {
                let off = self.pos - start;
                f.seek(SeekFrom::Start(off))?;
                let n = f.take(*len - off).read(buf)?;
                self.pos += n as u64;
                return Ok(n);
            }
            start += *len;
        }
        Ok(0)
    }
}
impl Seek for Volumes {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => self.len as i128 + n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
        };
        self.pos = u64::try_from(p).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}
fn is_split(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "001")
}
fn open_input(path: &Path) -> Result<Box<dyn ReadSeek>> {
    if !is_split(path) {
        return Ok(Box::new(BufReader::with_capacity(1 << 16, File::open(path).at(path)?)));
    }
    let (mut parts, mut len) = (vec![], 0);
    for n in 1.. {
        let p = path.with_extension(format!("{n:03}"));
        match File::open(&p) {
            Ok(f) => {
                let l = f.metadata().at(&p)?.len();
                len += l;
                parts.push((f, l));
            }
            Err(e) if n > 1 && e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(Error::from(e).at(&p)),
        }
    }
    Ok(Box::new(BufReader::with_capacity(1 << 16, Volumes { parts, pos: 0, len })))
}

// ---------------------------------------------------------------- errors

fn zip_err(e: zip::result::ZipError) -> Error {
    use zip::result::ZipError as Z;
    match e {
        Z::Io(e) => e.into(),
        Z::InvalidPassword => Error::new(Kind::WrongPassword, "The password is incorrect"),
        Z::UnsupportedArchive(m) if m.to_lowercase().contains("password") => need_password(),
        Z::UnsupportedArchive(m) => Error::new(Kind::Unsupported, m),
        Z::CompressionMethodNotSupported(n) => Error::new(Kind::Unsupported, t!("Compression method {} is not supported", n)),
        e => Error::new(Kind::Corrupt, t!("The archive is damaged: {}", e)),
    }
}
fn need_password() -> Error {
    Error::new(Kind::PasswordRequired, "This archive is protected with a password")
}
fn sz_err(e: sevenz_rust2::Error, had_password: bool) -> Error {
    use sevenz_rust2::Error as S;
    let wrong = || Error::new(Kind::WrongPassword, "The password is incorrect");
    match e {
        S::Io(e, _) | S::FileOpen(e, _) => {
            let e = Error::from(e);
            if had_password && e.kind == Kind::Corrupt { wrong() } else { e }
        }
        S::PasswordRequired => need_password(),
        S::MaybeBadPassword(_) if had_password => wrong(),
        S::MaybeBadPassword(_) => need_password(),
        S::ChecksumVerificationFailed | S::NextHeaderCrcMismatch if had_password => wrong(),
        S::MaxMemLimited { .. } => Error::new(Kind::Unsafe, "This archive asks for more than 2 GB of memory, which is typical of a malicious file"),
        S::UnsupportedCompressionMethod(m) => Error::new(Kind::Unsupported, t!("Compression method {} is not supported", m)),
        S::Unsupported(m) => Error::new(Kind::Unsupported, m),
        e => Error::new(Kind::Corrupt, t!("The archive is damaged: {}", e)),
    }
}

// ---------------------------------------------------------------- reading

const S_IFMT: u32 = 0o170000;
const S_IFLNK: u32 = 0o120000;

fn zip_item(e: &zip::read::ZipFile<'_, Box<dyn ReadSeek>>) -> Result<Item> {
    Ok(Item {
        name: e.name().map_err(zip_err)?.replace('\\', "/"),
        what: if e.is_dir() { What::Dir } else if e.is_symlink() { What::Symlink } else { What::File },
        size: e.size(),
        packed: e.compressed_size(),
        mtime: e
            .extra_data_fields()
            .find_map(|f| match f {
                zip::ExtraField::ExtendedTimestamp(t) => t.mod_time().map(i64::from),
                _ => None,
            })
            .or_else(|| {
                let d = e.last_modified()?;
                Local
                    .with_ymd_and_hms(d.year().into(), d.month().into(), d.day().into(), d.hour().into(), d.minute().into(), d.second().into())
                    .earliest()
                    .map(|t| t.timestamp())
            })
            .unwrap_or(0),
        mode: e.unix_mode(),
        encrypted: e.encrypted(),
    })
}
fn sz_item(a: &sevenz_rust2::Archive, i: Option<usize>, e: &sevenz_rust2::ArchiveEntry) -> Item {
    // 7-Zip on Unix keeps the Unix mode in the upper half of the attributes.
    let mode = (e.has_windows_attributes && e.windows_attributes & 0x8000 != 0).then_some(e.windows_attributes >> 16);
    Item {
        name: e.name.replace('\\', "/"),
        what: if e.is_directory { What::Dir } else if mode.is_some_and(|m| m & S_IFMT == S_IFLNK) { What::Symlink } else { What::File },
        size: e.size,
        packed: e.compressed_size,
        mtime: if e.has_last_modified_date { ops::unix_secs(e.last_modified_date.into()) } else { 0 },
        mode,
        encrypted: i.is_some_and(|i| a.is_file_encrypted(i)),
    }
}

/// The system's bsdtar converting some other format to a tar stream.
struct SystemTar(Child);
impl SystemTar {
    fn open(path: &Path) -> Result<Self> {
        let exe = platform::system_bsdtar()
            .ok_or_else(|| Error::new(Kind::Unsupported, "This system has no tool that can read this archive").at(path))?;
        let mut from = std::ffi::OsString::from("@");
        from.push(path);
        Ok(Self(
            Command::new(exe)
                .env("LC_ALL", "en_US.UTF-8")
                .args(["-c", "-f", "-", "--format", "pax"])
                .arg(from)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .at(path)?,
        ))
    }
    fn finish(mut self) -> Result<()> {
        io::copy(self.0.stdout.as_mut().unwrap(), &mut io::sink())?;
        let mut msg = String::new();
        let _ = self.0.stderr.take().unwrap().take(4096).read_to_string(&mut msg);
        if self.0.wait()?.success() {
            return Ok(());
        }
        let m = msg.lines().next().unwrap_or("").trim_start_matches("bsdtar: ").trim_start_matches("tar.exe: ").to_string();
        let kind = if m.to_lowercase().contains("encrypt") { Kind::Unsupported } else { Kind::Corrupt };
        Err(Error::new(kind, t!("The archive could not be read: {}", m)))
    }
}
impl Drop for SystemTar {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

type Visitor<'a> = dyn FnMut(&Item, &mut dyn Read) -> Result<bool> + 'a;

/// Walk all entries in order. The visitor returns `false` to stop early.
pub fn visit(path: &Path, password: Option<&str>, f: &mut Visitor) -> Result<()> {
    visit_as(format_of(path)?, path, password, f).at(path)
}
fn visit_as(format: Format, path: &Path, password: Option<&str>, f: &mut Visitor) -> Result<()> {
    let bz = |r| MultiBzDecoder::new(r);
    let xz = |r| lzma_rust2::XzReader::new_mem_limit(r, true, XZ_MEMORY_KB);
    match format {
        Zip => {
            let mut z = zip::ZipArchive::new(open_input(path)?).map_err(zip_err)?;
            for i in 0..z.len() {
                let item = zip_item(&z.by_index_raw(i).map_err(zip_err)?)?;
                let mut e = match password {
                    Some(p) if item.encrypted => z.by_index_decrypt(i, p.as_bytes()),
                    // Let the caller see an entry it may want to pass over.
                    None if item.encrypted => {
                        if !f(&item, &mut Refuse)? {
                            return Ok(());
                        }
                        continue;
                    }
                    _ => z.by_index(i),
                }
                .map_err(zip_err)?;
                if !f(&item, &mut e)? {
                    return Ok(());
                }
            }
            Ok(())
        }
        SevenZ => {
            let had = password.is_some();
            let pw = password.map(sevenz_rust2::Password::new).unwrap_or_default();
            let mut r = sevenz_rust2::ArchiveReader::new_with_memory_limit(open_input(path)?, pw, SEVENZ_MEMORY_KB).map_err(|e| sz_err(e, had))?;
            let a = r.archive().clone();
            let index: HashMap<&str, usize> = a.files.iter().enumerate().map(|(i, e)| (e.name.as_str(), i)).collect();
            r.for_each_entries_with_decision(|e, data| {
                let item = sz_item(&a, index.get(e.name.as_str()).copied(), e);
                match f(&item, data) {
                    Ok(true) => Ok(sevenz_rust2::EntryDecision::Continue),
                    Ok(false) => Ok(sevenz_rust2::EntryDecision::Stop),
                    Err(e) => Err(sevenz_rust2::Error::Io(e.into(), "".into())),
                }
            })
            .map_err(|e| sz_err(e, had))
        }
        Tar => visit_tar(open_input(path)?, f),
        TarGz => visit_tar(MultiGzDecoder::new(open_input(path)?), f),
        TarBz2 => visit_tar(bz(open_input(path)?), f),
        TarXz => visit_tar(xz(open_input(path)?), f),
        System => {
            let mut t = SystemTar::open(path)?;
            let r = visit_tar(t.0.stdout.as_mut().unwrap(), &mut |i: &Item, d: &mut dyn Read| f(i, d));
            match r {
                // The tool's own message explains a broken stream far better.
                Err(e) if e.kind == Kind::Corrupt || e.kind == Kind::Io => t.finish().and(Err(e)),
                Err(e) => Err(e),
                Ok(()) => t.finish(),
            }
        }
        Gz | Bz2 | Xz => {
            let m = fs::metadata(path)?;
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let item = Item { name, what: What::File, size: 0, packed: m.len(), mtime: ops::mtime_secs(&m), mode: None, encrypted: false };
            let r = open_input(path)?;
            let mut d: Box<dyn Read> = match format {
                Gz => Box::new(MultiGzDecoder::new(r)),
                Bz2 => Box::new(bz(r)),
                _ => Box::new(xz(r)),
            };
            f(&item, &mut d).map(drop)
        }
    }
}
/// Stands in for the data of an entry that needs a password we do not have.
struct Refuse;
impl Read for Refuse {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(need_password().into())
    }
}
fn visit_tar(r: impl Read, f: &mut Visitor) -> Result<()> {
    let mut a = tar::Archive::new(r);
    for e in a.entries()? {
        let mut e = e?;
        let link = |e: &tar::Entry<_>| e.link_name_bytes().map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let t = e.header().entry_type();
        let what = match t {
            _ if t.is_dir() => What::Dir,
            _ if t.is_symlink() => What::Symlink,
            _ if t.is_hard_link() => What::Hardlink(link(&e)),
            _ if t.is_file() || t.is_contiguous() || t.is_gnu_sparse() => What::File,
            _ if t.is_pax_global_extensions() => continue,
            _ => What::Other,
        };
        let target = link(&e);
        let item = Item {
            name: String::from_utf8_lossy(&e.path_bytes()).into_owned(),
            size: if what == What::File { e.size() } else { 0 },
            packed: 0,
            mtime: e.header().mtime().unwrap_or(0) as i64,
            mode: e.header().mode().ok(),
            encrypted: false,
            what,
        };
        let more = if item.what == What::Symlink { f(&item, &mut target.as_bytes())? } else { f(&item, &mut e)? };
        if !more {
            return Ok(());
        }
    }
    // The compressor's checksum comes after the last entry. Without reading up
    // to it, damage inside a file would go unnoticed.
    io::copy(&mut a.into_inner().take(64 << 20), &mut io::sink())?;
    Ok(())
}

/// All entries. Reads only the index where the format has one. Cached, because
/// browsing asks for the same list at every step.
pub fn entries(path: &Path, password: Option<&str>) -> Result<Arc<Vec<Item>>> {
    type Key = (PathBuf, u64, i64, Option<String>);
    static CACHE: Mutex<Vec<(Key, Arc<Vec<Item>>)>> = Mutex::new(vec![]);
    let m = fs::metadata(path).at(path)?;
    let key = (path.to_path_buf(), m.len(), ops::mtime_secs(&m), password.map(String::from));
    if let Some((_, v)) = CACHE.lock().unwrap().iter().find(|(k, _)| *k == key) {
        return Ok(v.clone());
    }
    let list = match format_of(path)? {
        Zip => {
            let mut z = zip::ZipArchive::new(open_input(path)?).map_err(zip_err).at(path)?;
            (0..z.len()).map(|i| zip_item(&z.by_index_raw(i).map_err(zip_err)?)).collect::<Result<Vec<_>>>().at(path)?
        }
        SevenZ => {
            let pw = password.map(sevenz_rust2::Password::new).unwrap_or_default();
            let a = sevenz_rust2::Archive::read_with_memory_limit(&mut open_input(path)?, &pw, SEVENZ_MEMORY_KB).map_err(|e| sz_err(e, password.is_some())).at(path)?;
            a.files.iter().enumerate().map(|(i, e)| sz_item(&a, Some(i), e)).collect()
        }
        _ => {
            let mut v = vec![];
            visit(path, password, &mut |i, _| {
                v.push(i.clone());
                if v.len() > MAX_ENTRIES { Err(Error::new(Kind::Unsafe, "The archive contains too many entries")) } else { Ok(true) }
            })?;
            v
        }
    };
    let list = Arc::new(list);
    let mut c = CACHE.lock().unwrap();
    c.retain(|(k, _)| k.0 != path);
    if c.len() >= 4 {
        c.remove(0);
    }
    c.push((key, list.clone()));
    Ok(list)
}

/// One folder of an archive, in the shape a panel expects.
pub fn list_dir(path: &Path, inner: &str, password: Option<&str>) -> Result<Vec<Entry>> {
    let want: Vec<&str> = inner.split('/').filter(|c| !c.is_empty()).collect();
    let all = entries(path, password)?;
    let mut out: BTreeMap<&str, Entry> = BTreeMap::new();
    let mut found = want.is_empty();
    for i in all.iter() {
        let Some(parts) = clean(&i.name) else { continue };
        if !parts.starts_with(&want) {
            continue;
        }
        found = true;
        let Some(&name) = parts.get(want.len()) else { continue };
        let direct = parts.len() == want.len() + 1;
        let e = out.entry(name).or_insert_with(|| Entry { name: name.into(), ..Entry::default() });
        if !direct || i.what == What::Dir {
            // Many archives never mention their folders, only the files inside.
            e.flags = (e.flags | listing::DIR) & !listing::SIZE_KNOWN;
            e.size = 0;
        }
        if direct {
            (e.mtime, e.mode) = (i.mtime, i.mode.unwrap_or(0));
            if i.what != What::Dir && !e.is(listing::DIR) {
                (e.size, e.packed) = (i.size, i.packed);
                e.flags |= listing::SIZE_KNOWN;
            }
            if i.what == What::Symlink {
                e.flags |= listing::SYMLINK;
            }
        }
        if i.encrypted {
            e.flags |= listing::ENCRYPTED;
        }
        if name.starts_with('.') {
            e.flags |= listing::HIDDEN;
        }
    }
    if !found {
        return Err(Error::new(Kind::NotFound, "This folder no longer exists in the archive").at(path));
    }
    Ok(out.into_values().collect())
}

// ---------------------------------------------------------------- extraction

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Extract {
    pub archive: PathBuf,
    /// Entries (files or whole folders) to extract; empty means everything.
    pub items: Vec<String>,
    /// Folder within the archive that maps to the destination.
    pub base: String,
    pub dest: PathBuf,
    pub password: Option<String>,
    /// The user has agreed to a suspiciously large result.
    pub allow_huge: bool,
}

fn is_or_under(parts: &[&str], root: &[&str]) -> bool {
    parts.starts_with(root)
}

/// A link target is safe if it climbs no further than the extraction root and
/// never uses `..` after a named folder (which could itself be a link).
fn link_is_contained(link: &[&str], target: &str) -> bool {
    if target.is_empty() || target.starts_with(['/', '\\']) || target.contains(['\0']) || (cfg!(windows) && target.contains(':')) {
        return false;
    }
    let parts: Vec<&str> = target.split(['/', '\\']).filter(|c| !c.is_empty() && *c != ".").collect();
    let ups = parts.iter().take_while(|c| **c == "..").count();
    ups < link.len() && !parts[ups..].contains(&"..")
}

struct Unpacked {
    dir: tempfile::TempDir,
    files: u64,
    errors: Vec<Error>,
}

/// Unpack into a new private folder inside `x.dest`.
fn unpack(ctl: &JobCtl, x: &Extract) -> Result<Unpacked> {
    let password = x.password.as_deref();
    let base: Vec<&str> = x.base.split('/').filter(|c| !c.is_empty()).collect();
    let roots: Vec<Vec<&str>> = x.items.iter().filter_map(|i| clean(i)).collect();
    let wanted = |p: &[&str]| p.starts_with(&base) && (roots.is_empty() || roots.iter().any(|r| is_or_under(p, r)));

    let format = format_of(&x.archive)?;
    if matches!(format, Zip | SevenZ) {
        let list = entries(&x.archive, password)?;
        let sel = list.iter().filter(|i| clean(&i.name).is_some_and(|p| wanted(&p)));
        let (n, b) = sel.fold((0, 0u64), |(n, b), i| (n + 1, b.saturating_add(i.size)));
        ctl.totals(n, b);
    }
    ctl.phase("Extracting");

    // All volumes together, if there are several.
    let packed = open_input(&x.archive)?.seek(SeekFrom::End(0)).at(&x.archive)?;
    let limit = if x.allow_huge { u64::MAX } else { BOMB_BYTES.max(packed.saturating_mul(BOMB_RATIO)) };
    let quarantine = platform::quarantine(&x.archive);
    let dir = tempfile::Builder::new().prefix(".bifold-extract-").tempdir_in(&x.dest).at(&x.dest)?;
    let mut out = Unpacked { dir, files: 0, errors: vec![] };
    let root = out.dir.path().to_path_buf();
    let mut links: Vec<(PathBuf, String)> = vec![];
    let mut dirs: Vec<(PathBuf, i64, Option<u32>)> = vec![];
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let (mut total, mut count) = (0u64, 0usize);
    let mut buf = vec![0u8; 1 << 18];
    let too_big = || Error::new(Kind::Expands, t!("This archive expands to more than {} times its size, which is typical of a malicious file", BOMB_RATIO));

    visit(&x.archive, password, &mut |i, data| {
        ctl.checkpoint()?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(Error::new(Kind::Unsafe, "The archive contains too many entries"));
        }
        let Some(parts) = clean(&i.name) else {
            if roots.is_empty() && base.is_empty() && !i.name.trim_matches(['/', '.']).is_empty() {
                out.errors.push(Error::new(Kind::Unsafe, "Skipped: this entry tries to write outside the destination").at(&i.name));
            }
            return Ok(true);
        };
        if !wanted(&parts) || parts.len() == base.len() {
            return Ok(true);
        }
        let rel = &parts[base.len()..];
        let path = rel.iter().fold(root.clone(), |p, c| p.join(c));
        ctl.current(&i.name);
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).at(&i.name)?;
        }
        match &i.what {
            What::Dir => {
                fs::create_dir_all(&path).at(&i.name)?;
                dirs.push((path, i.mtime, i.mode));
            }
            What::Other => out.errors.push(Error::new(Kind::Unsupported, "Skipped: devices and pipes are not extracted").at(&i.name)),
            What::Symlink => {
                let mut t = String::new();
                data.take(4096).read_to_string(&mut t).map_err(Error::from)?;
                if link_is_contained(rel, &t) {
                    links.push((path, t));
                } else {
                    out.errors.push(Error::new(Kind::Unsafe, "Skipped: this link points outside the extracted folder").at(&i.name));
                }
            }
            What::Hardlink(to) => {
                let from = clean(to).filter(|p| p.starts_with(&base)).map(|p| p[base.len()..].iter().fold(root.clone(), |a, c| a.join(c)));
                match from {
                    Some(f) if seen.contains(&f) => {
                        // Each of these is a full copy, from an entry of a few bytes.
                        total = total.saturating_add(fs::metadata(&f).at(&i.name)?.len());
                        if total > limit {
                            return Err(too_big());
                        }
                        fs::copy(&f, &path).at(&i.name)?;
                        seen.insert(path);
                        out.files += 1;
                    }
                    _ => out.errors.push(Error::new(Kind::Unsupported, "Skipped: the file this link refers to is not being extracted").at(&i.name)),
                }
            }
            What::File => {
                if seen.contains(&path) {
                    fs::remove_file(&path).at(&i.name)?; // later entries supersede earlier ones
                }
                let mut f = match File::create_new(&path) {
                    Ok(f) => f,
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        out.errors.push(Error::new(Kind::AlreadyExists, "Skipped: another entry has the same name on this file system").at(&i.name));
                        return Ok(true);
                    }
                    Err(e) => return Err(Error::from(e).at(&i.name)),
                };
                loop {
                    ctl.checkpoint()?;
                    let n = data.read(&mut buf).at(&i.name)?;
                    if n == 0 {
                        break;
                    }
                    total += n as u64;
                    if total > limit {
                        return Err(too_big());
                    }
                    f.write_all(&buf[..n]).at(&i.name)?;
                    ctl.tick(0, n as u64);
                }
                drop(f);
                if let Some(q) = &quarantine {
                    platform::set_quarantine(&path, q);
                }
                finish_entry(&path, i.mtime, i.mode, false);
                seen.insert(path);
                out.files += 1;
            }
        }
        ctl.tick(1, 0);
        Ok(true)
    })?;

    // Only now, so that no entry could have been written through a link.
    for (path, target) in links {
        if fs::symlink_metadata(&path).is_err() {
            platform::create_symlink(Path::new(&target), &path).at(&path)?;
            out.files += 1;
        }
    }
    for (p, t, m) in dirs.into_iter().rev() {
        // An app is a folder, and the system looks at the marker on that too.
        if let (true, Some(q)) = (cfg!(target_os = "macos"), &quarantine) {
            platform::set_quarantine(&p, q);
        }
        finish_entry(&p, t, m, true);
    }
    Ok(out)
}
fn finish_entry(p: &Path, mtime: i64, mode: Option<u32>, dir: bool) {
    if let Some(m) = mode.filter(|m| m & 0o777 != 0) {
        // Never setuid, setgid or writable by others, whatever the archive says.
        let _ = platform::set_mode(p, m & 0o755 | if dir { 0o700 } else { 0o400 });
    }
    if mtime > 0 {
        let _ = platform::set_mtime(p, mtime);
    }
}

pub fn extract(ctl: &JobCtl, x: &Extract, opts: &Options) -> Result<Report> {
    if opts.private {
        return extract_now(ctl, x, opts);
    }
    let entry = || crate::history::describe(crate::history::What::Extract, &[&x.archive], Some(&x.dest));
    crate::history::record(ctl, entry, || extract_now(ctl, x, opts), |r| Some(r))
}
fn extract_now(ctl: &JobCtl, x: &Extract, opts: &Options) -> Result<Report> {
    crate::history::make_dirs(ctl, &x.dest)?;
    let u = unpack(ctl, x)?;
    let mut pairs = vec![];
    for e in fs::read_dir(u.dir.path()).at(&x.dest)? {
        let e = e.at(&x.dest)?;
        pairs.push((e.path(), x.dest.join(e.file_name())));
    }
    pairs.sort();
    let mut r = ops::run_transfer(ctl, &pairs, opts, true)?;
    r.done = u.files.saturating_sub(r.skipped);
    r.errors.splice(0..0, u.errors);
    Ok(r)
}

/// Read every entry to its end, which verifies all checksums.
pub fn test(ctl: &JobCtl, path: &Path, password: Option<&str>) -> Result<u64> {
    ctl.phase("Testing");
    let mut n = 0;
    let mut buf = vec![0; 1 << 18];
    visit(path, password, &mut |i, data| {
        ctl.current(&i.name);
        if i.what == What::File {
            loop {
                ctl.checkpoint()?;
                match data.read(&mut buf).at(&i.name)? {
                    0 => break,
                    k => ctl.tick(0, k as u64),
                }
            }
            n += 1;
        }
        Ok(true)
    })?;
    Ok(n)
}

// ---------------------------------------------------------------- writing

#[derive(Debug, Clone, Deserialize)]
pub struct Create {
    pub sources: Vec<PathBuf>,
    pub output: PathBuf,
    pub format: Format,
    /// 0 (store) to 9 (smallest).
    #[serde(default = "default_level")]
    pub level: u32,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
}
fn default_level() -> u32 {
    6
}

/// Reports progress and honours cancellation for whatever reads through it.
struct Tracked<'a, R> {
    inner: R,
    ctl: &'a JobCtl,
}
impl<R: Read> Read for Tracked<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.ctl.checkpoint()?;
        let n = self.inner.read(buf)?;
        self.ctl.tick(0, n as u64);
        Ok(n)
    }
}

struct Source {
    path: PathBuf,
    name: String,
    meta: fs::Metadata,
}
/// Everything below `sources`, parents first, named relative to each source's parent.
fn gather(ctl: &JobCtl, sources: &[PathBuf], prefix: &str, skip: &Path) -> Result<Vec<Source>> {
    fn walk(ctl: &JobCtl, path: &Path, name: String, skip: &Path, out: &mut Vec<Source>) -> Result<()> {
        ctl.checkpoint()?;
        if path == skip {
            return Ok(());
        }
        let meta = fs::symlink_metadata(path).at(path)?;
        let dir = meta.is_dir();
        let children = if dir {
            let mut c = fs::read_dir(path).at(path)?.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>().at(path)?;
            c.sort();
            c
        } else {
            vec![]
        };
        if dir || meta.is_file() || meta.file_type().is_symlink() {
            out.push(Source { path: path.into(), name: name.clone(), meta });
        }
        for c in children {
            walk(ctl, &path.join(&c), format!("{name}/{}", c.to_string_lossy()), skip, out)?;
        }
        Ok(())
    }
    let mut out = vec![];
    for s in sources {
        let n = s.file_name().ok_or_else(|| Error::invalid("This item cannot be archived").at(s))?.to_string_lossy();
        let name = if prefix.is_empty() { n.into_owned() } else { format!("{}/{n}", prefix.trim_matches('/')) };
        walk(ctl, s, name, skip, &mut out)?;
    }
    ctl.totals(out.len() as u64, out.iter().filter(|s| s.meta.is_file()).map(|s| s.meta.len()).sum());
    Ok(out)
}
fn link_text(p: &Path) -> Result<String> {
    Ok(fs::read_link(p).at(p)?.to_string_lossy().into_owned())
}

pub fn create(ctl: &JobCtl, c: &Create) -> Result<()> {
    ctl.phase("Preparing");
    if c.password.as_deref() == Some("") {
        return Err(Error::invalid("The password is empty"));
    }
    if c.password.is_some() && !matches!(c.format, Zip | SevenZ) {
        return Err(Error::new(Kind::Unsupported, "Only ZIP and 7z archives can have a password"));
    }
    if !c.overwrite && fs::symlink_metadata(&c.output).is_ok() {
        return Err(Error::new(Kind::AlreadyExists, "An archive with this name already exists").at(&c.output));
    }
    crate::history::record(ctl, || crate::history::describe(crate::history::What::NewFile, &[&c.output], c.output.parent()), || create_now(ctl, c), |_| None)
}
fn create_now(ctl: &JobCtl, c: &Create) -> Result<()> {
    let tmp = ops::temp_sibling(&c.output);
    let r = (|| {
        let items = gather(ctl, &c.sources, "", &tmp)?;
        ctl.phase("Compressing");
        write_archive(ctl, c, &items, &tmp)?;
        platform::sync_path(&tmp).at(&c.output)?;
        if c.overwrite && fs::symlink_metadata(&c.output).is_ok() {
            ctl.keep(&c.output);
        }
        if c.overwrite { fs::rename(&tmp, &c.output) } else { platform::rename_noreplace(&tmp, &c.output) }.inspect_err(|_| ctl.not_replaced()).at(&c.output)?;
        ctl.wrote(&c.output);
        Ok(())
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    ctl.flush();
    r
}

fn write_archive(ctl: &JobCtl, c: &Create, items: &[Source], tmp: &Path) -> Result<()> {
    let level = c.level.min(9);
    let create_file = || File::create_new(tmp).at(&c.output);
    let gz = flate2::Compression::new(level);
    let bz = bzip2::Compression::new(level.max(1));
    let xz = || lzma_rust2::XzOptions::with_preset(level);
    match c.format {
        Zip => {
            let mut z = zip::ZipWriter::new(BufWriter::new(create_file()?));
            items.iter().try_for_each(|s| add_zip(ctl, &mut z, s, level, c.password.as_deref()))?;
            z.finish().map_err(zip_err)?.flush()?;
        }
        SevenZ => write_7z(ctl, items, create_file()?, level, c.password.as_deref())?,
        Tar => write_tar(ctl, items, BufWriter::new(create_file()?))?.flush()?,
        TarGz => write_tar(ctl, items, flate2::write::GzEncoder::new(BufWriter::new(create_file()?), gz))?.finish()?.flush()?,
        TarBz2 => write_tar(ctl, items, bzip2::write::BzEncoder::new(BufWriter::new(create_file()?), bz))?.finish()?.flush()?,
        TarXz => {
            let w = lzma_rust2::XzWriter::new(BufWriter::new(create_file()?), xz())?;
            write_tar(ctl, items, w)?.finish()?.flush()?
        }
        Gz | Bz2 | Xz => {
            let [s] = items else {
                return Err(Error::invalid("This format holds exactly one file. Choose TAR.GZ, ZIP or 7z for more"));
            };
            if !s.meta.is_file() {
                return Err(Error::invalid("This format holds exactly one file. Choose TAR.GZ, ZIP or 7z for folders"));
            }
            let mut r = Tracked { inner: File::open(&s.path).at(&s.path)?, ctl };
            let out = BufWriter::new(create_file()?);
            match c.format {
                Gz => {
                    let mut w = flate2::write::GzEncoder::new(out, gz);
                    io::copy(&mut r, &mut w)?;
                    w.finish()?.flush()?;
                }
                Bz2 => {
                    let mut w = bzip2::write::BzEncoder::new(out, bz);
                    io::copy(&mut r, &mut w)?;
                    w.finish()?.flush()?;
                }
                _ => {
                    let mut w = lzma_rust2::XzWriter::new(out, xz())?;
                    io::copy(&mut r, &mut w)?;
                    w.finish()?.flush()?;
                }
            }
        }
        System => return Err(Error::new(Kind::Unsupported, "Archives of this type can only be read")),
    }
    Ok(())
}

fn add_zip<W: Write + Seek>(ctl: &JobCtl, z: &mut zip::ZipWriter<W>, s: &Source, level: u32, password: Option<&str>) -> Result<()> {
    use zip::{AesMode, CompressionMethod, write::SimpleFileOptions};
    ctl.current(&s.name);
    let t = ops::mtime_secs(&s.meta);
    let mut o = SimpleFileOptions::default()
        .unix_permissions(platform::mode(&s.meta) & 0o777)
        .large_file(s.meta.len() >= zip::ZIP64_BYTES_THR / 2);
    if let Some(d) = Local.timestamp_opt(t, 0).earliest() {
        let d = zip::DateTime::from_date_and_time(d.year() as u16, d.month() as u8, d.day() as u8, d.hour() as u8, d.minute() as u8, d.second() as u8);
        if let Ok(d) = d {
            o = o.last_modified_time(d);
        }
    }
    o = if level == 0 {
        o.compression_method(CompressionMethod::Stored)
    } else {
        o.compression_method(CompressionMethod::Deflated).compression_level(Some(level.into()))
    };
    if let (Some(p), true) = (password, s.meta.is_file()) {
        o = o.with_aes_encryption(AesMode::Aes256, p);
    }
    let o = o.with_extended_timestamp(u32::try_from(t).ok(), None, None).map_err(zip_err)?;
    if s.meta.is_dir() {
        z.add_directory(s.name.as_str(), o).map_err(zip_err)?;
    } else if s.meta.file_type().is_symlink() {
        z.add_symlink(s.name.as_str(), link_text(&s.path)?, o).map_err(zip_err)?;
    } else {
        z.start_file(s.name.as_str(), o).map_err(zip_err)?;
        io::copy(&mut Tracked { inner: File::open(&s.path).at(&s.path)?, ctl }, z).at(&s.path)?;
    }
    ctl.tick(1, 0);
    Ok(())
}

fn write_7z(ctl: &JobCtl, items: &[Source], out: File, level: u32, password: Option<&str>) -> Result<()> {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, Password, encoder_options::*};
    let err = |e| sz_err(e, false);
    let mut w = ArchiveWriter::new(out).map_err(err)?;
    let mut methods: Vec<EncoderConfiguration> = vec![];
    if let Some(p) = password {
        methods.push(AesEncoderOptions::new(Password::new(p)).into());
        w.set_encrypt_header(true);
    }
    methods.push(if level == 0 { EncoderMethod::COPY.into() } else { Lzma2Options::from_level(level).into() });
    w.set_content_methods(methods);
    for s in items {
        ctl.current(&s.name);
        let dir = s.meta.is_dir();
        let mut e = if dir { ArchiveEntry::new_directory(&s.name) } else { ArchiveEntry::new_file(&s.name) };
        if let Some(t) = s.meta.modified().ok().and_then(|t| t.try_into().ok()) {
            (e.last_modified_date, e.has_last_modified_date) = (t, true);
        }
        let mode = platform::mode(&s.meta);
        e.has_windows_attributes = true;
        e.windows_attributes = if cfg!(unix) { (mode << 16) | 0x8000 } else { 0 } | if dir { 0x10 } else { 0x20 };
        if dir {
            w.push_archive_entry(e, None::<&[u8]>).map_err(err)?;
        } else if s.meta.file_type().is_symlink() {
            w.push_archive_entry(e, Some(link_text(&s.path)?.as_bytes())).map_err(err)?;
        } else {
            let r = Tracked { inner: File::open(&s.path).at(&s.path)?, ctl };
            w.push_archive_entry(e, Some(r)).map_err(err).at(&s.path)?;
        }
        ctl.tick(1, 0);
    }
    w.finish()?;
    Ok(())
}

fn write_tar<W: Write>(ctl: &JobCtl, items: &[Source], w: W) -> Result<W> {
    let mut b = tar::Builder::new(w);
    for s in items {
        ctl.current(&s.name);
        let mut h = tar::Header::new_gnu();
        h.set_mode(platform::mode(&s.meta) & 0o777);
        h.set_mtime(ops::mtime_secs(&s.meta).max(0) as u64);
        if s.meta.is_dir() {
            h.set_entry_type(tar::EntryType::Directory);
            h.set_size(0);
            b.append_data(&mut h, format!("{}/", s.name), io::empty()).at(&s.path)?;
        } else if s.meta.file_type().is_symlink() {
            h.set_entry_type(tar::EntryType::Symlink);
            h.set_size(0);
            b.append_link(&mut h, &s.name, fs::read_link(&s.path).at(&s.path)?).at(&s.path)?;
        } else {
            // The header promises an exact length, so hold a growing or
            // shrinking file to it instead of corrupting everything after it.
            let len = s.meta.len();
            h.set_size(len);
            let mut r = Tracked { inner: File::open(&s.path).at(&s.path)?.take(len), ctl };
            b.append_data(&mut h, &s.name, &mut r).at(&s.path)?;
            if r.inner.limit() != 0 {
                return Err(Error::new(Kind::Io, "The file changed while it was being archived").at(&s.path));
            }
        }
        ctl.tick(1, 0);
    }
    Ok(b.into_inner()?)
}

// ---------------------------------------------------------------- modifying

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Edit {
    /// Add files under `inner`, replacing entries with the same name.
    Add { sources: Vec<PathBuf>, inner: String },
    Remove { items: Vec<String> },
    Rename { item: String, new_name: String },
}

/// Change an archive by writing a new one beside it and swapping them at the end.
pub fn modify(ctl: &JobCtl, path: &Path, edit: &Edit, password: Option<&str>, level: u32) -> Result<()> {
    let format = format_of(path)?;
    if !format.can_modify() || is_split(path) {
        return Err(Error::new(Kind::Unsupported, "Archives of this type cannot be changed").at(path));
    }
    if let Edit::Rename { new_name, .. } = edit {
        ops::validate_name(new_name)?;
    }
    ctl.phase("Updating archive");
    let tmp = ops::temp_sibling(path);
    let r = (|| {
        if format == Zip { modify_zip(ctl, path, edit, password, level, &tmp)? } else { repack(ctl, path, format, edit, password, level, &tmp)? }
        platform::sync_path(&tmp).at(path)?;
        if let Ok(m) = fs::metadata(path) {
            let _ = fs::set_permissions(&tmp, m.permissions());
        }
        if let Some(q) = platform::quarantine(path) {
            platform::set_quarantine(&tmp, &q);
        }
        fs::rename(&tmp, path).at(path)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    ctl.flush();
    r
}

fn modify_zip(ctl: &JobCtl, path: &Path, edit: &Edit, password: Option<&str>, level: u32, tmp: &Path) -> Result<()> {
    let mut old = zip::ZipArchive::new(open_input(path)?).map_err(zip_err)?;
    let added = match edit {
        Edit::Add { sources, inner } => gather(ctl, sources, inner, path)?,
        _ => vec![],
    };
    let replaced: HashSet<Vec<&str>> = added.iter().filter_map(|s| clean(&s.name)).collect();
    let mut new = zip::ZipWriter::new(BufWriter::new(File::create_new(tmp).at(path)?));
    new.set_raw_comment(old.comment().into()).map_err(zip_err)?;
    let mut hits = 0;
    let mut names = HashSet::new();
    for i in 0..old.len() {
        ctl.checkpoint()?;
        // Copied in compressed form, so untouched entries stay bit-identical.
        let e = old.by_index_raw(i).map_err(zip_err)?;
        let name = e.name().map_err(zip_err)?.replace('\\', "/");
        let parts = clean(&name).unwrap_or_default();
        let new_name = match edit {
            Edit::Add { .. } if replaced.contains(&parts) => continue,
            Edit::Remove { items } if items.iter().any(|r| clean(r).is_some_and(|r| is_or_under(&parts, &r))) => {
                hits += 1;
                continue;
            }
            Edit::Rename { item, new_name } => match clean(item) {
                Some(r) if is_or_under(&parts, &r) => {
                    hits += 1;
                    let mut p = parts.clone();
                    p[r.len() - 1] = new_name;
                    p.join("/") + if name.ends_with('/') { "/" } else { "" }
                }
                _ => name.clone(),
            },
            _ => name.clone(),
        };
        if !names.insert(new_name.trim_end_matches('/').to_string()) && matches!(edit, Edit::Rename { .. }) {
            return Err(Error::new(Kind::AlreadyExists, "The archive already has an entry with this name").at(&new_name));
        }
        new.raw_copy_file_rename(e, new_name).map_err(zip_err)?;
    }
    if hits == 0 && !matches!(edit, Edit::Add { .. }) {
        return Err(Error::new(Kind::NotFound, "The entry no longer exists in the archive").at(path));
    }
    added.iter().try_for_each(|s| add_zip(ctl, &mut new, s, level, password))?;
    new.finish().map_err(zip_err)?.flush()?;
    Ok(())
}

/// TAR and 7z have no cheap in-place edit: unpack, change the tree, pack again.
fn repack(ctl: &JobCtl, path: &Path, format: Format, edit: &Edit, password: Option<&str>, level: u32, tmp: &Path) -> Result<()> {
    let x = Extract {
        archive: path.into(),
        dest: path.parent().unwrap_or(Path::new(".")).into(),
        password: password.map(String::from),
        ..Extract::default()
    };
    let u = unpack(ctl, &x)?;
    if let Some(e) = u.errors.first() {
        // Going on would silently drop these entries from the archive.
        return Err(Error::new(Kind::Unsupported, t!("This archive cannot be changed without losing entries. {}", e.message)).at(path));
    }
    let root = u.dir.path();
    let locate = |inner: &str| -> Result<PathBuf> {
        let p = clean(inner).ok_or_else(|| Error::invalid("Invalid entry name"))?.iter().fold(root.to_path_buf(), |p, c| p.join(c));
        if fs::symlink_metadata(&p).is_err() {
            return Err(Error::new(Kind::NotFound, "The entry no longer exists in the archive").at(inner));
        }
        Ok(p)
    };
    let silent = JobCtl::silent().unrecorded();
    match edit {
        Edit::Add { sources, inner } => {
            let d = clean(inner).unwrap_or_default().iter().fold(root.to_path_buf(), |p, c| p.join(c));
            fs::create_dir_all(&d).at(path)?;
            let r = ops::copy(&silent, sources, &d, &Options { conflict: ops::Conflict::Replace, ..Options::default() })?;
            if let Some(e) = r.errors.into_iter().next() {
                return Err(e);
            }
        }
        Edit::Remove { items } => {
            for i in items {
                let p = locate(i)?;
                if fs::symlink_metadata(&p).at(&p)?.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) }.at(&p)?;
            }
        }
        Edit::Rename { item, new_name } => {
            let p = locate(item)?;
            platform::rename_noreplace(&p, &p.with_file_name(new_name)).at(new_name)?;
        }
    }
    let mut sources = fs::read_dir(root).at(path)?.map(|e| e.map(|e| e.path())).collect::<io::Result<Vec<_>>>().at(path)?;
    sources.sort();
    let c = Create { sources, output: path.into(), format, level, password: password.map(String::from), overwrite: true };
    write_archive(ctl, &c, &gather(ctl, &c.sources, "", tmp)?, tmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_names_cannot_escape() {
        assert_eq!(clean("a/b/../c"), None);
        assert_eq!(clean("../x"), None);
        assert_eq!(clean("/etc/passwd"), Some(vec!["etc", "passwd"]));
        assert_eq!(clean("./a//b/"), Some(vec!["a", "b"]));
        assert_eq!(clean("a\0b"), None);
        assert_eq!(clean("///"), None);
    }
    #[test]
    fn links_must_stay_inside() {
        assert!(link_is_contained(&["d", "l"], "../f"));
        assert!(link_is_contained(&["l"], "d/f"));
        assert!(!link_is_contained(&["l"], "../f"));
        assert!(!link_is_contained(&["d", "l"], "../../f"));
        assert!(!link_is_contained(&["l"], "/etc"));
        // `d` may be a link to `.`, which would make `d/..` the parent.
        assert!(!link_is_contained(&["l"], "d/../f"));
    }
}
