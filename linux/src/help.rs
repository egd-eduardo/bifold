//! The help behind F1: topics on the left, the steps on the right.

use crate::app::{app, browse};
use crate::command::ALL;
use crate::{settings, ui};
use bifold_core::help::{self, Topic};
use bifold_core::i18n::tr;
use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use std::cell::RefCell;
use std::rc::Rc;

pub struct Help {
    pub window: gtk::Window,
    pub field: gtk::SearchEntry,
    list: gtk::ListBox,
    page: gtk::Label,
    heading: gtk::Label,
    scroll: gtk::ScrolledWindow,
    pub watch: gtk::Button,
    all: Vec<Topic>,
    shown: RefCell<Vec<usize>>,
}
thread_local! { pub static NOW: RefCell<Option<Rc<Help>>> = const { RefCell::new(None) }; }

pub fn show() {
    if let Some(x) = NOW.with_borrow(Clone::clone) {
        x.window.present();
        x.field.grab_focus();
        return;
    }
    let window = gtk::Window::builder().title(tr("Bifold Help")).default_width(820).default_height(560).transient_for(&app().window).destroy_with_parent(true).build();
    // Without a delay, so that Return and the arrows act on what is shown
    let field = gtk::SearchEntry::builder().placeholder_text(tr("Search the help")).search_delay(0).build();
    field.update_property(&[gtk::accessible::Property::Label(tr("Search the help"))]);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
    let left = ui::column(8);
    left.set_width_request(250);
    left.append(&field);
    left.append(&gtk::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build());
    let heading = gtk::Label::builder().xalign(0.0).wrap(true).build();
    heading.add_css_class("title-2");
    let page = gtk::Label::builder().xalign(0.0).yalign(0.0).wrap(true).wrap_mode(pango::WrapMode::WordChar).selectable(true).vexpand(true).build();
    let right = ui::column(12);
    ui::margin(&right, 14);
    right.append(&heading);
    right.append(&page);
    let scroll = gtk::ScrolledWindow::builder().child(&right).hexpand(true).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let both = ui::row(12);
    both.append(&left);
    both.append(&scroll);
    let button = |t| gtk::Button::with_label(tr(t));
    let (keys, film, watch) = (button("Keyboard Shortcuts"), button("Watch the Overview"), button("Watch in the Video"));
    let line = ui::row(8);
    keys.set_hexpand(true);
    keys.set_halign(gtk::Align::Start);
    film.set_visible(help::overview().is_some());
    [&keys, &film, &watch].into_iter().for_each(|b| line.append(b));
    let whole = ui::column(10);
    ui::margin(&whole, 12);
    whole.append(&both);
    whole.append(&line);
    window.set_child(Some(&whole));
    keys.connect_clicked(|_| _ = glib::idle_add_local_once(crate::tools::shortcuts));
    film.connect_clicked(|_| _ = help::overview().inspect(|u| browse(u)));

    let x = Rc::new(Help { window: window.clone(), field: field.clone(), list: list.clone(), page, heading, scroll, watch: watch.clone(), all: help::topics(), shown: RefCell::default() });
    let y = Rc::downgrade(&x);
    watch.connect_clicked(move |_| if let Some(u) = y.upgrade().and_then(|y| y.topic()?.video.clone()) { browse(&u) });
    let y = Rc::downgrade(&x);
    field.connect_search_changed(move |_| if let Some(y) = y.upgrade() { y.filter() });
    let y = Rc::downgrade(&x);
    list.connect_row_selected(move |_, _| if let Some(y) = y.upgrade() { y.fill() });
    let k = gtk::EventControllerKey::new();
    k.set_propagation_phase(gtk::PropagationPhase::Capture);
    let y = Rc::downgrade(&x);
    k.connect_key_pressed(move |_, k, _, _| if y.upgrade().is_some_and(|y| y.key(k)) { glib::Propagation::Stop } else { glib::Propagation::Proceed });
    window.add_controller(k);
    window.connect_close_request(|_| {
        NOW.take();
        glib::Propagation::Proceed
    });
    x.filter();
    NOW.set(Some(x));
    window.present();
    field.grab_focus();
}
impl Help {
    fn at(&self) -> usize {
        self.list.selected_row().map_or(0, |r| r.index().max(0) as usize)
    }
    pub fn topic(&self) -> Option<&Topic> {
        self.shown.borrow().get(self.at()).map(|i| &self.all[*i])
    }
    pub fn text(&self) -> String {
        self.page.text().into()
    }
    fn filter(&self) {
        let v = help::find(&self.field.text(), &self.all);
        // Removing rows moves the selection, which must not show old topics.
        self.shown.replace(vec![]);
        self.list.remove_all();
        self.shown.replace(v.clone());
        for t in v.iter().map(|i| &self.all[*i]) {
            let l = gtk::Label::builder().label(t.title).xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
            ui::margin(&l, 5);
            self.list.append(&l);
        }
        self.list.select_row(self.list.row_at_index(0).as_ref());
        self.fill();
    }
    fn fill(&self) {
        let t = self.topic();
        self.watch.set_visible(t.is_some_and(|t| t.video.is_some()));
        self.heading.set_text(t.map_or("", |t| t.title));
        let own = settings::with(|s| s.shortcuts.clone());
        // As they are set now, not as they came
        let keys = |t: &Topic| t.commands.iter().filter_map(|n| ALL.iter().find(|c| c.name() == *n)).map(|c| (c.title().trim_end_matches('…').to_string(), c.keys(&own).iter().map(|k| k.display()).collect::<Vec<_>>().join(",  "))).collect::<Vec<_>>();
        self.page.set_text(&t.map_or_else(|| tr("Nothing found. Try another word.").to_string(), |t| help::text(t, &keys(t))));
        self.scroll.vadjustment().set_value(0.0);
    }
    pub fn key(&self, k: gdk::Key) -> bool {
        let to = match k {
            gdk::Key::Down => self.at() as i32 + 1,
            gdk::Key::Up => self.at() as i32 - 1,
            gdk::Key::Escape => {
                self.window.close();
                return true;
            }
            _ => return false,
        };
        if let Some(r) = self.list.row_at_index(to) {
            self.list.select_row(Some(&r));
        }
        true
    }
}
