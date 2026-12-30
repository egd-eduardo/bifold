//! Drives the real windows with real keys, inside a temporary folder only.
//! Run with `bifold --self-test [folder for pictures]`.

use crate::app::{self, App, Work, app};
use crate::command::{ALL, Command, Key};
use crate::form::{Form, SCRIPT, UNEXPECTED};
use crate::panel::{Panel, folder};
use crate::{jobs, servers, settings, tools, ui, viewer};
use bifold_core::listing::Location;
use gtk::glib::translate::from_glib;
use gtk::prelude::*;
use gtk::{gdk, gsk};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[path = "../../windows/src/own_selftest.rs"]
mod own;

struct Test {
    start: Instant,
    passed: usize,
    log: String,
    shots: Option<PathBuf>,
    l: PathBuf,
    r: PathBuf,
}
fn wait(f: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(1500);
    loop {
        ui::pump();
        if f() {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn settle() {
    wait(|| !jobs::anything());
    let end = Instant::now() + Duration::from_millis(60);
    while Instant::now() < end {
        ui::pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    wait(|| !jobs::anything());
}
/// What to do with the next dialog.
fn next(f: impl FnOnce(&Form) + 'static) {
    SCRIPT.with_borrow_mut(|s| s.as_mut().expect("the test has started").push_back(Box::new(f)));
}
/// Letters and keys in the palette, handled as its window would
fn type_in(s: &str) {
    crate::palette::NOW.with_borrow(Clone::clone).inspect(|x| x.field.set_text(s));
    settle();
}
fn press_in(s: &str) {
    let k = if s == "escape" { gdk::Key::Escape } else { gdk::Key::Return };
    crate::palette::NOW.with_borrow(Clone::clone).inspect(|x| _ = x.key(k));
    settle();
}
fn bare(w: &gtk::Window) -> &gtk::Window {
    w
}
fn click_on(a: &App, id: &str) -> bool {
    let hit = crate::addons::Button::named(id).is_some_and(|b| a.toolbar.press(&b));
    settle();
    hit
}
/// A picture that is red on the left and blue on the right
fn sample(p: &Path, cx: u32, cy: u32) {
    let v: Vec<u8> = (0..cx * cy).flat_map(|i| if i % cx < cx / 2 { [220, 30, 30] } else { [30, 90, 220] }).collect();
    gdk::MemoryTexture::new(cx as i32, cy as i32, gdk::MemoryFormat::R8g8b8, &gtk::glib::Bytes::from_owned(v), cx as usize * 3).save_to_png(p).expect("test picture");
}
fn shut(a: &App) {
    a.preview.shut.emit_clicked();
    settle();
}
fn wider(a: &App, by: i32) {
    a.outer.set_position(a.outer.position() - by);
    linger(50);
}
fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn write(p: impl AsRef<Path>, s: &str) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().expect("a path in the test folder")).expect("test folder");
    fs::write(p, s).expect("test file");
}
/// A key, handled as the window would.
fn key(s: &str) {
    let k = Key::parse(s).expect("a key");
    let mut state = gdk::ModifierType::empty();
    for (on, m) in [(k.ctrl, gdk::ModifierType::CONTROL_MASK), (k.shift, gdk::ModifierType::SHIFT_MASK), (k.alt, gdk::ModifierType::ALT_MASK)] {
        state.set(m, on);
    }
    // SAFETY: the number came from a key.
    app().key(unsafe { from_glib(k.key) }, state);
    settle();
}
fn linger(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        ui::pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn cursor_on(p: &Panel, n: &str) -> bool {
    let ok = wait(|| p.listing.borrow().as_ref().is_some_and(|l| l.find(n).is_some()));
    let i = p.listing.borrow().as_ref().and_then(|l| l.find(n));
    i.inspect(|i| p.move_cursor(*i));
    ok
}
fn shows(p: &Panel, d: &Path) -> bool {
    wait(|| p.at().path == d && !p.loading.get())
}
fn picture(path: &Path, w: &gtk::Window) {
    // Time to be laid out and drawn
    linger(250);
    let s = gtk::Snapshot::new();
    let (x, y) = (w.width() as f64, w.height() as f64);
    gtk::WidgetPaintable::new(Some(w)).snapshot(&s, x, y);
    if let (Some(n), Some(r)) = (s.to_node(), w.renderer()) {
        let _ = gsk::prelude::GskRendererExt::render_texture(&r, &n, None).save_to_png(path);
    }
}

impl Test {
    fn check(&mut self, what: &str, ok: bool) {
        let odd = UNEXPECTED.take();
        let line = format!("{:6.1} s  {}  {what}\n", self.start.elapsed().as_secs_f32(), if ok && odd.is_empty() { "ok  " } else { "FAIL" });
        if let Some(d) = &self.shots {
            use std::io::Write;
            // Written at once, to know where it was if it never ends
            let _ = fs::OpenOptions::new().create(true).append(true).open(d.join("steps.txt")).and_then(|mut f| f.write_all(line.as_bytes()));
        }
        if ok && odd.is_empty() {
            self.passed += 1;
        } else {
            self.log += &format!("FAIL  {what}  {}\n", odd.join(" | "));
        }
    }
    fn shot(&self, name: &str, h: &gtk::Window) {
        if let Some(d) = &self.shots {
            settle();
            picture(&d.join(format!("{name}.png")), h);
        }
    }
    /// A picture of the next dialog before `f` answers it.
    /// A picture of the open viewer, which then closes
    fn viewer_once(&self, name: &str) {
        if let Some(v) = viewer::LAST.with_borrow(|v| v.clone()) {
            self.shot(name, &v.window);
            v.window.close();
            settle();
        }
    }
    fn next_shot(&self, name: &'static str, f: impl FnOnce(&Form) + 'static) {
        let d = self.shots.clone();
        next(move |x| {
            if let Some(d) = d {
                picture(&d.join(format!("{name}.png")), &x.window);
            }
            f(x);
        });
    }

    fn panels(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, q] = &a.panels;
        self.check("both panels load", shows(p, &l) && shows(q, &r));
        self.shot("main", &a.window);
        self.check("the left panel has the focus", p.has_keyboard());
        self.check("hidden files are not shown", p.listing.borrow().as_ref().is_some_and(|l| l.find(".secret.txt").is_none()));
        key("ctrl+h");
        self.check("Ctrl+H shows them", wait(|| p.listing.borrow().as_ref().is_some_and(|l| l.find(".secret.txt").is_some())));
        key("ctrl+h");
        key("tab");
        self.check("Tab goes to the other panel", a.side.get() == 1 && q.has_keyboard());
        key("tab");
        cursor_on(p, "Projects");
        key("return");
        self.check("Return opens a folder", shows(p, &l.join("Projects")));
        key("backspace");
        self.check("Backspace goes up, onto that folder", shows(p, &l) && wait(|| p.row().is_some_and(|r| r.name == "Projects")));
        key("alt+left");
        self.check("Alt+Left goes back", shows(p, &l.join("Projects")));
        key("alt+right");
        self.check("Alt+Right goes forward", shows(p, &l));
        cursor_on(p, "Notes.txt");
        key("insert");
        cursor_on(p, "Report.md");
        key("space");
        self.check("Insert and Space select", p.targets() == ["Notes.txt", "Report.md"]);
        self.shot("selected", &a.window);
        key("multiply");
        self.check("Num * inverts", !p.targets().contains(&"Notes.txt".to_string()) && p.targets().contains(&"Projects".to_string()));
        key("ctrl+shift+a");
        next(|f| {
            f.set(0, "*.txt;*.md");
            f.press(0);
        });
        key("add");
        self.check("Num + selects by pattern", p.targets() == ["Notes.txt", "Report.md"]);
        key("ctrl+shift+a");
        key("ctrl+a");
        self.check("Ctrl+A selects all", p.targets().len() + 1 == p.listing.borrow().as_ref().map_or(0, |l| l.len()));
        key("ctrl+shift+a");
        key("ctrl+s");
        p.filter.set_text("port");
        self.check("the filter hides the rest", wait(|| p.listing.borrow().as_ref().is_some_and(|l| l.find("Report.md").is_some() && l.find("Notes.txt").is_none())));
        p.toggle_filter(false);
        self.check("and shows it again", cursor_on(p, "Notes.txt"));
        key("ctrl+l");
        p.path.set_text(&l.join("Music").display().to_string());
        key("return");
        self.check("a typed path opens", shows(p, &l.join("Music")));
        key("backspace");
        shows(p, &l);
        write(l.join("appeared.txt"), "x");
        self.check("changes by other programs appear", cursor_on(p, "appeared.txt"));
    }
    fn tabs(&mut self, a: &Rc<App>) {
        let l = self.l.clone();
        let p = &a.panels[0];
        key("ctrl+t");
        self.check("Ctrl+T opens a tab", p.tabs.borrow().len() == 2);
        key("ctrl+w");
        self.check("Ctrl+W closes it", p.tabs.borrow().len() == 1);
        key("ctrl+shift+l");
        self.check("Ctrl+Shift+L locks a tab", p.tab().locked && p.state().locked == [0]);
        cursor_on(p, "Music");
        key("return");
        self.check("a locked tab opens folders beside it", p.tabs.borrow().len() == 2 && shows(p, &l.join("Music")) && p.tabs.borrow()[0].at.path == l);
        self.shot("locked", &a.window);
        next(|f| f.press(0));
        p.close_tab(0);
        self.check("a locked tab does not close", p.tabs.borrow().len() == 2);
        p.toggle_lock(0);
        key("ctrl+w");
        self.check("back to one tab", p.tabs.borrow().len() == 1 && shows(p, &l));
        self.workspaces(a);
    }
    fn workspaces(&mut self, a: &Rc<App>) {
        let l = self.l.clone();
        let [p, q] = &a.panels;
        let before = a.now();
        self.check("no workspaces at first", a.workspace_lines()[0].1 == Work::Nothing);
        self.next_shot("workspace", |f| {
            f.set(0, " Plain ");
            f.press(0);
        });
        a.workspace(&Work::SaveAs);
        self.check("a workspace is saved", settings::with(|s| s.workspaces.len() == 1 && s.workspace == "Plain"));
        key("ctrl+t");
        p.go(folder(l.join("Music")), None);
        shows(p, &l.join("Music"));
        key("ctrl+shift+l");
        let second = a.now();
        next(|f| {
            f.set(0, "Second");
            f.press(0);
        });
        a.workspace(&Work::SaveAs);
        a.workspace(&Work::Open("Plain".into()));
        self.check("opening one brings its tabs", shows(p, &l) && a.now().shows(&before));
        a.workspace(&Work::Open("Second".into()));
        self.check("and the other, with its lock", shows(p, &l.join("Music")) && a.now().shows(&second) && p.tab().locked);
        a.workspace(&Work::Back);
        self.check("back to the tabs before", shows(p, &l) && a.now().shows(&before) && settings::with(|s| s.workspace == "Plain"));
        next(|f| f.press(0));
        a.workspace(&Work::Remove("Plain".into()));
        self.check("a removed workspace leaves the tabs", settings::with(|s| s.workspaces.len() == 1) && a.now().shows(&before));
        self.check("the other panel is as before", q.tabs.borrow().len() == before.right.tabs.len());
    }
    fn bars(&mut self, a: &Rc<App>) {
        let p = &a.panels[0];
        a.centre.click(Command::MarkAll);
        settle();
        self.check("centre button: select all", p.targets().len() > 4);
        a.centre.click(Command::UnmarkAll);
        settle();
        self.check("every button explains itself", a.toolbar.buttons().iter().chain(&a.centre.buttons()).all(|b| b.tip().contains("\n")));
        self.check("the toolbar is complete", a.toolbar.commands().len() == crate::command::TOOLBAR.iter().filter(|c| **c != "|").count());
        a.run(Command::ToggleCentre);
        self.check("the centre buttons can be hidden", !a.centre.outer.is_visible());
        a.run(Command::ToggleCentre);
        let list = || settings::with(|s| (s.toolbar.clone(), s.centre.clone()));
        let before = list();
        self.check("buttons are locked at first", settings::with(|s| s.lock_bars));
        p.select(|l| l.select_all(false));
        settings::update(|s| s.lock_bars = false);
        a.centre.move_to(0, &a.centre, 4);
        self.check("a button moves within its bar", list().1[..4] == ["unmarkAll", "invert", "selectGroup", "markAll"] && list().0 == before.0);
        a.centre.move_to(3, &a.toolbar, 1);
        self.check("a button moves to the other bar", list().0[1] == "markAll" && !list().1.contains(&"markAll".to_string()));
        let copies = |v: &[String]| v.iter().filter(|n| *n == "copy").count();
        let at = list().0.iter().position(|n| n == "copy").unwrap_or(0);
        a.toolbar.move_to(at, &a.centre, 1);
        self.check("a bar never has a button twice", list().1[1] == "copy" && copies(&list().1) == 1 && copies(&list().0) == 0);
        self.shot("arranged", &a.window);
        settings::update(|s| (s.toolbar, s.centre, s.lock_bars) = (before.0, before.1, true));
        a.toolbar.layout();
        a.centre.layout();
        let mut seen = std::collections::HashMap::new();
        let own = Default::default();
        for c in ALL {
            for k in c.keys(&own) {
                if let Some(o) = seen.insert(k, *c) {
                    self.check(&format!("{} is used by {o:?} and {c:?}", k.display()), false);
                }
            }
        }
    }
    fn files(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, q] = &a.panels;
        cursor_on(p, "Projects");
        self.next_shot("copy", |f| f.press(0));
        key("f5");
        self.check("F5 copies a folder", read(r.join("Projects/deep/two.rs")) == "needle\n" && cursor_on(q, "Projects"));
        cursor_on(p, "Notes.txt");
        next(|f| f.press(0));
        self.next_shot("conflict", |f| f.press(3));
        key("f5");
        self.check("a conflict asks, and Skip keeps the file", read(r.join("Notes.txt")) == "a different note");
        next(|f| f.press(0));
        next(|f| f.press(0));
        key("f5");
        self.check("Keep Both keeps both", read(r.join("Notes.txt")) == "a different note" && read(r.join(format!("Notes{}.txt", bifold_core::i18n::tr(" copy")))) == "hello\n");
        next(|f| f.press(0));
        next(|f| f.press(1));
        key("f5");
        self.check("Replace replaces", read(r.join("Notes.txt")) == "hello\n");
        self.next_shot("undo", |f| f.press(0));
        key("ctrl+z");
        self.check("Undo brings the replaced file back", read(r.join("Notes.txt")) == "a different note");
        next(|f| f.press(0));
        key("ctrl+y");
        self.check("and Redo the new one", read(r.join("Notes.txt")) == "hello\n");
        let to = r.join("under another name.txt").display().to_string();
        next(move |f| {
            f.set(0, &to);
            f.press(0);
        });
        key("f5");
        self.check("copying under a new name", read(r.join("under another name.txt")) == "hello\n");
        cursor_on(p, "appeared.txt");
        next(|f| f.press(0));
        key("f6");
        self.check("F6 moves", !l.join("appeared.txt").exists() && r.join("appeared.txt").exists());
        next(|f| {
            f.set(0, "Made/Inside");
            f.press(0);
        });
        key("f7");
        self.check("F7 creates folders", l.join("Made/Inside").is_dir() && wait(|| p.row().is_some_and(|r| r.name == "Made")));
        next(|f| {
            f.set(0, "Renamed");
            f.press(0);
        });
        key("f2");
        self.check("F2 renames", l.join("Renamed/Inside").is_dir() && !l.join("Made").exists());
        next(|f| {
            f.set(0, "Music");
            f.press(0);
        });
        next(|f| f.press(0));
        key("f2");
        self.check("renaming never replaces", l.join("Renamed").exists() && l.join("Music/song.mp3").exists());
        for (from, to) in [("Renamed", "By F6"), ("By F6", "Renamed")] {
            cursor_on(p, from);
            let shown = r.join(from).display().to_string();
            next(move |f| {
                assert_eq!(f.value(0), shown);
                f.set(0, to);
                f.press(0);
            });
            key("f6");
        }
        self.check("F6 with only a name renames", l.join("Renamed/Inside").is_dir() && !l.join("By F6").exists() && !r.join("Renamed").exists());
        let root = l.ancestors().last().expect("a drive").to_path_buf();
        p.go_to_place(root.clone());
        self.check("the drive of the other panel opens its folder", shows(p, &r));
        cursor_on(p, "Notes.txt");
        next(|f| {
            assert_eq!(f.value(0), "Notes.txt");
            f.press(1);
        });
        key("f6");
        p.go_to_place(root.clone());
        self.check("and then the drive itself", shows(p, &root));
        p.go(folder(&l), None);
        shows(p, &l);
        cursor_on(p, "Renamed");
        self.next_shot("delete", |f| f.press(1));
        key("shift+delete");
        self.check("Cancel deletes nothing", l.join("Renamed").exists());
        next(|f| f.press(0));
        key("shift+delete");
        self.check("Shift+Delete deletes", !l.join("Renamed").exists());
        write(l.join("bifold-self-test.txt"), "for the Trash");
        cursor_on(p, "bifold-self-test.txt");
        next(|f| f.press(0));
        key("f8");
        self.check("F8 moves to the Trash", !l.join("bifold-self-test.txt").exists());
        next(|f| f.press(0));
        key("ctrl+z");
        self.check("Undo takes it out of the Trash", read(l.join("bifold-self-test.txt")) == "for the Trash");
        tools::history();
        let x = tools::OPEN.with_borrow(|o| o.last().cloned()).expect("the history");
        self.check("the history lists what was done", x.rows().len() > 8 && x.rows()[1][2] == "Undone");
        x.select(0);
        next(|f| f.press(1));
        x.press(2);
        x.close();
        let held = l.join("held.txt");
        write(&held, "nobody may read this");
        let _ = fs::set_permissions(&held, fs::Permissions::from_mode(0o000));
        cursor_on(p, "held.txt");
        next(|f| f.press(0));
        next(|f| f.press(1));
        key("f5");
        self.check("a file that may not be read is left out", !r.join("held.txt").exists() && SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));
        let _ = fs::remove_file(&held);
        let gone = l.join("gone.txt");
        write(&gone, "not for long");
        cursor_on(p, "gone.txt");
        next(move |f| {
            let _ = fs::remove_file(&gone);
            f.press(0);
        });
        self.next_shot("problem", |f| f.press(1));
        next(|f| f.press(0));
        key("f5");
        self.check("a file that has gone can be skipped", !r.join("gone.txt").exists() && SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));
        // Upper and lower case are different names here.
        write(l.join("notes.txt"), "small");
        cursor_on(p, "notes.txt");
        next(|f| f.press(0));
        key("f5");
        self.check("names that differ only in case stay apart", read(r.join("notes.txt")) == "small" && read(r.join("Notes.txt")) == "hello\n");
        let _ = (fs::remove_file(l.join("notes.txt")), fs::remove_file(r.join("notes.txt")));
        let odd = "-rf; echo $(id) & \"x\" 'y' _z.txt";
        write(l.join(odd), "odd");
        cursor_on(p, odd);
        next(|f| f.press(0));
        key("f5");
        self.check("names full of signs are only names", read(r.join(odd)) == "odd");
        let _ = (fs::remove_file(l.join(odd)), fs::remove_file(r.join(odd)));
        std::os::unix::fs::symlink("Notes.txt", l.join("link")).expect("a link");
        cursor_on(p, "link");
        next(|f| f.press(0));
        key("f5");
        self.check("a link is copied as a link", fs::read_link(r.join("link")).is_ok_and(|t| t == Path::new("Notes.txt")));
        let _ = (fs::remove_file(l.join("link")), fs::remove_file(r.join("link")));
        cursor_on(p, "Report.md");
        self.next_shot("properties", |f| {
            f.set(0, "600");
            f.press(0);
        });
        key("alt+return");
        self.check("permissions change", l.join("Report.md").metadata().is_ok_and(|m| m.permissions().mode() & 0o777 == 0o600));
        for c in "phot".chars() {
            p.type_ahead(c);
        }
        self.check("typing jumps to a name", p.row().is_some_and(|r| r.name == "photo.jpg"));
        cursor_on(p, "Notes.txt");
        key("ctrl+c");
        a.activate(1);
        let into = r.join("Projects");
        q.go(folder(&into), None);
        shows(q, &into);
        key("ctrl+v");
        wait(|| into.join("Notes.txt").exists());
        settle();
        self.check("files travel over the clipboard", read(into.join("Notes.txt")) == "hello\n");
        q.go(folder(&r), None);
        shows(q, &r);
        a.activate(0);
        // Long paths
        let deep = "a folder with a rather long name/".repeat(9);
        next(move |f| {
            f.set(0, deep.trim_end_matches('/'));
            f.press(0);
        });
        key("f7");
        cursor_on(p, "a folder with a rather long name");
        next(|f| f.press(0));
        key("f5");
        let mut d = r.clone();
        (0..9).for_each(|_| d.push("a folder with a rather long name"));
        self.check("paths over 260 characters", d.is_dir());
    }
    fn archives(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, _] = &a.panels;
        for (kind, name) in [(0, "a.zip"), (1, "a.7z"), (2, "a.tar.gz")] {
            cursor_on(p, "Projects");
            let to = l.join("a").display().to_string();
            let f = move |f: &Form| {
                f.set(0, &to);
                f.set(1, &kind.to_string());
                f.press(0);
            };
            if kind == 0 { self.next_shot("archive", f) } else { next(f) }
            key("alt+f5");
            let inside = Location { path: l.join(name), inner: Some(String::new()), found: None };
            cursor_on(p, name);
            key("return");
            self.check(&format!("{name} opens as a folder"), wait(|| p.at() == inside && !p.loading.get()) && cursor_on(p, "Projects"));
            let to = r.join(format!("from {kind}")).display().to_string();
            next(move |f| {
                f.set(0, &to);
                f.press(0);
            });
            key("f5");
            self.check(&format!("F5 extracts from {name}"), read(r.join(format!("from {kind}/Projects/deep/two.rs"))) == "needle\n");
            key("backspace");
            shows(p, &l);
        }
        cursor_on(p, "a.zip");
        next(|f| f.press(0));
        a.run(Command::TestArchive);
        settle();
        self.check("testing an archive", true);
    }
    fn tools(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let last = || tools::OPEN.with_borrow(|o| o.last().cloned());
        self.next_shot("find", |f| {
            f.set(1, "*.rs");
            f.set(2, "needle");
            f.press(0);
        });
        key("ctrl+f");
        let x = last();
        self.check("find by name and content", x.as_ref().is_some_and(|x| x.rows().len() == 1 && x.rows()[0][0] == "two.rs"));
        x.inspect(|x| {
            self.shot("found", &x.window);
            x.close();
        });
        write(l.join("Music/again.txt"), "hello\n");
        a.run(Command::Duplicates);
        settle();
        let x = last();
        self.check("duplicates", x.as_ref().is_some_and(|x| x.rows().iter().any(|r| r[0] == "again.txt") && x.rows().iter().any(|r| r[0] == "Notes.txt")));
        x.inspect(|x| x.close());
        write(l.join("large.bin"), &"x".repeat(3_000_000));
        a.run(Command::Usage);
        settle();
        let x = last();
        self.check("space is added up", x.as_ref().is_some_and(|x| x.rows().iter().any(|r| r[0] == "large.bin")));
        x.inspect(|x| {
            self.shot("usage", &x.window);
            x.close();
        });
        next(|f| {
            f.set(1, "1");
            f.press(0);
        });
        a.run(Command::CompareFolders);
        settle();
        let x = last();
        self.check("folders are compared", x.as_ref().is_some_and(|x| x.rows().iter().any(|r| r[0] == "large.bin" && r[2] == "→ copy")));
        next(|f| f.press(0));
        x.inspect(|x| {
            self.shot("compare", &x.window);
            x.press(1);
        });
        settle();
        self.check("synchronising copies both ways", r.join("large.bin").exists() && l.join("only-right.txt").exists());
        for i in 1..=3 {
            write(l.join(format!("batch/pic{i}.jpeg")), "x");
        }
        let p = &a.panels[0];
        p.go(folder(l.join("batch")), None);
        shows(p, &l.join("batch"));
        key("ctrl+a");
        next(|f| {
            f.set(0, "Trip [C]");
            f.press(0);
        });
        key("ctrl+m");
        let x = last();
        self.check("rename preview", x.as_ref().is_some_and(|x| x.rows().iter().map(|r| r[1].clone()).collect::<Vec<_>>() == ["Trip 1.jpeg", "Trip 2.jpeg", "Trip 3.jpeg"]));
        x.inspect(|x| x.press(1));
        settle();
        self.check("rename many", l.join("batch/Trip 2.jpeg").exists() && !l.join("batch/pic2.jpeg").exists());
        key("ctrl+a");
        next(|f| f.press(0));
        a.run(Command::Checksums);
        settle();
        let x = last();
        self.check("checksums", x.as_ref().is_some_and(|x| x.rows().len() == 3 && x.rows()[0][2] == "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881"));
        x.inspect(|x| x.close());
        key("backspace");
        shows(p, &l);
        cursor_on(p, "Report.md");
        key("f3");
        let v = viewer::LAST.with_borrow(|v| v.clone()).expect("the viewer");
        self.check("F3 shows a file", v.content().contains("Text with words"));
        self.shot("viewer", &v.window);
        next(|f| {
            f.set(0, "WORDS");
            f.press(0);
        });
        v.find(false);
        self.check("text is found", v.found().as_deref() == Some("words"));
        v.toggle();
        self.check("and its bytes", v.content().contains("23 20 52"));
        v.window.close();
        self.next_shot("settings", |f| f.press(0));
        a.run(Command::Settings);
        settle();
        self.next_shot("about", |f| f.press(0));
        a.run(Command::About);
        self.help(a);
        a.run(Command::Shortcuts);
        self.check("the list of keys", last().is_some_and(|x| x.rows().len() == ALL.len()));
        tools::close_all();
        let bad = ["http://example.com/dav", "http://localhost.example.com", "http://localhost@example.com/", "ftp://x"].iter().all(|u| servers::readable(u));
        let good = ["https://example.com", "http://localhost:8080/x", "http://127.0.0.1", "http://[::1]:80/"].iter().all(|u| !servers::readable(u));
        self.check("an unprotected password is noticed", bad && good);

        // The file that Google gives for a client ID
        let g = l.with_file_name("client_secret_test.json");
        write(g.clone(), r#"{"installed":{"client_id":"12-test.apps.googleusercontent.com","client_secret":"only a test"}}"#);
        next(|f| f.press(1));
        servers::load_google(g.clone());
        settle();
        self.check("a damaged file from Google is refused", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));
        write(g.clone(), r#"{"installed":{"client_id":"12-test.apps.googleusercontent.com","client_secret":"only-a-test"}}"#);
        let seen: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
        let look = |n: usize| {
            let s = seen.clone();
            move |f: &Form| {
                s.borrow_mut().extend([f.value(1), f.value(2)]);
                if n == 0 {
                    f.set(2, "");
                }
                f.press(n);
            }
        };
        self.next_shot("google", look(2));
        self.next_shot("google-steps", |f| f.press(1));
        next(look(0));
        next(|f| f.press(1));
        servers::load_google(g);
        settle();
        let both = ["12-test.apps.googleusercontent.com", "only-a-test"].map(String::from);
        self.check("Google's file fills in the form, and the steps keep it", *seen.borrow() == [both.clone(), both].concat());
        self.check("half of the details is not enough", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));
        a.save();
        settings::load();
        self.check("settings are kept", settings::with(|s| s.left.tabs[0].path == l && s.right.tabs[0].path == r));
    }
    /// The helper runs here without the rights, so what was refused is allowed in between.
    fn admin(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let shut = l.join("shut");
        if bifold_core::platform::is_admin() {
            return self.check("the self-test runs as an ordinary user", false);
        }
        // SAFETY: nothing else reads or changes the environment now.
        unsafe { std::env::set_var("BIFOLD_ADMIN_TEST", std::env::current_exe().expect("this program")) };
        fn mode(p: &Path, m: u32) {
            let _ = fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(m));
        }
        let none_left = || SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty()));
        let on = bifold_core::admin::active;
        let [p, q] = &a.panels;
        write(shut.join("in.txt"), "in");
        write(r.join("give.txt"), "give");
        p.go(folder(&r), None);
        q.go(folder(&shut), None);
        shows(p, &r);
        shows(q, &shut);
        a.activate(0);
        mode(&shut, 0o555);
        cursor_on(p, "give.txt");
        next(|f| f.press(0));
        self.next_shot("admin-offer", |f| f.press(1));
        key("f5");
        settle();
        self.check("a refused copy offers an administrator, and Cancel leaves it", none_left() && !shut.join("give.txt").exists() && !on());
        cursor_on(p, "give.txt");
        next(|f| f.press(0));
        let s = shut.clone();
        next(move |f| {
            mode(&s, 0o755);
            f.press(0);
        });
        key("f5");
        settle();
        self.check("the helper copies", none_left() && read(shut.join("give.txt")) == "give" && on());
        a.update_state();
        self.check("the title and the menu say so", a.window.title().is_some_and(|t| t.contains("Administrator access")) && a.state(Command::Admin).1);
        self.shot("admin", &a.window);
        mode(&shut, 0o555);
        a.activate(1);
        next(|f| {
            f.set(0, "made");
            f.press(0);
        });
        let s = shut.clone();
        next(move |f| {
            mode(&s, 0o755);
            f.press(0);
        });
        key("f7");
        settle();
        self.check("a refused folder is made too", none_left() && shut.join("made").is_dir() && q.row().is_some_and(|r| r.name == "made"));
        a.run(Command::Admin);
        settle();
        self.check("the rights are given back", !on() && a.window.title().is_some_and(|t| !t.contains("Administrator")));
        q.go(folder(&r), None);
        p.go(folder(&l), None);
        shows(p, &l);
        a.activate(0);
        mode(&shut, 0);
        cursor_on(p, "shut");
        let s = shut.clone();
        next(move |f| {
            mode(&s, 0o755);
            f.press(0);
        });
        key("return");
        settle();
        self.check("a closed folder opens after the question", none_left() && shows(p, &shut) && on());
        bifold_core::admin::leave();
        // SAFETY: as above
        unsafe { std::env::remove_var("BIFOLD_ADMIN_TEST") };
        a.update_state();
        p.go(folder(&l), None);
        shows(p, &l);
        settle();
        let _ = (fs::remove_dir_all(&shut), fs::remove_file(r.join("give.txt")));
    }
    /// The help behind F1
    fn help(&mut self, a: &Rc<App>) {
        use bifold_core::help;
        let all = help::topics();
        a.run(Command::Help);
        let x = crate::help::NOW.with_borrow(Clone::clone).expect("the help is open");
        settle();
        self.shot("help", &x.window);
        let first = x.topic().map(|t| t.id);
        let known = all.iter().flat_map(|t| t.commands).filter(|n| ALL.iter().any(|c| c.name() == **n)).count();
        self.check("the help begins with the window", first == Some("window") && all.len() == 21 && known > 40);
        let right = |t: &help::Topic| x.topic().map(|n| n.id) == Some(t.id) && t.steps.iter().all(|s| x.text().contains(s.as_str())) && x.watch.is_visible() == t.video.is_some();
        let mut good = 0;
        for t in &all {
            x.field.set_text(t.title);
            settle();
            good += usize::from(right(t));
        }
        self.check(&format!("every topic is found by its title, {good}"), good == all.len());
        settings::update(|s| _ = s.shortcuts.insert("copy".into(), vec!["ctrl+alt+9".into()]));
        x.field.set_text(all[3].title);
        settle();
        let shown = x.text().contains(&Key::parse("ctrl+alt+9").unwrap().display());
        settings::update(|s| _ = s.shortcuts.remove("copy"));
        self.check("the help shows the keys as they are set", shown);
        x.field.set_text("qqzzqq");
        settle();
        self.check("nothing found in the help", x.topic().is_none() && x.text().contains(bifold_core::i18n::tr("Nothing found. Try another word.")));
        x.window.close();
        settle();
        self.check("the help closes", crate::help::NOW.with_borrow(Option::is_none));
    }
}

/// Connecting through the real dialogs, to a server that runs only for this.
/// `BIFOLD_RCLONE` names the program; without it this part is left out.
impl Test {
    fn servers(&mut self, a: &Rc<App>) {
        let Some(tool) = std::env::var_os("BIFOLD_RCLONE").map(PathBuf::from) else { return };
        let own = self.l.with_file_name("servers").join("rclone-1.76.1");
        if std::env::var_os("BIFOLD_TEST_DOWNLOAD").is_some() {
            next(|f| f.press(0));
        } else {
            fs::create_dir_all(&own).expect("test folder");
            fs::copy(&tool, own.join("rclone")).expect("the program");
        }
        let root = self.l.with_file_name("served");
        write(root.join("Remote/far.txt"), "from afar");
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
        let mut server = std::process::Command::new(&tool)
            .args(["serve", "sftp", "--user", "test", "--pass", "only a test", "--config", "/dev/null", "--addr", &format!("127.0.0.1:{port}")]).arg(&root)
            .env("XDG_CACHE_HOME", self.l.with_file_name("cache")).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().expect("a server");
        let up = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
        });
        let long = |f: &dyn Fn() -> bool| (0..12).any(|_| wait(f));
        let p = &a.panels[0];
        a.activate(0);
        self.next_shot("connect", |f| f.press(0));
        next(move |f| {
            for (i, v) in ["Test", "127.0.0.1", &port.to_string(), "test", "only a test"].iter().enumerate() {
                f.set(i, v);
            }
            f.press(0);
        });
        self.next_shot("hostkey", |f| f.press(0));
        a.run(Command::Connect);
        self.check("a server is connected", up && long(&|| p.at().path.starts_with("remote://Test") && !p.loading.get()));
        cursor_on(p, "Remote");
        key("return");
        self.check("its folders open", long(&|| p.listing.borrow().as_ref().is_some_and(|l| l.find("far.txt").is_some())));
        cursor_on(p, "far.txt");
        self.shot("server", &a.window);
        next(|f| f.press(0));
        key("f5");
        let down = self.r.join("far.txt");
        self.check("F5 downloads", long(&|| read(&down) == "from afar"));
        let secret = servers::prepare().is_ok() && !read(self.l.with_file_name("servers").join("rclone.conf")).contains("only a test");
        self.check("the password is stored encrypted", secret);
        if std::env::var_os("BIFOLD_TEST_SECRET").is_none() {
            let k = [crate::secret::key(), crate::secret::key()].map(|k| k.unwrap_or_default());
            self.check("the password store keeps one key", k[0].len() == 64 && k[0] == k[1]);
        }
        next(|f| f.press(0));
        a.run(Command::Disconnect);
        self.check("a server is removed", long(&|| settings::with(|s| s.servers.is_empty()) && !p.at().path.starts_with("remote://Test")));
        let _ = server.kill();
        let _ = server.wait();
    }
}

pub fn run(shots: Option<PathBuf>) -> i32 {
    // Not in /tmp, which often has no Trash
    let home = gtk::glib::user_cache_dir();
    let _ = fs::create_dir_all(&home);
    let dir = tempfile::Builder::new().prefix("bifold-test-").tempdir_in(home).expect("a temporary folder");
    let base = fs::canonicalize(dir.path()).unwrap_or_else(|_| dir.path().into());
    let (l, r) = (base.join("left"), base.join("right"));
    for (n, s) in [("Notes.txt", "hello\n"), ("Report.md", "# Report\n\nText with words.\n"), ("photo.jpg", "not a picture"), ("data.json", "{}"), (".secret.txt", "s"), ("Projects/one.rs", "fn"), ("Projects/deep/two.rs", "needle\n"), ("Music/song.mp3", "la")] {
        write(l.join(n), s);
    }
    write(r.join("Notes.txt"), "a different note");
    write(r.join("only-right.txt"), "r");
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("BIFOLD_SETTINGS", base.join("settings.json")) };
    // English, unless the caller wants to see another language.
    if std::env::var_os("BIFOLD_LANGUAGE").is_none() {
        unsafe { std::env::set_var("BIFOLD_LANGUAGE", "en") };
    }
    settings::load();
    settings::update(|s| {
        s.left.tabs = vec![folder(&l)];
        s.right.tabs = vec![folder(&r)];
    });
    SCRIPT.set(Some(Default::default()));
    if let Some(d) = shots.clone() {
        std::panic::set_hook(Box::new(move |p| {
            use std::io::Write;
            let _ = fs::OpenOptions::new().create(true).append(true).open(d.join("steps.txt")).and_then(|mut f| writeln!(f, "PANIC {p}"));
        }));
    }
    if let Some(d) = &shots {
        let _ = fs::create_dir_all(d);
        let _ = fs::remove_file(d.join("steps.txt"));
    }
    let mut t = Test { start: Instant::now(), passed: 0, log: String::new(), shots: shots.clone(), l, r };
    app::start();
    let a = app();
    settle();
    a.activate(0);
    let parts: [(&str, fn(&mut Test, &Rc<App>)); 14] = [("panels", Test::panels), ("tabs", Test::tabs), ("bars", Test::bars), ("files", Test::files), ("archives", Test::archives), ("tools", Test::tools), ("servers", Test::servers), ("found", Test::found), ("admin", Test::admin), ("look", Test::look), ("place", Test::place), ("addons", Test::addons), ("pane", Test::pane), ("updates", Test::updates)];
    for (name, f) in parts {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut t, &a))).is_err() {
            t.check(&format!("{name}: the program failed"), false);
        }
        // Answers that no dialog asked for
        let left = SCRIPT.with_borrow_mut(|s| s.as_mut().map_or(0, |s| std::mem::take(s).len()));
        if left > 0 {
            t.check(&format!("{name}: {left} dialogs did not appear"), false);
        }
    }
    let failed = t.log.lines().count();
    let text = format!("{}{} passed, {failed} failed\n", t.log, t.passed);
    print!("{text}");
    if let Some(d) = shots {
        let _ = fs::write(d.join("result.txt"), &text);
    }
    (failed > 0) as i32
}
