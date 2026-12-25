import AppKit

/// The tabs of one panel, with a button for a new one.
@MainActor
final class TabBar: NSView {
    var select: (Int) -> Void = { _ in }
    var close: (Int) -> Void = { _ in }
    var lock: (Int) -> Void = { _ in }
    var add: () -> Void = {}
    private let row = stack([], spacing: 2)
    private(set) var items: [TabItem] = []
    private lazy var plus: ActionButton = {
        let b = ActionButton("", symbol: "plus") { [weak self] in self?.add() }
        b.isBordered = false
        b.symbolConfiguration = .init(pointSize: 11, weight: .medium)
        b.contentTintColor = .secondaryLabelColor
        b.refusesFirstResponder = true
        b.setAccessibilityLabel(tr("New tab"))
        b.widthAnchor.constraint(equalToConstant: 24).isActive = true
        return b
    }()
    init() {
        super.init(frame: .zero)
        row.distribution = .fillEqually
        row.setContentHuggingPriority(.init(1), for: .horizontal)
        row.setClippingResistancePriority(.defaultLow, for: .horizontal)
        fill(stack([row, plus], spacing: 4), .init(top: 4, left: 6, bottom: 0, right: 6))
        heightAnchor.constraint(equalToConstant: 30).isActive = true
        setAccessibilityRole(.tabGroup)
    }
    required init?(coder: NSCoder) { nil }
    func set(_ tabs: [Tab], active: Int, focused: Bool) {
        plus.toolTip = Command.newTab.tip
        items.forEach { $0.removeFromSuperview() }
        items = tabs.enumerated().map { i, t in TabItem(t, on: i == active, focused: focused, only: tabs.count == 1) }
        for (i, v) in items.enumerated() {
            v.select = { [weak self] in self?.select(i) }
            v.close = { [weak self] in self?.close(i) }
            v.lock = { [weak self] in self?.lock(i) }
            row.addArrangedSubview(v)
        }
    }
    override func draw(_: NSRect) {
        NSColor.windowBackgroundColor.setFill()
        bounds.fill()
    }
}
@MainActor
final class TabItem: NSView {
    var select: () -> Void = {}, close: () -> Void = {}, lock: () -> Void = {}
    private let on: Bool, focused: Bool, locked: Bool, only: Bool
    init(_ t: Tab, on: Bool, focused: Bool, only: Bool) {
        (self.on, self.focused, self.locked, self.only) = (on, focused, t.locked, only)
        super.init(frame: .zero)
        let name = t.location.name
        let x = ActionButton("", symbol: t.locked ? "lock.fill" : "xmark") { [weak self] in t.locked ? self?.lock() : self?.close() }
        x.isBordered = false
        x.controlSize = .small
        x.refusesFirstResponder = true
        x.symbolConfiguration = .init(pointSize: t.locked ? 10 : 8, weight: .bold)
        x.contentTintColor = t.locked ? .systemOrange : .secondaryLabelColor
        x.toolTip = t.locked ? tr("Unlock this tab") : tr("Close this tab")
        x.setAccessibilityLabel(t.locked ? tr("Unlock {}", name) : tr("Close {}", name))
        x.isHidden = only && !t.locked
        let l = label(name, size: 12, weight: on ? .medium : .regular, color: on ? .labelColor : .secondaryLabelColor)
        l.alignment = .center
        l.setContentHuggingPriority(.init(1), for: .horizontal)
        fill(stack([x, l], spacing: 4), .init(top: 2, left: 8, bottom: 2, right: 10))
        toolTip = t.location.display + "\n" + (t.locked ? tr("Locked: other folders open in a new tab") : tr("Right-click to lock this tab"))
        setAccessibilityElement(true)
        setAccessibilityRole(.radioButton)
        setAccessibilityLabel(name + (t.locked ? ", " + "locked" : ""))
        setAccessibilityValue(on)
    }
    required init?(coder: NSCoder) { nil }
    override func accessibilityPerformPress() -> Bool {
        select()
        return true
    }
    override func mouseDown(with _: NSEvent) { select() }
    override func otherMouseDown(with _: NSEvent) { if !only { close() } }
    override func menu(for _: NSEvent) -> NSMenu? { menu() }
    func menu() -> NSMenu {
        let m = NSMenu()
        m.autoenablesItems = false
        m.addItem(ActionItem(locked ? tr("Unlock Tab") : tr("Lock Tab")) { [weak self] in self?.lock() })
        let c = ActionItem(tr("Close Tab")) { [weak self] in self?.close() }
        c.isEnabled = !locked && !only
        m.addItem(c)
        return m
    }
    override func draw(_: NSRect) {
        (on ? (focused ? NSColor.controlAccentColor.withAlphaComponent(0.18) : .quaternaryLabelColor) : .clear).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
    }
}

/// Breadcrumbs that turn into a text field for typing a path.
@MainActor
final class PathBar: NSView, NSTextFieldDelegate {
    var go: (Location) -> Void = { _ in }
    var typed: (String) -> Void = { _ in }
    var showPlaces: (NSView) -> Void = { _ in }
    var cancelled: () -> Void = {}
    var focused = false { didSet { needsDisplay = true } }
    private let crumbs = stack([], spacing: 1)
    private let edit = field()
    private var location = Location("/")
    private(set) lazy var places: ActionButton = ActionButton("", symbol: "externaldrive") { [weak self] in self.map { $0.showPlaces($0.places) } }

    init() {
        super.init(frame: .zero)
        places.isBordered = false
        places.toolTip = tr("Volumes and favourites")
        places.setAccessibilityLabel(tr("Volumes and favourites"))
        let pen = ActionButton("", symbol: "character.cursor.ibeam") { [weak self] in self?.beginEditing() }
        pen.isBordered = false
        pen.contentTintColor = .tertiaryLabelColor
        pen.toolTip = tr("Type a path (⌘L)")
        pen.setAccessibilityLabel(tr("Type a path"))
        edit.isHidden = true
        edit.delegate = self
        edit.focusRingType = .none
        crumbs.setClippingResistancePriority(.defaultLow, for: .horizontal)
        crumbs.setHuggingPriority(.defaultLow, for: .horizontal)
        let mid = NSView()
        mid.fill(crumbs)
        mid.fill(edit)
        mid.setContentHuggingPriority(.init(1), for: .horizontal)
        fill(stack([places, mid, pen], spacing: 6), .init(top: 3, left: 10, bottom: 3, right: 10))
        heightAnchor.constraint(equalToConstant: 32).isActive = true
    }
    required init?(coder: NSCoder) { nil }
    override func draw(_: NSRect) {
        if focused {
            NSColor.controlAccentColor.withAlphaComponent(0.10).setFill()
            bounds.fill()
            NSColor.controlAccentColor.setFill()
            NSRect(x: 0, y: isFlipped ? 0 : bounds.maxY - 2, width: bounds.width, height: 2).fill()
        }
        NSColor.separatorColor.setFill()
        NSRect(x: 0, y: 0, width: bounds.width, height: 1).fill()
    }
    override func layout() {
        super.layout()
        if bounds.width != laidOut { rebuild() }
    }
    private var laidOut: CGFloat = 0

    func set(_ l: Location) {
        location = l
        rebuild()
    }
    /// Newest folders matter most, so drop leading ones that do not fit.
    private func rebuild() {
        laidOut = bounds.width
        crumbs.arrangedSubviews.forEach { $0.removeFromSuperview() }
        var chain: [Location] = [location]
        while let p = chain[0].parent?.0 { chain.insert(p, at: 0) }
        if let h = chain.firstIndex(where: { $0 == Location(NSHomeDirectory()) }) { chain.removeFirst(h) }
        var room = bounds.width - 90
        var shown: [NSView] = []
        for (i, l) in chain.enumerated().reversed() {
            let last = i == chain.count - 1
            let b = ActionButton(l.path == NSHomeDirectory() && !l.isArchive ? tr("Home") : l.name) { [weak self] in self?.go(l) }
            b.isBordered = false
            b.font = .systemFont(ofSize: 12, weight: last ? .semibold : .regular)
            b.contentTintColor = last ? .labelColor : .secondaryLabelColor
            b.lineBreakMode = .byTruncatingMiddle
            b.toolTip = l.display
            b.setContentCompressionResistancePriority(last ? .defaultLow : .defaultHigh, for: .horizontal)
            let sep = label("›", size: 12, color: .tertiaryLabelColor)
            sep.setContentCompressionResistancePriority(.required, for: .horizontal)
            room -= b.intrinsicContentSize.width + 14
            if room < 0, !last {
                shown.insert(label("…", size: 12, color: .tertiaryLabelColor), at: 0)
                break
            }
            shown.insert(contentsOf: i == 0 ? [b] : [sep, b], at: 0)
        }
        shown.forEach { crumbs.addArrangedSubview($0) }
        crumbs.addArrangedSubview(NSView())
    }
    func beginEditing() {
        edit.stringValue = location.display
        edit.isHidden = false
        crumbs.isHidden = true
        window?.makeFirstResponder(edit)
    }
    private func end() {
        edit.isHidden = true
        crumbs.isHidden = false
    }
    func control(_: NSControl, textView: NSTextView, doCommandBy s: Selector) -> Bool {
        switch s {
        case #selector(NSResponder.insertNewline(_:)):
            let t = edit.stringValue
            end()
            typed(t)
        case #selector(NSResponder.cancelOperation(_:)):
            end()
            cancelled()
        case #selector(NSResponder.insertTab(_:)): complete(textView)
        default: return false
        }
        return true
    }
    func controlTextDidEndEditing(_: Notification) { if !edit.isHidden { end() } }
    /// Tab completes a folder name as in a shell.
    private func complete(_ v: NSTextView) {
        let full = (v.string as NSString).expandingTildeInPath
        let dir = v.string.hasSuffix("/") ? full : (full as NSString).deletingLastPathComponent
        let part = v.string.hasSuffix("/") ? "" : (full as NSString).lastPathComponent.lowercased()
        let names = ((try? FileManager.default.contentsOfDirectory(atPath: dir)) ?? []).filter { n in
            var d: ObjCBool = false
            return n.lowercased().hasPrefix(part) && FileManager.default.fileExists(atPath: "\(dir)/\(n)", isDirectory: &d) && d.boolValue
        }.sorted()
        guard let first = names.first else { return NSSound.beep() }
        let common = names.dropFirst().reduce(first) { $0.commonPrefix(with: $1, options: .caseInsensitive) }
        let base = dir == "/" ? "/" : dir + "/"
        if names.count > 1, common.count <= part.count { NSSound.beep() } else { v.string = base + common + (names.count == 1 ? "/" : "") }
    }
}

/// F3 to F8 along the bottom of the window.
@MainActor
final class FunctionBar: NSView {
    init(_ run: @escaping (Command) -> Void) {
        super.init(frame: .zero)
        let items: [(Command, String)] = [(.view, tr("View")), (.edit, tr("Edit")), (.copy, tr("Copy")), (.move, tr("Move")), (.makeDir, tr("New Folder")), (.trash, tr("Trash"))]
        let row = stack([], spacing: 6)
        row.distribution = .fillEqually
        for (c, t) in items {
            let b = ActionButton("") { run(c) }
            let key = c.shortcuts.first?.display ?? ""
            let s = NSMutableAttributedString(string: key + "  ", attributes: [.foregroundColor: NSColor.tertiaryLabelColor, .font: NSFont.systemFont(ofSize: 11, weight: .semibold)])
            s.append(.init(string: t, attributes: [.foregroundColor: NSColor.labelColor, .font: NSFont.systemFont(ofSize: 12)]))
            b.attributedTitle = s
            b.bezelStyle = .texturedRounded
            b.toolTip = c.shortcuts.map(\.display).joined(separator: " / ")
            b.setAccessibilityLabel(t)
            b.refusesFirstResponder = true
            row.addArrangedSubview(b)
        }
        fill(row, .init(top: 6, left: 10, bottom: 8, right: 10))
    }
    required init?(coder: NSCoder) { nil }
}
