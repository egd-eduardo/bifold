//! The main window, and what every command does.

use bifold_core::{disguise, history, i18n, t};
use crate::bar::{Bar, DRAG_DIVIDER};
use crate::addons::{self, Button};
use crate::command::{ALL, Command, Key, MENUS};
use crate::form::{self, Answer, Field, check, choice, confirm, tell, text};
use crate::format::count;
use crate::jobs::{self, HWND2, Show};
use crate::panel::{CHANGED, PASSWORDS, Panel, child, display, folder, name_of};
use crate::preview::{self, Pane};
use crate::win::{self, *};
use crate::settings::Workspace;
use crate::{choices, palette, servers, settings, tools, updates, viewer};
use bifold_core::addons::{Addon, Scene};
use bifold_core::admin::{self, Task};
use bifold_core::archive::{self, Edit, Extract, Format};
use bifold_core::criteria::Criteria;
use bifold_core::error::{Error, Kind, Result};
use bifold_core::job::JobCtl;
use bifold_core::listing::{DIR, DISGUISED, Location};
use bifold_core::ops::{self, Conflict, Options, Report};
use bifold_core::{platform, remote};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Shell::*;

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
    std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| "C:\\".into())
}
/// Letters of the drives, with their names where that is quick to find out.
pub fn drives() -> Vec<(String, String)> {
    let have = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| have >> i & 1 == 1).map(|i| {
        let d = format!("{}:\\", (b'A' + i) as char);
        let (p, mut b) = (w(&d), [0u16; 64]);
        let label = unsafe {
            match GetDriveTypeW(p.as_ptr()) {
                3 if GetVolumeInformationW(p.as_ptr(), b.as_mut_ptr(), 64, null_mut(), null_mut(), null_mut(), null_mut(), 0) != 0 => from_w(&b),
                2 => t!("Removable"),
                4 => t!("Network"),
                5 => t!("CD or DVD"),
                _ => String::new(),
            }
        };
        (d, label)
    }).collect()
}

const MENU: usize = 1000;
/// Lines in the menu for the person's own commands
const OWN: usize = 4000;
const KEYS_BAR: [Command; 6] = [Command::View, Command::Edit, Command::Copy, Command::Move, Command::MakeDir, Command::Trash];
const RELOAD: usize = 1;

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
    pub window: Cell<HWND>,
    pub panels: [Panel; 2],
    pub side: Cell<usize>,
    pub toolbar: Rc<Bar>,
    pub centre: Rc<Bar>,
    pub preview: Rc<Pane>,
    keys: Vec<HWND>,
    split: Cell<f64>,
    /// The border that the mouse moves: 1 between the panels, 2 beside the pane
    dragging: Cell<u8>,
    ready: Cell<bool>,
    pub temp: RefCell<Vec<tempfile::TempDir>>,
    blue: HBRUSH,
}
struct Root;
impl Handler for Root {
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        APP.with(|a| a.get().cloned())?.message(h, m, w, l)
    }
    fn key(&self, _: HWND, m: &MSG) -> bool {
        APP.with(|a| a.get().cloned()).is_some_and(|a| a.key(m))
    }
    fn is_dialog(&self) -> bool {
        false
    }
}

pub fn start() {
    platform::set_trasher(Box::new(recycle));
    settings::start_history();
    let s = settings::get();
    let h = open(Rc::new(Root), "Bifold", WS_OVERLAPPEDWINDOW, WS_EX_ACCEPTFILES, null_mut(), (1180, 720));
    let run = |b: Button| app().press(&b);
    let state = |b: &Button| app().usable(b);
    let toolbar = Bar::new(h, false, run, state);
    let panels = [Panel::new(h, 0, &s.left), Panel::new(h, 1, &s.right)];
    let centre = Bar::new(h, true, run, state);
    let preview = Pane::new(h, || app().run(Command::TogglePreview));
    let keys = KEYS_BAR.iter().map(|c| {
        let key = c.keys(&s.shortcuts).first().map(|k| k.display()).unwrap_or_default();
        let title = if *c == Command::Trash { i18n::tr("Recycle") } else { c.title().trim_end_matches('…') };
        create("BUTTON", &format!("{key}  {title}"), BS_FLAT as u32, 0, h, MENU + position(*c))
    }).collect();
    let a = Rc::new(App {
        window: Cell::new(h), panels, side: Cell::new(0), toolbar, centre, preview, keys, split: Cell::new(s.split.clamp(0.1, 0.9)), dragging: Cell::new(0), ready: Cell::new(false),
        temp: RefCell::default(), blue: unsafe { CreateSolidBrush(rgb(222, 235, 250)) },
    });
    APP.with(|x| x.set(a.clone()).ok());
    a.menu_bar();
    if let Some([l, t, r, b]) = s.window {
        // Not where a screen used to be.
        let q = RECT { left: l, top: t, right: r, bottom: b };
        if unsafe { !MonitorFromRect(&q, MONITOR_DEFAULTTONULL).is_null() } {
            place(h, l, t, r - l, b - t);
        }
    }
    a.ready.set(true);
    a.dress();
    a.layout();
    unsafe { ShowWindow(h, if s.maximised { SW_SHOWMAXIMIZED } else { SW_SHOW }) };
    for p in &a.panels {
        p.go(p.at(), None);
    }
    a.activate(0);
}
fn position(c: Command) -> usize {
    ALL.iter().position(|x| *x == c).unwrap_or(0)
}
/// Move something to the Recycle Bin, and never delete it for good instead.
fn recycle(p: &Path) -> Result<Option<PathBuf>> {
    let root = p.ancestors().last().unwrap_or(p);
    if unsafe { GetDriveTypeW(wide_path(root).as_ptr()) } != 3 {
        return Err(Error::new(Kind::Unsupported, "This drive has no Recycle Bin. Use Shift+Delete to delete permanently").at(p));
    }
    let mut from = wide_path(p);
    if from.len() > 259 {
        return Err(Error::new(Kind::Unsupported, "The path is too long for the Recycle Bin").at(p));
    }
    from.push(0);
    unsafe {
        let mut o: SHFILEOPSTRUCTW = std::mem::zeroed();
        (o.wFunc, o.pFrom) = (FO_DELETE, from.as_ptr());
        // Windows asks when something does not fit into the bin.
        o.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NOERRORUI | FOF_SILENT) as u16;
        let r = SHFileOperationW(&mut o);
        if o.fAnyOperationsAborted != 0 {
            return Err(Error::cancelled());
        }
        // Access denied, in the words of Windows and of this old function
        if matches!(r, 5 | 0x78) {
            return Err(Error::from(std::io::Error::from_raw_os_error(5)).at(p));
        }
        if r != 0 || std::fs::symlink_metadata(p).is_ok() {
            return Err(Error::new(Kind::Io, "It could not be moved to the Recycle Bin. It may be in use").at(p));
        }
    }
    // Where it went is looked up when it is needed.
    Ok(None)
}
pub fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from)
}
pub fn system_dir() -> PathBuf {
    windows_dir().join("System32")
}
pub fn system_program(name: &str) -> String {
    system_dir().join(name).display().to_string()
}
/// Open a page in the person's browser.
pub fn browse(url: &str) {
    shell("open", url, "", &home());
}
/// True when the program or document opened.
pub fn shell(verb: &str, file: &str, args: &str, dir: &Path) -> bool {
    // The self-test starts nothing.
    if form::SCRIPT.with_borrow(|s| s.is_some()) {
        return true;
    }
    // Windows also looks for a bare name in `dir`, where a stranger's file may have it.
    let safe = system_dir();
    let dir = if Path::new(file).is_absolute() { dir } else { &safe };
    let (v, f, a, d) = (w(verb), w(file), w(args), wide_path(dir));
    unsafe { ShellExecuteW(null_mut(), v.as_ptr(), f.as_ptr(), if args.is_empty() { null() } else { a.as_ptr() }, d.as_ptr(), SW_SHOWNORMAL) as isize > 32 }
}

/// The rights of a program never change while it runs.
pub fn is_admin() -> bool {
    static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS.get_or_init(platform::is_admin)
}
/// After a refusal: for a step that the new Bifold finishes, and for others
pub const AGAIN: [&str; 2] = ["An administrator may be allowed to do it. Bifold then does it by itself after the restart.", "An administrator may be allowed to do it. After the restart, do the step again."];

impl App {
    /// Windows gives a running program no more rights, so Bifold closes and
    /// opens again. Only after a click, and Windows asks for permission itself.
    pub fn restart_as_admin(&self, owner: HWND, title: &str, why: &str, open: Option<(usize, PathBuf)>, rest: &[Task]) {
        let what = i18n::tr("Bifold closes and opens again with the same tabs, once Windows has your permission. Until you close it, everything is done as administrator, also by programs that you start from it. Files cannot be dragged into it from other programs, and network drives may be missing.");
        let again = if open.is_some() { String::new() } else { format!("{}\n\n", i18n::tr(AGAIN[rest.is_empty() as usize])) };
        let what = if why.is_empty() { what.to_string() } else { format!("{why}\n\n{again}{what}") };
        if !confirm(owner, title, &what, "Restart as Administrator") {
            return;
        }
        if jobs::busy() {
            return tell(owner, "Other work is still running", "Wait until the running operation has finished, or cancel it.");
        }
        self.save();
        let exe = std::env::current_exe().unwrap_or_default();
        let note = match rest {
            [] => None,
            rest => match admin::leave_note(rest) {
                Ok(n) => Some(n),
                Err(e) => return tell(owner, "Bifold could not restart as administrator", &e.to_string()),
            },
        };
        if shell("runas", &exe.display().to_string(), &admin_args(std::process::id(), open.as_ref().map_or(self.side.get(), |o| o.0), note.as_ref(), open.as_ref().map(|o| o.1.as_path())), &home()) {
            // The self-test starts nothing.
            if form::SCRIPT.with_borrow(|s| s.is_none()) {
                self.run(Command::Quit);
            }
        } else {
            let declined = std::io::Error::last_os_error().raw_os_error() == Some(1223);
            note.inspect(|n| _ = std::fs::remove_file(&n.0));
            if !declined {
                tell(owner, "Bifold could not restart as administrator", "Nothing has changed.");
            }
        }
    }
    /// What the Bifold without these rights was refused. The person has agreed
    /// to it there, and to the restart, so it is not asked again.
    pub fn finish(&self, note: &Path, sum: &str) {
        let title = "The step was not finished";
        let tasks = match admin::take_note(note, sum) {
            Ok(t) => t,
            Err(e) => return tell(self.window.get(), title, &e.to_string()),
        };
        let new = match &tasks[..] {
            [Task::MakeDir { name, .. } | Task::MakeFile { name, .. } | Task::Rename { name, .. }] => name.split(['\\', '/']).next().map(String::from),
            _ => None,
        };
        let side = self.side.get();
        jobs::run("Administrator Access", Show { owner: HWND2(self.window.get()), ..Show::default() }, move |c| admin::run_all(c, &tasks), move |r| {
            app().panels[1 - side].reload(None);
            app().panels[side].reload(new);
            finished(title, r);
        });
    }
    /// Say what did not work. When an administrator could do it, offer that.
    pub fn refused(&self, owner: HWND, title: &str, e: &Error, rest: &[Task]) {
        if e.admin { self.restart_as_admin(owner, title, &e.to_string(), None, rest) } else { tell(owner, title, &e.to_string()) }
    }
    /// Show the font and colours that the settings say now.
    pub fn dress(&self) {
        settings::with(|s| choose_font(&s.look.font, s.look.points()));
        self.panels.iter().for_each(Panel::dress);
        self.preview.dress();
    }
    pub fn families(&self) -> Vec<String> {
        families(self.window.get())
    }
    pub fn is_active(&self, side: usize) -> bool {
        self.side.get() == side
    }
    pub fn panel(&self) -> &Panel {
        &self.panels[self.side.get()]
    }
    pub fn other(&self) -> &Panel {
        &self.panels[1 - self.side.get()]
    }
    pub fn activate(&self, side: usize) {
        self.side.set(side);
        focus(self.panels[side].list);
        self.activated(side);
    }
    pub fn activated(&self, side: usize) {
        self.side.set(side);
        self.panels.iter().for_each(|p| redraw(p.path));
        self.update_state();
    }
    /// The title and the buttons follow the active panel.
    pub fn update_state(&self) {
        let title = format!("{} – Bifold", name_of(&self.panel().at()));
        set_text(self.window.get(), &if is_admin() { t!("Administrator: {}", title) } else { title });
        redraw(self.toolbar.window.get());
        redraw(self.centre.window.get());
        self.preview.follow();
    }
    fn menu_bar(&self) {
        let own = settings::with(|s| s.shortcuts.clone());
        unsafe {
            let bar = CreateMenu();
            for (title, items) in MENUS {
                let m = CreatePopupMenu();
                for c in *items {
                    match c {
                        None => AppendMenuW(m, MF_SEPARATOR, 0, null()),
                        Some(c) => {
                            let key = c.keys(&own).first().map(|k| format!("\t{}", k.display())).unwrap_or_default();
                            AppendMenuW(m, MF_STRING, MENU + position(*c), w(&format!("{}{key}", c.title())).as_ptr())
                        }
                    };
                }
                let own = settings::with(|s| s.addons.clone());
                if items.contains(&Some(Command::Addons)) && own.iter().any(|a| a.on) {
                    AppendMenuW(m, MF_SEPARATOR, 0, null());
                    for (i, a) in own.into_iter().enumerate().filter(|(_, a)| a.on) {
                        let b = Button::Own(a);
                        let key = Some(b.key()).filter(|k| !k.is_empty()).map(|k| format!("\t{k}")).unwrap_or_default();
                        AppendMenuW(m, MF_STRING, OWN + i, w(&format!("{}{key}", b.title().replace('&', "&&").replace('\t', " "))).as_ptr());
                    }
                }
                AppendMenuW(bar, MF_POPUP, m as usize, w(&i18n::tr(title).replace('_', "&")).as_ptr());
            }
            let old = GetMenu(self.window.get());
            SetMenu(self.window.get(), bar);
            DestroyMenu(old);
        }
    }
    /// Buttons, menus and keys after the person's own commands have changed.
    pub fn own_changed(&self) {
        self.menu_bar();
        self.toolbar.layout();
        self.centre.layout();
    }
    fn usable(&self, b: &Button) -> (bool, bool) {
        match b {
            Button::Do(c) => self.state(*c),
            Button::Own(a) => (a.on, false),
        }
    }
    /// Width of the preview pane with the border before it; 0 when it is off.
    /// The panels always keep some room.
    fn beside(&self) -> i32 {
        let h = self.window.get();
        let (on, wide) = settings::with(|s| (s.show_preview, s.preview_width));
        let most = (client(h).right - px(h, 420)).max(px(h, preview::LEAST));
        if on { px(h, wide.clamp(preview::LEAST, 4000)).min(most) + px(h, 6) } else { 0 }
    }
    pub fn layout(&self) {
        if !self.ready.get() {
            return;
        }
        let h = self.window.get();
        let r = client(h);
        let (bar, keys) = (Bar::thickness(h), px(h, 32));
        let (tools, middle) = settings::with(|s| (s.show_toolbar, s.show_centre));
        win::show(self.toolbar.window.get(), tools);
        win::show(self.centre.window.get(), middle);
        let top = if tools { px(h, 34) } else { 0 };
        place(self.toolbar.window.get(), 0, 0, r.right, top);
        let bottom = r.bottom - keys;
        let gap = if middle { bar + px(h, 4) } else { px(h, 6) };
        let beside = self.beside();
        let right = r.right - beside;
        let left = ((right - gap) as f64 * self.split.get()) as i32;
        self.panels[0].layout(RECT { left: 0, top, right: left, bottom });
        self.panels[1].layout(RECT { left: left + gap, top, right, bottom });
        place(self.preview.window.get(), right + px(h, 6), top, beside - px(h, 6), bottom - top);
        self.preview.show(beside > 0);
        place(self.centre.window.get(), left, top, gap, bottom - top);
        let n = self.keys.len() as i32;
        for (i, k) in self.keys.iter().enumerate() {
            let (a, b) = (r.right * i as i32 / n, r.right * (i as i32 + 1) / n);
            place(*k, a + px(h, 2), bottom + px(h, 2), b - a - px(h, 4), keys - px(h, 4));
        }
        redraw(h);
    }
    pub fn state(&self, c: Command) -> (bool, bool) {
        let p = self.panel();
        match c {
            Command::Back => (p.can_go(false), false),
            Command::Forward => (p.can_go(true), false),
            Command::Up => (crate::panel::parent(&p.at()).is_some(), false),
            Command::Admin => (!is_admin(), is_admin()),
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
            split: self.split.get(),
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
        let at = self.panel().places;
        let r = window_rect(at);
        if let Some(i) = popup(self.window.get(), &lines, POINT { x: r.left, y: r.bottom }) {
            self.workspace(&all[i].1);
        }
    }
    pub fn workspace(&self, w: &Work) {
        let h = self.window.get();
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
        self.split.set(w.split.clamp(0.15, 0.85));
        self.layout();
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
        let h = self.window.get();
        let mut p: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        unsafe { GetWindowPlacement(h, &mut p) };
        let r = p.rcNormalPosition;
        settings::update(|s| {
            (s.left, s.right, s.split) = (self.panels[0].state(), self.panels[1].state(), self.split.get());
            (s.window, s.maximised) = (Some([r.left, r.top, r.right, r.bottom]), p.showCmd == SW_SHOWMAXIMIZED as u32);
            s.columns = self.panels[0].columns();
        });
    }

    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        match m {
            WM_SIZE => self.layout(),
            WM_GETMINMAXINFO => unsafe { (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: px(h, 620), y: px(h, 360) } },
            WM_DPICHANGED => {
                let r = unsafe { *(l as *const RECT) };
                refont(h);
                self.dress();
                place(h, r.left, r.top, r.right - r.left, r.bottom - r.top);
                self.layout();
            }
            WM_SETFOCUS => focus(self.panel().list),
            WM_ACTIVATE if w & 0xffff == 0 => return Some(0),
            WM_NOTIFY => {
                let n = unsafe { &*(l as *const NMHDR) };
                if n.code == TTN_GETDISPINFOW {
                    return None;
                }
                return self.panels.iter().find(|p| p.owns(n.hwndFrom)).map(|p| p.notify(l as *mut NMHDR));
            }
            WM_COMMAND => {
                let (id, code) = (w & 0xffff, w >> 16);
                match id {
                    300 | 301 => {
                        self.activate(id - 300);
                        self.panels[id - 300].new_tab();
                    }
                    310 | 311 => self.panels[id - 310].show_places(),
                    320 | 321 if code == EN_SETFOCUS as usize => self.activated(id - 320),
                    330 | 331 if code == EN_CHANGE as usize => self.panels[id - 330].set_filter(),
                    _ => {
                        if let Some(c) = id.checked_sub(MENU).and_then(|i| ALL.get(i)) {
                            if l != 0 {
                                focus(self.panel().list);
                            }
                            self.run(*c);
                        } else if let Some(a) = id.checked_sub(OWN).and_then(|i| settings::with(|s| s.addons.get(i).cloned())) {
                            self.run_own(&a);
                        }
                    }
                }
            }
            WM_INITMENUPOPUP => {
                for (i, c) in ALL.iter().enumerate() {
                    let (can, on) = self.state(*c);
                    unsafe {
                        EnableMenuItem(w as HMENU, (MENU + i) as u32, MF_BYCOMMAND | if can { MF_ENABLED } else { MF_GRAYED });
                        CheckMenuItem(w as HMENU, (MENU + i) as u32, MF_BYCOMMAND | if on { MF_CHECKED } else { 0 });
                    }
                }
            }
            WM_CTLCOLOREDIT if l as HWND == self.panel().path => unsafe {
                SetBkColor(w as HDC, rgb(222, 235, 250));
                return Some(self.blue as isize);
            },
            WM_SETCURSOR if w as HWND == h && l & 0xffff == HTCLIENT as isize && self.on_divider(cursor()) > 0 => unsafe {
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                return Some(1);
            },
            WM_LBUTTONDOWN if self.on_divider(cursor()) > 0 => self.drag(self.on_divider(cursor())),
            DRAG_DIVIDER => self.drag(1),
            WM_MOUSEMOVE if self.dragging.get() > 0 => {
                let (x, all) = (point(l).x, client(h).right);
                if self.dragging.get() == 1 {
                    self.split.set((x as f64 / (all - self.beside()).max(1) as f64).clamp(0.15, 0.85));
                } else {
                    // Saved with the other settings when Bifold closes
                    self.preview.widen((all - x - px(h, 3)) * 96 / px(h, 96));
                }
                self.layout();
            }
            WM_LBUTTONUP if self.dragging.get() > 0 => {
                self.dragging.set(0);
                unsafe { ReleaseCapture() };
            }
            WM_DROPFILES => self.dropped(w as HDROP),
            // Several changes in a row are read once. While a job runs, its end does it.
            CHANGED => unsafe {
                SetTimer(h, RELOAD + w, 200, None);
            },
            WM_TIMER => {
                unsafe { KillTimer(h, w) };
                if let Some(p) = w.checked_sub(RELOAD).and_then(|i| self.panels.get(i)).filter(|p| !p.loading.get()) {
                    p.reload(None);
                }
            }
            WM_CLOSE => {
                if jobs::busy() {
                    if !confirm(h, "Stop what is running?", "Files are still being copied, moved or packed. Finished files stay; the one in progress is removed.", "Stop and Exit") {
                        return Some(0);
                    }
                    jobs::cancel_all();
                    // Let the workers tidy up.
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while jobs::busy() && std::time::Instant::now() < until {
                        pump();
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
                self.save();
                self.temp.borrow_mut().clear();
                unsafe { DestroyWindow(h) };
            }
            WM_ENDSESSION if w != 0 => self.save(),
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            _ => return None,
        }
        Some(0)
    }
    /// The border under a point of the screen: 1, 2, or 0 for none.
    fn on_divider(&self, mut p: POINT) -> u8 {
        unsafe { ScreenToClient(self.window.get(), &mut p) };
        let gap = px(self.window.get(), 6);
        let beside = self.beside();
        let right = client(self.window.get()).right - beside;
        let x = ((right - gap) as f64 * self.split.get()) as i32;
        if beside > 0 && p.x >= right && p.x <= right + gap {
            2
        } else {
            (!settings::with(|s| s.show_centre) && p.x >= x && p.x <= x + gap) as u8
        }
    }
    fn drag(&self, border: u8) {
        self.dragging.set(border);
        unsafe { SetCapture(self.window.get()) };
    }
    fn key(&self, m: &MSG) -> bool {
        if m.message != WM_KEYDOWN && m.message != WM_SYSKEYDOWN {
            return false;
        }
        let vk = m.wParam as u16;
        let in_list = self.panels.iter().any(|p| p.list == m.hwnd);
        if let Some(p) = self.panels.iter().find(|p| p.path == m.hwnd || p.filter == m.hwnd) {
            let is_path = p.path == m.hwnd;
            match vk {
                VK_RETURN | VK_TAB | VK_DOWN => {
                    let t = win::text(p.path);
                    focus(p.list);
                    if is_path && vk == VK_RETURN {
                        p.typed(&t);
                    }
                    return true;
                }
                VK_ESCAPE => {
                    if is_path {
                        set_text(p.path, &display(&p.at()));
                        focus(p.list);
                    } else {
                        p.toggle_filter(false);
                    }
                    return true;
                }
                // Text fields keep their own keys; the function keys always work.
                _ if !(VK_F1..=VK_F12).contains(&vk) => return false,
                _ => {}
            }
        } else if self.preview.text() == m.hwnd {
            // The text there keeps its own keys too, and lets go with these.
            if matches!(vk, VK_ESCAPE | VK_TAB) {
                focus(self.panel().list);
                return true;
            }
            if !(VK_F1..=VK_F12).contains(&vk) {
                return false;
            }
        } else if !in_list {
            return false;
        }
        if in_list && vk == VK_APPS {
            self.context_menu(self.panel(), self.panel().row_point());
            return true;
        }
        if in_list && vk == VK_ESCAPE && !win::text(self.panel().filter).is_empty() {
            self.panel().toggle_filter(false);
            return true;
        }
        let k = Key::pressed(vk);
        let c = settings::with(|s| ALL.iter().copied().find(|c| c.keys(&s.shortcuts).contains(&k)));
        if let Some(c) = c {
            self.run(c);
            return true;
        }
        let own = settings::with(|s| s.addons.iter().find(|a| a.on && Key::parse(&a.key) == Some(k)).cloned());
        own.inspect(|a| self.run_own(a)).is_some()
    }

    // ------------------------------------------------------------ commands

    pub fn run(&self, c: Command) {
        use Command::*;
        let (h, p) = (self.window.get(), self.panel());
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
            Reveal => self.with_files(|v| { shell("open", &windows_dir().join("explorer.exe").display().to_string(), &format!("/select,\"{}\"", v[0].display()), &at.path); }),
            Terminal if remote::is_remote(&at.path) => self.on_disk(),
            Terminal => {
                let d = if packed { at.path.parent().unwrap_or(&at.path).to_path_buf() } else { at.path };
                // The folder's name is not an argument: Windows Terminal takes what follows a ";" for a command.
                let wt = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join(r"Microsoft\WindowsApps\wt.exe"));
                if !wt.is_some_and(|wt| std::fs::symlink_metadata(&wt).is_ok() && shell("open", &wt.display().to_string(), "-d .", &d)) {
                    shell("open", &system_program("cmd.exe"), "", &d);
                }
            }
            CopyPath => {
                let v: Vec<_> = p.targets().iter().map(|n| display(&child(&at, n))).collect();
                set_clipboard(13, &w(&if v.is_empty() { display(&at.lasting()) } else { v.join("\r\n") }).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>());
            }
            ClipCopy => self.with_files(clip_files),
            ClipPaste => self.paste(),
            Pack => self.pack(p),
            Unpack => self.unpack(p),
            TestArchive => self.archives(p, |v| {
                for a in v {
                    let (x, name) = (a.clone(), name_of(&folder(&a)));
                    self.job(&t!("Test “{}”", name), move |c| archive::test(c, &x, password(&x).as_deref()), move |r| match r {
                        Ok(n) => tell(app().window.get(), "The archive is fine", &t!("“{}”: {} checked.", name, count(n, "item"))),
                        Err(e) if e.is_cancelled() => {}
                        Err(e) => tell(app().window.get(), &t!("“{}” is damaged or unreadable", name), &e.to_string()),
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
            Admin => self.restart_as_admin(h, "Restart as administrator?", "", None, &[]),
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
                focus(p.path);
                send(p.path, EM_SETSEL, 0, -1);
            }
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
            Connect => servers::connect(),
            Disconnect => servers::remove(),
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
                Some(e) => self.undo(h, &e, || {}),
                None => tell(h, if c == Undo { "There is nothing to undo" } else { "There is nothing to redo" }, ""),
            },
            Fonts => choices::fonts(),
            Settings => self.settings(),
            Help => crate::help::show(),
            Shortcuts => tools::shortcuts(),
            Update => updates::look(true),
            Website => browse("https://github.com/egd-eduardo/bifold"),
            About => tell(h, &format!("Bifold {}", bifold_core::update::VERSION), "A two-panel file manager.\n\nCreated by Eduardo Dias. Many parts were made using AI.\n\nOpen source under the Apache License 2.0. The licences of the libraries it uses are in THIRD-PARTY-NOTICES.md, beside the program.\n\nBifold collects nothing, and uses the network only for servers that you connect to, and to look for new versions if you want that."),
            Quit => post(h, WM_CLOSE, 0, 0),
            #[allow(unreachable_patterns)]
            _ => {}
        }
        self.update_state();
    }
    pub fn refresh(&self) {
        self.panels.iter().for_each(|p| p.reload(None));
    }
    fn on_disk(&self) {
        tell(self.window.get(), "Copy the files to this computer first", "This works on files on this computer, not inside an archive or on a server.");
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
        if v.is_empty() { tell(self.window.get(), "Select an archive", "None of the selected items is a supported archive.") } else { f(v) }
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
        jobs::run(title, Show { owner: HWND2(self.window.get()), ..Show::default() }, work, move |r| {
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
        jobs::run(&name, Show { owner: HWND2(self.window.get()), quiet: !a.output, outlives: true, ..Show::default() }, move |c| bifold_core::addons::run(c, &x, &scene), move |r| {
            app().refresh();
            addons::finished(app().window.get(), &a, r);
        });
    }
    /// After a power failure, say. Asked once.
    pub fn offer_to_continue(&self) {
        let Some(e) = history::interrupted() else { return };
        let to = if e.to.is_empty() { String::new() } else { format!("{}\n", t!("To: {}", e.to)) };
        let what = format!("{}\n{to}\n{}", crate::format::date(e.time), i18n::tr("Bifold can do the rest now. You can also continue later from Operation History."));
        match form::ask(self.window.get(), &t!("{} was interrupted", e.title), &what, vec![], &["Continue", "Not Now"]) {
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
    pub fn undo(&self, owner: HWND, e: &history::Shown, done: impl FnOnce() + 'static) {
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
            if form::ask(self.window.get(), &t!("“{}” may not be what it seems", disguise::shown(&r.name)), &what, vec![], &["Cancel", "Open Anyway"]).is_none() {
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
        if !shell("open", &c.path.display().to_string(), "", &l.path) {
            shell("openas", &c.path.display().to_string(), "", &l.path);
        }
    }
    /// Fetch one file from a server into a private folder, to look at it.
    fn fetch(&self, p: &Path, then: impl FnOnce(PathBuf) + 'static) {
        let dir = match tempfile::Builder::new().prefix("bifold-").tempdir() {
            Ok(d) => d,
            Err(e) => return tell(self.window.get(), "There is no place for the file", &e.to_string()),
        };
        let (from, to) = (vec![p.to_path_buf()], dir.path().to_path_buf());
        let file = to.join(p.file_name().unwrap_or_default());
        self.temp.borrow_mut().push(dir);
        self.job_quietly(&t!("Open “{}”", name_of(&folder(p))), move |c| ops::copy(c, &from, &to, &Options { private: true, ..Options::default() }), move |r| match r {
            Ok(_) if file.exists() => {
                read_only(&file);
                then(file);
            }
            r => jobs::report(app().window.get(), "The file could not be opened", &r),
        });
    }
    /// Take one file out of an archive into a private folder, to look at it.
    fn take_out(&self, l: &Location, name: &str, then: impl FnOnce(PathBuf) + 'static) {
        let dir = match tempfile::Builder::new().prefix("bifold-").tempdir() {
            Ok(d) => d,
            Err(e) => return tell(self.window.get(), "There is no place for the file", &e.to_string()),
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
            r => jobs::report(app().window.get(), "The file could not be opened", &r),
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
                return tell(self.window.get(), "Extract the file first", "Edit it on disk, then copy it back into the archive.");
            }
            return self.take_out(&l, &r.name, |f| viewer::show(&f));
        }
        let f = child(&l, &r.name).path;
        if remote::is_remote(&f) {
            if edit {
                return tell(self.window.get(), "Copy the file to this computer first", "Edit it here, then copy it back. That way no change is lost if the connection breaks.");
            }
            return self.fetch(&f, |f| viewer::show(&f));
        }
        let program = settings::with(|s| if edit { s.editor.clone() } else { s.viewer.clone() });
        if !edit && program.trim().is_empty() {
            return viewer::show(&f);
        }
        let program = if program.trim().is_empty() { system_program("notepad.exe") } else { program };
        if !shell("open", program.trim().trim_matches('"'), &format!("\"{}\"", f.display()), &l.path) {
            tell(self.window.get(), "The program did not start", &t!("{}\n\nChoose another one in Settings (F9).", program));
        }
    }

    /// Search results are no place to put something. True when this was said.
    fn many_folders(&self, l: &Location) -> bool {
        if l.found.is_some() {
            tell(self.window.get(), "Open a folder first", "These are search results from several folders, so it is not clear where the new item should go.");
        }
        l.found.is_some()
    }
    fn transfer(&self, moving: bool) {
        let (h, p) = (self.window.get(), self.panel());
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
        let mark = if away(&to) { '/' } else { '\\' };
        if !dest.ends_with(mark) {
            dest.push(mark);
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
        let typed = a.text(0).trim().trim_matches('"').to_string();
        if typed.is_empty() {
            return;
        }
        let base = if packed { from.path.parent().unwrap_or(&from.path).to_path_buf() } else { home_of.unwrap_or_else(|| from.path.clone()) };
        let there = remote::is_remote(typed.as_ref());
        // A relative path is meant from the folder that this panel shows.
        let d = if there { folder(&typed).path } else if away(&from) && !Path::new(&typed).is_absolute() { child(&folder(base), &typed).path } else { base.join(&typed) };
        let mut d = d;
        if let Some(s) = &one && !there {
            let itself = |x: &Path| x.to_string_lossy().to_lowercase() == s.to_string_lossy().to_lowercase();
            if typed == shown && !itself(&d) {
                d = to.path.clone();
            } else if d == *s {
                return;
            } else if moving && d.parent() == s.parent() && (itself(&d) || !d.is_dir()) && !typed.ends_with(['\\', '/']) {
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
        let below = |d: &Path, s: &Path| child(&folder(d), &s.file_name().unwrap_or_default().to_string_lossy()).path;
        let pairs = if remote::is_remote(&d) {
            // A server is not asked here: what ends in "/" or is unchanged is a folder.
            let into = typed == shown || typed.ends_with(['/', '\\']) || paths.len() > 1;
            Some(paths.iter().map(|s| (s.clone(), if into { below(&d, s) } else { d.clone() })).collect())
        } else if d.is_dir() {
            None
        } else if paths.len() == 1 && !typed.ends_with(['\\', '/']) {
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
            let h = app().window.get();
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
        let (h, names, l) = (self.window.get(), p.targets(), p.at());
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
            confirm(h, &t!("Permanently delete {}?", what(&names)), if away { "They are deleted on the server, which has no Recycle Bin. You can’t undo this." } else { "The items do not go to the Recycle Bin. You can’t undo this." }, "Delete")
        } else {
            !settings::with(|s| s.confirm_trash) || confirm(h, &t!("Move {} to the Recycle Bin?", what(&names)), &l.path.display().to_string(), "Move to Recycle Bin")
        };
        if yes {
            let v = p.target_paths();
            let title = if permanent { t!("Delete {}", what(&names)) } else { t!("Move {} to the Recycle Bin", what(&names)) };
            self.job(&title, move |c| ops::delete(c, &v, permanent, &Options::default()), |r| finished("Not everything was deleted", r));
        }
    }
    fn rename(&self, p: &Panel) {
        let (h, l) = (self.window.get(), p.at());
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
            let (side, from, to) = (p.side, child(&l, &r.name).path, new.clone());
            return self.job_quietly(&t!("Rename “{}”", r.name), move |_| ops::rename(&from, &to), move |r| match r {
                Ok(_) => app().panels[side].reload(Some(new)),
                Err(e) => tell(app().window.get(), "The item could not be renamed", &e.to_string()),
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
            Err(e) => self.refused(self.window.get(), &t!("“{}” could not be renamed", own), &e, &[Task::Rename { path: path.into(), name: new.into() }]),
        }
    }
    fn create(&self, p: &Panel, dir: bool) {
        let (h, l) = (self.window.get(), p.at());
        if self.many_folders(&l) {
            return;
        }
        if l.inner.is_some() {
            return self.on_disk();
        }
        let start = if dir { p.row().filter(|r| r.is(DIR)).map(|r| r.name).unwrap_or_default() } else { t!("New.txt") };
        let note = if dir { "Write several levels with a backslash between them." } else { "" };
        let Some(a) = form::ask(h, if dir { "New Folder" } else { "New File" }, note, vec![text("Name:", start)], &["Create", "Cancel"]) else { return };
        let n = a.text(0).trim().to_string();
        let first = n.split(['\\', '/']).next().unwrap_or(&n).to_string();
        if remote::is_remote(&l.path) {
            let side = p.side;
            return self.job_quietly(&t!("Create “{}”", n), move |_| if dir { ops::make_dir(&l.path, &n) } else { ops::make_file(&l.path, &n) }, move |r| match r {
                Ok(_) => app().panels[side].reload(Some(first)),
                Err(e) => tell(app().window.get(), "It could not be created", &e.to_string()),
            });
        }
        match if dir { ops::make_dir(&l.path, &n) } else { ops::make_file(&l.path, &n) } {
            Ok(_) => p.reload(Some(first)),
            Err(e) => {
                let (parent, name) = (l.path, n.clone());
                self.refused(h, &t!("“{}” could not be created", n), &e, &[if dir { Task::MakeDir { parent, name } } else { Task::MakeFile { parent, name } }])
            }
        }
    }
    fn pack(&self, p: &Panel) {
        let h = self.window.get();
        if p.at().inner.is_some() || remote::is_remote(&p.at().path) {
            return self.on_disk();
        }
        let v = p.target_paths();
        let Some(first) = v.first() else { return };
        let stem = if v.len() == 1 { first.file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { name_of(&folder(p.at().path)).replace([':', '\\'], "") };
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
            let Some(a) = form::ask(self.window.get(), &title, "", f, &["Extract", "Cancel"]) else { return };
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
        let h = self.window.get();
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
        self.job_quietly("Add up folders", move |c| v.into_iter().map(|n| Ok((ops::measure(c, &child(&l, &n).path)?.1, n))).collect::<Result<Vec<_>>>(), move |r| {
            if let Ok(v) = r {
                app().panels[side].select(|l| v.iter().for_each(|(s, n)| l.set_dir_size(n, *s)));
            }
        });
    }
    /// Like `job`, for work that changes nothing on disk.
    pub fn job_quietly<T: std::any::Any + Send>(&self, title: &str, work: impl FnOnce(&JobCtl) -> Result<T> + Send + 'static, done: impl FnOnce(Result<T>) + 'static) {
        jobs::run(title, Show { owner: HWND2(self.window.get()), ..Show::default() }, work, done);
    }
    fn compare_files(&self) {
        let h = self.window.get();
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
        self.job_quietly("Compare files", move |c| Ok((ops::first_difference(c, &x, &y)?, x, y)), move |r| match r {
            Ok((None, x, y)) => tell(h, "The files are identical", &format!("{}\n{}", x.display(), y.display())),
            Ok((Some(n), x, y)) => tell(h, "The files differ", &t!("The first difference is at byte {}.\n\n{}\n{}", n + 1, x.display(), y.display())),
            Err(e) if e.is_cancelled() => {}
            Err(e) => tell(h, "The files could not be compared", &e.to_string()),
        });
    }
    fn properties(&self, p: &Path) {
        let (v, f) = (w("properties"), wide_path(p));
        unsafe {
            let mut e: SHELLEXECUTEINFOW = std::mem::zeroed();
            e.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            (e.fMask, e.hwnd, e.lpVerb, e.lpFile, e.nShow) = (SEE_MASK_INVOKEIDLIST, self.window.get(), v.as_ptr(), f.as_ptr(), SW_SHOW);
            ShellExecuteExW(&mut e);
        }
    }
    pub fn context_menu(&self, p: &Panel, at: POINT) {
        use Command::*;
        self.activate(p.side);
        let some = !p.targets().is_empty();
        let l: &[Option<Command>] = if some {
            &[Some(OpenItem), Some(View), Some(Edit), None, Some(Copy), Some(Move), Some(Rename), Some(Trash), None, Some(Pack), Some(Unpack), None, Some(ClipCopy), Some(ClipPaste), Some(CopyPath), Some(Reveal), Some(Properties)]
        } else {
            &[Some(MakeDir), Some(NewFile), Some(ClipPaste), None, Some(Terminal), Some(Refresh)]
        };
        let mut m: Vec<_> = l.iter().map(|c| (c.map(|c| c.title().to_string()).unwrap_or_default(), true, false)).collect();
        let own: Vec<_> = settings::with(|s| s.addons.iter().filter(|a| a.on).cloned().collect());
        let names = || own.iter().map(|a| (a.name.clone(), true, false));
        if !own.is_empty() {
            m.push((String::new(), true, false));
            // Many of them get a menu of their own.
            if own.len() > 6 { m.push((t!("Add-ons"), true, false)) } else { m.extend(names()) }
        }
        let h = self.window.get();
        match popup(h, &m, at) {
            Some(i) if i < l.len() => if let Some(c) = l[i] { self.run(c) },
            Some(_) if own.len() > 6 => if let Some(i) = popup(h, &names().collect::<Vec<_>>(), at) { self.run_own(&own[i]) },
            Some(i) => self.run_own(&own[i - l.len() - 1]),
            None => {}
        }
    }
    fn settings(&self) {
        let s = settings::get();
        let f = vec![
            text("Editor (F4):", &s.editor), text("Viewer (F3):", &s.viewer), check("Show hidden files", s.show_hidden), check("Show the toolbar", s.show_toolbar), check("Show the buttons between the panels", s.show_centre), check("Preview Pane", s.show_preview),
            check("Ask before moving items to the Recycle Bin", s.confirm_trash), check("Verify copies by reading them again", s.verify),
            check("Keep replaced files for 30 days, 5 GB at most", s.keep_replaced),
            Field::Choice { label: i18n::tr("Language:"), items: [i18n::tr("The computer’s")].into_iter().chain(i18n::LANGUAGES.iter().map(|l| l.name)).map(String::from).collect(), at: i18n::LANGUAGES.iter().position(|l| l.code == s.language).map_or(0, |i| i + 1) },
            check("Look for new versions once a day", s.updates == "daily"),
        ];
        let note = t!("Leave the viewer empty to use Bifold’s own. Keys can be changed in the file\n{}", settings::file().display());
        let was = s.language;
        let Some(a) = form::ask(self.window.get(), "Settings", &note, f, &["Save", "Fonts and Colours…", "Settings File…", "Add-ons…", "Cancel"]) else { return };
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
            tell(self.window.get(), "The language changes when you open Bifold again", "Work that is running can finish first.");
        }
        match a.button {
            1 => choices::fonts(),
            2 => choices::place(),
            3 => tools::addons(),
            _ => {}
        }
    }

    // ------------------------------------------------------------ other programs

    fn dropped(&self, d: HDROP) {
        let mut at = cursor();
        unsafe { ScreenToClient(self.window.get(), &mut at) };
        let v = files_of(d);
        unsafe { DragFinish(d) };
        let right = window_rect(self.panels[1].list).left;
        let side = (cursor().x >= right) as usize;
        self.receive(v, &self.panels[side]);
    }
    fn paste(&self) {
        let v = unsafe {
            if !open_clipboard() {
                return;
            }
            let d = GetClipboardData(15);
            let v = if d.is_null() { vec![] } else { files_of(d as HDROP) };
            CloseClipboard();
            v
        };
        self.receive(v, self.panel());
    }
    /// Files from another program are always copied, never moved.
    fn receive(&self, v: Vec<PathBuf>, p: &Panel) {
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

/// What the new Bifold is told: whom to wait for, and where to go.
pub fn admin_args(process: u32, side: usize, note: Option<&(PathBuf, String)>, open: Option<&Path>) -> String {
    let mut s = format!("--after {process} --side {side}");
    if let Some((file, sum)) = note {
        s += &format!(" --finish \"{}\" {sum}", file.display());
    }
    if let Some(p) = open {
        let p = p.display().to_string();
        // A backslash before the quotation mark would take away its meaning.
        s += &format!(" \"{p}{}\"", if p.ends_with('\\') { "." } else { "" });
    }
    s
}
fn open_file(f: &Path) {
    shell("open", &f.display().to_string(), "", f.parent().unwrap_or(f));
}
/// Changes to a copy that goes away would be lost, so it cannot be changed.
fn read_only(f: &Path) {
    if let Ok(m) = f.metadata() {
        let mut p = m.permissions();
        p.set_readonly(true);
        let _ = std::fs::set_permissions(f, p);
    }
}
/// What did not arrive can often be brought later.
fn not_copied(r: Result<Report>) {
    match r {
        Err(e) if !e.is_cancelled() && history::list().first().is_some_and(|e| e.can_continue) => {
            tell(app().window.get(), "Not everything was copied", &format!("{e}\n\n{}", i18n::tr("When the cause is gone, you can continue it from Operation History.")));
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
    let h = app().window.get();
    let r = r.map(|v| (&v as &dyn std::any::Any).downcast_ref::<Report>().cloned().unwrap_or_default());
    jobs::report(h, title, &r);
}
fn files_of(d: HDROP) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(d, u32::MAX, null_mut(), 0)).map(|i| {
            let mut b = vec![0u16; DragQueryFileW(d, i, null_mut(), 0) as usize + 1];
            DragQueryFileW(d, i, b.as_mut_ptr(), b.len() as u32);
            PathBuf::from(from_w(&b))
        }).collect()
    }
}
fn clip_files(v: Vec<PathBuf>) {
    // DROPFILES: where the names begin, a point, and that they are wide
    let mut b: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    for p in v {
        b.extend(wide_path(&p).iter().flat_map(|c| c.to_le_bytes()));
    }
    b.extend([0, 0]);
    set_clipboard(15, &b);
}
/// Only one program can have the clipboard open. Others, such as a clipboard
/// history or a remote desktop, hold it for moments, so this waits a little.
fn open_clipboard() -> bool {
    let h = app().window.get();
    for _ in 0..20 {
        if unsafe { OpenClipboard(h) } != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    tell(h, "The clipboard is in use", "Another program is holding it. Try again in a moment");
    false
}
pub fn set_clipboard(format: u32, data: &[u8]) {
    unsafe {
        if !open_clipboard() {
            return;
        }
        EmptyClipboard();
        let m = GlobalAlloc(GMEM_MOVEABLE, data.len());
        let p = GlobalLock(m);
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
            GlobalUnlock(m);
            SetClipboardData(format, m);
        }
        CloseClipboard();
    }
}
