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
    case newTab, closeTab, nextTab, previousTab, switchPanel, swapPanels, samePath, openInOther
    case back, forward, up, home, goTo, places, addFavourite, refresh
    case mark, markAll, unmarkAll, invert, selectGroup, unselectGroup, filter, folderSizes
    case toggleHidden, toggleToolbar, find, compareFolders, compareFiles, duplicates, operations, shortcuts

    var title: String {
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
        case .addFavourite: "Add to Favourites"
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
        case .toggleToolbar: "Show Toolbar"
        case .find: "Find Files…"
        case .compareFolders: "Compare and Synchronise Folders…"
        case .compareFiles: "Compare Files by Content"
        case .duplicates: "Find Duplicates…"
        case .operations: "Operation History"
        case .shortcuts: "Keyboard Shortcuts"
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
        case .places: ["cmd+d", "alt+f1"]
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
        case .find: ["cmd+f", "alt+f7"]
        case .compareFolders: ["cmd+shift+s"]
        case .shortcuts: ["cmd+/", "f1"]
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
        case .samePath: "equal.square"
        case .openInOther: "arrow.right.square"
        case .goTo: "arrow.turn.down.right"
        case .places: "externaldrive"
        case .addFavourite: "star"
        case .markAll: "checkmark.circle"
        case .unmarkAll: "circle.dashed"
        case .invert: "circle.lefthalf.filled"
        case .selectGroup: "checklist"
        case .filter: "line.3.horizontal.decrease"
        case .folderSizes: "chart.bar"
        case .compareFiles: "doc.on.doc.fill"
        case .duplicates: "square.on.square"
        default: nil
        }
    }

    static let menus: [(String, [Command?])] = [
        ("File", [.newTab, .newFile, .makeDir, .makeLink, nil, .openItem, .openWith, .view, .edit, .quickLook, .openAsArchive, nil, .copy, .move, .rename, .multiRename,
                  nil, .trash, .deletePermanently, nil, .properties, .reveal, .copyPath, .terminal, nil, .closeTab]),
        ("Select", [.mark, .markAll, .unmarkAll, .invert, nil, .selectGroup, .unselectGroup, nil, .filter, .folderSizes]),
        ("Go", [.back, .forward, .up, .home, .goTo, nil, .places, .addFavourite, nil, .switchPanel, .swapPanels, .samePath, .openInOther, nil, .nextTab, .previousTab]),
        ("View", [.toggleToolbar, .toggleHidden, .refresh, nil, .operations]),
        ("Tools", [.find, .duplicates, nil, .compareFolders, .compareFiles, nil, .pack, .unpack, .testArchive, nil, .checksums, .verifyChecksums, nil, .split, .join]),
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
