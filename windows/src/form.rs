//! Questions to the person: a title, a message, some fields and buttons.

use bifold_core::i18n::tr;
use crate::win::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ptr::null_mut;
use std::rc::Rc;

pub enum Field {
    Text { label: &'static str, value: String, secret: bool },
    Check { label: String, on: bool },
    Choice { label: &'static str, items: Vec<String>, at: usize },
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
    buttons: Vec<(String, usize)>,
    done: Cell<Option<usize>>,
}
type Script = Box<dyn FnOnce(&Form)>;
thread_local! {
    /// Set by the self-test: what to do with the dialogs that will come.
    pub static SCRIPT: RefCell<Option<VecDeque<Script>>> = const { RefCell::new(None) };
    pub static UNEXPECTED: RefCell<Vec<String>> = RefCell::default();
}
const RUN_SCRIPT: u32 = WM_APP + 90;

impl Form {
    pub fn set(&self, i: usize, v: &str) {
        let (h, kind) = self.fields.borrow()[i];
        match kind {
            0 => set_text(h, v),
            1 => _ = send(h, BM_SETCHECK, (v == "1") as usize, 0),
            _ => _ = send(h, CB_SETCURSEL, v.parse().unwrap_or(0), 0),
        }
    }
    pub fn press(&self, i: usize) {
        self.done.set(Some(self.buttons[i].1));
    }
    fn values(&self) -> Vec<String> {
        self.fields.borrow().iter().map(|(h, kind)| match kind {
            0 => crate::win::text(*h),
            1 => (send(*h, BM_GETCHECK, 0, 0) as usize).to_string(),
            _ => send(*h, CB_GETCURSEL, 0, 0).max(0).to_string(),
        }).collect()
    }
}
impl Handler for Form {
    fn message(&self, h: HWND, m: u32, w: usize, _: isize) -> Option<isize> {
        match m {
            WM_COMMAND if w >> 16 == BN_CLICKED as usize && self.buttons.iter().any(|b| b.1 == w & 0xffff) => self.done.set(Some(w & 0xffff)),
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

/// Text is given in English and shown in the person's language.
/// Ask, and wait for the answer. `None` when the person cancels. A button
/// called "Cancel" or "Close" answers Escape; the first answers Return.
pub fn ask(owner: HWND, title: &str, message: &str, fields: Vec<Field>, buttons: &[&str]) -> Option<Answer> {
    let title = tr(title);
    let message = &tr(message).replace('\n', "\r\n");
    let ids: Vec<_> = buttons.iter().enumerate().map(|(i, b)| (tr(b).to_string(), if *b == "Cancel" || i > 0 && *b == "Close" { IDCANCEL as usize } else if i == 0 { IDOK as usize } else { 100 + i })).collect();
    let form = Rc::new(Form { title: title.into(), message: message.into(), window: Cell::new(null_mut()), fields: RefCell::default(), buttons: ids.clone(), done: Cell::new(None) });
    let h = open(form.clone(), "Bifold", WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT, owner, (480, 200));
    form.window.set(h);
    let p = |v| px(h, v);
    let widths: Vec<_> = buttons.iter().map(|b| (text_width(h, tr(b)) + p(26)).max(p(84))).collect();
    let row_of_buttons = widths.iter().sum::<i32>() + p(8) * (widths.len() as i32 - 1);
    let (left, inside) = (p(16), p(448).max(row_of_buttons));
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
    let names = fields.iter().map(|f| match f { Field::Text { label, .. } | Field::Choice { label, .. } => text_width(h, label), _ => 0 }).max().unwrap_or(0) + p(12);
    let (row, tall) = (p(31), p(24));
    for f in fields {
        let (c, kind) = match f {
            Field::Text { label, value, secret } => {
                place(create("STATIC", label, SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0), left, y + p(4), names, tall);
                let e = create("EDIT", &value, WS_TABSTOP | ES_AUTOHSCROLL as u32 | if secret { ES_PASSWORD as u32 } else { 0 }, WS_EX_CLIENTEDGE, h, 0);
                place(e, left + names, y, inside - names, tall);
                (e, 0)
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
        let start = form.fields.borrow().iter().find(|f| f.1 != 1).map(|f| f.0);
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
