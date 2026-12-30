mod common;
use common::*;
use compare::*;
use criteria::{Criteria, Mode};
use listing::*;
use search::Query;
use tools::*;

fn open(p: &Path) -> Listing {
    Listing::open(Location { path: p.into(), inner: None, found: None }, None).unwrap()
}
fn rows(l: &Listing) -> Vec<String> {
    (0..l.len()).map(|i| l.row(i).unwrap().0.name.clone()).collect()
}
fn pat(p: &str) -> Criteria {
    Criteria { pattern: p.into(), ..Criteria::default() }
}

#[test]
fn listing_sorts_naturally_with_folders_first() {
    let t = tmp();
    for f in ["img10.png", "img2.png", "IMG1.png", "zdir/x", ".hidden", "b.txt"] {
        put(t.path(), f, f);
    }
    let mut l = open(t.path());
    assert_eq!(rows(&l), ["..", "zdir", "b.txt", "IMG1.png", "img2.png", "img10.png"]);
    l.set_sort(SortKey::Name, true).unwrap();
    assert_eq!(rows(&l), ["..", "zdir", "img10.png", "img2.png", "IMG1.png", "b.txt"]);
    l.set_sort(SortKey::Ext, false).unwrap();
    assert_eq!(rows(&l)[2], "IMG1.png");
    l.set_filter(Criteria::default(), true).unwrap();
    assert!(rows(&l).contains(&".hidden".to_string()));
    l.set_filter(pat("*.png"), false).unwrap();
    assert_eq!(rows(&l), ["..", "zdir", "IMG1.png", "img2.png", "img10.png"]);
}

#[test]
fn selection_survives_reload_but_not_hiding() {
    let t = tmp();
    for f in ["a.txt", "b.txt", "c.md"] {
        put(t.path(), f, "123");
    }
    let mut l = open(t.path());
    l.select_matching(&pat("*.txt"), true).unwrap();
    assert_eq!(l.selected_names(), ["a.txt", "b.txt"]);
    put(t.path(), "0new", "");
    l.reload(None).unwrap();
    assert_eq!(l.selected_names(), ["a.txt", "b.txt"]);
    l.set_filter(pat("b*"), false).unwrap();
    l.set_filter(Criteria::default(), false).unwrap();
    assert_eq!(l.selected_names(), ["b.txt"]);
    l.invert();
    assert_eq!(l.selected_names(), ["0new", "a.txt", "c.md"]);
    l.select_all(true);
    assert!(!l.selected_names().contains(&".."));
    assert_eq!(l.stats().selected_bytes, 9);
}

#[test]
fn criteria() {
    let m = |c: &Criteria, name: &str, size: u64, mtime: i64| {
        c.matcher().unwrap().matches(&criteria::Subject { name, size, mtime, ..Default::default() })
    };
    assert!(m(&pat("*.JPG;*.png"), "x.jpg", 0, 0));
    assert!(!m(&pat("*.jpg|draft*"), "Draft1.jpg", 0, 0));
    assert!(m(&pat("*.*"), "Makefile", 0, 0));
    assert!(m(&pat("|*.tmp"), "a", 0, 0));
    let re = Criteria { pattern: r"^\d+$".into(), mode: Mode::Regex, ..Criteria::default() };
    assert!(m(&re, "123", 0, 0) && !m(&re, "a1", 0, 0));
    assert!(Criteria { pattern: "(".into(), mode: Mode::Regex, ..Criteria::default() }.matcher().is_err());
    let c = Criteria {
        min_size: Some(10), max_size: Some(20), after: Some(100), before: Some(200),
        extensions: "txt, .md".into(), ..Criteria::default()
    };
    assert!(m(&c, "a.MD", 15, 150));
    assert!(!m(&c, "a.md", 9, 150) && !m(&c, "a.md", 15, 99) && !m(&c, "a.c", 15, 150) && !m(&c, "md", 15, 150));
}

fn find(q: Query) -> (Vec<serde_json::Value>, search::Summary) {
    let hits = Arc::new(Mutex::new(vec![]));
    let h = hits.clone();
    let ctl = JobCtl::new(move |e| {
        if let Event::Items(v) = e {
            h.lock().unwrap().extend(v.as_array().unwrap().clone());
        }
    });
    let s = search::search(&ctl, &q).unwrap();
    let mut v = hits.lock().unwrap().clone();
    v.sort_by_key(|h| h["path"].as_str().unwrap().to_string());
    (v, s)
}
#[test]
fn search_by_name_and_content() {
    let t = tmp();
    put(t.path(), "a/one.rs", "fn main() {}\nlet needle = 1;\n");
    put(t.path(), "a/two.rs", "nothing");
    put(t.path(), ".git/three.rs", "needle");
    let wide: Vec<u8> = "x\nNeedle".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    put(t.path(), "u16.txt", [vec![0xff, 0xfe], wide].concat());
    // A match straddling the end of the first read window, on a known line.
    let mut big = "0123456789abcde\n".repeat(65_536 + 2048).into_bytes();
    big[(1 << 20) + (1 << 14) - 3..][..6].copy_from_slice(b"needle");
    put(t.path(), "big.log", big);
    let q = |c: Criteria, text: &str| Query { roots: vec![t.path().into()], criteria: c, text: text.into(), ..Query::default() };
    assert_eq!(find(q(pat("*.rs"), "")).0.len(), 2);
    assert_eq!(find(Query { include_hidden: true, ..q(pat("*.rs"), "") }).0.len(), 3);
    let (h, _) = find(q(Criteria::default(), "needle"));
    let got: Vec<_> = h.iter().map(|h| (h["path"].as_str().unwrap().rsplit(['/', '\\']).next().unwrap(), h["line"].as_u64().unwrap())).collect();
    assert_eq!(got, [("one.rs", 2), ("big.log", 66_560), ("u16.txt", 2)]);
    assert_eq!(h[0]["snippet"], "let needle = 1;");
    assert_eq!(find(Query { text_regex: true, ..q(Criteria::default(), r"need\w+ =") }).0.len(), 1);
    assert_eq!(find(Query { text_case_sensitive: true, ..q(pat("*.txt"), "needle") }).0.len(), 0);
    let (h, s) = find(Query { max_results: 1, ..q(pat("*"), "") });
    assert!(h.len() == 1 && s.truncated);
}
#[test]
fn search_inside_archives() {
    let t = tmp();
    let f = put(t.path(), "x/inner.doc", "1");
    let c = archive::Create { sources: vec![f], output: t.path().join("a.zip"), format: archive::Format::Zip, level: 1, password: None, overwrite: false };
    archive::create(&JobCtl::silent(), &c).unwrap();
    let (h, _) = find(Query { roots: vec![t.path().into()], criteria: pat("*.doc"), in_archives: true, ..Query::default() });
    assert_eq!(h.len(), 2);
    assert_eq!(h[0]["inner"], "inner.doc");
}

fn pair_dirs() -> (TempDir, PathBuf, PathBuf) {
    let t = tmp();
    let (l, r) = (t.path().join("l"), t.path().join("r"));
    for (root, f, data, time) in [
        (&l, "same", "s", 1000), (&r, "same", "s", 1001),
        (&l, "newer-l", "11", 5000), (&r, "newer-l", "0", 1000),
        (&l, "sub/newer-r", "0", 1000), (&r, "sub/newer-r", "11", 5000),
        (&l, "only-l/deep", "x", 1000), (&r, "only-r", "y", 1000),
        (&l, "sneaky", "aaa", 1000), (&r, "sneaky", "bbb", 1000),
    ] {
        platform::set_mtime(&put(root, f, data), time).unwrap();
    }
    (t, l, r)
}
fn plan(l: &Path, r: &Path, o: &CompareOptions, d: Direction) -> Vec<Step> {
    compare_dirs(&JobCtl::silent(), l, r, o).unwrap().into_iter().map(|pair| Step { change: propose(pair.state, d), pair }).collect()
}
#[test]
fn comparison_states() {
    let (_t, l, r) = pair_dirs();
    let got = |content| -> Vec<(String, State)> {
        let o = CompareOptions { content, ..Default::default() };
        compare_dirs(&JobCtl::silent(), &l, &r, &o).unwrap().into_iter().map(|p| (p.rel, p.state)).collect()
    };
    let want = |sneaky| vec![
        ("newer-l".to_string(), State::LeftNewer), ("only-l".into(), State::LeftOnly), ("only-r".into(), State::RightOnly),
        ("same".into(), State::Same), ("sneaky".into(), sneaky), ("sub/newer-r".into(), State::RightNewer),
    ];
    assert_eq!(got(false), want(State::Same));
    assert_eq!(got(true), want(State::Different));
}
#[test]
fn sync_both_ways_then_mirror() {
    let (_t, l, r) = pair_dirs();
    let o = CompareOptions::default();
    let rep = synchronise(&JobCtl::silent(), &l, &r, &plan(&l, &r, &o, Direction::Both), true).unwrap();
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    assert_eq!(get(r.join("newer-l")), "11");
    assert_eq!(get(l.join("sub/newer-r")), "11");
    assert_eq!(get(r.join("only-l/deep")), "x");
    assert!(plan(&l, &r, &o, Direction::Both).iter().all(|s| s.change == Change::None));
    fs::remove_file(l.join("only-r")).unwrap();
    let c = CompareOptions { content: true, ..o };
    synchronise(&JobCtl::silent(), &l, &r, &plan(&l, &r, &c, Direction::MirrorRight), true).unwrap();
    assert_eq!(tree(&l), tree(&r));
}
#[test]
fn sync_skips_what_changed_since_the_preview() {
    let (_t, l, r) = pair_dirs();
    let p = plan(&l, &r, &CompareOptions::default(), Direction::MirrorRight);
    fs::write(r.join("only-r"), "edited meanwhile").unwrap();
    let rep = synchronise(&JobCtl::silent(), &l, &r, &p, true).unwrap();
    assert_eq!(rep.errors.len(), 1);
    assert_eq!(get(r.join("only-r")), "edited meanwhile");
}

#[test]
fn checksums_match_known_values() {
    let t = tmp();
    let f = put(t.path(), "abc", "abc");
    let c = |a| checksum(&JobCtl::silent(), &f, a).unwrap();
    assert_eq!(c(Algorithm::Crc32), "352441c2");
    assert_eq!(c(Algorithm::Md5), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(c(Algorithm::Sha1), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(c(Algorithm::Sha256), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let l = put(t.path(), "l.md5", "900150983cd24fb0d6963f7d28e17f72 *abc\n00000000000000000000000000000000  abc\n900150983cd24fb0d6963f7d28e17f72  gone\n");
    let ok: Vec<_> = verify(&JobCtl::silent(), &l).unwrap().iter().map(|s| s.ok.unwrap()).collect();
    assert_eq!(ok, [true, false, false]);
    let sfv = put(t.path(), "l.sfv", "; comment\nabc 352441C2\n");
    assert_eq!(verify(&JobCtl::silent(), &sfv).unwrap()[0].ok, Some(true));
    // A list cannot make Bifold open anything outside its own folder.
    put(t.path(), "in/abc", "abc");
    let abs = f.display();
    let l = put(t.path(), "in/l.md5", format!("900150983cd24fb0d6963f7d28e17f72  ../abc\n900150983cd24fb0d6963f7d28e17f72  {abs}\n900150983cd24fb0d6963f7d28e17f72  ./abc\n"));
    let r = verify(&JobCtl::silent(), &l).unwrap();
    assert_eq!(r.iter().map(|s| s.ok.unwrap()).collect::<Vec<_>>(), [false, false, true]);
    assert!(r[0].sum.is_none() && r[1].sum.is_none());
}

#[test]
fn split_and_join() {
    let t = tmp();
    let data: Vec<u8> = (0..2_500_000u32).map(|i| (i % 251) as u8).collect();
    let f = put(t.path(), "m.bin", &data);
    let d = t.path().join("parts");
    fs::create_dir(&d).unwrap();
    let parts = split(&JobCtl::silent(), &f, &d, 1_000_000).unwrap();
    assert_eq!(parts.len(), 4);
    let j = join(&JobCtl::silent(), &parts[0], &d).unwrap();
    assert_eq!(fs::read(&j).unwrap(), data);
    assert!(join(&JobCtl::silent(), &parts[0], &d).is_err(), "must not overwrite");
    fs::remove_file(&j).unwrap();
    fs::remove_file(&parts[2]).unwrap();
    assert_eq!(join(&JobCtl::silent(), &parts[0], &d).unwrap_err().kind, Kind::Corrupt);
    assert!(!j.exists());
}

#[test]
fn duplicates_ignore_hard_links() {
    let t = tmp();
    let a = put(t.path(), "a", vec![7; 20_000]);
    put(t.path(), "x/b", vec![7; 20_000]);
    let mut c = vec![7; 20_000];
    c[19_999] = 8;
    put(t.path(), "c", c);
    if cfg!(unix) {
        fs::hard_link(&a, t.path().join("hard")).unwrap();
    }
    let d = duplicates(&JobCtl::silent(), &[t.path().into()], 1, false).unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].paths.len(), 2);
}

#[test]
fn batch_rename_patterns_and_swaps() {
    let t = tmp();
    let p: Vec<_> = ["b.txt", "a.txt"].iter().map(|n| put(t.path(), n, n)).collect();
    let r = |name: &str, f: fn(&mut RenameRule)| {
        let mut r = RenameRule { name: name.into(), ..RenameRule::default() };
        f(&mut r);
        r
    };
    let new = |rule: &RenameRule| preview_rename(&p, rule).unwrap().into_iter().map(|r| r.new).collect::<Vec<_>>();
    assert_eq!(new(&r("pic-[C]-[N]", |r| (r.start, r.digits) = (9, 3))), ["pic-009-b.txt", "pic-010-a.txt"]);
    assert_eq!(new(&r("[N1-1]x[Q]", |r| r.case = Case::Upper)), ["BX[Q].TXT", "AX[Q].TXT"]);
    let regex = |r: &mut RenameRule| (r.find, r.replace, r.regex) = (r"(\w)\.txt".into(), "$1$1.md".into(), true);
    assert_eq!(new(&r("[N]", regex)), ["bb.md", "aa.md"]);
    assert!(preview_rename(&p, &r("same", |_| {})).unwrap().iter().all(|r| r.error.is_some()));
    put(t.path(), "1", "one");
    put(t.path(), "2", "two");
    let q = [t.path().join("2"), t.path().join("1")];
    batch_rename(&q, &r("[C]", |_| {})).unwrap(); // 2→1 and 1→2 at once
    assert_eq!((get(&q[0]), get(&q[1])), ("one".into(), "two".into()));
    assert_eq!(batch_rename(&p[..1], &r("a", |_| {})).unwrap_err().kind, Kind::Invalid);
    assert_eq!(get(&p[1]), "a.txt");
}

#[test]
fn text_and_hex_views() {
    let t = tmp();
    let f = put(t.path(), "f", "héllo\nwörld\n".repeat(1000));
    let (mut off, mut all) = (0, String::new());
    loop {
        let p = view::text(&f, off, 101, None).unwrap();
        all += &p.text;
        off = p.next;
        if off == p.size {
            break;
        }
    }
    assert_eq!(all, get(&f));
    let long = put(t.path(), "long", "é".repeat(500));
    assert!(!view::text(&long, 0, 101, None).unwrap().text.contains('\u{fffd}'));
    let b = put(t.path(), "b", (0..=255u8).collect::<Vec<_>>());
    assert!(view::probe(&b).unwrap().binary && !view::probe(&f).unwrap().binary);
    let h = view::hex(&b, 0x45, 1).unwrap().text;
    assert_eq!(h, "0000000040  40 41 42 43 44 45 46 47  48 49 4A 4B 4C 4D 4E 4F  @ABCDEFGHIJKLMNO\n");
    let w = put(t.path(), "w", [0x63, 0x61, 0x66, 0xe9]);
    assert_eq!(view::text(&w, 0, 100, None).unwrap().text, "café");
}

#[test]
fn settings_recover_from_damage() {
    let t = tmp();
    let p = t.path().join("cfg/settings.json");
    let v = |n: i32| serde_json::json!({"bifold": 1, "n": n});
    store::save(&p, &v(1)).unwrap();
    store::save(&p, &v(2)).unwrap();
    assert_eq!(store::load(&p), v(2));
    fs::write(&p, "{ damaged").unwrap();
    assert_eq!(store::load(&p), v(1));
    store::save(&p, &v(3)).unwrap();
    assert_eq!(store::load(&p), v(3));
    fs::write(&p, "").unwrap();
    assert_eq!(store::load(&p), v(1), "a damaged file must not become the backup");
    assert!(store::import(&put(t.path(), "x.json", "{}")).is_err());
}

#[test]
fn usage_adds_up_what_the_disk_holds() {
    let t = tmp();
    let big = put(t.path(), "films/long/one.mov", vec![1; 3_000_000]);
    put(t.path(), "films/two.mov", vec![2; 1_000_000]);
    for i in 0..50 {
        put(t.path(), &format!("many/{i}.txt"), "x");
    }
    put(t.path(), "empty/none", "");
    #[cfg(unix)]
    {
        fs::hard_link(&big, t.path().join("films/again.mov")).unwrap();
        std::os::unix::fs::symlink(t.path(), t.path().join("films/loop")).unwrap();
    }
    let _ = big;
    let u = bifold_core::usage::usage(&JobCtl::silent(), t.path()).unwrap();
    assert_eq!((u.items[0].name.as_str(), u.items[0].dir), ("films", true));
    // The second name of a file takes no more room, and the link is not followed.
    assert!((4_000_000..4_300_000).contains(&u.items[0].size), "{}", u.items[0].size);
    fn check(u: &bifold_core::usage::Usage) {
        if u.dir {
            assert_eq!(u.size, u.rest_size + u.items.iter().map(|i| i.size).sum::<u64>(), "{}", u.name);
            assert!(u.items.is_sorted_by_key(|i| std::cmp::Reverse(i.size)));
            u.items.iter().for_each(check);
        }
    }
    check(&u);
    assert!(u.files >= 53, "{}", u.files);
    assert_eq!(u.unreadable, 0);
    let ctl = JobCtl::silent();
    ctl.cancel();
    assert!(bifold_core::usage::usage(&ctl, t.path()).unwrap_err().is_cancelled());
    assert!(bifold_core::usage::usage(&JobCtl::silent(), &t.path().join("films/two.mov")).is_err());
}
#[cfg(unix)]
#[test]
fn usage_reports_folders_it_cannot_read() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp();
    put(t.path(), "shut/in", vec![1; 100_000]);
    put(t.path(), "open", vec![1; 100_000]);
    fs::set_permissions(t.path().join("shut"), fs::Permissions::from_mode(0o0)).unwrap();
    let u = bifold_core::usage::usage(&JobCtl::silent(), t.path()).unwrap();
    fs::set_permissions(t.path().join("shut"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!((u.unreadable, u.items.len()), (1, 1));
}

#[test]
fn found_files_in_a_panel_are_the_files_themselves() {
    let t = tmp();
    let r = t.path();
    let all: Vec<PathBuf> = ["b/img10.png", "a/deep/img2.png", ".hidden/x.png", "top.txt", "folder/in.txt"].iter().map(|f| put(r, f, f)).collect();
    let mut hits = all[..4].to_vec();
    hits.extend([r.join("folder"), all[4].clone(), all[0].clone(), "/elsewhere/z".into(), r.to_path_buf()]);
    let at = found::keep(r, &hits).unwrap();
    let mut l = Listing::open(at.clone(), None).unwrap();
    let sep = |s: &str| s.replace('/', std::path::MAIN_SEPARATOR_STR);
    // Sorted by their own names; each once; hidden ones too, as they were searched for.
    assert_eq!(rows(&l), ["..", "folder", "a/deep/img2.png", "b/img10.png", "folder/in.txt", "top.txt", ".hidden/x.png"].map(sep));
    assert_eq!(l.find_prefix("img", 0), l.find(&sep("a/deep/img2.png")));
    assert_eq!(found::shown(&sep("a/deep/img2.png")), sep("img2.png  —  a/deep"));
    assert_eq!(found::shown("top.txt"), "top.txt");
    // A filter looks at the name, not at the folder.
    l.set_filter(pat("img*"), false).unwrap();
    assert_eq!(l.stats().files, 2);
    l.set_filter(Criteria::default(), false).unwrap();

    // Moving them all: what is in a folder goes with it, and the list empties.
    l.select_all(true);
    let paths: Vec<PathBuf> = l.selected_names().iter().map(|n| at.path.join(n)).collect();
    assert_eq!(paths.len(), 6);
    let dest = r.join("out");
    fs::create_dir(&dest).unwrap();
    let done = ops::move_items(&JobCtl::silent(), &paths, &dest, &ops::Options::default()).unwrap();
    assert!(done.errors.is_empty(), "{done:?}");
    assert_eq!(tree(&dest).iter().filter(|p| p.contains('=')).count(), 5);
    assert_eq!(get(dest.join("folder/in.txt")), "folder/in.txt");
    l.reload(None).unwrap();
    assert_eq!(rows(&l), [".."]);

    // Renamed ones stay in the list, also in a renamed folder.
    let (x, y) = (put(r, "n/x.txt", ""), put(r, "n/y.txt", ""));
    let mut l = Listing::open(found::keep(r, &[x.clone(), y]).unwrap(), None).unwrap();
    ops::rename(&x, "z.txt").unwrap();
    l.reload(None).unwrap();
    assert_eq!(rows(&l), ["..", "n/y.txt", "n/z.txt"].map(sep));
    ops::rename(&r.join("n"), "m").unwrap();
    l.reload(None).unwrap();
    assert_eq!(rows(&l), ["..", "m/y.txt", "m/z.txt"].map(sep));

    assert!(found::keep(r, &[]).is_err());
    // Only so many are kept; settings never remember one.
    (0..25).for_each(|_| _ = found::keep(r, &[r.join("m")]).unwrap());
    assert_eq!(Listing::open(at.clone(), None).err().unwrap().kind, Kind::NotFound);
    assert_eq!(at.lasting(), Location { path: r.into(), inner: None, found: None });
}

#[test]
fn a_drive_opens_where_the_other_panel_is() {
    use bifold_core::listing::beside;
    let r = |s: &str| if cfg!(windows) { PathBuf::from(s.replacen("/m/", "D:/", 1).replacen('/', "C:/", !s.starts_with("/m/") as usize).replace("C:/m", "D:/")) } else { PathBuf::from(s) };
    let l = |s: &str| Location { path: r(s), inner: None, found: None };
    let drives = [r("/"), r("/m")];
    let go = |d: &str, here: &Location, other: &Location| beside(&r(d), &drives, here, other);
    assert_eq!(go("/m", &l("/home"), &l("/m/films/old")), Some(r("/m/films/old")));
    // Already there, on another drive, or on a server: the drive itself
    assert_eq!(go("/m", &l("/m/films"), &l("/m/films")), None);
    assert_eq!(go("/", &l("/home"), &l("/m/films")), None);
    assert_eq!(go("/", &l("/home"), &Location { path: "remote://a/b".into(), inner: None, found: None }), None);
    let zip = Location { inner: Some("in".into()), ..l("/m/films/a.zip") };
    assert_eq!(go("/m", &l("/home"), &zip), Some(r("/m/films")));
}
#[test]
fn a_note_for_the_administrator_is_sealed() {
    use bifold_core::admin::{Task, leave_note, take_note};
    let t = tmp();
    let task = || [Task::MakeDir { parent: t.path().canonicalize().unwrap(), name: "new".into() }];
    let (p, sum) = leave_note(&task()).unwrap();
    assert!(matches!(&take_note(&p, &sum).unwrap()[..], [Task::MakeDir { name, .. }] if name == "new"));
    assert!(!p.exists(), "a note is read once");
    let (p, sum) = leave_note(&task()).unwrap();
    let s = fs::read_to_string(&p).unwrap();
    fs::write(&p, s.replace("new", "other")).unwrap();
    assert!(take_note(&p, &sum).is_err());
    fs::remove_file(p).unwrap();
}
