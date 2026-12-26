//! Small icon buttons with explanations: a row at the top of the window, or a
//! column between the panels. A right-click changes which ones are there.

use bifold_core::i18n::tr;
use bifold_core::t;
use crate::addons::{self, Button};
use crate::command::{ALL, CENTRE, Command, TOOLBAR};
use crate::settings;
use crate::ui::{self, class, popup};
use gtk::graphene::Point;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;
use std::time::Duration;

/// The sizes in the file of pictures, which all systems share.
const SIZES: [i32; 10] = [16, 20, 25, 30, 35, 40, 45, 50, 60, 80];
const SIZE: i32 = 20;
thread_local! {
    static PICTURES: (Vec<u8>, HashMap<&'static str, usize>) = {
        let mut v = vec![];
        flate2::read::ZlibDecoder::new(&include_bytes!("../../windows/assets/icons.bin")[..]).read_to_end(&mut v).expect("the pictures are part of the program");
        (v, include_str!("../../windows/assets/icons.txt").lines().enumerate().map(|(i, n)| (n, i)).collect())
    };
    static BARS: RefCell<Vec<Rc<Bar>>> = RefCell::default();
}
fn picture(name: &str, scale: i32) -> Option<gdk::Texture> {
    PICTURES.with(|(data, names)| {
        let at = *names.get(name)?;
        let k = SIZES.iter().position(|s| *s >= SIZE * scale).unwrap_or(SIZES.len() - 1);
        let skip: usize = SIZES[..k].iter().map(|s| (s * s * 4) as usize * names.len()).sum();
        let s = SIZES[k];
        let one = (s * s * 4) as usize;
        let pixels = glib::Bytes::from(&data[skip + at * one..][..one]);
        Some(gdk::MemoryTexture::new(s, s, gdk::MemoryFormat::B8g8r8a8Premultiplied, &pixels, s as usize * 4).upcast())
    })
}
/// A picture, and on a tile the first letter of the person's own command.
pub fn image((name, letter): &(String, String), scale: i32) -> gtk::Widget {
    let w = gtk::Image::from_paintable(picture(name, scale).as_ref());
    w.set_pixel_size(SIZE);
    if letter.is_empty() {
        return w.upcast();
    }
    let l = gtk::Label::builder().label(letter).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    l.add_css_class("bifold-letter");
    let o = gtk::Overlay::builder().child(&w).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    o.add_overlay(&l);
    o.upcast()
}
/// Buttons that a bar does not have yet.
fn more(now: &[String]) -> Vec<Button> {
    let own = settings::with(|s| s.addons.clone());
    ALL.iter().filter(|c| PICTURES.with(|x| x.1.contains_key(c.name()))).map(|c| Button::Do(*c)).chain(own.into_iter().map(Button::Own)).filter(|b| !now.iter().any(|n| n == b.id())).collect()
}

pub struct Bar {
    pub outer: gtk::ScrolledWindow,
    pub widget: gtk::Box,
    upright: bool,
    /// Buttons; `None` is a line.
    items: RefCell<Vec<(Option<Button>, gtk::Widget)>>,
    /// What the mouse went down on while the buttons are not locked
    held: Cell<Option<usize>>,
    /// Where it would go
    marker: Cell<Option<usize>>,
    /// The explanation that is shown or about to be
    tip: RefCell<Option<gtk::Popover>>,
    hot: Cell<Option<usize>>,
    run: Box<dyn Fn(Button)>,
    state: Box<dyn Fn(&Button) -> (bool, bool)>,
}
impl Bar {
    /// `state` says whether a command can be used, and whether it is on.
    /// `divide` moves the border between the panels.
    pub fn new(upright: bool, run: impl Fn(Button) + 'static, state: impl Fn(&Button) -> (bool, bool) + 'static, divide: impl Fn(f64) + 'static) -> Rc<Bar> {
        let widget = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
        widget.add_css_class("bifold-bar");
        widget.set_valign(if upright { gtk::Align::Fill } else { gtk::Align::Center });
        let outer = gtk::ScrolledWindow::builder().child(&widget).build();
        // What does not fit can be reached with the wheel.
        let (never, outside) = (gtk::PolicyType::Never, gtk::PolicyType::External);
        if upright { outer.set_policy(never, outside) } else { outer.set_policy(outside, never) }
        let b = Rc::new(Bar { outer, widget, upright, items: RefCell::default(), held: Cell::new(None), marker: Cell::new(None), tip: RefCell::default(), hot: Cell::new(None), run: Box::new(run), state: Box::new(state) });
        BARS.with_borrow_mut(|x| x.push(b.clone()));

        let drag = gtk::GestureDrag::new();
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        let x = b.clone();
        drag.connect_drag_begin(move |_, px, py| {
            x.hide_tip();
            x.held.set(x.place(px, py).filter(|_| !settings::with(|s| s.lock_bars)));
        });
        let x = b.clone();
        let dividing = Rc::new(Cell::new(false));
        let d = dividing.clone();
        drag.connect_drag_update(move |g, dx, dy| {
            let Some((sx, sy)) = g.start_point() else { return };
            if x.held.get().is_some() {
                if dx.abs().max(dy.abs()) > 4.0 || x.marker.get().is_some() {
                    // From here on it is not a click.
                    g.set_state(gtk::EventSequenceState::Claimed);
                    x.mark(x.target(sx + dx, sy + dy));
                }
            } else if x.upright && (d.get() || x.place(sx, sy).is_none_or(|i| x.items.borrow()[i].0.is_none())) {
                // Between the buttons, the column is what people drag.
                d.set(true);
                g.set_state(gtk::EventSequenceState::Claimed);
                divide(dx);
            }
        });
        let x = b.clone();
        drag.connect_drag_end(move |g, dx, dy| {
            dividing.set(false);
            let to = g.start_point().and_then(|(sx, sy)| x.target(sx + dx, sy + dy));
            let marked = BARS.with_borrow(|b| b.iter().any(|b| b.marker.get().is_some()));
            x.mark(None);
            // Dropped anywhere else, it stays where it was.
            if let (true, Some(from), Some((to, at))) = (marked, x.held.take(), to) {
                // This gesture lives in the bar that is about to change.
                let x = x.clone();
                glib::idle_add_local_once(move || x.move_to(from, &to, at));
            }
        });
        b.widget.add_controller(drag);

        let click = gtk::GestureClick::builder().button(3).propagation_phase(gtk::PropagationPhase::Capture).build();
        let x = b.clone();
        click.connect_pressed(move |g, _, px, py| {
            g.set_state(gtk::EventSequenceState::Claimed);
            x.menu(px, py);
        });
        b.widget.add_controller(click);

        let motion = gtk::EventControllerMotion::new();
        let x = b.clone();
        motion.connect_motion(move |_, px, py| {
            let i = x.place(px, py).filter(|i| x.items.borrow()[*i].0.is_some());
            if i != x.hot.get() {
                x.hide_tip();
                x.hot.set(i);
                if let Some(i) = i {
                    let y = x.clone();
                    // Soon: not everybody knows what a picture means.
                    glib::timeout_add_local_once(Duration::from_millis(250), move || if y.hot.get() == Some(i) && y.held.get().is_none() { y.show_tip(i) });
                }
            }
        });
        let x = b.clone();
        motion.connect_leave(move |_| x.hide_tip());
        b.widget.add_controller(motion);
        let x = b.clone();
        b.widget.connect_scale_factor_notify(move |_| x.layout());
        b
    }
    pub fn commands(&self) -> Vec<Command> {
        self.buttons().iter().filter_map(|b| if let Button::Do(c) = b { Some(*c) } else { None }).collect()
    }
    pub fn buttons(&self) -> Vec<Button> {
        self.items.borrow().iter().filter_map(|i| i.0.clone()).collect()
    }
    fn show_tip(&self, i: usize) {
        let items = self.items.borrow();
        let Some((Some(c), w)) = items.get(i) else { return };
        if self.tip.borrow().is_some() || !w.is_mapped() {
            return;
        }
        let text = c.tip();
        let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
        let all = ui::column(2);
        let head = ui::label(first);
        head.add_css_class("heading");
        all.append(&head);
        all.append(&ui::label(rest));
        let p = gtk::Popover::builder().child(&all).autohide(false).can_focus(false).can_target(false).position(if self.upright { gtk::PositionType::Right } else { gtk::PositionType::Bottom }).build();
        p.add_css_class("bifold-tip");
        p.set_parent(w);
        p.popup();
        self.tip.replace(Some(p));
    }
    pub fn hide_tip(&self) {
        self.hot.set(None);
        if let Some(p) = self.tip.take() {
            p.unparent();
        }
    }
    fn saved(&self) -> Vec<String> {
        settings::with(|s| if self.upright { &s.centre } else { &s.toolbar }.iter().filter(|n| *n == "|" || Button::named(n).is_some()).cloned().collect())
    }
    fn save(&self, v: Vec<String>) {
        settings::update(|s| if self.upright { s.centre = v } else { s.toolbar = v });
        self.layout();
    }
    pub fn layout(&self) {
        self.hide_tip();
        while let Some(c) = self.widget.first_child() {
            self.widget.remove(&c);
        }
        let mut items = vec![];
        for (i, n) in self.saved().iter().enumerate() {
            let Some(c) = Button::named(n) else {
                let s = gtk::Separator::new(if self.upright { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical });
                self.widget.append(&s);
                items.push((None, s.upcast()));
                continue;
            };
            let w = image(&c.picture(), self.widget.scale_factor());
            let b = gtk::Button::builder().child(&w).has_frame(false).can_focus(false).focus_on_click(false).build();
            b.add_css_class("bifold-tool");
            b.update_property(&[gtk::accessible::Property::Label(c.title()), gtk::accessible::Property::Description(&c.explanation())]);
            if self.upright && i == 0 {
                b.set_margin_top(28);
            }
            let me = BARS.with_borrow(|b| b.iter().find(|b| b.upright == self.upright).cloned());
            let does = c.clone();
            b.connect_clicked(move |_| if let Some(m) = &me { m.push(&does) });
            self.widget.append(&b);
            items.push((Some(c), b.upcast()));
        }
        self.items.replace(items);
        self.update();
    }
    /// Which buttons can be used now, and which are on.
    pub fn update(&self) {
        for (c, w) in self.items.borrow().iter() {
            if let Some(c) = c {
                let (can, on) = (self.state)(c);
                w.set_sensitive(can);
                class(w, "on", on);
            }
        }
    }
    pub fn click(&self, c: Command) {
        self.push(&Button::Do(c));
    }
    /// Press a button as GTK does it. For the self-test.
    pub fn press(&self, b: &Button) -> bool {
        let w = self.items.borrow().iter().find(|i| i.0.as_ref() == Some(b)).and_then(|i| i.1.clone().downcast::<gtk::Button>().ok());
        w.filter(|w| w.is_mapped() && w.is_sensitive()).inspect(|w| w.emit_clicked()).is_some()
    }
    pub fn push(&self, b: &Button) {
        self.hide_tip();
        if self.buttons().contains(b) && (self.state)(b).0 {
            (self.run)(b.clone());
        }
    }
    fn menu(self: &Rc<Self>, x: f64, y: f64) {
        self.hide_tip();
        let at = self.place(x, y);
        let now = self.saved();
        let free = !settings::with(|s| s.lock_bars);
        let more = more(&now);
        let what = at.map(|i| Button::named(&now[i]).map_or(t!("Separator"), |b| t!("“{}”", b.title())));
        let own = at.and_then(|i| if let Some(Button::Own(a)) = Button::named(&now[i]) { Some(a) } else { None });
        let mut m = vec![
            (t!("Lock Buttons"), true, !free), (String::new(), true, false),
            (t!("Remove {}", what.as_deref().unwrap_or(tr("Button"))), free && at.is_some(), false), (t!("Add Button…"), free && !more.is_empty(), false), (t!("Add Your Own Command…"), free, false),
            (t!("Insert Separator"), free, false), (t!("Use Standard Buttons"), free, false), (String::new(), true, false),
            (tr(if self.upright { "Hide Centre Buttons" } else { "Hide Toolbar" }).into(), true, false),
        ];
        if let Some(a) = &own {
            m.extend([(String::new(), true, false), (t!("Edit “{}”…", a.name), true, false)]);
        }
        let b = self.clone();
        popup(&self.widget, x, y, &m, move |i| {
            let mut now = b.saved();
            match i {
                0 => settings::update(|s| s.lock_bars = free),
                2 => {
                    at.inspect(|i| drop(now.remove(*i)));
                    b.save(now);
                }
                3 => {
                    let names: Vec<_> = more.iter().map(|b| (b.title().to_string(), true, false)).collect();
                    let (b, more) = (b.clone(), more.clone());
                    popup(&b.widget.clone(), x, y, &names, move |k| {
                        let mut now = b.saved();
                        now.insert(at.map_or(now.len(), |i| i + 1).min(now.len()), more[k].id().into());
                        b.save(now);
                    });
                }
                4 => addons::edit(&crate::app::app().window, None, b.upright),
                5 => {
                    now.insert(at.unwrap_or(now.len()), "|".into());
                    b.save(now);
                }
                6 => b.save(if b.upright { CENTRE } else { TOOLBAR }.iter().map(|s| s.to_string()).collect()),
                8 => (b.run)(Button::Do(if b.upright { Command::ToggleCentre } else { Command::ToggleToolbar })),
                10 => addons::edit(&crate::app::app().window, own.clone(), b.upright),
                _ => {}
            }
        });
    }

    // ------------------------------------------------------------ dragging

    fn bounds(&self, i: usize) -> Option<(f64, f64, f64, f64)> {
        let r = self.items.borrow().get(i)?.1.compute_bounds(&self.widget)?;
        Some((r.x() as f64, r.y() as f64, (r.x() + r.width()) as f64, (r.y() + r.height()) as f64))
    }
    /// The button or line at a point.
    fn place(&self, x: f64, y: f64) -> Option<usize> {
        (0..self.items.borrow().len()).find(|i| self.bounds(*i).is_some_and(|(l, t, r, b)| x >= l && x < r && y >= t && y < b))
    }
    /// The bar at a point of this one, and the place there: before the item with this number.
    fn target(&self, x: f64, y: f64) -> Option<(Rc<Bar>, usize)> {
        BARS.with_borrow(|bars| bars.iter().find_map(|b| {
            let p = self.widget.compute_point(&b.widget, &Point::new(x as f32, y as f32))?;
            let (x, y) = (p.x() as f64, p.y() as f64);
            if !b.widget.is_mapped() || x < 0.0 || y < 0.0 || x > b.widget.width() as f64 || y > b.widget.height() as f64 {
                return None;
            }
            let n = b.items.borrow().len();
            let at = (0..n).find(|i| b.bounds(*i).is_some_and(|(l, t, r, k)| if b.upright { y < (t + k) / 2.0 } else { x < (l + r) / 2.0 })).unwrap_or(n);
            Some((b.clone(), at))
        }))
    }
    /// Show where the button would go.
    fn mark(&self, to: Option<(Rc<Bar>, usize)>) {
        self.widget.set_cursor_from_name(if self.held.get().is_none() { None } else if to.is_some() { Some("grabbing") } else { Some("not-allowed") });
        BARS.with_borrow(|bars| for b in bars {
            let at = to.as_ref().filter(|t| t.0.upright == b.upright).map(|t| t.1);
            b.marker.set(at);
            let items = b.items.borrow();
            let (before, after) = if b.upright { ("before-y", "after-y") } else { ("before-x", "after-x") };
            for (i, (_, w)) in items.iter().enumerate() {
                class(w, before, at == Some(i));
                class(w, after, at == Some(items.len()) && i + 1 == items.len());
            }
        });
        if to.is_none() {
            self.widget.set_cursor(None);
        }
    }
    /// Move an item to a place in this bar or the other one.
    pub fn move_to(&self, from: usize, to: &Bar, at: usize) {
        let mut list = self.saved();
        if from >= list.len() {
            return;
        }
        let x = list.remove(from);
        if self.upright == to.upright {
            list.insert(if at > from { at - 1 } else { at }.min(list.len()), x);
            return self.save(list);
        }
        let mut other = to.saved();
        let mut at = at.min(other.len());
        // Each bar has a button once.
        if let Some(i) = other.iter().position(|n| *n == x && x != "|") {
            other.remove(i);
            at -= (i < at) as usize;
        }
        other.insert(at, x);
        self.save(list);
        to.save(other);
    }
}
