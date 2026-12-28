//! Looks at a file as text or as bytes, a page at a time, without changing it.

use bifold_core::i18n::tr;
use bifold_core::t;
use crate::app::{app, shell};
use crate::form::{self, tell};
use crate::format::bytes;
use crate::win::*;
use bifold_core::view::{self, Page};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const PAGE: usize = 512 * 1024;
const ROWS: usize = 8192;
const ENCODINGS: [&str; 7] = ["Automatic", "UTF-8", "UTF-16LE", "UTF-16BE", "windows-1252", "windows-1251", "Shift_JIS"];

struct Viewer {
    path: PathBuf,
    text: HWND,
    parts: [HWND; 7],
    status: HWND,
    hex: Cell<bool>,
    offset: Cell<u64>,
    next: Cell<u64>,
    size: Cell<u64>,
    last: RefCell<String>,
}
struct Shell(RefCell<Option<Rc<Viewer>>>);
impl Handler for Shell {
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        self.0.borrow().clone()?.message(h, m, w, l)
    }
    fn key(&self, h: HWND, m: &MSG) -> bool {
        let Some(v) = self.0.borrow().clone() else { return false };
        if m.message != WM_KEYDOWN {
            return false;
        }
        match m.wParam as u16 {
            VK_ESCAPE | VK_F3 if !held(VK_SHIFT) => post(h, WM_CLOSE, 0, 0),
            VK_F4 => v.toggle(),
            0x46 if held(VK_CONTROL) => v.find(h, false),
            VK_F7 => v.find(h, false),
            VK_F3 => v.find(h, true),
            VK_NEXT if held(VK_CONTROL) => v.turn(1),
            VK_PRIOR if held(VK_CONTROL) => v.turn(-1),
            _ => return false,
        }
        true
    }
}
thread_local! { pub static LAST: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) }; }

pub fn show(p: &Path) {
    let probe = match view::probe(p) {
        Ok(x) => x,
        Err(e) => return tell(app().window.get(), "The file cannot be shown", &e.to_string()),
    };
    let s = Rc::new(Shell(RefCell::new(None)));
    let h = open(s.clone(), &format!("{} – Bifold", p.file_name().unwrap_or_default().to_string_lossy()), WS_OVERLAPPEDWINDOW, WS_EX_CONTROLPARENT, app().window.get(), (860, 620));
    let b = |t, id| create("BUTTON", tr(t), WS_TABSTOP, 0, h, id);
    let mode = b("Bytes", 10);
    let find = b("Find…", 11);
    let (back, on) = (b("◀ Previous Part", 12), b("Next Part ▶", 13));
    let program = b("Open in Program", 14);
    let encoding = create("COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0, h, 15);
    for e in ENCODINGS {
        send(encoding, CB_ADDSTRING, 0, w(tr(e)).as_ptr() as isize);
    }
    send(encoding, CB_SETCURSEL, 0, 0);
    let wrap = create("BUTTON", tr("Open in Panel"), WS_TABSTOP, 0, h, 16);
    let t = create("EDIT", "", WS_TABSTOP | WS_VSCROLL | WS_HSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | ES_AUTOHSCROLL | ES_NOHIDESEL) as u32, WS_EX_CLIENTEDGE, h, 1);
    send(t, WM_SETFONT, font(h, true) as usize, 1);
    send(t, EM_SETLIMITTEXT, 0x7fff_fffe, 0);
    let status = create("STATIC", "", SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0);
    let v = Rc::new(Viewer { path: p.into(), text: t, parts: [mode, find, back, on, encoding, program, wrap], status, hex: Cell::new(probe.binary), offset: Cell::new(0), next: Cell::new(0), size: Cell::new(probe.size), last: RefCell::default() });
    s.0.replace(Some(v.clone()));
    v.load();
    v.layout(h);
    crate::win::show(h, true);
    focus(t);
    send(t, EM_SETSEL, 0, 0);
    LAST.set(h);
}
pub fn content(h: HWND) -> String {
    text(unsafe { GetDlgItem(h, 1) })
}
impl Viewer {
    fn load(&self) {
        let r = if self.hex.get() {
            view::hex(&self.path, self.offset.get(), ROWS)
        } else {
            let e = send(self.parts[4], CB_GETCURSEL, 0, 0).max(0) as usize;
            view::text(&self.path, self.offset.get(), PAGE, (e > 0).then(|| ENCODINGS[e]))
        };
        match r {
            Ok(Page { text: t, offset, next, size, encoding }) => {
                self.offset.set(offset);
                self.next.set(next);
                self.size.set(size);
                // The control needs both characters at the end of a line, and stops at a zero.
                let t = t.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n").replace('\0', "\u{2400}");
                unsafe { SetWindowTextW(self.text, w(&t).as_ptr()) };
                let part = if next < size || offset > 0 { t!("  ·  part {} to {}", bytes(offset), bytes(next)) } else { String::new() };
                set_text(self.status, &format!("{}  ·  {}{part}", bytes(size), if self.hex.get() { tr("bytes") } else { &encoding }));
            }
            Err(e) => set_text(self.status, &e.to_string()),
        }
        set_text(self.parts[0], tr(if self.hex.get() { "Text" } else { "Bytes" }));
        enable(self.parts[2], self.offset.get() > 0);
        enable(self.parts[3], self.next.get() < self.size.get());
        enable(self.parts[4], !self.hex.get());
    }
    fn layout(&self, h: HWND) {
        let (r, p) = (client(h), |v| px(h, v));
        let mut x = p(8);
        for b in self.parts {
            let n = if b == self.parts[4] { p(120) } else { text_width(h, &text(b)) + p(24) };
            place(b, x, p(7), n, if b == self.parts[4] { p(300) } else { p(26) });
            x += n + p(6);
        }
        place(self.text, 0, p(40), r.right, r.bottom - p(64));
        place(self.status, p(8), r.bottom - p(20), r.right - p(16), p(18));
        redraw(h);
    }
    fn toggle(&self) {
        self.hex.set(!self.hex.get());
        self.offset.set(0);
        self.load();
        focus(self.text);
    }
    fn turn(&self, by: i64) {
        let size = if self.hex.get() { ROWS as u64 * 16 } else { PAGE as u64 };
        let to = if by > 0 { self.next.get() } else { self.offset.get().saturating_sub(size) };
        if to < self.size.get() && to != self.offset.get() {
            self.offset.set(to);
            self.load();
        }
    }
    /// Look for text from the cursor on, and through the parts that follow.
    fn find(&self, h: HWND, again: bool) {
        if !again || self.last.borrow().is_empty() {
            let Some(a) = form::ask(h, "Find", "", vec![form::text("Text:", self.last.borrow().as_str())], &["Find", "Cancel"]) else { return };
            self.last.replace(a.text(0).into());
        }
        let what: Vec<u16> = self.last.borrow().to_lowercase().encode_utf16().collect();
        if what.is_empty() {
            return;
        }
        let start = self.offset.get();
        let (mut a, mut b) = (0u32, 0u32);
        send(self.text, EM_GETSEL, &raw mut a as usize, &raw mut b as isize);
        let mut from = b as usize;
        loop {
            // Letter by letter, so that positions stay those of the control
            let t: Vec<u16> = text(self.text).encode_utf16().map(|c| char::from_u32(c as u32).and_then(|c| c.to_lowercase().next()).filter(|c| (*c as u32) < 0x10000).map_or(c, |c| c as u16)).collect();
            if let Some(i) = t.get(from..).and_then(|t| t.windows(what.len()).position(|x| x == what)) {
                send(self.text, EM_SETSEL, from + i, (from + i + what.len()) as isize);
                send(self.text, EM_SCROLLCARET, 0, 0);
                focus(self.text);
                return;
            }
            if self.next.get() >= self.size.get() {
                break;
            }
            from = 0;
            self.turn(1);
        }
        self.offset.set(start);
        self.load();
        tell(h, "Nothing more was found", &t!("“{}”", self.last.borrow()));
    }
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        match m {
            WM_SIZE => self.layout(h),
            WM_COMMAND => match (w & 0xffff, w >> 16) {
                (10, _) => self.toggle(),
                (11, _) => self.find(h, false),
                (12, _) => self.turn(-1),
                (13, _) => self.turn(1),
                (14, _) => {
                    shell("open", &self.path.display().to_string(), "", self.path.parent().unwrap_or(&self.path));
                }
                (16, _) => {
                    let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned());
                    app().panel().go(crate::panel::folder(self.path.parent().unwrap_or(&self.path)), name);
                    unsafe { SetForegroundWindow(app().window.get()) };
                }
                (15, n) if n == CBN_SELCHANGE as usize => {
                    self.offset.set(0);
                    self.load();
                }
                _ => return None,
            },
            WM_CTLCOLORSTATIC if l as HWND == self.text && let Some(c) = crate::settings::with(|s| s.look.shown()) => {
                return Some(paper(w as HDC, c.text, c.back));
            },
            // White like a page, though it cannot be edited
            WM_CTLCOLORSTATIC if l as HWND == self.text => unsafe {
                SetBkColor(w as HDC, GetSysColor(COLOR_WINDOW));
                return Some(GetSysColorBrush(COLOR_WINDOW) as isize);
            },
            WM_SETFOCUS => focus(self.text),
            _ => return None,
        }
        Some(0)
    }
}
