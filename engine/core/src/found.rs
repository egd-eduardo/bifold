//! Search results shown in a panel: a list of files from many folders.
//!
//! The rows are the files themselves, not copies. Each is named by its path
//! below the folder that was searched, so that a command which joins the
//! panel's folder and a row's name reaches the real file. The lists live in
//! memory only and end with the program.

use crate::error::{Error, Kind, Result};
use crate::listing::Location;
use std::collections::HashSet;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::Mutex;

/// So many lists are kept for "Back"; the oldest goes first.
const KEEP: usize = 20;

struct List {
    id: u64,
    root: PathBuf,
    names: Vec<String>,
}
static LISTS: Mutex<(u64, Vec<List>)> = Mutex::new((0, vec![]));

/// Remember these files, all below `root`, and say where a panel finds them.
pub fn keep(root: &Path, paths: &[PathBuf]) -> Result<Location> {
    let mut seen = HashSet::new();
    let names: Vec<String> = paths
        .iter()
        // Put together anew, so that Windows has one kind of separator in it
        .filter_map(|p| p.strip_prefix(root).ok()?.components().collect::<PathBuf>().to_str().map(String::from))
        .filter(|n| !n.is_empty() && seen.insert(n.clone()))
        .collect();
    if names.is_empty() {
        return Err(Error::invalid("There is nothing to show in the panel"));
    }
    let mut l = LISTS.lock().unwrap();
    l.0 += 1;
    let id = l.0;
    l.1.push(List { id, root: root.into(), names });
    let over = l.1.len().saturating_sub(KEEP);
    l.1.drain(..over);
    Ok(Location { path: root.into(), inner: None, found: Some(id) })
}
pub fn names(id: u64) -> Result<Vec<String>> {
    let l = LISTS.lock().unwrap();
    l.1.iter().find(|l| l.id == id).map(|l| l.names.clone()).ok_or_else(|| Error::new(Kind::NotFound, "These search results are no longer kept. Search again"))
}
/// A renamed file stays in the lists. Its old name stays too, unseen as long
/// as no such file exists, so that undoing brings the row back.
pub(crate) fn renamed(old: &Path, new: &Path) {
    for l in &mut LISTS.lock().unwrap().1 {
        let (Ok(o), Ok(n)) = (old.strip_prefix(&l.root), new.strip_prefix(&l.root)) else { continue };
        let more: Vec<String> = l
            .names
            .iter()
            // Also what lies in a renamed folder
            .filter_map(|x| {
                let rest = Path::new(x).strip_prefix(o).ok()?;
                let p = if rest.as_os_str().is_empty() { n.to_path_buf() } else { n.join(rest) };
                p.to_str().map(String::from)
            })
            .filter(|x| !l.names.contains(x))
            .collect();
        l.names.extend(more);
    }
}

/// Where the file's own name begins in the name of a row.
pub fn base(name: &str) -> usize {
    name.rfind(MAIN_SEPARATOR).map_or(0, |i| i + 1)
}
/// For the eye: the file's name first, then the folder it is in.
pub fn shown(name: &str) -> String {
    match base(name) {
        0 => name.into(),
        i => format!("{}  —  {}", &name[i..], &name[..i - 1]),
    }
}

/// Only the outermost: a search may find a folder and also what is in it, and
/// whatever happens to the folder happens to its content.
pub(crate) fn outermost(paths: &[PathBuf]) -> Vec<PathBuf> {
    let all: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
    paths.iter().filter(|p| !p.ancestors().skip(1).any(|a| all.contains(a))).cloned().collect()
}
