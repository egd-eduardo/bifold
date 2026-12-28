//! Small helpers around GTK.

use bifold_core::look::{self, Look};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::RefCell;
use std::rc::Rc;

pub const ID: &str = "io.github.egd_eduardo.Bifold";
const CSS: &str = "
.bifold-tab { padding: 2px 10px; min-height: 22px; border-radius: 6px; font-weight: normal; }
.bifold-tab.current { background: alpha(currentColor, .12); font-weight: bold; }
.bifold-active entry.bifold-path { background: alpha(@accent, .16); }
.bifold-list cell { padding: 0; }
.bifold-cell { padding: 3px 8px; }
.bifold-marked { background: alpha(#e8862a, .20); }
.bifold-marked label { color: #c0392b; font-weight: bold; }
.bifold-list row:selected .bifold-marked { background: alpha(#ffb35c, .28); }
.bifold-list row:selected .bifold-marked label { color: #ffe2b8; }
.bifold-panel:not(.bifold-active) .bifold-list row:selected { background: alpha(currentColor, .10); color: inherit; }
.bifold-panel:not(.bifold-active) .bifold-list row:selected .bifold-marked label { color: #c0392b; }
.bifold-dark .bifold-panel:not(.bifold-active) .bifold-list row:selected .bifold-marked label { color: #ff9d7a; }
.bifold-dark .bifold-marked label { color: #ff9d7a; }
.bifold-locked label { color: #18824c; }
.bifold-faint { opacity: .55; }
.bifold-tool { padding: 3px; min-width: 22px; min-height: 22px; border-radius: 6px; }
.bifold-tool:disabled { opacity: .35; }
.bifold-tool.on { background: alpha(@accent, .25); }
.bifold-bar { padding: 2px; }
.bifold-bar separator { margin: 4px; }
.bifold-bar .before-x { box-shadow: -2px 0 0 0 @accent; }
.bifold-bar .after-x { box-shadow: 2px 0 0 0 @accent; }
.bifold-bar .before-y { box-shadow: 0 -2px 0 0 @accent; }
.bifold-bar .after-y { box-shadow: 0 2px 0 0 @accent; }
.bifold-keys button { padding: 2px 4px; min-height: 22px; font-weight: normal; }
.bifold-status { padding: 2px 8px; font-size: smaller; }
.bifold-letter { color: white; font-weight: bold; font-size: 11px; }
.bifold-odd label { color: #c0392b; font-weight: bold; }
.bifold-dark .bifold-odd label { color: #ff8a75; }
.bifold-list row:selected .bifold-odd label { color: #ffe2b8; }
.bifold-panel:not(.bifold-active) .bifold-list row:selected .bifold-odd label { color: #c0392b; }
.bifold-dark .bifold-panel:not(.bifold-active) .bifold-list row:selected .bifold-odd label { color: #ff8a75; }
.bifold-preview { padding: 6px 8px 8px 8px; }
.bifold-name { font-weight: bold; }
.bifold-name.odd { color: #c0392b; }
.bifold-dark .bifold-name.odd { color: #ff8a75; }
.bifold-info { font-size: smaller; opacity: .7; }
.bifold-palette entry { font-size: larger; }
.bifold-title { font-weight: bold; font-size: larger; }
.bifold-tip contents { padding: 6px 10px; }
";

pub fn start() {
    let p = gtk::CssProvider::new();
    // The name for the theme's own colour differs between themes.
    p.load_from_string(&format!("@define-color accent #2d7dd2;\n{CSS}"));
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    if let Some(d) = gdk::Display::default() {
        OWN.with(|p| gtk::style_context_add_provider_for_display(&d, p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1));
    }
    gtk::Window::set_default_icon_name(ID);
}
thread_local! { static OWN: gtk::CssProvider = gtk::CssProvider::new(); }
/// The person's font and colours for lists and for text. Without any, nothing
/// is added and the desktop's theme decides.
pub fn dress(l: &Look) {
    let mut css = String::new();
    let family = if l.font.is_empty() { String::new() } else { format!("font-family: \"{}\"; ", l.font.replace(['"', '\\', '\n'], "")) };
    let size = l.points().map(|n| format!("font-size: {n}pt; ")).unwrap_or_default();
    css += &format!(".bifold-list, .bifold-list label {{ {family}{size} }}\n.bifold-text {{ {size} }}\n");
    if let Some(c) = l.shown() {
        let w = look::write;
        let (text, back, idle) = (w(c.text), w(c.back), ".bifold-panel:not(.bifold-active) .bifold-list row:selected");
        // A class named twice counts more than the rules above for dark desktops.
        css += &format!("
.bifold-list, .bifold-list listview, .bifold-text, .bifold-text text {{ background: {back}; color: {text}; }}
.bifold-list row {{ background: {back}; color: {text}; outline: none; }}
.bifold-list row:nth-child(even) {{ background: {band}; }}
.bifold-list row .bifold-cell.bifold-cell {{ background: none; }}
.bifold-list row .bifold-cell.bifold-cell label {{ color: {text}; }}
.bifold-list row .bifold-locked.bifold-cell label {{ color: {locked}; }}
.bifold-list row .bifold-faint.bifold-cell {{ opacity: 1; }}
.bifold-list row .bifold-faint.bifold-cell label {{ color: {faint}; }}
.bifold-list row .bifold-odd.bifold-cell label {{ color: {odd}; }}
.bifold-list row .bifold-marked.bifold-cell label {{ color: {marked}; }}
.bifold-list row:selected {{ background: {cursor}; }}
.bifold-list row:selected .bifold-cell.bifold-cell.bifold-cell label {{ color: {on_cursor}; }}
.bifold-list row:selected .bifold-marked.bifold-cell.bifold-cell label {{ color: {marked_on_cursor}; }}
{idle} {{ background: {under}; }}
{idle} .bifold-cell.bifold-cell.bifold-cell label {{ color: {on_idle}; }}
{idle} .bifold-marked.bifold-cell.bifold-cell label {{ color: {marked_on_idle}; }}
", band = w(c.band), locked = w(c.locked), faint = w(c.faint), odd = w(c.odd), marked = w(c.marked), cursor = w(c.cursor), on_cursor = w(c.on_cursor), marked_on_cursor = w(c.marked_on_cursor), under = w(c.idle), on_idle = w(c.on_idle), marked_on_idle = w(c.marked_on_idle));
    }
    OWN.with(|p| p.load_from_string(&css));
}
/// True when the desktop's text is light on dark.
pub fn dark(w: &impl IsA<gtk::Widget>) -> bool {
    let c = w.color();
    c.red() + c.green() + c.blue() > 1.5
}
/// Handle everything that is waiting.
pub fn pump() {
    let c = glib::MainContext::default();
    while c.pending() {
        c.iteration(false);
    }
}
/// Keep the program alive until something has been put in.
pub fn wait_for<T>(slot: &RefCell<Option<T>>) -> T {
    loop {
        if let Some(v) = slot.borrow_mut().take() {
            return v;
        }
        glib::MainContext::default().iteration(true);
    }
}
pub fn label(s: &str) -> gtk::Label {
    gtk::Label::builder().label(s).xalign(0.0).build()
}
/// Text that may need several lines.
pub fn paragraph(s: &str) -> gtk::Label {
    gtk::Label::builder().label(s).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(64).selectable(false).build()
}
pub fn column(space: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, space)
}
pub fn row(space: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, space)
}
pub fn margin(w: &impl IsA<gtk::Widget>, n: i32) {
    w.set_margin_top(n);
    w.set_margin_bottom(n);
    w.set_margin_start(n);
    w.set_margin_end(n);
}
pub fn class(w: &impl IsA<gtk::Widget>, name: &str, on: bool) {
    if on { w.add_css_class(name) } else { w.remove_css_class(name) }
}

/// One line of a menu: its text, whether it can be chosen, and a tick. An
/// empty text is a line between groups.
pub type Line = (String, bool, bool);
thread_local! { pub static MENU: RefCell<Option<gtk::PopoverMenu>> = const { RefCell::new(None) }; }
/// Show a menu at a point of a widget and call back with the chosen line.
pub fn popup(at: &impl IsA<gtk::Widget>, x: f64, y: f64, lines: &[Line], chosen: impl Fn(usize) + 'static) {
    let (menu, actions, chosen) = (gio::Menu::new(), gio::SimpleActionGroup::new(), Rc::new(chosen));
    let mut part = gio::Menu::new();
    for (i, (text, can, on)) in lines.iter().enumerate() {
        if text.is_empty() {
            menu.append_section(None, &part);
            part = gio::Menu::new();
            continue;
        }
        let name = format!("i{i}");
        let a = if *on { gio::SimpleAction::new_stateful(&name, None, &true.to_variant()) } else { gio::SimpleAction::new(&name, None) };
        a.set_enabled(*can);
        let f = chosen.clone();
        // After the menu has gone, so that a dialog can take the keyboard.
        a.connect_activate(move |_, _| {
            let f = f.clone();
            glib::idle_add_local_once(move || f(i));
        });
        actions.add_action(&a);
        part.append(Some(&text.replace('_', "__")), Some(&format!("popup.{name}")));
    }
    menu.append_section(None, &part);
    let p = gtk::PopoverMenu::from_model(Some(&menu));
    p.insert_action_group("popup", Some(&actions));
    // On the window, not on the list: a list lays out what is put into it.
    let root = at.root().and_then(|r| r.downcast::<gtk::Window>().ok()).and_then(|w| w.child());
    let (x, y) = root.as_ref().and_then(|r| at.compute_point(r, &gtk::graphene::Point::new(x as f32, y as f32))).map_or((x, y), |p| (p.x() as f64, p.y() as f64));
    match &root {
        Some(r) => p.set_parent(r),
        None => p.set_parent(at),
    }
    p.set_has_arrow(false);
    p.set_halign(gtk::Align::Start);
    p.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    let window = at.root().and_then(|r| r.downcast::<gtk::Window>().ok());
    let before = window.as_ref().and_then(gtk::prelude::GtkWindowExt::focus);
    p.connect_closed(move |p| {
        // The keyboard goes back to where it was, unless something else took it.
        if let (Some(w), Some(b)) = (&window, &before)
            && gtk::prelude::GtkWindowExt::focus(w).is_none_or(|f| f.is_ancestor(p) || f == *p.upcast_ref::<gtk::Widget>())
            && b.is_mapped()
        {
            b.grab_focus();
        }
        let p = p.clone();
        glib::idle_add_local_once(move || {
            MENU.with_borrow_mut(|m| if m.as_ref() == Some(&p) { *m = None });
            p.unparent();
        });
    });
    MENU.with_borrow_mut(|m| *m = Some(p.clone()));
    p.popup();
}
