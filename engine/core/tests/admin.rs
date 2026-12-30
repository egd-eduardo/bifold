//! Steps the system refused, done by the helper. Here it has no more rights
//! than we do, so the reason for the refusal is taken away in between.
//! Everything happens inside a temporary folder.
#![cfg(unix)]
mod common;
use admin::{Refused, Task};
use common::*;
use std::os::unix::fs::PermissionsExt;

fn mode(p: &Path, m: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
}
fn one(source: &Path, target: PathBuf, copied: bool, moving: bool) -> Task {
    Task::Transfer { items: vec![Refused { source: source.into(), target, copied }], moving, options: Options::default() }
}

/// One test, because the helper belongs to the whole program.
#[test]
fn refused_steps_are_collected_and_done_by_the_helper() {
    if platform::is_admin() {
        return; // nothing is refused then
    }
    let me = std::env::current_exe().unwrap();
    let helper = me.ancestors().map(|d| d.join("examples/admin_helper")).find(|p| p.is_file()).expect("cargo test builds it");
    // SAFETY: no other thread of this program uses the environment.
    unsafe { std::env::set_var("BIFOLD_ADMIN_TEST", &helper) };

    let t = tmp();
    let (a, b) = (put(t.path(), "a/one.txt", "1"), put(t.path(), "a/two/deep.txt", "2"));
    let shut = t.path().join("shut");
    fs::create_dir(&shut).unwrap();
    mode(&shut, 0o555);

    // One question at the end instead of one for each file
    let (ctl, asked) = answering(|_| (Action::Skip, false));
    let r = copy(&ctl, &[a.clone(), t.path().join("a/two")], &shut, &Options::default()).unwrap();
    assert!(asked.lock().unwrap().is_empty());
    assert!(r.errors.len() == 2 && r.errors.iter().all(|e| e.admin && e.kind == Kind::PermissionDenied), "{r:?}");
    assert!(matches!(&r.admin[..], [Task::Transfer { items, moving: false, .. }] if items.len() == 2), "{r:?}");
    assert!(!admin::active(), "nothing starts by itself");

    // Still refused: said like any other error
    let (ctl, asked) = answering(|_| (Action::Skip, true));
    let again = admin::run_all(&ctl, &r.admin).unwrap();
    assert_eq!((again.done, again.errors.len(), again.admin.len()), (0, 2, 0), "{again:?}");
    assert_eq!(asked.lock().unwrap()[0].kind, "error");
    assert!(admin::active());

    mode(&shut, 0o755);
    let progress = Arc::new(Mutex::new(0));
    let seen = progress.clone();
    let ctl = JobCtl::new(move |e| {
        if let Event::Progress(p) = e {
            *seen.lock().unwrap() = p.items_done
        }
    });
    // The front ends send the tasks on as JSON.
    let tasks: Vec<Task> = serde_json::from_str(&serde_json::to_string(&r.admin).unwrap()).unwrap();
    assert_eq!(admin::run_all(&ctl, &tasks).unwrap().errors.len(), 0);
    assert_eq!((get(shut.join("one.txt")), get(shut.join("two/deep.txt"))), ("1".into(), "2".into()));
    assert!(*progress.lock().unwrap() > 0, "progress comes through");

    // Questions go to the person and answers back.
    fs::write(&a, "newer").unwrap();
    let (ctl, asked) = answering(|q| (if q.kind == "conflict" { Action::KeepBoth } else { Action::Cancel }, false));
    admin::run_all(&ctl, &[one(&a, shut.join("one.txt"), false, false)]).unwrap();
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!((get(shut.join("one.txt")), get(shut.join("one copy.txt"))), ("1".into(), "newer".into()));
    let (ctl, _) = answering(|_| (Action::Cancel, false));
    let e = admin::run_all(&ctl, &[one(&b, shut.join("one.txt"), false, true)]).unwrap_err();
    assert!(e.is_cancelled() && b.exists());

    // The end of a move: only an original like its copy goes.
    let (x, y) = (put(t.path(), "m/x", "same"), put(t.path(), "m/y", "changed"));
    let (cx, cy) = (put(t.path(), "n/x", "same"), put(t.path(), "n/y", "before"));
    let (ctl, _) = answering(|_| (Action::Skip, false));
    let r = admin::run_all(&ctl, &[one(&x, cx, true, true), one(&y, cy, true, true)]).unwrap();
    assert!(!x.exists() && y.exists() && r.errors.len() == 1, "{r:?}");

    // Deleting
    mode(&shut, 0o555);
    let r = delete(&JobCtl::silent(), &[shut.join("one.txt")], true, &Options::default()).unwrap();
    assert!(matches!(&r.admin[..], [Task::Delete { paths }] if paths.len() == 1));
    assert!(make_dir(&shut, "new").unwrap_err().admin);
    assert!(make_file(&shut, "f").unwrap_err().admin && rename(&shut.join("one.txt"), "z").unwrap_err().admin);
    mode(&shut, 0o755);
    let quiet = JobCtl::silent();
    admin::run_all(&quiet, &r.admin).unwrap();
    assert!(!shut.join("one.txt").exists());
    let made = admin::run(&quiet, &Task::MakeDir { parent: shut.clone(), name: "new/er".into() }).unwrap();
    assert_eq!(made, shut.join("new/er").to_str().unwrap());
    admin::run(&quiet, &Task::MakeFile { parent: shut.clone(), name: "f".into() }).unwrap();
    admin::run(&quiet, &Task::Rename { path: shut.join("f"), name: "g".into() }).unwrap();
    let change = AttrChange { mode: Some(0o600), ..AttrChange::default() };
    admin::run(&quiet, &Task::SetAttributes { path: shut.join("g"), change }).unwrap();
    assert_eq!(fs::metadata(shut.join("g")).unwrap().permissions().mode() & 0o777, 0o600);
    let names: Vec<_> = admin::list(&shut).unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"g".to_string()) && names.contains(&"two".to_string()), "{names:?}");

    // The rules for deleting hold here too: this path is refused before the
    // helper hears of it.
    let odd = shut.join("two").join("..").join("g");
    assert_eq!(admin::run(&quiet, &Task::Delete { paths: vec![odd] }).unwrap_err().kind, Kind::Invalid);
    assert!(shut.join("g").exists());

    // A file that runs with its owner's rights loses that, and a folder keeps its look.
    let strong = put(t.path(), "tools/strong", "#!/bin/sh");
    mode(&strong, 0o4755);
    mode(strong.parent().unwrap(), 0o750);
    let one = |source: &Path, target: PathBuf| Task::Transfer { items: vec![admin::Refused { source: source.into(), target, copied: false }], moving: false, options: Options::default() };
    admin::run(&quiet, &one(strong.parent().unwrap(), shut.join("tools"))).unwrap();
    let modes = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o7777;
    assert_eq!((modes(shut.join("tools/strong")), modes(shut.join("tools"))), (0o755, 0o750));

    // The folder is replaced by a link after the person agreed: nothing gets out.
    let (real, trap) = (t.path().join("real"), t.path().join("trap"));
    let away = t.path().join("away");
    fs::create_dir(&real).unwrap();
    fs::create_dir(&trap).unwrap();
    let big = put(t.path(), "big", "content");
    let swapped = std::cell::Cell::new(false);
    let r = admin::run_with(&quiet, &one(&big, real.join("big")), || {
        fs::rename(&real, &away).unwrap();
        std::os::unix::fs::symlink(&trap, &real).unwrap();
        swapped.set(true);
    });
    let left = fs::read_dir(&trap).unwrap().count();
    assert!(swapped.get() && left == 0 && r.as_ref().map_or(true, |v| v["done"] == 0), "{left} {r:?}");

    // What no rights can mend needs no administrator.
    assert!(!copy(&quiet, &[t.path().join("none")], &shut, &Options::default()).unwrap().errors[0].admin);

    assert!(admin::leave() && !admin::active());

    // While the system still asks for the password, there are no rights yet.
    let slow = put(t.path(), "slow.sh", &format!("#!/bin/sh\nsleep 0.6\nexec '{}' \"$@\"\n", helper.display()));
    mode(&slow, 0o755);
    // SAFETY: no other thread of this program uses the environment.
    unsafe { std::env::set_var("BIFOLD_ADMIN_TEST", &slow) };
    std::thread::scope(|s| {
        let asking = s.spawn(|| admin::enter(&JobCtl::silent()));
        std::thread::sleep(std::time::Duration::from_millis(250));
        assert!(!admin::active(), "nobody has agreed yet");
        asking.join().unwrap().unwrap();
        assert!(admin::active());
    });
    assert!(admin::leave() && !admin::active());
}
