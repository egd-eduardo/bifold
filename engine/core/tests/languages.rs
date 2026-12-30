//! Every text of the three apps has a translation in every language.

use bifold_core::i18n::{self, LANGUAGES};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Looks like text, but is a name or something no person reads.
const NOT_TEXT: &[&str] = &[
    "Bifold", "OK", "Shift_JIS", "SQLite format 30", "25 MB (email)",
    // Names, keys and folders
    "Alt+", "Ctrl+", "Shift+", "Del", "Ins", "End", "Enter", "Backspace", "Insert", "Num *", "Num +", "Num -", "Num ×", "Num −", "Up", "Down", "Space", "Tab", "Consolas", "Explorer", "Bifold Settings.json", "Bifold: settings were not saved: {}", "Bifold: there is no history: {}", ".Trash", ".Trash-{uid}", "$Recycle.Bin", "Bifold-{}", "Bifold server connections", "Server connections", "server connections", "log txt md", "Amazon S3", "Cloudflare", "Cloudflare R2", "DigitalOcean Spaces", "Dropbox", "Google Drive", "Minio", "Nextcloud", "Wasabi", "iCloud Drive", "google cloud storage", "Error", "Examples", "Exclusive", "Option",
    // Fields and messages of other programs, and notes for programmers
    "--after {process} --side {side}", "on run {exe, socket, me, why}", "end run",
    "do shell script quoted form of exe & \" {ARGUMENT} \" & quoted form of socket & \" \" & quoted form of me with prompt why with administrator privileges",
    " ]; then exec ", "; else exec ", "Bifold-", ".Bifold-update-", "Bifold-{}-{end}", "linux-{ARCH}.deb", "macos-{ARCH}.dmg", "sudo apt install '{}'", "State", "Value", "Path", "Prompt", "Inplace", "Bifold needs a graphical desktop.", "This front end is for Linux. On a Mac, use scripts/package-macos.sh.", "This front end is for Windows. On a Mac, use scripts/package-macos.sh.", "a job gives what it promised", "the main window exists", "the pictures are part of the program", "the sorter of a list", "font-size: {n}pt; ", "the test folder", "three columns", "Segoe UI", "insert space", "No listing", "program files", "program files (x86)", "{} – Bifold", "Bifold {}", "connection refused", "actively refused it", "did not properly respond", "not enough space on the disk", "unreachable host", "unreachable network", "context canceled", "couldn't fetch token", "directory not found", "empty token", "host key", "insufficient storage", "login incorrect", "network is unreachable", "no route to host", "no space left", "no such host", "object not found", "permission denied", "token expired", "unable to authenticate",
];

/// The strings of a source file, without comments. `\(…)` in Swift is code, so its strings count on their own.
fn strings(s: &str, out: &mut Vec<String>) {
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            '/' if b.get(i + 1) == Some(&'/') => while i < b.len() && b[i] != '\n' { i += 1 },
            // A character such as '"'
            '\'' if b.get(i + 2) == Some(&'\'') => i += 3,
            '\'' if b.get(i + 1) == Some(&'\\') => i += 4,
            '"' => i = string(&b, i + 1, out),
            _ => i += 1,
        }
    }
}
fn string(b: &[char], mut i: usize, out: &mut Vec<String>) -> usize {
    let mut t = String::new();
    while i < b.len() && b[i] != '"' {
        if b[i] != '\\' {
            t.push(b[i]);
            i += 1;
            continue;
        }
        match b[i + 1] {
            '(' => {
                let (from, mut depth) = (i + 2, 1);
                i += 2;
                while depth > 0 {
                    match b[i] {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        '"' => i = string(b, i + 1, &mut vec![]) - 1,
                        _ => {}
                    }
                    i += 1;
                }
                strings(&b[from..i - 1].iter().collect::<String>(), out);
                t.push_str("{}");
            }
            'n' => { t.push('\n'); i += 2 }
            'r' => { t.push('\r'); i += 2 }
            't' => { t.push('\t'); i += 2 }
            'u' => { while b[i] != '}' { i += 1 } t.push('\u{fffd}'); i += 1 }
            c => { t.push(c); i += 2 }
        }
    }
    out.push(t);
    i + 1
}
fn reads_like_text(s: &str) -> bool {
    let mut plain = String::new();
    let mut inside = false;
    for c in s.chars() {
        match c { '{' => inside = true, '}' => { inside = false; plain.push(' ') } _ if !inside => plain.push(c), _ => {} }
    }
    let words: Vec<&str> = plain.split_whitespace().collect();
    let small = |w: &str| { let w = w.trim_matches(|c: char| ",.;:?!…()“”’".contains(c)); w.len() > 1 && w.chars().all(|c| c.is_ascii_lowercase() || c == '’' || c == '-') };
    let title = |w: &str| { let w = w.trim_matches(|c: char| !c.is_alphanumeric()); w.len() > 1 && w.starts_with(|c: char| c.is_ascii_uppercase()) && w[1..].chars().all(|c| c.is_ascii_lowercase() || c == '-') };
    let code = plain.contains(".bifold-") || plain.contains("HTTP/1.1") || plain.contains(";Bifold;") || s.contains("{e}") || plain.contains("::") || plain.contains("://") && words.len() < 3 || plain.contains(['=', '<', '@', '$', '\\']) && !plain.contains("name") && !plain.contains(". ") || plain.starts_with('/') && words.len() == 1;
    // "PNG image"
    let short = |w: &str| { let w = w.trim_matches(['(', ')']); w.len() > 1 && w.chars().all(|c| c.is_ascii_alphabetic()) && w.chars().filter(|c| c.is_ascii_uppercase()).count() > 1 };
    if !code && words.len() < 5 && words.windows(2).any(|w| short(w[0]) && small(w[1])) {
        return true;
    }
    !code && words.iter().any(|w| title(w)) || !code && words.windows(2).any(|w| small(w[0]) && small(w[1]))
}

/// The title of a menu, with its key marked.
fn menu(s: &str) -> bool {
    s.contains('_') && s.chars().all(|c| c.is_ascii_alphabetic() || c == '_') && s.contains(|c: char| c.is_ascii_uppercase()) && s.contains(|c: char| c.is_ascii_lowercase())
}

fn wanted() -> BTreeMap<String, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let explicit = regex::Regex::new(r#"\b(?:tr|t!)\((?:[^"()]* \? |if [^"]*\{ )?"((?:[^"\\]|\\.)*)"(?: : "((?:[^"\\]|\\.)*)"| \} else \{ "((?:[^"\\]|\\.)*)")?"#).unwrap();
    let counted = regex::Regex::new(r#"\bcount\([^"\n]*?, "([a-z ]+)"\)"#).unwrap();
    let mut all = BTreeMap::new();
    for d in ["engine/core/src", "engine/ffi/src", "linux/src", "windows/src", "macos/Sources/BifoldUI"] {
        for f in fs::read_dir(root.join(d)).unwrap().flatten() {
            let (name, s) = (format!("{d}/{}", f.file_name().to_string_lossy()), fs::read_to_string(f.path()).unwrap());
            if name.ends_with("selftest.rs") || name.ends_with("i18n.rs") || name.ends_with("Language.swift") || name.ends_with("Icons.swift") {
                continue;
            }
            let s = s.split("#[cfg(test)]").next().unwrap();
            let mut found = vec![];
            strings(s, &mut found);
            found.retain(|t| (reads_like_text(t) || menu(t)) && !NOT_TEXT.contains(&t.as_str()));
            for c in explicit.captures_iter(s) {
                found.extend((1..4).filter_map(|i| c.get(i)).map(|m| m.as_str().replace("\\n", "\n").replace("\\\"", "\"")));
            }
            for c in counted.captures_iter(s) {
                found.extend([format!("{{}} {}", &c[1]), format!("{{}} {}s", &c[1])]);
            }
            for t in found {
                all.entry(t).or_insert_with(|| name.clone());
            }
        }
    }
    all
}
/// How often each value appears, by number.
fn values(s: &str) -> Vec<usize> {
    let (mut v, mut next) = (vec![], 1);
    for p in s.split('{').skip(1) {
        let inner = p.split('}').next().unwrap_or("");
        v.push(inner.parse().unwrap_or_else(|_| { next += 1; next - 1 }));
    }
    v.sort();
    v
}

#[test]
fn every_text_is_translated() {
    let wanted = wanted();
    assert!(wanted.len() > 500, "only {} texts found", wanted.len());
    if let Ok(p) = std::env::var("BIFOLD_TEXTS") {
        fs::write(p, serde_json::to_string_pretty(&wanted).unwrap()).unwrap();
    }
    let counted: Vec<String> = wanted.keys().filter(|k| k.ends_with('s') && wanted.contains_key(&k[..k.len() - 1]) && k.starts_with("{} ")).cloned().collect();
    let mut wrong = vec![];
    for l in LANGUAGES.iter().skip(1) {
        i18n::choose([l.code]);
        let c = i18n::catalog();
        for (t, file) in &wanted {
            match c.get(t) {
                None => wrong.push(format!("{}: missing, from {file}: {t:?}", l.code)),
                // Two plural forms, both with the number
                Some(x) if ["lt", "uk"].contains(&l.code) && counted.contains(t) => {
                    if x.split('|').count() != 2 || x.split('|').any(|f| values(f) != values(t)) {
                        wrong.push(format!("{}: needs the forms for a few and for many: {t:?} – {x:?}", l.code));
                    }
                }
                Some(x) if values(x) != values(t) => wrong.push(format!("{}: the values differ: {t:?} – {x:?}", l.code)),
                Some(x) if x.trim().is_empty() => wrong.push(format!("{}: empty: {t:?}", l.code)),
                Some(x) if (t.starts_with(' '), menu(t), t.ends_with('…'), t.ends_with(':')) != (x.starts_with(' '), menu(t) && x.contains('_'), x.ends_with('…'), x.ends_with(':')) => wrong.push(format!("{}: begins or ends differently: {t:?} – {x:?}", l.code)),
                _ => {}
            }
        }
        let known: BTreeSet<_> = wanted.keys().collect();
        wrong.extend(c.keys().filter(|k| !known.contains(k)).map(|k| format!("{}: no longer used: {k:?}", l.code)));
    }
    i18n::choose(["en"]);
    assert!(wrong.is_empty(), "{} problems\n{}", wrong.len(), wrong.join("\n"));
}
