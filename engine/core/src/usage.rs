//! What takes up the space on a disk.

use crate::error::{At, Error, Kind, Result};
use crate::job::JobCtl;
use serde::Serialize;
use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

/// A file or folder with the space it occupies on the disk.
#[derive(Debug, Default, Serialize)]
pub struct Usage {
    pub name: String,
    pub size: u64,
    pub files: u64,
    pub dir: bool,
    /// Largest first. Small items are only counted in `rest`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Usage>,
    pub rest_size: u64,
    pub rest_count: u64,
    /// Folders in here that could not be read.
    pub unreadable: u64,
}

const THREADS: usize = 6;
/// Items below this share of the whole are too small to show one by one.
const SMALLEST: u64 = 4000;
/// Files below this are counted at once, to keep memory low.
const SMALL_FILE: u64 = 64 * 1024;

/// Device and number of a file that has several names.
type Id = (u64, u64);

struct Folder {
    parent: usize,
    name: String,
    big: Vec<(String, u64)>,
    small_size: u64,
    small_count: u64,
    unreadable: bool,
}
#[derive(Default)]
struct Work {
    folders: Vec<Folder>,
    todo: Vec<(usize, PathBuf)>,
    busy: usize,
    /// Files with several names count once.
    seen: HashSet<Id>,
    stop: bool,
}

#[cfg(unix)]
mod sys {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    pub fn occupied(m: &Metadata) -> u64 {
        m.blocks() * 512
    }
    pub fn device(m: &Metadata) -> u64 {
        m.dev()
    }
    pub fn shared(m: &Metadata) -> Option<(u64, u64)> {
        (m.nlink() > 1).then(|| (m.dev(), m.ino()))
    }
}
#[cfg(not(unix))]
mod sys {
    use super::*;
    pub fn occupied(m: &Metadata) -> u64 {
        m.len()
    }
    pub fn device(_: &Metadata) -> u64 {
        0
    }
    pub fn shared(_: &Metadata) -> Option<(u64, u64)> {
        None
    }
}
/// A cloud folder whose content is not on this Mac. Looking inside would fetch it.
fn online_only(m: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    return std::os::macos::fs::MetadataExt::st_flags(m) & 0x4000_0000 != 0;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = m;
        false
    }
}

/// Add up a folder. Stays on its disk, and never follows links.
pub fn usage(ctl: &JobCtl, root: &Path) -> Result<Usage> {
    let m = fs::metadata(root).at(root)?;
    if !m.is_dir() {
        return Err(Error::new(Kind::Invalid, "This is not a folder").at(root));
    }
    fs::read_dir(root).at(root)?;
    ctl.phase("Adding up");
    let mut devices = vec![sys::device(&m)];
    // macOS shows its system and data volumes as one disk.
    if cfg!(target_os = "macos") && root == Path::new("/") {
        devices.extend(fs::metadata("/System/Volumes/Data").ok().map(|m| sys::device(&m)));
    }
    let first = Folder { parent: 0, name: root.to_string_lossy().into_owned(), big: vec![], small_size: 0, small_count: 0, unreadable: false };
    let work = Mutex::new(Work { folders: vec![first], todo: vec![(0, root.to_path_buf())], ..Work::default() });
    let more = Condvar::new();
    let failure = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                loop {
                    let mut w = work.lock().unwrap();
                    let (at, path) = loop {
                        if w.stop || w.todo.is_empty() && w.busy == 0 {
                            more.notify_all();
                            return;
                        }
                        match w.todo.pop() {
                            Some(x) => break x,
                            None => w = more.wait(w).unwrap(),
                        }
                    };
                    w.busy += 1;
                    drop(w);
                    let stopped = ctl.checkpoint();
                    let found = if stopped.is_ok() { look(&path, &devices) } else { Found::default() };
                    let mut w = work.lock().unwrap();
                    w.busy -= 1;
                    if let Err(e) = stopped {
                        *failure.lock().unwrap() = Some(e);
                        w.stop = true;
                    }
                    let (mut size, count) = (0, found.files.len() as u64);
                    for (name, bytes, id) in found.files {
                        if id.is_some_and(|id| !w.seen.insert(id)) {
                            continue;
                        }
                        size += bytes;
                        if bytes >= SMALL_FILE {
                            w.folders[at].big.push((name, bytes));
                        } else {
                            w.folders[at].small_size += bytes;
                            w.folders[at].small_count += 1;
                        }
                    }
                    w.folders[at].unreadable = found.unreadable;
                    for name in found.folders {
                        let next = w.folders.len();
                        w.todo.push((next, path.join(&name)));
                        w.folders.push(Folder { parent: at, name: name.to_string_lossy().into_owned(), big: vec![], small_size: 0, small_count: 0, unreadable: false });
                    }
                    more.notify_all();
                    drop(w);
                    ctl.current(&path.to_string_lossy());
                    ctl.tick(count, size);
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    Ok(add_up(work.into_inner().unwrap().folders))
}

#[derive(Default)]
struct Found {
    files: Vec<(String, u64, Option<Id>)>,
    folders: Vec<std::ffi::OsString>,
    unreadable: bool,
}
fn look(path: &Path, devices: &[u64]) -> Found {
    let mut f = Found::default();
    let Ok(list) = fs::read_dir(path) else { return Found { unreadable: true, ..f } };
    for e in list {
        // The entry's own metadata: links are not followed.
        let Ok(e) = e else { f.unreadable = true; continue };
        let Ok(m) = e.metadata() else { continue };
        if !m.is_dir() {
            f.files.push((e.file_name().to_string_lossy().into_owned(), sys::occupied(&m), sys::shared(&m)));
        } else if devices.contains(&sys::device(&m)) && !online_only(&m) && !(cfg!(target_os = "macos") && e.path() == Path::new("/System/Volumes")) {
            f.folders.push(e.file_name());
        }
    }
    f
}

/// From the innermost folders outwards: a folder always comes after its parent.
fn add_up(folders: Vec<Folder>) -> Usage {
    let total: u64 = folders.iter().map(|f| f.small_size + f.big.iter().map(|b| b.1).sum::<u64>()).sum();
    let least = total / SMALLEST;
    let mut inside: Vec<Vec<Usage>> = folders.iter().map(|_| vec![]).collect();
    let mut done = Usage::default();
    for (i, f) in folders.into_iter().enumerate().rev() {
        let mut u = Usage { name: f.name, dir: true, rest_size: f.small_size, rest_count: f.small_count, files: f.small_count, size: f.small_size, unreadable: f.unreadable as u64, ..Usage::default() };
        let files = f.big.into_iter().map(|(name, size)| Usage { name, size, files: 1, ..Usage::default() });
        for x in std::mem::take(&mut inside[i]).into_iter().chain(files) {
            u.size += x.size;
            u.files += x.files;
            u.unreadable += x.unreadable;
            if x.size >= least.max(1) {
                u.items.push(x);
            } else {
                u.rest_size += x.size;
                u.rest_count += 1;
            }
        }
        u.items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        if i == 0 { done = u } else { inside[f.parent].push(u) }
    }
    done
}
