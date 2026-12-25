//! Taking operations back. The history is one for the whole program, so these
//! tests run one after the other. Every file is in a temporary folder, and the
//! "Trash" is a folder there too.
mod common;
use bifold_core::history::{self, Shown};
use bifold_core::{archive, compare, tools};
use common::*;
use std::sync::{MutexGuard, OnceLock};

struct Set {
    t: TempDir,
    dir: TempDir,
    _one: MutexGuard<'static, ()>,
}
fn start() -> Set {
    static ONE: Mutex<()> = Mutex::new(());
    static BIN: OnceLock<TempDir> = OnceLock::new();
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    BIN.get_or_init(|| {
        let b = tmp();
        let bin = b.path().to_path_buf();
        platform::set_trasher(Box::new(move |f| {
            let at = (0..).map(|i| bin.join(format!("{i} {}", f.file_name().unwrap().to_string_lossy()))).find(|p| fs::symlink_metadata(p).is_err()).unwrap();
            fs::rename(f, &at)?;
            Ok(Some(at))
        }));
        b
    });
    let (t, dir) = (tmp(), tmp());
    history::configure(dir.path(), true).unwrap();
    put(t.path(), "a/one.txt", "one");
    put(t.path(), "a/sub/two.txt", "two");
    put(t.path(), "a/sub/deep/three.txt", "three");
    put(t.path(), "b/keep.txt", "keep");
    Set { t, dir, _one: one }
}
impl Set {
    fn p(&self, s: &str) -> PathBuf {
        self.t.path().join(s)
    }
    fn tree(&self) -> Vec<String> {
        tree(self.t.path())
    }
    fn file(&self, id: u64, kind: &str) -> PathBuf {
        self.dir.path().join(format!("{id}.{kind}"))
    }
    /// Change what the history says about an operation.
    fn edit(&self, id: u64, key: &str, v: serde_json::Value) {
        let f = self.file(id, "json");
        let mut e: serde_json::Value = serde_json::from_str(&get(&f)).unwrap();
        e[key] = v;
        fs::write(&f, e.to_string()).unwrap();
    }
}
fn quiet() -> JobCtl {
    JobCtl::silent()
}
fn last() -> Shown {
    history::list().remove(0)
}
fn undo() -> Report {
    history::undo(&quiet(), history::next(false).expect("something to undo").id).unwrap()
}
fn redo() -> Report {
    history::undo(&quiet(), history::next(true).expect("something to redo").id).unwrap()
}
/// Do something, take it back, do it again: each time the folders must be exactly the same.
fn there_and_back(s: &Set, work: impl FnOnce()) {
    let before = s.tree();
    work();
    let after = s.tree();
    assert_ne!(before, after);
    for _ in 0..2 {
        let r = undo();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(s.tree(), before);
        let r = redo();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(s.tree(), after);
    }
    undo();
    assert_eq!(s.tree(), before);
    assert!(history::next(false).is_none(), "nothing else was recorded: {:?}", history::list());
}

#[test]
fn copy_a_folder() {
    let s = start();
    there_and_back(&s, || drop(copy(&quiet(), &[s.p("a")], &s.p("b"), &Options::default()).unwrap()));
}

#[test]
fn copy_that_replaces_brings_the_old_version_back() {
    let s = start();
    put(s.t.path(), "b/one.txt", "older and longer");
    platform::set_mtime(&s.p("b/one.txt"), 1_000_000_000).unwrap();
    there_and_back(&s, || {
        copy(&quiet(), &[s.p("a/one.txt")], &s.p("b"), &with(Conflict::Replace)).unwrap();
        assert_eq!(get(s.p("b/one.txt")), "one");
        assert!(last().kept > 0);
        assert_eq!(history::preview(last().id).unwrap().len(), 2);
    });
    assert_eq!(mtime_secs(&fs::metadata(s.p("b/one.txt")).unwrap()), 1_000_000_000);
}

#[test]
fn copy_into_an_existing_folder_leaves_what_was_there() {
    let s = start();
    put(s.t.path(), "b/a/own.txt", "own");
    put(s.t.path(), "b/a/sub/two.txt", "old two");
    there_and_back(&s, || drop(copy(&quiet(), &[s.p("a")], &s.p("b"), &with(Conflict::Replace)).unwrap()));
}

#[test]
fn moving_and_merging() {
    let s = start();
    put(s.t.path(), "b/a/sub/two.txt", "old two");
    there_and_back(&s, || drop(move_items(&quiet(), &[s.p("a")], &s.p("b"), &with(Conflict::Replace)).unwrap()));
}

#[test]
fn moving_a_folder() {
    let s = start();
    there_and_back(&s, || drop(move_items(&quiet(), &[s.p("a")], &s.p("b"), &Options::default()).unwrap()));
}

#[test]
fn moving_to_the_trash() {
    let s = start();
    there_and_back(&s, || drop(delete(&quiet(), &[s.p("a"), s.p("b/keep.txt")], false, &Options::default()).unwrap()));
}

#[test]
fn one_name() {
    let s = start();
    there_and_back(&s, || drop(rename(&s.p("a/one.txt"), "ONE.txt").unwrap()));
}

#[test]
fn new_folders() {
    let s = start();
    there_and_back(&s, || drop(make_dir(&s.p("b"), "x/y/z").unwrap()));
}

#[test]
fn new_file() {
    let s = start();
    there_and_back(&s, || drop(make_file(&s.p("b"), "new.txt").unwrap()));
}

#[test]
fn many_names_at_once_even_swapped() {
    let s = start();
    for n in ["1", "2", "3"] {
        put(s.t.path(), &format!("c/{n}"), format!("content {n}"));
    }
    // 1 → 2, 2 → 3, 3 → 4: only possible through temporary names.
    let rule: tools::RenameRule = serde_json::from_value(serde_json::json!({ "name": "[C]", "ext": "", "start": 2 })).unwrap();
    let paths: Vec<_> = ["1", "2", "3"].iter().map(|n| s.p(&format!("c/{n}"))).collect();
    there_and_back(&s, || {
        tools::batch_rename(&paths, &rule).unwrap();
        assert_eq!(get(s.p("c/4")), "content 3");
        assert_eq!(history::preview(last().id).unwrap(), ["Back where it was: 3 items"]);
    });
}

#[test]
fn synchronising_is_one_operation() {
    let s = start();
    put(s.t.path(), "l/new.txt", "new");
    put(s.t.path(), "l/both.txt", "left version");
    put(s.t.path(), "r/both.txt", "right");
    put(s.t.path(), "r/extra/x.txt", "extra");
    let (l, r) = (s.p("l"), s.p("r"));
    let pairs = compare::compare_dirs(&quiet(), &l, &r, &serde_json::from_str("{}").unwrap()).unwrap();
    let steps: Vec<_> = pairs.into_iter().map(|pair| compare::Step { change: compare::propose(pair.state, compare::Direction::MirrorRight), pair }).collect();
    there_and_back(&s, || {
        compare::synchronise(&quiet(), &l, &r, &steps, false).unwrap();
        assert_eq!(tree(&l), tree(&r));
    });
}

#[test]
fn what_changed_since_stays() {
    let s = start();
    copy(&quiet(), &[s.p("a")], &s.p("b"), &Options::default()).unwrap();
    put(s.t.path(), "b/a/one.txt", "edited afterwards");
    put(s.t.path(), "b/a/sub/mine.txt", "added afterwards");
    let r = undo();
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
    assert_eq!(tree(&s.p("b")), ["a/", "a/one.txt = edited afterwards", "a/sub/", "a/sub/mine.txt = added afterwards", "keep.txt = keep"]);
    assert!(history::next(false).is_some(), "it can be tried again");
}

#[test]
fn never_overwrites() {
    let s = start();
    move_items(&quiet(), &[s.p("a/one.txt")], &s.p("b"), &Options::default()).unwrap();
    put(s.t.path(), "a/one.txt", "a new file with the old name");
    let before = s.tree();
    let r = undo();
    assert_eq!((r.done, r.errors.len()), (0, 1));
    assert_eq!(s.tree(), before);
    // Once the reason is gone it works.
    fs::rename(s.p("a/one.txt"), s.p("a/other.txt")).unwrap();
    assert!(undo().errors.is_empty());
    assert_eq!(get(s.p("a/one.txt")), "one");
}

#[test]
fn without_the_old_version_the_new_one_stays() {
    for clear in [true, false] {
        let s = start();
        history::configure(s.dir.path(), clear).unwrap();
        put(s.t.path(), "b/one.txt", "old");
        copy(&quiet(), &[s.p("a/one.txt")], &s.p("b"), &with(Conflict::Replace)).unwrap();
        if clear {
            // As when the limit is reached
            fs::rename(s.dir.path().join("kept"), s.dir.path().join("elsewhere")).unwrap();
            s.edit(last().id, "cleared", true.into());
        }
        let r = undo();
        assert_eq!(r.errors.len(), 1);
        assert_eq!(get(s.p("b/one.txt")), "one");
    }
}

#[test]
fn a_cancelled_copy_can_be_taken_back() {
    let s = start();
    put(s.t.path(), "b/one.txt", "in the way");
    let before = s.tree();
    let (ctl, _) = answering(|_| (Action::Cancel, false));
    assert!(copy(&ctl, &[s.p("a/sub"), s.p("a/one.txt")], &s.p("b"), &Options::default()).is_err());
    assert_ne!(s.tree(), before);
    assert_eq!(last().result, "Cancelled");
    undo();
    assert_eq!(s.tree(), before);
}

#[test]
fn an_undo_that_was_stopped_can_go_on() {
    let s = start();
    put(s.t.path(), "b/one.txt", "old one");
    put(s.t.path(), "b/two.txt", "old two");
    let before = s.tree();
    copy(&quiet(), &[s.p("a/one.txt"), s.p("a/sub/two.txt")], &s.p("b"), &with(Conflict::Replace)).unwrap();
    // As if the program had stopped after bringing back the first file.
    fs::rename(s.dir.path().join(format!("kept/{}/2", last().id)), s.p("b/two.txt")).unwrap();
    let r = undo();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(s.tree(), before);
}

#[test]
fn after_a_crash_it_says_so_and_can_be_undone() {
    let s = start();
    let before = s.tree();
    copy(&quiet(), &[s.p("a")], &s.p("b"), &Options::default()).unwrap();
    // As the files look when the program disappears while it works.
    let id = last().id;
    s.edit(id, "end", serde_json::Value::Null);
    fs::write(s.file(id, "steps"), get(s.file(id, "steps")) + "{\"s\":\"wrote\",\"pa").unwrap();
    assert_eq!(last().result, "Interrupted");
    assert!(undo().errors.is_empty());
    assert_eq!(s.tree(), before);
}

#[test]
fn what_cannot_be_undone_says_so() {
    let s = start();
    delete(&quiet(), &[s.p("a")], true, &Options::default()).unwrap();
    history::note("Create Archive", history::End::Done, 0, vec![]);
    assert!(history::next(false).is_none());
    let l = history::list();
    assert_eq!(l.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Create Archive", "Delete “a”"]);
    assert!(history::undo(&quiet(), l[1].id).is_err() && history::undo(&quiet(), 5).is_err());
    copy(&quiet(), &[s.p("b/keep.txt")], s.t.path(), &Options { private: true, ..Options::default() }).unwrap();
    assert_eq!(history::list().len(), 2, "private work is not recorded");
}

#[test]
fn clearing_forgets_but_leaves_the_files() {
    let s = start();
    put(s.t.path(), "b/one.txt", "old");
    copy(&quiet(), &[s.p("a/one.txt")], &s.p("b"), &with(Conflict::Replace)).unwrap();
    let (id, after) = (last().id, s.tree());
    assert!(s.dir.path().join(format!("kept/{id}/1")).exists());
    history::clear();
    assert!(history::list().is_empty());
    assert!(!s.dir.path().join(format!("kept/{id}")).exists() && !s.file(id, "steps").exists());
    assert_eq!(s.tree(), after);
}

#[test]
fn old_entries_go() {
    let s = start();
    rename(&s.p("a/one.txt"), "new.txt").unwrap();
    let id = last().id;
    let old = id - (history::KEEP_DAYS + 1) * 86_400_000;
    s.edit(id, "id", old.into());
    for k in ["json", "steps"] {
        fs::rename(s.file(id, k), s.file(old, k)).unwrap();
    }
    assert_eq!(history::list().len(), 1);
    history::configure(s.dir.path(), true).unwrap();
    assert!(history::list().is_empty() && !s.file(old, "steps").exists());
}

#[test]
fn archives_and_parts() {
    let s = start();
    put(s.t.path(), "b/a/one.txt", "mine, not from the archive");
    let zip = s.p("a.zip");
    let pack = |overwrite: bool| -> archive::Create { serde_json::from_value(serde_json::json!({ "sources": [s.p("a")], "output": zip, "format": "zip", "overwrite": overwrite })).unwrap() };
    there_and_back(&s, || archive::create(&quiet(), &pack(false)).unwrap());
    archive::create(&quiet(), &pack(false)).unwrap();
    let first = fs::read(&zip).unwrap();
    put(s.t.path(), "a/more.txt", "more");
    archive::create(&quiet(), &pack(true)).unwrap();
    assert_ne!(fs::read(&zip).unwrap(), first);
    undo();
    assert_eq!(fs::read(&zip).unwrap(), first);
    history::clear();
    // Into a folder that has some of it already, and into a new one.
    let x = |dest: &str| -> archive::Extract { serde_json::from_value(serde_json::json!({ "archive": zip, "items": [], "base": "", "dest": s.p(dest) })).unwrap() };
    there_and_back(&s, || drop(archive::extract(&quiet(), &x("b"), &with(Conflict::Replace)).unwrap()));
    history::clear();
    there_and_back(&s, || drop(archive::extract(&quiet(), &x("new/folder"), &Options::default()).unwrap()));
    history::clear();
    there_and_back(&s, || drop(tools::split(&quiet(), &s.p("a/one.txt"), &s.p("b"), 2).unwrap()));
    history::clear();
    there_and_back(&s, || drop(make_link(&s.p("b"), "link", &s.p("a")).unwrap()));
}

#[test]
fn other_work_is_only_mentioned() {
    let s = start();
    let ctl = quiet();
    copy(&ctl, &[s.p("a")], &s.p("b"), &Options::default()).unwrap();
    history::finish(&ctl, "Copy", None, None);
    assert_eq!(history::list().len(), 1);
    history::finish(&quiet(), "Test archive", None, None);
    history::finish(&quiet(), "Test archive", Some(&Error::new(Kind::WrongPassword, "x")), None);
    let l = history::list();
    assert_eq!((l.len(), l[0].title.as_str(), l[0].can_undo), (2, "Test archive", false));
}

/// `BIFOLD_OTHER_DRIVE` names a folder on another drive, for example a disk image; without it there is nothing to test.
#[test]
fn to_another_drive_and_back() {
    let Some(other) = std::env::var_os("BIFOLD_OTHER_DRIVE") else { return };
    let far = tempfile::tempdir_in(other).unwrap();
    let both = |s: &Set| [s.tree(), tree(far.path())];
    for moving in [false, true] {
        let s = start();
        put(far.path(), "a/one.txt", "old one, longer");
        put(far.path(), "a/own.txt", "own");
        let before = both(&s);
        if moving {
            move_items(&quiet(), &[s.p("a")], far.path(), &with(Conflict::Replace)).unwrap();
        } else {
            copy(&quiet(), &[s.p("a")], far.path(), &with(Conflict::Replace)).unwrap();
        }
        let after = both(&s);
        assert_ne!(before, after);
        assert_eq!(get(far.path().join("a/one.txt")), "one");
        let r = undo();
        // A drive that the pretended Trash cannot take from keeps the copies.
        if moving {
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert_eq!(both(&s), before);
            assert!(redo().errors.is_empty());
            assert_eq!(both(&s), after);
            assert!(undo().errors.is_empty());
        } else {
            assert!(!r.errors.is_empty());
            assert_eq!(get(s.p("a/one.txt")), "one");
        }
        history::clear();
        let _ = fs::remove_dir_all(far.path().join("a"));
    }
}
