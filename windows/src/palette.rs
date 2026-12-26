//! The command palette: type a few letters of what you want to do, press Return.

use crate::addons::{self, Entry};
use crate::app::app;
use crate::bar;
use crate::win::*;
use bifold_core::addons::rank;
use bifold_core::i18n::tr;
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::rc::Rc;

const FIELD: usize = 1;
pub struct Palette {
    pub window: Cell<HWND>,
    pub field: Cell<HWND>,
    list: Cell<HWND>,
    all: Vec<Entry>,
    shown: RefCell<Vec<usize>>,
}
thread_local! { pub static NOW: RefCell<Option<Rc<Palette>>> = const { RefCell::new(None) }; }

pub fn show() {
    close();
    let owner = app().window.get();
    let x = Rc::new(Palette { window: Cell::new(null_mut()), field: Cell::new(null_mut()), list: Cell::new(null_mut()), all: addons::entries(), shown: RefCell::default() });
    let h = open(x.clone(), tr("Command Palette"), WS_POPUP | WS_BORDER, WS_EX_CONTROLPARENT, owner, (560, 400));
    let p = |v| px(h, v);
    let r = client(h);
    let field = create("EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, h, FIELD);
    send(field, EM_SETCUEBANNER, 1, w(tr("Type what you want to do")).as_ptr() as isize);
    place(field, p(10), p(10), r.right - p(20), p(26));
    let list = create("SysListView32", "", LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS | LVS_SINGLESEL | LVS_NOCOLUMNHEADER, 0, h, 2);
    style(list, "Explorer");
    send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
    // An empty column for the pictures, which are drawn over it
    for (i, wide) in [32, 340, 140].into_iter().enumerate() {
        add_column(list, i, "", wide, i == 2);
    }
    // Rows are as high as the pictures of a list, so it gets an empty one.
    unsafe { send(list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, ImageList_Create(1, p(26), ILC_COLOR32, 0, 1)) };
    place(list, p(10), p(46), r.right - p(20), r.bottom - p(56));
    x.window.set(h);
    x.field.set(field);
    x.list.set(list);
    x.filter();
    let (o, q) = (window_rect(owner), window_rect(h));
    place(h, q.left, (o.top + p(90)).min(q.top), q.right - q.left, q.bottom - q.top);
    NOW.set(Some(x));
    crate::win::show(h, true);
    focus(field);
}
pub fn close() {
    if let Some(x) = NOW.take() {
        unsafe {
            // Its owner first, or Windows activates another program.
            SetActiveWindow(app().window.get());
            DestroyWindow(x.window.get());
        }
    }
}
impl Palette {
    pub fn titles(&self) -> Vec<String> {
        self.shown.borrow().iter().map(|i| self.all[*i].title.clone()).collect()
    }
    fn filter(&self) {
        let titles: Vec<_> = self.all.iter().map(|e| e.title.as_str()).collect();
        let v = rank(&text(self.field.get()), &titles);
        send(self.list.get(), LVM_SETITEMCOUNT, v.len(), 0);
        self.shown.replace(v);
        self.pick(0);
        redraw(self.list.get());
    }
    fn at(&self) -> usize {
        next_item(self.list.get(), -1, LVNI_SELECTED).unwrap_or(0)
    }
    fn pick(&self, i: usize) {
        let n = self.shown.borrow().len();
        if n > 0 {
            let i = i.min(n - 1);
            set_state(self.list.get(), i as isize, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
            send(self.list.get(), LVM_ENSUREVISIBLE, i, 0);
        }
    }
    fn run(&self, i: usize) {
        let Some(k) = self.shown.borrow().get(i).copied() else { return };
        close();
        let a = app();
        focus(a.panel().list);
        addons::choose(&self.all[k]);
    }
}
impl Handler for Palette {
    fn key(&self, _: HWND, m: &MSG) -> bool {
        if m.message != WM_KEYDOWN {
            return false;
        }
        let at = self.at();
        match m.wParam as u16 {
            VK_DOWN => self.pick(at + 1),
            VK_UP => self.pick(at.saturating_sub(1)),
            VK_NEXT => self.pick(at + 10),
            VK_PRIOR => self.pick(at.saturating_sub(10)),
            VK_RETURN => self.run(at),
            VK_ESCAPE => close(),
            _ => return false,
        }
        true
    }
    fn message(&self, _: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        match m {
            WM_COMMAND if w == FIELD | (EN_CHANGE as usize) << 16 && !self.list.get().is_null() => self.filter(),
            // A click anywhere else puts it away.
            WM_ACTIVATE if w & 0xffff == 0 => close(),
            WM_NOTIFY => {
                // SAFETY: only the list sends these codes.
                unsafe {
                    let n = &*(l as *const NMHDR);
                    if self.list.get().is_null() || n.hwndFrom != self.list.get() {
                        return None;
                    }
                    match n.code {
                        LVN_GETDISPINFOW => {
                            let i = &mut (*(l as *mut NMLVDISPINFOW)).item;
                            if i.mask & LVIF_TEXT != 0 {
                                let e = self.shown.borrow().get(i.iItem as usize).map(|k| &self.all[*k]);
                                fill(i, e.map_or("", |e| ["", &e.title, &e.detail][(i.iSubItem as usize).min(2)]));
                            }
                        }
                        NM_CLICK => {
                            if let Ok(i) = usize::try_from((*(l as *const NMITEMACTIVATE)).iItem) {
                                self.run(i);
                            }
                        }
                        NM_CUSTOMDRAW => {
                            let d = &*(l as *const NMLVCUSTOMDRAW);
                            return Some(match d.nmcd.dwDrawStage {
                                CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
                                CDDS_ITEMPREPAINT => CDRF_NOTIFYPOSTPAINT,
                                CDDS_ITEMPOSTPAINT => {
                                    let mut r = RECT { left: LVIR_BOUNDS as i32, ..RECT::default() };
                                    send(n.hwndFrom, LVM_GETITEMRECT, d.nmcd.dwItemSpec, &raw mut r as isize);
                                    if let Some(k) = self.shown.borrow().get(d.nmcd.dwItemSpec) {
                                        let s = px(n.hwndFrom, 20);
                                        bar::draw(d.nmcd.hdc, &self.all[*k].picture, r.left + px(n.hwndFrom, 6), (r.top + r.bottom - s) / 2, s, 255);
                                    }
                                    CDRF_DODEFAULT
                                }
                                _ => CDRF_DODEFAULT,
                            } as isize);
                        }
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
        Some(0)
    }
}
