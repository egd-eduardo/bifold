//! The help behind F1: what to do, step by step, and where the video shows it.
//!
//! `help/<language>.json` holds the topics. `help/videos.json` holds the
//! addresses of the videos in each language and the second at which each topic
//! begins; a language without one there shows no button for it.

use crate::i18n;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Written {
    id: String,
    title: String,
    steps: Vec<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Topic {
    pub id: &'static str,
    pub title: &'static str,
    pub steps: &'static [String],
    /// Names of the commands it is about. Not every front end has all of them.
    pub commands: &'static [&'static str],
    /// The place in the detailed video
    pub video: Option<String>,
}
#[derive(Deserialize)]
struct Video {
    quick: String,
    full: String,
    at: HashMap<String, u32>,
}
macro_rules! files {
    ($($code:literal)*) => { &[$(($code, include_str!(concat!("../help/", $code, ".json")))),*] };
}
const FILES: &[(&str, &str)] = files!("en" "de" "es" "fr" "hi" "ja" "lt" "pt" "uk" "zh");
static BOOKS: LazyLock<HashMap<&str, Vec<Written>>> = LazyLock::new(|| FILES.iter().map(|(l, s)| (*l, serde_json::from_str(s).unwrap_or_default())).collect());
static VIDEOS: LazyLock<HashMap<String, Video>> = LazyLock::new(|| serde_json::from_str(include_str!("../help/videos.json")).unwrap_or_default());

const COMMANDS: &[(&str, &[&str])] = &[
    ("window", &["toggleToolbar", "toggleCentre", "swapPanels", "samePath", "openInOther"]),
    ("move", &["switchPanel", "openItem", "up", "back", "forward", "home", "goTo", "places", "addFavourite"]),
    ("select", &["mark", "markAll", "unmarkAll", "invert", "selectGroup", "filter"]),
    ("copy", &["copy", "move", "makeDir", "newFile", "rename"]),
    ("delete", &["trash", "deletePermanently"]),
    ("undo", &["undo", "redo", "operations"]),
    ("view", &["view", "edit", "togglePreview", "properties"]),
    ("tabs", &["newTab", "closeTab", "lockTab", "nextTab", "previousTab", "workspaces"]),
    ("archive", &["pack", "unpack", "testArchive"]),
    ("search", &["find"]),
    ("sync", &["compareFolders", "compareFiles"]),
    ("rename", &["multiRename"]),
    ("tools", &["usage", "duplicates", "checksums", "verifyChecksums", "split", "join"]),
    ("servers", &["connect"]),
    ("google", &["connect"]),
    ("clouds", &["connect"]),
    ("safe", &["inspect"]),
    ("admin", &["admin"]),
    ("commands", &["palette", "addons"]),
    ("settings", &["settings", "shortcuts"]),
    ("updates", &["update"]),
];

/// Everything there is, in the language of the app.
pub fn topics() -> Vec<Topic> {
    let code = i18n::current().code;
    let video = VIDEOS.get(code);
    let book = BOOKS.get(code).or_else(|| BOOKS.get("en")).map_or(&[][..], Vec::as_slice);
    book.iter().map(|t| Topic {
        id: &t.id,
        title: &t.title,
        steps: &t.steps,
        commands: COMMANDS.iter().find(|c| c.0 == t.id).map_or(&[], |c| c.1),
        video: video.and_then(|v| Some(format!("https://youtu.be/{}?t={}", v.full, v.at.get(&t.id)?))),
    }).collect()
}
/// The short video about everything
pub fn overview() -> Option<String> {
    VIDEOS.get(i18n::current().code).map(|v| format!("https://youtu.be/{}", v.quick))
}
/// Which topics have every word that was typed. Those with all of them in the title come first.
pub fn find(typed: &str, topics: &[Topic]) -> Vec<usize> {
    let typed = typed.to_lowercase();
    let words: Vec<&str> = typed.split_whitespace().collect();
    let has = |s: &str| { let s = s.to_lowercase(); words.iter().all(|w| s.contains(w)) };
    let (mut first, mut rest) = (vec![], vec![]);
    for (i, t) in topics.iter().enumerate() {
        if has(t.title) {
            first.push(i);
        } else if has(&format!("{} {}", t.title, t.steps.join(" "))) {
            rest.push(i);
        }
    }
    first.extend(rest);
    first
}
/// A topic as plain text. `keys`: each command with its keys, as they are set now.
pub fn text(t: &Topic, keys: &[(String, String)]) -> String {
    let mut s = t.steps.iter().map(|s| format!("•  {s}")).collect::<Vec<_>>().join("\n\n");
    if !keys.is_empty() {
        s.push('\n');
    }
    for (name, k) in keys {
        s.push_str(&if k.is_empty() { format!("\n{name}") } else { format!("\n{name}:  {k}") });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_topic() {
        assert_eq!(FILES.len(), i18n::LANGUAGES.len());
        let shape = |l: &str| BOOKS[l].iter().map(|t| (t.id.clone(), t.steps.len())).collect::<Vec<_>>();
        let english = shape("en");
        assert_eq!(english.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), COMMANDS.iter().map(|c| c.0).collect::<Vec<_>>());
        for l in i18n::LANGUAGES {
            assert_eq!(shape(l.code), english, "{}", l.code);
            assert!(BOOKS[l.code].iter().all(|t| !t.title.is_empty() && t.steps.iter().all(|s| s.chars().count() > 5)), "{}", l.code);
        }
    }
    #[test]
    fn every_video_has_the_topics_of_its_time() {
        serde_json::from_str::<HashMap<String, Video>>(include_str!("../help/videos.json")).unwrap();
        for (l, v) in VIDEOS.iter() {
            assert!(i18n::LANGUAGES.iter().any(|x| x.code == l) && v.quick.len() == 11 && v.full.len() == 11 && v.quick != v.full, "{l}");
            // Written after the videos were made: such a topic has no button for them.
            let at: Vec<u32> = COMMANDS.iter().filter(|c| c.0 != "admin").map(|c| v.at[c.0]).collect();
            assert!(at.is_sorted_by(|a, b| a < b) && at[0] > 0, "{l}: {at:?}");
        }
    }
    #[test]
    fn found_by_words() {
        let all = topics();
        assert_eq!(find("", &all).len(), all.len());
        assert_eq!(all[find("google", &all)[0]].id, "google");
        assert!(find("interrupted COPY", &all).iter().any(|i| all[*i].id == "undo"));
        assert!(find("zebra", &all).is_empty());
        let t = text(&all[0], &[("Copy".into(), "F5".into()), ("Split".into(), String::new())]);
        assert!(t.starts_with("•  ") && t.ends_with("\n\nCopy:  F5\nSplit"), "{t}");
    }
}
