//! Commands that people add themselves: a program and what to give it.
//!
//! The program is started directly and never through a shell, so nothing in the
//! name of a file can become a command. It runs as a process of its own: if it
//! fails, Bifold does not. It has the same rights as the person, no fewer, which
//! is why a command from somebody else's settings arrives switched off.

use crate::error::{At, Error, Kind, Result};
use crate::job::JobCtl;
use crate::t;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Before the name of a button that is not one of Bifold's own.
pub const PREFIX: &str = "addon:";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Addon {
    pub id: String,
    pub name: String,
    pub program: String,
    pub arguments: String,
    /// Such as `ctrl+shift+1`; empty for none.
    pub key: String,
    pub on: bool,
    /// Show what the program wrote when it ends.
    pub output: bool,
}
/// What the panels show when a command starts.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Scene {
    pub files: Vec<PathBuf>,
    pub folder: PathBuf,
    /// The other panel; empty if it shows no folder on this computer.
    #[serde(default)]
    pub other: PathBuf,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Outcome {
    pub runs: u64,
    /// Why it stopped early, in words.
    pub failed: Option<String>,
    pub output: String,
}

pub fn new_id() -> String {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let last = LAST.fetch_max(now, std::sync::atomic::Ordering::Relaxed);
    let id = if now > last { now } else { LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1 };
    format!("{PREFIX}{id:x}")
}

// ---------------------------------------------------------------- arguments

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    /// `%F`: every selected file, each as an argument of its own
    All,
    /// `%1`
    One,
    /// `%N`, and `%B` without the extension
    Name,
    Stem,
    /// `%P` and `%O`
    Folder,
    Other,
}
/// Split at spaces outside double quotes, and find the places to fill in.
fn words(s: &str) -> Result<Vec<Vec<Part>>> {
    let (mut out, mut word, mut text) = (vec![], None::<Vec<Part>>, String::new());
    let mut quoted = false;
    let mut it = s.chars();
    fn flush(word: &mut Option<Vec<Part>>, text: &mut String) {
        if !text.is_empty() {
            word.get_or_insert_default().push(Part::Text(std::mem::take(text)));
        }
    }
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => {
                flush(&mut word, &mut text);
                out.extend(word.take());
            }
            '%' => {
                let part = match it.next() {
                    Some('%') => {
                        text.push('%');
                        continue;
                    }
                    Some('F') => Part::All,
                    Some('1') => Part::One,
                    Some('N') => Part::Name,
                    Some('B') => Part::Stem,
                    Some('P') => Part::Folder,
                    Some('O') => Part::Other,
                    c => return Err(Error::invalid(t!("“%{}” has no meaning here. Write %% for a percent sign", c.map(String::from).unwrap_or_default()))),
                };
                flush(&mut word, &mut text);
                word.get_or_insert_default().push(part);
            }
            c => text.push(c),
        }
    }
    if quoted {
        return Err(Error::invalid("A quotation mark is missing in the arguments"));
    }
    flush(&mut word, &mut text);
    out.extend(word);
    Ok(out)
}
fn has(w: &[Vec<Part>], p: &[Part]) -> bool {
    w.iter().flatten().any(|x| p.contains(x))
}
fn fill(word: &[Part], file: Option<&Path>, s: &Scene) -> Result<OsString> {
    let mut o = OsString::new();
    let one = || file.ok_or_else(|| Error::invalid("Select the files first"));
    for p in word {
        match p {
            Part::Text(t) => o.push(t),
            Part::All | Part::One => o.push(one()?),
            Part::Name => o.push(one()?.file_name().unwrap_or_default()),
            Part::Stem => o.push(one()?.file_stem().unwrap_or_default()),
            Part::Folder => o.push(&s.folder),
            Part::Other if s.other.as_os_str().is_empty() => return Err(Error::invalid("The other panel shows no folder on this computer")),
            Part::Other => o.push(&s.other),
        }
    }
    // A file called “-rf” is a file, not an option.
    if matches!(word.first(), Some(Part::Name | Part::Stem)) && o.to_string_lossy().starts_with('-') {
        let mut safe = OsString::from("./");
        safe.push(o);
        o = safe;
    }
    Ok(o)
}
/// The arguments of each start: one with all files for `%F`, one for each file
/// if only a single one is asked for, one without files otherwise.
pub fn expand(arguments: &str, s: &Scene) -> Result<Vec<Vec<OsString>>> {
    let w = words(arguments)?;
    let all = has(&w, &[Part::All]);
    let single = has(&w, &[Part::One, Part::Name, Part::Stem]);
    if (all || single) && s.files.is_empty() {
        return Err(Error::invalid("Select the files first"));
    }
    let start = |file: Option<&Path>| -> Result<Vec<OsString>> {
        let mut v = vec![];
        for word in &w {
            if word.contains(&Part::All) {
                for f in &s.files {
                    v.push(fill(word, Some(f), s)?);
                }
            } else {
                v.push(fill(word, file, s)?);
            }
        }
        Ok(v)
    };
    if single && !all { s.files.iter().map(|f| start(Some(f))).collect() } else { Ok(vec![start(s.files.first().map(PathBuf::as_path))?]) }
}

// ---------------------------------------------------------------- programs

fn is_app(p: &Path) -> bool {
    cfg!(target_os = "macos") && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))
}
/// A full path, or a plain name looked up where programs are. The folder being
/// shown is never searched, as a stranger's file there may have the name.
pub fn find_program(name: &str) -> Option<PathBuf> {
    let name = name.trim().trim_matches('"');
    if name.is_empty() {
        return None;
    }
    let p = match name.strip_prefix("~/").filter(|_| cfg!(unix)) {
        Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
        None => PathBuf::from(name),
    };
    if p.is_absolute() {
        return (p.is_file() || is_app(&p) && p.is_dir()).then_some(p);
    }
    if p.components().count() != 1 {
        return None;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    // Programs started from the desktop do not get the PATH of the terminal.
    let more: &[&str] = if cfg!(target_os = "macos") { &["/opt/homebrew/bin", "/usr/local/bin"] } else { &[] };
    let endings: &[&str] = if cfg!(windows) && p.extension().is_none() { &[".exe", ".com", ".bat", ".cmd"] } else { &[""] };
    std::env::split_paths(&path).chain(more.iter().map(PathBuf::from)).filter(|d| d.is_absolute()).find_map(|d| endings.iter().map(|e| d.join(format!("{name}{e}"))).find(|f| f.is_file()))
}
/// Programs that read some argument as a program. A file name in there could
/// say anything, so it has to be passed beside it.
fn reads_code(program: &Path, w: &[Vec<Part>]) -> bool {
    let stem = program.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let filled = |x: &[Part]| x.iter().any(|p| !matches!(p, Part::Text(_)));
    let text = |x: &[Part]| if let [Part::Text(t)] = x { t.to_ascii_lowercase() } else { String::new() };
    let letters = match stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
        "cmd" => return w.iter().any(|x| filled(x)),
        "powershell" | "pwsh" => {
            let file = w.iter().position(|x| matches!(text(x).as_str(), "-file" | "-f"));
            return w[..file.unwrap_or(w.len())].iter().any(|x| filled(x));
        }
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "python" | "pythonw" => "c",
        "perl" | "ruby" | "osascript" => "e",
        "node" => "ep",
        "php" => "r",
        _ => return false,
    };
    let is_flag = |t: &str| t == "--eval" || t == "--print" || t == "--command" || t.starts_with('-') && !t.starts_with("--") && t.ends_with(|c| letters.contains(c));
    w.windows(2).any(|p| is_flag(&text(&p[0])) && filled(&p[1]))
        || w.iter().any(|x| filled(x) && matches!(&x[0], Part::Text(t) if t.starts_with('-') && !t.starts_with("--") && t[1..].starts_with(|c: char| letters.contains(c)) || t.starts_with("--eval=") || t.starts_with("--command=")))
}
/// What is wrong with a command, before it is saved or started.
pub fn check(a: &Addon) -> Result<PathBuf> {
    if a.name.trim().is_empty() {
        return Err(Error::invalid("Give the command a name"));
    }
    let w = words(&a.arguments)?;
    let p = find_program(&a.program).ok_or_else(|| Error::new(Kind::NotFound, t!("There is no program “{}”. Write its full path", a.program.trim())))?;
    if reads_code(&p, &w) {
        return Err(Error::new(Kind::Unsafe, "Names of files cannot stand inside a script: a name could contain commands. Put the script into a file, and give it the names as arguments"));
    }
    Ok(p)
}

/// Start it and wait. Cancelling the job stops the program.
pub fn run(ctl: &JobCtl, a: &Addon, s: &Scene) -> Result<Outcome> {
    if !a.on {
        return Err(Error::invalid("This command is switched off"));
    }
    let program = check(a)?;
    let mut o = Outcome::default();
    let starts = expand(&a.arguments, s)?;
    ctl.phase("Running");
    ctl.totals(starts.len() as u64, 0);
    for args in starts {
        ctl.checkpoint()?;
        // A file instead of a pipe: the program may go on after Bifold closes.
        let mut out = tempfile::tempfile()?;
        let mut c = if is_app(&program) {
            let mut c = Command::new("/usr/bin/open");
            c.arg("-a").arg(&program);
            let (files, rest): (Vec<_>, Vec<_>) = args.iter().partition(|x| s.files.iter().any(|f| f == Path::new(x)) || Path::new(x) == s.folder);
            c.args(files);
            if !rest.is_empty() {
                c.arg("--args").args(rest);
            }
            c
        } else {
            let mut c = Command::new(&program);
            c.args(&args);
            c
        };
        c.current_dir(&s.folder).stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out.try_clone()?);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        // No empty black window for a small tool
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let mut child = c.spawn().at(&program)?;
        o.runs += 1;
        let mut wait = 5;
        let status = loop {
            if let Some(s) = child.try_wait()? {
                break s;
            }
            if let Err(e) = ctl.checkpoint() {
                stop(&mut child);
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(wait));
            wait = (wait * 2).min(200);
        };
        o.output.push_str(&tail(&mut out));
        o.output = last(&o.output);
        if !status.success() {
            o.failed = Some(match status.code() {
                Some(c) => t!("It ended with the error code {}", c),
                None => t!("It was stopped by the system"),
            });
            *ctl.failed.lock().unwrap() = o.failed.clone();
            break;
        }
        ctl.tick(1, 0);
    }
    Ok(o)
}
fn stop(c: &mut std::process::Child) {
    // What the program started itself belongs to it.
    #[cfg(unix)]
    unsafe {
        libc::killpg(c.id() as i32, libc::SIGTERM);
    }
    #[cfg(unix)]
    for _ in 0..20 {
        if matches!(c.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = c.kill();
    let _ = c.wait();
}
fn tail(f: &mut std::fs::File) -> String {
    const MOST: u64 = 64 * 1024;
    let n = f.metadata().map_or(0, |m| m.len());
    let mut b = vec![];
    let _ = f.seek(SeekFrom::Start(n.saturating_sub(MOST)));
    let _ = f.take(MOST).read_to_end(&mut b);
    match String::from_utf8(b) {
        Ok(s) => s,
        Err(e) if n > MOST => String::from_utf8_lossy(e.as_bytes()).into_owned(),
        Err(e) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(e.as_bytes()).0.into_owned(),
    }
}
/// The end of what was written, without the signs that colour a terminal.
fn last(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\x1b' if it.peek() == Some(&'[') => while let Some(c) = it.next() && (c == '[' || !c.is_ascii_alphabetic()) {},
            '\n' | '\t' => o.push(c),
            c if c.is_control() => {}
            c => o.push(c),
        }
    }
    let lines: Vec<&str> = o.trim_end().lines().collect();
    let mut s = lines[lines.len().saturating_sub(30)..].join("\n");
    if let Some((i, _)) = s.char_indices().rev().nth(3000) {
        s = format!("…{}", &s[i..]);
    }
    if !s.is_empty() {
        s.push('\n');
    }
    s
}
/// Commands from a file that somebody gave you must be looked at first.
pub fn switch_off(settings: &mut serde_json::Value) {
    for a in settings.get_mut("addons").and_then(|a| a.as_array_mut()).into_iter().flatten() {
        if let Some(o) = a.as_object_mut() {
            o.insert("on".into(), false.into());
        }
    }
}

/// Which of `items` fit what was typed, the best first. Letters may be left
/// out, and accents do not matter.
pub fn rank<S: AsRef<str>>(typed: &str, items: &[S]) -> Vec<usize> {
    let q: Vec<char> = typed.chars().filter(|c| !c.is_whitespace()).flat_map(fold).collect();
    let mut v: Vec<(i32, usize)> = items.iter().enumerate().filter_map(|(i, s)| score(&q, s.as_ref()).map(|n| (-n, i))).collect();
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}
fn fold(c: char) -> impl Iterator<Item = char> {
    let c = c.to_lowercase().next().unwrap_or(c);
    std::iter::once(match c {
        'à'..='å' | 'ą' => 'a',
        'ç' | 'č' => 'c',
        'è'..='ë' | 'ę' | 'ė' => 'e',
        'ì'..='ï' | 'į' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'š' => 's',
        'ù'..='ü' | 'ų' | 'ū' => 'u',
        'ž' => 'z',
        c => c,
    })
}
fn score(q: &[char], s: &str) -> Option<i32> {
    let Some(first) = q.first() else { return Some(0) };
    let t: Vec<char> = s.chars().flat_map(fold).collect();
    let start = |i: usize| i == 0 || !t[i - 1].is_alphanumeric();
    // The best way to place the letters so far, by where the last one stands:
    // in a row or at the start of a word is worth more than somewhere.
    let mut best: Vec<Option<i32>> = (0..t.len()).map(|i| (t[i] == *first).then(|| if start(i) { 8 } else { 0 } - i as i32 / 4)).collect();
    for c in &q[1..] {
        let mut before = None;
        let mut next = vec![None; t.len()];
        for i in 1..t.len() {
            before = before.max(best[i - 1]);
            if t[i] == *c {
                next[i] = before.map(|b| b + if start(i) { 7 } else { 0 }).max(best[i - 1].map(|b| b + 6));
            }
        }
        best = next;
    }
    best.into_iter().flatten().max().map(|n| n - t.len() as i32 / 8)
}

#[derive(Debug, Clone, Serialize)]
pub struct About {
    /// The program and what it is given, for the question before switching on.
    pub runs: String,
    /// What it gets to see, in words.
    pub receives: String,
    /// Why it cannot run as it is.
    pub problem: Option<String>,
}
pub fn about(a: &Addon) -> About {
    let w = words(&a.arguments).unwrap_or_default();
    let mut v = vec![];
    if has(&w, &[Part::All]) {
        v.push(t!("The selected files"));
    } else if has(&w, &[Part::One, Part::Name, Part::Stem]) {
        v.push(t!("Each selected file, one after another"));
    }
    if has(&w, &[Part::Folder]) {
        v.push(t!("This folder"));
    }
    if has(&w, &[Part::Other]) {
        v.push(t!("The folder in the other panel"));
    }
    let p = find_program(&a.program).map_or_else(|| a.program.trim().to_string(), |p| p.display().to_string());
    About { runs: format!("{p} {}", a.arguments.trim()).trim_end().into(), receives: if v.is_empty() { t!("No files") } else { v.join(", ") }, problem: check(a).err().map(|e| e.message) }
}
/// Which of the six coloured tiles stands for a command, and its letter.
pub fn tile(a: &Addon) -> (usize, String) {
    let letter = a.name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    (a.id.bytes().map(usize::from).sum::<usize>() % 6, letter)
}
