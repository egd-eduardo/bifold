//! Everything a person can do, with its name, explanation and keys.

use gtk::gdk;
use gtk::glib::translate::IntoGlib;
use bifold_core::i18n::tr;
use std::collections::HashMap;

macro_rules! commands {
    ($($id:ident $name:literal $title:literal $tip:literal $keys:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Command { $($id),* }
        pub const ALL: &[Command] = &[$(Command::$id),*];
        impl Command {
            /// Names, also for icons and settings, are the same on every system.
            pub fn name(self) -> &'static str { match self { $(Command::$id => $name),* } }
            pub fn title(self) -> &'static str { tr(match self { $(Command::$id => $title),* }) }
            pub fn explanation(self) -> &'static str { tr(match self { $(Command::$id => $tip),* }) }
            fn standard_keys(self) -> &'static str { match self { $(Command::$id => $keys),* } }
        }
    };
}
commands! {
    View "view" "View" "Look at the file without changing it" "f3";
    Edit "edit" "Edit" "Open the file in a text editor" "f4";
    Copy "copy" "Copy…" "Copy the selected items to the other panel" "f5";
    Move "move" "Move…" "Move the selected items to the other panel" "f6";
    MakeDir "makeDir" "New Folder…" "Create a folder here" "f7";
    Trash "trash" "Move to Trash" "Move the selected items to the Trash" "f8 delete";
    DeletePermanently "deletePermanently" "Delete Permanently…" "Delete without using the Trash" "shift+delete shift+f8";
    NewFile "newFile" "New File…" "Create an empty text file here" "shift+f4";
    Rename "rename" "Rename…" "Change the name of the item under the cursor" "f2 shift+f6";
    MultiRename "multiRename" "Rename Many…" "Rename many items at once by a pattern" "ctrl+m";
    Properties "properties" "Properties" "Show size, dates and permissions" "alt+return";
    Reveal "reveal" "Show in File Manager" "Show the item in the file manager of your desktop" "ctrl+shift+e";
    Terminal "terminal" "Open Terminal Here" "Open a terminal in this folder" "ctrl+shift+t";
    CopyPath "copyPath" "Copy Path" "Copy the full path of the item as text" "ctrl+shift+c";
    ClipCopy "clipCopy" "Copy to Clipboard" "Put the selected files on the clipboard, for another folder or program" "ctrl+c";
    ClipPaste "clipPaste" "Paste Files" "Copy the files on the clipboard into this folder" "ctrl+v";
    Pack "pack" "Create Archive…" "Pack the selected items into a ZIP, 7z or TAR archive" "alt+f5";
    Unpack "unpack" "Extract to Other Panel…" "Unpack the selected archives into the other panel" "alt+f9";
    TestArchive "testArchive" "Test Archive" "Check that an archive is not damaged" "alt+shift+f9";
    Checksums "checksums" "Checksums…" "Calculate fingerprints that prove a file is unchanged" "";
    VerifyChecksums "verifyChecksums" "Verify Checksum File" "Compare files with a saved checksum list" "";
    Split "split" "Split File…" "Cut a large file into smaller parts" "";
    Join "join" "Join Parts" "Put a split file back together" "";
    NewTab "newTab" "New Tab" "Open this folder in another tab" "ctrl+t";
    CloseTab "closeTab" "Close Tab" "Close this tab" "ctrl+w";
    NextTab "nextTab" "Next Tab" "Go to the next tab" "ctrl+tab";
    PreviousTab "previousTab" "Previous Tab" "Go to the previous tab" "ctrl+shift+tab";
    LockTab "lockTab" "Lock Tab" "Keep this tab on its folder; other folders open in a new tab" "ctrl+shift+l";
    SwitchPanel "switchPanel" "Other Panel" "Go to the other panel" "tab";
    SwapPanels "swapPanels" "Swap Panels" "Exchange the left and right panels" "ctrl+u";
    SamePath "samePath" "Same Folder in Other Panel" "Open this panel's folder in the other panel too" "ctrl+shift+s";
    OpenInOther "openInOther" "Open in Other Panel" "Open the folder under the cursor in the other panel" "ctrl+return";
    OpenItem "openItem" "Open" "Open the item under the cursor" "return";
    Back "back" "Back" "Go back to the folder shown before" "alt+left";
    Forward "forward" "Forward" "Return to the folder you went back from" "alt+right";
    Up "up" "Enclosing Folder" "Go to the folder that contains this one" "backspace alt+up";
    Home "home" "Home" "Go to your user folder" "alt+home";
    GoTo "goTo" "Go to Folder…" "Type the path of a folder" "ctrl+l";
    Places "places" "Drives and Places" "Drives, common folders and favourites" "ctrl+d alt+f1";
    Connect "connect" "Connect to Server…" "Use a server or cloud storage like a folder" "ctrl+shift+k";
    Disconnect "disconnect" "Remove Server…" "Forget a server. Nothing on it changes" "";
    AddFavourite "addFavourite" "Add to Favourites" "Remember this folder, or forget it again" "ctrl+shift+d";
    Workspaces "workspaces" "Workspaces" "Open or save both panels with all their tabs" "ctrl+shift+o";
    Refresh "refresh" "Refresh" "Read both panels again" "ctrl+r ctrl+f5";
    MarkAll "markAll" "Select All" "Select everything in this panel" "ctrl+a";
    UnmarkAll "unmarkAll" "Select Nothing" "Select nothing" "ctrl+shift+a";
    Invert "invert" "Invert Selection" "Select what is not selected, and the other way round" "multiply";
    SelectGroup "selectGroup" "Select Group…" "Select by name pattern" "add";
    DeselectGroup "deselectGroup" "Deselect Group…" "Deselect by name pattern" "subtract";
    Mark "mark" "Select Item" "Select the item under the cursor and go to the next" "insert space";
    Filter "filter" "Filter…" "Show only items that match a text" "ctrl+s";
    FolderSizes "folderSizes" "Folder Sizes" "Add up what the selected folders contain" "ctrl+shift+return";
    ToggleHidden "toggleHidden" "Show Hidden Files" "Show or hide files that are normally invisible" "ctrl+h";
    ToggleToolbar "toggleToolbar" "Show Toolbar" "Show or hide the buttons at the top" "";
    ToggleCentre "toggleCentre" "Show Centre Buttons" "Show or hide the buttons between the panels" "";
    TogglePreview "togglePreview" "Preview Pane" "Show the file under the cursor beside the panels" "f11";
    Find "find" "Find Files…" "Search by name, content, size or date" "ctrl+f alt+f7";
    CompareFolders "compareFolders" "Compare and Synchronise…" "Show the differences between the two panels and make them the same" "ctrl+shift+y";
    CompareFiles "compareFiles" "Compare Files" "Check whether two files are the same" "";
    Duplicates "duplicates" "Find Duplicates" "Find files with the same content" "";
    Usage "usage" "Show What Takes Up Space" "See which folders and files fill the disk" "";
    Operations "operations" "Operation History" "Show what was copied, moved and deleted" "ctrl+shift+h";
    Undo "undo" "Undo" "Take back the last copy, move, rename or deletion, also after a restart" "ctrl+z";
    Redo "redo" "Redo" "Do again what was undone" "ctrl+y ctrl+shift+z";
    Palette "palette" "Command Palette…" "Find any command by typing a few letters of its name" "ctrl+shift+p";
    Inspect "inspect" "Check Names and Types" "Find misleading names, and content that is not what the name says" "";
    Admin "admin" "Administrator Access…" "Open folders and repeat steps that need an administrator, until you end it" "";
    Addons "addons" "Add-ons…" "Add your own commands, which run a program on the selected files" "";
    Fonts "fonts" "Fonts and Colours…" "Choose the font, size and colours of the lists" "";
    Settings "settings" "Settings…" "Change how Bifold works" "f9 ctrl+comma";
    Help "help" "Bifold Help" "How to do everything, step by step" "f1";
    Shortcuts "shortcuts" "Keyboard Shortcuts" "List all keys" "shift+f1";
    Update "update" "Check for Updates…" "Look for a newer version of Bifold" "";
    Website "website" "Bifold on GitHub" "Open the project's page" "";
    About "about" "About Bifold" "Version and licences" "";
    Quit "quit" "Exit" "Close Bifold" "ctrl+q alt+f4";
}
use Command::*;

pub const MENUS: &[(&str, &[Option<Command>])] = &[
    ("_File", &[Some(OpenItem), Some(View), Some(Edit), None, Some(Copy), Some(Move), Some(Rename), Some(MultiRename), None, Some(MakeDir), Some(NewFile), None, Some(Trash), Some(DeletePermanently), None, Some(Undo), Some(Redo), Some(Operations), None, Some(ClipCopy), Some(ClipPaste), Some(CopyPath), None, Some(Properties), Some(Reveal), Some(Terminal), None, Some(Quit)]),
    ("_Select", &[Some(Mark), Some(MarkAll), Some(UnmarkAll), Some(Invert), None, Some(SelectGroup), Some(DeselectGroup), None, Some(Filter), Some(FolderSizes)]),
    ("_Go", &[Some(Back), Some(Forward), Some(Up), Some(Home), None, Some(GoTo), Some(Places), Some(AddFavourite), Some(Workspaces), None, Some(Connect), Some(Disconnect), None, Some(SwitchPanel), Some(OpenInOther), Some(SamePath), Some(SwapPanels)]),
    ("Ta_b", &[Some(NewTab), Some(CloseTab), Some(LockTab), None, Some(NextTab), Some(PreviousTab)]),
    ("_Tools", &[Some(Palette), None, Some(Find), Some(Duplicates), Some(Usage), None, Some(CompareFolders), Some(CompareFiles), None, Some(Pack), Some(Unpack), Some(TestArchive), None, Some(Checksums), Some(VerifyChecksums), Some(Inspect), None, Some(Split), Some(Join), None, Some(Admin), Some(Addons)]),
    ("_View", &[Some(ToggleToolbar), Some(ToggleCentre), Some(TogglePreview), Some(ToggleHidden), None, Some(Refresh), None, Some(Fonts), Some(Settings)]),
    ("_Help", &[Some(Help), Some(Shortcuts), None, Some(Update), Some(Website), None, Some(About)]),
];
pub const TOOLBAR: &[&str] = &[
    "refresh", "|", "back", "forward", "up", "home", "connect", "|", "view", "edit", "copy", "move", "makeDir", "newFile", "trash", "|", "pack", "unpack", "|", "find", "multiRename",
    "compareFolders", "compareFiles", "|", "swapPanels", "samePath", "|", "togglePreview", "toggleHidden", "folderSizes", "usage", "|", "properties", "terminal", "|", "undo", "operations", "settings",
];
pub const CENTRE: &[&str] = &["markAll", "unmarkAll", "invert", "selectGroup", "|", "copy", "move", "|", "openInOther", "samePath", "swapPanels", "|", "compareFolders"];

/// A key with Ctrl, Shift and Alt. Letters are small, whatever Shift does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub key: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}
const NAMES: &[(&str, gdk::Key, &str)] = &[
    ("return", gdk::Key::Return, "Enter"), ("tab", gdk::Key::Tab, "Tab"), ("space", gdk::Key::space, "Space"), ("backspace", gdk::Key::BackSpace, "Backspace"), ("delete", gdk::Key::Delete, "Del"), ("insert", gdk::Key::Insert, "Ins"),
    ("left", gdk::Key::Left, "Left"), ("right", gdk::Key::Right, "Right"), ("up", gdk::Key::Up, "Up"), ("down", gdk::Key::Down, "Down"), ("home", gdk::Key::Home, "Home"), ("end", gdk::Key::End, "End"),
    ("add", gdk::Key::KP_Add, "Num +"), ("subtract", gdk::Key::KP_Subtract, "Num -"), ("multiply", gdk::Key::KP_Multiply, "Num *"), ("comma", gdk::Key::comma, ","),
];
impl Key {
    pub fn parse(s: &str) -> Option<Key> {
        let mut k = Key { key: 0, ctrl: false, shift: false, alt: false };
        for p in s.split('+') {
            match p {
                "ctrl" => k.ctrl = true,
                "shift" => k.shift = true,
                "alt" => k.alt = true,
                _ => {
                    k.key = NAMES.iter().find(|n| n.0 == p).map(|n| n.1.into_glib()).or_else(|| match p.as_bytes() {
                        [c] if c.is_ascii_alphanumeric() => Some(c.to_ascii_lowercase() as u32),
                        [b'f', n @ ..] => std::str::from_utf8(n).ok()?.parse::<u32>().ok().filter(|n| (1..=24).contains(n)).map(|n| gdk::Key::F1.into_glib() + n - 1),
                        _ => None,
                    })?;
                }
            }
        }
        (k.key != 0).then_some(k)
    }
    pub fn display(self) -> String {
        let f1 = gdk::Key::F1.into_glib();
        let name = match NAMES.iter().find(|n| n.1.into_glib() == self.key) {
            Some(n) => n.2.to_string(),
            None if (f1..f1 + 24).contains(&self.key) => format!("F{}", self.key - f1 + 1),
            None => char::from_u32(self.key).unwrap_or('?').to_uppercase().to_string(),
        };
        format!("{}{}{}{name}", if self.ctrl { "Ctrl+" } else { "" }, if self.alt { "Alt+" } else { "" }, if self.shift { "Shift+" } else { "" })
    }
    pub fn is_function(self) -> bool {
        let f1 = gdk::Key::F1.into_glib();
        (f1..f1 + 24).contains(&self.key)
    }
    /// The same key for menus, which draw it themselves.
    pub fn accelerator(self) -> String {
        // SAFETY of the value: it came from a key's own number.
        let name = unsafe { gtk::glib::translate::from_glib::<u32, gdk::Key>(self.key) }.name().map(|n| n.to_string()).unwrap_or_default();
        format!("{}{}{}{name}", if self.ctrl { "<Control>" } else { "" }, if self.shift { "<Shift>" } else { "" }, if self.alt { "<Alt>" } else { "" })
    }
    /// A pressed key together with the modifiers that are down.
    pub fn pressed(key: gdk::Key, state: gdk::ModifierType) -> Key {
        let key = match key {
            gdk::Key::ISO_Left_Tab => gdk::Key::Tab,
            gdk::Key::KP_Enter => gdk::Key::Return,
            gdk::Key::KP_Delete => gdk::Key::Delete,
            gdk::Key::KP_Insert => gdk::Key::Insert,
            k => k.to_lower(),
        };
        let on = |m| state.contains(m);
        Key { key: key.into_glib(), ctrl: on(gdk::ModifierType::CONTROL_MASK), shift: on(gdk::ModifierType::SHIFT_MASK), alt: on(gdk::ModifierType::ALT_MASK) }
    }
}
impl Command {
    pub fn named(s: &str) -> Option<Command> {
        ALL.iter().copied().find(|c| c.name() == s)
    }
    /// The person's own keys, else the standard ones.
    pub fn keys(self, own: &HashMap<String, Vec<String>>) -> Vec<Key> {
        match own.get(self.name()) {
            Some(v) => v.iter().filter_map(|s| Key::parse(s)).collect(),
            None => self.standard_keys().split(' ').filter_map(Key::parse).collect(),
        }
    }
}
