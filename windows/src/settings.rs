//! What the app remembers. Lives in %APPDATA%\Bifold, or beside the program
//! when a file called portable.txt is there.

use crate::command;
use bifold_core::addons::Addon;
use bifold_core::listing::{Location, SortKey};
use bifold_core::{i18n, store};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelState {
    pub tabs: Vec<Location>,
    pub active: usize,
    pub locked: Vec<usize>,
    pub sort: SortKey,
    pub descending: bool,
}
/// Both panels with all their tabs, under a name.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub name: String,
    pub left: PanelState,
    pub right: PanelState,
    pub split: f64,
}
impl Workspace {
    pub fn shows(&self, o: &Workspace) -> bool {
        self.left == o.left && self.right == o.right
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub left: PanelState,
    pub right: PanelState,
    pub split: f64,
    /// Left, top, right, bottom
    pub window: Option<[i32; 4]>,
    pub maximised: bool,
    pub show_hidden: bool,
    pub show_toolbar: bool,
    pub show_centre: bool,
    pub show_preview: bool,
    pub preview_width: i32,
    pub toolbar: Vec<String>,
    pub centre: Vec<String>,
    /// Buttons stay where they are.
    pub lock_bars: bool,
    pub favourites: Vec<String>,
    pub workspaces: Vec<Workspace>,
    /// The one opened or saved last; empty for none.
    pub workspace: String,
    /// What was open before a workspace took its place.
    pub before_workspace: Option<Workspace>,
    /// Names of the connections; their details are encrypted elsewhere.
    pub servers: Vec<String>,
    /// The person's own commands.
    pub addons: Vec<Addon>,
    pub shortcuts: HashMap<String, Vec<String>>,
    /// Such as "pt"; empty for the language of the computer.
    pub language: String,
    pub editor: String,
    pub viewer: String,
    pub verify: bool,
    pub confirm_trash: bool,
    /// For undoing what replaced them.
    pub keep_replaced: bool,
    /// Whether to look for new versions: "daily" or "never"; empty until somebody was asked.
    pub updates: String,
    /// Not before this time, in seconds since 1970
    pub next_look: u64,
    /// How far these settings have followed the program.
    pub revision: u32,
    pub columns: [i32; 3],
}
impl Default for Settings {
    fn default() -> Self {
        let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Settings {
            left: PanelState::default(), right: PanelState::default(), split: 0.5, window: None, maximised: false,
            show_hidden: false, show_toolbar: true, show_centre: true, show_preview: false, preview_width: 320, toolbar: own(command::TOOLBAR), centre: own(command::CENTRE), lock_bars: true,
            favourites: vec![], workspaces: vec![], workspace: String::new(), before_workspace: None, servers: vec![], addons: vec![], shortcuts: HashMap::new(), language: String::new(), editor: "notepad.exe".into(), viewer: String::new(),
            verify: false, confirm_trash: true, keep_replaced: true, updates: String::new(), next_look: 0, revision: 0, columns: [260, 90, 130],
        }
    }
}
thread_local! { static NOW: RefCell<Settings> = RefCell::default(); }

/// What was done is remembered beside the settings.
pub fn start_history() {
    let dir = file().with_file_name("history");
    if let Err(e) = bifold_core::history::configure(&dir, with(|s| s.keep_replaced)) {
        eprintln!("history: {e}");
    }
}
pub fn file() -> PathBuf {
    if let Some(p) = std::env::var_os("BIFOLD_SETTINGS") {
        return p.into();
    }
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_path_buf()));
    match beside {
        Some(d) if d.join("portable.txt").exists() => d.join("settings.json"),
        _ => PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Bifold").join("settings.json"),
    }
}
pub fn load() {
    // A damaged value falls back to the standard; the store keeps the old file.
    NOW.set(serde_json::from_value(store::load(&file())).unwrap_or_default());
    NOW.with_borrow_mut(|s| {
        // The button for undoing came later than some people's toolbar.
        if s.revision < 1 && !s.toolbar.iter().any(|b| b == "undo") && let Some(i) = s.toolbar.iter().position(|b| b == "operations") {
            s.toolbar.insert(i, "undo".into());
        }
        // And the one for the preview pane
        if s.revision < 2 && !s.toolbar.iter().any(|b| b == "togglePreview") && let Some(i) = s.toolbar.iter().position(|b| b == "toggleHidden") {
            s.toolbar.insert(i, "togglePreview".into());
        }
        // And the one for servers
        if s.revision < 3 && !s.toolbar.iter().any(|b| b == "connect") && let Some(i) = s.toolbar.iter().position(|b| b == "home") {
            s.toolbar.insert(i + 1, "connect".into());
        }
        s.revision = 3;
    });
    let own = std::env::var("BIFOLD_LANGUAGE").unwrap_or_else(|_| with(|s| s.language.clone()));
    if own.is_empty() { i18n::choose(system_languages()) } else { i18n::choose([own]) }
}
pub fn get() -> Settings {
    NOW.with_borrow(Clone::clone)
}
pub fn with<T>(f: impl FnOnce(&Settings) -> T) -> T {
    NOW.with_borrow(f)
}
/// Change something that is saved a little later, with everything else.
pub fn change(f: impl FnOnce(&mut Settings)) {
    NOW.with_borrow_mut(f);
}
pub fn update(f: impl FnOnce(&mut Settings)) {
    NOW.with_borrow_mut(f);
    let v = serde_json::to_value(get()).unwrap_or_default();
    let p = file();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = store::save(&p, &v);
}
fn system_languages() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut n, mut b) = (0, [0u16; 512]);
    let mut size = b.len() as u32;
    // Names one after another, each with a zero behind it
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, b.as_mut_ptr(), &mut size) } == 0 {
        return vec![];
    }
    b.split(|c| *c == 0).take(n as usize).map(String::from_utf16_lossy).collect()
}
