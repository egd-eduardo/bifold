import AppKit

/// A command of the person's own: a program and what to give it.
struct Addon: Codable, Equatable {
    var id = "", name = "", program = "", arguments = "%F", key = ""
    var on = true, output = false

    var shortcut: Shortcut? { Shortcut(key) }
    /// What it starts, what it receives and why it cannot run, from the engine.
    var about: (runs: String, receives: String, problem: String?) {
        let d = (try? Engine.call("about_addon", ["addon": jsonObject(self)])) as? JSON ?? [:]
        return (d["runs"] as? String ?? program, d["receives"] as? String ?? "", d["problem"] as? String)
    }
    @MainActor var tip: String { name + (shortcut.map { "  \($0.display)" } ?? "") + "\n" + (on ? about.runs : tr("Switched off")) }
    @MainActor static var active: [Addon] { settings.addons.filter(\.on) }
    @MainActor static func with(_ id: String) -> Addon? { settings.addons.first { $0.id == id } }
    /// Commands of Bifold itself come first.
    @MainActor static func lookup(_ s: Shortcut) -> Addon? { active.first { $0.shortcut == s } }

    /// A coloured tile with the first letter of the name.
    func icon(_ size: CGFloat = 18) -> NSImage {
        let i = NSImage(size: .init(width: size, height: size), flipped: false) { r in
            guard let c = NSGraphicsContext.current?.cgContext else { return false }
            c.scaleBy(x: r.width / 18, y: r.height / 18)
            Tile.draw(tile, String(name.trimmingCharacters(in: .whitespaces).prefix(1)).uppercased())
            return true
        }
        i.accessibilityDescription = name
        return i
    }
    var tile: Int { id.utf8.reduce(0) { $0 + Int($1) } % Tile.count }
}

@MainActor
enum Addons {
    /// Another command, or another add-on, that has these keys already.
    static func owner(of s: Shortcut, except id: String) -> String? {
        Command.allCases.first { $0.shortcuts.contains(s) }?.title.replacingOccurrences(of: "…", with: "") ?? settings.addons.first { $0.id != id && $0.shortcut == s }?.name
    }
    static func edit(_ old: Addon?, on window: NSWindow, bar: WritableKeyPath<Settings, [String]>? = nil, then: @escaping () -> Void) {
        ask(old ?? Addon(), new: old == nil, problem: nil, bar, window, then)
    }
    private static func ask(_ a: Addon, new: Bool, problem: String?, _ bar: WritableKeyPath<Settings, [String]>?, _ window: NSWindow, _ then: @escaping () -> Void) {
        let name = field(a.name, tr("Resize pictures")), program = field(a.program, tr("/Applications/Example.app or /usr/local/bin/tool")), args = field(a.arguments)
        let keys = Recorder(a.shortcut.map { [$0] } ?? [], size: 14)
        let clear = ActionButton(tr("Clear")) { keys.forget() }
        let output = check(tr("Show that it is running, and what it wrote"), a.output)
        let button = check(tr("Button in the toolbar"), settings.toolbar.contains(a.id) || settings.centre.contains(a.id) || new)
        let choose = ActionButton(tr("Choose…")) { [weak program] in
            let p = NSOpenPanel()
            p.directoryURL = URL(fileURLWithPath: "/Applications")
            p.treatsFilePackagesAsDirectories = false
            if p.runModal() == .OK, let u = p.url { program?.stringValue = u.path }
        }
        var rows: [(String, NSView)] = [
            (tr("Name:"), name), (tr("Program:"), stack([program, choose])), (tr("Arguments:"), args),
            ("", label(tr("%F all selected files · %1 one file at a time · %N its name · %B name without extension · %P this folder · %O the other panel’s folder"), size: 11, color: .secondaryLabelColor, wrap: true)),
            (tr("Keys:"), stack([keys, clear])), ("", output), ("", button),
        ]
        if let problem { rows.append(("", label(problem, size: 12, color: .systemRed, wrap: true))) }
        Sheet.show(on: window, new ? tr("Add a Command") : tr("Edit Command"), tr("It runs with your rights, on what you select, when you ask for it. Bifold cannot undo what it does."), content: form(rows),
                   buttons: [tr("Save"), tr("Cancel")], width: 580, focus: name) {
            guard $0 == 0 else { return }
            var n = a
            (n.name, n.program, n.arguments, n.output) = (name.stringValue.trimmingCharacters(in: .whitespaces), program.stringValue.trimmingCharacters(in: .whitespaces), args.stringValue, output.on)
            if let k = keys.recorded { n.key = k.text } else if keys.cleared { n.key = "" }
            var wrong = n.about.problem
            if wrong == nil, let s = n.shortcut {
                if s.isPlain { wrong = tr("Use ⌘, ⌃ or ⌥, or a function key. Other keys jump to names.") } else if let o = owner(of: s, except: n.id) { wrong = tr("{} already belongs to “{}”", s.display, o) }
            }
            if let wrong { return ask(n, new: new, problem: wrong, bar, window, then) }
            if new { n.id = (try? Engine.call("new_addon_id")) as? String ?? "addon:\(UUID().uuidString)" }
            Store.shared.update { s in
                if let i = s.addons.firstIndex(where: { $0.id == n.id }) { s.addons[i] = n } else { s.addons.append(n) }
                let there = s.toolbar.contains(n.id) || s.centre.contains(n.id)
                if button.on, !there { s[keyPath: bar ?? \.toolbar].append(n.id) }
                if !button.on { s.dropButtons(n.id) }
            }
            then()
        }
    }
    /// Switching off needs no question. Switching on shows what will run.
    static func toggle(_ a: Addon, on window: NSWindow, then: @escaping () -> Void) {
        func set(_ on: Bool) {
            Store.shared.update { s in if let i = s.addons.firstIndex(where: { $0.id == a.id }) { s.addons[i].on = on } }
            then()
        }
        if a.on { return set(false) }
        let x = a.about
        if let p = x.problem { return Sheet.show(on: window, tr("“{}” cannot be switched on", a.name), p, buttons: ["OK"], symbol: "exclamationmark.triangle") { _ in } }
        Sheet.show(on: window, tr("Switch on “{}”?", a.name), tr("It starts this program with your rights:") + "\n\n\(x.runs)\n\n" + tr("It receives: {}", x.receives), buttons: [tr("Switch On"), tr("Cancel")], symbol: "puzzlepiece.extension") {
            if $0 == 0 { set(true) }
        }
    }
    static func remove(_ gone: [Addon], on window: NSWindow, then: @escaping () -> Void) {
        guard let first = gone.first else { return }
        Sheet.show(on: window, gone.count == 1 ? tr("Remove “{}”?", first.name) : tr("Remove {}?", count(gone.count, "command")), tr("Its button and keys go too. The program itself stays on this Mac."), buttons: [tr("Remove"), tr("Cancel")], destructive: true) {
            guard $0 == 0 else { return }
            Store.shared.update { s in
                for a in gone { s.dropButtons(a.id) }
                s.addons.removeAll { a in gone.contains { $0.id == a.id } }
            }
            then()
        }
    }
    static func finished(_ a: Addon, _ v: Any?, on window: NSWindow) {
        guard let d = v as? JSON else { return }
        let text = (d["output"] as? String ?? "").trimmingCharacters(in: .newlines), failed = d["failed"] as? String
        guard failed != nil || a.output && !text.isEmpty else { return }
        var content: NSView?
        if !text.isEmpty {
            let s = NSTextView.scrollableTextView(), t = s.documentView as! NSTextView
            t.string = text
            t.isEditable = false
            t.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
            t.textContainerInset = .init(width: 6, height: 6)
            s.borderType = .bezelBorder
            s.heightAnchor.constraint(equalToConstant: min(320, 40 + 14 * CGFloat(text.components(separatedBy: "\n").count))).isActive = true
            t.setAccessibilityLabel(tr("What it wrote"))
            content = s
        }
        Sheet.show(on: window, failed == nil ? tr("“{}” has finished", a.name) : tr("“{}” did not succeed", a.name), failed ?? "", content: content, buttons: ["OK"], width: 620, symbol: failed == nil ? nil : "exclamationmark.triangle") { _ in }
    }
}
extension Settings {
    mutating func dropButtons(_ id: String) {
        toolbar.removeAll { $0 == id }
        centre.removeAll { $0 == id }
    }
}

// MARK: Command palette

/// Every command by its name: type a few letters, press Return.
@MainActor
final class Palette: NSObject, NSTextFieldDelegate, NSWindowDelegate {
    struct Entry {
        let id: String, title: String, detail: String, icon: NSImage?, run: () -> Void
    }
    private(set) static var current: Palette?
    /// Used lately, for as long as Bifold is open.
    private static var recent: [String] = []

    let window: NSPanel
    let search = NSTextField()
    private let table = TextTable([.init(title: "", width: 24), .init(title: "", width: 330), .init(title: "", width: 130, right: true)])
    private let all: [Entry]
    private(set) var shown: [Entry] = []

    static func show(_ m: MainWindow) {
        current?.close()
        let p = Palette(entries(m), over: m.window)
        current = p
        p.window.makeKeyAndOrderFront(nil)
        p.window.makeFirstResponder(p.search)
    }
    private static func entries(_ m: MainWindow) -> [Entry] {
        var v = Command.allCases.filter { $0 != .palette }.map { c in
            Entry(id: c.rawValue, title: c.title.replacingOccurrences(of: "…", with: ""), detail: c.shortcuts.first?.display ?? "", icon: c.icon(16)) { [weak m] in _ = m?.run(c) }
        }
        v += Addon.active.map { a in Entry(id: a.id, title: a.name, detail: a.shortcut?.display ?? tr("Own command"), icon: a.icon(16)) { [weak m] in m?.run(a) } }
        v += settings.workspaces.map { w in Entry(id: "workspace:" + w.name, title: w.name, detail: tr("Workspace"), icon: Command.workspaces.icon(16)) { [weak m] in m?.openWorkspace(w) } }
        v += settings.favourites.map { f in Entry(id: "favourite:" + f, title: (f as NSString).lastPathComponent, detail: tr("Favourite"), icon: Command.addFavourite.icon(16)) { [weak m] in m?.active.go(Location(f)) } }
        let r = recent.compactMap { id in v.first { $0.id == id } }
        return r + v.filter { !recent.contains($0.id) }
    }
    private init(_ e: [Entry], over w: NSWindow) {
        all = e
        window = KeyPanel(contentRect: .init(x: 0, y: 0, width: 580, height: 400), styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: true)
        super.init()
        window.title = tr("Command Palette")
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isReleasedWhenClosed = false
        window.isMovable = false
        window.delegate = self
        search.placeholderString = tr("Type what you want to do")
        search.setAccessibilityLabel(tr("Command Palette"))
        search.font = .systemFont(ofSize: 18)
        search.isBordered = false
        search.drawsBackground = false
        search.focusRingType = .none
        search.delegate = self
        table.table.headerView = nil
        table.table.rowHeight = 26
        table.table.allowsMultipleSelection = false
        table.table.usesAlternatingRowBackgroundColors = false
        table.table.refusesFirstResponder = true
        table.borderType = .noBorder
        table.hasHorizontalScroller = false
        table.text = { [weak self] r, c in self?.shown[safe: r].map { [$0.id, $0.title, $0.detail][c] } ?? "" }
        table.color = { _, c in c == 2 ? .secondaryLabelColor : .labelColor }
        table.custom = { [weak self] r, c in c == 0 ? NSImageView(image: self?.shown[safe: r]?.icon ?? NSImage()) : nil }
        table.table.action = #selector(clicked)
        table.table.target = self
        let line = NSBox()
        line.boxType = .separator
        let v = stack([search, line, table], .vertical, spacing: 10)
        for x in [search, line, table] as [NSView] { x.widthAnchor.constraint(equalTo: v.widthAnchor).isActive = true }
        let c = NSView()
        c.fill(v, .init(top: 14, left: 14, bottom: 10, right: 14))
        window.contentView = c
        window.setContentSize(.init(width: 580, height: 400))
        window.setFrameOrigin(.init(x: w.frame.midX - 290, y: w.frame.maxY - 90 - window.frame.height))
        filter()
    }
    func controlTextDidChange(_: Notification) { filter() }
    private func filter() {
        let order = (try? Engine.call("rank", ["typed": search.stringValue, "items": all.map(\.title)])) as? [Int] ?? []
        shown = order.compactMap { all[safe: $0] }
        table.rows = shown.count
        pick(0)
    }
    private func pick(_ i: Int) {
        guard !shown.isEmpty else { return }
        let i = min(max(0, i), shown.count - 1)
        table.table.selectRowIndexes([i], byExtendingSelection: false)
        table.table.scrollRowToVisible(i)
        // The field keeps the focus, so the choice is said aloud.
        NSAccessibility.post(element: window, notification: .announcementRequested, userInfo: [.announcement: shown[i].title, .priority: NSAccessibilityPriorityLevel.high.rawValue])
    }
    func control(_: NSControl, textView _: NSTextView, doCommandBy s: Selector) -> Bool {
        let at = table.table.selectedRow
        switch s {
        case #selector(NSResponder.moveDown(_:)): pick(at + 1)
        case #selector(NSResponder.moveUp(_:)): pick(at - 1)
        case #selector(NSResponder.scrollPageDown(_:)), #selector(NSResponder.pageDown(_:)): pick(at + 10)
        case #selector(NSResponder.scrollPageUp(_:)), #selector(NSResponder.pageUp(_:)): pick(at - 10)
        case #selector(NSResponder.insertNewline(_:)): run(at)
        case #selector(NSResponder.cancelOperation(_:)): close()
        default: return false
        }
        return true
    }
    @objc private func clicked() { run(table.table.clickedRow) }
    private func run(_ i: Int) {
        guard let e = shown[safe: i] else { return NSSound.beep() }
        Self.recent = [e.id] + Self.recent.filter { $0 != e.id }.prefix(7)
        close()
        // After the main window has the keyboard again.
        DispatchQueue.main.async { MainActor.assumeIsolated { e.run() } }
    }
    func close() {
        guard Palette.current === self else { return }
        Palette.current = nil
        window.orderOut(nil)
    }
    func windowDidResignKey(_: Notification) { close() }
}
private final class KeyPanel: NSPanel { override var canBecomeKey: Bool { true } }

// MARK: Names and types

/// Why a name misleads, and the name with its hidden signs made visible.
@MainActor
enum Disguise {
    private static var known: [String: (reasons: [String], shown: String)] = [:]
    static func of(_ name: String) -> (reasons: [String], shown: String) {
        if let k = known[name] { return k }
        let d = (try? Engine.call("disguise", ["name": name])) as? JSON ?? [:]
        let r = (d["reasons"] as? [String] ?? [], d["shown"] as? String ?? name)
        if known.count > 1000 { known = [:] }
        known[name] = r
        return r
    }
}
/// What files really contain, compared with what their names say.
@MainActor
final class InspectWindow: ToolWindow {
    private unowned let main: MainWindow
    private let status = label(tr("Looking at files…"), size: 12, color: .secondaryLabelColor)
    private let table = TextTable([.init(title: tr("Name"), width: 230), .init(title: tr("What does not fit"), width: 330), .init(title: tr("Content"), width: 170), .init(title: tr("Folder"), width: 240)])
    private var job: Job?
    private(set) var findings: [(path: String, content: String, reasons: [String], danger: Bool)] = []
    var done: Bool { job == nil }
    init(_ paths: [String], _ m: MainWindow) {
        main = m
        let bar = stack([])
        let v = stack([table, bar], .vertical, spacing: 12)
        super.init(tr("Names and Types"), size: .init(width: 1000, height: 460), content: v)
        for x in [table, bar] as [NSView] { x.wide(v) }
        bar.addView(status, in: .leading)
        bar.addView(ActionButton(tr("Show in Panel")) { [weak self] in self.map { $0.reveal($0.table.table.selectedRow) } }, in: .trailing)
        table.text = { [weak self] r, c in
            guard let f = self?.findings[safe: r] else { return "" }
            let n = (f.path as NSString).lastPathComponent
            return [f.reasons.isEmpty ? n : Disguise.of(n).shown, f.reasons.isEmpty ? tr("Nothing unusual") : f.reasons.joined(separator: ". "), f.content.isEmpty ? tr("Not recognised") : f.content, (f.path as NSString).deletingLastPathComponent][c]
        }
        table.color = { [weak self] r, c in
            guard let f = self?.findings[safe: r], c == 1 else { return .labelColor }
            return f.danger ? .systemRed : f.reasons.isEmpty ? .secondaryLabelColor : .systemOrange
        }
        table.open = { [weak self] in self?.reveal($0) }
        job = Job("inspect", ["paths": paths]) { [weak self] r in
            guard let self else { return }
            job = nil
            switch r {
            case .success(let v):
                let d = v as? JSON ?? [:]
                findings = (d["findings"] as? [JSON] ?? []).map { ($0["path"] as? String ?? "", $0["content"] as? String ?? "", $0["reasons"] as? [String] ?? [], $0["danger"] as? Bool ?? false) }
                let odd = findings.count { !$0.reasons.isEmpty }, unread = d["unread"] as? Int ?? 0
                status.stringValue = tr("{} looked at, {} with something unusual", count(d["files"] as? Int ?? 0, "file"), number(odd)) + (unread > 0 ? " · " + tr("{} could not be read", count(unread, "item")) : "")
                table.rows = findings.count
            case .failure(let e): status.stringValue = e.message
            }
        }
    }
    private func reveal(_ r: Int) {
        guard let f = findings[safe: r], let (l, n) = Location(f.path).parent else { return NSSound.beep() }
        main.window.makeKeyAndOrderFront(nil)
        main.active.focus()
        main.active.go(l, select: n)
    }
    override func closing() { job?.cancel() }
}
