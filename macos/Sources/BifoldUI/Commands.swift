import AppKit
import Carbon.HIToolbox

struct Shortcut: Hashable {
    var key: String
    var mods: NSEvent.ModifierFlags.RawValue
    static let modMask: NSEvent.ModifierFlags = [.command, .option, .control, .shift]

    private static let names: [Int: String] = [
        kVK_Return: "return", kVK_ANSI_KeypadEnter: "return", kVK_Tab: "tab", kVK_Space: "space", kVK_Delete: "backspace",
        kVK_ForwardDelete: "delete", kVK_Escape: "escape", kVK_LeftArrow: "left", kVK_RightArrow: "right", kVK_UpArrow: "up",
        kVK_DownArrow: "down", kVK_Home: "home", kVK_End: "end", kVK_PageUp: "pageup", kVK_PageDown: "pagedown", kVK_Help: "insert",
        kVK_ANSI_KeypadPlus: "num+", kVK_ANSI_KeypadMinus: "num-", kVK_ANSI_KeypadMultiply: "num*",
        kVK_F1: "f1", kVK_F2: "f2", kVK_F3: "f3", kVK_F4: "f4", kVK_F5: "f5", kVK_F6: "f6", kVK_F7: "f7", kVK_F8: "f8", kVK_F9: "f9",
        kVK_F10: "f10", kVK_F11: "f11", kVK_F12: "f12",
    ]
    private static let glyphs = [
        "return": "↩", "tab": "⇥", "space": "Space", "backspace": "⌫", "delete": "⌦", "escape": "⎋", "left": "←", "right": "→", "up": "↑",
        "down": "↓", "home": "↖", "end": "↘", "pageup": "⇞", "pagedown": "⇟", "insert": "Insert", "num+": "Num +", "num-": "Num −", "num*": "Num ×",
    ]
    private static let menuKeys: [String: Int] = [
        "return": 13, "tab": 9, "backspace": 8, "delete": NSDeleteFunctionKey, "left": NSLeftArrowFunctionKey, "right": NSRightArrowFunctionKey,
        "up": NSUpArrowFunctionKey, "down": NSDownArrowFunctionKey, "pageup": NSPageUpFunctionKey, "pagedown": NSPageDownFunctionKey, "space": 32,
    ]
    var flags: NSEvent.ModifierFlags { .init(rawValue: mods) }

    init(event e: NSEvent) {
        key = Self.names[Int(e.keyCode)] ?? (e.characters(byApplyingModifiers: []) ?? "").lowercased()
        mods = e.modifierFlags.intersection(Self.modMask).rawValue
    }
    /// `cmd+shift+f5`
    init?(_ s: String) {
        var m: NSEvent.ModifierFlags = []
        var rest = Substring(s)
        for (n, f) in [("cmd+", NSEvent.ModifierFlags.command), ("ctrl+", .control), ("alt+", .option), ("shift+", .shift)] where rest.hasPrefix(n) {
            m.insert(f)
            rest = rest.dropFirst(n.count)
        }
        guard !rest.isEmpty else { return nil }
        (key, mods) = (String(rest), m.rawValue)
    }
    var text: String {
        (flags.contains(.command) ? "cmd+" : "") + (flags.contains(.control) ? "ctrl+" : "") + (flags.contains(.option) ? "alt+" : "")
            + (flags.contains(.shift) ? "shift+" : "") + key
    }
    var display: String {
        (flags.contains(.control) ? "⌃" : "") + (flags.contains(.option) ? "⌥" : "") + (flags.contains(.shift) ? "⇧" : "")
            + (flags.contains(.command) ? "⌘" : "") + (Self.glyphs[key] ?? key.uppercased())
    }
    /// Without ⌘, ⌃ or ⌥, and no function key: typing it means something else.
    var isPlain: Bool { flags.isDisjoint(with: [.command, .control, .option]) && !isFunctionKey }
    private var isFunctionKey: Bool { key.count > 1 && key.first == "f" && Int(key.dropFirst()) != nil }
    /// Bare keys such as Space stay out of menus, or text fields would lose them.
    var menuEquivalent: String? {
        if isFunctionKey { return Int(key.dropFirst()).flatMap { UnicodeScalar(NSF1FunctionKey + $0 - 1) }.map(String.init) }
        guard !flags.isDisjoint(with: [.command, .control, .option]) else { return nil }
        if key.count == 1 { return key }
        return Self.menuKeys[key].flatMap { UnicodeScalar($0) }.map(String.init)
    }
}

/// Everything a user can invoke, from a key, menu, toolbar or button.
enum Command: String, CaseIterable {
    case view, edit, copy, move, makeDir, trash, settings, quit
    case newFile, rename, deletePermanently, multiRename, properties, openItem, openWith, quickLook, reveal, terminal, copyPath, makeLink
    case pack, unpack, testArchive, openAsArchive, checksums, verifyChecksums, split, join
    case newTab, closeTab, lockTab, nextTab, previousTab, switchPanel, swapPanels, samePath, openInOther
    case back, forward, up, home, goTo, places, connect, addFavourite, workspaces, refresh
    case palette, admin, inspect, addons, fonts
    case mark, markAll, unmarkAll, invert, selectGroup, unselectGroup, filter, folderSizes
    case toggleHidden, toggleToolbar, toggleCentre, togglePreview, find, compareFolders, compareFiles, duplicates, usage, operations, help, shortcuts, update, undo, redo

    var title: String { tr(english) }
    private var english: String {
        switch self {
        case .view: "View"
        case .edit: "Edit"
        case .copy: "Copy…"
        case .move: "Move…"
        case .makeDir: "New Folder…"
        case .trash: "Move to Trash"
        case .settings: "Settings…"
        case .quit: "Quit Bifold"
        case .newFile: "New File…"
        case .rename: "Rename"
        case .deletePermanently: "Delete Permanently…"
        case .multiRename: "Rename Several Items…"
        case .properties: "Get Info"
        case .openItem: "Open"
        case .openWith: "Open With…"
        case .quickLook: "Quick Look"
        case .reveal: "Show in Finder"
        case .terminal: "Open Terminal Here"
        case .copyPath: "Copy Path"
        case .makeLink: "Make Symbolic Link…"
        case .pack: "Create Archive…"
        case .unpack: "Extract Archive…"
        case .testArchive: "Test Archive"
        case .openAsArchive: "Open as Folder or Archive"
        case .checksums: "Calculate Checksums…"
        case .verifyChecksums: "Verify Checksums"
        case .split: "Split File…"
        case .join: "Join Files"
        case .newTab: "New Tab"
        case .closeTab: "Close Tab"
        case .lockTab: "Lock Tab"
        case .nextTab: "Next Tab"
        case .previousTab: "Previous Tab"
        case .switchPanel: "Switch Panel"
        case .swapPanels: "Swap Panels"
        case .samePath: "Show Same Folder in Other Panel"
        case .openInOther: "Open in Other Panel"
        case .back: "Back"
        case .forward: "Forward"
        case .up: "Enclosing Folder"
        case .home: "Home"
        case .goTo: "Go to Folder…"
        case .places: "Volumes and Favourites"
        case .connect: "Connect to Server…"
        case .addFavourite: "Add to Favourites"
        case .workspaces: "Workspaces"
        case .palette: "Command Palette…"
        case .inspect: "Check Names and Types"
        case .addons: "Add-ons…"
        case .admin: "Administrator Access…"
        case .fonts: "Fonts and Colours…"
        case .refresh: "Refresh"
        case .mark: "Select or Deselect Item"
        case .markAll: "Select All"
        case .unmarkAll: "Deselect All"
        case .invert: "Invert Selection"
        case .selectGroup: "Select Group…"
        case .unselectGroup: "Deselect Group…"
        case .filter: "Filter"
        case .folderSizes: "Calculate Folder Sizes"
        case .toggleHidden: "Show Hidden Files"
        case .togglePreview: "Preview Pane"
        case .toggleToolbar: "Show Toolbar"
        case .toggleCentre: "Show Centre Buttons"
        case .find: "Find Files…"
        case .compareFolders: "Compare and Synchronise Folders…"
        case .compareFiles: "Compare Files by Content"
        case .duplicates: "Find Duplicates…"
        case .usage: "Show What Takes Up Space"
        case .operations: "Operation History"
        case .help: "Bifold Help"
        case .shortcuts: "Keyboard Shortcuts"
        case .update: "Check for Updates…"
        case .undo: "Undo"
        case .redo: "Redo"
        }
    }
    /// ⌘3 to ⌘8 mirror F3 to F8 for keyboards whose top row controls media.
    var defaults: [String] {
        switch self {
        case .view: ["f3", "cmd+3"]
        case .edit: ["f4", "cmd+4"]
        case .copy: ["f5", "cmd+5"]
        case .move: ["f6", "cmd+6"]
        case .makeDir: ["f7", "cmd+7", "cmd+shift+n"]
        case .trash: ["f8", "cmd+8", "cmd+backspace", "delete"]
        case .settings: ["f9", "cmd+,"]
        case .quit: ["f10", "cmd+q"]
        case .newFile: ["shift+f4", "cmd+n"]
        case .rename: ["shift+f6", "f2"]
        case .deletePermanently: ["shift+f8", "cmd+shift+backspace", "shift+delete"]
        case .multiRename: ["ctrl+m"]
        case .properties: ["cmd+i", "alt+return"]
        case .openItem: ["return", "cmd+down"]
        case .openWith: ["cmd+shift+o"]
        case .quickLook: ["cmd+y", "shift+space"]
        case .reveal: ["cmd+shift+r"]
        case .terminal: ["cmd+shift+t"]
        case .copyPath: ["cmd+alt+c"]
        case .pack: ["alt+f5", "cmd+alt+5"]
        case .unpack: ["alt+f9", "cmd+alt+9"]
        case .openAsArchive: ["ctrl+pagedown", "cmd+alt+down"]
        case .newTab: ["cmd+t"]
        case .closeTab: ["cmd+w"]
        case .lockTab: ["cmd+alt+l"]
        case .nextTab: ["ctrl+tab"]
        case .previousTab: ["ctrl+shift+tab"]
        case .switchPanel: ["tab"]
        case .swapPanels: ["ctrl+u"]
        case .samePath: ["cmd+="]
        case .openInOther: ["ctrl+right", "cmd+return"]
        case .back: ["cmd+[", "alt+left"]
        case .forward: ["cmd+]", "alt+right"]
        case .up: ["cmd+up", "backspace", "ctrl+pageup"]
        case .home: ["cmd+shift+h"]
        case .goTo: ["cmd+l", "cmd+shift+g"]
        case .workspaces: ["cmd+alt+o"]
        case .palette: ["cmd+shift+p"]
        case .places: ["cmd+d", "alt+f1"]
        case .connect: ["cmd+k", "ctrl+f"]
        case .refresh: ["cmd+r", "ctrl+r"]
        case .mark: ["space", "insert"]
        case .markAll: ["cmd+a", "ctrl+a"]
        case .unmarkAll: ["cmd+shift+a"]
        case .invert: ["num*", "cmd+alt+i"]
        case .selectGroup: ["num+", "cmd+alt+="]
        case .unselectGroup: ["num-", "cmd+alt+-"]
        case .filter: ["cmd+alt+f", "ctrl+s"]
        case .folderSizes: ["ctrl+l"]
        case .toggleHidden: ["cmd+shift+.", "ctrl+h"]
        case .toggleToolbar: ["cmd+alt+t"]
        case .togglePreview: ["cmd+alt+p", "ctrl+q"]
        case .find: ["cmd+f", "alt+f7"]
        case .compareFolders: ["cmd+shift+s"]
        case .help: ["f1"]
        case .shortcuts: ["cmd+/"]
        case .undo: ["cmd+z", "ctrl+z"]
        case .redo: ["cmd+shift+z"]
        case .operations: ["cmd+alt+z"]
        default: []
        }
    }
    @MainActor var shortcuts: [Shortcut] { (Store.shared.value.shortcuts[rawValue] ?? defaults).compactMap(Shortcut.init) }

    var symbol: String? {
        switch self {
        case .back: "chevron.left"
        case .forward: "chevron.right"
        case .up: "arrow.up"
        case .home: "house"
        case .refresh: "arrow.clockwise"
        case .find: "magnifyingglass"
        case .makeDir: "folder.badge.plus"
        case .newFile: "doc.badge.plus"
        case .toggleHidden: "eye"
        case .togglePreview: "sidebar.right"
        case .compareFolders: "arrow.left.arrow.right"
        case .swapPanels: "rectangle.2.swap"
        case .pack: "archivebox"
        case .unpack: "shippingbox"
        case .terminal: "terminal"
        case .quickLook: "eye.square"
        case .properties: "info.circle"
        case .multiRename: "character.cursor.ibeam"
        case .trash: "trash"
        case .operations: "clock.arrow.circlepath"
        case .undo: "arrow.uturn.backward"
        case .redo: "arrow.uturn.forward"
        case .copy: "doc.on.doc"
        case .move: "arrow.right.doc.on.clipboard"
        case .view: "doc.text.magnifyingglass"
        case .edit: "pencil"
        case .settings: "gearshape"
        case .rename: "pencil.line"
        case .deletePermanently: "trash.slash"
        case .reveal: "arrow.up.forward.app"
        case .copyPath: "link"
        case .testArchive: "checkmark.seal"
        case .checksums: "number"
        case .verifyChecksums: "checkmark.shield"
        case .split: "scissors"
        case .join: "arrow.triangle.merge"
        case .newTab: "plus.rectangle.on.rectangle"
        case .lockTab: "lock"
        case .samePath: "equal.square"
        case .openInOther: "arrow.right.square"
        case .goTo: "arrow.turn.down.right"
        case .places: "externaldrive"
        case .connect: "network"
        case .addFavourite: "star"
        case .workspaces: "rectangle.stack"
        case .palette: "command"
        case .inspect: "eyeglasses"
        case .addons: "puzzlepiece.extension"
        case .fonts: "textformat"
        case .admin: "lock.shield"
        case .markAll: "checkmark.circle"
        case .unmarkAll: "circle.dashed"
        case .invert: "circle.lefthalf.filled"
        case .selectGroup: "checklist"
        case .filter: "line.3.horizontal.decrease"
        case .folderSizes: "chart.bar"
        case .compareFiles: "doc.on.doc.fill"
        case .duplicates: "square.on.square"
        case .usage: "chart.bar"
        default: nil
        }
    }

    /// For someone who does not know the icon: its name, key and what it does.
    @MainActor var tip: String {
        let name = title.replacingOccurrences(of: "…", with: "") + (shortcuts.first.map { "  \($0.display)" } ?? "")
        return explanation.map { "\(name)\n\(tr($0))" } ?? name
    }
    private var explanation: String? {
        switch self {
        case .back: "Go back to the folder shown before"
        case .forward: "Return to the folder you went back from"
        case .up: "Go to the folder that contains this one"
        case .home: "Go to your home folder"
        case .refresh: "Read both panels again"
        case .find: "Search by name, content, size or date"
        case .makeDir: "Create a folder here"
        case .newFile: "Create an empty text file here"
        case .toggleHidden: "Show or hide files that are normally invisible"
        case .togglePreview: "Show the file under the cursor beside the panels"
        case .compareFolders: "Show the differences between the two panels and make them the same"
        case .swapPanels: "Exchange the left and right panels"
        case .pack: "Pack the selected items into a ZIP, 7z or TAR archive"
        case .unpack: "Unpack the selected archives into the other panel"
        case .terminal: "Open a Terminal window in this folder"
        case .quickLook: "Preview the selected file without opening it"
        case .properties: "Show size, dates and permissions"
        case .multiRename: "Rename many items at once by a pattern"
        case .trash: "Move the selected items to the Trash"
        case .operations: "Show what was copied, moved and deleted"
        case .undo: "Take back the last copy, move, rename or deletion, also after a restart"
        case .redo: "Do again what was undone"
        case .copy: "Copy the selected items to the other panel"
        case .move: "Move the selected items to the other panel"
        case .view: "Look at the file without changing it"
        case .edit: "Open the file in a text editor"
        case .settings: "Change how Bifold looks and works"
        case .rename: "Change the name of the item under the cursor"
        case .deletePermanently: "Delete without using the Trash"
        case .reveal: "Show the item in a Finder window"
        case .copyPath: "Copy the full path of the item as text"
        case .testArchive: "Check that an archive is not damaged"
        case .checksums: "Calculate fingerprints that prove a file is unchanged"
        case .verifyChecksums: "Compare files with a saved checksum list"
        case .split: "Cut a large file into smaller parts"
        case .join: "Put a split file back together"
        case .newTab: "Open this folder in another tab"
        case .lockTab: "Keep this tab on its folder; other folders open in a new tab"
        case .samePath: "Open this panel's folder in the other panel too"
        case .openInOther: "Open the folder under the cursor in the other panel"
        case .goTo: "Type the path of a folder"
        case .places: "Volumes, common folders and favourites"
        case .connect: "Open files on SFTP, S3, Google Drive, OneDrive, Dropbox and more"
        case .addFavourite: "Remember this folder, or forget it again"
        case .workspaces: "Open or save both panels with all their tabs"
        case .palette: "Find any command by typing a few letters of its name"
        case .inspect: "Find misleading names, and content that is not what the name says"
        case .fonts: "Choose the font, size and colours of the lists"
        case .addons: "Add your own commands, which run a program on the selected files"
        case .admin: "Open folders and repeat steps that need an administrator, until you end it"
        case .markAll: "Select everything in this panel"
        case .unmarkAll: "Select nothing"
        case .invert: "Select what is not selected, and the other way round"
        case .selectGroup: "Select by name pattern, size or date"
        case .filter: "Show only items that match a text"
        case .folderSizes: "Add up what the selected folders contain"
        case .compareFiles: "Check whether two files are the same"
        case .duplicates: "Find files with the same content"
        case .usage: "See which folders and files fill the disk"
        default: nil
        }
    }

    static let menus: [(String, [Command?])] = [
        ("File", [.newTab, .newFile, .makeDir, .makeLink, nil, .openItem, .openWith, .view, .edit, .quickLook, .openAsArchive, nil, .copy, .move, .rename, .multiRename,
                  nil, .trash, .deletePermanently, nil, .properties, .reveal, .copyPath, .terminal, nil, .closeTab]),
        ("Select", [.mark, .markAll, .unmarkAll, .invert, nil, .selectGroup, .unselectGroup, nil, .filter, .folderSizes]),
        ("Go", [.back, .forward, .up, .home, .goTo, nil, .places, .connect, .addFavourite, .workspaces, nil, .switchPanel, .swapPanels, .samePath, .openInOther, nil, .nextTab, .previousTab, .lockTab]),
        ("View", [.toggleToolbar, .toggleCentre, .togglePreview, .toggleHidden, .refresh, nil, .fonts]),
        ("Tools", [.palette, nil, .find, .duplicates, .usage, nil, .compareFolders, .compareFiles, nil, .pack, .unpack, .testArchive, nil, .checksums, .verifyChecksums, .inspect, nil, .split, .join, nil, .admin, .addons]),
    ]

    /// Built once per settings change; the first command to claim a key wins.
    @MainActor static func lookup(_ s: Shortcut) -> Command? {
        if cache?.0 != Store.shared.value.shortcuts {
            let pairs = allCases.flatMap { c in c.shortcuts.map { ($0, c) } }
            cache = (Store.shared.value.shortcuts, Dictionary(pairs, uniquingKeysWith: { a, _ in a }))
        }
        return cache?.1[s]
    }
    @MainActor private static var cache: ([String: [String]], [Shortcut: Command])?
}
