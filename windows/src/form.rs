//! Questions to the person: a title, a message, some fields and buttons.

use bifold_core::i18n::tr;
use bifold_core::look;
use crate::win::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::rc::Rc;

/// The window that a question belongs to.
pub type Owner = HWND;
pub enum Field {
    Text { label: &'static str, value: String, secret: bool },
    /// A program, with a button to look for it
    Program { label: &'static str, value: String },
    /// Something to do on a page of the web, with a button that opens it
    Step { text: String, url: &'static str },
    /// A remark across the whole width
    Note(String),
    /// Text to read, in letters of equal width
    Report(String),
    Check { label: String, on: bool },
    Choice { label: &'static str, items: Vec<String>, at: usize },
    /// Written "#rrggbb", with a button for the system's palette
    Colour { label: &'static str, value: String },
    /// With a button to look for it
    Folder { label: &'static str, value: String },
}
pub fn text(label: &'static str, value: impl Into<String>) -> Field {
    Field::Text { label: tr(label), value: value.into(), secret: false }
}
pub fn check(label: &str, on: bool) -> Field {
    Field::Check { label: tr(label).into(), on }
}
pub fn choice(label: &'static str, items: &[&str], at: usize) -> Field {
    Field::Choice { label: tr(label), items: items.iter().map(|s| tr(s).into()).collect(), at }
}
/// The pressed button and the content of every field.
pub struct Answer {
    pub button: usize,
    values: Vec<String>,
}
impl Answer {
    pub fn text(&self, i: usize) -> &str {
        &self.values[i]
    }
    pub fn on(&self, i: usize) -> bool {
        self.values[i] == "1"
    }
    pub fn at(&self, i: usize) -> usize {
        self.values[i].parse().unwrap_or(0)
    }
}

pub struct Form {
    pub title: String,
    pub message: String,
    pub window: Cell<HWND>,
    fields: RefCell<Vec<(HWND, u8)>>,
    links: RefCell<Vec<&'static str>>,
    buttons: Vec<(String, usize)>,
    done: Cell<Option<usize>>,
    follow: Option<Follow>,
}
/// Told the number of a choice that has changed
pub type Follow = Box<dyn Fn(&Form, usize)>;
type Script = Box<dyn FnOnce(&Form)>;
thread_local! {
    /// Set by the self-test: what to do with the dialogs that will come.
    pub static SCRIPT: RefCell<Option<VecDeque<Script>>> = const { RefCell::new(None) };
    pub static UNEXPECTED: RefCell<Vec<String>> = RefCell::default();
}
const RUN_SCRIPT: u32 = WM_APP + 90;

const BROWSE: usize = 300;
const LINK: usize = 400;
const PALETTE: usize = 500;
const FOLDER: usize = 600;
impl Form {
    pub fn set(&self, i: usize, v: &str) {
        let (h, kind) = self.fields.borrow()[i];
        match kind {
            0 | 4 => set_text(h, v),
            3 => {}
            1 => _ = send(h, BM_SETCHECK, (v == "1") as usize, 0),
            _ => {
                send(h, CB_SETCURSEL, v.parse().unwrap_or(0), 0);
                self.changed(h);
            }
        }
    }
    fn changed(&self, h: HWND) {
        let i = self.fields.borrow().iter().position(|f| f.0 == h);
        if let (Some(f), Some(i)) = (&self.follow, i) {
            f(self, i);
        }
    }
    fn colour(&self, h: HWND) -> Option<look::Rgb> {
        self.fields.borrow().iter().any(|f| f.0 == h && f.1 == 4).then(|| look::parse(&crate::win::text(h)))?
    }
    pub fn press(&self, i: usize) {
        self.done.set(Some(self.buttons[i].1));
    }
    /// For the self-test
    pub fn value(&self, i: usize) -> String {
        self.values()[i].clone()
    }
    fn values(&self) -> Vec<String> {
        self.fields.borrow().iter().map(|(h, kind)| match kind {
            0 | 4 => crate::win::text(*h),
            1 => (send(*h, BM_GETCHECK, 0, 0) as usize).to_string(),
            3 => String::new(),
            _ => send(*h, CB_GETCURSEL, 0, 0).max(0).to_string(),
        }).collect()
    }
}
impl Handler for Form {
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        match m {
            WM_COMMAND if w >> 16 == BN_CLICKED as usize && self.buttons.iter().any(|b| b.1 == w & 0xffff) => self.done.set(Some(w & 0xffff)),
            WM_COMMAND if w >> 16 == BN_CLICKED as usize && (BROWSE..BROWSE + 99).contains(&(w & 0xffff)) => {
                let field = self.fields.borrow().get((w & 0xffff) - BROWSE).map(|f| f.0);
                if let (Some(e), Some(p)) = (field, choose_file(h, tr("Programs"), "*.exe;*.com;*.bat;*.cmd")) {
                    set_text(e, &p);
                    focus(e);
                }
            }
            WM_COMMAND if w >> 16 == BN_CLICKED as usize && (LINK..LINK + 99).contains(&(w & 0xffff)) => {
                let url = self.links.borrow().get((w & 0xffff) - LINK).copied();
                url.inspect(|u| _ = crate::app::shell("open", u, "", &crate::app::home()));
            }
            WM_COMMAND if w >> 16 == BN_CLICKED as usize && (PALETTE..PALETTE + 99).contains(&(w & 0xffff)) => {
                let field = self.fields.borrow().get((w & 0xffff) - PALETTE).map(|f| f.0);
                if let Some(e) = field && let Some(c) = choose_colour(h, self.colour(e).unwrap_or([255; 3])) {
                    set_text(e, &look::write(c));
                }
            }
            WM_COMMAND if w >> 16 == BN_CLICKED as usize && (FOLDER..FOLDER + 99).contains(&(w & 0xffff)) => {
                let field = self.fields.borrow().get((w & 0xffff) - FOLDER).map(|f| f.0);
                if let (Some(e), Some(p)) = (field, choose_folder(h)) {
                    set_text(e, &p);
                    focus(e);
                }
            }
            WM_COMMAND if l != 0 && w >> 16 == CBN_SELCHANGE as usize => self.changed(l as HWND),
            // A colour is shown as what it is.
            WM_COMMAND if l != 0 && w >> 16 == EN_CHANGE as usize => redraw(l as HWND),
            WM_CTLCOLOREDIT => return self.colour(l as HWND).map(|c| {
                let ink = if look::contrast(c, [0; 3]) > look::contrast(c, [255; 3]) { [0; 3] } else { [255; 3] };
                paper(w as HDC, ink, c)
            }),
            WM_COMMAND if w == IDCANCEL as usize => self.done.set(Some(IDCANCEL as usize)),
            WM_CLOSE => self.done.set(Some(IDCANCEL as usize)),
            DM_GETDEFID => return Some((DC_HASDEFID as isize) << 16 | IDOK as isize),
            RUN_SCRIPT => {
                let next = SCRIPT.with_borrow_mut(|s| s.as_mut().and_then(|s| s.pop_front()));
                match next {
                    Some(f) => f(self),
                    None => {
                        UNEXPECTED.with_borrow_mut(|u| u.push(format!("{}: {}", self.title, self.message)));
                        self.done.set(Some(IDCANCEL as usize));
                    }
                }
                post(h, WM_NULL, 0, 0);
            }
            _ => return None,
        }
        Some(0)
    }
}
thread_local!(static OPEN: Cell<usize> = const { Cell::new(0) });
struct Open;
impl Open {
    fn new() -> Open {
        OPEN.set(OPEN.get() + 1);
        Open
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        OPEN.set(OPEN.get() - 1);
    }
}
/// Somebody is being asked something.
pub fn asking() -> bool {
    OPEN.get() > 0
}

/// Text is given in English and shown in the person's language.
/// Ask, and wait for the answer. `None` when the person cancels. A button
/// called "Cancel" or "Close" answers Escape; the first answers Return.
pub fn ask(owner: HWND, title: &str, message: &str, fields: Vec<Field>, buttons: &[&str]) -> Option<Answer> {
    ask_and_follow(owner, title, message, fields, buttons, None)
}
pub fn ask_and_follow(owner: HWND, title: &str, message: &str, fields: Vec<Field>, buttons: &[&str], follow: Option<Follow>) -> Option<Answer> {
    let _open = Open::new();
    let title = tr(title);
    let message = &tr(message).replace('\n', "\r\n");
    let ids: Vec<_> = buttons.iter().enumerate().map(|(i, b)| (tr(b).to_string(), if *b == "Cancel" || i > 0 && *b == "Close" { IDCANCEL as usize } else if i == 0 { IDOK as usize } else { 100 + i })).collect();
    let form = Rc::new(Form { title: title.into(), message: message.into(), window: Cell::new(null_mut()), fields: RefCell::default(), links: RefCell::default(), buttons: ids.clone(), done: Cell::new(None), follow });
    let h = open(form.clone(), "Bifold", WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT, owner, (480, 200));
    form.window.set(h);
    let p = |v| px(h, v);
    let widths: Vec<_> = buttons.iter().map(|b| (text_width(h, tr(b)) + p(26)).max(p(84))).collect();
    let row_of_buttons = widths.iter().sum::<i32>() + p(8) * (widths.len() as i32 - 1);
    let report = fields.iter().any(|f| matches!(f, Field::Report(_)));
    let (left, inside) = (p(16), p(if report || fields.iter().any(|f| matches!(f, Field::Step { .. })) { 620 } else { 448 }).max(row_of_buttons));
    let mut y = p(14);
    let head = create("STATIC", title, SS_NOPREFIX | SS_EDITCONTROL, 0, h, 0);
    let bold = bold(h);
    send(head, WM_SETFONT, bold as usize, 1);
    let n = text_height(h, title, inside * 9 / 10) * 11 / 10 + p(2);
    place(head, left, y, inside, n);
    y += n + p(6);
    if !message.is_empty() {
        let l = create("STATIC", message, SS_NOPREFIX | SS_EDITCONTROL, 0, h, 0);
        let n = text_height(h, message, inside) + p(2);
        place(l, left, y, inside, n);
        y += n + p(8);
    }
    let names = fields.iter().map(|f| match f { Field::Text { label, .. } | Field::Program { label, .. } | Field::Choice { label, .. } | Field::Colour { label, .. } | Field::Folder { label, .. } => text_width(h, label), _ => 0 }).max().unwrap_or(0) + p(12);
    let (row, tall) = (p(31), p(24));
    for f in fields {
        let (c, kind) = match f {
            Field::Text { label, value, secret } => {
                place(create("STATIC", label, SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0), left, y + p(4), names, tall);
                let e = create("EDIT", &value, WS_TABSTOP | ES_AUTOHSCROLL as u32 | if secret { ES_PASSWORD as u32 } else { 0 }, WS_EX_CLIENTEDGE, h, 0);
                place(e, left + names, y, inside - names, tall);
                (e, 0)
            }
            Field::Colour { label, value } => {
                place(create("STATIC", label, SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0), left, y + p(4), names, tall);
                let e = create("EDIT", &value, WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, h, 0);
                let wide = text_width(h, tr("Choose…")) + p(22);
                place(e, left + names, y, p(110), tall);
                place(create("BUTTON", tr("Choose…"), WS_TABSTOP, 0, h, PALETTE + form.fields.borrow().len()), left + names + p(116), y - p(1), wide, tall + p(2));
                (e, 4)
            }
            Field::Folder { label, value } => {
                place(create("STATIC", label, SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0), left, y + p(4), names, tall);
                let e = create("EDIT", &value, WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, h, 0);
                let wide = text_width(h, tr("Choose…")) + p(22);
                place(e, left + names, y, inside - names - wide - p(6), tall);
                place(create("BUTTON", tr("Choose…"), WS_TABSTOP, 0, h, FOLDER + form.fields.borrow().len()), left + inside - wide, y - p(1), wide, tall + p(2));
                (e, 0)
            }
            Field::Program { label, value } => {
                place(create("STATIC", label, SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0), left, y + p(4), names, tall);
                let e = create("EDIT", &value, WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, h, 0);
                let wide = text_width(h, tr("Choose…")) + p(22);
                place(e, left + names, y, inside - names - wide - p(6), tall);
                place(create("BUTTON", tr("Choose…"), WS_TABSTOP, 0, h, BROWSE + form.fields.borrow().len()), left + inside - wide, y - p(1), wide, tall + p(2));
                (e, 0)
            }
            Field::Step { text, url } => {
                let wide = text_width(h, tr("Open")) + p(26);
                let room = inside - wide - p(14);
                let l = create("STATIC", &text, SS_NOPREFIX | SS_EDITCONTROL, 0, h, 0);
                let high = (text_height(h, &text, room) + p(2)).max(tall + p(2));
                place(l, left, y, room, high);
                place(create("BUTTON", tr("Open"), WS_TABSTOP, 0, h, LINK + form.links.borrow().len()), left + inside - wide, y, wide, tall + p(2));
                form.links.borrow_mut().push(url);
                y += high - tall;
                (l, 3)
            }
            Field::Note(s) => {
                let l = create("STATIC", &s, SS_NOPREFIX | SS_EDITCONTROL, 0, h, 0);
                let high = text_height(h, &s, inside) + p(2);
                place(l, left, y + p(2), inside, high);
                y += high - tall;
                (l, 3)
            }
            Field::Report(s) => {
                let e = create("EDIT", &s.replace('\n', "\r\n"), WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32, WS_EX_CLIENTEDGE, h, 0);
                send(e, WM_SETFONT, crate::win::font(h, true) as usize, 1);
                let high = p(20 + 17 * (s.lines().count() as i32).clamp(2, 18));
                place(e, left, y, inside, high);
                y += high - tall;
                (e, 3)
            }
            Field::Check { label, on } => {
                let c = create("BUTTON", &label, WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0, h, 0);
                send(c, BM_SETCHECK, on as usize, 0);
                place(c, left, y, inside, tall);
                (c, 1)
            }
            Field::Choice { label, items, at } => {
                place(create("STATIC", label, SS_NOPREFIX, 0, h, 0), left, y + p(4), names, tall);
                let c = create("COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0, h, 0);
                for i in &items {
                    send(c, CB_ADDSTRING, 0, crate::win::w(i).as_ptr() as isize);
                }
                send(c, CB_SETCURSEL, at, 0);
                place(c, left + names, y, inside - names, p(300));
                (c, 2)
            }
        };
        form.fields.borrow_mut().push((c, kind));
        y += row;
    }
    y += p(10);
    let mut x = left + inside;
    let mut first = null_mut();
    x -= row_of_buttons;
    for (i, (name, id)) in ids.iter().enumerate() {
        let b = create("BUTTON", name, WS_TABSTOP | if i == 0 { BS_DEFPUSHBUTTON as u32 } else { 0 }, 0, h, *id);
        place(b, x, y, widths[i], p(27));
        x += widths[i] + p(8);
        if i == 0 {
            first = b;
        }
    }
    y += p(27) + p(16);
    unsafe {
        let mut r = RECT { left: 0, top: 0, right: left * 2 + inside, bottom: y };
        AdjustWindowRectEx(&mut r, GetWindowLongW(h, GWL_STYLE) as u32, 0, GetWindowLongW(h, GWL_EXSTYLE) as u32);
        SetWindowPos(h, null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        let was = !owner.is_null() && IsWindowEnabled(owner) != 0;
        if was {
            enable(owner, false);
        }
        show(h, true);
        let start = form.fields.borrow().iter().find(|f| f.1 != 1 && f.1 != 3).map(|f| f.0);
        focus(start.unwrap_or(first));
        if let Some(e) = start {
            send(e, EM_SETSEL, 0, -1);
        }
        if SCRIPT.with_borrow(|s| s.is_some()) {
            post(h, RUN_SCRIPT, 0, 0);
        }
        while form.done.get().is_none() && step() {}
        let values = form.values();
        // Before the dialog goes, or another program comes to the front.
        if was {
            enable(owner, true);
        }
        DestroyWindow(h);
        DeleteObject(bold as HGDIOBJ);
        let id = form.done.get().filter(|d| *d != IDCANCEL as usize)?;
        Some(Answer { button: ids.iter().position(|b| b.1 == id)?, values })
    }
}
/// The system's own window for choosing a file.
pub fn choose_file(h: HWND, kind: &str, pattern: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let filter: Vec<u16> = format!("{kind}\0{pattern}\0*.*\0*.*\0\0").encode_utf16().collect();
    let mut name = [0u16; 1024];
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        (o.lStructSize, o.hwndOwner, o.lpstrFilter) = (size_of::<OPENFILENAMEW>() as u32, h, filter.as_ptr());
        (o.lpstrFile, o.nMaxFile, o.Flags) = (name.as_mut_ptr(), name.len() as u32, OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR);
        (GetOpenFileNameW(&mut o) != 0).then(|| from_w(&name))
    }
}
/// The system's own window for a new file
pub fn choose_new_file(h: HWND, name: &str, then: impl FnOnce(PathBuf)) {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let (filter, ending) = ("JSON\0*.json\0\0".encode_utf16().collect::<Vec<u16>>(), crate::win::w("json"));
    let mut b = [0u16; 1024];
    b.iter_mut().zip(name.encode_utf16()).for_each(|(a, c)| *a = c);
    let ok = unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        (o.lStructSize, o.hwndOwner, o.lpstrFilter, o.lpstrDefExt) = (size_of::<OPENFILENAMEW>() as u32, h, filter.as_ptr(), ending.as_ptr());
        (o.lpstrFile, o.nMaxFile, o.Flags) = (b.as_mut_ptr(), b.len() as u32, OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR);
        GetSaveFileNameW(&mut o) != 0
    };
    if ok {
        then(from_w(&b).into());
    }
}
pub fn choose_json(h: HWND, then: impl FnOnce(PathBuf)) {
    if let Some(p) = choose_file(h, "JSON", "*.json") {
        then(p.into());
    }
}
fn choose_folder(h: HWND) -> Option<String> {
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows_sys::Win32::UI::Shell::{BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW};
    let mut b = [0u16; 1024];
    // SAFETY: the list that Windows gives is given back once, and the thread is this one's own.
    unsafe {
        let ready = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let mut i: BROWSEINFOW = std::mem::zeroed();
        (i.hwndOwner, i.ulFlags) = (h, BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS);
        let p = SHBrowseForFolderW(&i);
        let ok = !p.is_null() && SHGetPathFromIDListW(p, b.as_mut_ptr()) != 0;
        CoTaskMemFree(p.cast());
        if ready {
            CoUninitialize();
        }
        ok.then(|| from_w(&b))
    }
}
thread_local! {
    /// The person's own fields in the palette, until Bifold closes
    static MIXED: Cell<[COLORREF; 16]> = const { Cell::new([0xffffff; 16]) };
}
fn choose_colour(h: HWND, now: look::Rgb) -> Option<look::Rgb> {
    use windows_sys::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    let mut mixed = MIXED.get();
    unsafe {
        let mut c: CHOOSECOLORW = std::mem::zeroed();
        (c.lStructSize, c.hwndOwner, c.Flags) = (size_of::<CHOOSECOLORW>() as u32, h, CC_FULLOPEN | CC_RGBINIT);
        (c.rgbResult, c.lpCustColors) = (rgb(now[0], now[1], now[2]), mixed.as_mut_ptr());
        let ok = ChooseColorW(&mut c) != 0;
        MIXED.set(mixed);
        ok.then(|| [c.rgbResult as u8, (c.rgbResult >> 8) as u8, (c.rgbResult >> 16) as u8])
    }
}
fn bold(h: HWND) -> HFONT {
    unsafe {
        let mut l: LOGFONTW = std::mem::zeroed();
        GetObjectW(font(h, false) as HGDIOBJ, size_of::<LOGFONTW>() as i32, (&raw mut l).cast());
        l.lfWeight = FW_SEMIBOLD as i32;
        l.lfHeight = l.lfHeight * 11 / 10;
        CreateFontIndirectW(&l)
    }
}
pub fn tell(owner: HWND, title: &str, message: &str) {
    ask(owner, title, message, vec![], &["OK"]);
}
/// True for a yes. The first button names what will happen.
pub fn confirm(owner: HWND, title: &str, message: &str, yes: &str) -> bool {
    ask(owner, title, message, vec![], &[yes, "Cancel"]).is_some()
}
