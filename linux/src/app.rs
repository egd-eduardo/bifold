//! The main window, and what every command does.

use crate::bar::Bar;
use crate::addons::{self, Button};
use crate::command::{ALL, Command, Key, MENUS};
use crate::form::{self, Answer, Field, check, choice, confirm, tell, text};
use crate::format::{bytes, count, date};
use crate::jobs::{self, Show};
use crate::settings::Workspace;
use crate::panel::{PASSWORDS, Panel, child, display, folder, name_of};
use crate::preview::{self, Pane};
use crate::ui::{self, class, popup};
use crate::{choices, palette, servers, settings, tools, updates, viewer};
use bifold_core::admin::{self, Task};
use bifold_core::{disguise, history, i18n, t};
use bifold_core::addons::{Addon, Scene};
use bifold_core::archive::{self, Edit, Extract, Format};
use bifold_core::criteria::Criteria;
use bifold_core::error::{Error, Kind, Result};
use bifold_core::job::JobCtl;
use bifold_core::listing::{DIR, DISGUISED, Location};
use bifold_core::ops::{self, Conflict, Options, Report};
use bifold_core::{platform, remote};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, OnceCell, RefCell};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command as Program, Stdio};
use std::rc::Rc;

thread_local! { static APP: OnceCell<Rc<App>> = const { OnceCell::new() }; }
pub fn app() -> Rc<App> {
    APP.with(|a| a.get().expect("the main window exists").clone())
}
/// Something changed under the cursor of a panel.
pub fn follow(side: usize) {
    if let Some(a) = APP.with(|a| a.get().cloned()).filter(|a| a.side.get() == side) {
        a.preview.follow();
    }
}
pub fn home() -> PathBuf {
    Some(glib::home_dir()).filter(|p| p.is_dir()).unwrap_or_else(|| "/".into())
}
/// Disks, sticks and network folders that are open now.
pub fn drives() -> Vec<(String, PathBuf)> {
    let mut v: Vec<_> = gio::VolumeMonitor::get().mounts().iter().filter(|m| !m.is_shadowed()).filter_map(|m| Some((m.name().to_string(), m.root().path()?))).collect();
    v.sort();
    v
}

const KEYS_BAR: [Command; 6] = [Command::View, Command::Edit, Command::Copy, Command::Move, Command::MakeDir, Command::Trash];

/// What a line in the menu of workspaces does.
#[derive(Debug, Clone, PartialEq)]
pub enum Work {
    Nothing,
    Open(String),
    Save(String),
    SaveAs,
    Remove(String),
    Back,
}
pub struct App {
    pub window: gtk::Window,
    pub panels: [Panel; 2],
    pub side: Cell<usize>,
    pub toolbar: Rc<Bar>,
    pub centre: Rc<Bar>,
    split: gtk::Paned,
    /// The panels, and the pane beside them
    pub outer: gtk::Paned,
    pub preview: Pane,
    actions: gio::SimpleActionGroup,
    /// The part of a menu with the person's own commands
    own: gio::Menu,
    placed: Cell<bool>,
    /// The pane is there and has its width.
    shown: Cell<bool>,
    pub closed: Cell<bool>,
    /// Looks now and then whether administrator access has ended.
    watching: Cell<bool>,
    pub temp: RefCell<Vec<tempfile::TempDir>>,
}

pub fn start() {
    platform::set_trasher(Box::new(trash));
    settings::start_history();
    let s = settings::get();
    let window = gtk::Window::builder().title("Bifold").default_width(s.window.map_or(1180, |w| w[0].clamp(400, 8000))).default_height(s.window.map_or(720, |w| w[1].clamp(300, 8000))).build();
    // After the click is over, because a command may ask something.
    let run = |c| _ = glib::idle_add_local_once(move || app().run(c));
    let press = |b: Button| _ = glib::idle_add_local_once(move || app().press(&b));
    let state = |b: &Button| APP.with(|a| a.get().map_or((true, false), |a| a.usable(b)));
    let toolbar = Bar::new(false, press, state, |_| {});
    let centre = Bar::new(true, press, state, |dx| {
        let s = &app().split;
        s.set_position((s.position() + dx as i32).clamp(s.min_position(), s.max_position()));
    });
    let panels = [Panel::new(0, &s.left), Panel::new(1, &s.right)];
    let right = ui::row(0);
    right.append(&centre.outer);
    right.append(&panels[1].root);
    let split = gtk::Paned::builder().orientation(gtk::Orientation::Horizontal).start_child(&panels[0].root).end_child(&right).shrink_start_child(false).shrink_end_child(false).vexpand(true).build();
    let preview = Pane::new(move || run(Command::TogglePreview));
    let outer = gtk::Paned::builder().orientation(gtk::Orientation::Horizontal).start_child(&split).end_child(&preview.root).resize_end_child(false).shrink_start_child(false).shrink_end_child(false).vexpand(true).build();
    let keys = gtk::Box::builder().homogeneous(true).spacing(4).build();
    keys.add_css_class("bifold-keys");
    ui::margin(&keys, 3);
    for c in KEYS_BAR {
        let key = c.keys(&s.shortcuts).first().map(|k| k.display()).unwrap_or_default();
        let title = if c == Command::Trash { i18n::tr("Trash") } else { c.title().trim_end_matches('…') };
        let b = gtk::Button::builder().label(format!("{key}  {title}")).can_focus(false).tooltip_text(c.explanation()).build();
        b.connect_clicked(move |_| run(c));
        keys.append(&b);
    }
    let actions = gio::SimpleActionGroup::new();
    for c in ALL.iter().copied() {
        let toggle = matches!(c, Command::ToggleHidden | Command::ToggleToolbar | Command::ToggleCentre | Command::TogglePreview | Command::LockTab | Command::Admin);
        let a = if toggle { gio::SimpleAction::new_stateful(c.name(), None, &false.to_variant()) } else { gio::SimpleAction::new(c.name(), None) };
        a.connect_activate(move |_, _| run(c));
        actions.add_action(&a);
    }
    let own = gio::SimpleAction::new("own", Some(glib::VariantTy::STRING));
    own.connect_activate(move |_, id| if let Some(b) = id.and_then(|v| v.get::<String>()).and_then(|id| Button::named(&id)) { press(b) });
    actions.add_action(&own);
    window.insert_action_group("do", Some(&actions));
    let own = gio::Menu::new();
    let all = ui::column(0);
    all.append(&menu_bar(&own));
    all.append(&toolbar.outer);
    all.append(&outer);
    all.append(&keys);
    window.set_child(Some(&all));
    let a = Rc::new(App { window: window.clone(), panels, side: Cell::new(0), toolbar, centre, split, outer, preview, actions, own, placed: Cell::new(false), shown: Cell::new(false), closed: Cell::new(false), watching: Cell::new(false), temp: RefCell::default() });
    a.dress();
    APP.with(|x| x.set(a.clone()).ok());

    let k = gtk::EventControllerKey::new();
    k.set_propagation_phase(gtk::PropagationPhase::Capture);
    k.connect_key_pressed(|_, k, _, state| if app().key(k, state) { glib::Propagation::Stop } else { glib::Propagation::Proceed });
    window.add_controller(k);
    window.connect_close_request(|_| {
        glib::idle_add_local_once(|| app().close());
        glib::Propagation::Stop
    });
    // The border can only be placed once the window has its size.
    a.split.connect_max_position_notify(|_| {
        let a = app();
        if !a.placed.get() && a.window.is_mapped() && a.split.max_position() < i32::MAX && a.split.width() > 0 {
            a.place_split();
        }
    });
    a.outer.connect_max_position_notify(|_| {
        let a = app();
        if a.window.is_mapped() && a.outer.max_position() < i32::MAX && a.outer.width() > 0 && !a.shown.get() {
            a.place_preview();
        }
    });
    a.preview.root.set_visible(false);
    a.own_changed();
    a.panels.iter().for_each(Panel::sort_mark);
    if s.maximised {
        window.maximize();
    }
    window.present();
    class(&window, "bifold-dark", ui::dark(&window));
    glib::idle_add_local_once(|| app().place_split());
    for p in &a.panels {
        p.go(p.at(), None);
    }
    a.activate(0);
}
fn menu_bar(mine: &gio::Menu) -> gtk::PopoverMenuBar {
    let own = settings::with(|s| s.shortcuts.clone());
    let bar = gio::Menu::new();
    for (title, items) in MENUS {
        let menu = gio::Menu::new();
        for part in items.split(|c| c.is_none()) {
            let m = gio::Menu::new();
            for c in part.iter().flatten() {
                let i = gio::MenuItem::new(Some(c.title()), Some(&format!("do.{}", c.name())));
                if let Some(k) = c.keys(&own).first() {
                    i.set_attribute_value("accel", Some(&k.accelerator().to_variant()));
                }
                m.append_item(&i);
            }
            menu.append_section(None, &m);
        }
        if items.contains(&Some(Command::Addons)) {
            menu.append_section(None, mine);
        }
        bar.append_submenu(Some(i18n::tr(title)), &menu);
    }
    gtk::PopoverMenuBar::from_model(Some(&bar))
}
/// Move something to the Trash, and never delete it for good instead.
fn trash(p: &Path) -> Result<Option<PathBuf>> {
    gio::File::for_path(p).trash(gio::Cancellable::NONE).map(|()| None).map_err(|e| {
        if e.matches(gio::IOErrorEnum::NotSupported) {
            Error::new(Kind::Unsupported, "This drive has no Trash. Use Shift+Delete to delete permanently").at(p)
        } else {
            Error::new(Kind::Io, t!("It could not be moved to the Trash. {}", e.message())).at(p)
        }
    })
}
/// Find a program by its full path. Folders that are not absolute, like ".",
/// may hold a stranger's file and are not looked at.
pub fn program(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.is_file().then(|| p.into());
    }
    if name.contains('/') {
        return None;
    }
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
    std::env::split_paths(&path).filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}
/// Start a program that goes on by itself.
fn begin(program: &Path, args: &[&std::ffi::OsStr], dir: &Path) -> bool {
    if form::testing() {
        return true;
    }
    match Program::new(program).args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(mut c) => {
            // Somebody has to notice its end.
            std::thread::spawn(move || c.wait());
            true
        }
        Err(_) => false,
    }
}
/// Open a page in the person's browser.
pub fn browse(url: &str) {
    if !form::testing() {
        let _ = gio::AppInfo::launch_default_for_uri(url, None::<&gio::AppLaunchContext>);
    }
}
/// Open a document in its usual program. Programs and scripts are never run:
/// at most they open in an editor.
pub fn open_file(p: &Path) {
    if form::testing() {
        return;
    }
    let f = gio::File::for_path(p);
    if let Err(e) = gio::AppInfo::launch_default_for_uri(&f.uri(), None::<&gio::AppLaunchContext>) {
        tell(&app().window, &t!("“{}” could not be opened", name_of(&folder(p))), &t!("{}\n\nF3 shows its content.", e.message()));
    }
}
/// Open a file in the program that somebody has chosen, else in the usual one for text.
pub fn open_in(chosen: &str, p: &Path) {
    let dir = p.parent().unwrap_or(p);
    if !chosen.trim().is_empty() {
        let mut v = glib::shell_parse_argv(chosen).unwrap_or_default();
        let file = v.first().and_then(|n| program(&n.to_string_lossy()));
        v.push(p.into());
        let args: Vec<&std::ffi::OsStr> = v[1..].iter().map(|a| a.as_os_str()).collect();
        if !file.is_some_and(|f| begin(&f, &args, dir)) {
            tell(&app().window, "The program was not found", &t!("“{}” is set in Settings.", chosen));
        }
        return;
    }
    if form::testing() {
        return;
    }
    let f = gio::File::for_path(p);
    match gio::AppInfo::default_for_type("text/plain", false) {
        Some(a) if a.launch(&[f], None::<&gio::AppLaunchContext>).is_ok() => {}
        _ => tell(&app().window, "There is no text editor", "Choose one in Settings."),
    }
}
/// Files for the clipboard and for dragging, in the forms that others understand.
pub fn file_provider(v: &[PathBuf], clipboard: bool) -> gdk::ContentProvider {
    let files: Vec<_> = v.iter().map(gio::File::for_path).collect();
    let list = gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value());
    if !clipboard {
        return list;
    }
    let mut s = String::from("copy");
    files.iter().for_each(|f| s += &format!("\n{}", f.uri()));
    gdk::ContentProvider::new_union(&[list, gdk::ContentProvider::for_bytes("x-special/gnome-copied-files", &glib::Bytes::from(s.as_bytes()))])
}
pub fn set_clipboard(s: &str) {
    app().window.clipboard().set_text(s);
}

/// Said wherever an administrator could go on
const PERHAPS: &str = "An administrator may be allowed to do it. This step cannot be undone from Bifold.";

impl App {
    /// Bifold itself never has more rights than the person. A helper gets them
    /// for single steps, after the password dialog of the system.
    pub fn offer_admin(&self, owner: &gtk::Window, title: &str, message: &str, then: impl FnOnce() + 'static) {
        if confirm(owner, title, message, "Continue as Administrator") {
            jobs::run("Administrator Access", Show::over(owner), admin::enter, move |r| {
                app().update_state();
                match r {
                    Ok(()) => then(),
                    r => finished("The system did not give administrator rights", r),
                }
            });
        }
    }
    fn toggle_admin(&self) {
        if !admin::active() {
            return self.offer_admin(&self.window, "Begin administrator access?", "Bifold can then open folders that only an administrator may read, and offers to repeat steps that the system refused. It ends when you choose this command again, when you quit, or after five minutes without use.", || app().refresh());
        }
        if !admin::leave() {
            tell(&self.window, "Administrator access is still in use", "Wait until the running operation has finished, or cancel it.");
        }
    }
    /// Say what did not work. When an administrator could do it, offer that.
    fn refused(&self, owner: &gtk::Window, title: &str, e: &Error, task: Task, side: usize, select: String) {
        if !e.admin {
            return tell(owner, title, &e.to_string());
        }
        let title = title.to_string();
        self.offer_admin(owner, &title.clone(), &format!("{e}\n\n{}", i18n::tr(PERHAPS)), move || {
            jobs::run("Administrator Access", Show::over(&app().window), move |c| admin::run_all(c, &[task]), move |r| {
                app().panels[1 - side].reload(None);
                app().panels[side].reload(Some(select));
                finished(&title, r);
            });
        });
    }
    /// One question for everything the system refused, after the rest is done.
    pub fn offer_rest(&self, owner: &gtk::Window, title: &str, r: &Report) {
        let refused: Vec<_> = r.errors.iter().filter(|e| e.admin).collect();
        let (n, others) = (refused.len() as u64, (r.errors.len() - refused.len()) as u64);
        let mut lines: Vec<String> = refused.iter().take(8).map(|e| format!("•  {}", e.path.as_deref().map_or(e.message.as_str(), |p| p.rsplit('/').next().unwrap_or(p)))).collect();
        if n > 8 {
            lines.push(t!("…and {} more", n - 8));
        }
        let mut what = lines.join("\n");
        if others > 0 {
            what += &format!("\n\n{}", t!("{} could not be processed for other reasons; see Operation History.", count(others, "item")));
        }
        let deletes = r.admin.iter().any(|t| matches!(t, Task::Delete { .. }));
        what += &format!("\n\n{}", i18n::tr(if deletes { "An administrator deletes them for good, not into your Trash. You can’t undo this." } else { PERHAPS }));
        if confirm(owner, &t!("The system refused {}", count(n, "item")), &what, if deletes { "Delete as Administrator" } else { "Continue as Administrator" }) {
            let (tasks, title) = (r.admin.clone(), title.to_string());
            self.job("Administrator Access", move |c| admin::run_all(c, &tasks), move |r| finished(&title, r));
        }
    }
    pub fn panel(&self) -> &Panel {
        &self.panels[self.side.get()]
    }
    pub fn other(&self) -> &Panel {
        &self.panels[1 - self.side.get()]
    }
    /// Show the font and colours that the settings say now.
    pub fn dress(&self) {
        settings::with(|s| ui::dress(&s.look));
    }
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self.window.pango_context().list_families().iter().map(|f| f.name().to_string()).collect();
        v.sort_by_key(|n| n.to_lowercase());
        v.dedup();
        v
    }
    pub fn activate(&self, side: usize) {
        self.side.set(side);
        let p = &self.panels[side];
        p.place_cursor(p.cursor(), true);
        self.activated(side);
    }
    pub fn activated(&self, side: usize) {
        self.side.set(side);
        self.panels.iter().for_each(|p| class(&p.root, "bifold-active", p.side == side));
        self.update_state();
        self.preview.follow();
    }
    /// The title, the menus and the buttons follow the active panel.
    pub fn update_state(&self) {
        let on = admin::active();
        let title = format!("{} – Bifold", name_of(&self.panel().at()));
        self.window.set_title(Some(&if on { format!("{title} ({})", i18n::tr("Administrator access")) } else { title }));
        // The rights end by themselves, which the title has to notice.
        if on && !self.watching.replace(true) {
            glib::timeout_add_local_once(std::time::Duration::from_secs(5), || {
                app().watching.set(false);
                app().update_state();
            });
        }
        self.toolbar.update();
        self.centre.update();
        for c in ALL {
            if let Some(a) = self.actions.lookup_action(c.name()).and_downcast::<gio::SimpleAction>() {
                let (can, on) = self.state(*c);
                a.set_enabled(can);
                if a.state_type().is_some() {
                    a.set_state(&on.to_variant());
                }
            }
        }
    }
    /// Buttons, menus and keys after the person's own commands have changed.
    pub fn own_changed(&self) {
        self.own.remove_all();
        for a in settings::with(|s| s.addons.clone()).into_iter().filter(|a| a.on) {
            let i = gio::MenuItem::new(Some(&a.name.replace('_', "__")), None);
            i.set_action_and_target_value(Some("do.own"), Some(&a.id.to_variant()));
            if let Some(k) = Key::parse(&a.key) {
                i.set_attribute_value("accel", Some(&k.accelerator().to_variant()));
            }
            self.own.append_item(&i);
        }
        self.layout();
    }
    fn usable(&self, b: &Button) -> (bool, bool) {
        match b {
            Button::Do(c) => self.state(*c),
            Button::Own(a) => (a.on, false),
        }
    }
    fn place_split(&self) {
        let w = self.split.width();
        if w > 0 && !self.placed.replace(true) {
            self.split.set_position((w as f64 * settings::with(|s| s.split.clamp(0.1, 0.9))) as i32);
        }
    }
    pub fn layout(&self) {
        let (tools, middle) = settings::with(|s| (s.show_toolbar, s.show_centre));
        self.toolbar.outer.set_visible(tools);
        self.centre.outer.set_visible(middle);
        self.toolbar.layout();
        self.centre.layout();
        self.place_preview();
    }
    /// Show or hide the pane, as wide as it was.
    fn place_preview(&self) {
        let (on, wide) = settings::with(|s| (s.show_preview, s.preview_width.clamp(preview::LEAST, 4000)));
        let r = &self.preview.root;
        if on == r.is_visible() && on == self.shown.get() {
            return;
        }
        if !on {
            self.keep_width();
            r.set_visible(false);
            self.shown.set(false);
            return self.preview.clear();
        }
        r.set_visible(true);
        let all = self.outer.width();
        if all > 0 {
            self.outer.set_position(all - wide);
            self.shown.set(true);
        }
        self.preview.follow();
    }
    /// Remember how wide the pane is.
    fn keep_width(&self) {
        // With the border before it, which `place_preview` counts too
        let w = self.outer.width() - self.outer.position();
        if self.shown.get() && w >= preview::LEAST {
            settings::update(|s| s.preview_width = w);
        }
    }
    pub fn state(&self, c: Command) -> (bool, bool) {
        let p = self.panel();
        match c {
            Command::Back => (p.can_go(false), false),
            Command::Forward => (p.can_go(true), false),
            Command::Up => (crate::panel::parent(&p.at()).is_some(), false),
            Command::Admin => (true, bifold_core::admin::active()),
            Command::ToggleHidden => (true, settings::with(|s| s.show_hidden)),
            Command::ToggleToolbar => (true, settings::with(|s| s.show_toolbar)),
            Command::ToggleCentre => (true, settings::with(|s| s.show_centre)),
            Command::TogglePreview => (true, settings::with(|s| s.show_preview)),
            Command::LockTab => (true, p.tab().locked),
            Command::CloseTab => (p.tabs.borrow().len() > 1, false),
            _ => (true, false),
        }
    }
    // -------------------------------------------------------- workspaces

    /// What both panels show now.
    pub fn now(&self) -> Workspace {
        Workspace {
            name: settings::with(|s| s.workspace.clone()), left: self.panels[0].state(), right: self.panels[1].state(),
            split: {
                let wide = self.split.width();
                if wide > 0 && self.placed.get() { self.split.position() as f64 / wide as f64 } else { settings::with(|s| s.split) }
            },
        }
    }
    /// The lines of the menu with what each does: text, enabled, ticked.
    pub fn workspace_lines(&self) -> Vec<((String, bool, bool), Work)> {
        let now = self.now();
        let (all, before) = settings::with(|s| (s.workspaces.clone(), s.before_workspace.is_some()));
        let mut m: Vec<_> = all.iter().map(|w| ((w.name.clone(), true, w.name == now.name), Work::Open(w.name.clone()))).collect();
        if m.is_empty() {
            m.push(((t!("No workspaces yet"), false, false), Work::Nothing));
        }
        m.push(((String::new(), false, false), Work::Nothing));
        m.push(((t!("Save as Workspace…"), true, false), Work::SaveAs));
        if let Some(w) = all.iter().find(|w| w.name == now.name) {
            m.push(((t!("Save Changes to “{}”", w.name), !w.shows(&now), false), Work::Save(w.name.clone())));
            m.push(((t!("Remove “{}”…", w.name), true, false), Work::Remove(w.name.clone())));
        }
        if before {
            m.push(((String::new(), false, false), Work::Nothing));
            m.push(((t!("Back to the Tabs Before"), true, false), Work::Back));
        }
        m
    }
    fn show_workspaces(&self) {
        let all = self.workspace_lines();
        let lines: Vec<_> = all.iter().map(|x| x.0.clone()).collect();
        let at = &self.panel().places;
        popup(at, 0.0, at.height() as f64, &lines, move |i| app().workspace(&all[i].1));
    }
    pub fn workspace(&self, w: &Work) {
        let h = &self.window;
        match w {
            Work::Nothing => {}
            Work::Open(n) => {
                if let Some(w) = settings::with(|s| s.workspaces.iter().find(|w| w.name == *n).cloned()) {
                    self.open_workspace(&w);
                }
            }
            Work::Back => {
                if let Some(w) = settings::with(|s| s.before_workspace.clone()) {
                    self.open_workspace(&w);
                }
            }
            Work::Save(n) => self.save_workspace(n),
            Work::SaveAs => {
                let Some(a) = form::ask(h, "Save as Workspace", "Both panels are remembered with all their tabs.", vec![text("Name:", "")], &["Save", "Cancel"]) else { return };
                let n = a.text(0).trim();
                let had = settings::with(|s| s.workspaces.iter().any(|w| w.name == n));
                if !n.is_empty() && (!had || confirm(h, &t!("Replace the workspace “{}”?", n), "It will hold the tabs that are open now.", "Replace")) {
                    self.save_workspace(n);
                }
            }
            Work::Remove(n) => {
                if confirm(h, &t!("Remove the workspace “{}”?", n), "Your files and the open tabs stay as they are.", "Remove") {
                    settings::update(|s| {
                        s.workspaces.retain(|w| w.name != *n);
                        s.workspace.clear();
                    });
                }
            }
        }
    }
    /// The tabs open until now can be brought back.
    fn open_workspace(&self, w: &Workspace) {
        let now = self.now();
        settings::update(|s| (s.before_workspace, s.workspace) = (Some(now), w.name.clone()));
        self.panels[0].restore(&w.left);
        self.panels[1].restore(&w.right);
        let wide = self.split.width();
        if wide > 0 {
            self.split.set_position((wide as f64 * w.split.clamp(0.1, 0.9)) as i32);
        }
        self.save();
    }
    fn save_workspace(&self, name: &str) {
        let w = Workspace { name: name.into(), ..self.now() };
        settings::update(|s| {
            s.workspace = name.into();
            match s.workspaces.iter_mut().find(|x| x.name == name) {
                Some(x) => *x = w,
                None => s.workspaces.push(w),
            }
        });
    }

    pub fn save(&self) {
        self.keep_width();
        let wide = self.split.width();
        settings::update(|s| {
            (s.left, s.right) = (self.panels[0].state(), self.panels[1].state());
            if wide > 0 && self.placed.get() {
                s.split = self.split.position() as f64 / wide as f64;
            }
            s.maximised = self.window.is_maximized();
            if !s.maximised {
                s.window = Some([self.window.default_width(), self.window.default_height()]);
            }
            s.columns = self.panels[0].columns();
        });
    }
    fn close(&self) {
        if jobs::busy() {
            if !confirm(&self.window, "Stop what is running?", "Files are still being copied, moved or packed. Finished files stay; the one in progress is removed.", "Stop and Exit") {
                return;
            }
            jobs::cancel_all();
            // Let the workers tidy up.
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while jobs::busy() && std::time::Instant::now() < until {
                ui::pump();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        self.save();
        self.temp.borrow_mut().clear();
        self.window.set_visible(false);
        self.closed.set(true);
    }
    /// A pressed key; true when it was meant for a command.
    pub fn key(&self, key: gdk::Key, state: gdk::ModifierType) -> bool {
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        let within = |w: &gtk::Widget| focus.as_ref().is_some_and(|f| f == w || f.is_ancestor(w));
        let k = Key::pressed(key, state);
        if let Some(p) = self.panels.iter().find(|p| within(p.path.upcast_ref()) || within(p.filter.upcast_ref())) {
            let is_path = within(p.path.upcast_ref());
            match key {
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab | gdk::Key::Down => {
                    let t = p.path.text();
                    self.activate(p.side);
                    if is_path && !matches!(key, gdk::Key::Tab | gdk::Key::Down) {
                        p.typed(&t);
                    }
                    return true;
                }
                gdk::Key::Escape => {
                    if is_path {
                        p.path.set_text(&display(&p.at()));
                        self.activate(p.side);
                    } else {
                        p.toggle_filter(false);
                    }
                    return true;
                }
                // Text fields keep their own keys; the function keys always work.
                _ if !k.is_function() => return false,
                _ => {}
            }
        } else if within(self.preview.text.upcast_ref()) {
            // The text there keeps its own keys too, and lets go with these.
            if matches!(key, gdk::Key::Escape | gdk::Key::Tab) {
                self.activate(self.side.get());
                return true;
            }
            if !k.is_function() {
                return false;
            }
        } else if focus.is_some() && !self.panels.iter().any(|p| within(p.root.upcast_ref())) {
            return false;
        }
        let p = self.panel();
        if key == gdk::Key::Menu || key == gdk::Key::F10 && k.shift {
            self.context_menu(p, true, &p.view, 24.0, 48.0);
            return true;
        }
        if key == gdk::Key::Escape && !p.filter.text().is_empty() {
            p.toggle_filter(false);
            return true;
        }
        let c = settings::with(|s| ALL.iter().copied().find(|c| c.keys(&s.shortcuts).contains(&k)));
        if let Some(c) = c {
            if self.state(c).0 {
                glib::idle_add_local_once(move || app().run(c));
            }
            return true;
        }
        if let Some(a) = settings::with(|s| s.addons.iter().find(|a| a.on && Key::parse(&a.key) == Some(k)).cloned()) {
            glib::idle_add_local_once(move || app().run_own(&a));
            return true;
        }
        match key.to_unicode() {
            Some(c) if !k.ctrl && !k.alt && !c.is_control() && !state.contains(gdk::ModifierType::SUPER_MASK) => {
                p.type_ahead(c);
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------ commands

    pub fn run(&self, c: Command) {
        use Command::*;
        let (h, p) = (&self.window, self.panel());
        let at = p.at();
        let packed = at.inner.is_some();
        let far = packed || remote::is_remote(&at.path);
        match c {
            View => self.view(p, false),
            Edit => self.view(p, true),
            Copy => self.transfer(false),
            Move => self.transfer(true),
            MakeDir | NewFile => self.create(p, c == MakeDir),
            Trash => self.delete(p, false),
            DeletePermanently => self.delete(p, true),
            Rename => self.rename(p),
            MultiRename => self.with_files(|v| tools::batch_rename(v, tools::rule(&["[N]", "[E]", "", "", "0", "0", "1", "1", "1"].map(String::from)))),
            Properties => self.with_files(|v| self.properties(&v[0])),
            Reveal => self.with_files(|v| self.reveal(&v[0])),
            Terminal if remote::is_remote(&at.path) => self.on_disk(),
            Terminal => {
                let d = if packed { at.path.parent().unwrap_or(&at.path).to_path_buf() } else { at.path };
                // The folder is where the program starts, not an argument.
                const KNOWN: [&str; 14] = ["xdg-terminal-exec", "x-terminal-emulator", "ptyxis", "kgx", "gnome-terminal", "konsole", "xfce4-terminal", "mate-terminal", "lxterminal", "kitty", "alacritty", "foot", "wezterm", "xterm"];
                if !KNOWN.iter().filter_map(|n| program(n)).any(|p| begin(&p, &[], &d)) {
                    tell(h, "No terminal was found", "Install one, for example gnome-terminal or konsole.");
                }
            }
            CopyPath => {
                let v: Vec<_> = p.targets().iter().map(|n| display(&child(&at, n))).collect();
                set_clipboard(&if v.is_empty() { display(&at.lasting()) } else { v.join("\n") });
            }
            ClipCopy => self.with_files(|v| {
                let _ = self.window.clipboard().set_content(Some(&file_provider(&v, true)));
            }),
            ClipPaste => self.paste(),
            Pack => self.pack(p),
            Unpack => self.unpack(p),
            TestArchive => self.archives(p, |v| {
                for a in v {
                    let (x, name) = (a.clone(), name_of(&folder(&a)));
                    self.job(&t!("Test “{}”", name), move |c| archive::test(c, &x, password(&x).as_deref()), move |r| match r {
                        Ok(n) => tell(&app().window, "The archive is fine", &t!("“{}”: {} checked.", name, count(n, "item"))),
                        Err(e) if e.is_cancelled() => {}
                        Err(e) => tell(&app().window, &t!("“{}” is damaged or unreadable", name), &e.to_string()),
                    });
                }
            }),
            Checksums => self.with_files(tools::checksums),
            VerifyChecksums => self.with_files(|v| tools::verify(v[0].clone())),
            Inspect => {
                let v = p.target_paths();
                if far { self.on_disk() } else { tools::inspect(if v.is_empty() { vec![at.path] } else { v }) }
            }
            Palette => palette::show(),
            Admin => self.toggle_admin(),
            Addons => tools::addons(),
            Split => self.with_files(|v| self.split(v[0].clone())),
            Join => self.with_files(|v| {
                let (first, dest) = (v[0].clone(), self.destination());
                self.job("Join parts", move |c| bifold_core::tools::join(c, &first, &dest), |r| finished("The parts could not be joined", r));
            }),
            NewTab => p.new_tab(),
            CloseTab => p.close_tab(p.active.get()),
            NextTab => p.cycle(1),
            PreviousTab => p.cycle(-1),
            LockTab => {
                p.toggle_lock(p.active.get());
                self.update_state();
            }
            SwitchPanel => self.activate(1 - self.side.get()),
            SwapPanels => {
                let (a, b) = (&self.panels[0], &self.panels[1]);
                std::mem::swap(&mut *a.tabs.borrow_mut(), &mut *b.tabs.borrow_mut());
                a.active.swap(&b.active);
                a.show_tab(a.active.get());
                b.show_tab(b.active.get());
            }
            SamePath => self.other().go(at, None),
            OpenInOther => match p.row() {
                Some(r) if r.is(DIR) => self.other().go(child(&at, &r.name), None),
                Some(r) if at.found.is_some() => if let Some((l, n)) = crate::panel::parent(&child(&at, &r.name)) { self.other().go(l, Some(n)) },
                _ => self.other().go(at, None),
            },
            OpenItem => self.open_item(p),
            Back => p.go_back(false),
            Forward => p.go_back(true),
            Up => p.up(),
            Home => p.go(folder(home()), None),
            GoTo => {
                p.path.grab_focus();
                p.path.select_region(0, -1);
            }
            Connect => servers::connect(),
            Disconnect => servers::remove(),
            Places => p.show_places(),
            AddFavourite => {
                let d = at.path.display().to_string();
                let had = settings::with(|s| s.favourites.contains(&d));
                settings::update(|s| if had { s.favourites.retain(|f| *f != d) } else { s.favourites.push(d.clone()) });
                tell(h, if had { "Removed from favourites" } else { "Added to favourites" }, &d);
            }
            Workspaces => self.show_workspaces(),
            Refresh => self.refresh(),
            MarkAll => p.select(|l| l.select_all(true)),
            UnmarkAll => p.select(|l| l.select_all(false)),
            Invert => p.select(|l| l.invert()),
            SelectGroup | DeselectGroup => {
                let on = c == SelectGroup;
                let title = if on { "Select Group" } else { "Deselect Group" };
                if let Some(a) = form::ask(h, title, "For example *.jpg;*.png, or *.* for everything. Write | before what to leave out.", vec![text("Names:", "*.*"), check("Folders too", false)], &["OK", "Cancel"]) {
                    let q = Criteria { pattern: a.text(0).into(), files: Some(true), dirs: a.on(1).then_some(true), ..Criteria::default() };
                    let q = if a.on(1) { Criteria { files: None, dirs: None, ..q } } else { q };
                    let mut bad = None;
                    p.select(|l| bad = l.select_matching(&q, on).err());
                    if let Some(e) = bad {
                        tell(h, "The pattern is not valid", &e.to_string());
                    }
                }
            }
            Mark => p.mark(),
            Filter => p.toggle_filter(true),
            FolderSizes => self.folder_sizes(p),
            ToggleHidden => {
                settings::update(|s| s.show_hidden = !s.show_hidden);
                self.refresh();
            }
            ToggleToolbar | ToggleCentre | TogglePreview => {
                settings::update(|s| match c {
                    ToggleToolbar => s.show_toolbar = !s.show_toolbar,
                    ToggleCentre => s.show_centre = !s.show_centre,
                    _ => s.show_preview = !s.show_preview,
                });
                self.layout();
            }
            Find => if remote::is_remote(&at.path) { self.on_disk() } else { tools::find(at.path) },
            CompareFolders => {
                let o = self.other().at();
                if far || o.inner.is_some() || remote::is_remote(&o.path) { self.on_disk() } else { tools::compare(self.panels[0].at().path, self.panels[1].at().path) }
            }
            CompareFiles => self.compare_files(),
            Duplicates => if far { self.on_disk() } else { tools::duplicates(at.path) },
            Usage => if far { self.on_disk() } else { tools::usage(at.path) },
            Operations => tools::history(),
            Undo | Redo => match history::next(c == Redo) {
                Some(e) => self.undo(&self.window, &e, || {}),
                None => tell(&self.window, if c == Undo { "There is nothing to undo" } else { "There is nothing to redo" }, ""),
            },
            Fonts => choices::fonts(),
            Settings => self.settings(),
            Help => crate::help::show(),
            Shortcuts => tools::shortcuts(),
            Update => updates::look(true),
            Website => browse("https://github.com/egd-eduardo/bifold"),
            About => tell(h, &format!("Bifold {}", bifold_core::update::VERSION), "A two-panel file manager.\n\nCreated by Eduardo Dias. Many parts were made using AI.\n\nOpen source under the Apache License 2.0. The licences of the libraries it uses are in THIRD-PARTY-NOTICES.md, which comes with it.\n\nBifold collects nothing, and uses the network only for servers that you connect to, and to look for new versions if you want that."),
            Quit => self.close(),
            #[allow(unreachable_patterns)]
            _ => {}
        }
        self.update_state();
    }
    pub fn refresh(&self) {
        self.panels.iter().for_each(|p| p.reload(None));
    }
    fn on_disk(&self) {
        tell(&self.window, "Copy the files to this computer first", "This works on files on this computer, not inside an archive or on a server.");
    }
    fn with_files(&self, f: impl FnOnce(Vec<PathBuf>)) {
        let v = self.panel().target_paths();
        let l = self.panel().at();
        if l.inner.is_some() || remote::is_remote(&l.path) { self.on_disk() } else if !v.is_empty() { f(v) }
    }
    fn archives(&self, p: &Panel, f: impl FnOnce(Vec<PathBuf>)) {
        let l = p.at();
        if remote::is_remote(&l.path) {
            return self.on_disk();
        }
        let v: Vec<_> = if l.inner.is_some() { vec![l.path] } else { p.target_paths().into_iter().filter(|x| x.is_file() && Format::detect(x).is_some()).collect() };
        if v.is_empty() { tell(&self.window, "Select an archive", "None of the selected items is a supported archive.") } else { f(v) }
    }
    pub fn is_archive(&self, p: &Path) -> bool {
        // Office files and programs are archives too, but nobody means that.
        Format::from_name(p).is_some() && Format::detect(p).is_some()
    }
    /// Where results go: the other panel, or this one when that shows an archive.
    fn destination(&self) -> PathBuf {
        let o = self.other().at();
        if o.inner.is_none() && o.found.is_none() && !remote::is_remote(&o.path) { o.path } else { self.panel().at().path }
    }
    pub fn job<T: std::any::Any + Send>(&self, title: &str, work: impl FnOnce(&JobCtl) -> Result<T> + Send + 'static, done: impl FnOnce(Result<T>) + 'static) {
        jobs::run(title, Show::over(&self.window), work, move |r| {
            app().refresh();
            done(r);
        });
    }

    // ------------------------------------------------------- own commands

    pub fn press(&self, b: &Button) {
        match b {
            Button::Do(c) => self.run(*c),
            Button::Own(a) => self.run_own(a),
        }
    }
    /// Start a command of the person's own on what this panel shows.
    pub fn run_own(&self, a: &Addon) {
        let (at, o) = (self.panel().at(), self.other().at());
        if at.inner.is_some() || remote::is_remote(&at.path) {
            return self.on_disk();
        }
        let scene = Scene { files: self.panel().target_paths(), folder: at.path, other: if o.inner.is_some() || remote::is_remote(&o.path) { PathBuf::new() } else { o.path } };
        let (x, a, name) = (a.clone(), a.clone(), a.name.clone());
        jobs::run(&name, Show { quiet: !a.output, outlives: true, ..Show::over(&self.window) }, move |c| bifold_core::addons::run(c, &x, &scene), move |r| {
            app().refresh();
            addons::finished(&app().window, &a, r);
        });
    }
    /// After a power failure, say. Asked once.
    pub fn offer_to_continue(&self) {
        let Some(e) = history::interrupted() else { return };
        let to = if e.to.is_empty() { String::new() } else { format!("{}\n", t!("To: {}", e.to)) };
        let what = format!("{}\n{to}\n{}", crate::format::date(e.time), i18n::tr("Bifold can do the rest now. You can also continue later from Operation History."));
        match form::ask(&self.window, &t!("{} was interrupted", e.title), &what, vec![], &["Continue", "Not Now"]) {
            Some(a) if a.button == 0 => self.resume(&e, || {}),
            _ => history::leave_interrupted(e.id),
        }
    }
    /// Copies what is still missing. What arrived already is not copied again.
    pub fn resume(&self, e: &history::Shown, done: impl FnOnce() + 'static) {
        let (id, options) = (e.id, Options { verify: settings::with(|s| s.verify), ..Options::default() });
        self.job(&e.title, move |c| history::resume(c, id, &options), move |r| {
            not_copied(r);
            done();
        });
    }

    /// Say what will happen, and do it if the person agrees.
    pub fn undo(&self, owner: &gtk::Window, e: &history::Shown, done: impl FnOnce() + 'static) {
        let id = e.id;
        let lines = match history::preview(id) {
            Ok(v) => v,
            Err(e) => return tell(owner, "This cannot be undone", &e.to_string()),
        };
        let what = [crate::format::date(e.time)].into_iter().chain(lines.iter().map(|l| format!("•  {l}"))).collect::<Vec<_>>().join("\n");
        let what = format!("{what}\n\n{}", i18n::tr("Nothing is overwritten or deleted for good. What has changed since stays as it is."));
        if confirm(owner, &e.undo_title, &what, if e.is_undo { "Redo" } else { "Undo" }) {
            self.job(&e.undo_title, move |c| history::undo(c, id), move |r| {
                finished("Not everything could be undone", r);
                done();
            });
        }
    }

    pub fn open_item(&self, p: &Panel) {
        let l = p.at();
        let Some(r) = p.row() else { return p.up() };
        let c = child(&l, &r.name);
        if r.is(DIR) {
            return p.go(c, None);
        }
        // Everything but a folder starts something.
        if r.is(DISGUISED) {
            let why: Vec<_> = disguise::reasons(&r.name).iter().map(|r| format!("•  {r}")).collect();
            let what = format!("{}\n\n{}", why.join("\n"), i18n::tr("Open it only if you know where it came from."));
            if form::ask(&self.window, &t!("“{}” may not be what it seems", disguise::shown(&r.name)), &what, vec![], &["Cancel", "Open Anyway"]).is_none() {
                return;
            }
        }
        if l.inner.is_some() {
            return self.take_out(&l, &r.name, |f| open_file(&f));
        }
        if self.is_archive(&c.path) {
            return p.go(Location { path: c.path, inner: Some(String::new()), found: None }, None);
        }
        if remote::is_remote(&c.path) {
            return self.fetch(&c.path, |f| open_file(&f));
        }
        open_file(&c.path);
    }
    /// Fetch one file from a server into a private folder, to look at it.
    fn fetch(&self, p: &Path, then: impl FnOnce(PathBuf) + 'static) {
        let dir = match tempfile::Builder::new().prefix("bifold-").tempdir() {
            Ok(d) => d,
            Err(e) => return tell(&self.window, "There is no place for the file", &e.to_string()),
        };
        let (from, to) = (vec![p.to_path_buf()], dir.path().to_path_buf());
        let file = to.join(p.file_name().unwrap_or_default());
        self.temp.borrow_mut().push(dir);
        self.job_quietly(&t!("Open “{}”", name_of(&folder(p))), move |c| ops::copy(c, &from, &to, &Options { private: true, ..Options::default() }), move |r| match r {
            Ok(_) if file.exists() => {
                read_only(&file);
                then(file);
            }
            r => jobs::report(&app().window, "The file could not be opened", &r),
        });
    }
    /// Take one file out of an archive into a private folder, to look at it.
    fn take_out(&self, l: &Location, name: &str, then: impl FnOnce(PathBuf) + 'static) {
        let dir = match tempfile::Builder::new().prefix("bifold-").tempdir() {
            Ok(d) => d,
            Err(e) => return tell(&self.window, "There is no place for the file", &e.to_string()),
        };
        let base = l.inner.clone().unwrap_or_default();
        let x = Extract { archive: l.path.clone(), items: vec![child(l, name).inner.unwrap_or_default()], base, dest: dir.path().into(), password: password(&l.path), allow_huge: false };
        let file = dir.path().join(name);
        self.temp.borrow_mut().push(dir);
        self.job(&t!("Open “{}”", name), move |c| archive::extract(c, &x, &Options { private: true, ..Options::default() }), move |r| match r {
            Ok(_) if file.exists() => {
                read_only(&file);
                then(file);
            }
            r => jobs::report(&app().window, "The file could not be opened", &r),
        });
    }
    fn view(&self, p: &Panel, edit: bool) {
        let Some(r) = p.row() else { return };
        let l = p.at();
        if r.is(DIR) {
            return self.folder_sizes(p);
        }
        if l.inner.is_some() {
            if edit {
                return tell(&self.window, "Extract the file first", "Edit it on disk, then copy it back into the archive.");
            }
            return self.take_out(&l, &r.name, |f| viewer::show(&f));
        }
        let f = l.path.join(&r.name);
        if remote::is_remote(&f) {
            if edit {
                return tell(&self.window, "Copy the file to this computer first", "Edit it here, then copy it back. That way no change is lost if the connection breaks.");
            }
            return self.fetch(&f, |f| viewer::show(&f));
        }
        let program = settings::with(|s| if edit { s.editor.clone() } else { s.viewer.clone() });
        if !edit && program.trim().is_empty() {
            return viewer::show(&f);
        }
        open_in(&program, &f);
    }
    /// Search results are no place to put something. True when this was said.
    fn many_folders(&self, l: &Location) -> bool {
        if l.found.is_some() {
            tell(&self.window, "Open a folder first", "These are search results from several folders, so it is not clear where the new item should go.");
        }
        l.found.is_some()
    }
    fn transfer(&self, moving: bool) {
        let (h, p) = (&self.window, self.panel());
        let names = p.targets();
        if names.is_empty() {
            return;
        }
        let (from, to) = (p.at(), self.other().at());
        if self.many_folders(&to) {
            return;
        }
        let away = |l: &Location| remote::is_remote(&l.path);
        if from.inner.is_some() && away(&to) || to.inner.is_some() && away(&from) {
            return tell(h, "Extract the files first", "Files cannot be copied directly between an archive and a server.");
        }
        if from.inner.is_some() && moving {
            return tell(h, "Copy the files instead", "Files can be copied out of an archive (F5) but not moved.");
        }
        if to.inner.is_some() {
            if from.inner.is_some() {
                return tell(h, "Extract the files to a folder first", "Files cannot be copied directly between archives.");
            }
            if moving {
                return tell(h, "Copy the files instead", "Files can be copied into an archive (F5) but not moved.");
            }
            let sources = p.target_paths();
            if confirm(h, &t!("Add {} to “{}”?", what(&names), name_of(&folder(&to.path))), "Items with the same names are replaced.", "Add") {
                self.modify(to.path, Edit::Add { sources, inner: to.inner.unwrap_or_default() });
            }
            return;
        }
        let packed = from.inner.is_some();
        let (verb, title) = if packed { ("Extract", t!("Extract {}", what(&names))) } else if moving { ("Move", t!("Move {}", what(&names))) } else { ("Copy", t!("Copy {}", what(&names))) };
        let mut dest = to.path.display().to_string();
        if !dest.ends_with('/') {
            dest.push('/');
        }
        let local = !packed && !away(&from) && !away(&to);
        let paths = p.target_paths();
        // One item is shown with its name, to give it another or only that.
        let one = paths.first().filter(|_| local && paths.len() == 1).cloned();
        let own = one.as_deref().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
        let home_of = one.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        if home_of.as_ref() == Some(&to.path) {
            dest.clear();
        }
        dest += &own;
        let shown = dest.clone();
        let mut f = vec![text("To:", dest), choice("Existing items:", &["Ask", "Replace", "Replace if newer", "Keep both", "Skip"], 0)];
        if local {
            f.push(check("Verify the copy", settings::with(|s| s.verify)));
        }
        let Some(a) = form::ask(h, &title, if moving && one.is_some() { "To rename it here, write only the new name." } else { "" }, f, &[verb, "Cancel"]) else { return };
        let options = Options { conflict: conflict(&a, 1), verify: local && a.on(2), ..Options::default() };
        let typed = a.text(0).trim().to_string();
        if typed.is_empty() {
            return;
        }
        let base = if packed { from.path.parent().unwrap_or(&from.path).to_path_buf() } else { home_of.unwrap_or_else(|| from.path.clone()) };
        let there = remote::is_remote(typed.as_ref());
        let d = if there { PathBuf::from(&typed) } else { base.join(match typed.strip_prefix("~/") { Some(r) => home().join(r), None => PathBuf::from(&typed) }) };
        let mut d = d;
        if let Some(s) = &one && !there {
            let itself = |x: &Path| x == s.as_path();
            if typed == shown && !itself(&d) {
                d = to.path.clone();
            } else if d == *s {
                return;
            } else if moving && d.parent() == s.parent() && (itself(&d) || !d.is_dir()) && !typed.ends_with('/') {
                return self.rename_to(p, s, &d.file_name().unwrap_or_default().to_string_lossy());
            }
        }
        if packed && there {
            return tell(h, "Extract the files first", "Files cannot be copied directly between an archive and a server.");
        }
        if packed {
            let x = Extract { archive: from.path.clone(), items: names.iter().filter_map(|n| child(&from, n).inner).collect(), base: from.inner.unwrap_or_default(), dest: d, password: password(&from.path), allow_huge: false };
            return self.extract(&title, x, options);
        }
        let pairs = if remote::is_remote(&d) {
            // A server is not asked here: what ends in "/" or is unchanged is a folder.
            let into = typed == shown || typed.ends_with('/') || paths.len() > 1;
            Some(paths.iter().map(|s| (s.clone(), if into { d.join(s.file_name().unwrap_or_default()) } else { d.clone() })).collect())
        } else if d.is_dir() {
            None
        } else if paths.len() == 1 && !typed.ends_with('/') {
            Some(vec![(paths[0].clone(), d.clone())])
        } else if d.exists() {
            return tell(h, "The destination is a file", "Choose a folder for several items.");
        } else {
            Some(paths.iter().map(|s| (s.clone(), d.join(s.file_name().unwrap_or_default()))).collect())
        };
        p.select(|l| l.select_all(false));
        self.job(&title, move |c| match pairs {
            Some(v) => ops::transfer_to(c, &v, &options, moving),
            None if moving => ops::move_items(c, &paths, &d, &options),
            None => ops::copy(c, &paths, &d, &options),
        }, not_copied);
    }
    fn extract(&self, title: &str, x: Extract, options: Options) {
        let (t, again) = (title.to_string(), x.clone());
        let conflict = options.conflict;
        self.job(title, move |c| archive::extract(c, &x, &options), move |r| {
            let h = &app().window;
            match r {
                Err(e) if matches!(e.kind, Kind::PasswordRequired | Kind::WrongPassword) => {
                    let m = if e.kind == Kind::WrongPassword { "That password is not right." } else { "" };
                    if let Some(a) = form::ask(h, "The archive needs a password", m, vec![Field::Text { label: i18n::tr("Password:"), value: String::new(), secret: true }], &["Continue", "Cancel"]) {
                        PASSWORDS.with_borrow_mut(|p| p.insert(again.archive.clone(), a.text(0).into()));
                        app().extract(&t, Extract { password: Some(a.text(0).into()), ..again }, Options { conflict, ..Options::default() });
                    }
                }
                Err(e) if e.kind == Kind::Expands && !again.allow_huge => {
                    if confirm(h, "This archive looks suspicious", &e.to_string(), "Extract Anyway") {
                        app().extract(&t, Extract { allow_huge: true, ..again }, Options { conflict, ..Options::default() });
                    }
                }
                r => jobs::report(h, "Not everything was extracted", &r),
            }
        });
    }
    fn modify(&self, path: PathBuf, edit: Edit) {
        let title = t!("Change “{}”", name_of(&folder(&path)));
        self.job(&title, move |c| archive::modify(c, &path, &edit, password(&path).as_deref(), 6), |r| finished("The archive was not changed", r));
    }
    fn delete(&self, p: &Panel, permanent: bool) {
        let (h, names, l) = (&self.window, p.targets(), p.at());
        if names.is_empty() {
            return;
        }
        if l.inner.is_some() {
            if confirm(h, &t!("Delete {} from the archive?", what(&names)), "You can’t undo this.", "Delete") {
                self.modify(l.path.clone(), Edit::Remove { items: names.iter().filter_map(|n| child(&l, n).inner).collect() });
            }
            return;
        }
        let away = remote::is_remote(&l.path);
        let permanent = permanent || away;
        let yes = if permanent {
            confirm(h, &t!("Permanently delete {}?", what(&names)), if away { "They are deleted on the server, which has no Trash. You can’t undo this." } else { "The items do not go to the Trash. You can’t undo this." }, "Delete")
        } else {
            !settings::with(|s| s.confirm_trash) || confirm(h, &t!("Move {} to the Trash?", what(&names)), &l.path.display().to_string(), "Move to Trash")
        };
        if yes {
            let v = p.target_paths();
            let title = if permanent { t!("Delete {}", what(&names)) } else { t!("Move {} to the Trash", what(&names)) };
            self.job(&title, move |c| ops::delete(c, &v, permanent, &Options::default()), |r| finished("Not everything was deleted", r));
        }
    }
    fn rename(&self, p: &Panel) {
        let (h, l) = (&self.window, p.at());
        let Some(r) = p.row() else { return };
        let Some(a) = form::ask(h, &t!("Rename “{}”", r.own_name()), "", vec![text("New name:", r.own_name())], &["Rename", "Cancel"]) else { return };
        let new = a.text(0).to_string();
        if new == r.own_name() {
            return;
        }
        if l.inner.is_some() {
            return self.modify(l.path.clone(), Edit::Rename { item: child(&l, &r.name).inner.unwrap_or_default(), new_name: new });
        }
        if remote::is_remote(&l.path) {
            let (side, from, to) = (p.side, l.path.join(&r.name), new.clone());
            return self.job_quietly(&t!("Rename “{}”", r.name), move |_| ops::rename(&from, &to), move |r| match r {
                Ok(_) => app().panels[side].reload(Some(new)),
                Err(e) => tell(&app().window, "The item could not be renamed", &e.to_string()),
            });
        }
        self.rename_to(p, &l.path.join(&r.name), &new);
    }
    fn rename_to(&self, p: &Panel, path: &Path, new: &str) {
        let own = path.file_name().unwrap_or_default().to_string_lossy();
        // Found files keep the folder before their name.
        let after = path.strip_prefix(p.at().path).map_or(new.into(), |r| r.with_file_name(new).display().to_string());
        match ops::rename(path, new) {
            Ok(_) => p.reload(Some(after)),
            Err(e) => self.refused(&self.window, &t!("“{}” could not be renamed", own), &e, Task::Rename { path: path.into(), name: new.into() }, p.side, after),
        }
    }
    fn create(&self, p: &Panel, dir: bool) {
        let (h, l) = (&self.window, p.at());
        if self.many_folders(&l) {
            return;
        }
        if l.inner.is_some() {
            return self.on_disk();
        }
        let start = if dir { p.row().filter(|r| r.is(DIR)).map(|r| r.name).unwrap_or_default() } else { t!("New.txt") };
        let note = if dir { "Write several levels with a slash between them." } else { "" };
        let Some(a) = form::ask(h, if dir { "New Folder" } else { "New File" }, note, vec![text("Name:", start)], &["Create", "Cancel"]) else { return };
        let n = a.text(0).trim().to_string();
        let first = n.split('/').next().unwrap_or(&n).to_string();
        if remote::is_remote(&l.path) {
            let side = p.side;
            return self.job_quietly(&t!("Create “{}”", n), move |_| if dir { ops::make_dir(&l.path, &n) } else { ops::make_file(&l.path, &n) }, move |r| match r {
                Ok(_) => app().panels[side].reload(Some(first)),
                Err(e) => tell(&app().window, "It could not be created", &e.to_string()),
            });
        }
        match if dir { ops::make_dir(&l.path, &n) } else { ops::make_file(&l.path, &n) } {
            Ok(_) => p.reload(Some(first)),
            Err(e) => {
                let (parent, name) = (l.path, n.clone());
                let task = if dir { Task::MakeDir { parent, name } } else { Task::MakeFile { parent, name } };
                self.refused(h, &t!("“{}” could not be created", n), &e, task, p.side, first)
            },
        }
    }
    fn pack(&self, p: &Panel) {
        let h = &self.window;
        if p.at().inner.is_some() || remote::is_remote(&p.at().path) {
            return self.on_disk();
        }
        let v = p.target_paths();
        let Some(first) = v.first() else { return };
        let stem = if v.len() == 1 { first.file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { name_of(&folder(p.at().path)).replace('/', i18n::tr("Files")) };
        const KINDS: [(&str, &str, Format); 5] = [("ZIP", "zip", Format::Zip), ("7z", "7z", Format::SevenZ), ("TAR + GZ", "tar.gz", Format::TarGz), ("TAR + XZ", "tar.xz", Format::TarXz), ("TAR", "tar", Format::Tar)];
        let f = vec![
            text("Archive:", self.destination().join(stem).display().to_string()), choice("Type:", &KINDS.map(|k| k.0), 0), choice("Compression:", &["None", "Fast", "Normal", "Best"], 2),
            Field::Text { label: i18n::tr("Password:"), value: String::new(), secret: true }, Field::Text { label: i18n::tr("Repeat password:"), value: String::new(), secret: true },
        ];
        let Some(a) = form::ask(h, "Create Archive", "A password works for ZIP and 7z.", f, &["Create", "Cancel"]) else { return };
        if a.text(3) != a.text(4) {
            return tell(h, "The passwords differ", "Write the same password twice.");
        }
        let (_, ext, format) = KINDS[a.at(1)];
        let secret = Some(a.text(3).to_string()).filter(|s| !s.is_empty());
        if secret.is_some() && !matches!(format, Format::Zip | Format::SevenZ) {
            return tell(h, "This type has no password", "Choose ZIP or 7z.");
        }
        let mut name = a.text(0).trim().to_string();
        if !name.to_lowercase().ends_with(&format!(".{ext}")) {
            name = format!("{name}.{ext}");
        }
        let output = p.at().path.join(name);
        let overwrite = output.exists();
        if overwrite && !confirm(h, "Replace the existing archive?", &output.display().to_string(), "Replace") {
            return;
        }
        let c = archive::Create { sources: v, output, format, level: [0, 2, 6, 9][a.at(2)], password: secret, overwrite };
        self.job("Create archive", move |j| archive::create(j, &c), |r| finished("The archive was not created", r));
    }
    fn unpack(&self, p: &Panel) {
        if p.at().inner.is_some() {
            return self.transfer(false);
        }
        self.archives(p, |v| {
            let f = vec![text("To:", self.destination().display().to_string()), check("Put each archive in a folder of its own", v.len() > 1), choice("Existing items:", &["Ask", "Replace", "Replace if newer", "Keep both", "Skip"], 0)];
            let title = if v.len() == 1 { t!("Extract “{}”", name_of(&folder(&v[0]))) } else { t!("Extract {}", count(v.len() as u64, "archive")) };
            let Some(a) = form::ask(&self.window, &title, "", f, &["Extract", "Cancel"]) else { return };
            for x in v {
                let mut dest = p.at().path.join(a.text(0).trim());
                if a.on(1) {
                    let n = x.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    dest = dest.join(n.strip_suffix(".tar").unwrap_or(&n));
                }
                let e = Extract { password: password(&x), archive: x, dest, ..Extract::default() };
                self.extract(&title, e, Options { conflict: conflict(&a, 2), ..Options::default() });
            }
        });
    }
    fn split(&self, path: PathBuf) {
        let h = &self.window;
        let Some(a) = form::ask(h, &t!("Split “{}”", name_of(&folder(&path))), "", vec![text("Size of a part in MB:", "100"), text("To:", self.destination().display().to_string())], &["Split", "Cancel"]) else { return };
        match a.text(0).trim().parse::<u64>().ok().filter(|n| (1..1 << 40).contains(n)) {
            Some(n) => {
                let dest = PathBuf::from(a.text(1));
                self.job("Split file", move |c| bifold_core::tools::split(c, &path, &dest, n << 20), |r| finished("The file was not split", r));
            }
            None => tell(h, "The size is not valid", "Write a whole number of megabytes."),
        }
    }
    fn folder_sizes(&self, p: &Panel) {
        let l = p.at();
        if l.inner.is_some() {
            return self.on_disk();
        }
        let v: Vec<_> = p.targets().into_iter().filter(|n| p.listing.borrow().as_ref().and_then(|x| Some(x.row(x.find(n)?)?.0.is(DIR))) == Some(true)).collect();
        let side = p.side;
        self.job_quietly("Add up folders", move |c| v.into_iter().map(|n| Ok((ops::measure(c, &l.path.join(&n))?.1, n))).collect::<Result<Vec<_>>>(), move |r| {
            if let Ok(v) = r {
                app().panels[side].select(|l| v.iter().for_each(|(s, n)| l.set_dir_size(n, *s)));
            }
        });
    }
    /// Like `job`, for work that changes nothing on disk.
    pub fn job_quietly<T: std::any::Any + Send>(&self, title: &str, work: impl FnOnce(&JobCtl) -> Result<T> + Send + 'static, done: impl FnOnce(Result<T>) + 'static) {
        jobs::run(title, Show::over(&self.window), work, done);
    }
    fn compare_files(&self) {
        let h = &self.window;
        let (a, b) = (self.panel().target_paths(), self.other().target_paths());
        let (x, y) = match (a.as_slice(), b.as_slice()) {
            ([x, y], _) => (x.clone(), y.clone()),
            ([x], [y, ..]) => (x.clone(), y.clone()),
            _ => return tell(h, "Select two files", "Either two in this panel, or one in each panel."),
        };
        if remote::is_remote(&x) || remote::is_remote(&y) {
            return self.on_disk();
        }
        if x.is_dir() || y.is_dir() {
            return tell(h, "Select two files", "To compare folders, use Compare and Synchronise.");
        }
        self.job_quietly("Compare files", move |c| Ok((ops::first_difference(c, &x, &y)?, x, y)), move |r| {
            let h = &app().window;
            match r {
            Ok((None, x, y)) => tell(h, "The files are identical", &format!("{}\n{}", x.display(), y.display())),
            Ok((Some(n), x, y)) => tell(h, "The files differ", &t!("The first difference is at byte {}.\n\n{}\n{}", n + 1, x.display(), y.display())),
            Err(e) if e.is_cancelled() => {}
            Err(e) => tell(h, "The files could not be compared", &e.to_string()),
            }
        });
    }
    fn reveal(&self, p: &Path) {
        if form::testing() {
            return;
        }
        let uris = vec![gio::File::for_path(p).uri().to_string()];
        let r = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).and_then(|b| b.call_sync(Some("org.freedesktop.FileManager1"), "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1", "ShowItems", Some(&(uris, "").to_variant()), None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE));
        if r.is_err() {
            open_file(p.parent().unwrap_or(p));
        }
    }
    fn properties(&self, p: &Path) {
        let h = &self.window;
        if remote::is_remote(p) {
            return self.on_disk();
        }
        let m = match std::fs::symlink_metadata(p) {
            Ok(m) => m,
            Err(e) => return tell(h, "The item cannot be read", &e.to_string()),
        };
        let link = m.file_type().is_symlink();
        let kind = if link { t!("Link to {}", std::fs::read_link(p).unwrap_or_default().display()) } else if m.is_dir() { t!("Folder") } else { gio::content_type_get_description(&gio::content_type_guess(Some(p), None::<&[u8]>).0).to_string() };
        let mode = m.mode() & 0o7777;
        let letters: String = (0..9).map(|i| if mode >> (8 - i) & 1 == 1 { ['r', 'w', 'x'][i % 3] } else { '-' }).collect();
        let who = gio::File::for_path(p).query_info("owner::user,owner::group", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE);
        let who = who.map(|i| [i.attribute_string("owner::user"), i.attribute_string("owner::group")].into_iter().flatten().map(|s| s.to_string()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let size = if m.is_dir() { String::new() } else { t!("Size:  {}  ({} on the disk)\n", bytes(m.len()), bytes(m.blocks() * 512)) };
        let text_ = t!("{}\nIn:  {}\n{}Changed:  {}\nOwner and group:  {}\nPermissions:  {}", kind, p.parent().unwrap_or(p).display(), size, date(m.mtime()), who, letters);
        let title = name_of(&folder(p));
        if link {
            return tell(h, &title, &text_);
        }
        let Some(a) = form::ask(h, &title, &text_, vec![text("Permissions as a number:", format!("{mode:03o}"))], &["Save", "Cancel"]) else { return };
        let new = u32::from_str_radix(a.text(0).trim(), 8).ok().filter(|n| *n <= 0o7777);
        match new {
            None => tell(h, "The permissions are not valid", "Write three digits from 0 to 7, for example 644 or 755."),
            Some(n) if n == mode => {}
            Some(n) => {
                if let Err(e) = ops::set_attributes(p, &ops::AttrChange { mode: Some(n), ..Default::default() }) {
                    tell(h, "The permissions were not changed", &e.to_string());
                }
                self.refresh();
            }
        }
    }
    pub fn context_menu(&self, p: &Panel, on_item: bool, w: &impl IsA<gtk::Widget>, x: f64, y: f64) {
        use Command::*;
        let l: &[Option<Command>] = if on_item && !p.targets().is_empty() {
            &[Some(OpenItem), Some(View), Some(Edit), None, Some(Copy), Some(Move), Some(Rename), Some(Trash), None, Some(Pack), Some(Unpack), None, Some(ClipCopy), Some(ClipPaste), Some(CopyPath), Some(Reveal), Some(Properties)]
        } else {
            &[Some(MakeDir), Some(NewFile), Some(ClipPaste), None, Some(Terminal), Some(Refresh)]
        };
        let mut m: Vec<_> = l.iter().map(|c| (c.map(|c| c.title().to_string()).unwrap_or_default(), c.is_none_or(|c| self.state(c).0), false)).collect();
        let own: Vec<_> = settings::with(|s| s.addons.iter().filter(|a| a.on).cloned().collect());
        let names: Vec<_> = own.iter().map(|a| (a.name.clone(), true, false)).collect();
        // Many of them get a menu of their own.
        let many = own.len() > 6;
        if !own.is_empty() {
            m.push((String::new(), true, false));
            if many { m.push((t!("Add-ons"), true, false)) } else { m.extend(names.iter().cloned()) }
        }
        let place = w.clone();
        popup(w, x, y, &m, move |i| match i.checked_sub(l.len() + 1) {
            None => if let Some(c) = l.get(i).copied().flatten() { app().run(c) },
            Some(_) if many => {
                let own = own.clone();
                popup(&place, x, y, &names, move |i| app().run_own(&own[i]));
            }
            Some(i) => app().run_own(&own[i]),
        });
    }
    fn settings(&self) {
        let s = settings::get();
        let f = vec![
            text("Editor (F4):", &s.editor), text("Viewer (F3):", &s.viewer), check("Show hidden files", s.show_hidden), check("Show the toolbar", s.show_toolbar), check("Show the buttons between the panels", s.show_centre), check("Preview Pane", s.show_preview),
            check("Ask before moving items to the Trash", s.confirm_trash), check("Verify copies by reading them again", s.verify),
            check("Keep replaced files for 30 days, 5 GB at most", s.keep_replaced),
            Field::Choice { label: i18n::tr("Language:"), items: [i18n::tr("The computer’s")].into_iter().chain(i18n::LANGUAGES.iter().map(|l| l.name)).map(String::from).collect(), at: i18n::LANGUAGES.iter().position(|l| l.code == s.language).map_or(0, |i| i + 1) },
            check("Look for new versions once a day", s.updates == "daily"),
        ];
        let note = t!("Leave the editor empty for the usual one, and the viewer empty to use Bifold’s own. Keys can be changed in the file\n{}", settings::file().display());
        let was = s.language;
        let Some(a) = form::ask(&self.window, "Settings", &note, f, &["Save", "Fonts and Colours…", "Settings File…", "Add-ons…", "Cancel"]) else { return };
        settings::update(|s| {
            (s.editor, s.viewer) = (a.text(0).into(), a.text(1).into());
            (s.show_hidden, s.show_toolbar, s.show_centre, s.show_preview, s.confirm_trash, s.verify, s.keep_replaced) = (a.on(2), a.on(3), a.on(4), a.on(5), a.on(6), a.on(7), a.on(8));
            s.language = a.at(9).checked_sub(1).map_or("", |i| i18n::LANGUAGES[i].code).into();
            // Not ticked is an answer only when it was ticked before.
            if a.on(10) != (s.updates == "daily") {
                s.updates = if a.on(10) { "daily" } else { "never" }.into();
            }
        });
        settings::start_history();
        self.layout();
        self.refresh();
        if settings::with(|s| s.language != was) {
            tell(&self.window, "The language changes when you open Bifold again", "Work that is running can finish first.");
        }
        match a.button {
            1 => choices::fonts(),
            2 => choices::place(),
            3 => tools::addons(),
            _ => {}
        }
    }

    // ------------------------------------------------------------ other programs

    fn paste(&self) {
        let side = self.side.get();
        self.window.clipboard().read_value_async(gdk::FileList::static_type(), glib::Priority::DEFAULT, gio::Cancellable::NONE, move |v| {
            let l = v.ok().and_then(|v| v.get::<gdk::FileList>().ok()).map(|l| l.files()).unwrap_or_default();
            let v: Vec<PathBuf> = l.iter().filter_map(|f| f.path()).collect();
            glib::idle_add_local_once(move || app().receive(v, &app().panels[side]));
        });
    }
    /// Files from another program are always copied, never moved.
    pub fn receive(&self, v: Vec<PathBuf>, p: &Panel) {
        if v.is_empty() {
            return;
        }
        let l = p.at();
        if self.many_folders(&l) {
            return;
        }
        if let Some(inner) = l.inner {
            return self.modify(l.path, Edit::Add { sources: v, inner });
        }
        let title = t!("Copy {}", count(v.len() as u64, "item"));
        self.job(&title, move |c| ops::copy(c, &v, &l.path, &Options::default()), |r| finished("Not everything was copied", r));
    }
}

/// Changes to a copy that goes away would be lost, so it cannot be changed.
fn read_only(p: &Path) {
    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o400));
}
/// What did not arrive can often be brought later.
fn not_copied(r: Result<Report>) {
    match r {
        Err(e) if !e.is_cancelled() && history::list().first().is_some_and(|e| e.can_continue) => {
            tell(&app().window, "Not everything was copied", &format!("{e}\n\n{}", i18n::tr("When the cause is gone, you can continue it from Operation History.")));
        }
        r => finished("Not everything was copied", r),
    }
}
fn conflict(a: &Answer, i: usize) -> Conflict {
    [Conflict::Ask, Conflict::Replace, Conflict::ReplaceOlder, Conflict::KeepBoth, Conflict::Skip][a.at(i).min(4)]
}
pub fn password(p: &Path) -> Option<String> {
    PASSWORDS.with_borrow(|m| m.get(p).cloned())
}
fn what(names: &[String]) -> String {
    if let [n] = names { t!("“{}”", &n[bifold_core::found::base(n)..]) } else { count(names.len() as u64, "item") }
}
/// Show what went wrong, whatever kind of result the work had.
pub fn finished<T: std::any::Any>(title: &str, r: Result<T>) {
    let h = &app().window;
    let r = r.map(|v| (&v as &dyn std::any::Any).downcast_ref::<Report>().cloned().unwrap_or_default());
    jobs::report(h, title, &r);
}
