//! Looks at a file as text or as bytes, a page at a time, without changing it.

use bifold_core::i18n::tr;
use bifold_core::t;
use crate::app::{app, open_file};
use crate::form::{self, tell};
use crate::format::bytes;
use crate::panel::folder;
use crate::ui;
use bifold_core::view::{self, Page};
use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const PAGE: usize = 128 * 1024;
const ROWS: usize = 4096;
const ENCODINGS: [&str; 7] = ["Automatic", "UTF-8", "UTF-16LE", "UTF-16BE", "windows-1252", "windows-1251", "Shift_JIS"];

pub struct Viewer {
    pub window: gtk::Window,
    path: PathBuf,
    text: gtk::TextView,
    /// Bytes, Previous Part, Next Part
    parts: [gtk::Button; 3],
    encoding: gtk::DropDown,
    status: gtk::Label,
    hex: Cell<bool>,
    offset: Cell<u64>,
    next: Cell<u64>,
    size: Cell<u64>,
    last: RefCell<String>,
}
thread_local! { pub static LAST: RefCell<Option<Rc<Viewer>>> = const { RefCell::new(None) }; }

pub fn show(p: &Path) {
    let probe = match view::probe(p) {
        Ok(x) => x,
        Err(e) => return tell(&app().window, "The file cannot be shown", &e.to_string()),
    };
    let window = gtk::Window::builder().title(format!("{} – Bifold", p.file_name().unwrap_or_default().to_string_lossy())).default_width(880).default_height(640).transient_for(&app().window).build();
    let line = ui::row(6);
    ui::margin(&line, 6);
    let button = |t: &str| {
        let b = gtk::Button::with_label(tr(t));
        line.append(&b);
        b
    };
    let (mode, find, back, on) = (button("Bytes"), button("Find…"), button("Previous Part"), button("Next Part"));
    let encoding = gtk::DropDown::from_strings(&ENCODINGS.map(tr));
    encoding.set_tooltip_text(Some(tr("How the letters are stored")));
    line.append(&encoding);
    let (program, panel) = (button("Open in Program"), button("Show in Panel"));
    let text = gtk::TextView::builder().editable(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).left_margin(10).right_margin(10).top_margin(8).bottom_margin(8).build();
    let status = gtk::Label::builder().xalign(0.0).ellipsize(pango::EllipsizeMode::End).build();
    status.add_css_class("bifold-status");
    let all = ui::column(0);
    all.append(&line);
    all.append(&gtk::ScrolledWindow::builder().child(&text).vexpand(true).build());
    all.append(&status);
    window.set_child(Some(&all));
    let v = Rc::new(Viewer { window: window.clone(), path: p.into(), text, parts: [mode.clone(), back.clone(), on.clone()], encoding, status, hex: Cell::new(probe.binary), offset: Cell::new(0), next: Cell::new(0), size: Cell::new(probe.size), last: RefCell::default() });
    let does = |b: &gtk::Button, f: fn(&Viewer)| {
        let v = Rc::downgrade(&v);
        b.connect_clicked(move |_| {
            let v = v.clone();
            glib::idle_add_local_once(move || if let Some(v) = v.upgrade() { f(&v) });
        });
    };
    does(&mode, |v| v.toggle());
    does(&find, |v| v.find(false));
    does(&back, |v| v.turn(-1));
    does(&on, |v| v.turn(1));
    does(&program, |v| open_file(&v.path));
    does(&panel, |v| {
        let name = v.path.file_name().map(|n| n.to_string_lossy().into_owned());
        app().panel().go(folder(v.path.parent().unwrap_or(&v.path)), name);
        app().window.present();
    });
    let w = Rc::downgrade(&v);
    v.encoding.connect_selected_notify(move |_| if let Some(v) = w.upgrade() {
        v.offset.set(0);
        v.load();
    });
    let k = gtk::EventControllerKey::new();
    k.set_propagation_phase(gtk::PropagationPhase::Capture);
    // The window owns the viewer, and lets go of it when it closes.
    let own = RefCell::new(Some(v.clone()));
    k.connect_key_pressed(move |_, k, _, state| {
        let Some(v) = own.borrow().clone() else { return glib::Propagation::Proceed };
        let (ctrl, shift) = (state.contains(gdk::ModifierType::CONTROL_MASK), state.contains(gdk::ModifierType::SHIFT_MASK));
        match k {
            gdk::Key::F3 if shift => v.find(true),
            gdk::Key::Escape | gdk::Key::F3 => {
                own.take();
                v.window.close();
            }
            gdk::Key::F4 => v.toggle(),
            gdk::Key::F7 => v.find(false),
            gdk::Key::f if ctrl => v.find(false),
            gdk::Key::Page_Down if ctrl => v.turn(1),
            gdk::Key::Page_Up if ctrl => v.turn(-1),
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    window.add_controller(k);
    window.connect_close_request(|w| {
        LAST.with_borrow_mut(|l| if l.as_ref().is_some_and(|v| v.window == *w) { *l = None });
        glib::Propagation::Proceed
    });
    v.load();
    window.present();
    v.text.grab_focus();
    LAST.set(Some(v));
}
impl Viewer {
    pub fn content(&self) -> String {
        let b = self.text.buffer();
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }
    fn load(&self) {
        let r = if self.hex.get() {
            view::hex(&self.path, self.offset.get(), ROWS)
        } else {
            let e = self.encoding.selected() as usize;
            view::text(&self.path, self.offset.get(), PAGE, (e > 0 && e < ENCODINGS.len()).then(|| ENCODINGS[e]))
        };
        match r {
            Ok(Page { text: t, offset, next, size, encoding }) => {
                self.offset.set(offset);
                self.next.set(next);
                self.size.set(size);
                // Text in GTK stops at a zero.
                let b = self.text.buffer();
                b.set_text(&t.replace("\r\n", "\n").replace('\0', "\u{2400}"));
                b.place_cursor(&b.start_iter());
                self.text.scroll_to_mark(&b.get_insert(), 0.0, false, 0.0, 0.0);
                let part = if next < size || offset > 0 { t!("  ·  part {} to {}", bytes(offset), bytes(next)) } else { String::new() };
                self.status.set_text(&format!("{}  ·  {}{part}", bytes(size), if self.hex.get() { tr("bytes") } else { &encoding }));
            }
            Err(e) => self.status.set_text(&e.to_string()),
        }
        self.parts[0].set_label(tr(if self.hex.get() { "Text" } else { "Bytes" }));
        self.parts[1].set_sensitive(self.offset.get() > 0);
        self.parts[2].set_sensitive(self.next.get() < self.size.get());
        self.encoding.set_sensitive(!self.hex.get());
    }
    pub fn toggle(&self) {
        self.hex.set(!self.hex.get());
        self.offset.set(0);
        self.load();
        self.text.grab_focus();
    }
    fn turn(&self, by: i64) {
        let size = if self.hex.get() { ROWS as u64 * 16 } else { PAGE as u64 };
        let to = if by > 0 { self.next.get() } else { self.offset.get().saturating_sub(size) };
        if to < self.size.get() && to != self.offset.get() {
            self.offset.set(to);
            self.load();
        }
    }
    pub fn found(&self) -> Option<String> {
        let b = self.text.buffer();
        b.selection_bounds().map(|(x, y)| b.text(&x, &y, true).to_string())
    }
    /// Look for text from the cursor on, and through the parts that follow.
    pub fn find(&self, again: bool) {
        if !again || self.last.borrow().is_empty() {
            let Some(a) = form::ask(&self.window, "Find", "", vec![form::text("Text:", self.last.borrow().as_str())], &["Find", "Cancel"]) else { return };
            self.last.replace(a.text(0).into());
        }
        let what = self.last.borrow().clone();
        if what.is_empty() {
            return;
        }
        let start = self.offset.get();
        let b = self.text.buffer();
        let mut from = b.selection_bounds().map_or_else(|| b.iter_at_mark(&b.get_insert()), |s| s.1);
        loop {
            if let Some((x, y)) = from.forward_search(&what, gtk::TextSearchFlags::CASE_INSENSITIVE, None) {
                b.select_range(&x, &y);
                self.text.scroll_to_mark(&b.get_insert(), 0.1, false, 0.0, 0.0);
                self.text.grab_focus();
                return;
            }
            if self.next.get() >= self.size.get() {
                break;
            }
            self.turn(1);
            from = b.start_iter();
        }
        if self.offset.get() != start {
            self.offset.set(start);
            self.load();
        }
        tell(&self.window, "Nothing more was found", &t!("“{}”", what));
    }
}
