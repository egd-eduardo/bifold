//! What the apps say, in the person's language.
//!
//! The English text is the key. `languages/<code>.json` holds one translation
//! for each; whatever is missing there appears in English. `{}` stands for a
//! name or number; a translation may reorder them with `{1}`, `{2}`, …

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Language {
    pub code: &'static str,
    /// In the language itself, so that people find theirs.
    pub name: &'static str,
    json: &'static str,
}
macro_rules! languages {
    ($($code:literal $name:literal;)*) => {
        &[Language { code: "en", name: "English", json: "{}" }, $(Language { code: $code, name: $name, json: include_str!(concat!("../languages/", $code, ".json")) }),*]
    };
}
/// To add one, write its file and a line here.
pub const LANGUAGES: &[Language] = languages! {
    "de" "Deutsch";
    "es" "Español";
    "fr" "Français";
    "hi" "हिन्दी";
    "ja" "日本語";
    "lt" "Lietuvių";
    "pt" "Português";
    "uk" "Українська";
    "zh" "简体中文";
};

type Catalog = HashMap<String, String>;
static CATALOGS: LazyLock<Vec<Catalog>> = LazyLock::new(|| LANGUAGES.iter().map(|l| serde_json::from_str(l.json).unwrap_or_default()).collect());
static NOW: AtomicUsize = AtomicUsize::new(0);

/// Use the first of these that exists. Takes "pt-PT", "pt_PT.UTF-8" and "pt".
pub fn choose<S: AsRef<str>>(wanted: impl IntoIterator<Item = S>) {
    NOW.store(wanted.into_iter().find_map(|w| find(w.as_ref())).unwrap_or(0), Ordering::Relaxed);
}
fn find(wanted: &str) -> Option<usize> {
    let w = wanted.to_lowercase();
    let mut parts = w.split(['-', '_', '.', '@']);
    let code = parts.next().unwrap_or("");
    // Bifold has the simplified script; who reads the traditional one gets their next language.
    if code == "zh" && !w.contains("hans") && parts.any(|p| ["hant", "tw", "hk", "mo"].contains(&p)) {
        return None;
    }
    LANGUAGES.iter().position(|l| l.code == code)
}
pub fn current() -> &'static Language {
    &LANGUAGES[NOW.load(Ordering::Relaxed)]
}
/// Everything known in the current language, for front ends not written in Rust.
pub fn catalog() -> &'static HashMap<String, String> {
    &CATALOGS[NOW.load(Ordering::Relaxed)]
}
pub fn tr(english: &str) -> &str {
    if NOW.load(Ordering::Relaxed) == 0 { english } else { catalog().get(english).map_or(english, String::as_str) }
}
pub fn fill(english: &str, values: &[&dyn Display]) -> String {
    insert(tr(english), values)
}
fn insert(pattern: &str, values: &[&dyn Display]) -> String {
    let (mut rest, mut out, mut next) = (pattern, String::new(), 0);
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}').map(|b| a + b) else { break };
        out.push_str(&rest[..a]);
        let i = match rest[a + 1..b].parse::<usize>() {
            Ok(n) => n.wrapping_sub(1),
            Err(_) => {
                next += 1;
                next - 1
            }
        };
        if let Some(v) = values.get(i) {
            out.push_str(&v.to_string());
        }
        rest = &rest[b + 1..];
    }
    out + rest
}
/// Which form of a noun goes with a number: 0 for one, 1 for more, 2 for the many of some languages.
fn form(code: &str, n: u64) -> usize {
    let (ones, tens) = (n % 10, n % 100);
    match code {
        "fr" | "hi" => usize::from(n > 1),
        "lt" if ones == 1 && tens != 11 => 0,
        "lt" => if ones == 0 || (11..20).contains(&tens) { 2 } else { 1 },
        "uk" if ones == 1 && tens != 11 => 0,
        "uk" => if (2..5).contains(&ones) && !(12..15).contains(&tens) { 1 } else { 2 },
        _ => usize::from(n != 1),
    }
}
/// "1 item" or "3 items"; `digits` is the number as people read it.
/// A language with a form for many has both in the plural, as in "{} файли|{} файлів".
pub fn count(n: u64, digits: &str, one: &str) -> String {
    let form = form(current().code, n);
    let english = if form == 0 { format!("{{}} {one}") } else { format!("{{}} {one}s") };
    let known = tr(&english);
    insert(known.split('|').nth(form.saturating_sub(1)).unwrap_or(known), &[&digits])
}

/// A sentence in the person's language: `t!("Copy {}", name)`.
#[macro_export]
macro_rules! t {
    ($p:literal) => { $crate::i18n::tr($p).to_string() };
    ($p:literal, $($v:expr),+ $(,)?) => { $crate::i18n::fill($p, &[$(&$v as &dyn std::fmt::Display),+]) };
}

#[cfg(test)]
mod tests {
    use super::{find, form};

    #[test]
    fn the_script_of_chinese_counts() {
        for (wanted, found) in [("zh-Hans-CN", true), ("zh_CN.UTF-8", true), ("zh", true), ("zh-Hans-HK", true), ("zh-Hant-TW", false), ("zh_TW.UTF-8", false), ("zh-HK", false)] {
            assert_eq!(find(wanted).is_some(), found, "{wanted}");
        }
    }
    #[test]
    fn numbers_take_the_right_form() {
        let all = |code, n: &[u64]| n.iter().map(|n| form(code, *n)).collect::<Vec<_>>();
        assert_eq!(all("en", &[0, 1, 2, 21]), [1, 0, 1, 1]);
        assert_eq!(all("fr", &[0, 1, 2, 21]), [0, 0, 1, 1]);
        assert_eq!(all("hi", &[0, 1, 2]), [0, 0, 1]);
        assert_eq!(all("lt", &[0, 1, 2, 9, 10, 11, 12, 20, 21, 22, 111, 112]), [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 2]);
        assert_eq!(all("uk", &[0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25, 111, 112]), [2, 0, 1, 1, 2, 2, 2, 2, 0, 1, 2, 2, 2]);
    }
}
