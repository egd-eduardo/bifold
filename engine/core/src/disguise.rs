//! Files that are not what their name says.
//!
//! Two different things: names made to mislead the eye, found from the name
//! alone while a folder is listed; and content of another type than the
//! extension says, found from the first bytes when somebody asks.

use crate::error::Result;
use crate::i18n::tr;
use crate::job::JobCtl;
use crate::{platform, t};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Endings that start a program when the file is opened, on some system.
const PROGRAMS: &[&str] = &[
    "exe", "scr", "com", "bat", "cmd", "pif", "msi", "msp", "cpl", "hta", "js", "jse", "vbs", "vbe", "wsf", "wsh", "ps1", "lnk", "reg", "jar", "gadget", "app", "command", "terminal", "tool",
    "workflow", "pkg", "scpt", "applescript", "sh", "run", "desktop", "appimage", "url", "inetloc", "fileloc", "chm", "xll",
];
/// Endings that people trust to be only something to look at.
const HARMLESS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "txt", "csv", "jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "svg", "mp3", "wav", "flac", "m4a",
    "ogg", "mp4", "mov", "avi", "mkv", "webm", "epub", "eml", "htm", "html",
];
/// Hidden signs that turn the reading direction around.
fn turns(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}
/// Signs that take no room, or look like an ordinary space.
fn unseen(c: char) -> bool {
    matches!(c, '\u{200b}' | '\u{2060}'..='\u{2064}' | '\u{feff}' | '\u{ad}' | '\u{180e}' | '\u{3164}' | '\u{115f}' | '\u{1160}' | '\u{ffa0}' | '\u{2800}' | '\u{200e}' | '\u{200f}')
}
/// Cyrillic and Greek letters that look like Latin ones.
fn lookalike(c: char) -> bool {
    "аеорсухіјѕһԁԛԝАВЕКМНОРСТУХІЈЅαονρτυΑΒΕΖΗΙΚΜΝΟΡΤΥΧ".contains(c)
}
fn other_script(c: char) -> bool {
    matches!(c, '\u{370}'..='\u{52f}')
}

/// What is misleading about a name. Quick, as it runs for every file listed.
pub fn reasons(name: &str) -> Vec<String> {
    let mut v = vec![];
    if name.chars().any(turns) {
        v.push(t!("Hidden signs in the name change the order of its letters"));
    } else if !name.is_ascii() && name.chars().any(unseen) {
        v.push(t!("There are invisible characters in the name"));
    }
    if name.bytes().any(|b| b < 32 || b == 127) {
        v.push(t!("There are control characters in the name"));
    }
    if let Some((stem, ext)) = name.rsplit_once('.')
        && PROGRAMS.iter().any(|p| p.eq_ignore_ascii_case(ext))
    {
        let before = stem.trim_end().rsplit_once('.').map(|x| x.1.trim());
        if let Some(b) = before.filter(|b| HARMLESS.iter().any(|h| h.eq_ignore_ascii_case(b))) {
            v.push(t!("It looks like a {} file but is a program or script ({})", b.to_uppercase(), ext.to_uppercase()));
        } else if name.contains("     ") {
            v.push(t!("Many spaces push the real ending out of sight ({})", ext.to_uppercase()));
        }
    }
    if !name.is_ascii() {
        let mixed = name.split(|c: char| !c.is_alphabetic()).any(|w| {
            let odd = w.chars().filter(|c| other_script(*c)).count();
            odd > 0 && w.chars().any(|c| c.is_ascii_alphabetic()) && w.chars().filter(|c| other_script(*c)).all(lookalike)
        });
        if mixed {
            v.push(t!("Letters of another alphabet look like Latin ones"));
        }
    }
    v
}
pub fn suspicious(name: &str) -> bool {
    // Nearly every name is plain and ends in nothing that starts.
    let plain = name.is_ascii() && !name.bytes().any(|b| b < 32 || b == 127);
    if plain && !name.rsplit_once('.').is_some_and(|(s, e)| (s.contains('.') || s.contains("     ")) && PROGRAMS.iter().any(|p| p.eq_ignore_ascii_case(e))) {
        return false;
    }
    !reasons(name).is_empty()
}
/// The name with its hidden signs made visible and harmless.
pub fn shown(name: &str) -> String {
    let mut o = String::with_capacity(name.len());
    for c in name.chars() {
        if turns(c) || unseen(c) || c.is_control() { o.push_str(&format!("[U+{:04X}]", c as u32)) } else { o.push(c) }
    }
    o
}

// ---------------------------------------------------------------- content

/// A type of content: how it begins, what it is called and its usual endings.
struct Known(usize, &'static [u8], &'static str, &'static [&'static str]);
const ZIP: &str = "ZIP archive or document";
const PROGRAM: &[&str] = &["Windows program", "macOS program", "Linux program"];
const KNOWN: &[Known] = &[
    Known(0, b"%PDF-", "PDF document", &["pdf", "ai"]),
    Known(0, b"\x89PNG\r\n\x1a\n", "PNG image", &["png", "apng"]),
    Known(0, b"\xff\xd8\xff", "JPEG image", &["jpg", "jpeg", "jpe", "jfif", "mpo"]),
    Known(0, b"GIF8", "GIF image", &["gif"]),
    Known(8, b"WEBP", "WebP image", &["webp"]),
    Known(0, b"II*\0", "TIFF image", &["tif", "tiff", "dng", "nef", "cr2", "arw", "orf", "rw2", "pef", "srw", "nrw"]),
    Known(0, b"MM\0*", "TIFF image", &["tif", "tiff", "dng", "nef", "arw", "pef"]),
    Known(0, b"8BPS", "Photoshop image", &["psd", "psb"]),
    Known(4, b"ftypheic", "HEIC image", &["heic", "heif", "hif"]),
    Known(4, b"ftypheix", "HEIC image", &["heic", "heif", "hif"]),
    Known(4, b"ftypmif1", "HEIC image", &["heic", "heif", "hif", "avif"]),
    Known(4, b"ftypavif", "AVIF image", &["avif"]),
    Known(4, b"ftypcrx ", "Canon raw image", &["cr3"]),
    Known(4, b"ftyp", "MPEG-4 video or sound", &["mp4", "m4v", "mov", "m4a", "m4b", "m4r", "3gp", "3g2", "qt", "aac", "f4v", "insv"]),
    Known(0, b"\x1aE\xdf\xa3", "Matroska or WebM video", &["mkv", "webm", "mka", "mks"]),
    Known(8, b"AVI ", "AVI video", &["avi"]),
    Known(8, b"WAVE", "WAV sound", &["wav", "bwf"]),
    Known(0, b"ID3", "MP3 sound", &["mp3", "aac", "tta"]),
    Known(0, b"fLaC", "FLAC sound", &["flac"]),
    Known(0, b"OggS", "Ogg sound or video", &["ogg", "oga", "ogv", "opus", "spx", "ogx"]),
    Known(0, b"PK\x03\x04", ZIP, &[]),
    Known(0, b"PK\x05\x06", ZIP, &[]),
    Known(0, b"7z\xbc\xaf\x27\x1c", "7z archive", &["7z", "cb7"]),
    Known(0, b"Rar!\x1a\x07", "RAR archive", &["rar", "cbr"]),
    Known(0, b"\x1f\x8b", "GZIP archive", &["gz", "tgz", "svgz", "emz", "cpgz"]),
    Known(0, b"BZh", "BZIP2 archive", &["bz2", "tbz", "tbz2", "bz"]),
    Known(0, b"\xfd7zXZ\0", "XZ archive", &["xz", "txz"]),
    Known(0, b"\x28\xb5\x2f\xfd", "Zstandard archive", &["zst", "tzst"]),
    Known(257, b"ustar", "TAR archive", &["tar"]),
    Known(0, b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", "Older Office document", &["doc", "xls", "ppt", "dot", "xlt", "pps", "pot", "msg", "msi", "msp", "db", "vsd", "pub", "mpp"]),
    Known(0, b"{\\rtf", "RTF document", &["rtf", "doc"]),
    Known(0, b"SQLite format 3\0", "Database (SQLite)", &["sqlite", "sqlite3", "db", "db3"]),
];
/// Endings of a ZIP file by another name. Others may exist, so a ZIP is only
/// reported when the ending belongs to something else.
const TEXT: &[&str] = &["txt", "csv", "tsv", "md", "log", "ini", "json", "xml", "yml", "yaml", "htm", "html", "css", "svg", "srt", "eml"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub path: String,
    /// The type of the content in words; empty if it was not recognised.
    pub content: String,
    /// What does not fit; empty if all is well.
    pub reasons: Vec<String>,
    /// Opening it could start a program that it does not look like.
    pub danger: bool,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Checked {
    pub files: u64,
    /// Could not be read, or are not on this computer yet.
    pub unread: u64,
    pub findings: Vec<Finding>,
}

fn program(f: &mut File, head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x7fELF") {
        return Some(PROGRAM[2]);
    }
    if head.starts_with(b"\xcf\xfa\xed\xfe") || head.starts_with(b"\xce\xfa\xed\xfe") {
        return Some(PROGRAM[1]);
    }
    // Java classes begin the same way, but claim many more parts.
    if head.starts_with(b"\xca\xfe\xba\xbe") && head.len() > 8 && u32::from_be_bytes([head[4], head[5], head[6], head[7]]) < 20 {
        return Some(PROGRAM[1]);
    }
    if head.starts_with(b"MZ") && head.len() >= 64 {
        // Plain text may begin with these letters; a program says where the rest is.
        let at = u32::from_le_bytes([head[60], head[61], head[62], head[63]]);
        let mut sign = [0; 4];
        if f.seek(SeekFrom::Start(at as u64)).is_ok() && f.read_exact(&mut sign).is_ok() && &sign == b"PE\0\0" {
            return Some(PROGRAM[0]);
        }
    }
    None
}
/// The type of content by its first bytes, and whether the ending says otherwise.
fn content(path: &Path) -> std::io::Result<(Option<&'static str>, bool, bool)> {
    let mut f = File::open(path)?;
    let mut head = Vec::with_capacity(512);
    (&mut f).take(512).read_to_end(&mut head)?;
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let is = |l: &[&str]| l.contains(&ext.as_str());
    if let Some(p) = program(&mut f, &head) {
        let odd = is(HARMLESS) || is(TEXT) || KNOWN.iter().any(|k| is(k.3)) && !is(&["db"]);
        return Ok((Some(p), odd, odd));
    }
    let Some(k) = KNOWN.iter().find(|k| head.get(k.0..).is_some_and(|h| h.starts_with(k.1))) else { return Ok((None, false, false)) };
    // Only an ending that means something else is wrong; an unknown one may be fine.
    let known = is(TEXT) || KNOWN.iter().any(|o| is(o.3));
    Ok((Some(k.2), known && !is(k.3), false))
}
/// What the name alone tells. A virus scanner may refuse the content, and
/// that is when the name matters most.
fn unread(path: &Path) -> Option<Finding> {
    let reasons = reasons(&path.file_name()?.to_string_lossy());
    (!reasons.is_empty()).then(|| Finding { path: path.to_string_lossy().into_owned(), content: t!("Not read"), reasons, danger: true })
}
fn one(path: &Path) -> std::io::Result<Finding> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut reasons = reasons(&name);
    let mut danger = !reasons.is_empty();
    let (is, odd, starts) = content(path)?;
    if let Some(k) = is.filter(|_| odd) {
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
        reasons.push(t!("The name says {}, the content is: {}", ext, tr(k)));
        danger |= starts;
    }
    Ok(Finding { path: path.to_string_lossy().into_owned(), content: is.map(tr).unwrap_or_default().into(), reasons, danger })
}
/// Look at files, and into folders. What was chosen itself is always in the
/// answer; of what is inside folders, only files that do not fit.
pub fn inspect(ctl: &JobCtl, paths: &[PathBuf]) -> Result<Checked> {
    ctl.phase("Looking at files");
    let mut c = Checked::default();
    let mut rest: Vec<(PathBuf, bool)> = paths.iter().rev().map(|p| (p.clone(), true)).collect();
    while let Some((p, chosen)) = rest.pop() {
        ctl.checkpoint()?;
        let Ok(m) = fs::symlink_metadata(&p) else {
            c.unread += 1;
            continue;
        };
        if m.is_dir() {
            ctl.current(&p.to_string_lossy());
            match fs::read_dir(&p) {
                Ok(l) => rest.extend(l.flatten().map(|e| (e.path(), false))),
                Err(_) => c.unread += 1,
            }
        } else if m.is_file() {
            // Looking inside would download it.
            if platform::is_elsewhere(&m) {
                c.unread += 1;
                c.findings.extend(unread(&p));
                continue;
            }
            match one(&p) {
                Ok(f) => {
                    c.files += 1;
                    if chosen || !f.reasons.is_empty() {
                        c.findings.push(f);
                    }
                }
                Err(_) => {
                    c.unread += 1;
                    c.findings.extend(unread(&p));
                }
            }
            ctl.tick(1, 0);
        }
    }
    c.findings.sort_by(|a, b| (b.danger, !b.reasons.is_empty()).cmp(&(a.danger, !a.reasons.is_empty())).then_with(|| a.path.cmp(&b.path)));
    Ok(c)
}
