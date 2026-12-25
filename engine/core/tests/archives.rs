mod common;
use archive::{Create, Edit, Extract, Format};
use common::*;
use std::io::Write;

const ALL: [(Format, &str); 6] = [
    (Format::Zip, "zip"), (Format::SevenZ, "7z"), (Format::Tar, "tar"),
    (Format::TarGz, "tar.gz"), (Format::TarBz2, "tar.bz2"), (Format::TarXz, "tar.xz"),
];
fn sample(t: &Path) -> PathBuf {
    let s = t.join("src/proj");
    put(&s, "read me.txt", "hello");
    put(&s, "sub/ünï.txt", "text ".repeat(5000));
    put(&s, "empty", "");
    fs::create_dir(s.join("emptydir")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("sub/ünï.txt", s.join("link")).unwrap();
    platform::set_mtime(&s.join("read me.txt"), 1_500_000_000).unwrap();
    s
}
fn make(src: &[PathBuf], out: &Path, format: Format, password: Option<&str>) {
    let c = Create { sources: src.into(), output: out.into(), format, level: 6, password: password.map(Into::into), overwrite: false };
    archive::create(&JobCtl::silent(), &c).unwrap();
}
fn unpack(a: &Path, dest: &Path, password: Option<&str>) -> Result<Report> {
    let x = Extract { archive: a.into(), dest: dest.into(), password: password.map(Into::into), ..Extract::default() };
    archive::extract(&JobCtl::silent(), &x, &Options::default())
}
fn names(a: &Path, inner: &str, pw: Option<&str>) -> Vec<String> {
    archive::list_dir(a, inner, pw).unwrap().into_iter().map(|e| e.name).collect()
}
fn noise(n: u32) -> Vec<u8> {
    let mut x = 0x9e37_79b9u32;
    (0..n).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect()
}

#[test]
fn round_trip_browse_and_test_every_format() {
    let t = tmp();
    let s = sample(t.path());
    for (f, ext) in ALL {
        let a = t.path().join(format!("a.{ext}"));
        make(std::slice::from_ref(&s), &a, f, None);
        assert_eq!(names(&a, "", None), ["proj"], "{ext}");
        assert_eq!(names(&a, "proj/sub", None), ["ünï.txt"], "{ext}");
        assert_eq!(archive::test(&JobCtl::silent(), &a, None).unwrap(), 3, "{ext}");
        let out = t.path().join(format!("out-{ext}"));
        let r = unpack(&a, &out, None).unwrap();
        assert!(r.errors.is_empty(), "{ext} {:?}", r.errors);
        assert_eq!(tree(&out.join("proj")), tree(&s), "{ext}");
        assert_eq!(mtime_secs(&fs::metadata(out.join("proj/read me.txt")).unwrap()), 1_500_000_000, "{ext}");
    }
}

#[test]
fn single_file_compressors() {
    let t = tmp();
    let s = put(t.path(), "log.txt", "line\n".repeat(1000));
    for (f, ext) in [(Format::Gz, "gz"), (Format::Bz2, "bz2"), (Format::Xz, "xz")] {
        let a = t.path().join(format!("log.txt.{ext}"));
        make(std::slice::from_ref(&s), &a, f, None);
        let out = t.path().join(ext);
        unpack(&a, &out, None).unwrap();
        assert_eq!(get(out.join("log.txt")), get(&s));
    }
}

#[test]
fn partial_extraction_respects_base() {
    let t = tmp();
    let s = sample(t.path());
    for (f, ext) in ALL {
        let a = t.path().join(format!("a.{ext}"));
        make(std::slice::from_ref(&s), &a, f, None);
        let dest = t.path().join(format!("o-{ext}"));
        let x = Extract { archive: a, items: vec!["proj/sub".into()], base: "proj".into(), dest: dest.clone(), ..Extract::default() };
        archive::extract(&JobCtl::silent(), &x, &Options::default()).unwrap();
        assert_eq!(tree(&dest).len(), 2, "{ext}");
        assert!(dest.join("sub/ünï.txt").is_file(), "{ext}");
    }
}

#[test]
fn passwords() {
    let t = tmp();
    let s = put(t.path(), "secret.txt", "classified");
    for (f, ext) in [(Format::Zip, "zip"), (Format::SevenZ, "7z")] {
        let a = t.path().join(format!("p.{ext}"));
        make(std::slice::from_ref(&s), &a, f, Some("pä55"));
        assert!(!fs::read(&a).unwrap().windows(10).any(|w| w == b"classified"));
        let out = t.path().join(format!("o-{ext}"));
        assert_eq!(unpack(&a, &out, None).unwrap_err().kind, Kind::PasswordRequired, "{ext}");
        assert_eq!(unpack(&a, &out, Some("nope")).unwrap_err().kind, Kind::WrongPassword, "{ext}");
        assert!(tree(&out).is_empty());
        unpack(&a, &out, Some("pä55")).unwrap();
        assert_eq!(get(out.join("secret.txt")), "classified");
    }
}

#[test]
fn modify_every_format() {
    let t = tmp();
    let s = sample(t.path());
    let extra = put(t.path(), "extra.txt", "added");
    let ctl = JobCtl::silent();
    for (f, ext) in ALL {
        let a = t.path().join(format!("m.{ext}"));
        make(std::slice::from_ref(&s), &a, f, None);
        let edit = |e: Edit| archive::modify(&ctl, &a, &e, None, 6);
        edit(Edit::Add { sources: vec![extra.clone()], inner: "proj/sub".into() }).unwrap();
        assert_eq!(names(&a, "proj/sub", None), ["extra.txt", "ünï.txt"], "{ext}");
        // Adding again replaces instead of duplicating.
        edit(Edit::Add { sources: vec![extra.clone()], inner: "proj/sub".into() }).unwrap();
        edit(Edit::Rename { item: "proj/sub".into(), new_name: "renamed".into() }).unwrap();
        // The link goes too: its target has just moved.
        let gone = if cfg!(unix) { vec!["proj/read me.txt".into(), "proj/link".into()] } else { vec!["proj/read me.txt".into()] };
        edit(Edit::Remove { items: gone }).unwrap();
        assert!(edit(Edit::Remove { items: vec!["proj/nope".into()] }).is_err());
        assert!(edit(Edit::Rename { item: "proj/empty".into(), new_name: "renamed".into() }).is_err(), "{ext}");
        assert!(edit(Edit::Rename { item: "proj/empty".into(), new_name: "../x".into() }).is_err());
        let out = t.path().join(format!("mo-{ext}"));
        unpack(&a, &out, None).unwrap();
        let got: Vec<String> = tree(&out.join("proj")).iter().map(|l| l.split(" = ").next().unwrap().into()).collect();
        assert_eq!(got, ["empty", "emptydir/", "renamed/", "renamed/extra.txt", "renamed/ünï.txt"], "{ext}");
    }
    assert!(!tree(t.path()).iter().any(|p| p.contains(".bifold")));
}

#[test]
fn editing_an_encrypted_zip_keeps_entries_encrypted() {
    let t = tmp();
    let a = t.path().join("e.zip");
    make(&[put(t.path(), "one", "first")], &a, Format::Zip, Some("k"));
    let two = put(t.path(), "two", "second");
    archive::modify(&JobCtl::silent(), &a, &Edit::Add { sources: vec![two], inner: String::new() }, Some("k"), 6).unwrap();
    let out = t.path().join("o");
    assert_eq!(unpack(&a, &out, None).unwrap_err().kind, Kind::PasswordRequired);
    unpack(&a, &out, Some("k")).unwrap();
    assert_eq!(tree(&out), ["one = first", "two = second"]);
}

#[test]
fn split_volumes_open_from_the_first_part() {
    let t = tmp();
    let s = put(t.path(), "data", noise(200_000));
    for (f, ext) in [(Format::SevenZ, "7z"), (Format::Zip, "zip")] {
        let a = t.path().join(format!("v.{ext}"));
        make(std::slice::from_ref(&s), &a, f, None);
        let parts = tools::split(&JobCtl::silent(), &a, t.path(), 50_000).unwrap();
        assert!(parts.len() > 3);
        fs::remove_file(&a).unwrap();
        let out = t.path().join(format!("vo-{ext}"));
        unpack(&parts[0], &out, None).unwrap();
        assert_eq!(fs::read(out.join("data")).unwrap(), fs::read(&s).unwrap());
    }
}

/// Raw tar entry, because the `tar` crate refuses to write hostile names.
fn tar_entry(name: &str, kind: u8, link: &str, data: &[u8]) -> Vec<u8> {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..107].copy_from_slice(b"0004777");
    h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
    h[136..147].copy_from_slice(b"00000000001");
    h[156] = kind;
    h[157..157 + link.len()].copy_from_slice(link.as_bytes());
    h[257..263].copy_from_slice(b"ustar\0");
    h[148..156].fill(b' ');
    let sum: u32 = h.iter().map(|b| *b as u32).sum();
    h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
    let mut v = h.to_vec();
    v.extend(data);
    v.resize(v.len().div_ceil(512) * 512, 0);
    v
}

#[cfg(unix)]
#[test]
fn hostile_tar_stays_inside() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp();
    let victim = put(t.path(), "victim/file", "safe");
    // Short enough for a tar header's 100-byte link field.
    let a = [
        tar_entry("../escape", b'0', "", b"x"),
        tar_entry("ok/../../escape2", b'0', "", b"x"),
        tar_entry("/abs", b'0', "", b"stripped"),
        tar_entry("evil", b'2', "/tmp", b""),
        tar_entry("evil/file", b'0', "", b"contained"),
        tar_entry("up", b'2', "../victim", b""),
        tar_entry("dot", b'2', ".", b""),
        tar_entry("sneaky", b'2', "dot/../../victim", b""),
        tar_entry("hard", b'1', "../victim/file", b""),
        tar_entry("pipe", b'6', "", b""),
        tar_entry("good", b'0', "", b"fine"),
        vec![0; 1024],
    ]
    .concat();
    let p = put(t.path(), "evil.tar", a);
    let out = t.path().join("out");
    let r = unpack(&p, &out, None).unwrap();
    assert_eq!(get(victim), "safe");
    assert!(!t.path().join("escape").exists() && !t.path().join("escape2").exists());
    assert_eq!(tree(&out), ["abs = stripped", "dot -> .", "evil/", "evil/file = contained", "good = fine"]);
    assert_eq!(r.errors.len(), 7, "{:#?}", r.errors);
    assert_eq!(fs::metadata(out.join("good")).unwrap().permissions().mode() & 0o7777, 0o755, "setuid and world-write dropped");
}

#[cfg(unix)]
#[test]
fn extraction_does_not_write_through_existing_links() {
    let t = tmp();
    let a = put(t.path(), "a.tar", [tar_entry("d/f", b'0', "", b"new"), vec![0; 1024]].concat());
    fs::create_dir_all(t.path().join("elsewhere")).unwrap();
    fs::create_dir_all(t.path().join("out")).unwrap();
    std::os::unix::fs::symlink(t.path().join("elsewhere"), t.path().join("out/d")).unwrap();
    unpack(&a, &t.path().join("out"), None).unwrap();
    assert!(tree(&t.path().join("elsewhere")).is_empty());
}

#[test]
fn bombs_need_consent() {
    let t = tmp();
    // 1.1 GiB of zeros in a few megabytes.
    let a = t.path().join("bomb.gz");
    let mut w = flate2::write::GzEncoder::new(fs::File::create(&a).unwrap(), flate2::Compression::new(6));
    let block = vec![0u8; 1 << 20];
    (0..1100).for_each(|_| w.write_all(&block).unwrap());
    w.finish().unwrap();
    let out = t.path().join("o");
    assert_eq!(unpack(&a, &out, None).unwrap_err().kind, Kind::Expands);
    assert!(tree(&out).is_empty(), "nothing may be left behind");
}

#[test]
fn split_bombs_need_consent_too() {
    let t = tmp();
    let a = t.path().join("bomb.gz.001");
    let mut w = flate2::write::GzEncoder::new(fs::File::create(&a).unwrap(), flate2::Compression::new(6));
    let block = vec![0u8; 1 << 20];
    (0..1100).for_each(|_| w.write_all(&block).unwrap());
    w.finish().unwrap();
    let out = t.path().join("o");
    assert_eq!(unpack(&a, &out, None).unwrap_err().kind, Kind::Expands);
}

#[test]
fn copies_through_hard_links_count_towards_the_limit() {
    let t = tmp();
    let mut tar = tar_entry("a", b'0', "", &vec![0; 8 << 20]);
    (0..200).for_each(|n| tar.extend(tar_entry(&format!("h{n}"), b'1', "a", b"")));
    tar.extend(vec![0; 1024]);
    let mut w = flate2::write::GzEncoder::new(vec![], flate2::Compression::new(6));
    w.write_all(&tar).unwrap();
    let a = put(t.path(), "links.tar.gz", w.finish().unwrap());
    let out = t.path().join("o");
    assert_eq!(unpack(&a, &out, None).unwrap_err().kind, Kind::Expands);
    assert!(tree(&out).is_empty());
}

#[test]
fn a_small_7z_cannot_claim_all_memory() {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, encoder_options::PpmdOptions};
    let t = tmp();
    let a = t.path().join("m.7z");
    let mut w = ArchiveWriter::create(&a).unwrap();
    // A valid file first, whose request for memory is then raised to almost 4 GB.
    w.set_content_methods(vec![PpmdOptions::from_order_memory_size(6, 0x0123_4567).into()]);
    w.set_encrypt_header(false);
    w.push_archive_entry(ArchiveEntry::new_file("f"), Some(&b"hello hello hello"[..])).unwrap();
    w.finish().unwrap();
    let mut b = fs::read(&a).unwrap();
    let at = b.windows(4).position(|w| w == 0x0123_4567u32.to_le_bytes()).expect("the header is stored as it is");
    b[at..at + 4].copy_from_slice(&0xF000_0000u32.to_le_bytes());
    // Both checksums over the header have to match again.
    let crc = |d: &[u8]| { let mut h = crc32fast::Hasher::new(); h.update(d); h.finalize().to_le_bytes() };
    let n = |b: &[u8], i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) as usize;
    let (start, len) = (32 + n(&b, 12), n(&b, 20));
    let c = crc(&b[start..start + len]);
    b[28..32].copy_from_slice(&c);
    let c = crc(&b[12..32]);
    b[8..12].copy_from_slice(&c);
    fs::write(&a, b).unwrap();
    assert_eq!(unpack(&a, &t.path().join("o"), None).unwrap_err().kind, Kind::Unsafe);
}

#[cfg(target_os = "macos")]
#[test]
fn everything_from_a_downloaded_archive_is_marked() {
    let t = tmp();
    put(t.path(), "X.app/Contents/run", "x");
    let a = t.path().join("x.zip");
    make(&[t.path().join("X.app")], &a, Format::Zip, None);
    platform::mark_downloaded(&a);
    let out = t.path().join("o");
    unpack(&a, &out, None).unwrap();
    for p in ["X.app", "X.app/Contents", "X.app/Contents/run"] {
        assert_eq!(platform::quarantine(&out.join(p)), platform::quarantine(&a), "{p}");
    }
}

#[test]
fn damaged_archives_fail_without_output() {
    let t = tmp();
    let s = put(t.path(), "f", noise(400_000));
    // Plain TAR has no checksum over its data, so damage there is undetectable.
    for (f, ext) in ALL.into_iter().filter(|(f, _)| *f != Format::Tar) {
        let a = t.path().join(format!("d.{ext}"));
        make(std::slice::from_ref(&s), &a, f, None);
        let mut b = fs::read(&a).unwrap();
        let mid = b.len() / 2;
        b[mid..mid + 64].iter_mut().for_each(|x| *x ^= 0xff);
        fs::write(&a, b).unwrap();
        let out = t.path().join(format!("do-{ext}"));
        assert!(unpack(&a, &out, None).is_err(), "{ext}");
        assert!(tree(&out).is_empty(), "{ext}");
    }
    let junk = put(t.path(), "junk.zip", "not a zip");
    assert!(archive::list_dir(&junk, "", None).is_err());
}

/// Smallest valid RAR 4 file with one stored entry, built by hand because no
/// free software can write the format.
fn rar(name: &str, data: &[u8]) -> Vec<u8> {
    let block = |body: Vec<u8>| [(crc32fast::hash(&body) as u16).to_le_bytes().to_vec(), body].concat();
    let mut f = vec![0x74u8, 0, 0x80];
    f.extend((32 + name.len() as u16).to_le_bytes());
    f.extend((data.len() as u32).to_le_bytes());
    f.extend((data.len() as u32).to_le_bytes());
    f.push(3); // Unix
    f.extend(crc32fast::hash(data).to_le_bytes());
    f.extend(0x5000_0000u32.to_le_bytes());
    f.extend([20, 0x30]);
    f.extend((name.len() as u16).to_le_bytes());
    f.extend(0o100644u32.to_le_bytes());
    f.extend(name.as_bytes());
    [
        b"Rar!\x1a\x07\x00".to_vec(),
        block([&[0x73u8, 0, 0, 13, 0][..], &[0; 6]].concat()),
        block(f),
        data.to_vec(),
        block(vec![0x7b, 0, 0x40, 7, 0]),
    ]
    .concat()
}
#[test]
fn rar_is_readable_through_the_system() {
    if platform::system_bsdtar().is_none() {
        return;
    }
    let t = tmp();
    let a = put(t.path(), "r.rar", rar("hello.txt", b"from rar"));
    assert_eq!(names(&a, "", None), ["hello.txt"]);
    unpack(&a, &t.path().join("o"), None).unwrap();
    assert_eq!(get(t.path().join("o/hello.txt")), "from rar");
    assert!(archive::modify(&JobCtl::silent(), &a, &Edit::Remove { items: vec!["hello.txt".into()] }, None, 6).is_err());
    let bad = put(t.path(), "bad.rar", "Rar!\x1a\x07\0garbage garbage");
    assert!(archive::list_dir(&bad, "", None).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn quarantine_is_passed_on() {
    let t = tmp();
    let a = t.path().join("q.zip");
    make(&[put(t.path(), "tool", "#!/bin/sh")], &a, Format::Zip, None);
    platform::set_quarantine(&a, b"0081;00000000;Test;");
    unpack(&a, &t.path().join("o"), None).unwrap();
    assert_eq!(platform::quarantine(&t.path().join("o/tool")).unwrap(), b"0081;00000000;Test;");
}
