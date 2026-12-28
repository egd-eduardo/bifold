//! Shows the file under the cursor beside the panels.

use crate::app::app;
use crate::jobs::{self, Show};
use crate::peek::{self, Content, Subject};
use crate::ui::{self, class};
use bifold_core::i18n::tr;
use gtk::gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use gtk::{gdk, glib, pango};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::time::Duration;

pub const LEAST: i32 = 200;
/// More pixels than this are not worth the memory they take.
const PIXELS: i64 = 100_000_000;
pub struct Pane {
    pub root: gtk::Box,
    pub shut: gtk::Button,
    name: gtk::Label,
    info: gtk::Label,
    /// Shows one of the next three
    stack: gtk::Stack,
    note: gtk::Label,
    pub text: gtk::TextView,
    picture: gtk::Picture,
    now: RefCell<Subject>,
    round: Cell<u64>,
}
impl Pane {
    pub fn new(close: impl Fn() + 'static) -> Pane {
        let root = ui::column(6);
        root.add_css_class("bifold-preview");
        root.set_size_request(LEAST, -1);
        root.update_property(&[gtk::accessible::Property::Label(tr("Preview Pane"))]);
        let line = |c: &str| {
            let l = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(pango::EllipsizeMode::Middle).build();
            l.add_css_class(c);
            l
        };
        let (name, info) = (line("bifold-name"), line("bifold-info"));
        let titles = ui::column(1);
        titles.append(&name);
        titles.append(&info);
        let shut = gtk::Button::builder().icon_name("window-close-symbolic").has_frame(false).can_focus(false).valign(gtk::Align::Start).tooltip_text(tr("Close")).build();
        shut.connect_clicked(move |_| close());
        let head = ui::row(6);
        head.append(&titles);
        head.append(&shut);
        root.append(&head);

        let note = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).valign(gtk::Align::Center).build();
        ui::margin(&note, 8);
        note.add_css_class("dim-label");
        let text = gtk::TextView::builder().editable(false).cursor_visible(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).left_margin(6).right_margin(6).top_margin(6).bottom_margin(6).build();
        text.add_css_class("bifold-text");
        text.update_property(&[gtk::accessible::Property::Label(tr("File content"))]);
        let picture = gtk::Picture::builder().can_shrink(true).content_fit(gtk::ContentFit::ScaleDown).build();
        let stack = gtk::Stack::builder().vexpand(true).hhomogeneous(false).build();
        stack.add_named(&note, Some("note"));
        stack.add_named(&gtk::ScrolledWindow::builder().child(&text).build(), Some("text"));
        stack.add_named(&picture, Some("picture"));
        root.append(&stack);
        let p = Pane { root, shut, name, info, stack, note, text, picture, now: RefCell::default(), round: Cell::new(0) };
        p.head(&Subject::default());
        p
    }
    /// The cursor or the folder has changed. Walking quickly through a list
    /// reads nothing until the cursor rests.
    pub fn follow(&self) {
        let round = self.round.get() + 1;
        self.round.set(round);
        if self.root.is_visible() {
            glib::timeout_add_local_once(Duration::from_millis(120), move || {
                let a = app();
                // A panel that is still reading tells again when it has finished.
                if a.preview.round.get() == round && !a.panel().loading.get() {
                    a.preview.show(Subject::of(a.panel()));
                }
            });
        }
    }
    /// Forget everything, so that nothing is read while the pane is hidden.
    pub fn clear(&self) {
        self.round.set(self.round.get() + 1);
        self.head(&Subject::default());
        self.now.take();
    }
    fn head(&self, s: &Subject) {
        self.name.set_text(&s.name);
        self.name.set_tooltip_text(Some(&s.name).filter(|n| !n.is_empty()).map(|n| n.as_str()));
        class(&self.name, "odd", s.odd);
        self.info.set_text(&s.info(false));
        if let Some(n) = s.note() {
            self.say(n);
        }
    }
    fn show(&self, s: Subject) {
        if *self.now.borrow() == s {
            return;
        }
        self.head(&s);
        self.now.replace(s.clone());
        let Some(file) = s.file.clone() else { return };
        let size = self.root.width().max(self.root.height()).clamp(512, 1536) * self.root.scale_factor();
        jobs::run("", Show::quietly(&app().window), move |_| Ok(peek::read(&file, |p| picture(p, size))), move |r| {
            let a = app();
            let me = &a.preview;
            // The cursor may be somewhere else by now.
            if *me.now.borrow() != s {
                return;
            }
            match r {
                Ok(Content::Picture(t)) => {
                    me.picture.set_paintable(Some(&t));
                    me.turn("picture");
                }
                Ok(Content::Text(t, more)) => {
                    let b = me.text.buffer();
                    b.set_text(&t);
                    b.place_cursor(&b.start_iter());
                    me.info.set_text(&me.now.borrow().info(more));
                    me.turn("text");
                    // Not by asking for the first letter: without a size yet, the text would stop a little beside it.
                    [me.text.vadjustment(), me.text.hadjustment()].into_iter().flatten().for_each(|a| a.set_value(0.0));
                }
                Ok(Content::Note(s)) => me.say(&s),
                Err(e) => me.say(&e.to_string()),
            }
        });
    }
    fn say(&self, s: &str) {
        self.note.set_text(s);
        self.turn("note");
    }
    /// Show one kind of content and let go of the others.
    fn turn(&self, kind: &str) {
        self.stack.set_visible_child_name(kind);
        if kind != "text" {
            self.text.buffer().set_text("");
        }
        if kind != "picture" {
            self.picture.set_paintable(None::<&gdk::Texture>);
        }
    }

    // --------------------------------------------------------- for the tests

    pub fn path(&self) -> String {
        self.now.borrow().path.clone()
    }
    pub fn head_text(&self) -> (String, String, bool) {
        (self.name.text().into(), self.info.text().into(), self.now.borrow().odd)
    }
    /// The text or the note that is shown
    pub fn content(&self) -> String {
        let b = self.text.buffer();
        match self.stack.visible_child_name().as_deref() {
            Some("text") => b.text(&b.start_iter(), &b.end_iter(), true).into(),
            Some("note") => self.note.text().into(),
            _ => String::new(),
        }
    }
    pub fn width(&self) -> i32 {
        if self.root.is_visible() { self.root.width() } else { 0 }
    }
    /// Width and height of the picture that is shown
    pub fn size(&self) -> Option<(i32, i32)> {
        self.picture.paintable().map(|p| (p.intrinsic_width(), p.intrinsic_height()))
    }
}
/// A picture, made small while it is read, and turned as the camera was held.
fn picture(p: &Path, size: i32) -> Option<gdk::Texture> {
    let (_, w, h) = Pixbuf::file_info(p)?;
    if w < 1 || h < 1 || w as i64 * h as i64 > PIXELS {
        return None;
    }
    let b = if w.max(h) > size { Pixbuf::from_file_at_scale(p, size, size, true) } else { Pixbuf::from_file(p) }.ok()?;
    let b = b.apply_embedded_orientation().unwrap_or(b);
    let kind = if b.has_alpha() { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
    Some(gdk::MemoryTexture::new(b.width(), b.height(), kind, &b.read_pixel_bytes(), b.rowstride() as usize).upcast())
}
