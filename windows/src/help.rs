//! The help behind F1: topics on the left, the steps on the right.

use crate::app::{app, browse};
use crate::command::ALL;
use crate::settings;
use crate::win::*;
use bifold_core::help::{self, Topic};
use bifold_core::i18n::tr;
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use std::rc::Rc;

const FIELD: usize = 3;
const KEYS: usize = 10;
const FILM: usize = 11;
const WATCH: usize = 12;
pub struct Help {
    pub window: Cell<HWND>,
    pub field: Cell<HWND>,
    list: Cell<HWND>,
    page: Cell<HWND>,
    buttons: Cell<[HWND; 3]>,
    all: Vec<Topic>,
    shown: RefCell<Vec<usize>>,
}
thread_local! { pub static NOW: RefCell<Option<Rc<Help>>> = const { RefCell::new(None) }; }

pub fn show() {
    if let Some(x) = NOW.with_borrow(Clone::clone) {
        unsafe { SetForegroundWindow(x.window.get()) };
        focus(x.field.get());
        return;
    }
    let x = Rc::new(Help { window: Cell::new(null_mut()), field: Cell::new(null_mut()), list: Cell::new(null_mut()), page: Cell::new(null_mut()), buttons: Cell::new([null_mut(); 3]), all: help::topics(), shown: RefCell::default() });
    let h = open(x.clone(), tr("Bifold Help"), WS_OVERLAPPEDWINDOW, WS_EX_CONTROLPARENT, app().window.get(), (860, 580));
    let field = create("EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, h, FIELD);
    send(field, EM_SETCUEBANNER, 1, w(tr("Search the help")).as_ptr() as isize);
    let list = create("SysListView32", "", LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS | LVS_SINGLESEL | LVS_NOCOLUMNHEADER | WS_TABSTOP, WS_EX_CLIENTEDGE, h, 4);
    style(list, "Explorer");
    send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
    add_column(list, 0, tr("Topic"), 225, false);
    let page = create("EDIT", "", WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32, WS_EX_CLIENTEDGE, h, 5);
    let m = px(h, 12) as isize;
    send(page, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize, m | m << 16);
    let button = |t, i| create("BUTTON", tr(t), WS_TABSTOP, 0, h, i);
    x.buttons.set([button("Keyboard Shortcuts", KEYS), button("Watch the Overview", FILM), button("Watch in the Video", WATCH)]);
    x.window.set(h);
    x.field.set(field);
    x.list.set(list);
    x.page.set(page);
    x.layout();
    x.filter();
    NOW.set(Some(x));
    crate::win::show(h, true);
    focus(field);
}
impl Help {
    fn layout(&self) {
        let h = self.window.get();
        let (r, p) = (client(h), |v| px(h, v));
        let (y, left) = (r.bottom - p(40), p(260));
        place(self.field.get(), p(10), p(10), left - p(20), p(26));
        place(self.list.get(), p(10), p(44), left - p(20), y - p(54));
        place(self.page.get(), left, p(10), r.right - left - p(10), y - p(20));
        let [keys, film, watch] = self.buttons.get();
        let wide = |b| text_width(h, &text(b)) + p(26);
        place(keys, p(10), y + p(2), wide(keys), p(27));
        let x = r.right - p(10) - wide(watch);
        place(watch, x, y + p(2), wide(watch), p(27));
        place(film, x - p(8) - wide(film), y + p(2), wide(film), p(27));
        redraw(h);
    }
    fn at(&self) -> usize {
        next_item(self.list.get(), -1, LVNI_SELECTED).unwrap_or(0)
    }
    pub fn topic(&self) -> Option<&Topic> {
        self.shown.borrow().get(self.at()).map(|i| &self.all[*i])
    }
    pub fn watch(&self) -> HWND {
        self.buttons.get()[2]
    }
    pub fn text(&self) -> String {
        text(self.page.get())
    }
    fn pick(&self, i: usize) {
        if i < self.shown.borrow().len() {
            set_state(self.list.get(), i as isize, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
            send(self.list.get(), LVM_ENSUREVISIBLE, i, 0);
        }
    }
    fn filter(&self) {
        let v = help::find(&text(self.field.get()), &self.all);
        set_state(self.list.get(), -1, 0, LVIS_SELECTED);
        send(self.list.get(), LVM_SETITEMCOUNT, v.len(), 0);
        self.shown.replace(v);
        self.pick(0);
        self.fill();
        redraw(self.list.get());
    }
    fn fill(&self) {
        let t = self.topic();
        let own = settings::with(|s| s.shortcuts.clone());
        // As they are set now, not as they came
        let keys = |t: &Topic| t.commands.iter().filter_map(|n| ALL.iter().find(|c| c.name() == *n)).map(|c| (c.title().trim_end_matches('…').to_string(), c.keys(&own).iter().map(|k| k.display()).collect::<Vec<_>>().join(",  "))).collect::<Vec<_>>();
        let s = t.map_or_else(|| tr("Nothing found. Try another word.").to_string(), |t| format!("{}\n\n{}", t.title, help::text(t, &keys(t))));
        set_text(self.page.get(), &s.replace('\n', "\r\n"));
        crate::win::show(self.buttons.get()[1], help::overview().is_some());
        crate::win::show(self.watch(), t.is_some_and(|t| t.video.is_some()));
    }
}
impl Handler for Help {
    fn key(&self, _: HWND, m: &MSG) -> bool {
        if m.message != WM_KEYDOWN || m.hwnd != self.field.get() {
            return false;
        }
        match m.wParam as u16 {
            VK_DOWN => self.pick(self.at() + 1),
            VK_UP => self.pick(self.at().saturating_sub(1)),
            _ => return false,
        }
        true
    }
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        if self.page.get().is_null() {
            return None;
        }
        match m {
            WM_SIZE => self.layout(),
            WM_COMMAND if w == FIELD | (EN_CHANGE as usize) << 16 => self.filter(),
            WM_COMMAND if w & 0xffff == IDCANCEL as usize => post(h, WM_CLOSE, 0, 0),
            WM_COMMAND if w & 0xffff == KEYS => crate::tools::shortcuts(),
            WM_COMMAND if w & 0xffff == FILM => _ = help::overview().inspect(|u| browse(u)),
            WM_COMMAND if w & 0xffff == WATCH => _ = self.topic().and_then(|t| t.video.as_deref()).inspect(|u| browse(u)),
            WM_CLOSE => {
                let me = NOW.take();
                unsafe {
                    SetForegroundWindow(app().window.get());
                    DestroyWindow(h);
                }
                drop(me);
            }
            WM_NOTIFY => {
                // SAFETY: only the list sends these codes.
                unsafe {
                    let n = &*(l as *const NMHDR);
                    if n.hwndFrom != self.list.get() {
                        return None;
                    }
                    match n.code {
                        LVN_GETDISPINFOW => {
                            let i = &mut (*(l as *mut NMLVDISPINFOW)).item;
                            if i.mask & LVIF_TEXT != 0 {
                                fill(i, self.shown.borrow().get(i.iItem as usize).map_or("", |k| self.all[*k].title));
                            }
                        }
                        LVN_ITEMCHANGED if (*(l as *const NMLISTVIEW)).uNewState & LVIS_SELECTED != 0 => self.fill(),
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
        Some(0)
    }
}
