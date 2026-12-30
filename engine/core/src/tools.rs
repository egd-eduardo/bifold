//! Checksums, splitting and joining, duplicate finding, batch renaming.

use crate::{clock, t};
use crate::error::{At, Error, Kind, Result};
use crate::job::JobCtl;
use crate::ops::{self, read_full, split_ext, validate_name};
use crate::platform;
use ignore::WalkBuilder;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

const CHUNK: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    Crc32,
    Md5,
    Sha1,
    Sha256,
    Sha512,
}
fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}
fn digest<D: Digest>(ctl: &JobCtl, mut r: impl Read, buf: &mut [u8]) -> Result<String> {
    let mut h = D::new();
    loop {
        ctl.checkpoint()?;
        let n = r.read(buf)?;
        if n == 0 {
            return Ok(hex(&h.finalize()));
        }
        h.update(&buf[..n]);
        ctl.tick(0, n as u64);
    }
}
pub fn checksum(ctl: &JobCtl, path: &Path, a: Algorithm) -> Result<String> {
    let mut f = File::open(path).at(path)?;
    let mut buf = vec![0; CHUNK];
    match a {
        Algorithm::Md5 => digest::<md5::Md5>(ctl, f, &mut buf),
        Algorithm::Sha1 => digest::<sha1::Sha1>(ctl, f, &mut buf),
        Algorithm::Sha256 => digest::<sha2::Sha256>(ctl, f, &mut buf),
        Algorithm::Sha512 => digest::<sha2::Sha512>(ctl, f, &mut buf),
        Algorithm::Crc32 => (|| {
            let mut h = crc32fast::Hasher::new();
            loop {
                ctl.checkpoint()?;
                let n = f.read(&mut buf)?;
                if n == 0 {
                    return Ok(format!("{:08x}", h.finalize()));
                }
                h.update(&buf[..n]);
                ctl.tick(0, n as u64);
            }
        })(),
    }
    .at(path)
}

#[derive(Debug, Serialize)]
pub struct Sum {
    pub path: String,
    pub sum: Option<String>,
    pub ok: Option<bool>,
    pub error: Option<String>,
}
pub fn checksums(ctl: &JobCtl, paths: &[PathBuf], a: Algorithm) -> Result<Vec<Sum>> {
    ctl.phase("Calculating checksums");
    let mut files = vec![];
    for p in paths {
        let w = WalkBuilder::new(p).standard_filters(false).sort_by_file_name(|a, b| a.cmp(b)).build();
        files.extend(w.flatten().filter(|e| e.file_type().is_some_and(|t| t.is_file())).map(|e| e.into_path()));
    }
    ctl.totals(files.len() as u64, files.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum());
    files
        .iter()
        .map(|f| {
            ctl.current(&f.to_string_lossy());
            let r = checksum(ctl, f, a);
            ctl.tick(1, 0);
            let path = f.to_string_lossy().into_owned();
            match r {
                Err(e) if e.is_cancelled() => Err(e),
                Err(e) => Ok(Sum { path, sum: None, ok: None, error: Some(e.message) }),
                Ok(s) => Ok(Sum { path, sum: Some(s), ok: None, error: None }),
            }
        })
        .collect()
}
/// Check files against a `.sha256`, `.md5`, `.sfv`, … list. The algorithm is
/// recognised by the length of each checksum.
pub fn verify(ctl: &JobCtl, list: &Path) -> Result<Vec<Sum>> {
    ctl.phase("Verifying checksums");
    let text = fs::read_to_string(list).at(list)?;
    let dir = list.parent().unwrap_or(Path::new("."));
    let is_hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
    let mut out = vec![];
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with([';', '#'])) {
        // "hash  name", "hash *name" or, for SFV, "name crc".
        let (sum, name) = match line.split_once(char::is_whitespace) {
            Some((h, n)) if is_hex(h) && matches!(h.len(), 8 | 32 | 40 | 64 | 128) => (h, n.trim_start().trim_start_matches('*')),
            _ => match line.rsplit_once(char::is_whitespace) {
                Some((n, h)) if is_hex(h) && h.len() == 8 => (h, n.trim_end()),
                _ => continue,
            },
        };
        let a = match sum.len() {
            8 => Algorithm::Crc32,
            32 => Algorithm::Md5,
            40 => Algorithm::Sha1,
            64 => Algorithm::Sha256,
            _ => Algorithm::Sha512,
        };
        ctl.current(name);
        // A list may come from anywhere. On Windows, even opening a network path
        // from it would send the user's sign-in there.
        let inside = Path::new(name).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        let file = dir.join(name);
        let sum_of = || match fs::metadata(&file) {
            _ if !inside => Err(Error::new(Kind::Unsafe, "Not checked: this is outside the folder of the list")),
            Ok(m) if !m.is_file() => Err(Error::invalid("This is not a file")),
            _ => checksum(ctl, &file, a),
        };
        out.push(match sum_of() {
            Ok(s) => Sum { path: name.into(), ok: Some(s.eq_ignore_ascii_case(sum)), sum: Some(s), error: None },
            Err(e) if e.is_cancelled() => return Err(e),
            Err(e) => Sum { path: name.into(), sum: None, ok: Some(false), error: Some(e.message) },
        });
    }
    if out.is_empty() {
        return Err(Error::invalid("This file contains no checksums").at(list));
    }
    Ok(out)
}

/// `movie.mkv` → `movie.mkv.001`, `.002`, … plus a checksum to verify joining.
pub fn split(ctl: &JobCtl, path: &Path, dest: &Path, part: u64) -> Result<Vec<PathBuf>> {
    if part == 0 {
        return Err(Error::invalid("Enter a part size"));
    }
    let size = fs::metadata(path).at(path)?.len();
    let n = size.div_ceil(part).max(1);
    if n > 999 {
        return Err(Error::invalid("This would create more than 999 parts. Choose a larger part size"));
    }
    crate::history::record(ctl, || crate::history::describe(crate::history::What::Split, &[path], Some(dest)), || split_now(ctl, path, dest, part, n, size), |_| None)
}
fn split_now(ctl: &JobCtl, path: &Path, dest: &Path, part: u64, n: u64, size: u64) -> Result<Vec<PathBuf>> {
    ctl.totals(n, size);
    ctl.phase("Splitting");
    let base = path.file_name().unwrap_or_default().to_string_lossy();
    let mut made = vec![];
    let r = (|| {
        let mut f = File::open(path).at(path)?;
        let mut h = sha2::Sha256::new();
        let mut buf = vec![0; CHUNK];
        for i in 1..=n {
            let p = dest.join(format!("{base}.{i:03}"));
            let mut out = File::create_new(&p).at(&p)?;
            made.push(p.clone());
            let mut left = part;
            while left > 0 {
                ctl.checkpoint()?;
                let want = left.min(CHUNK as u64) as usize;
                let k = read_full(&mut f, &mut buf[..want]).at(path)?;
                if k == 0 {
                    break;
                }
                out.write_all(&buf[..k]).at(&p)?;
                h.update(&buf[..k]);
                left -= k as u64;
                ctl.tick(0, k as u64);
            }
            platform::sync_file(&out, false).at(&p)?;
            ctl.tick(1, 0);
        }
        let p = dest.join(format!("{base}.sha256"));
        let mut out = File::create_new(&p).at(&p)?;
        made.push(p.clone());
        out.write_all(format!("{}  {base}\n", hex(&h.finalize())).as_bytes()).at(&p)
    })();
    match r {
        Ok(()) => {
            made.iter().for_each(|p| ctl.wrote(p));
            Ok(made)
        }
        Err(e) => {
            // Only files created by this call are in the list.
            made.iter().for_each(|p| _ = fs::remove_file(p));
            Err(e)
        }
    }
}
/// Join `x.001`, `x.002`, … into `x`, verifying `x.sha256` when present.
pub fn join(ctl: &JobCtl, first: &Path, dest: &Path) -> Result<PathBuf> {
    if first.extension().is_none_or(|e| e != "001") {
        return Err(Error::invalid("Select the first part, whose name ends in .001").at(first));
    }
    let parts: Vec<PathBuf> = (1..=999).map(|i| first.with_extension(format!("{i:03}"))).take_while(|p| p.is_file()).collect();
    let stem = first.file_stem().unwrap_or_default();
    let target = dest.join(stem);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(Error::new(Kind::AlreadyExists, "An item with this name already exists").at(&target));
    }
    crate::history::record(ctl, || crate::history::describe(crate::history::What::NewFile, &[&target], Some(dest)), || join_now(ctl, first, &parts, &target), |_| None)?;
    Ok(target)
}
fn join_now(ctl: &JobCtl, first: &Path, parts: &[PathBuf], target: &Path) -> Result<()> {
    ctl.totals(parts.len() as u64, parts.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum());
    ctl.phase("Joining");
    let tmp = ops::temp_sibling(target);
    let r = (|| {
        let mut out = File::create_new(&tmp).at(target)?;
        let mut h = sha2::Sha256::new();
        let mut buf = vec![0; CHUNK];
        for p in parts {
            let mut f = File::open(p).at(p)?;
            loop {
                ctl.checkpoint()?;
                let k = f.read(&mut buf).at(p)?;
                if k == 0 {
                    break;
                }
                out.write_all(&buf[..k]).at(target)?;
                h.update(&buf[..k]);
                ctl.tick(0, k as u64);
            }
            ctl.tick(1, 0);
        }
        let mut sums = first.with_extension("").into_os_string();
        sums.push(".sha256");
        if let Ok(s) = fs::read_to_string(&sums)
            && !s.trim_start().to_ascii_lowercase().starts_with(&hex(&h.finalize())) {
                return Err(Error::new(Kind::Corrupt, "The checksum does not match. A part is missing or damaged").at(first));
            }
        platform::sync_file(&out, false).at(target)?;
        platform::rename_noreplace(&tmp, target).at(target)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r.inspect(|_| ctl.wrote(target))
}

#[derive(Debug, Serialize)]
pub struct Duplicates {
    pub size: u64,
    pub paths: Vec<String>,
}
/// Files with identical content. Compares sizes, then the first 16 KB, and
/// reads whole files only when both agree.
pub fn duplicates(ctl: &JobCtl, roots: &[PathBuf], min_size: u64, hidden: bool) -> Result<Vec<Duplicates>> {
    ctl.phase("Looking for duplicates");
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut ids = HashSet::new();
    for r in roots {
        for e in WalkBuilder::new(r).standard_filters(false).hidden(!hidden).build().flatten() {
            ctl.checkpoint()?;
            let Ok(m) = e.metadata() else { continue };
            if !m.is_file() || m.len() < min_size.max(1) {
                continue;
            }
            // Two names of one file (hard links) are not duplicates.
            #[cfg(unix)]
            let new = ids.insert(std::os::unix::fs::MetadataExt::ino(&m) as u128 | (std::os::unix::fs::MetadataExt::dev(&m) as u128) << 64);
            #[cfg(not(unix))]
            let new = ids.insert(e.path().to_path_buf());
            if new {
                by_size.entry(m.len()).or_default().push(e.into_path());
                ctl.tick(1, 0);
            }
        }
    }
    by_size.retain(|_, v| v.len() > 1);
    ctl.phase("Comparing content");
    let mut out = vec![];
    for (size, paths) in by_size {
        let mut heads: HashMap<Vec<u8>, Vec<PathBuf>> = HashMap::new();
        for p in paths {
            let mut b = vec![0; 16384];
            if let Ok(n) = File::open(&p).and_then(|mut f| read_full(&mut f, &mut b)) {
                b.truncate(n);
                heads.entry(b).or_default().push(p);
            }
        }
        for group in heads.into_values().filter(|g| g.len() > 1) {
            let mut full: HashMap<String, Vec<String>> = HashMap::new();
            for p in group {
                ctl.current(&p.to_string_lossy());
                match checksum(ctl, &p, Algorithm::Sha256) {
                    Ok(s) => full.entry(s).or_default().push(p.to_string_lossy().into_owned()),
                    Err(e) if e.is_cancelled() => return Err(e),
                    Err(_) => {}
                }
            }
            out.extend(full.into_values().filter(|v| v.len() > 1).map(|mut paths| {
                paths.sort();
                Duplicates { size, paths }
            }));
        }
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.size * (d.paths.len() as u64 - 1)));
    Ok(out)
}

// ---------------------------------------------------------------- batch rename

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Case {
    #[default]
    Keep,
    Lower,
    Upper,
    Title,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct RenameRule {
    /// `[N]` name, `[N1-5]` part of it, `[E]` extension, `[C]` counter,
    /// `[P]` parent folder, `[Y] [M] [D] [h] [m] [s]` modification time.
    pub name: String,
    pub ext: String,
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub case: Case,
    pub start: i64,
    pub step: i64,
    pub digits: usize,
}
impl Default for RenameRule {
    fn default() -> Self {
        Self {
            name: "[N]".into(), ext: "[E]".into(), find: String::new(), replace: String::new(),
            regex: false, case_sensitive: false, case: Case::Keep, start: 1, step: 1, digits: 1,
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Renamed {
    pub path: String,
    pub old: String,
    pub new: String,
    pub error: Option<String>,
}

fn expand(t: &str, stem: &str, ext: &str, path: &Path, counter: &str) -> String {
    let mut out = String::new();
    let mut rest = t;
    let mtime = fs::symlink_metadata(path).map(|m| ops::mtime_secs(&m)).unwrap_or(0);
    let when = clock::local(mtime);
    let two = |part: fn(&clock::Time) -> u32| when.as_ref().map(|t| format!("{:02}", part(t))).unwrap_or_default();
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find(']') else { break };
        let token = &rest[i + 1..i + j];
        match token {
            "N" => out.push_str(stem),
            "E" => out.push_str(ext),
            "C" => out.push_str(counter),
            "P" => out.push_str(&path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy()),
            "Y" => out.push_str(&when.map(|t| format!("{:04}", t.year)).unwrap_or_default()),
            "M" => out.push_str(&two(|t| t.month)),
            "D" => out.push_str(&two(|t| t.day)),
            "h" => out.push_str(&two(|t| t.hour)),
            "m" => out.push_str(&two(|t| t.minute)),
            "s" => out.push_str(&two(|t| t.second)),
            _ => match token.strip_prefix('N').and_then(range) {
                Some((a, b)) => out.extend(stem.chars().skip(a - 1).take(b.saturating_sub(a - 1))),
                None => out.push_str(&rest[i..=i + j]), // not ours; keep literally
            },
        }
        rest = &rest[i + j + 1..];
    }
    out + rest
}
/// `3` → (3,3), `3-` → (3,∞), `2-5` → (2,5); one-based and inclusive.
fn range(s: &str) -> Option<(usize, usize)> {
    let (a, b) = match s.split_once('-') {
        Some((a, "")) => (a.parse().ok()?, usize::MAX),
        Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
        None => (s.parse().ok()?, s.parse().ok()?),
    };
    (a >= 1).then_some((a, b))
}

/// Work out all new names and flag every problem before anything is touched.
pub fn preview_rename(paths: &[PathBuf], r: &RenameRule) -> Result<Vec<Renamed>> {
    let find = (!r.find.is_empty())
        .then(|| RegexBuilder::new(&if r.regex { r.find.clone() } else { regex::escape(&r.find) }).case_insensitive(!r.case_sensitive).build())
        .transpose()?;
    let mut out: Vec<Renamed> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let old = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let is_dir = fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
            let (stem, ext) = if is_dir { (old.as_str(), "") } else { split_ext(&old) };
            let ext = ext.trim_start_matches('.');
            let n = r.start + r.step * i as i64;
            let counter = format!("{n:0w$}", w = r.digits.clamp(1, 12));
            let (name, e) = (expand(&r.name, stem, ext, p, &counter), expand(&r.ext, stem, ext, p, &counter));
            let mut new = if e.is_empty() { name } else { format!("{name}.{e}") };
            if let Some(f) = &find {
                new = if r.regex { f.replace_all(&new, r.replace.as_str()) } else { f.replace_all(&new, regex::NoExpand(&r.replace)) }.into_owned();
            }
            new = match r.case {
                Case::Keep => new,
                Case::Lower => new.to_lowercase(),
                Case::Upper => new.to_uppercase(),
                Case::Title => title(&new),
            };
            let error = validate_name(&new).err().map(|e| e.message);
            Renamed { path: p.to_string_lossy().into_owned(), old, new, error }
        })
        .collect();
    let key = |dir: Option<&Path>, n: &str| (dir.map(Path::to_path_buf), n.to_lowercase());
    let sources: HashSet<_> = paths.iter().zip(&out).map(|(p, r)| key(p.parent(), &r.old)).collect();
    let mut taken: HashMap<_, u32> = HashMap::new();
    for (p, r) in paths.iter().zip(&out) {
        *taken.entry(key(p.parent(), &r.new)).or_default() += 1;
    }
    for (p, r) in paths.iter().zip(&mut out) {
        if r.error.is_some() {
            continue;
        }
        let k = key(p.parent(), &r.new);
        if taken[&k] > 1 {
            r.error = Some(t!("Another item would get the same name"));
        } else if r.new != r.old && !sources.contains(&k) && fs::symlink_metadata(p.with_file_name(&r.new)).is_ok() {
            r.error = Some(t!("An item with this name already exists"));
        }
    }
    Ok(out)
}
fn title(s: &str) -> String {
    let (stem, ext) = split_ext(s);
    let mut up = true;
    let mut out: String = stem
        .chars()
        .flat_map(|c| {
            let v: Vec<char> = if up { c.to_uppercase().collect() } else { c.to_lowercase().collect() };
            up = !c.is_alphanumeric() && c != '\'';
            v
        })
        .collect();
    out.push_str(ext);
    out
}

/// Rename in two passes through temporary names, so swaps like `a↔b` work.
/// If any step fails, everything is put back.
pub fn batch_rename(paths: &[PathBuf], rule: &RenameRule) -> Result<Vec<(PathBuf, PathBuf)>> {
    let plan = preview_rename(paths, rule)?;
    if let Some(r) = plan.iter().find(|r| r.error.is_some()) {
        return Err(Error::invalid(r.error.clone().unwrap()).at(&r.path));
    }
    let jobs: Vec<(PathBuf, PathBuf)> =
        plan.iter().filter(|r| r.old != r.new).map(|r| (PathBuf::from(&r.path), Path::new(&r.path).with_file_name(&r.new))).collect();
    rename_all(jobs)
}
/// All of them or none
pub fn rename_all(jobs: Vec<(PathBuf, PathBuf)>) -> Result<Vec<(PathBuf, PathBuf)>> {
    jobs.iter().try_for_each(|(p, _)| ops::guard_destructive(p))?;
    let paths: Vec<&Path> = jobs.iter().map(|(p, _)| p.as_path()).collect();
    let ctl = JobCtl::silent();
    crate::history::record(&ctl, || crate::history::describe(crate::history::What::Rename, &paths, paths.first().and_then(|p| p.parent())), || in_two_passes(&ctl, &jobs), |_| None)?;
    jobs.iter().for_each(|(from, to)| crate::found::renamed(from, to));
    Ok(jobs)
}
fn in_two_passes(ctl: &JobCtl, jobs: &[(PathBuf, PathBuf)]) -> Result<()> {
    let mut undo: Vec<(PathBuf, PathBuf)> = vec![];
    let r = (|| {
        let mut parked = vec![];
        for (from, to) in jobs {
            let t = ops::temp_sibling(from);
            platform::rename_noreplace(from, &t).at(from)?;
            ctl.moved(from, &t);
            undo.push((t.clone(), from.clone()));
            parked.push((t, to));
        }
        for (t, to) in parked {
            platform::rename_noreplace(&t, to).at(to)?;
            ctl.moved(&t, to);
            undo.push((to.clone(), t));
        }
        Ok(())
    })();
    if let Err(e) = r {
        for (now, before) in undo.into_iter().rev() {
            platform::rename_noreplace(&now, &before).at(&now)?;
            ctl.moved(&now, &before);
        }
        return Err(e);
    }
    Ok(())
}
