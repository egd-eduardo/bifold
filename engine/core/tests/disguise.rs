//! Names that mislead, and content that is not what the name says.
mod common;
use bifold_core::disguise;
use common::*;

#[test]
fn misleading_names_are_noticed() {
    for bad in [
        "invoice\u{202e}fdp.exe", "photo.jpg.exe", "Report.PDF.scr", "holiday.mp4.app", "a.txt          .exe", "notes.pdf .js", "pay\u{200b}pal.html", "p\u{430}ypal.html", "line\nbreak.txt", "\u{2066}x.txt",
    ] {
        assert!(disguise::suspicious(bad), "{bad:?}");
        assert!(!disguise::reasons(bad).is_empty(), "{bad:?}");
    }
    for good in [
        "invoice.pdf", "setup.exe", "setup.1.2.exe", "archive.tar.gz", "Звіт за липень.pdf", "Відео_final 2024.mp4", "Δοκιμή.txt", "Ação.docx", "ąžuolas.png", "日本語.txt", "👨\u{200d}👩\u{200d}👧 family.jpg",
        "می\u{200c}خواهم.txt", "Safari.app", ".gitignore", "jquery.min.js", "index.html", "a  b.exe", "script.sh", "", "Pay2го.txt",
    ] {
        assert!(!disguise::suspicious(good), "{good:?}: {:?}", disguise::reasons(good));
        assert!(disguise::reasons(good).is_empty(), "{good:?}");
    }
    assert_eq!(disguise::shown("invoice\u{202e}fdp.exe"), "invoice[U+202E]fdp.exe");
    assert_eq!(disguise::shown("Ação 👨\u{200d}👩.txt"), "Ação 👨\u{200d}👩.txt");
}
#[test]
fn a_listing_marks_them() {
    let t = tmp();
    put(t.path(), "photo.jpg.exe", "x");
    put(t.path(), "photo.jpg", "x");
    let l = listing::Listing::open(listing::Location { path: t.path().into(), inner: None, found: None }, None).unwrap();
    let marked: Vec<_> = (0..l.len()).filter_map(|i| l.row(i)).filter(|r| r.0.is(listing::DISGUISED)).map(|r| r.0.name.clone()).collect();
    assert_eq!(marked, ["photo.jpg.exe"]);
}
fn windows_program() -> Vec<u8> {
    let mut v = b"MZ".to_vec();
    v.resize(128, 0);
    v[60] = 128;
    v.extend(b"PE\0\0rest");
    v
}
#[test]
fn content_is_compared_with_the_name() {
    let t = tmp();
    let png = b"\x89PNG\r\n\x1a\n0000";
    let look = |name: &str, data: &[u8]| disguise::inspect(&JobCtl::silent(), &[put(t.path(), name, data)]).unwrap().findings.remove(0);
    let fine = |name: &str, data: &[u8]| {
        let f = look(name, data);
        assert!(f.reasons.is_empty() && !f.danger, "{f:?}");
        f.content
    };
    assert_eq!(fine("a.png", png), "PNG image");
    assert_eq!(fine("a.unknown", png), "PNG image");
    assert_eq!(fine("a.docx", b"PK\x03\x04rest"), "ZIP archive or document");
    assert_eq!(fine("a.txt", b"MZ is how this text begins, and it goes on for a while so that it is longer than a header"), "");
    assert_eq!(fine("a.txt", b"hello"), "");
    assert_eq!(fine("empty.jpg", b""), "");
    assert_eq!(fine("a.exe", &windows_program()), "Windows program");
    assert_eq!(fine("tool", b"\x7fELF0000"), "Linux program");
    assert_eq!(fine("a.dll", &windows_program()), "Windows program");
    let f = look("b.jpg", png);
    assert!(!f.danger && f.reasons.len() == 1 && f.reasons[0].contains("JPG") && f.reasons[0].contains("PNG"), "{f:?}");
    let f = look("c.jpg", b"PK\x03\x04rest");
    assert!(!f.danger && f.reasons.len() == 1);
    for n in ["d.pdf", "d.txt", "d.mp4"] {
        let f = look(n, &windows_program());
        assert!(f.danger && f.reasons.len() == 1, "{f:?}");
    }
}
#[test]
fn folders_are_searched_for_what_does_not_fit() {
    let t = tmp();
    put(t.path(), "d/fine.txt", "x");
    put(t.path(), "d/deep/wrong.jpg", b"GIF89a");
    put(t.path(), "d/deep/evil.pdf.exe", windows_program());
    let one = put(t.path(), "chosen.txt", "x");
    let c = disguise::inspect(&JobCtl::silent(), &[t.path().join("d"), one, t.path().join("missing")]).unwrap();
    let names: Vec<_> = c.findings.iter().map(|f| Path::new(&f.path).file_name().unwrap().to_str().unwrap().to_string()).collect();
    assert_eq!((c.files, c.unread), (4, 1));
    assert_eq!(names, ["evil.pdf.exe", "wrong.jpg", "chosen.txt"]);
}
#[cfg(unix)]
#[test]
fn a_misleading_name_counts_even_if_the_file_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp();
    for n in ["d/bill.pdf.exe", "d/fine.txt"] {
        std::fs::set_permissions(put(t.path(), n, "x"), std::fs::Permissions::from_mode(0)).unwrap();
    }
    let c = disguise::inspect(&JobCtl::silent(), &[t.path().join("d")]).unwrap();
    assert_eq!((c.files, c.unread, c.findings.len()), (0, 2, 1));
    assert!(c.findings[0].danger && c.findings[0].path.ends_with("bill.pdf.exe"));
}
