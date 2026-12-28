//! Finding, fetching and refusing new versions. `update/update.txt` was made with
//! `scripts/sign-release.swift` and a key that was thrown away.
mod common;
use bifold_core::update::{self, Source, Way};
use common::*;

const KEY: &str = "RWSotgOau2PN0aUqZa09Zd0IQe50hyikMP9ZcCIJs0z0KTB1y3oEe7LV";
const LIST: &str = include_str!("update/update.txt");

/// A folder laid out like the releases on GitHub.
struct Site(TempDir);
impl Site {
    fn new(list: &str) -> Site {
        let s = Site(tmp());
        fs::create_dir_all(s.0.path().join("latest/download")).unwrap();
        fs::create_dir_all(s.0.path().join("download/v9.8.7")).unwrap();
        fs::write(s.0.path().join("latest/download/update.txt"), list).unwrap();
        s
    }
    fn source(&self) -> Source {
        let p = self.0.path().display().to_string().replace('\\', "/");
        Source { base: format!("file://{}{p}", if p.starts_with('/') { "" } else { "/" }), key: KEY.into() }
    }
    fn file(&self, u: &update::Update) -> PathBuf {
        self.0.path().join("download/v9.8.7").join(name(u))
    }
}
fn name(u: &update::Update) -> String {
    serde_json::to_value(u).unwrap()["file"].as_str().unwrap().into()
}
fn content(u: &update::Update) -> String {
    format!("a stand-in for {}\n", name(u).strip_prefix("Bifold-9.8.7-").unwrap())
}
/// Where a copy that can replace itself would be.
fn installed(d: &TempDir) -> PathBuf {
    if cfg!(target_os = "macos") {
        let b = d.path().join("Bifold.app/Contents/MacOS");
        fs::create_dir_all(&b).unwrap();
        b.join("Bifold")
    } else if cfg!(windows) {
        fs::write(d.path().join("portable.txt"), "").unwrap();
        d.path().join("Bifold.exe")
    } else {
        Path::new(&std::env::var_os("HOME").unwrap()).join(".local/bin/bifold")
    }
}
fn found(s: &Site, d: &TempDir) -> update::Update {
    update::check(&JobCtl::silent(), &s.source(), "0.6.0", &installed(d)).unwrap().unwrap()
}

#[test]
fn finds_only_newer_versions() {
    let (s, d) = (Site::new(LIST), tmp());
    let u = found(&s, &d);
    assert_eq!(u.version, "9.8.7");
    assert_eq!(u.size as usize, content(&u).len());
    for now in ["9.8.7", "9.8.8", "10.0.0"] {
        assert!(update::check(&JobCtl::silent(), &s.source(), now, &installed(&d)).unwrap().is_none(), "{now}");
    }
}
/// Versions have had four parts since 0.7.0.1.
#[test]
fn versions_with_four_parts() {
    let (s, d) = (tmp(), tmp());
    let (first, there) = (s.path().join("latest/download"), s.path().join("download/v9.8.7.1"));
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&there).unwrap();
    fs::write(first.join("update.txt"), include_str!("update/four.txt")).unwrap();
    let p = s.path().display().to_string().replace('\\', "/");
    let from = Source { base: format!("file://{}{p}", if p.starts_with('/') { "" } else { "/" }), key: "RWT3iOS5QY1XxVTFW+J/wX9dOb7iRnqRSc2oMmsS/tefy2gnWFhcV6W2".into() };
    let look = |now: &str| update::check(&JobCtl::silent(), &from, now, &installed(&d)).unwrap();
    for now in ["9.8.7.1", "9.8.7.2", "9.8.7.10", "9.8.8.0", "9.8.8"] {
        assert!(look(now).is_none(), "{now}");
    }
    for now in ["0.7.0.1", "9.8.7", "9.8.7.0", "9.8.6.9"] {
        assert_eq!(look(now).expect(now).version, "9.8.7.1");
    }
    let u = look("0.7.0.1").unwrap();
    fs::write(there.join(name(&u)), format!("a stand-in for {}\n", name(&u).strip_prefix("Bifold-9.8.7.1-").unwrap())).unwrap();
    let got = update::fetch(&JobCtl::silent(), &from, &u, d.path()).unwrap();
    assert!(fs::read_to_string(&got).unwrap().starts_with("a stand-in for "));
}
#[test]
fn a_copy_from_elsewhere_is_told_but_not_replaced() {
    let (s, d) = (Site::new(LIST), tmp());
    let exe = d.path().join("bifold");
    let u = update::check(&JobCtl::silent(), &s.source(), "0.6.0", &exe).unwrap().unwrap();
    assert_eq!((u.way, u.version.as_str()), (Way::ByHand, "9.8.7"));
    assert_eq!(update::install(&JobCtl::silent(), &u, &exe, &exe).unwrap_err().kind, Kind::Unsafe);
}
#[test]
fn only_the_authors_signature_counts() {
    let d = tmp();
    let refused = |list: &str| {
        let s = Site::new(list);
        update::check(&JobCtl::silent(), &s.source(), "0.6.0", &installed(&d)).unwrap_err().kind
    };
    let line = |n: usize| LIST.lines().nth(n).unwrap();
    assert_eq!(refused(&LIST.replace("9.8.7\"", "9.8.9\"")), Kind::Unsafe, "another version");
    assert_eq!(refused(&LIST.replacen("\"size\" : ", "\"size\" : 1", 1)), Kind::Unsafe, "another size");
    assert_eq!(refused(&LIST.replace("trusted comment: Bifold 9.8.7", "trusted comment: Bifold 9.8.9")), Kind::Unsafe, "another comment");
    assert_eq!(refused(&LIST.replace(line(1), line(3))), Kind::Unsafe, "another signature");
    assert_eq!(refused(&format!("{LIST}\n")), Kind::Unsafe, "something added");
    assert_eq!(refused(LIST.split_once("\n{").unwrap().1), Kind::Unsafe, "no signature");
    for other in ["", "\n\n\n\n", "<!doctype html>\n<p>\nNot\nfound\n</p>\n"] {
        assert_eq!(refused(other), Kind::Unsafe, "{other:?}");
    }
    // Bifold's own key did not sign this one.
    let s = Site::new(LIST);
    let real = Source { base: s.source().base, ..Source::default() };
    assert_eq!(update::check(&JobCtl::silent(), &real, "0.6.0", &installed(&d)).unwrap_err().kind, Kind::Unsafe);
}
#[test]
fn a_flood_in_place_of_the_list_is_cut_off() {
    let (s, d) = (Site::new(&"x".repeat(5 << 20)), tmp());
    assert!(update::check(&JobCtl::silent(), &s.source(), "0.6.0", &installed(&d)).is_err());
}
#[test]
fn fetches_exactly_the_signed_file() {
    let (s, d, to) = (Site::new(LIST), tmp(), tmp());
    let (u, dir) = (found(&s, &d), to.path().join("updates"));
    let fetch = || update::fetch(&JobCtl::silent(), &s.source(), &u, &dir);
    let empty = || fs::read_dir(&dir).map_or(0, |r| r.count()) == 0;
    assert_eq!(fetch().unwrap_err().kind, Kind::Io, "nothing there");
    assert!(empty());
    let right = content(&u);
    for wrong in [right.replace("stand", "stood"), format!("{right}and more"), right[1..].into(), String::new()] {
        fs::write(s.file(&u), wrong).unwrap();
        assert!(matches!(fetch().unwrap_err().kind, Kind::Unsafe | Kind::Io));
        assert!(empty(), "nothing wrong is left");
    }
    fs::write(s.file(&u), &right).unwrap();
    let f = fetch().unwrap();
    assert_eq!(fs::read_to_string(&f).unwrap(), right);
    // Not fetched twice
    fs::remove_file(s.file(&u)).unwrap();
    assert_eq!(fetch().unwrap(), f);
    // Changed since: neither used nor kept
    fs::write(&f, right.replace("stand", "stood")).unwrap();
    assert_eq!(update::install(&JobCtl::silent(), &u, &f, &installed(&d)).unwrap_err().kind, Kind::Unsafe);
    assert!(fetch().is_err() && !f.exists());
}
#[test]
fn a_damaged_package_changes_nothing() {
    let (s, d, to) = (Site::new(LIST), tmp(), tmp());
    let (u, exe) = (found(&s, &d), installed(&d));
    if u.way == Way::Home {
        return;
    }
    fs::write(&exe, "the one in use").unwrap();
    fs::write(s.file(&u), content(&u)).unwrap();
    let f = update::fetch(&JobCtl::silent(), &s.source(), &u, to.path()).unwrap();
    // Signed, but not a package at all
    assert!(update::install(&JobCtl::silent(), &u, &f, &exe).is_err());
    assert_eq!(fs::read_to_string(&exe).unwrap(), "the one in use");
    assert!(fs::read_dir(d.path()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().to_lowercase().starts_with(".bifold")), "no leftovers");
}
#[test]
fn tidying_leaves_other_files() {
    let d = tmp();
    for n in ["Bifold-9.8.7-linux-arm64.deb", "download-abc", "mine.txt"] {
        fs::write(d.path().join(n), "x").unwrap();
    }
    update::tidy(d.path());
    let left: Vec<_> = fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["mine.txt"]);
}
