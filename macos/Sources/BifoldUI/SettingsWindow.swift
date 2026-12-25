import AppKit

@MainActor
final class SettingsWindow: ToolWindow, NSTableViewDelegate {
    private static var shared: SettingsWindow?
    private let tabs = NSTabView()

    static func show(tab: String = "General") {
        if shared == nil { shared = SettingsWindow() }
        shared?.tabs.selectTabViewItem(withIdentifier: tab)
        shared?.present()
    }
    private init() {
        super.init(tr("Settings"), size: .init(width: 700, height: 520), content: tabs)
        build()
    }
    override func closing() {
        window.makeFirstResponder(nil)
        SettingsWindow.shared = nil
    }
    private func build() {
        let keep = tabs.selectedTabViewItem?.identifier
        tabs.tabViewItems.forEach(tabs.removeTabViewItem)
        for (t, v) in [("General", general()), ("Appearance", appearance()), ("Files", files()), ("Programs", programs()), ("Shortcuts", shortcuts())] {
            let i = NSTabViewItem(identifier: t)
            i.label = tr(t)
            let box = NSView()
            let fills = t == "Programs" || t == "Shortcuts"
            v.translatesAutoresizingMaskIntoConstraints = false
            box.addSubview(v)
            NSLayoutConstraint.activate([
                v.topAnchor.constraint(equalTo: box.topAnchor, constant: 20), v.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: 20),
                fills ? v.trailingAnchor.constraint(equalTo: box.trailingAnchor, constant: -20) : v.trailingAnchor.constraint(lessThanOrEqualTo: box.trailingAnchor, constant: -20),
                fills ? v.bottomAnchor.constraint(equalTo: box.bottomAnchor, constant: -20) : v.bottomAnchor.constraint(lessThanOrEqualTo: box.bottomAnchor, constant: -20),
            ])
            i.view = box
            tabs.addTabViewItem(i)
        }
        if let keep { tabs.selectTabViewItem(withIdentifier: keep) }
    }

    // MARK: Controls bound to a setting

    private func toggle(_ t: String, _ k: WritableKeyPath<Settings, Bool>) -> NSButton {
        let b = Bound(checkbox: t)
        b.state = settings[keyPath: k] ? .on : .off
        b.changed = { on in Store.shared.update { $0[keyPath: k] = on } }
        return b
    }
    private func choice(_ items: [(String, String)], _ k: WritableKeyPath<Settings, String>) -> NSPopUpButton {
        let p = BoundPopup(items, settings[keyPath: k])
        p.changed = { v in Store.shared.update { $0[keyPath: k] = v } }
        return p
    }
    private func number(_ items: [(Int, String)], _ k: WritableKeyPath<Settings, Int>) -> NSPopUpButton {
        let p = BoundPopup(items.map { ("\($0.0)", $0.1) }, "\(settings[keyPath: k])")
        p.changed = { v in Store.shared.update { $0[keyPath: k] = Int(v) ?? $0[keyPath: k] } }
        return p
    }
    private func text(_ k: WritableKeyPath<Settings, String>, _ hint: String) -> NSTextField {
        let f = BoundField(settings[keyPath: k], hint) { v in Store.shared.update { $0[keyPath: k] = v } }
        f.widthAnchor.constraint(greaterThanOrEqualToConstant: 340).isActive = true
        return f
    }

    // MARK: Pages

    private func general() -> NSView {
        let language = BoundPopup([("", tr("Same as this Mac"))] + Language.all, settings.language)
        language.changed = { [weak self] v in
            guard let self, v != settings.language else { return }
            Store.shared.update { $0.language = v }
            Sheet.show(on: window, tr("The language changes when you open Bifold again"), tr("Work that is running can finish first."), buttons: ["OK"]) { _ in }
        }
        let backup = ActionButton(tr("Export…")) { [weak self] in self?.export() }
        let restore = ActionButton(tr("Import…")) { [weak self] in self?.importFile() }
        let reset = ActionButton(tr("Restore Defaults…")) { [weak self] in
            guard let self else { return }
            Sheet.show(on: window, tr("Restore default settings?"), tr("Favourites, shortcuts and programs you added are removed. Export your settings first if you want to keep a copy."), buttons: [tr("Restore"), tr("Cancel")], destructive: true) {
                guard $0 == 0 else { return }
                Store.shared.update { s in (s, s.left, s.right) = (Settings(), s.left, s.right) }
                self.build()
            }
        }
        return form([
            (tr("Left panel starts in:"), text(\.startLeft, tr("Where you left off"))), (tr("Right panel starts in:"), text(\.startRight, tr("Where you left off"))),
            (tr("Space key:"), toggle(tr("Opens Quick Look instead of selecting"), \.spaceOpensQuickLook)), (tr("Return key:"), toggle(tr("Opens archives like folders"), \.openArchives)),
            (tr("Search stops after:"), number([(1000, tr("1,000 results")), (10_000, tr("10,000 results")), (100_000, tr("100,000 results")), (0, tr("No limit"))], \.searchLimit)),
            (tr("Language:"), language), (tr("Settings file:"), stack([backup, restore, reset])),
        ])
    }
    private func appearance() -> NSView {
        let size = BoundPopup((11...18).map { ("\($0)", "\($0) pt") }, "\(Int(settings.fontSize))")
        size.changed = { v in Store.shared.update { $0.fontSize = Double(v) ?? 13 } }
        return form([
            (tr("Theme:"), choice([("system", tr("Match system")), ("light", tr("Light")), ("dark", tr("Dark"))], \.theme)), (tr("Rows:"), choice([("compact", tr("Compact")), ("regular", tr("Regular")), ("comfortable", tr("Comfortable"))], \.density)),
            (tr("Text size:"), size), (tr("Show:"), toggle(tr("Toolbar"), \.showToolbar)), ("", toggle(tr("Function key bar"), \.showFunctionBar)), ("", toggle(tr("Hidden files"), \.showHidden)),
            (tr("Columns:"), label(tr("Right-click a column header to choose columns."), color: .secondaryLabelColor)), (tr("Toolbar:"), label(tr("Right-click the buttons, untick Lock Buttons, then drag them, or add and remove them."), color: .secondaryLabelColor, wrap: true)),
        ])
    }
    private func files() -> NSView {
        form([
            (tr("When an item exists:"), choice([("ask", tr("Ask")), ("replace", tr("Replace")), ("replace_older", tr("Replace if newer")), ("keep_both", tr("Keep both")), ("skip", tr("Skip"))], \.conflict)),
            (tr("Copying:"), toggle(tr("Verify every copy by reading it back"), \.verifyCopies)), (tr("Undoing:"), toggle(tr("Keep replaced files for 30 days, 5 GB at most"), \.keepReplaced)),
            (tr("Deleting:"), toggle(tr("Ask before moving items to the Trash"), \.confirmTrash)),
            ("", label(tr("Permanent deletion always asks."), size: 11, color: .secondaryLabelColor)),
            (tr("New archives:"), choice(PackSheet.formats.map { ($0.0, $0.1) }, \.archiveFormat)), (tr("Compression:"), number([(0, tr("None (store)")), (1, tr("Fastest")), (6, tr("Normal")), (9, tr("Smallest"))], \.archiveLevel)),
        ])
    }
    private func programs() -> NSView {
        let t = TextTable([.init(title: tr("File Types"), width: 170), .init(title: tr("For"), width: 70), .init(title: tr("Program"), width: 230), .init(title: tr("Arguments"), width: 120)])
        t.text = { r, c in
            guard let a = settings.associations[safe: r] else { return "" }
            return [a.extensions, a.forEditing ? tr("Editing") : tr("Viewing"), a.program, a.arguments][c]
        }
        t.rows = settings.associations.count
        t.open = { [weak self] in self?.edit($0) }
        let add = ActionButton(tr("Add…")) { [weak self] in self?.edit(nil) }
        let remove = ActionButton(tr("Remove")) { [weak self] in
            let r = t.table.selectedRowIndexes
            Store.shared.update { s in s.associations = s.associations.enumerated().filter { !r.contains($0.offset) }.map(\.element) }
            self?.build()
        }
        let v = stack([
            form([(tr("Editor (F4):"), text(\.editor, tr("Default text editor")))]),
            label(tr("Files open in Bifold’s viewer (F3) and the editor above unless you choose another program here."), size: 12, color: .secondaryLabelColor, wrap: true), t, stack([add, remove]),
        ], .vertical, spacing: 12)
        t.widthAnchor.constraint(equalTo: v.widthAnchor).isActive = true
        return v
    }
    private func edit(_ i: Int?) {
        let a = i.flatMap { settings.associations[safe: $0] } ?? Association()
        let ext = field(a.extensions, "log txt md"), prog = field(a.program, tr("/Applications/Example.app or /usr/local/bin/tool")), args = field(a.arguments)
        let what = popup([("view", tr("Viewing (F3)")), ("edit", tr("Editing (F4)"))], a.forEditing ? "edit" : "view")
        let f = form([(tr("File types:"), ext), (tr("Use for:"), what), (tr("Program:"), prog), (tr("Arguments:"), args), ("", label(tr("%1 file path · %N file name · %P panel folder"), size: 11, color: .secondaryLabelColor))])
        Sheet.show(on: window, i == nil ? tr("Add Program") : tr("Edit Program"), content: f, buttons: [tr("Save"), tr("Cancel")], width: 520, focus: ext) {
            guard $0 == 0 else { return }
            let n = Association(extensions: ext.stringValue, forEditing: what.value == "edit", program: prog.stringValue, arguments: args.stringValue)
            Store.shared.update { s in if let i { s.associations[i] = n } else { s.associations.append(n) } }
            self.build()
        }
    }
    private func shortcuts() -> NSView {
        let all = Command.allCases
        let t = TextTable([.init(title: tr("Command"), width: 300), .init(title: tr("Keys"), width: 280)])
        t.text = { r, c in c == 0 ? all[r].title : all[r].shortcuts.map(\.display).joined(separator: "   ") }
        t.color = { r, c in c == 1 && settings.shortcuts[all[r].rawValue] != nil ? .controlAccentColor : .labelColor }
        t.rows = all.count
        t.open = { [weak self] in self?.record(all[$0]) }
        let v = stack([
            label(tr("Double-click a command to change its keys. On keyboards whose top row controls media, hold fn or use ⌘3 to ⌘8 for F3 to F8."), size: 12, color: .secondaryLabelColor, wrap: true), t,
            ActionButton(tr("Restore Default Keys")) { [weak self] in
                Store.shared.update { $0.shortcuts = [:] }
                self?.build()
            },
        ], .vertical, spacing: 12)
        t.widthAnchor.constraint(equalTo: v.widthAnchor).isActive = true
        return v
    }
    private func record(_ c: Command) {
        let r = Recorder(c.shortcuts)
        Sheet.show(on: window, tr("Keys for “{}”", c.title.replacingOccurrences(of: "…", with: "")), tr("Press a new key combination. It replaces the current keys and is taken away from any other command."), content: r, buttons: [tr("Save"), tr("Default"), tr("Cancel")], focus: r) { b in
            guard b < 2 else { return }
            Store.shared.update { s in
                if b == 1 { s.shortcuts[c.rawValue] = nil; return }
                guard let k = r.recorded else { return }
                for o in Command.allCases where o != c && o.shortcuts.contains(k) { s.shortcuts[o.rawValue] = o.shortcuts.filter { $0 != k }.map(\.text) }
                s.shortcuts[c.rawValue] = [k.text]
            }
            self.build()
        }
    }
    private func export() {
        let p = NSSavePanel()
        p.nameFieldStringValue = "Bifold Settings.json"
        p.beginSheetModal(for: window) { r in
            guard r == .OK, let u = p.url else { return }
            do { try Store.shared.write(to: u.path) } catch { Sheet.error(on: self.window, tr("The settings were not exported"), error) }
        }
    }
    private func importFile() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.json]
        p.beginSheetModal(for: window) { r in
            guard r == .OK, let u = p.url else { return }
            do {
                try Store.shared.load(from: u.path)
                self.build()
            } catch { Sheet.error(on: self.window, tr("The settings were not imported"), error) }
        }
    }
}

private final class Bound: NSButton {
    var changed: (Bool) -> Void = { _ in }
    convenience init(checkbox t: String) {
        self.init(checkboxWithTitle: t, target: nil, action: nil)
        (target, action) = (self, #selector(fire))
    }
    @objc private func fire() { changed(state == .on) }
}
private final class BoundPopup: NSPopUpButton {
    var changed: (String) -> Void = { _ in }
    convenience init(_ items: [(String, String)], _ selected: String) {
        self.init(frame: .zero, pullsDown: false)
        for (id, t) in items {
            addItem(withTitle: t)
            lastItem?.representedObject = id
        }
        selectItem(at: items.firstIndex { $0.0 == selected } ?? 0)
        (target, action) = (self, #selector(fire))
    }
    @objc private func fire() { changed(value) }
}
private final class BoundField: NSTextField, NSTextFieldDelegate {
    private var changed: (String) -> Void = { _ in }
    convenience init(_ v: String, _ hint: String, _ changed: @escaping (String) -> Void) {
        self.init(string: v)
        placeholderString = hint
        self.changed = changed
        delegate = self
    }
    func controlTextDidEndEditing(_: Notification) { changed(stringValue) }
}
/// Shows and captures one key combination.
private final class Recorder: NSTextField {
    private(set) var recorded: Shortcut?
    convenience init(_ now: [Shortcut]) {
        self.init(labelWithString: now.isEmpty ? tr("None") : now.map(\.display).joined(separator: "   "))
        font = .systemFont(ofSize: 22, weight: .medium)
        alignment = .center
    }
    override var acceptsFirstResponder: Bool { true }
    override func performKeyEquivalent(with e: NSEvent) -> Bool {
        guard window?.firstResponder === self, e.type == .keyDown else { return false }
        let s = Shortcut(event: e)
        // Return and Escape alone still press the sheet's buttons.
        if s.flags.isEmpty, s.key == "return" || s.key == "escape" { return false }
        recorded = s
        stringValue = s.display
        return true
    }
    override func keyDown(with e: NSEvent) { if !performKeyEquivalent(with: e) { super.keyDown(with: e) } }
}
