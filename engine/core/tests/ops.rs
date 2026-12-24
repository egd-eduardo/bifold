//! Every file these tests touch lives in a temporary folder of their own.
//! Protection of real system folders is tested through the guard alone, never
//! by asking the engine to delete one.
mod common;
use common::*;

#[test]
fn copies_a_tree_with_contents_times_and_links() {
    let t = tmp();
    let src = t.path().join("src");
    put(&src, "a.txt", "alpha");
    put(&src, "sub/deep/b.txt", "beta");
    fs::create_dir(src.join("empty")).unwrap();
    platform::set_mtime(&src.join("a.txt"), 1_000_000_000).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("a.txt", src.join("link")).unwrap();
    let dst = t.path().join("dst");
    fs::create_dir(&dst).unwrap();
    let r = copy(&JobCtl::silent(), std::slice::from_ref(&src), &dst, &Options::default()).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(tree(&src), tree(&dst.join("src")));
    let time = |p: PathBuf| mtime_secs(&fs::metadata(p).unwrap());
    assert_eq!(time(dst.join("src/a.txt")), 1_000_000_000);
}

#[test]
fn conflict_policies() {
    for (policy, want_target, want_extra) in [
        (Conflict::Replace, "new", None),
        (Conflict::Skip, "old", None),
        (Conflict::KeepBoth, "old", Some("new")),
        (Conflict::Ask, "old", None), // nobody to ask, so skip
    ] {
        let t = tmp();
        let s = put(t.path(), "s/f.txt", "new");
        put(t.path(), "d/f.txt", "old");
        copy(&JobCtl::silent(), &[s], &t.path().join("d"), &with(policy)).unwrap();
        assert_eq!(get(t.path().join("d/f.txt")), want_target, "{policy:?}");
        assert_eq!(fs::read_to_string(t.path().join("d/f copy.txt")).ok().as_deref(), want_extra, "{policy:?}");
    }
}

#[test]
fn replace_older_compares_times() {
    let t = tmp();
    let (a, b) = (put(t.path(), "s/a", "new"), put(t.path(), "s/b", "stale"));
    let (x, y) = (put(t.path(), "d/a", "old"), put(t.path(), "d/b", "fresh"));
    for (p, s) in [(&a, 2000), (&x, 1000), (&b, 1000), (&y, 2000)] {
        platform::set_mtime(p, s).unwrap();
    }
    copy(&JobCtl::silent(), &[a, b], &t.path().join("d"), &with(Conflict::ReplaceOlder)).unwrap();
    assert_eq!((get(x), get(y)), ("new".into(), "fresh".into()));
}

#[test]
fn answers_can_apply_to_all() {
    let t = tmp();
    for n in ["a", "b", "c"] {
        put(t.path(), &format!("s/{n}"), "new");
        put(t.path(), &format!("d/s/{n}"), "old");
    }
    let (ctl, asked) = answering(|_| (Action::Replace, true));
    copy(&ctl, &[t.path().join("s")], &t.path().join("d"), &Options::default()).unwrap();
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(get(t.path().join("d/s/c")), "new");
}

#[test]
fn a_file_never_replaces_a_folder() {
    let t = tmp();
    let s = put(t.path(), "s/x", "file");
    put(t.path(), "d/x/precious", "keep");
    let (ctl, asked) = answering(|_| (Action::Replace, false));
    copy(&ctl, std::slice::from_ref(&s), &t.path().join("d"), &with(Conflict::Replace)).unwrap();
    assert!(!asked.lock().unwrap()[0].can_replace);
    assert_eq!(get(t.path().join("d/x/precious")), "keep");
    move_items(&JobCtl::silent(), std::slice::from_ref(&s), &t.path().join("d"), &with(Conflict::Replace)).unwrap();
    assert_eq!(get(t.path().join("d/x/precious")), "keep");
    assert!(s.exists());
}

#[test]
fn copying_into_the_same_folder_duplicates() {
    let t = tmp();
    let f = put(t.path(), "f.tar.gz", "x");
    put(t.path(), "d/in", "y");
    copy(&JobCtl::silent(), &[f, t.path().join("d")], t.path(), &with(Conflict::Replace)).unwrap();
    assert_eq!(get(t.path().join("f copy.tar.gz")), "x");
    assert_eq!(get(t.path().join("d copy/in")), "y");
}

#[test]
fn a_folder_cannot_go_inside_itself() {
    let t = tmp();
    put(t.path(), "a/b/f", "x");
    let before = tree(t.path());
    for moving in [false, true] {
        let pairs = [(t.path().join("a"), t.path().join("a/b/a"))];
        let (ctl, asked) = answering(|_| (Action::Skip, false));
        let r = transfer_to(&ctl, &pairs, &Options::default(), moving).unwrap();
        assert_eq!(r.errors.len(), 1);
        assert_eq!(asked.lock().unwrap()[0].kind, "error");
        assert_eq!(tree(t.path()), before);
    }
}

#[test]
fn move_merges_folders_and_keeps_what_was_skipped() {
    let t = tmp();
    put(t.path(), "s/m/only-src", "1");
    put(t.path(), "s/m/both", "src");
    put(t.path(), "d/m/both", "dst");
    put(t.path(), "d/m/only-dst", "2");
    move_items(&JobCtl::silent(), &[t.path().join("s/m")], &t.path().join("d"), &with(Conflict::Skip)).unwrap();
    assert_eq!(tree(&t.path().join("s")), ["m/", "m/both = src"]);
    assert_eq!(tree(&t.path().join("d")), ["m/", "m/both = dst", "m/only-dst = 2", "m/only-src = 1"]);
    move_items(&JobCtl::silent(), &[t.path().join("s/m")], &t.path().join("d"), &with(Conflict::Replace)).unwrap();
    assert!(tree(&t.path().join("s")).is_empty());
    assert_eq!(get(t.path().join("d/m/both")), "src");
}

#[test]
fn moving_onto_itself_changes_nothing() {
    let t = tmp();
    let f = put(t.path(), "f", "x");
    move_items(&JobCtl::silent(), std::slice::from_ref(&f), t.path(), &with(Conflict::Replace)).unwrap();
    assert_eq!(get(f), "x");
}

#[test]
fn cancelling_leaves_no_partial_files() {
    let t = tmp();
    for i in 0..50 {
        put(t.path(), &format!("s/{i:02}"), vec![b'x'; 10_000]);
    }
    fs::create_dir(t.path().join("d")).unwrap();
    let ctl = Arc::new_cyclic(|w: &std::sync::Weak<JobCtl>| {
        let w = w.clone();
        JobCtl::new(move |e| {
            if matches!(&e, Event::Progress(p) if p.phase == "Copying") {
                w.upgrade().unwrap().cancel();
            }
        })
    });
    let e = copy(&ctl, &[t.path().join("s")], &t.path().join("d"), &Options::default()).unwrap_err();
    assert!(e.is_cancelled());
    for f in tree(&t.path().join("d")) {
        assert!(!f.contains(".bifold"), "{f}");
        assert!(f.ends_with('/') || f.len() > 10_000, "partial: {f}");
    }
    assert_eq!(fs::read_dir(t.path().join("s")).unwrap().count(), 50);
}

#[test]
fn pause_blocks_and_resume_continues() {
    let ctl = Arc::new(JobCtl::silent());
    ctl.pause();
    let c = ctl.clone();
    let h = std::thread::spawn(move || c.checkpoint());
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!h.is_finished());
    ctl.resume();
    h.join().unwrap().unwrap();
}

#[test]
fn delete_does_not_follow_links() {
    let t = tmp();
    let keep = put(t.path(), "outside/keep", "x");
    put(t.path(), "del/f", "y");
    #[cfg(unix)]
    std::os::unix::fs::symlink(t.path().join("outside"), t.path().join("del/link")).unwrap();
    delete(&JobCtl::silent(), &[t.path().join("del")], true, &Options::default()).unwrap();
    assert!(!t.path().join("del").exists());
    assert_eq!(get(keep), "x");
}

#[test]
fn the_guard_protects_essential_folders() {
    let home = std::env::home_dir().unwrap();
    let mut list = vec![PathBuf::from("/"), home.clone(), home.parent().unwrap().into()];
    if cfg!(target_os = "macos") {
        list.extend(["/Applications", "/System/Library", "/Volumes/Any"].map(PathBuf::from));
    }
    list.extend([PathBuf::from("relative"), home.join("x/../..")]);
    for p in list {
        let e = guard_destructive(&p).expect_err(&p.to_string_lossy());
        assert!(matches!(e.kind, Kind::Unsafe | Kind::Invalid), "{} {e:?}", p.display());
    }
    assert!(guard_destructive(&home.join("Documents/some file")).is_ok());
}

#[test]
fn rename_rules() {
    let t = tmp();
    let a = put(t.path(), "a", "1");
    put(t.path(), "b", "2");
    assert_eq!(rename(&a, "b").unwrap_err().kind, Kind::AlreadyExists);
    assert_eq!(get(t.path().join("b")), "2");
    for bad in ["", ".", "..", "x/y", "x\0y"] {
        assert!(rename(&a, bad).is_err(), "{bad:?}");
    }
    rename(&a, "A").unwrap();
    assert_eq!(tree(t.path()), ["A = 1", "b = 2"]);
}

#[test]
fn create_never_overwrites() {
    let t = tmp();
    make_dir(t.path(), "x/y").unwrap();
    assert!(t.path().join("x/y").is_dir());
    assert!(make_dir(t.path(), "x").is_err());
    assert!(make_dir(t.path(), "../z").is_err());
    let f = put(t.path(), "f", "keep");
    assert!(make_file(t.path(), "f").is_err());
    assert_eq!(get(f), "keep");
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn unreadable_items_are_reported_and_the_rest_copied() {
        let t = tmp();
        put(t.path(), "s/a", "1");
        put(t.path(), "s/locked/f", "2");
        put(t.path(), "s/z", "3");
        let locked = t.path().join("s/locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o0)).unwrap();
        fs::create_dir(t.path().join("d")).unwrap();
        let r = copy(&JobCtl::silent(), &[t.path().join("s")], &t.path().join("d"), &Options::default());
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        let r = r.unwrap();
        assert_eq!(r.errors.len(), 1);
        assert_eq!(r.errors[0].kind, Kind::PermissionDenied);
        assert_eq!((get(t.path().join("d/s/a")), get(t.path().join("d/s/z"))), ("1".into(), "3".into()));
    }
    #[test]
    fn read_only_destination_fails_cleanly() {
        let t = tmp();
        let f = put(t.path(), "f", "x");
        let d = t.path().join("ro");
        fs::create_dir(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o555)).unwrap();
        let r = move_items(&JobCtl::silent(), std::slice::from_ref(&f), &d, &Options::default()).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(r.errors[0].kind, Kind::PermissionDenied);
        assert_eq!(get(f), "x");
    }
    #[test]
    fn copy_does_not_merge_through_a_link() {
        let t = tmp();
        put(t.path(), "s/x/f", "evil");
        fs::create_dir_all(t.path().join("outside")).unwrap();
        fs::create_dir_all(t.path().join("d")).unwrap();
        std::os::unix::fs::symlink(t.path().join("outside"), t.path().join("d/x")).unwrap();
        copy(&JobCtl::silent(), &[t.path().join("s/x")], &t.path().join("d"), &with(Conflict::Replace)).unwrap();
        assert!(tree(&t.path().join("outside")).is_empty());
    }
    #[test]
    fn permissions_survive_and_attributes_can_change() {
        let t = tmp();
        let f = put(t.path(), "s/run.sh", "x");
        fs::set_permissions(&f, fs::Permissions::from_mode(0o750)).unwrap();
        fs::create_dir(t.path().join("d")).unwrap();
        copy(&JobCtl::silent(), &[f], &t.path().join("d"), &Options::default()).unwrap();
        let c = t.path().join("d/run.sh");
        assert_eq!(fs::metadata(&c).unwrap().permissions().mode() & 0o777, 0o750);
        set_attributes(&c, &AttrChange { mode: Some(0o600), mtime: Some(12345), hidden: None }).unwrap();
        let m = fs::metadata(&c).unwrap();
        assert_eq!((m.permissions().mode() & 0o777, mtime_secs(&m)), (0o600, 12345));
    }
}

/// Needs a second, small volume; `scripts/test-volumes.sh` provides one.
#[test]
fn across_volumes() {
    let Some(v) = std::env::var_os("BIFOLD_TEST_VOLUME") else {
        eprintln!("skipped: BIFOLD_TEST_VOLUME is not set");
        return;
    };
    let t = tmp();
    let vol = tempfile::tempdir_in(v).unwrap();
    let src = t.path().join("s");
    for i in 0..300 {
        put(&src, &format!("d{}/f{i}", i % 3), format!("data {i}"));
    }
    put(&src, "big", vec![b'z'; 3_500_000]);
    let want = tree(&src);
    copy(&JobCtl::silent(), std::slice::from_ref(&src), vol.path(), &Options { verify: true, ..Options::default() }).unwrap();
    assert_eq!(tree(&vol.path().join("s")), want);
    // Everything exists now, so skipping must keep every source.
    move_items(&JobCtl::silent(), std::slice::from_ref(&src), vol.path(), &with(Conflict::Skip)).unwrap();
    assert_eq!(tree(&src), want);
    move_items(&JobCtl::silent(), std::slice::from_ref(&src), vol.path(), &with(Conflict::Replace)).unwrap();
    assert!(!src.exists());
    assert_eq!(tree(&vol.path().join("s")), want);
    let back = t.path().join("back");
    fs::create_dir(&back).unwrap();
    move_items(&JobCtl::silent(), &[vol.path().join("s")], &back, &Options::default()).unwrap();
    assert!(!vol.path().join("s").exists());
    assert_eq!(tree(&back.join("s")), want);
    // Running out of space must report the error and keep the original.
    let huge = t.path().join("huge");
    fs::write(&huge, vec![7; 120 << 20]).unwrap();
    let (ctl, asked) = answering(|q| (if q.kind == "space" { Action::Cancel } else { Action::Skip }, false));
    assert!(copy(&ctl, std::slice::from_ref(&huge), vol.path(), &Options::default()).unwrap_err().is_cancelled());
    let asked = asked.lock().unwrap();
    assert!(asked.len() == 1 && asked[0].source_size >= 120 << 20 && asked[0].target_size < 120 << 20, "{asked:?}");
    let r = move_items(&JobCtl::silent(), std::slice::from_ref(&huge), vol.path(), &Options::default()).unwrap();
    assert_eq!(r.errors[0].kind, Kind::NoSpace, "{:?}", r.errors);
    assert!(huge.exists());
    assert_eq!(tree(vol.path()).iter().filter(|p| p.contains("huge") || p.contains(".bifold")).count(), 0);
    // A disk image larger than the volume fits if most of it is empty.
    if platform::keeps_gaps(vol.path()) {
        let disk = gappy(t.path());
        move_items(&JobCtl::silent(), std::slice::from_ref(&disk), vol.path(), &Options { verify: true, ..Options::default() }).unwrap();
        assert!(!disk.exists());
        check_gappy(&vol.path().join("disk"));
    }
}

/// 400 MB long, with data in the middle and at odd offsets, and an empty end.
fn gappy(dir: &Path) -> PathBuf {
    use std::io::{Seek, SeekFrom, Write};
    let p = dir.join("disk");
    let mut f = fs::File::create(&p).unwrap();
    for at in [0, (50 << 20) + 123, 200 << 20] {
        f.seek(SeekFrom::Start(at)).unwrap();
        f.write_all(&vec![b'd'; 2_500_001]).unwrap();
    }
    f.set_len(400 << 20).unwrap();
    f.sync_all().unwrap();
    p
}
fn check_gappy(p: &Path) {
    let (m, data) = (fs::metadata(p).unwrap(), fs::read(p).unwrap());
    assert_eq!(data.len(), 400 << 20);
    for at in [0, (50 << 20) + 123, 200 << 20] {
        assert!(data[at..at + 2_500_001].iter().all(|b| *b == b'd'), "{at}");
    }
    assert_eq!(data.iter().filter(|b| **b != 0).count(), 3 * 2_500_001);
    assert!(platform::space_used(&m) < 20 << 20, "{}", platform::space_used(&m));
}
