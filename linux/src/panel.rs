//! One side of the window: tabs, path, list, filter and status.

use crate::app::app;
use crate::command::Command;
use crate::form;
use crate::format::{bytes, count, date};
use crate::jobs::{self, Show};
use crate::rows::Rows;
use crate::settings::{self, PanelState};
use crate::ui::{self, class, popup};
use bifold_core::{disguise, found, i18n, t};
use bifold_core::criteria::Criteria;
use bifold_core::error::{Error, Kind};
use bifold_core::listing::{BROKEN, DIR, DISGUISED, ENCRYPTED, HIDDEN, Listing, Location, PARENT, SIZE_KNOWN, SortKey};
use bifold_core::{platform, remote};
use gtk::prelude::*;
use gtk::{gdk, gio, glib, pango};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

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
    pub root: gtk::Box,
    tab_bar: gtk::Box,
    pub places: gtk::Button,
    pub path: gtk::Entry,
    pub view: gtk::ColumnView,
    model: Rows,
    at_row: gtk::SingleSelection,
    pub filter: gtk::Entry,
    status: gtk::Label,
    space: gtk::Label,
    pub tabs: RefCell<Vec<Tab>>,
    pub active: Cell<usize>,
    pub listing: RefCell<Option<Listing>>,
    pub loading: Cell<bool>,
    round: Cell<u64>,
    sort: Cell<(SortKey, bool)>,
    /// The header shows what the program chose; not a click.
    sorting: Cell<bool>,
    anchor: Cell<usize>,
    watch: RefCell<Option<gio::FileMonitor>>,
    waiting: Cell<bool>,
    /// The cells on the screen, by column
    cells: [RefCell<Vec<gtk::ListItem>>; 3],
    typed: RefCell<(String, Option<Instant>)>,
}
thread_local! {
    static ICONS: RefCell<HashMap<String, gio::Icon>> = RefCell::default();
    /// Archive passwords, for as long as the program runs.
    pub static PASSWORDS: RefCell<HashMap<PathBuf, String>> = RefCell::default();
}
const KEYS: [SortKey; 3] = [SortKey::Name, SortKey::Size, SortKey::Modified];

/// By type only, so that a slow disk does not hold up the list.
fn icon(name: &str, dir: bool) -> gio::Icon {
    let key = if dir { "/".to_string() } else { name.rsplit_once('.').map(|e| e.1.to_lowercase()).unwrap_or_default() };
    ICONS.with_borrow_mut(|m| {
        m.entry(key.clone()).or_insert_with(|| {
            let kind = if dir { "inode/directory".into() } else { gio::content_type_guess(Some(format!("x.{key}")), None::<&[u8]>).0 };
            gio::content_type_get_icon(&kind)
        }).clone()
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
        Some(i) if !i.is_empty() => format!("{}/{i}", l.path.display()),
        _ => l.path.display().to_string(),
    }
}
pub fn folder(p: impl Into<PathBuf>) -> Location {
    Location { path: p.into(), inner: None, found: None }
}
/// The enclosing folder, and the name to put the cursor on there.
pub fn parent(l: &Location) -> Option<(Location, String)> {
    // From search results to the folder that was searched
    if l.found.is_some() {
        return Some((folder(&l.path), String::new()));
    }
    // The scheme is not a folder.
    if remote::is_remote(&l.path) && l.path.components().count() < 3 {
        return None;
    }
    if let Some(i) = l.inner.as_deref().filter(|i| !i.is_empty()) {
        let (up, name) = i.rsplit_once('/').unwrap_or(("", i));
        return Some((Location { path: l.path.clone(), inner: Some(up.into()), found: None }, name.into()));
    }
    Some((folder(l.path.parent()?), l.path.file_name()?.to_string_lossy().into_owned()))
}
pub fn child(l: &Location, name: &str) -> Location {
    match &l.inner {
        Some(i) => Location { path: l.path.clone(), inner: Some(if i.is_empty() { name.into() } else { format!("{i}/{name}") }), found: None },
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
impl Panel {
    pub fn new(side: usize, s: &PanelState) -> Panel {
        let root = ui::column(2);
        root.add_css_class("bifold-panel");
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.set_size_request(240, 160);
        let tab_bar = ui::row(2);
        let scroll = gtk::ScrolledWindow::builder().child(&tab_bar).hscrollbar_policy(gtk::PolicyType::External).vscrollbar_policy(gtk::PolicyType::Never).hexpand(true).build();
        let flat = |t: &str, name: &str| {
            let b = gtk::Button::builder().label(t).has_frame(false).can_focus(false).tooltip_text(i18n::tr(name)).build();
            b.add_css_class("bifold-tool");
            b
        };
        let plus = flat("+", "New tab");
        let line = ui::row(0);
        line.append(&scroll);
        line.append(&plus);
        root.append(&line);
        let places = flat("▾", "Places and favourites");
        let path = gtk::Entry::builder().hexpand(true).build();
        path.add_css_class("bifold-path");
        path.update_property(&[gtk::accessible::Property::Label(i18n::tr("Folder"))]);
        let line = ui::row(2);
        line.append(&places);
        line.append(&path);
        root.append(&line);

        let model = Rows::new();
        let at_row = gtk::SingleSelection::builder().model(&model).autoselect(false).can_unselect(true).build();
        let view = gtk::ColumnView::builder().model(&at_row).build();
        view.add_css_class("bifold-list");
        view.add_css_class("data-table");
        let widths = settings::with(|s| s.columns);
        for (i, t) in ["Name", "Size", "Date modified"].iter().enumerate() {
            let f = gtk::SignalListItemFactory::new();
            f.connect_setup(move |_, x| app().panels[side].set_up(i, x.downcast_ref().expect("a cell")));
            f.connect_bind(move |_, x| {
                let (p, x): (_, &gtk::ListItem) = (&app().panels[side], x.downcast_ref().expect("a cell"));
                p.cells[i].borrow_mut().push(x.clone());
                p.draw(i, x);
            });
            f.connect_unbind(move |_, x| app().panels[side].cells[i].borrow_mut().retain(|c| c.upcast_ref::<glib::Object>() != x));
            let c = gtk::ColumnViewColumn::new(Some(i18n::tr(t)), Some(f));
            c.set_resizable(true);
            if i == 0 { c.set_expand(true) } else { c.set_fixed_width(widths[i].clamp(40, 1000)) }
            // The engine sorts; this makes the header react and show how.
            c.set_sorter(Some(&gtk::CustomSorter::new(|_, _| gtk::Ordering::Equal)));
            view.append_column(&c);
        }
        let scroll = gtk::ScrolledWindow::builder().child(&view).vexpand(true).hscrollbar_policy(gtk::PolicyType::Automatic).build();
        root.append(&scroll);
        let filter = gtk::Entry::builder().placeholder_text(i18n::tr("Show only names that contain…")).visible(false).build();
        root.append(&filter);
        let status = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
        let space = gtk::Label::builder().xalign(1.0).ellipsize(pango::EllipsizeMode::End).build();
        let line = ui::row(8);
        line.add_css_class("bifold-status");
        line.append(&status);
        line.append(&space);
        root.append(&line);

        let me = move || app();
        at_row.connect_selected_notify(move |_| crate::app::follow(side));
        plus.connect_clicked(move |_| {
            me().activate(side);
            me().panels[side].new_tab();
        });
        places.connect_clicked(move |_| me().panels[side].show_places());
        filter.connect_changed(move |_| me().panels[side].set_filter());
        view.connect_activate(move |_, _| {
            let a = me();
            glib::idle_add_local_once(move || a.open_item(&a.panels[side]));
        });
        let f = gtk::EventControllerFocus::new();
        f.connect_enter(move |_| me().activated(side));
        root.add_controller(f);
        // Beside the names
        let g = gtk::GestureClick::builder().button(0).build();
        let v = view.clone();
        g.connect_pressed(move |g, _, x, y| {
            me().activate(side);
            if g.current_button() == 3 {
                g.set_state(gtk::EventSequenceState::Claimed);
                me().context_menu(&me().panels[side], false, &v, x, y);
            }
        });
        scroll.add_controller(g);
        let d = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        d.connect_drop(move |_, v, _, _| {
            let Ok(l) = v.get::<gdk::FileList>() else { return false };
            let files: Vec<PathBuf> = l.files().iter().filter_map(|f| f.path()).collect();
            let a = me();
            // Dropped where they come from: nothing to do
            let same = a.panels[side].at();
            let ok = !files.is_empty() && !(same.found.is_some() && files.iter().all(|f| f.starts_with(&same.path))) && !(same.inner.is_none() && files.iter().all(|f| f.parent() == Some(&same.path)));
            if ok {
                glib::idle_add_local_once(move || a.receive(files, &a.panels[side]));
            }
            ok
        });
        scroll.add_controller(d);
        if let Some(s) = view.sorter() {
            s.connect_changed(move |s, _| {
                let s = s.downcast_ref::<gtk::ColumnViewSorter>().expect("the sorter of a list");
                let p = &me().panels[side];
                if p.sorting.get() {
                    return;
                }
                let Some(c) = s.primary_sort_column() else { return };
                let i = (0..3).find(|i| p.column(*i) == c).unwrap_or(0);
                p.sort_by(KEYS[i as usize], s.primary_sort_order() == gtk::SortType::Descending);
            });
        }

        let (tabs, active) = opened(s);
        let active = Cell::new(active);
        Panel {
            side, root, tab_bar, places, path, view, model, at_row, filter, status, space, tabs: RefCell::new(tabs), active, listing: RefCell::default(), loading: Cell::new(false),
            round: Cell::new(0), sort: Cell::new((s.sort, s.descending)), sorting: Cell::new(false), anchor: Cell::new(0), watch: RefCell::default(), waiting: Cell::new(false), cells: Default::default(), typed: RefCell::default(),
        }
    }
    fn column(&self, i: u32) -> gtk::ColumnViewColumn {
        self.view.columns().item(i).and_downcast().expect("three columns")
    }
    fn set_up(&self, i: usize, x: &gtk::ListItem) {
        let b = ui::row(6);
        b.add_css_class("bifold-cell");
        b.set_hexpand(true);
        let l = gtk::Label::builder().xalign(if i == 1 { 1.0 } else { 0.0 }).hexpand(true).ellipsize(if i == 0 { pango::EllipsizeMode::Middle } else { pango::EllipsizeMode::End }).build();
        if i == 0 {
            b.append(&gtk::Image::builder().pixel_size(16).build());
        }
        b.append(&l);
        x.set_child(Some(&b));
        x.set_focusable(false);
        let side = self.side;
        let g = gtk::GestureClick::builder().button(0).build();
        let item = x.downgrade();
        g.connect_pressed(move |g, _, px, py| {
            let (a, Some(x)) = (app(), item.upgrade()) else { return };
            let (p, i, state) = (&a.panels[side], x.position() as usize, g.current_event_state());
            if g.current_button() == 3 {
                g.set_state(gtk::EventSequenceState::Claimed);
                a.activate(side);
                p.move_cursor(i);
                if let Some(c) = x.child() {
                    a.context_menu(p, true, &c, px, py);
                }
            } else if g.current_button() == 1 && p.click(i, state) {
                g.set_state(gtk::EventSequenceState::Claimed);
                a.activate(side);
            }
        });
        b.add_controller(g);
        // Files can be dragged to the other panel and to other programs.
        let d = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
        let item = x.downgrade();
        d.connect_prepare(move |_, _, _| {
            let (a, x) = (app(), item.upgrade()?);
            let p = &a.panels[side];
            if p.at().inner.is_some() || remote::is_remote(&p.at().path) {
                return None;
            }
            let name = p.listing.borrow().as_ref()?.row(x.position() as usize).filter(|r| !r.0.is(PARENT)).map(|r| r.0.name.clone())?;
            // All selected items when it is one of them, else just this one
            let all = p.targets();
            let names = if all.contains(&name) { all } else { vec![name] };
            Some(crate::app::file_provider(&names.iter().map(|n| p.at().path.join(n)).collect::<Vec<_>>(), false))
        });
        b.add_controller(d);
    }
    fn draw(&self, i: usize, x: &gtk::ListItem) {
        let l = self.listing.borrow();
        let Some(child) = x.child() else { return };
        let Some((e, on)) = l.as_ref().and_then(|l| l.row(x.position() as usize)) else { return };
        let found = l.as_ref().is_some_and(|l| l.location.found.is_some());
        let text = match i {
            0 if e.is(PARENT) => "[..]".into(),
            0 if e.is(DISGUISED) => format!("⚠ {}", disguise::shown(&if found { found::shown(&e.name) } else { e.name.clone() })),
            0 if found => found::shown(&e.name),
            0 => e.name.clone(),
            1 if e.is(PARENT) || e.is(DIR) && !e.is(SIZE_KNOWN) => String::new(),
            1 => bytes(e.size),
            _ => date(e.mtime),
        };
        if let Some(t) = child.last_child().and_downcast::<gtk::Label>() {
            t.set_text(&text);
        }
        if let Some(p) = child.first_child().and_downcast::<gtk::Image>() {
            p.set_from_gicon(&icon(e.own_name(), e.is(DIR)));
        }
        class(&child, "bifold-faint", e.is(HIDDEN) || e.is(BROKEN));
        class(&child, "bifold-locked", e.is(ENCRYPTED));
        let odd = i == 0 && e.is(DISGUISED);
        class(&child, "bifold-odd", odd);
        child.set_tooltip_text(odd.then(|| disguise::reasons(e.own_name()).join("\n")).as_deref());
        // Never the row around it: while GTK builds one, asking for it frees it.
        class(&child, "bifold-marked", on);
    }
    /// Draw the visible rows again.
    fn redraw(&self) {
        for (i, c) in self.cells.iter().enumerate() {
            c.borrow().iter().for_each(|x| self.draw(i, x));
        }
    }
    fn resize(&self) {
        let n = self.listing.borrow().as_ref().map_or(0, Listing::len);
        self.model.resize(n);
        self.redraw();
    }
    pub fn state(&self) -> PanelState {
        let t = self.tabs.borrow();
        PanelState { tabs: t.iter().map(|t| t.at.lasting()).collect(), active: self.active.get(), locked: (0..t.len()).filter(|i| t[*i].locked).collect(), sort: self.sort.get().0, descending: self.sort.get().1 }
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
        let s = s.trim();
        if self.at().found.is_some() && s == display(&self.at()) {
            return self.reload(None);
        }
        let s = s.strip_prefix("file://").map_or_else(|| s.to_string(), |_| gio::File::for_uri(s).path().map_or(s.to_string(), |p| p.display().to_string()));
        if remote::is_remote(s.as_ref()) {
            return self.go(folder(s), None);
        }
        let mut p = match s.strip_prefix('~') {
            Some(r) if r.is_empty() || r.starts_with('/') => crate::app::home().join(r.trim_start_matches('/')),
            _ => self.at().path.join(&s),
        };
        // Without "." and "..", which the title and "up" would take for names
        if p.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir)) && !remote::is_remote(&p) {
            p = p.canonicalize().unwrap_or(p);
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
            return form::tell(&app().window, "This tab is locked", "Unlock it before you close it: right-click the tab, or press Ctrl+Shift+L.");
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
        while let Some(c) = self.tab_bar.first_child() {
            self.tab_bar.remove(&c);
        }
        let side = self.side;
        for (i, t) in self.tabs.borrow().iter().enumerate() {
            let l = gtk::Label::builder().label(name_of(&t.at)).ellipsize(pango::EllipsizeMode::Middle).max_width_chars(22).build();
            let b = ui::row(4);
            if t.locked {
                b.append(&gtk::Image::from_icon_name("changes-prevent-symbolic"));
            }
            b.append(&l);
            b.add_css_class("bifold-tab");
            b.set_tooltip_text(Some(&display(&t.at)));
            class(&b, "current", i == self.active.get());
            let g = gtk::GestureClick::builder().button(0).build();
            let w = b.clone();
            g.connect_pressed(move |g, _, x, y| {
                let (a, w, button) = (app(), w.clone(), g.current_button());
                // Not now: this removes the tab that was clicked.
                glib::idle_add_local_once(move || {
                    let p = &a.panels[side];
                    a.activate(side);
                    match button {
                        1 => p.show_tab(i),
                        2 => p.close_tab(i),
                        _ => p.tab_menu(i, &w, x, y),
                    }
                });
            });
            b.add_controller(g);
            self.tab_bar.append(&b);
        }
    }
    fn tab_menu(&self, i: usize, w: &gtk::Box, x: f64, y: f64) {
        let Some((locked, only)) = self.tabs.borrow().get(i).map(|t| (t.locked, self.tabs.borrow().len() == 1)) else { return };
        let m = [(i18n::tr(if locked { "Unlock Tab" } else { "Lock Tab" }).to_string(), true, false), (t!("Close Tab"), !locked && !only, false), (t!("New Tab"), true, false)];
        let side = self.side;
        popup(w, x, y, &m, move |k| {
            let a = app();
            let p = &a.panels[side];
            match k {
                0 => p.toggle_lock(i),
                1 => p.close_tab(i),
                _ => p.new_tab(),
            }
        });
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
            self.path.set_text(&display(&l));
            self.filter.set_text("");
            self.filter.set_visible(false);
        }
        let password = PASSWORDS.with_borrow(|p| p.get(&l.path).cloned());
        let (sort, hidden, filter) = (self.sort.get(), settings::with(|s| s.show_hidden), self.criteria());
        let side = self.side;
        jobs::run("", Show::quietly(&app().window), move |_| {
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
        Criteria { pattern: self.filter.text().into(), mode: bifold_core::criteria::Mode::Contains, ..Criteria::default() }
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
        let keyboard = self.has_keyboard();
        self.resize();
        self.anchor.set(at);
        self.place_cursor(at, keyboard);
        self.sort_mark();
        self.update_status();
        if fresh {
            self.watch(&l);
        }
        app().update_state();
        crate::app::follow(self.side);
    }
    fn failed(&self, e: Error) {
        let l = self.at();
        let h = &app().window;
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
            self.path.set_text(&display(&self.at()));
        } else {
            self.listing.replace(None);
            self.resize();
        }
        self.update_status();
        crate::app::follow(self.side);
        if !e.is_cancelled() && !matches!(e.kind, Kind::PasswordRequired | Kind::WrongPassword) {
            if e.admin {
                let side = self.side;
                let what = "If you continue, Bifold may read such folders until you end administrator access or have not used it for five minutes.";
                return app().offer_admin(h, &t!("“{}” may only be opened by an administrator", name_of(&l)), what, move || app().panels[side].go(l, None));
            }
            form::tell(h, &t!("“{}” cannot be opened", name_of(&l)), &e.to_string());
        }
    }
    /// Notice changes made by other programs.
    fn watch(&self, l: &Location) {
        if let Some(old) = self.watch.take() {
            old.cancel();
        }
        if l.inner.is_some() || l.found.is_some() || remote::is_remote(&l.path) {
            return;
        }
        let Ok(m) = gio::File::for_path(&l.path).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) else { return };
        let side = self.side;
        m.connect_changed(move |_, _, _, _| {
            let p = &app().panels[side];
            // Several changes in a row are read once.
            if !p.waiting.replace(true) {
                glib::timeout_add_local_once(Duration::from_millis(250), move || {
                    let p = &app().panels[side];
                    p.waiting.set(false);
                    if !p.loading.get() {
                        p.reload(None);
                    }
                });
            }
        });
        self.watch.replace(Some(m));
    }

    // ------------------------------------------------------------ rows

    pub fn cursor(&self) -> usize {
        match self.at_row.selected() {
            gtk::INVALID_LIST_POSITION => 0,
            i => i as usize,
        }
    }
    /// True while the keyboard belongs to this list.
    pub fn has_keyboard(&self) -> bool {
        let f = gtk::prelude::GtkWindowExt::focus(&app().window);
        app().side.get() == self.side && f.is_none_or(|w| w == self.view || w.is_ancestor(&self.view))
    }
    pub fn move_cursor(&self, row: usize) {
        self.anchor.set(row);
        self.place_cursor(row, self.has_keyboard());
    }
    pub fn place_cursor(&self, row: usize, keyboard: bool) {
        if row >= self.model.n_items() as usize {
            if keyboard {
                // An empty list cannot have the keyboard; nothing else shall.
                gtk::prelude::GtkWindowExt::set_focus(&app().window, None::<&gtk::Widget>);
            }
            return;
        }
        let f = if keyboard { gtk::ListScrollFlags::SELECT | gtk::ListScrollFlags::FOCUS } else { gtk::ListScrollFlags::SELECT };
        if keyboard && !gtk::prelude::GtkWindowExt::focus(&app().window).is_some_and(|w| w.is_ancestor(&self.view)) {
            self.view.grab_focus();
        }
        self.view.scroll_to(row as u32, None, f, None);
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
        if l.inner.is_some() { vec![] } else { self.targets().iter().map(|n| l.path.join(n)).collect() }
    }
    pub fn select(&self, f: impl FnOnce(&mut Listing)) {
        if let Some(l) = self.listing.borrow_mut().as_mut() {
            f(l);
        }
        self.redraw();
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
    /// True when the click was used up for selecting.
    fn click(&self, i: usize, state: gdk::ModifierType) -> bool {
        let (ctrl, shift) = (state.contains(gdk::ModifierType::CONTROL_MASK), state.contains(gdk::ModifierType::SHIFT_MASK));
        if ctrl {
            self.select(|l| {
                let (on, up) = l.row(i).map_or((false, true), |r| (r.1, r.0.is(PARENT)));
                if !up {
                    l.select_row(i, !on);
                }
            });
            self.move_cursor(i);
        } else if shift {
            let a = self.anchor.get();
            self.select(|l| {
                for k in a.min(i)..=a.max(i) {
                    if l.row(k).is_some_and(|r| !r.0.is(PARENT)) {
                        l.select_row(k, true);
                    }
                }
            });
            self.move_cursor(i);
            // The next one extends from the same place.
            self.anchor.set(a);
        } else {
            self.anchor.set(i);
        }
        ctrl || shift
    }
    /// Typing jumps to a name.
    pub fn type_ahead(&self, c: char) {
        let (mut text, last) = self.typed.take();
        if last.is_none_or(|t| t.elapsed() > Duration::from_millis(1200)) {
            text.clear();
        }
        text.push(c);
        // The same letter again: the next name with it
        let first = text.chars().next().unwrap_or(c);
        let again = text.chars().count() > 1 && text.chars().all(|x| x == first);
        let (what, from) = if again { (first.to_string(), self.cursor() + 1) } else { (text.clone(), if text.chars().count() == 1 { self.cursor() + 1 } else { self.cursor() }) };
        let at = self.listing.borrow().as_ref().and_then(|l| l.find_prefix(&what, from).or_else(|| l.find_prefix(&what, 0)));
        at.inspect(|i| self.move_cursor(*i));
        self.typed.replace((text, Some(Instant::now())));
    }
    pub fn set_filter(&self) {
        let (c, hidden) = (self.criteria(), settings::with(|s| s.show_hidden));
        self.select(|l| {
            let _ = l.set_filter(c, hidden);
        });
        self.resize();
        self.move_cursor(0);
    }
    pub fn toggle_filter(&self, on: bool) {
        self.filter.set_visible(on);
        if on {
            self.filter.grab_focus();
        } else {
            self.filter.set_text("");
            self.set_filter();
            self.place_cursor(self.cursor(), true);
        }
    }
    fn sort_by(&self, key: SortKey, down: bool) {
        self.sort.set((key, down));
        let name = self.row().map(|r| r.name);
        self.select(|l| {
            let _ = l.set_sort(key, down);
        });
        if let Some(i) = name.and_then(|n| self.listing.borrow().as_ref()?.find(&n)) {
            self.move_cursor(i);
        }
    }
    pub fn sort_mark(&self) {
        let (key, down) = self.sort.get();
        let i = KEYS.iter().position(|k| *k == key).unwrap_or(0) as u32;
        self.sorting.set(true);
        self.view.sort_by_column(Some(&self.column(i)), if down { gtk::SortType::Descending } else { gtk::SortType::Ascending });
        self.sorting.set(false);
    }
    pub fn columns(&self) -> [i32; 3] {
        [0, 1, 2].map(|i| self.column(i).fixed_width())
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
                p.push(t!("{} not shown", s.hidden_by_filter));
            }
            p.join(" · ")
        });
        self.status.set_text(&t.unwrap_or_default());
        let free = if l.inner.is_none() && !remote::is_remote(&l.path) { platform::free_space(&l.path) } else { None };
        self.space.set_text(&free.map(|f| t!("{} free", bytes(f))).unwrap_or_default());
    }
    pub fn show_places(&self) {
        let mut m: Vec<ui::Line> = vec![];
        let mut to: Vec<Option<PathBuf>> = vec![];
        let mut add = |t: String, p: Option<PathBuf>| {
            m.push((t, true, false));
            to.push(p);
        };
        let home = crate::app::home();
        add(t!("Home"), Some(home.clone()));
        use glib::UserDirectory::*;
        for d in [Desktop, Documents, Downloads, Pictures, Music, Videos] {
            if let Some(p) = glib::user_special_dir(d).filter(|p| *p != home && p.is_dir()) {
                add(p.file_name().unwrap_or_default().to_string_lossy().into_owned(), Some(p));
            }
        }
        add(String::new(), None);
        add(t!("Whole Computer  /"), Some("/".into()));
        for (name, p) in crate::app::drives() {
            add(format!("{name}  {}", p.display()), Some(p));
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
        let side = self.side;
        popup(&self.places, 0.0, self.places.height() as f64, &m, move |i| {
            if let Some(Some(p)) = to.get(i).cloned() {
                app().activate(side);
                if p.as_os_str().is_empty() {
                    return app().run(Command::Connect);
                }
                app().panels[side].go_to_place(p);
            }
        });
    }
    pub fn go_to_place(&self, p: PathBuf) {
        let drives: Vec<_> = crate::app::drives().into_iter().map(|d| d.1).chain(["/".into()]).collect();
        let p = bifold_core::listing::beside(&p, &drives, &self.at(), &app().panels[1 - self.side].at()).unwrap_or(p);
        self.go(folder(p), None);
    }
}
