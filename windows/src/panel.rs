//! One side of the window: tabs, path, list, filter and status.

use bifold_core::{disguise, found, i18n, t};
use crate::app::app;
use crate::command::Command;
use crate::form;
use crate::format::{bytes, count, date};
use crate::jobs::{self, HWND2, Show};
use crate::settings::{self, PanelState};
use crate::win::*;
use bifold_core::criteria::Criteria;
use bifold_core::error::{Error, Kind};
use bifold_core::listing::{DIR, DISGUISED, ENCRYPTED, HIDDEN, Listing, Location, PARENT, SIZE_KNOWN, SortKey};
use bifold_core::{platform, remote};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_SMALLICON, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW};

pub const CHANGED: u32 = WM_APP + 21;

#[derive(Clone)]
pub struct Tab {
    pub at: Location,
    back: Vec<Location>,
    forward: Vec<Location>,
    cursor: Option<String>,
    pub locked: bool,
}
impl Tab {
    fn new(at: Location) -> Tab {
        Tab { at, back: vec![], forward: vec![], cursor: None, locked: false }
    }
}
pub struct Panel {
    pub side: usize,
    pub tab_bar: HWND,
    plus: HWND,
    pub places: HWND,
    pub path: HWND,
    pub list: HWND,
    pub filter: HWND,
    status: HWND,
    space: HWND,
    pub tabs: RefCell<Vec<Tab>>,
    pub active: Cell<usize>,
    pub listing: RefCell<Option<Listing>>,
    pub loading: Cell<bool>,
    round: Cell<u64>,
    sort: Cell<(SortKey, bool)>,
    anchor: Cell<usize>,
    watch: RefCell<Option<Arc<AtomicBool>>>,
}
thread_local! {
    static ICONS: RefCell<HashMap<String, i32>> = RefCell::default();
    /// Archive passwords, for as long as the program runs.
    pub static PASSWORDS: RefCell<HashMap<PathBuf, String>> = RefCell::default();
}
fn icon(name: &str, dir: bool) -> i32 {
    let key = if dir { "/".to_string() } else { name.rsplit_once('.').map(|e| e.1.to_lowercase()).unwrap_or_default() };
    ICONS.with_borrow_mut(|m| {
        *m.entry(key.clone()).or_insert_with(|| unsafe {
            let mut i: SHFILEINFOW = std::mem::zeroed();
            let n = w(&if dir { t!("folder") } else { format!("x.{key}") });
            // By type only, so that a slow disk does not hold up the list.
            SHGetFileInfoW(n.as_ptr(), if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL }, &mut i, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES);
            i.iIcon
        })
    })
}
pub fn name_of(l: &Location) -> String {
    if l.found.is_some() {
        return t!("Search results");
    }
    match &l.inner {
        Some(i) if !i.is_empty() => i.rsplit('/').next().unwrap_or(i).to_string(),
        _ => l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| l.path.display().to_string()),
    }
}
pub fn display(l: &Location) -> String {
    if l.found.is_some() {
        return t!("Search results in {}", l.path.display());
    }
    match &l.inner {
        Some(i) if !i.is_empty() => format!("{}\\{}", l.path.display(), i.replace('/', "\\")),
        _ => l.path.display().to_string(),
    }
}
/// A place on a server is always written with `/`.
pub fn folder(p: impl Into<PathBuf>) -> Location {
    let p = p.into();
    let path = if remote::is_remote(&p) { p.to_string_lossy().replace('\\', "/").into() } else { p };
    Location { path, inner: None, found: None }
}
/// The enclosing folder, and the name to put the cursor on there.
pub fn parent(l: &Location) -> Option<(Location, String)> {
    // From search results to the folder that was searched
    if l.found.is_some() {
        return Some((folder(&l.path), String::new()));
    }
    if let Some(i) = l.inner.as_deref().filter(|i| !i.is_empty()) {
        let (up, name) = i.rsplit_once('/').unwrap_or(("", i));
        return Some((Location { path: l.path.clone(), inner: Some(up.into()), found: None }, name.into()));
    }
    // The scheme is not a folder.
    if remote::is_remote(&l.path) && l.path.components().count() < 3 {
        return None;
    }
    Some((folder(l.path.parent()?), l.path.file_name()?.to_string_lossy().into_owned()))
}
pub fn child(l: &Location, name: &str) -> Location {
    match &l.inner {
        Some(i) => Location { path: l.path.clone(), inner: Some(if i.is_empty() { name.into() } else { format!("{i}/{name}") }), found: None },
        None if remote::is_remote(&l.path) => folder(remote::join(&l.path, name)),
        None => folder(l.path.join(name)),
    }
}

/// The tabs that were remembered, and the one in front.
fn opened(s: &PanelState) -> (Vec<Tab>, usize) {
    let mut tabs: Vec<_> = s.tabs.iter().cloned().map(Tab::new).collect();
    if tabs.is_empty() {
        tabs.push(Tab::new(folder(crate::app::home())));
    }
    for i in &s.locked {
        if let Some(t) = tabs.get_mut(*i) {
            t.locked = true;
        }
    }
    let active = s.active.min(tabs.len() - 1);
    (tabs, active)
}
fn ink(c: bifold_core::look::Rgb) -> COLORREF {
    rgb(c[0], c[1], c[2])
}
impl Panel {
    pub fn new(h: HWND, side: usize, s: &PanelState) -> Panel {
        let tab_bar = create("SysTabControl32", "", WS_CLIPSIBLINGS | TCS_FOCUSNEVER | TCS_TOOLTIPS, 0, h, 0);
        let plus = create("BUTTON", "+", 0, 0, h, 300 + side);
        let places = create("BUTTON", "▾", 0, 0, h, 310 + side);
        let path = create("EDIT", "", ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, h, 320 + side);
        let list = create("SysListView32", "", LVS_REPORT | LVS_OWNERDATA | LVS_SHAREIMAGELISTS | LVS_SHOWSELALWAYS | LVS_SINGLESEL, 0, h, 0);
        let filter = create("EDIT", "", ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, h, 330 + side);
        let status = create("STATIC", "", SS_NOPREFIX | SS_ENDELLIPSIS, 0, h, 0);
        let space = create("STATIC", "", SS_NOPREFIX | 2, 0, h, 0);
        show(filter, false);
        send(filter, EM_SETCUEBANNER, 1, w(i18n::tr("Show only names that contain…")).as_ptr() as isize);
        style(list, "Explorer");
        send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP | LVS_EX_INFOTIP) as isize);
        let mut widths = settings::with(|s| s.columns);
        widths.iter_mut().for_each(|c| *c = (*c).clamp(40, 2000));
        for (i, t) in ["Name", "Size", "Date modified"].iter().enumerate() {
            add_column(list, i, i18n::tr(t), widths[i], i == 1);
        }
        unsafe {
            let mut i: SHFILEINFOW = std::mem::zeroed();
            let images = SHGetFileInfoW(w("x").as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut i, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES);
            send(list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, images as isize);
        }
        let (tabs, active) = opened(s);
        let active = Cell::new(active);
        Panel {
            side, tab_bar, plus, places, path, list, filter, status, space, tabs: RefCell::new(tabs), active, listing: RefCell::default(), loading: Cell::new(false),
            round: Cell::new(0), sort: Cell::new((s.sort, s.descending)), anchor: Cell::new(0), watch: RefCell::default(),
        }
    }
    /// Put on the person's font and colours.
    pub fn dress(&self) {
        send(self.list, WM_SETFONT, list_font(self.list) as usize, 1);
        let system = |i| unsafe { GetSysColor(i) };
        let (text, back) = settings::with(|s| s.look.shown()).map_or_else(|| (system(COLOR_WINDOWTEXT), system(COLOR_WINDOW)), |c| (ink(c.text), ink(c.back)));
        send(self.list, LVM_SETBKCOLOR, 0, back as isize);
        send(self.list, LVM_SETTEXTBKCOLOR, 0, back as isize);
        send(self.list, LVM_SETTEXTCOLOR, 0, text as isize);
        redraw(self.list);
    }
    pub fn state(&self) -> PanelState {
        let t = self.tabs.borrow();
        PanelState { tabs: t.iter().map(|t| t.at.lasting()).collect(), active: self.active.get(), locked: (0..t.len()).filter(|i| t[*i].locked).collect(), sort: self.sort.get().0, descending: self.sort.get().1 }
    }
    pub fn layout(&self, r: RECT) {
        let h = app().window.get();
        let p = |v| px(h, v);
        let wide = r.right - r.left;
        place(self.tab_bar, r.left, r.top + p(2), wide - p(28), p(25));
        place(self.plus, r.right - p(26), r.top + p(3), p(24), p(22));
        place(self.places, r.left + p(2), r.top + p(28), p(26), p(24));
        place(self.path, r.left + p(30), r.top + p(28), wide - p(32), p(24));
        let (mut bottom, half) = (r.bottom - p(22), wide / 3);
        place(self.status, r.left + p(6), bottom + p(3), wide - half - p(8), p(18));
        place(self.space, r.right - half, bottom + p(3), half - p(6), p(18));
        if unsafe { GetWindowLongW(self.filter, GWL_STYLE) } as u32 & WS_VISIBLE != 0 {
            bottom -= p(26);
            place(self.filter, r.left + p(2), bottom + p(1), wide - p(4), p(24));
        }
        place(self.list, r.left, r.top + p(54), wide, bottom - r.top - p(54));
        // Names get the room that the other columns and the scroll bar leave.
        let others: i32 = (1..3).map(|i| send(self.list, LVM_GETCOLUMNWIDTH, i, 0) as i32).sum();
        let bar = p(17);
        send(self.list, LVM_SETCOLUMNWIDTH, 0, (wide - others - bar).max(p(120)) as isize);
    }

    // ------------------------------------------------------------ places

    pub fn at(&self) -> Location {
        self.tabs.borrow()[self.active.get()].at.clone()
    }
    pub fn tab(&self) -> Tab {
        self.tabs.borrow()[self.active.get()].clone()
    }
    fn change<T>(&self, f: impl FnOnce(&mut Tab) -> T) -> T {
        f(&mut self.tabs.borrow_mut()[self.active.get()])
    }
    pub fn go(&self, l: Location, select: Option<String>) {
        if l != self.at() {
            if self.tab().locked {
                return self.open_beside(l, select);
            }
            self.change(|t| {
                t.back.push(std::mem::replace(&mut t.at, l));
                t.forward.clear();
            });
        }
        self.change(|t| t.cursor = select);
        self.load(true);
    }
    /// What a locked tab does instead of leaving its folder.
    fn open_beside(&self, l: Location, select: Option<String>) {
        let known = self.tabs.borrow().iter().position(|t| t.at == l);
        let i = known.unwrap_or_else(|| {
            self.tabs.borrow_mut().insert(self.active.get() + 1, Tab::new(l));
            self.active.get() + 1
        });
        if select.is_some() {
            self.tabs.borrow_mut()[i].cursor = select;
        }
        self.show_tab(i);
    }
    pub fn go_back(&self, forward: bool) {
        let t = self.tab();
        let Some(l) = (if forward { &t.forward } else { &t.back }).last().cloned() else { return };
        if t.locked {
            return self.open_beside(l, None);
        }
        self.change(|t| {
            let old = std::mem::replace(&mut t.at, l);
            if forward {
                t.forward.pop();
                t.back.push(old);
            } else {
                t.back.pop();
                t.forward.push(old);
            }
            t.cursor = None;
        });
        self.load(true);
    }
    pub fn can_go(&self, forward: bool) -> bool {
        self.tabs.try_borrow().is_ok_and(|t| !(if forward { &t[self.active.get()].forward } else { &t[self.active.get()].back }).is_empty())
    }
    pub fn up(&self) {
        if let Some((l, name)) = parent(&self.at()) {
            self.go(l, Some(name));
        }
    }
    pub fn typed(&self, s: &str) {
        let s = s.trim().trim_matches('"');
        if self.at().found.is_some() && s == display(&self.at()) {
            return self.reload(None);
        }
        if remote::is_remote(s.as_ref()) {
            return self.go(folder(if s.len() > remote::SCHEME.len() { s.trim_end_matches(['/', '\\']) } else { s }), None);
        }
        let mut p = PathBuf::from(s);
        if s.len() == 2 && s.ends_with(':') {
            p = PathBuf::from(format!("{s}\\"));
        } else if !p.is_absolute() {
            p = child(&folder(self.at().path), s).path;
        }
        if p.is_file() && !app().is_archive(&p) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
            return self.go(folder(p.parent().unwrap_or(&p)), name);
        }
        let inner = p.is_file().then(String::new);
        self.go(Location { path: p, inner, found: None }, None);
    }

    // ------------------------------------------------------------ tabs

    pub fn new_tab(&self) {
        let t = Tab::new(self.at());
        self.tabs.borrow_mut().insert(self.active.get() + 1, t);
        self.show_tab(self.active.get() + 1);
    }
    /// Show other tabs in place of these.
    pub fn restore(&self, s: &PanelState) {
        let (tabs, active) = opened(s);
        self.tabs.replace(tabs);
        self.active.set(active);
        self.sort.set((s.sort, s.descending));
        self.sort_mark();
        self.load(true);
    }
    pub fn show_tab(&self, i: usize) {
        self.keep_cursor();
        self.active.set(i.min(self.tabs.borrow().len() - 1));
        self.load(true);
    }
    pub fn close_tab(&self, i: usize) {
        if self.tabs.borrow().len() < 2 {
            return;
        }
        if self.tabs.borrow()[i].locked {
            return form::tell(app().window.get(), "This tab is locked", "Unlock it before you close it: right-click the tab, or press Ctrl+Shift+L.");
        }
        self.keep_cursor();
        self.tabs.borrow_mut().remove(i);
        let a = self.active.get();
        self.active.set(if a > i || a == self.tabs.borrow().len() { a.saturating_sub(1) } else { a });
        self.load(true);
    }
    pub fn cycle(&self, by: isize) {
        let n = self.tabs.borrow().len() as isize;
        self.show_tab((self.active.get() as isize + by).rem_euclid(n) as usize);
    }
    pub fn toggle_lock(&self, i: usize) {
        let on = self.tabs.borrow()[i].locked;
        self.tabs.borrow_mut()[i].locked = !on;
        self.draw_tabs();
    }
    fn draw_tabs(&self) {
        send(self.tab_bar, TCM_DELETEALLITEMS, 0, 0);
        for (i, t) in self.tabs.borrow().iter().enumerate() {
            let mut s = w(&format!("{}{}", if t.locked { "🔒 " } else { "" }, name_of(&t.at)).replace('&', "&&"));
            let mut c: TCITEMW = unsafe { std::mem::zeroed() };
            c.mask = TCIF_TEXT;
            c.pszText = s.as_mut_ptr();
            send(self.tab_bar, TCM_INSERTITEMW, i, &raw const c as isize);
        }
        send(self.tab_bar, TCM_SETCURSEL, self.active.get(), 0);
        redraw(self.tab_bar);
    }
    pub fn tab_at_cursor(&self) -> Option<usize> {
        let mut t = TCHITTESTINFO { pt: cursor(), flags: 0 };
        unsafe { ScreenToClient(self.tab_bar, &mut t.pt) };
        usize::try_from(send(self.tab_bar, TCM_HITTEST, 0, &raw const t as isize)).ok()
    }
    pub fn tab_menu(&self) {
        let Some(i) = self.tab_at_cursor() else { return };
        let (locked, only) = (self.tabs.borrow()[i].locked, self.tabs.borrow().len() == 1);
        let m = [(i18n::tr(if locked { "Unlock Tab" } else { "Lock Tab" }).to_string(), true, false), (t!("Close Tab"), !locked && !only, false), (t!("New Tab"), true, false)];
        match popup(app().window.get(), &m, cursor()) {
            Some(0) => self.toggle_lock(i),
            Some(1) => self.close_tab(i),
            Some(2) => self.new_tab(),
            _ => {}
        }
    }

    // ------------------------------------------------------------ content

    fn keep_cursor(&self) {
        let c = self.row().map(|r| r.name);
        self.change(|t| t.cursor = c);
    }
    pub fn reload(&self, select: Option<String>) {
        // Without a name, `show` keeps the cursor where it is by then: it may
        // move while the folder is being read.
        if select.is_some() {
            self.change(|t| t.cursor = select);
        }
        self.load(false);
    }
    /// Read the folder in the background. `fresh` for another folder than before.
    fn load(&self, fresh: bool) {
        let round = self.round.get() + 1;
        self.round.set(round);
        self.loading.set(true);
        let l = self.at();
        if fresh {
            self.draw_tabs();
            set_text(self.path, &display(&l));
            if !text(self.filter).is_empty() || unsafe { GetWindowLongW(self.filter, GWL_STYLE) } as u32 & WS_VISIBLE != 0 {
                set_text(self.filter, "");
                show(self.filter, false);
                app().layout();
            }
        }
        let password = PASSWORDS.with_borrow(|p| p.get(&l.path).cloned());
        let (sort, hidden, filter) = (self.sort.get(), settings::with(|s| s.show_hidden), self.criteria());
        let side = self.side;
        jobs::run("", Show { owner: HWND2(app().window.get()), quiet: true, ..Show::default() }, move |_| {
            if remote::is_remote(&l.path) {
                crate::servers::prepare()?;
            }
            let mut x = Listing::open(l, password.as_deref())?;
            x.set_sort(sort.0, sort.1)?;
            x.set_filter(filter, hidden)?;
            Ok(x)
        }, move |r| {
            let p = &app().panels[side];
            if p.round.get() == round {
                p.loading.set(false);
                match r {
                    Ok(x) => p.show(x, fresh),
                    Err(e) => p.failed(e),
                }
            }
        });
    }
    fn criteria(&self) -> Criteria {
        Criteria { pattern: text(self.filter), mode: bifold_core::criteria::Mode::Contains, ..Criteria::default() }
    }
    fn show(&self, mut x: Listing, fresh: bool) {
        let here = self.row().map(|r| r.name);
        let old = self.listing.take();
        let here = here.filter(|_| !fresh && old.as_ref().is_some_and(|o| o.location == x.location));
        if let Some(o) = old.filter(|o| !fresh && o.location == x.location) {
            let names: HashSet<String> = o.selected_names().iter().map(|s| s.to_string()).collect();
            x.select_names(&names);
            for i in 0..o.len() {
                if let Some((e, _)) = o.row(i).filter(|(e, _)| e.is(DIR) && e.is(SIZE_KNOWN)) {
                    x.set_dir_size(&e.name, e.size);
                }
            }
        }
        let was = self.cursor();
        let n = x.len();
        let at = self.change(|t| t.cursor.take()).or(here).and_then(|c| x.find(&c)).unwrap_or(if fresh { 0 } else { was.min(n.saturating_sub(1)) });
        let l = x.location.clone();
        self.listing.replace(Some(x));
        send(self.list, LVM_SETITEMCOUNT, n, LVSICF_NOSCROLL as isize);
        self.move_cursor(at);
        redraw(self.list);
        self.sort_mark();
        self.update_status();
        if fresh {
            self.watch(&l);
        }
        app().update_state();
    }
    fn failed(&self, e: Error) {
        let l = self.at();
        let h = app().window.get();
        if matches!(e.kind, Kind::PasswordRequired | Kind::WrongPassword) {
            let title = t!("“{}” needs a password", name_of(&folder(&l.path)));
            let message = if e.kind == Kind::WrongPassword { "That password is not right." } else { "" };
            if let Some(a) = form::ask(h, &title, message, vec![form::Field::Text { label: i18n::tr("Password:"), value: String::new(), secret: true }], &["Open", "Cancel"]) {
                PASSWORDS.with_borrow_mut(|p| p.insert(l.path, a.text(0).into()));
                return self.load(true);
            }
        }
        // A folder that has gone: its parent, unless the tab must stay.
        if e.kind == Kind::NotFound && !self.tab().locked && !remote::is_remote(&l.path) && let Some((up, name)) = parent(&l).or_else(|| Some((folder(crate::app::home()), String::new()))).filter(|p| p.0 != l) {
            self.change(|t| (t.at, t.cursor) = (up, Some(name)));
            return self.load(true);
        }
        let shown = self.listing.borrow().as_ref().map(|x| x.location.clone());
        if let Some(s) = shown.filter(|s| *s != l && !self.tab().locked) {
            self.change(|t| {
                t.at = s;
                t.back.pop();
            });
            self.draw_tabs();
            set_text(self.path, &display(&self.at()));
        } else {
            self.listing.replace(None);
            send(self.list, LVM_SETITEMCOUNT, 0, 0);
        }
        self.update_status();
        crate::app::follow(self.side);
        if !e.is_cancelled() && !matches!(e.kind, Kind::PasswordRequired | Kind::WrongPassword) {
            let (title, text) = (t!("“{}” cannot be opened", name_of(&l)), e.to_string());
            if e.admin { app().restart_as_admin(h, &t!("“{}” may only be opened by an administrator", name_of(&l)), "", Some((self.side, l.path)), &[]) } else { form::tell(h, &title, &text) }
        }
    }
    /// Notice changes made by other programs.
    fn watch(&self, l: &Location) {
        if let Some(old) = self.watch.take() {
            old.store(true, Ordering::Relaxed);
        }
        if l.inner.is_some() || l.found.is_some() || remote::is_remote(&l.path) {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.watch.replace(Some(stop.clone()));
        let (path, side, h) = (wide_path(&l.path), self.side, app().window.get() as isize);
        std::thread::spawn(move || unsafe {
            // Names, sizes, attributes and times
            let c = FindFirstChangeNotificationW(path.as_ptr(), 0, 0x1 | 0x2 | 0x4 | 0x8 | 0x10);
            if c == INVALID_HANDLE_VALUE {
                return;
            }
            while !stop.load(Ordering::Relaxed) {
                if WaitForSingleObject(c, 500) == WAIT_OBJECT_0 {
                    PostMessageW(h as HWND, CHANGED, side, 0);
                    // Many changes at once are read once.
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    if FindNextChangeNotification(c) == 0 {
                        break;
                    }
                }
            }
            FindCloseChangeNotification(c);
        });
    }

    // ------------------------------------------------------------ rows

    pub fn cursor(&self) -> usize {
        next_item(self.list, -1, LVNI_FOCUSED).unwrap_or(0)
    }
    pub fn move_cursor(&self, row: usize) {
        set_state(self.list, -1, 0, LVIS_SELECTED | LVIS_FOCUSED);
        set_state(self.list, row as isize, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
        send(self.list, LVM_ENSUREVISIBLE, row, 0);
        self.anchor.set(row);
    }
    /// The item under the cursor, but not the way up.
    pub fn row(&self) -> Option<bifold_core::listing::Entry> {
        let l = self.listing.borrow();
        l.as_ref()?.row(self.cursor()).map(|r| r.0.clone()).filter(|e| !e.is(PARENT))
    }
    /// What a command works on: the selected items, else the one under the cursor.
    pub fn targets(&self) -> Vec<String> {
        let marked: Vec<String> = self.listing.borrow().as_ref().map(|l| l.selected_names().iter().map(|s| s.to_string()).collect()).unwrap_or_default();
        if marked.is_empty() { self.row().map(|r| vec![r.name]).unwrap_or_default() } else { marked }
    }
    pub fn target_paths(&self) -> Vec<PathBuf> {
        let l = self.at();
        if l.inner.is_some() { vec![] } else { self.targets().iter().map(|n| child(&l, n).path).collect() }
    }
    pub fn select(&self, f: impl FnOnce(&mut Listing)) {
        if let Some(l) = self.listing.borrow_mut().as_mut() {
            f(l);
        }
        redraw(self.list);
        self.update_status();
    }
    pub fn mark(&self) {
        let c = self.cursor();
        let row = self.row();
        self.select(|l| {
            let on = l.row(c).is_some_and(|r| r.1);
            if row.is_some() {
                l.select_row(c, !on);
            }
        });
        let n = self.listing.borrow().as_ref().map_or(0, Listing::len);
        if c + 1 < n {
            self.move_cursor(c + 1);
        }
    }
    fn click(&self, n: &NMITEMACTIVATE) {
        let Ok(i) = usize::try_from(n.iItem) else { return };
        if n.uKeyFlags & LVKF_CONTROL != 0 {
            self.select(|l| {
                let (on, up) = l.row(i).map_or((false, true), |r| (r.1, r.0.is(PARENT)));
                if !up {
                    l.select_row(i, !on);
                }
            });
        } else if n.uKeyFlags & LVKF_SHIFT != 0 {
            let a = self.anchor.get();
            self.select(|l| {
                for k in a.min(i)..=a.max(i) {
                    if l.row(k).is_some_and(|r| !r.0.is(PARENT)) {
                        l.select_row(k, true);
                    }
                }
            });
        } else {
            self.anchor.set(i);
        }
    }
    pub fn set_filter(&self) {
        let (c, hidden) = (self.criteria(), settings::with(|s| s.show_hidden));
        self.select(|l| {
            let _ = l.set_filter(c, hidden);
        });
        let n = self.listing.borrow().as_ref().map_or(0, Listing::len);
        send(self.list, LVM_SETITEMCOUNT, n, 0);
        self.move_cursor(0);
    }
    pub fn toggle_filter(&self, on: bool) {
        show(self.filter, on);
        if on {
            focus(self.filter);
        } else {
            set_text(self.filter, "");
            self.set_filter();
            focus(self.list);
        }
        app().layout();
    }
    fn sort_by(&self, column: i32) {
        let key = [SortKey::Name, SortKey::Size, SortKey::Modified][column.clamp(0, 2) as usize];
        let (old, down) = self.sort.get();
        self.sort.set((key, if old == key { !down } else { key != SortKey::Name }));
        let name = self.row().map(|r| r.name);
        let s = self.sort.get();
        self.select(|l| {
            let _ = l.set_sort(s.0, s.1);
        });
        if let Some(i) = name.and_then(|n| self.listing.borrow().as_ref()?.find(&n)) {
            self.move_cursor(i);
        }
        self.sort_mark();
    }
    fn sort_mark(&self) {
        let header = send(self.list, LVM_GETHEADER, 0, 0) as HWND;
        let (key, down) = self.sort.get();
        for (i, k) in [SortKey::Name, SortKey::Size, SortKey::Modified].iter().enumerate() {
            let mut d: HDITEMW = unsafe { std::mem::zeroed() };
            d.mask = HDI_FORMAT;
            send(header, HDM_GETITEMW, i, &raw mut d as isize);
            d.fmt = d.fmt & !(HDF_SORTUP | HDF_SORTDOWN) | if *k == key { if down { HDF_SORTDOWN } else { HDF_SORTUP } } else { 0 };
            send(header, HDM_SETITEMW, i, &raw const d as isize);
        }
    }
    pub fn columns(&self) -> [i32; 3] {
        [0, 1, 2].map(|i| send(self.list, LVM_GETCOLUMNWIDTH, i, 0) as i32 * 96 / px(self.list, 96))
    }
    pub fn update_status(&self) {
        let l = self.at();
        let t = self.listing.borrow().as_ref().map(|x| {
            let s = x.stats();
            if l.found.is_some() && s.files + s.dirs + s.hidden_by_filter == 0 {
                return t!("None of the files found is left here");
            }
            if s.selected_files + s.selected_dirs > 0 {
                return t!("{} selected · {}", count(s.selected_files + s.selected_dirs, "item"), bytes(s.selected_bytes));
            }
            let mut p = vec![];
            if s.dirs > 0 {
                p.push(count(s.dirs, "folder"));
            }
            p.push(count(s.files, "file"));
            p.push(bytes(s.bytes));
            if s.hidden_by_filter > 0 {
                p.push(t!("{} hidden by the filter", s.hidden_by_filter));
            }
            p.join(" · ")
        });
        set_text(self.status, &t.unwrap_or_default());
        let free = if l.inner.is_none() && !remote::is_remote(&l.path) { platform::free_space(&l.path) } else { None };
        set_text(self.space, &free.map(|f| t!("{} free", bytes(f))).unwrap_or_default());
    }
    // ------------------------------------------------------------ messages

    pub fn owns(&self, h: HWND) -> bool {
        [self.tab_bar, self.plus, self.places, self.path, self.list, self.filter].contains(&h)
    }
    pub fn notify(&self, p: *mut NMHDR) -> isize {
        // SAFETY: the code says which structure the header begins.
        unsafe {
            let n = NMHDR { ..*p };
            if n.hwndFrom == self.tab_bar {
                match n.code {
                    TCN_SELCHANGE => {
                        app().activate(self.side);
                        self.show_tab(send(self.tab_bar, TCM_GETCURSEL, 0, 0).max(0) as usize);
                    }
                    NM_RCLICK => self.tab_menu(),
                    _ => {}
                }
                return 0;
            }
            match n.code {
                LVN_GETDISPINFOW => {
                    let i = &mut (*p.cast::<NMLVDISPINFOW>()).item;
                    let l = self.listing.borrow();
                    let Some(((e, _), place, found)) = l.as_ref().and_then(|l| Some((l.row(i.iItem as usize)?, &l.location.path, l.location.found.is_some()))) else { return 0 };
                    if i.mask & LVIF_TEXT != 0 {
                        let t = match i.iSubItem {
                            0 if e.is(PARENT) => "[..]".into(),
                            0 if e.is(DISGUISED) => format!("⚠ {}", disguise::shown(&if found { found::shown(&e.name) } else { e.name.clone() })),
                            0 if found => found::shown(&e.name),
                            // Letters that Windows cannot have in names look like themselves here.
                            0 if remote::is_remote(&place) => remote::readable(&e.name),
                            0 => e.name.clone(),
                            1 if e.is(PARENT) || e.is(DIR) && !e.is(SIZE_KNOWN) => String::new(),
                            1 => bytes(e.size),
                            _ => date(e.mtime),
                        };
                        fill(i, &t);
                    }
                    if i.mask & LVIF_IMAGE != 0 {
                        i.iImage = icon(e.own_name(), e.is(DIR));
                    }
                    if i.mask & LVIF_STATE != 0 {
                        i.state = if e.is(HIDDEN) { LVIS_CUT } else { 0 };
                        i.stateMask = LVIS_CUT;
                    }
                }
                NM_CUSTOMDRAW => {
                    let d = &mut *p.cast::<NMLVCUSTOMDRAW>();
                    match d.nmcd.dwDrawStage {
                        CDDS_PREPAINT => return CDRF_NOTIFYITEMDRAW as isize,
                        CDDS_ITEMPREPAINT => {
                            let look = settings::with(|s| s.look.shown());
                            if let Some((e, on)) = self.listing.borrow().as_ref().and_then(|l| l.row(d.nmcd.dwItemSpec)) {
                                if let Some(c) = look {
                                    // The state that Windows tells here is wrong for lists that always show their cursor.
                                    let here = send(self.list, LVM_GETITEMSTATE, d.nmcd.dwItemSpec, LVIS_SELECTED as isize) != 0;
                                    let active = app().is_active(self.side);
                                    let (text, marked, back) = match (here, active) {
                                        (true, true) => (c.on_cursor, c.marked_on_cursor, c.cursor),
                                        (true, false) => (c.on_idle, c.marked_on_idle, c.idle),
                                        _ => (c.text, c.marked, if d.nmcd.dwItemSpec % 2 == 1 { c.band } else { c.back }),
                                    };
                                    let text = if on { marked } else if here { text } else if e.is(DISGUISED) { c.odd } else if e.is(ENCRYPTED) { c.locked } else if e.is(HIDDEN) { c.faint } else { text };
                                    (d.clrText, d.clrTextBk) = (ink(text), ink(back));
                                    // Otherwise Windows draws its own bar over it.
                                    d.nmcd.uItemState &= !(CDIS_SELECTED | CDIS_HOT | CDIS_FOCUS);
                                    return CDRF_NEWFONT as isize;
                                }
                                if on {
                                    (d.clrText, d.clrTextBk) = (rgb(176, 32, 32), rgb(255, 236, 214));
                                } else if e.is(DISGUISED) {
                                    d.clrText = rgb(200, 24, 24);
                                } else if e.is(ENCRYPTED) {
                                    d.clrText = rgb(0, 110, 60);
                                }
                            }
                            return CDRF_NEWFONT as isize;
                        }
                        _ => {}
                    }
                }
                // Why a name is red
                LVN_GETINFOTIPW => {
                    let f = &*p.cast::<NMLVGETINFOTIPW>();
                    let l = self.listing.borrow();
                    if let Some((e, _)) = l.as_ref().and_then(|l| l.row(f.iItem as usize)).filter(|r| r.0.is(DISGUISED)) {
                        let mut i = LVITEMW { cchTextMax: f.cchTextMax, pszText: f.pszText, ..std::mem::zeroed() };
                        fill(&mut i, &disguise::reasons(e.own_name()).join("\r\n"));
                    }
                }
                // Typing jumps to a name.
                LVN_ODFINDITEMW => {
                    let f = &*p.cast::<NMLVFINDITEMW>();
                    if f.lvfi.flags & LVFI_STRING != 0 && !f.lvfi.psz.is_null() {
                        let len = (0..).take_while(|i| *f.lvfi.psz.add(*i) != 0).count();
                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(f.lvfi.psz, len));
                        let at = self.listing.borrow().as_ref().and_then(|l| l.find_prefix(&s, f.iStart.max(0) as usize).or_else(|| l.find_prefix(&s, 0)));
                        return at.map_or(-1, |i| i as isize);
                    }
                    return -1;
                }
                LVN_ITEMCHANGED if (*p.cast::<NMLISTVIEW>()).uNewState & LVIS_FOCUSED != 0 => crate::app::follow(self.side),
                LVN_COLUMNCLICK => self.sort_by((*p.cast::<NMLISTVIEW>()).iSubItem),
                NM_CLICK => self.click(&*p.cast::<NMITEMACTIVATE>()),
                NM_DBLCLK if (*p.cast::<NMITEMACTIVATE>()).iItem >= 0 => app().open_item(self),
                NM_RCLICK => app().context_menu(self, cursor()),
                NM_SETFOCUS => app().activated(self.side),
                _ => {}
            }
        }
        0
    }
    pub fn show_places(&self) {
        let mut m: Vec<(String, bool, bool)> = vec![];
        let mut to: Vec<Option<PathBuf>> = vec![];
        let mut add = |t: String, p: Option<PathBuf>| {
            m.push((t, true, false));
            to.push(p);
        };
        for (d, label) in crate::app::drives() {
            add(if label.is_empty() { d.clone() } else { format!("{d}  {label}") }, Some(d.into()));
        }
        add(String::new(), None);
        let home = crate::app::home();
        add(t!("Home"), Some(home.clone()));
        for n in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"] {
            if home.join(n).is_dir() {
                add(i18n::tr(n).into(), Some(home.join(n)));
            }
        }
        if let Some(o) = std::env::var_os("OneDrive").map(PathBuf::from).filter(|p| p.is_dir()) {
            add("OneDrive".into(), Some(o));
        }
        let (favourites, servers) = settings::with(|s| (s.favourites.clone(), s.servers.clone()));
        add(String::new(), None);
        for s in servers {
            add(t!("Server: {}", s), Some(format!("remote://{s}").into()));
        }
        // Without a path: the command that adds one
        add(Command::Connect.title().into(), Some(PathBuf::new()));
        if !favourites.is_empty() {
            add(String::new(), None);
        }
        for f in favourites {
            add(f.clone(), Some(f.into()));
        }
        let r = window_rect(self.places);
        if let Some(Some(p)) = popup(app().window.get(), &m, POINT { x: r.left, y: r.bottom }).and_then(|i| to.get(i).cloned()) {
            app().activate(self.side);
            if p.as_os_str().is_empty() {
                return app().run(Command::Connect);
            }
            self.go_to_place(p);
            focus(self.list);
        }
    }
    pub fn go_to_place(&self, p: PathBuf) {
        let drives: Vec<_> = crate::app::drives().into_iter().map(|d| d.0.into()).collect();
        let p = bifold_core::listing::beside(&p, &drives, &self.at(), &app().panels[1 - self.side].at()).unwrap_or(p);
        self.go(folder(p), None);
    }
    pub fn row_point(&self) -> POINT {
        let mut r = RECT { left: LVIR_LABEL as i32, ..RECT::default() };
        send(self.list, LVM_GETITEMRECT, self.cursor(), &raw mut r as isize);
        let mut p = POINT { x: r.left, y: r.bottom };
        unsafe { ClientToScreen(self.list, &mut p) };
        p
    }
}
