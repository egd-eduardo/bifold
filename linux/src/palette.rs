//! The command palette: type a few letters of what you want to do, press Return.

use crate::addons::{self, Entry};
use crate::app::app;
use crate::{bar, form, ui};
use bifold_core::addons::rank;
use bifold_core::i18n::tr;
use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct Palette {
    pub window: gtk::Window,
    pub field: gtk::Entry,
    list: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    all: Vec<Entry>,
    shown: RefCell<Vec<usize>>,
}
thread_local! { pub static NOW: RefCell<Option<Rc<Palette>>> = const { RefCell::new(None) }; }

pub fn show() {
    close();
    let window = gtk::Window::builder().title(tr("Command Palette")).transient_for(&app().window).decorated(false).destroy_with_parent(true).default_width(560).default_height(420).build();
    window.add_css_class("bifold-palette");
    ui::class(&window, "bifold-dark", ui::dark(&app().window));
    let field = gtk::Entry::builder().placeholder_text(tr("Type what you want to do")).build();
    field.update_property(&[gtk::accessible::Property::Label(tr("Command Palette"))]);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).activate_on_single_click(true).build();
    let scroll = gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let all = ui::column(8);
    ui::margin(&all, 10);
    all.append(&field);
    all.append(&scroll);
    window.set_child(Some(&all));
    let x = Rc::new(Palette { window: window.clone(), field: field.clone(), list: list.clone(), scroll, all: addons::entries(), shown: RefCell::default() });
    let y = Rc::downgrade(&x);
    field.connect_changed(move |_| if let Some(y) = y.upgrade() { y.filter() });
    let y = Rc::downgrade(&x);
    list.connect_row_activated(move |_, r| if let Some(y) = y.upgrade() { y.run(r.index().max(0) as usize) });
    let k = gtk::EventControllerKey::new();
    k.set_propagation_phase(gtk::PropagationPhase::Capture);
    let y = Rc::downgrade(&x);
    k.connect_key_pressed(move |_, k, _, _| if y.upgrade().is_some_and(|y| y.key(k)) { glib::Propagation::Stop } else { glib::Propagation::Proceed });
    window.add_controller(k);
    // A click anywhere else puts it away.
    let was = Cell::new(false);
    window.connect_is_active_notify(move |w| {
        if was.replace(w.is_active()) && !w.is_active() && !form::testing() {
            glib::idle_add_local_once(close);
        }
    });
    window.connect_close_request(|_| {
        glib::idle_add_local_once(close);
        glib::Propagation::Stop
    });
    NOW.set(Some(x.clone()));
    x.filter();
    window.present();
    field.grab_focus();
}
pub fn close() {
    if let Some(x) = NOW.take() {
        x.window.destroy();
        let a = app();
        a.window.present();
        a.activate(a.side.get());
    }
}
impl Palette {
    pub fn titles(&self) -> Vec<String> {
        self.shown.borrow().iter().map(|i| self.all[*i].title.clone()).collect()
    }
    fn filter(&self) {
        let titles: Vec<_> = self.all.iter().map(|e| e.title.as_str()).collect();
        let v = rank(&self.field.text(), &titles);
        self.list.remove_all();
        let scale = app().window.scale_factor();
        for e in v.iter().map(|i| &self.all[*i]) {
            let line = ui::row(10);
            ui::margin(&line, 4);
            line.append(&bar::image(&e.picture, scale));
            let title = gtk::Label::builder().label(&e.title).xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::End).build();
            line.append(&title);
            let detail = ui::label(&e.detail);
            detail.add_css_class("bifold-faint");
            line.append(&detail);
            self.list.append(&line);
        }
        self.shown.replace(v);
        self.pick(0);
    }
    fn at(&self) -> usize {
        self.list.selected_row().map_or(0, |r| r.index().max(0) as usize)
    }
    fn pick(&self, i: usize) {
        let n = self.shown.borrow().len();
        let Some(r) = self.list.row_at_index(i.min(n.saturating_sub(1)) as i32) else { return };
        self.list.select_row(Some(&r));
        // The field keeps the focus, so screen readers are told of the choice.
        self.field.update_relation(&[gtk::accessible::Relation::ActiveDescendant(r.upcast_ref())]);
        // Bring it into view; right after a change the rows have no place yet.
        if let Some(b) = r.compute_bounds(&self.list) {
            let v = self.scroll.vadjustment();
            v.clamp_page(b.y() as f64, (b.y() + b.height()) as f64);
        }
    }
    pub fn key(&self, k: gdk::Key) -> bool {
        let at = self.at();
        match k {
            gdk::Key::Down => self.pick(at + 1),
            gdk::Key::Up => self.pick(at.saturating_sub(1)),
            gdk::Key::Page_Down => self.pick(at + 10),
            gdk::Key::Page_Up => self.pick(at.saturating_sub(10)),
            gdk::Key::Return | gdk::Key::KP_Enter => self.run(at),
            gdk::Key::Escape => _ = glib::idle_add_local_once(close),
            _ => return false,
        }
        true
    }
    /// After the key or click is over, because a command may ask something.
    fn run(&self, i: usize) {
        let Some(k) = self.shown.borrow().get(i).copied() else { return };
        glib::idle_add_local_once(move || {
            let Some(x) = NOW.with_borrow(Clone::clone) else { return };
            close();
            addons::choose(&x.all[k]);
        });
    }
}
