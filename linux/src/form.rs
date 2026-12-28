//! Questions to the person: a title, a message, some fields and buttons.

use crate::ui::{self, class, column, label, paragraph, row};
use bifold_core::i18n::tr;
use bifold_core::look;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

/// The window that a question belongs to.
pub type Owner<'a> = &'a gtk::Window;
pub enum Field {
    Text { label: &'static str, value: String, secret: bool },
    /// A program, with a button to look for it
    Program { label: &'static str, value: String },
    /// Something to do on a web page, with a button that opens it
    Step { text: String, url: &'static str },
    /// A remark across the whole width
    Note(String),
    /// Text to read, in letters of equal width
    Report(String),
    Check { label: String, on: bool },
    Choice { label: &'static str, items: Vec<String>, at: usize },
    /// Written "#rrggbb", chosen in the system's own palette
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

enum Input {
    Text(gtk::Editable),
    Report,
    Check(gtk::CheckButton),
    Choice(gtk::DropDown),
    Colour(gtk::ColorDialogButton),
}
/// Told the number of a choice that has changed
pub type Follow = Box<dyn Fn(&Form, usize)>;
fn written(b: &gtk::ColorDialogButton) -> String {
    let c = b.rgba();
    look::write([c.red(), c.green(), c.blue()].map(|v| (v * 255.0).round() as u8))
}
fn colour(s: &str) -> gdk::RGBA {
    let c = look::parse(s).unwrap_or([255; 3]).map(|v| v as f32 / 255.0);
    gdk::RGBA::new(c[0], c[1], c[2], 1.0)
}
pub struct Form {
    pub window: gtk::Window,
    inputs: Vec<Input>,
    buttons: Vec<gtk::Button>,
    /// The number of the pressed button, or `None` for a way out.
    done: Rc<RefCell<Option<Option<usize>>>>,
}
type Script = Box<dyn FnOnce(&Form)>;
thread_local! {
    /// Set by the self-test: what to do with the dialogs that will come.
    pub static SCRIPT: RefCell<Option<VecDeque<Script>>> = const { RefCell::new(None) };
    pub static UNEXPECTED: RefCell<Vec<String>> = RefCell::default();
}
pub fn testing() -> bool {
    SCRIPT.with_borrow(|s| s.is_some())
}
impl Form {
    pub fn set(&self, i: usize, v: &str) {
        match &self.inputs[i] {
            Input::Text(e) => e.set_text(v),
            Input::Report => {}
            Input::Check(c) => c.set_active(v == "1"),
            Input::Choice(d) => d.set_selected(v.parse().unwrap_or(0)),
            Input::Colour(b) => b.set_rgba(&colour(v)),
        }
    }
    /// For the self-test
    pub fn value(&self, i: usize) -> String {
        self.values()[i].clone()
    }
    pub fn press(&self, i: usize) {
        self.buttons[i].emit_clicked();
    }
    fn values(&self) -> Vec<String> {
        self.inputs.iter().map(|f| match f {
            Input::Text(e) => e.text().to_string(),
            Input::Report => String::new(),
            Input::Check(c) => (c.is_active() as u8).to_string(),
            Input::Choice(d) => d.selected().to_string(),
            Input::Colour(b) => written(b),
        }).collect()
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
pub fn ask(owner: &gtk::Window, title: &str, message: &str, fields: Vec<Field>, buttons: &[&str]) -> Option<Answer> {
    ask_and_follow(owner, title, message, fields, buttons, None)
}
pub fn ask_and_follow(owner: &gtk::Window, title: &str, message: &str, fields: Vec<Field>, buttons: &[&str], follow: Option<Follow>) -> Option<Answer> {
    let _open = Open::new();
    let (title, message) = (tr(title), tr(message));
    let window = gtk::Window::builder().title("Bifold").modal(true).transient_for(owner).resizable(false).destroy_with_parent(true).build();
    let all = column(12);
    ui::margin(&all, 18);
    let head = paragraph(title);
    head.add_css_class("bifold-title");
    all.append(&head);
    if !message.is_empty() {
        let m = paragraph(message);
        m.set_selectable(true);
        m.set_can_focus(false);
        all.append(&m);
    }
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(8).build();
    let mut inputs = vec![];
    for (i, f) in fields.into_iter().enumerate() {
        let i = i as i32;
        let named = |t: &str, w: &gtk::Widget| {
            let l = label(t);
            l.set_mnemonic_widget(Some(w));
            w.set_hexpand(true);
            grid.attach(&l, 0, i, 1, 1);
            grid.attach(w, 1, i, 1, 1);
        };
        inputs.push(match f {
            Field::Text { label, value, secret } => {
                let e: gtk::Editable = if secret {
                    gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).width_chars(38).build().upcast()
                } else {
                    gtk::Entry::builder().activates_default(true).width_chars(38).build().upcast()
                };
                e.set_text(&value);
                named(label, e.upcast_ref());
                Input::Text(e)
            }
            Field::Colour { label, value } => {
                let b = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().modal(true).with_alpha(false).build()));
                b.set_rgba(&colour(&value));
                named(label, b.upcast_ref());
                b.set_hexpand(false);
                b.set_halign(gtk::Align::Start);
                Input::Colour(b)
            }
            Field::Folder { label, value } => {
                let e = gtk::Entry::builder().activates_default(true).width_chars(30).hexpand(true).text(value).build();
                let find = gtk::Button::with_label(tr("Choose…"));
                let (w, to) = (window.downgrade(), e.clone());
                find.connect_clicked(move |_| {
                    let to = to.clone();
                    gtk::FileDialog::builder().modal(true).build().select_folder(w.upgrade().as_ref(), gtk::gio::Cancellable::NONE, move |f| {
                        if let Some(p) = f.ok().and_then(|f| f.path()) {
                            to.set_text(&p.display().to_string());
                        }
                    });
                });
                let both = row(6);
                both.append(&e);
                both.append(&find);
                named(label, both.upcast_ref());
                Input::Text(e.upcast())
            }
            Field::Program { label, value } => {
                let e = gtk::Entry::builder().activates_default(true).width_chars(30).hexpand(true).text(value).build();
                let look = gtk::Button::with_label(tr("Choose…"));
                let (w, to) = (window.downgrade(), e.clone());
                look.connect_clicked(move |_| {
                    let to = to.clone();
                    gtk::FileDialog::builder().modal(true).build().open(w.upgrade().as_ref(), gtk::gio::Cancellable::NONE, move |f| {
                        if let Some(p) = f.ok().and_then(|f| f.path()) {
                            to.set_text(&p.display().to_string());
                        }
                    });
                });
                let both = row(6);
                both.append(&e);
                both.append(&look);
                named(label, both.upcast_ref());
                Input::Text(e.upcast())
            }
            Field::Step { text, url } => {
                let b = gtk::Button::with_label(tr("Open"));
                b.set_valign(gtk::Align::Center);
                b.update_property(&[gtk::accessible::Property::Label(&format!("{}: {text}", tr("Open")))]);
                let w = window.downgrade();
                b.connect_clicked(move |_| gtk::UriLauncher::new(url).launch(w.upgrade().as_ref(), gtk::gio::Cancellable::NONE, |_| {}));
                let l = paragraph(&text);
                l.set_hexpand(true);
                l.set_selectable(true);
                l.set_can_focus(false);
                let both = row(12);
                both.append(&l);
                both.append(&b);
                grid.attach(&both, 0, i, 2, 1);
                Input::Report
            }
            Field::Note(s) => {
                let l = paragraph(&s);
                l.add_css_class("dim-label");
                grid.attach(&l, 0, i, 2, 1);
                Input::Report
            }
            Field::Report(s) => {
                let v = gtk::TextView::builder().editable(false).monospace(true).cursor_visible(false).left_margin(8).right_margin(8).top_margin(6).bottom_margin(6).build();
                v.buffer().set_text(&s);
                let high = 24 + 18 * (s.lines().count() as i32).clamp(2, 18);
                let w = gtk::ScrolledWindow::builder().child(&v).has_frame(true).min_content_width(620).min_content_height(high).build();
                grid.attach(&w, 0, i, 2, 1);
                Input::Report
            }
            Field::Check { label, on } => {
                let c = gtk::CheckButton::builder().label(label).active(on).build();
                // Return answers the question; the space bar ticks the box.
                let keys = gtk::EventControllerKey::new();
                keys.set_propagation_phase(gtk::PropagationPhase::Capture);
                let w = window.downgrade();
                keys.connect_key_pressed(move |_, k, _, _| {
                    if ![gdk::Key::Return, gdk::Key::KP_Enter, gdk::Key::ISO_Enter].contains(&k) {
                        return glib::Propagation::Proceed;
                    }
                    if let Some(b) = w.upgrade().and_then(|w| w.default_widget()) {
                        b.activate();
                    }
                    glib::Propagation::Stop
                });
                c.add_controller(keys);
                grid.attach(&c, 0, i, 2, 1);
                Input::Check(c)
            }
            Field::Choice { label, items, at } => {
                let d = gtk::DropDown::from_strings(&items.iter().map(String::as_str).collect::<Vec<_>>());
                if items.len() > 40 {
                    d.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
                    d.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
                    d.set_enable_search(true);
                }
                d.set_selected(at as u32);
                named(label, d.upcast_ref());
                Input::Choice(d)
            }
        });
    }
    if !inputs.is_empty() {
        all.append(&grid);
    }
    let done = Rc::new(RefCell::new(None));
    let line = row(8);
    let mut made = vec![];
    line.set_halign(gtk::Align::End);
    line.set_margin_top(6);
    // The answer people mostly want is at the right, as elsewhere on Linux.
    for (i, b) in buttons.iter().enumerate().rev() {
        let w = gtk::Button::with_label(tr(b));
        let d = done.clone();
        let out = *b == "Cancel" || i > 0 && *b == "Close";
        w.connect_clicked(move |_| _ = d.replace(Some((!out).then_some(i))));
        if i == 0 {
            let danger = ["Delete", "Replace", "Stop and Exit", "Extract Anyway"].contains(b);
            class(&w, if danger { "destructive-action" } else { "suggested-action" }, true);
            window.set_default_widget(Some(&w));
        }
        line.append(&w);
        made.insert(0, w);
    }
    all.append(&line);
    window.set_child(Some(&all));
    let keys = gtk::EventControllerKey::new();
    let d = done.clone();
    keys.connect_key_pressed(move |_, k, _, _| {
        if k == gdk::Key::Escape {
            d.replace(Some(None));
        }
        if k == gdk::Key::Escape { glib::Propagation::Stop } else { glib::Propagation::Proceed }
    });
    window.add_controller(keys);
    let d = done.clone();
    window.connect_close_request(move |_| {
        d.replace(Some(None));
        glib::Propagation::Stop
    });
    let form = Rc::new(Form { window: window.clone(), inputs, buttons: made, done });
    if let Some(f) = follow {
        let f = Rc::new(f);
        for (i, input) in form.inputs.iter().enumerate() {
            if let Input::Choice(d) = input {
                let (f, form) = (f.clone(), Rc::downgrade(&form));
                d.connect_selected_notify(move |_| if let Some(form) = form.upgrade() { f(&form, i) });
            }
        }
    }
    window.present();
    match form.inputs.first() {
        Some(Input::Text(e)) => {
            e.grab_focus();
            e.select_region(0, -1);
        }
        Some(Input::Check(c)) => _ = c.grab_focus(),
        Some(Input::Report) => _ = window.default_widget().map(|w| w.grab_focus()),
        Some(Input::Choice(c)) => _ = c.grab_focus(),
        Some(Input::Colour(c)) => _ = c.grab_focus(),
        None => _ = window.default_widget().map(|w| w.grab_focus()),
    }
    if testing() {
        ui::pump();
        match SCRIPT.with_borrow_mut(|s| s.as_mut().and_then(|s| s.pop_front())) {
            Some(f) => f(&form),
            None => {
                UNEXPECTED.with_borrow_mut(|u| u.push(format!("{title}: {message}")));
                form.done.replace(Some(None));
            }
        }
    }
    let button = ui::wait_for(&form.done);
    let values = form.values();
    window.destroy();
    owner.present();
    button.map(|button| Answer { button, values })
}
/// The system's own window for a new file
pub fn choose_new_file(owner: &gtk::Window, name: &str, then: impl FnOnce(PathBuf) + 'static) {
    gtk::FileDialog::builder().modal(true).initial_name(name).build().save(Some(owner), gtk::gio::Cancellable::NONE, move |f| if let Some(p) = f.ok().and_then(|f| f.path()) { then(p) });
}
pub fn choose_json(owner: &gtk::Window, then: impl FnOnce(PathBuf) + 'static) {
    let kind = gtk::FileFilter::new();
    kind.add_suffix("json");
    // Asking goes on after this window has gone.
    gtk::FileDialog::builder().modal(true).default_filter(&kind).build().open(Some(owner), gtk::gio::Cancellable::NONE, move |f| if let Some(p) = f.ok().and_then(|f| f.path()) {
        glib::idle_add_local_once(move || then(p));
    });
}
pub fn tell(owner: &gtk::Window, title: &str, message: &str) {
    ask(owner, title, message, vec![], &["OK"]);
}
pub fn confirm(owner: &gtk::Window, title: &str, message: &str, yes: &str) -> bool {
    ask(owner, title, message, vec![], &[yes, "Cancel"]).is_some()
}
