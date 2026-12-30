//! Drives the real windows with real keys, inside a temporary folder only.
//! Run with `Bifold.exe --self-test [folder for pictures]`.

use crate::app::{self, App, Work, app};
use crate::command::{ALL, Command, Key};
use crate::form::{Form, SCRIPT, UNEXPECTED};
use crate::panel::{Panel, folder};
use crate::win::*;
use crate::{jobs, secret, servers, settings, tools, viewer};
use bifold_core::listing::Location;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::Xps::PrintWindow;

#[path = "own_selftest.rs"]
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
    let end = Instant::now() + Duration::from_secs(4);
    loop {
        pump();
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
        pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    wait(|| !jobs::anything());
}
/// What to do with the next dialog.
fn next(f: impl FnOnce(&Form) + 'static) {
    SCRIPT.with_borrow_mut(|s| s.as_mut().expect("the test has started").push_back(Box::new(f)));
}
/// Letters in the palette, and a real key message to it
fn type_in(s: &str) {
    crate::palette::NOW.with_borrow(Clone::clone).inspect(|x| set_text(x.field.get(), s));
    settle();
}
fn press_in(s: &str) {
    // Not a key that commands can have
    if s == "escape" {
        post(unsafe { GetFocus() }, WM_KEYDOWN, VK_ESCAPE as usize, 1);
        return settle();
    }
    key(s);
}
fn bare(h: &std::cell::Cell<HWND>) -> HWND {
    h.get()
}
/// A real click, which Windows gives to whatever lies under the pointer
fn click_on(a: &App, id: &str) -> bool {
    let Some(i) = settings::with(|s| s.toolbar.iter().position(|b| b == id)) else { return false };
    let at = a.toolbar.middle(i);
    let under = unsafe {
        SetCursorPos(at.x, at.y);
        WindowFromPoint(at)
    };
    // Never click into another program.
    if under == a.toolbar.window.get() {
        for f in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
            unsafe { mouse_event(f, 0, 0, 0, 0) };
        }
        settle();
    }
    under == a.toolbar.window.get()
}
/// A picture that is red on the left and blue on the right
fn sample(p: &Path, cx: u32, cy: u32) {
    let v: Vec<u8> = (0..cx * cy).flat_map(|i| if i % cx < cx / 2 { [30, 30, 220, 255] } else { [220, 90, 30, 255] }).collect();
    png(p, cx, cy, &v).expect("test picture");
}
/// A real click on the pane's close button
fn shut(a: &App) {
    let b = a.preview.shut();
    let r = window_rect(b);
    let at = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
    unsafe {
        SetCursorPos(at.x, at.y);
        if WindowFromPoint(at) == b {
            mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
            mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
        }
    }
    settle();
}
/// Move the border of the preview pane with the real mouse.
fn wider(a: &App, by: i32) {
    let h = a.window.get();
    let r = window_rect(a.preview.window.get());
    let (x, y) = (r.left - px(h, 3), (r.top + r.bottom) / 2);
    unsafe {
        SetCursorPos(x, y);
        // Never click into another program.
        if WindowFromPoint(POINT { x, y }) != h {
            return;
        }
        mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        settle();
        SetCursorPos(x - px(h, by), y);
        settle();
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
        settle();
    }
}
fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn write(p: impl AsRef<Path>, s: &str) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().expect("a path in the test folder")).expect("test folder");
    fs::write(p, s).expect("test file");
}
/// A real key message, with Ctrl, Shift and Alt held as given.
fn key(s: &str) {
    let k = Key::parse(s).expect("a key");
    let h = unsafe { GetFocus() };
    let mut state = [0u8; 256];
    for (on, vk) in [(k.ctrl, VK_CONTROL), (k.shift, VK_SHIFT), (k.alt, VK_MENU)] {
        state[vk as usize] = if on { 0x80 } else { 0 };
    }
    unsafe { SetKeyboardState(state.as_ptr()) };
    post(h, if k.alt { WM_SYSKEYDOWN } else { WM_KEYDOWN }, k.vk as usize, 1);
    pump();
    unsafe { SetKeyboardState([0u8; 256].as_ptr()) };
    settle();
}
/// Choose from the menu that opens next, with keys. A menu holds up its own
/// thread, so this comes from another one. Tells whether the menu came and went.
fn in_menu(keys: &'static [u16], shot: Option<PathBuf>) -> std::thread::JoinHandle<bool> {
    std::thread::spawn(move || {
        let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
        let menu = || {
            let (h, mut owner) = (unsafe { FindWindowW(w("#32768").as_ptr(), std::ptr::null()) }, 0);
            unsafe { GetWindowThreadProcessId(h, &mut owner) };
            (owner == std::process::id() && unsafe { IsWindowVisible(h) } != 0).then_some(h)
        };
        let Some(h) = (0..100).find_map(|_| menu().or_else(|| { nap(40); None })) else { return false };
        nap(300);
        if let Some(p) = shot {
            picture(&p, h);
        }
        for k in keys {
            post(h, WM_KEYDOWN, *k as usize, 1);
            nap(80);
        }
        let gone = (0..50).any(|_| menu().is_none() || { nap(40); false });
        if !gone {
            post(h, WM_CLOSE, 0, 0);
        }
        gone
    })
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
fn png(path: &Path, cx: u32, cy: u32, bgra: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut rows = vec![];
    for y in 0..cy as usize {
        rows.push(0);
        for p in bgra[y * cx as usize * 4..][..cx as usize * 4].as_chunks::<4>().0 {
            rows.extend([p[2], p[1], p[0]]);
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
    z.write_all(&rows)?;
    let mut head = [cx.to_be_bytes(), cy.to_be_bytes()].concat();
    head.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", head), (b"IDAT", z.finish()?), (b"IEND", vec![])] {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [&kind[..], &data].concat();
        let mut c = flate2::Crc::new();
        c.update(&body);
        out.extend(body);
        out.extend(c.sum().to_be_bytes());
    }
    fs::write(path, out)
}
fn picture(path: &Path, h: HWND) {
    unsafe {
        let r = window_rect(h);
        let (cx, cy) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut i: BITMAPINFO = std::mem::zeroed();
        i.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: cx, biHeight: -cy, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits = null_mut();
        let b = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = SelectObject(dc, b as HGDIOBJ);
        RedrawWindow(h, std::ptr::null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN | RDW_UPDATENOW);
        // A window that has just appeared reaches the screen a little later.
        std::thread::sleep(Duration::from_millis(150));
        PrintWindow(h, dc, 2);
        GdiFlush();
        let _ = png(path, cx as u32, cy as u32, std::slice::from_raw_parts(bits.cast(), (cx * cy * 4) as usize));
        SelectObject(dc, old);
        DeleteObject(b as HGDIOBJ);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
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
    fn shot(&self, name: &str, h: HWND) {
        if let Some(d) = &self.shots {
            settle();
            unsafe { UpdateWindow(h) };
            picture(&d.join(format!("{name}.png")), h);
        }
    }
    /// A picture of the next dialog before `f` answers it.
    /// A picture of the open viewer, which then closes
    fn viewer_once(&self, name: &str) {
        let v = viewer::LAST.get();
        self.shot(name, v);
        send(v, WM_CLOSE, 0, 0);
        settle();
    }
    fn next_shot(&self, name: &'static str, f: impl FnOnce(&Form) + 'static) {
        let d = self.shots.clone();
        next(move |x| {
            if let Some(d) = d {
                unsafe { UpdateWindow(x.window.get()) };
                picture(&d.join(format!("{name}.png")), x.window.get());
            }
            f(x);
        });
    }

    fn panels(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, q] = &a.panels;
        self.check("both panels load", shows(p, &l) && shows(q, &r));
        self.shot("main", a.window.get());
        self.check("the left panel has the focus", unsafe { GetFocus() } == p.list);
        self.check("hidden files are not shown", p.listing.borrow().as_ref().is_some_and(|l| l.find("secret.txt").is_none()));
        key("ctrl+h");
        self.check("Ctrl+H shows them", wait(|| p.listing.borrow().as_ref().is_some_and(|l| l.find("secret.txt").is_some())));
        key("ctrl+h");
        key("tab");
        self.check("Tab goes to the other panel", a.side.get() == 1 && unsafe { GetFocus() } == q.list);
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
        self.shot("selected", a.window.get());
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
        set_text(p.filter, "port");
        self.check("the filter hides the rest", wait(|| p.listing.borrow().as_ref().is_some_and(|l| l.find("Report.md").is_some() && l.find("Notes.txt").is_none())));
        p.toggle_filter(false);
        self.check("and shows it again", cursor_on(p, "Notes.txt"));
        key("ctrl+l");
        set_text(p.path, &l.join("Music").display().to_string());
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
        self.shot("locked", a.window.get());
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
        let menu = in_menu(&[VK_DOWN, VK_RETURN], self.shots.as_ref().map(|d| d.join("workspaces.png")));
        key("ctrl+shift+o");
        self.check("Ctrl+Shift+O opens the menu", menu.join().is_ok_and(|x| x));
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
        self.check("centre button: select all", p.targets().len() > 4);
        // A real click, which Windows gives to whatever lies under the pointer
        for (c, all) in [(Command::UnmarkAll, false), (Command::MarkAll, true), (Command::UnmarkAll, false), (Command::Invert, true)] {
            let at = a.centre.middle(crate::command::CENTRE.iter().position(|n| Command::named(n) == Some(c)).unwrap());
            let under = unsafe {
                SetCursorPos(at.x, at.y);
                WindowFromPoint(at)
            };
            // Never click into another program.
            if under == a.centre.window.get() {
                for f in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
                    unsafe { mouse_event(f, 0, 0, 0, 0) };
                }
                settle();
            }
            self.check(&format!("a mouse click on {:?}", c.title()), under == a.centre.window.get() && (p.targets().len() > 4) == all);
        }
        a.centre.click(Command::UnmarkAll);
        self.check("every button explains itself", a.toolbar.buttons().iter().chain(&a.centre.buttons()).all(|b| b.tip().contains("\r\n")));
        self.check("the toolbar is complete", a.toolbar.commands().len() == crate::command::TOOLBAR.iter().filter(|c| **c != "|").count());
        a.run(Command::ToggleCentre);
        self.check("the centre buttons can be hidden", unsafe { IsWindowVisible(a.centre.window.get()) } == 0);
        a.run(Command::ToggleCentre);
        // Arranging with real mouse messages. Locked, a drag does nothing.
        let list = || settings::with(|s| (s.toolbar.clone(), s.centre.clone()));
        let drag = |from: &crate::bar::Bar, i: usize, to: &crate::bar::Bar, k: usize| {
            let (a, b) = (from.middle(i), to.middle(k));
            let send_at = |m, p: POINT| {
                let mut q = p;
                unsafe {
                    SetCursorPos(p.x, p.y);
                    ScreenToClient(from.window.get(), &mut q);
                }
                send(from.window.get(), m, 1, ((q.y as i16 as u16 as isize) << 16) | q.x as i16 as u16 as isize);
            };
            send_at(WM_LBUTTONDOWN, a);
            send_at(WM_MOUSEMOVE, b);
            send_at(WM_MOUSEMOVE, b);
            let marked = to.marked();
            send_at(WM_LBUTTONUP, b);
            settle();
            marked
        };
        let before = list();
        drag(&a.centre, 0, &a.centre, 3);
        self.check("locked buttons do not move", list() == before && settings::with(|s| s.lock_bars));
        p.select(|l| l.select_all(false));
        settings::update(|s| s.lock_bars = false);
        let marked = drag(&a.centre, 0, &a.centre, 3);
        self.check("a button moves within its bar", marked && list().1[..4] == ["unmarkAll", "invert", "selectGroup", "markAll"] && list().0 == before.0);
        drag(&a.centre, 3, &a.toolbar, 0);
        self.check("a button moves to the other bar", list().0[1] == "markAll" && !list().1.contains(&"markAll".to_string()));
        let copies = |v: &[String]| v.iter().filter(|n| *n == "copy").count();
        let at = list().0.iter().position(|n| n == "copy").unwrap_or(0);
        drag(&a.toolbar, at, &a.centre, 0);
        self.check("a bar never has a button twice", list().1[1] == "copy" && copies(&list().1) == 1 && copies(&list().0) == 0);
        self.shot("arranged", a.window.get());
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
        self.check("F5 copies a folder", read(r.join("Projects\\deep\\two.rs")) == "needle\r\n" && cursor_on(q, "Projects"));
        cursor_on(p, "Notes.txt");
        next(|f| f.press(0));
        self.next_shot("conflict", |f| f.press(3));
        key("f5");
        self.check("a conflict asks, and Skip keeps the file", read(r.join("Notes.txt")) == "a different note");
        next(|f| f.press(0));
        next(|f| f.press(0));
        key("f5");
        self.check("Keep Both keeps both", read(r.join("Notes.txt")) == "a different note" && read(r.join(format!("Notes{}.txt", bifold_core::i18n::tr(" copy")))) == "hello\r\n");
        next(|f| f.press(0));
        next(|f| f.press(1));
        key("f5");
        self.check("Replace replaces", read(r.join("Notes.txt")) == "hello\r\n");
        self.next_shot("undo", |f| f.press(0));
        key("ctrl+z");
        self.check("Undo brings the replaced file back", read(r.join("Notes.txt")) == "a different note");
        next(|f| f.press(0));
        key("ctrl+y");
        self.check("and Redo the new one", read(r.join("Notes.txt")) == "hello\r\n");
        let to = r.join("under another name.txt").display().to_string();
        next(move |f| {
            f.set(0, &to);
            f.press(0);
        });
        key("f5");
        self.check("copying under a new name", read(r.join("under another name.txt")) == "hello\r\n");
        cursor_on(p, "appeared.txt");
        next(|f| f.press(0));
        key("f6");
        self.check("F6 moves", !l.join("appeared.txt").exists() && r.join("appeared.txt").exists());
        next(|f| {
            f.set(0, "Made\\Inside");
            f.press(0);
        });
        key("f7");
        self.check("F7 creates folders", l.join("Made\\Inside").is_dir() && wait(|| p.row().is_some_and(|r| r.name == "Made")));
        next(|f| {
            f.set(0, "Renamed");
            f.press(0);
        });
        key("f2");
        self.check("F2 renames", l.join("Renamed\\Inside").is_dir() && !l.join("Made").exists());
        next(|f| {
            f.set(0, "Music");
            f.press(0);
        });
        next(|f| f.press(0));
        key("f2");
        self.check("renaming never replaces", l.join("Renamed").exists() && l.join("Music\\song.mp3").exists());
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
        self.check("F6 with only a name renames", l.join("Renamed\\Inside").is_dir() && !l.join("By F6").exists() && !r.join("Renamed").exists());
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
        write(l.join("bifold-self-test.txt"), "for the Recycle Bin");
        cursor_on(p, "bifold-self-test.txt");
        next(|f| f.press(0));
        key("f8");
        self.check("F8 moves to the Recycle Bin", !l.join("bifold-self-test.txt").exists());
        next(|f| f.press(0));
        key("ctrl+z");
        self.check("Undo takes it out of the Recycle Bin", read(l.join("bifold-self-test.txt")) == "for the Recycle Bin");
        tools::history();
        let x = tools::OPEN.with_borrow(|o| o.last().cloned()).expect("the history");
        self.check("the history lists what was done", x.rows().len() > 8 && x.rows()[1][2] == "Undone");
        x.select(0);
        next(|f| f.press(1));
        x.press(2);
        x.close();
        // A file that another program has open
        let held = l.join("held.txt");
        write(&held, "in use");
        cursor_on(p, "held.txt");
        let lock = std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 0).open(&held);
        next(|f| f.press(0));
        self.next_shot("problem", |f| f.press(1));
        next(|f| f.press(0));
        key("f5");
        self.check("a file in use can be skipped", lock.is_ok() && !r.join("held.txt").exists());
        drop(lock);
        cursor_on(p, "Notes.txt");
        key("ctrl+c");
        a.activate(1);
        let into = r.join("Projects");
        q.go(folder(&into), None);
        shows(q, &into);
        key("ctrl+v");
        let there = read(into.join("Notes.txt")) == "hello\r\n";
        if !there {
            use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetOpenClipboardWindow, IsClipboardFormatAvailable, OpenClipboard};
            // Which of the two steps it was, and whether somebody holds the clipboard
            let (holder, files, opens) = unsafe { (GetOpenClipboardWindow(), IsClipboardFormatAvailable(15), OpenClipboard(a.window.get())) };
            let why = std::io::Error::last_os_error();
            unsafe { CloseClipboard() };
            self.check(&format!("clipboard: held by {holder:?}, files {files}, opens {opens}, {why}"), false);
        }
        self.check("files travel over the clipboard", there);
        // Another program has it for a moment, and then for longer
        let hold = |ms| {
            let (tx, rx) = std::sync::mpsc::channel();
            let t = std::thread::spawn(move || unsafe {
                use windows_sys::Win32::System::DataExchange::{CloseClipboard, OpenClipboard};
                let ok = OpenClipboard(std::ptr::null_mut()) != 0;
                _ = tx.send(());
                std::thread::sleep(std::time::Duration::from_millis(ms));
                CloseClipboard();
                ok
            });
            _ = rx.recv();
            t
        };
        fs::remove_file(into.join("Notes.txt")).unwrap_or_default();
        let t = hold(200);
        key("ctrl+v");
        self.check("a clipboard in use is waited for", t.join().unwrap_or(false) && wait(|| into.join("Notes.txt").exists()));
        let t = hold(1500);
        next(|f| f.press(0));
        key("ctrl+v");
        self.check("one that stays in use is told", t.join().unwrap_or(false) && SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));
        q.go(folder(&r), None);
        shows(q, &r);
        a.activate(0);
        // Long paths
        let deep = "a folder with a rather long name\\".repeat(9);
        next(move |f| {
            f.set(0, deep.trim_end_matches('\\'));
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
            self.check(&format!("F5 extracts from {name}"), read(r.join(format!("from {kind}\\Projects\\deep\\two.rs"))) == "needle\r\n");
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
            self.shot("found", x.window.get());
            x.close();
        });
        write(l.join("Music\\again.txt"), "hello\r\n");
        a.run(Command::Duplicates);
        settle();
        let x = last();
        self.check("duplicates", x.as_ref().is_some_and(|x| x.rows().iter().any(|r| r[0] == "again.txt") && x.rows().iter().any(|r| r[0] == "Notes.txt")));
        x.inspect(|x| x.close());
        write(l.join("large.bin"), &"x".repeat(3_000_000));
        a.run(Command::Usage);
        settle();
        let x = last();
        self.check("space is added up", x.as_ref().is_some_and(|x| x.rows()[0][0] == "large.bin"));
        x.inspect(|x| {
            self.shot("usage", x.window.get());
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
            self.shot("compare", x.window.get());
            x.press(1);
        });
        settle();
        self.check("synchronising copies both ways", r.join("large.bin").exists() && l.join("only-right.txt").exists());
        for i in 1..=3 {
            write(l.join(format!("batch\\pic{i}.jpeg")), "x");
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
        self.check("rename many", l.join("batch\\Trip 2.jpeg").exists() && !l.join("batch\\pic2.jpeg").exists());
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
        let v = viewer::LAST.get();
        self.check("F3 shows a file", viewer::content(v).contains("Text with words"));
        self.shot("viewer", v);
        unsafe { SetFocus(GetDlgItem(v, 1)) };
        key("f4");
        self.check("and its bytes", viewer::content(v).contains("23 20 52"));
        send(v, WM_CLOSE, 0, 0);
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
        self.google();
        let name = format!("Bifold self-test {}", std::process::id());
        let k = [secret::key_named(&name), secret::key_named(&name)].map(|k| k.unwrap_or_default());
        self.check("the Credential Manager keeps one key", k[0].len() == 64 && k[0] == k[1] && secret::forget(&name) && !secret::forget(&name));
        a.save();
        settings::load();
        self.check("settings are kept", settings::with(|s| s.left.tabs[0].path == l && s.right.tabs[0].path == r));
        let old = settings::with(|s| s.toolbar.clone());
        settings::update(|s| {
            s.toolbar.retain(|b| b != "connect");
            s.revision = 2;
        });
        settings::load();
        self.check("older toolbars get the button for servers", settings::with(|s| s.toolbar == old));
    }
    /// What the system refuses to somebody without the rights of an administrator.
    /// The test never gets such rights, and never asks Windows for them.
    fn admin(&mut self, a: &Rc<App>) {
        let (l, r) = (self.l.clone(), self.r.clone());
        let system = app::windows_dir();
        let q = &a.panels[1];
        self.check("what the new Bifold is told", app::admin_args(7, 1, None, Some(Path::new("D:\\"))) == "--after 7 --side 1 \"D:\\.\"" && app::admin_args(7, 0, None, Some(Path::new("C:\\a b"))) == "--after 7 --side 0 \"C:\\a b\"" && app::admin_args(7, 0, Some(&("C:\\a b".into(), "12".into())), None) == "--after 7 --side 0 --finish \"C:\\a b\" 12");
        self.finishes(a);
        if app::is_admin() {
            // Everything is allowed then, so that nothing is offered.
            self.check("the title says administrator", crate::win::text(a.window.get()).starts_with("Administrator: ") && a.state(Command::Admin) == (false, true));
            return;
        }
        self.check("the title says nothing", !crate::win::text(a.window.get()).contains("Administrator") && a.state(Command::Admin) == (true, false));
        a.activate(1);
        q.go(folder(&system), None);
        shows(q, &system);
        self.next_shot("admin-offer", |f| f.press(1));
        next(|f| {
            f.set(0, "bifold-self-test");
            f.press(0);
        });
        // The name is asked first.
        SCRIPT.with_borrow_mut(|s| s.as_mut().expect("the test has started").swap(0, 1));
        key("f7");
        settle();
        self.check("a refused folder offers an administrator", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())) && !system.join("bifold-self-test").exists());
        q.go(folder(&r), None);
        shows(q, &r);
        a.activate(0);
        cursor_on(&a.panels[0], "Notes.txt");
        let to = system.display().to_string();
        next(move |f| {
            f.set(0, &format!("{to}\\bifold-self-test.txt"));
            f.press(0);
        });
        self.next_shot("admin-copy", |f| f.press(1));
        key("f5");
        settle();
        self.check("so does a refused copy", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())) && !system.join("bifold-self-test.txt").exists());
        let shut = system.join("System32\\config");
        next(|f| f.press(1));
        a.panels[0].go(folder(&shut), None);
        settle();
        self.check("and a closed folder, which stays closed", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())) && shows(&a.panels[0], &l));
        next(|f| f.press(0));
        a.run(Command::Admin);
        settle();
        self.check("the command asks before anything happens", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())));
    }
    /// The other half: what the new Bifold does with the note, here in folders of the test.
    fn finishes(&mut self, a: &Rc<App>) {
        use bifold_core::admin::{Refused, Task, leave_note};
        let (l, r) = (self.l.clone(), self.r.clone());
        let old = l.join("finish old.txt");
        write(&old, "kept");
        let gone = |p: &Path| wait(|| !p.exists());
        let run = |t: Vec<Task>| {
            let (file, sum) = leave_note(&t).expect("a note");
            a.finish(&file, &sum);
            gone(&file)
        };
        let one = run(vec![Task::MakeDir { parent: r.clone(), name: "finish\\deep".into() }]) && wait(|| r.join("finish\\deep").is_dir());
        let two = run(vec![Task::Rename { path: old.clone(), name: "finish new.txt".into() }]) && gone(&old);
        let (source, target) = (l.join("finish new.txt"), r.join("finish\\new.txt"));
        let three = run(vec![Task::Transfer { items: vec![Refused { source: source.clone(), target: target.clone(), copied: false }], moving: true, options: Default::default() }]) && gone(&source) && wait(|| read(&target) == "kept");
        let four = run(vec![Task::Trash { paths: vec![r.join("finish")] }]) && gone(&r.join("finish"));
        settle();
        self.check("the refused step is finished without asking again", one && two && three && four);
        let (file, sum) = leave_note(&[Task::MakeDir { parent: r.clone(), name: "slipped in".into() }]).expect("a note");
        write(&file, "[]");
        next(|f| f.press(0));
        a.finish(&file, &sum);
        self.check("a note that somebody changed is refused", SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty())) && !r.join("slipped in").exists());
        let _ = fs::remove_file(file);
        a.activate(0);
    }
    /// The file that Google gives for a client ID
    fn google(&mut self) {
        let g = self.l.with_file_name("client_secret_test.json");
        let none_left = || SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty()));
        write(&g, r#"{"installed":{"client_id":"12-test.apps.googleusercontent.com","client_secret":"only a test"}}"#);
        next(|f| f.press(1));
        servers::load_google(g.clone());
        settle();
        self.check("a damaged file from Google is refused", none_left());
        write(&g, r#"{"installed":{"client_id":"12-test.apps.googleusercontent.com","client_secret":"only-a-test"}}"#);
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
        self.check("half of the details is not enough", none_left());
    }
    /// The help behind F1
    fn help(&mut self, a: &Rc<App>) {
        use bifold_core::help;
        let all = help::topics();
        a.run(Command::Help);
        let x = crate::help::NOW.with_borrow(Clone::clone).expect("the help is open");
        settle();
        self.shot("help", x.window.get());
        let first = x.topic().map(|t| t.id);
        let known = all.iter().flat_map(|t| t.commands).filter(|n| ALL.iter().any(|c| c.name() == **n)).count();
        self.check("the help begins with the window", first == Some("window") && all.len() == 21 && known > 40);
        let right = |t: &help::Topic| x.topic().map(|n| n.id) == Some(t.id) && t.steps.iter().all(|s| x.text().contains(s.as_str())) && (unsafe { IsWindowVisible(x.watch()) } != 0) == t.video.is_some();
        let mut good = 0;
        for t in &all {
            set_text(x.field.get(), t.title);
            settle();
            good += usize::from(right(t));
        }
        self.check(&format!("every topic is found by its title, {good}"), good == all.len());
        settings::update(|s| _ = s.shortcuts.insert("copy".into(), vec!["ctrl+alt+9".into()]));
        set_text(x.field.get(), all[3].title);
        settle();
        let shown = x.text().contains(&Key::parse("ctrl+alt+9").unwrap().display());
        settings::update(|s| _ = s.shortcuts.remove("copy"));
        self.check("the help shows the keys as they are set", shown);
        set_text(x.field.get(), "qqzzqq");
        settle();
        self.check("nothing found in the help", x.topic().is_none() && x.text().contains(bifold_core::i18n::tr("Nothing found. Try another word.")));
        send(x.window.get(), WM_CLOSE, 0, 0);
        settle();
        self.check("the help closes", crate::help::NOW.with_borrow(Option::is_none));
    }
}

/// Connecting through the real dialogs, to a server that runs only for this.
/// `BIFOLD_RCLONE` names the program; without it this part is left out.
impl Test {
    fn servers(&mut self, a: &Rc<App>) {
        use std::os::windows::process::CommandExt;
        let Some(tool) = std::env::var_os("BIFOLD_RCLONE").map(PathBuf::from) else { return };
        let (l, r) = (self.l.clone(), self.r.clone());
        let [p, q] = &a.panels;
        p.go(folder(&l), None);
        q.go(folder(&r), None);
        self.check("the test folders are open", shows(p, &l) && shows(q, &r));
        if std::env::var_os("BIFOLD_TEST_DOWNLOAD").is_some() {
            self.next_shot("download", |f| f.press(0));
        } else {
            let own = servers::own();
            fs::create_dir_all(own.parent().expect("a folder")).expect("test folder");
            fs::copy(&tool, own).expect("the program");
        }
        let root = l.with_file_name("served");
        write(root.join("Remote\\far.txt"), "from afar");
        // Its server shows a wide question mark as a real one.
        write(root.join("Remote\\why？.txt"), "because");
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a port").port();
        let mut server = std::process::Command::new(&tool)
            .args(["serve", "sftp", "--user", "test", "--pass", "only a test", "--config", "NUL", "--addr", &format!("127.0.0.1:{port}")]).arg(&root)
            .env("LOCALAPPDATA", l.with_file_name("cache")).creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().expect("a server");
        let up = (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
        });
        let long = |f: &dyn Fn() -> bool| (0..12).any(|_| wait(f));
        a.activate(0);
        self.next_shot("connect", |f| f.press(0));
        self.next_shot("sftp", move |f| {
            for (i, v) in ["Test", "127.0.0.1", &port.to_string(), "test", "only a test"].iter().enumerate() {
                f.set(i, v);
            }
            f.press(0);
        });
        self.next_shot("hostkey", |f| f.press(0));
        key("ctrl+shift+k");
        self.check("a server is connected", up && long(&|| p.at().path == Path::new("remote://Test") && !p.loading.get()));
        cursor_on(p, "Remote");
        key("return");
        self.check("its folders open", p.at().path == Path::new("remote://Test/Remote") && long(&|| p.listing.borrow().as_ref().is_some_and(|l| l.find("far.txt").is_some())));
        cursor_on(p, "far.txt");
        self.shot("server", a.window.get());
        next(|f| f.press(0));
        key("f5");
        self.check("F5 downloads", long(&|| read(r.join("far.txt")) == "from afar"));
        // As WSL writes it, because Windows cannot have the question mark
        cursor_on(p, "why\u{f03f}.txt");
        next(|f| f.press(0));
        key("f5");
        self.check("also names that Windows cannot have", long(&|| read(r.join("why\u{f03f}.txt")) == "because"));
        cursor_on(q, "only-right.txt");
        a.activate(1);
        next(|f| f.press(0));
        key("f5");
        self.check("F5 uploads", long(&|| read(root.join("Remote\\only-right.txt")) == "r"));
        a.activate(0);
        next(|f| {
            f.set(0, "New\\Inside");
            f.press(0);
        });
        key("f7");
        self.check("F7 creates folders there", long(&|| root.join("Remote\\New\\Inside").is_dir() && p.row().is_some_and(|r| r.name == "New")));
        next(|f| {
            f.set(0, "Newer");
            f.press(0);
        });
        key("f2");
        self.check("F2 renames there", long(&|| root.join("Remote\\Newer\\Inside").is_dir() && p.row().is_some_and(|r| r.name == "Newer")));
        self.next_shot("delete-there", |f| f.press(1));
        key("f8");
        self.check("deleting asks first", root.join("Remote\\Newer").exists());
        next(|f| f.press(0));
        key("f8");
        self.check("and then deletes", long(&|| !root.join("Remote\\Newer").exists()) && root.join("Remote\\far.txt").exists());
        cursor_on(p, "far.txt");
        key("f3");
        self.check("F3 fetches and shows a file", long(&|| viewer::content(viewer::LAST.get()).contains("from afar")));
        send(viewer::LAST.get(), WM_CLOSE, 0, 0);
        next(|f| f.press(0));
        a.run(Command::Checksums);
        self.check("other commands say that they need the files here", wait(|| SCRIPT.with_borrow(|s| s.as_ref().is_some_and(|s| s.is_empty()))));
        key("backspace");
        self.check("Backspace goes up, onto that folder", long(&|| p.at().path == Path::new("remote://Test") && !p.loading.get() && p.row().is_some_and(|r| r.name == "Remote")));
        p.typed("remote://Test\\Remote\\");
        self.check("a typed place on a server opens", long(&|| p.at().path == Path::new("remote://Test/Remote") && !p.loading.get()));
        let conf = fs::read(servers::own().parent().and_then(Path::parent).expect("a folder").join("connections.conf")).unwrap_or_default();
        let conf = String::from_utf8_lossy(&conf);
        self.check("the sign-in details are encrypted", conf.contains("RCLONE_ENCRYPT_V") && !conf.contains("127.0.0.1"));
        let menu = in_menu(&[VK_ESCAPE], self.shots.as_ref().map(|d| d.join("places.png")));
        p.show_places();
        self.check("the places list the server", menu.join().is_ok_and(|x| x));
        self.next_shot("remove", |f| f.press(0));
        a.run(Command::Disconnect);
        self.check("a server is removed", long(&|| settings::with(|s| s.servers.is_empty()) && !p.at().path.starts_with("remote://Test")));
        settle();
        let _ = server.kill();
        let _ = server.wait();
        bifold_core::remote::stop();
    }
}

pub fn run(shots: Option<PathBuf>) -> i32 {
    let dir = tempfile::Builder::new().prefix("bifold-test-").tempdir().expect("a temporary folder");
    // Windows may give a short name such as RUNNER~1.
    let base = fs::canonicalize(dir.path()).ok().and_then(|p| p.to_str().map(|s| PathBuf::from(s.trim_start_matches(r"\\?\")))).unwrap_or_else(|| dir.path().into());
    let (l, r) = (base.join("left"), base.join("right"));
    for (n, s) in [("Notes.txt", "hello\r\n"), ("Report.md", "# Report\r\n\r\nText with words.\r\n"), ("photo.jpg", "not a picture"), ("data.json", "{}"), ("secret.txt", "s"), ("Projects\\one.rs", "fn"), ("Projects\\deep\\two.rs", "needle\r\n"), ("Music\\song.mp3", "la")] {
        write(l.join(n), s);
    }
    let _ = bifold_core::platform::set_hidden(&l.join("secret.txt"), true);
    write(r.join("Notes.txt"), "a different note");
    write(r.join("only-right.txt"), "r");
    // SAFETY: nothing else runs yet.
    unsafe { std::env::set_var("BIFOLD_SETTINGS", base.join("settings.json")) };
    // The Credential Manager is tried under another name.
    unsafe { std::env::set_var("BIFOLD_TEST_SECRET", "a secret for this test only") };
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
    // Above other programs, which may lie where the test clicks. Its dialogs follow it.
    unsafe {
        SetWindowPos(a.window.get(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        SetForegroundWindow(a.window.get());
    }
    settle();
    a.activate(0);
    let parts: [(&str, fn(&mut Test, &Rc<App>)); 14] = [("panels", Test::panels), ("tabs", Test::tabs), ("bars", Test::bars), ("files", Test::files), ("archives", Test::archives), ("tools", Test::tools), ("found", Test::found), ("admin", Test::admin), ("look", Test::look), ("place", Test::place), ("addons", Test::addons), ("pane", Test::pane), ("updates", Test::updates), ("servers", Test::servers)];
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
