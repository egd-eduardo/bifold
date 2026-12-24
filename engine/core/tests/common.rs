#![allow(dead_code)]
pub use bifold_core::{job::*, ops::*, *};
pub use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
pub use tempfile::TempDir;

pub fn tmp() -> TempDir {
    tempfile::tempdir().unwrap()
}
pub fn put(root: &Path, rel: &str, data: impl AsRef<[u8]>) -> PathBuf {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, data).unwrap();
    p
}
pub fn get(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p.as_ref()).unwrap_or_else(|e| panic!("{}: {e}", p.as_ref().display()))
}
pub fn with(c: Conflict) -> Options {
    Options { conflict: c, ..Options::default() }
}
/// Every path with its content, for whole-tree comparisons. Also proves no
/// temporary file was left behind, since it would show up here.
pub fn tree(root: &Path) -> Vec<String> {
    fn walk(root: &Path, d: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if platform::has_companion_files(d) && p.file_name().unwrap().to_string_lossy().starts_with("._") {
                continue;
            }
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            let m = fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                out.push(format!("{rel}/"));
                walk(root, &p, out);
            } else if m.is_symlink() {
                out.push(format!("{rel} -> {}", fs::read_link(&p).unwrap().display()));
            } else {
                out.push(format!("{rel} = {}", String::from_utf8_lossy(&fs::read(&p).unwrap())));
            }
        }
    }
    let mut v = vec![];
    walk(root, root, &mut v);
    v.sort();
    v
}
/// A job whose questions are answered by `f`.
pub fn answering(f: impl Fn(&Question) -> (Action, bool) + Send + Sync + 'static) -> (Arc<JobCtl>, Arc<Mutex<Vec<Question>>>) {
    let asked = Arc::new(Mutex::new(vec![]));
    let log = asked.clone();
    let ctl = Arc::new_cyclic(|w: &std::sync::Weak<JobCtl>| {
        let w = w.clone();
        JobCtl::new(move |e| {
            if let Event::Ask(q) = e {
                let (action, all) = f(&q);
                log.lock().unwrap().push(q);
                w.upgrade().unwrap().answer(Answer { action, all });
            }
        })
    });
    (ctl, asked)
}
