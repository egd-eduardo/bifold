//! Servers, tested against rclone's own servers on this computer.
//! Set `BIFOLD_RCLONE` to an rclone program; without it these tests are skipped.
mod common;
use common::*;
use bifold_core::listing::{DIR, Listing, Location};
use serde_json::{Map, Value, json};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

const NOTHING: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };
static R: OnceLock<Option<(PathBuf, TempDir)>> = OnceLock::new();
fn rclone_dir() -> &'static Path {
    R.get().unwrap().as_ref().unwrap().1.path()
}
fn rclone() -> Option<&'static PathBuf> {
    R.get_or_init(|| {
        let p = PathBuf::from(std::env::var_os("BIFOLD_RCLONE")?);
        let d = tmp();
        remote::configure(p.clone(), d.path().join("settings"), "a secret for these tests only".into()).unwrap();
        Some((p, d))
    })
    .as_ref()
    .map(|r| &r.0)
}
struct Srv(Child, u16);
impl Drop for Srv {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn serve(kind: &str, root: &Path, port: Option<u16>, extra: &[&str]) -> Srv {
    let port = port.unwrap_or_else(|| TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port());
    let c = Command::new(rclone().unwrap())
        .args(["serve", kind, "--config", NOTHING, "--addr", &format!("127.0.0.1:{port}")])
        .args(extra)
        .arg(root)
        // Where it keeps a key of its own
        .env(if cfg!(windows) { "LOCALAPPDATA" } else { "XDG_CACHE_HOME" }, rclone_dir().join("cache"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let s = Srv(c, port);
    for _ in 0..500 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return s;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("{kind} did not start");
}
fn params(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}
fn at(name: &str, rel: &str) -> PathBuf {
    PathBuf::from(format!("remote://{name}/{rel}"))
}
fn names(p: &Path) -> Vec<String> {
    let mut v: Vec<_> = remote::list(p).unwrap().into_iter().map(|e| if e.is(DIR) { e.name + "/" } else { e.name }).collect();
    v.sort();
    v
}
fn kinds(r: &Report) -> Vec<Kind> {
    r.errors.iter().map(|e| e.kind).collect()
}
fn cfg(c: Conflict) -> Options {
    with(c)
}

/// The same things on every kind of server. `root` is what the server shows.
fn everything(name: &str, root: &Path) {
    let q = JobCtl::silent();
    let here = tmp();
    let src = here.path().join("src");
    put(&src, "a.txt", "alpha");
    put(&src, "sub/deep/ünï côdé.txt", "beta");
    put(&src, "sub/.hidden", "h");
    put(&src, "big", vec![b'x'; 3_000_000]);
    let want = tree(&src);

    // Up, listed, measured and down again.
    let r = copy(&q, std::slice::from_ref(&src), &at(name, ""), &Options::default()).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(tree(&root.join("src")), want);
    assert_eq!(names(&at(name, "src")), ["a.txt", "big", "sub/"]);
    let l = Listing::open(Location { path: at(name, "src"), inner: None, found: None }, None).unwrap();
    assert_eq!(l.row(0).unwrap().0.name, "..");
    assert_eq!(measure(&q, &at(name, "src")).unwrap().1, 3_000_010);
    let back = here.path().join("back");
    fs::create_dir(&back).unwrap();
    let r = copy(&q, &[at(name, "src")], &back, &Options::default()).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(tree(&back.join("src")), want);

    // Conflicts, both ways. The same size and time must not pass for the same content.
    put(&src, "a.txt", "ALPHA");
    platform::set_mtime(&src.join("a.txt"), mtime_secs(&fs::metadata(root.join("src/a.txt")).unwrap())).unwrap();
    let one = [src.join("a.txt")];
    copy(&q, &one, &at(name, "src"), &cfg(Conflict::Skip)).unwrap();
    assert_eq!(get(root.join("src/a.txt")), "alpha");
    copy(&q, &one, &at(name, "src"), &cfg(Conflict::KeepBoth)).unwrap();
    copy(&q, &one, &at(name, "src"), &cfg(Conflict::KeepBoth)).unwrap();
    assert_eq!((get(root.join("src/a.txt")), get(root.join("src/a copy.txt")), get(root.join("src/a copy 2.txt"))), ("alpha".into(), "ALPHA".into(), "ALPHA".into()));
    copy(&q, &one, &at(name, "src"), &cfg(Conflict::Replace)).unwrap();
    assert_eq!(get(root.join("src/a.txt")), "ALPHA");
    let (ctl, asked) = answering(|_| (Action::Skip, true));
    let r = copy(&ctl, &[at(name, "src")], &back, &Options::default()).unwrap();
    assert_eq!((asked.lock().unwrap().len(), r.done, r.skipped), (1, 2, 4), "{r:?}");
    assert_eq!(get(back.join("src/a.txt")), "alpha");

    // New folder, new file, rename.
    make_dir(&at(name, ""), "new").unwrap();
    assert_eq!(make_dir(&at(name, ""), "new").unwrap_err().kind, Kind::AlreadyExists);
    make_file(&at(name, "new"), "empty.txt").unwrap();
    assert_eq!(get(root.join("new/empty.txt")), "");
    assert_eq!(rename(&at(name, "new/empty.txt"), "e.txt").unwrap(), at(name, "new/e.txt"));
    assert_eq!(rename(&at(name, "src"), "new").unwrap_err().kind, Kind::AlreadyExists);
    rename(&at(name, "src"), "moved").unwrap();
    assert!(!root.join("src").exists() && root.join("moved/sub/deep/ünï côdé.txt").exists());

    // Moves: within the server, down and up. A skipped file keeps its original.
    move_items(&q, &[at(name, "moved")], &at(name, "new"), &Options::default()).unwrap();
    assert_eq!(names(&at(name, "")), ["new/"]);
    let down = here.path().join("down");
    put(&down, "moved/a.txt", "mine");
    let r = move_items(&q, &[at(name, "new/moved")], &down, &cfg(Conflict::Skip)).unwrap();
    assert_eq!((r.skipped, r.errors.len()), (1, 0), "{r:?}");
    assert_eq!((get(down.join("moved/a.txt")), get(root.join("new/moved/a.txt"))), ("mine".into(), "ALPHA".into()));
    assert!(!root.join("new/moved/big").exists() && down.join("moved/big").exists());
    let want = tree(&down);
    let r = move_items(&q, std::slice::from_ref(&down), &at(name, ""), &Options::default()).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(!down.exists());
    assert_eq!(tree(&root.join("down")), want);

    // Deleting only ever happens when it was called permanent.
    assert_eq!(delete(&q, &[at(name, "down")], false, &Options::default()).unwrap_err().kind, Kind::Invalid);
    assert_eq!(delete(&q, &[at(name, "")], true, &Options::default()).unwrap_err().kind, Kind::Unsafe);
    let r = delete(&q, &[at(name, "down"), at(name, "new/e.txt")], true, &Options::default()).unwrap();
    assert_eq!((r.done, r.errors.len()), (2, 0), "{r:?}");
    assert!(!root.join("down").exists() && !root.join("new/e.txt").exists() && root.join("new/moved/a.txt").exists());
    assert_eq!(remote::list(&at(name, "missing/x")).err().map(|e| e.kind).unwrap_or(Kind::NotFound), Kind::NotFound);
}

fn sftp(name: &str, port: u16, pass: &str) -> Result<PathBuf> {
    let k = remote::host_key("127.0.0.1", port)?;
    assert!(k.fingerprint.starts_with("SHA256:"));
    let p = json!({ "host": "127.0.0.1", "port": port.to_string(), "user": "tester", "pass": pass, "host_keys": k.key, "host_key_algorithms": k.algorithms });
    remote::connect(&JobCtl::silent(), name, "sftp", params(p), "")
}

#[test]
fn sftp_server() {
    if rclone().is_none() {
        return eprintln!("skipped: BIFOLD_RCLONE is not set");
    }
    let root = tmp();
    let s = serve("sftp", root.path(), None, &["--user", "tester", "--pass", "test only"]);
    let e = sftp("Wrong", s.1, "not it").unwrap_err();
    assert_eq!(e.kind, Kind::PermissionDenied, "{e}");
    assert!(!remote::connections().unwrap().iter().any(|c| c.name == "Wrong"));
    assert_eq!(sftp("My server", s.1, "test only").unwrap(), PathBuf::from("remote://My server"));
    assert_eq!(sftp("my SERVER", s.1, "test only").unwrap_err().kind, Kind::AlreadyExists);
    everything("My server", root.path());

    // Nothing in the settings can be read without the secret.
    let conf = get(rclone_dir().join("settings/connections.conf"));
    assert!(conf.contains("RCLONE_ENCRYPT") && !conf.contains("tester") && !conf.contains("127.0.0.1"), "{conf}");

    // Another machine in its place is refused, and gets no password.
    let port = s.1;
    drop(s);
    let key = root.path().join("other");
    assert!(Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key).status().unwrap().success());
    let _s = serve("sftp", root.path(), Some(port), &["--user", "tester", "--pass", "test only", "--key", key.to_str().unwrap()]);
    remote::stop();
    let e = remote::list(&at("My server", "")).unwrap_err();
    assert_eq!(e.kind, Kind::Unsafe, "{e}");
    remote::disconnect("My server").unwrap();
    assert_eq!(remote::list(&at("My server", "")).unwrap_err().kind, Kind::NotFound);
}

#[test]
fn webdav_server() {
    if rclone().is_none() {
        return;
    }
    let root = tmp();
    let s = serve("webdav", root.path(), None, &["--user", "tester", "--pass", "test only"]);
    remote::connect(&JobCtl::silent(), "Dav", "webdav", params(json!({ "url": format!("http://127.0.0.1:{}", s.1), "vendor": "other", "user": "tester", "pass": "test only" })), "").unwrap();
    everything("Dav", root.path());
}

#[test]
fn ftp_server() {
    if rclone().is_none() {
        return;
    }
    let root = tmp();
    let s = serve("ftp", root.path(), None, &["--user", "tester", "--pass", "test only", "--vfs-cache-mode", "writes", "--vfs-write-back", "0s"]);
    remote::connect(&JobCtl::silent(), "Ftp", "ftp", params(json!({ "host": "127.0.0.1", "port": s.1.to_string(), "user": "tester", "pass": "test only" })), "").unwrap();
    everything("Ftp", root.path());
}

#[test]
fn s3_storage() {
    if rclone().is_none() {
        return;
    }
    let root = tmp();
    fs::create_dir(root.path().join("bucket")).unwrap();
    let s = serve("s3", root.path(), None, &["--auth-key", "tester,test-only", "--vfs-cache-mode", "writes", "--vfs-write-back", "0s"]);
    let p = || params(json!({ "provider": "Rclone", "endpoint": format!("http://127.0.0.1:{}", s.1), "access_key_id": "tester", "secret_access_key": "test-only", "directory_markers": "true" }));
    remote::connect(&JobCtl::silent(), "Store", "s3", p(), "").unwrap();
    assert_eq!(names(&at("Store", "")), ["bucket/"]);
    assert_eq!(delete(&JobCtl::silent(), &[at("Store", "bucket")], true, &Options::default()).unwrap_err().kind, Kind::Unsafe);
    remote::connect(&JobCtl::silent(), "Bucket", "s3", p(), "bucket").unwrap();
    everything("Bucket", &root.path().join("bucket"));
}

/// rclone's server shows a wide colon in a name on Windows as a real one, so
/// names that Windows cannot have can be tested there.
#[cfg(windows)]
#[test]
fn names_that_windows_cannot_have() {
    if rclone().is_none() {
        return;
    }
    let (root, here) = (tmp(), tmp());
    let q = JobCtl::silent();
    put(root.path(), "a：b.txt", "colon");
    put(root.path(), "x＼y/what？.txt", "inside");
    put(root.path(), "x/y/keep.txt", "another folder");
    // A device of Windows is no name for a file.
    put(root.path(), "x/set/ok.txt", "fine");
    fs::write(format!(r"\\?\{}\aux", root.path().join(r"x\set").display()), "device").unwrap();
    let s = serve("webdav", root.path(), None, &[]);
    remote::connect(&q, "Odd", "webdav", params(json!({ "url": format!("http://127.0.0.1:{}", s.1), "vendor": "other" })), "").unwrap();
    let odd = |s: &str| s.chars().map(|c| if ":\\?".contains(c) { char::from_u32(0xF000 + c as u32).unwrap() } else { c }).collect::<String>();
    assert_eq!(names(&at("Odd", "")), ["a", "x"].map(|n| if n == "a" { odd("a:b.txt") } else { "x/".into() }).into_iter().chain([odd("x\\y") + "/"]).collect::<Vec<_>>());
    // Paths as Windows itself puts them together
    let top = at("Odd", "");
    let all = [top.join(odd("a:b.txt")), top.join(odd("x\\y"))];
    let r = copy(&q, &all, here.path(), &Options::default()).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(get(here.path().join(odd("a:b.txt"))), "colon");
    assert_eq!(get(here.path().join(odd("x\\y")).join(odd("what?.txt"))), "inside");
    // The same names on the way back, and a wide colon of one's own stays what it is.
    make_dir(&top, r"back\again").unwrap();
    put(here.path(), "第１章：はじめ.txt", "wide");
    let r = copy(&q, &[here.path().join(odd("a:b.txt")), here.path().join(odd("x\\y")), here.path().join("第１章：はじめ.txt")], &at("Odd", "back/again"), &Options::default()).unwrap();
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let back = root.path().join("back/again");
    assert_eq!((get(back.join("a：b.txt")), get(back.join("x＼y/what？.txt"))), ("colon".into(), "inside".into()));
    let down = here.path().join("down");
    fs::create_dir(&down).unwrap();
    copy(&q, &[at("Odd", "back/again/第１章：はじめ.txt")], &down, &Options::default()).unwrap();
    assert_eq!(get(down.join("第１章：はじめ.txt")), "wide");
    // Neither renaming nor deleting reaches the folder that the name would lead to.
    assert_eq!(rename(&top.join(odd("x\\y")), "z").unwrap_err().kind, Kind::Invalid);
    assert_eq!(rename(&top.join(odd("a:b.txt")), "plain.txt").unwrap(), at("Odd", "plain.txt"));
    let r = delete(&q, &[top.join(odd("x\\y"))], true, &Options::default()).unwrap();
    assert_eq!((r.done, r.errors.len()), (1, 0), "{r:?}");
    assert!(!root.path().join("x＼y").exists() && root.path().join("x/y/keep.txt").exists());
    let r = copy(&q, &[at("Odd", "x/set")], here.path(), &Options::default()).unwrap();
    assert_eq!((r.done, kinds(&r)), (1, vec![Kind::Invalid]), "{r:?}");
    assert_eq!(get(here.path().join("set/ok.txt")), "fine");
}

/// OpenSSH's own server program, which unlike the others shows links.
#[cfg(unix)]
#[test]
fn links_are_never_followed_by_changes() {
    if rclone().is_none() {
        return;
    }
    use std::os::unix::fs::{PermissionsExt, symlink};
    let t = tmp();
    let ssh = put(t.path(), "ssh", "#!/bin/sh\nfor s in /usr/libexec/sftp-server /usr/lib/openssh/sftp-server /usr/libexec/openssh/sftp-server; do [ -x $s ] && exec $s; done\n");
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    let root = t.path().join("root");
    let keep = put(&t.path().join("outside"), "precious.txt", "keep me");
    let file = put(&root, "folder/file.txt", "f");
    symlink(keep.parent().unwrap(), root.join("folder/way out")).unwrap();
    symlink(keep.parent().unwrap(), root.join("way out")).unwrap();
    remote::connect(&JobCtl::silent(), "Linked", "sftp", params(json!({ "ssh": ssh.to_str().unwrap(), "shell_type": "none" })), root.to_str().unwrap()).unwrap();
    assert_eq!(names(&at("Linked", "way out")), ["precious.txt"]);
    let q = JobCtl::silent();
    for p in ["folder", "way out"] {
        let r = delete(&q, &[at("Linked", p)], true, &Options { skip_errors: true, ..Options::default() }).unwrap();
        assert_eq!((r.done, kinds(&r)), (0, vec![Kind::Unsupported]), "{p}");
    }
    assert!(file.exists() && keep.exists());
    let down = t.path().join("down");
    fs::create_dir(&down).unwrap();
    let r = move_items(&q, &[at("Linked", "folder"), at("Linked", "way out")], &down, &Options::default()).unwrap();
    assert_eq!(kinds(&r), [Kind::Unsupported, Kind::Unsupported], "{r:?}");
    assert_eq!(get(down.join("folder/file.txt")), "f");
    assert!(keep.exists() && root.join("folder/way out").is_symlink() && !down.join("folder/way out").exists());
}

#[test]
fn cancelling_leaves_nothing_behind() {
    if rclone().is_none() {
        return;
    }
    let (root, here) = (tmp(), tmp());
    put(root.path(), "big", vec![1; 40 << 20]);
    let s = serve("webdav", root.path(), None, &["--bwlimit", "8M"]);
    remote::connect(&JobCtl::silent(), "Slow", "webdav", params(json!({ "url": format!("http://127.0.0.1:{}", s.1), "vendor": "other" })), "").unwrap();
    let seen = Arc::new(Mutex::new(0));
    let ctl = Arc::new_cyclic(|w: &std::sync::Weak<JobCtl>| {
        let (w, seen) = (w.clone(), seen.clone());
        JobCtl::new(move |e| {
            if let Event::Progress(p) = e
                && p.bytes_done > 0
            {
                *seen.lock().unwrap() = p.bytes_done;
                w.upgrade().unwrap().cancel();
            }
        })
    });
    assert!(move_items(&ctl, &[at("Slow", "big")], here.path(), &Options::default()).unwrap_err().is_cancelled());
    assert!(*seen.lock().unwrap() < 40 << 20);
    assert_eq!(fs::read_dir(here.path()).unwrap().count(), 0);
    assert!(root.path().join("big").exists());
}

/// No answer may get lost, also when many are asked for at once.
#[test]
fn many_requests() {
    if rclone().is_none() {
        return;
    }
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| (0..400).for_each(|_| _ = remote::connections().unwrap()));
        }
    });
}

#[cfg(windows)]
#[test]
fn stopping_ends_rclone() {
    if rclone().is_none() {
        return;
    }
    // Starting again after each stop shows that nothing holds on to the settings.
    for _ in 0..3 {
        remote::connections().unwrap();
        remote::stop();
    }
}

#[test]
fn bad_names_and_addresses_are_refused() {
    if rclone().is_none() {
        return;
    }
    for n in ["", "a:b", "a/b", "-x", "a,b", " a"] {
        assert_eq!(remote::connect(&JobCtl::silent(), n, "sftp", Map::new(), "").unwrap_err().kind, Kind::Invalid, "{n}");
    }
    for h in ["", "-oProxyCommand=x", "a b", "a,b"] {
        assert_eq!(remote::host_key(h, 22).unwrap_err().kind, Kind::Invalid, "{h}");
    }
}

#[test]
fn googles_file_for_a_client_id() {
    let d = tempfile::tempdir().unwrap();
    let read = |s: &str| {
        let p = d.path().join("client_secret_1.json");
        std::fs::write(&p, s).unwrap();
        remote::google_client(&p)
    };
    let c = read(r#"{"installed":{"client_id":"12-ab.apps.googleusercontent.com","project_id":"x","auth_uri":"https://evil.example/","token_uri":"https://evil.example/","client_secret":"only-a-test","redirect_uris":["http://localhost"]}}"#).unwrap();
    assert_eq!((c.client_id.as_str(), c.client_secret.as_str()), ("12-ab.apps.googleusercontent.com", "only-a-test"));
    assert!(!serde_json::to_string(&c).unwrap().contains("evil"));
    for s in [r#"{"web":{"client_id":"12-ab.apps.googleusercontent.com","client_secret":"x"}}"#, r#"{"type":"service_account","private_key":"x"}"#] {
        assert!(read(s).unwrap_err().to_string().contains("Desktop app"));
    }
    let long = format!("{{\"installed\":\"{}\"}}", "x".repeat(70_000));
    for s in ["", "no json", "[]", "{}", long.as_str(), r#"{"installed":{"client_id":"12-ab.apps.googleusercontent.com"}}"#, r#"{"installed":{"client_id":"evil.example","client_secret":"x"}}"#, r#"{"installed":{"client_id":"a b.apps.googleusercontent.com","client_secret":"x"}}"#, r#"{"installed":{"client_id":"12.apps.googleusercontent.com","client_secret":"a\nb"}}"#] {
        assert!(read(s).unwrap_err().to_string().contains("client_secret"), "{s:.60}");
    }
    assert!(remote::google_client(d.path()).is_err());
    assert!(remote::google_client(&d.path().join("absent.json")).is_err());
}

/// Opens a real browser at Dropbox, so it only runs when asked for by name.
#[test]
#[ignore]
fn a_sign_in_can_be_cancelled() {
    if rclone().is_none() {
        return;
    }
    let waits = || TcpStream::connect(("127.0.0.1", 53682)).is_ok();
    // The second time shows that nothing is left of the first.
    for _ in 0..2 {
        assert!(!waits());
        let ctl = JobCtl::silent();
        std::thread::scope(|s| {
            let r = s.spawn(|| remote::connect(&ctl, "Box", "dropbox", Map::new(), ""));
            assert!((0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(100));
                waits()
            }), "nothing waits for the browser");
            // Time to look at it
            std::thread::sleep(Duration::from_secs(6));
            ctl.cancel();
            assert!(r.join().unwrap().unwrap_err().is_cancelled());
        });
        assert!((0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            !waits()
        }), "rclone still waits");
        assert!(remote::connections().unwrap().iter().all(|c| c.name != "Box"));
    }
}
