//! Shows the file under the cursor beside the panels.

use crate::app::app;
use crate::bar::{paint, shrink};
use crate::jobs::{self, HWND2, Show};
use crate::peek::{self, Content, Subject};
use crate::settings;
use crate::win::*;
use bifold_core::i18n::tr;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::UI::Shell::{SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY};
use windows_sys::core::{GUID, HRESULT};

pub const LEAST: i32 = 200;
const NAME: usize = 1;
const TEXT: usize = 2;
const SHUT: usize = 3;
const REST: usize = 1;

/// Blue, green, red and how opaque, with the colours multiplied by that
pub struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Note,
    Text,
    Picture,
}
pub struct Pane {
    pub window: Cell<HWND>,
    /// Name, line below it, close button, note, text
    parts: Cell<[HWND; 5]>,
    kind: Cell<Kind>,
    on: Cell<bool>,
    picture: RefCell<Option<Picture>>,
    /// The picture as large as it was last drawn
    fitted: RefCell<Option<Picture>>,
    now: RefCell<Subject>,
    close: Box<dyn Fn()>,
}
struct Shell(Rc<Pane>);
impl Handler for Shell {
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        self.0.message(h, m, w, l)
    }
}
impl Pane {
    pub fn new(parent: HWND, close: impl Fn() + 'static) -> Rc<Pane> {
        let p = Rc::new(Pane {
            window: Cell::new(null_mut()), parts: Cell::new([null_mut(); 5]), kind: Cell::new(Kind::Note), on: Cell::new(false), picture: RefCell::default(), fitted: RefCell::default(),
            now: RefCell::default(), close: Box::new(close),
        });
        let h = open(Rc::new(Shell(p.clone())), tr("Preview Pane"), WS_CHILD, WS_EX_CONTROLPARENT, parent, (10, 10));
        let line = |id| create("STATIC", "", SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, id);
        let (name, info) = (line(NAME), line(0));
        let shut = create("BUTTON", "✕", BS_FLAT as u32, 0, h, SHUT);
        let note = create("STATIC", "", SS_NOPREFIX | 1, 0, h, 0);
        let text = create("EDIT", "", WS_VSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32, WS_EX_CLIENTEDGE, h, TEXT);
        send(text, EM_SETLIMITTEXT, 0x7fff_fffe, 0);
        p.window.set(h);
        p.parts.set([name, info, shut, note, text]);
        p.head(&Subject::default());
        p
    }
    pub fn text(&self) -> HWND {
        self.parts.get()[4]
    }
    pub fn show(&self, on: bool) {
        if self.on.replace(on) == on {
            return;
        }
        show(self.window.get(), on);
        if on {
            return self.follow();
        }
        // Nothing is read while the pane is hidden.
        if unsafe { GetFocus() } == self.text() {
            focus(app().panel().list);
        }
        self.head(&Subject::default());
        self.now.take();
    }
    pub fn widen(&self, width: i32) {
        settings::change(|s| s.preview_width = width.clamp(LEAST, 4000));
    }
    /// The cursor or the folder has changed. Walking quickly through a list
    /// reads nothing until the cursor rests.
    pub fn follow(&self) {
        if self.on.get() {
            // Again from the beginning, if it was running
            unsafe { SetTimer(self.window.get(), REST, 120, None) };
        }
    }
    fn head(&self, s: &Subject) {
        let p = self.parts.get();
        set_text(p[0], &s.name);
        redraw(p[0]);
        set_text(p[1], &s.info(false));
        if let Some(n) = s.note() {
            self.say(n);
        }
    }
    fn look(&self) {
        let a = app();
        // A panel that is still reading tells again when it has finished.
        if !self.on.get() || a.panel().loading.get() {
            return;
        }
        let s = Subject::of(a.panel());
        if *self.now.borrow() == s {
            return;
        }
        self.now.replace(s.clone());
        self.head(&s);
        let Some(file) = s.file.clone() else { return };
        let r = client(self.window.get());
        let size = r.right.max(r.bottom).clamp(512, 2048);
        jobs::run("", Show { owner: HWND2(a.window.get()), quiet: true, ..Show::default() }, move |_| Ok(peek::read(&file, |p| picture(p, size))), move |r| {
            let a = app();
            let me = &a.preview;
            // The cursor may be somewhere else by now.
            if *me.now.borrow() != s {
                return;
            }
            match r {
                Ok(Content::Picture(p)) => {
                    me.picture.replace(Some(p));
                    me.fitted.take();
                    me.turn(Kind::Picture);
                }
                Ok(Content::Text(t, more)) => {
                    unsafe { SetWindowTextW(me.text(), w(&t.replace('\n', "\r\n")).as_ptr()) };
                    set_text(me.parts.get()[1], &me.now.borrow().info(more));
                    me.turn(Kind::Text);
                }
                Ok(Content::Note(s)) => me.say(&s),
                Err(e) => me.say(&e.to_string()),
            }
        });
    }
    /// The font or colours have changed.
    pub fn dress(&self) {
        self.layout();
    }
    fn say(&self, s: &str) {
        set_text(self.parts.get()[3], s);
        self.turn(Kind::Note);
    }
    /// Show one kind of content and let go of the others.
    fn turn(&self, kind: Kind) {
        self.kind.set(kind);
        if kind != Kind::Text {
            set_text(self.text(), "");
        }
        if kind != Kind::Picture {
            self.picture.take();
            self.fitted.take();
        }
        self.layout();
    }
    fn layout(&self) {
        let h = self.window.get();
        let [name, info, shut, note, text] = self.parts.get();
        if text.is_null() {
            return;
        }
        let (r, p) = (client(h), |v| px(h, v));
        send(name, WM_SETFONT, heavy(h) as usize, 0);
        send(text, WM_SETFONT, font(h, true) as usize, 0);
        let wide = r.right - p(8);
        place(name, p(4), p(5), wide - p(28), p(19));
        place(info, p(4), p(25), wide - p(28), p(18));
        place(shut, r.right - p(28), p(4), p(24), p(22));
        let area = self.area();
        let high = text_height(h, &crate::win::text(note), area.right - area.left - p(16));
        place(note, area.left + p(8), ((area.top + area.bottom - high) / 2).max(area.top), area.right - area.left - p(16), high);
        place(text, area.left, area.top, area.right - area.left, area.bottom - area.top);
        show(note, self.kind.get() == Kind::Note);
        show(text, self.kind.get() == Kind::Text);
        redraw(h);
    }
    /// Where the content goes
    fn area(&self) -> RECT {
        let h = self.window.get();
        let r = client(h);
        RECT { left: px(h, 2), top: px(h, 50), right: r.right - px(h, 6), bottom: r.bottom - px(h, 6) }
    }
    fn draw(&self, dc: HDC) {
        let x = self.picture.borrow();
        let Some(p) = x.as_ref() else { return };
        let a = self.area();
        let (cx, cy) = ((a.right - a.left).max(1) as f64, (a.bottom - a.top).max(1) as f64);
        // Smaller where it must be, but never larger than it is
        let k = (cx / p.width as f64).min(cy / p.height as f64).min(1.0);
        let new = ((p.width as f64 * k).round().max(1.0) as usize, (p.height as f64 * k).round().max(1.0) as usize);
        let mut f = self.fitted.borrow_mut();
        if f.as_ref().is_none_or(|f| (f.width, f.height) != new) {
            *f = Some(Picture { width: new.0, height: new.1, pixels: if k < 1.0 { shrink(&p.pixels, (p.width, p.height), new) } else { p.pixels.clone() } });
        }
        let Some(f) = f.as_ref() else { return };
        let (w, h) = (f.width as i32, f.height as i32);
        paint(dc, &f.pixels, (w, h), ((a.left + a.right - w) / 2, (a.top + a.bottom - h) / 2, w, h), 255);
    }
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        match m {
            WM_SIZE => self.layout(),
            WM_TIMER => {
                unsafe { KillTimer(h, w) };
                self.look();
            }
            WM_PAINT => unsafe {
                let mut p: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(h, &mut p);
                self.draw(dc);
                EndPaint(h, &p);
            },
            WM_PRINTCLIENT => {
                self.draw(w as HDC);
                return None;
            }
            WM_COMMAND if w & 0xffff == SHUT => {
                focus(app().panel().list);
                (self.close)();
            }
            WM_CTLCOLORSTATIC if l as HWND == self.text() && let Some(c) = crate::settings::with(|s| s.look.shown()) => {
                return Some(paper(w as HDC, c.text, c.back));
            },
            // White like a page, though it cannot be edited
            WM_CTLCOLORSTATIC if l as HWND == self.text() => unsafe {
                SetBkColor(w as HDC, GetSysColor(COLOR_WINDOW));
                return Some(GetSysColorBrush(COLOR_WINDOW) as isize);
            },
            WM_CTLCOLORSTATIC if l as HWND == self.parts.get()[0] && self.now.borrow().odd => unsafe {
                SetTextColor(w as HDC, rgb(200, 24, 24));
                SetBkColor(w as HDC, GetSysColor(COLOR_BTNFACE));
                return Some(GetSysColorBrush(COLOR_BTNFACE) as isize);
            },
            _ => return None,
        }
        Some(0)
    }

    // --------------------------------------------------------- for the tests

    pub fn shut(&self) -> HWND {
        self.parts.get()[2]
    }
    pub fn path(&self) -> String {
        self.now.borrow().path.clone()
    }
    pub fn head_text(&self) -> (String, String, bool) {
        let p = self.parts.get();
        (text(p[0]), text(p[1]), self.now.borrow().odd)
    }
    /// The text or the note that is shown
    pub fn content(&self) -> String {
        match self.kind.get() {
            Kind::Note => text(self.parts.get()[3]),
            Kind::Text => text(self.text()).replace("\r\n", "\n"),
            Kind::Picture => String::new(),
        }
    }
    pub fn width(&self) -> i32 {
        let h = self.window.get();
        if self.on.get() { client(h).right * 96 / px(h, 96) } else { 0 }
    }
    /// Width and height of the picture that is shown
    pub fn size(&self) -> Option<(i32, i32)> {
        self.picture.borrow().as_ref().map(|p| (p.width as i32, p.height as i32))
    }
}

/// The start of what Windows calls IShellItemImageFactory
#[repr(C)]
struct Factory {
    query: usize,
    add: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    image: unsafe extern "system" fn(*mut c_void, SIZE, i32, *mut HBITMAP) -> HRESULT,
}
const FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);

/// The picture that Explorer would show for a file, which works for every kind
/// of file that Windows knows how to draw. Never just an icon.
fn picture(p: &Path, size: i32) -> Option<Picture> {
    // SAFETY: the thread is this one's own; what is received is given back, and
    // the table of functions is the documented one.
    unsafe {
        let ready = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let (mut x, mut b): (*mut c_void, HBITMAP) = (null_mut(), null_mut());
        if SHCreateItemFromParsingName(wide_path(p).as_ptr(), null_mut(), &FACTORY, &mut x) >= 0 && !x.is_null() {
            let f = &**x.cast::<*const Factory>();
            if (f.image)(x, SIZE { cx: size, cy: size }, SIIGBF_THUMBNAILONLY, &mut b) < 0 {
                b = null_mut();
            }
            (f.release)(x);
        }
        let r = if b.is_null() { None } else { pixels(b) };
        DeleteObject(b as HGDIOBJ);
        if ready {
            CoUninitialize();
        }
        r
    }
}
unsafe fn pixels(b: HBITMAP) -> Option<Picture> {
    unsafe {
        let mut m: BITMAP = std::mem::zeroed();
        GetObjectW(b as HGDIOBJ, size_of::<BITMAP>() as i32, (&raw mut m).cast());
        let (cx, cy) = (m.bmWidth, m.bmHeight.abs());
        if !(1..=8192).contains(&cx) || !(1..=8192).contains(&cy) {
            return None;
        }
        let mut i: BITMAPINFO = std::mem::zeroed();
        i.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: cx, biHeight: -cy, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut v = vec![0u8; (cx * cy * 4) as usize];
        let dc = GetDC(null_mut());
        let n = GetDIBits(dc, b, 0, cy as u32, v.as_mut_ptr().cast(), &mut i, DIB_RGB_COLORS);
        ReleaseDC(null_mut(), dc);
        if n != cy {
            return None;
        }
        // Many pictures say nothing about transparency, which is 0 here.
        if v.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            v.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        }
        Some(Picture { width: cx as usize, height: cy as usize, pixels: v })
    }
}
