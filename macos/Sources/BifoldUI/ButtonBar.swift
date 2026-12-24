import AppKit

/// Small icon buttons, in a row across the top of the window or in a column
/// between the panels. A right-click changes which ones are there; what does
/// not fit moves into a menu.
@MainActor
final class ButtonBar: NSView {
    nonisolated static let separator = "|"
    nonisolated static let standard = [
        "refresh", "|", "back", "forward", "up", "home", "|", "view", "edit", "copy", "move", "makeDir", "newFile", "trash", "|",
        "pack", "unpack", "|", "find", "multiRename", "compareFolders", "compareFiles", "|", "swapPanels", "samePath", "|",
        "toggleHidden", "folderSizes", "usage", "|", "connect", "quickLook", "properties", "terminal", "|", "operations", "settings",
    ]
    nonisolated static let centre = ["markAll", "unmarkAll", "invert", "selectGroup", "|", "copy", "move", "|", "openInOther", "samePath", "swapPanels", "|", "compareFolders"]
    static let available = Command.allCases.filter { $0.symbol != nil }

    private let run: (Command) -> Void
    private let upright: Bool
    private var saved: WritableKeyPath<Settings, [String]> { upright ? \.centre : \.toolbar }
    private var ids: [String] = []
    private var items: [NSView] = []
    private(set) var hiddenCommands: [Command] = []
    private lazy var more = IconButton(NSImage(systemSymbolName: "chevron.right.2", accessibilityDescription: nil), "More buttons") { [weak self] in self?.showMore() }
    private static let button = NSSize(width: 30, height: 26), gap: CGFloat = 11, margin: CGFloat = 8

    init(upright: Bool = false, _ run: @escaping (Command) -> Void) {
        (self.upright, self.run) = (upright, run)
        super.init(frame: .zero)
        if !upright { heightAnchor.constraint(equalToConstant: 34).isActive = true }
        setContentHuggingPriority(.init(1), for: .horizontal)
        setAccessibilityElement(true)
        setAccessibilityRole(.toolbar)
        setAccessibilityLabel(upright ? "Centre buttons" : "Toolbar")
        addSubview(more)
    }
    required init?(coder: NSCoder) { nil }

    var buttons: [Command: IconButton] {
        Dictionary(zip(ids, items).compactMap { id, v in (v as? IconButton).flatMap { b in Command(rawValue: id).map { ($0, b) } } }, uniquingKeysWith: { a, _ in a })
    }
    func set(_ new: [String]) {
        items.forEach { $0.removeFromSuperview() }
        ids = new.filter { $0 == Self.separator || Command(rawValue: $0)?.symbol != nil }
        items = ids.map { id in
            guard let c = Command(rawValue: id) else {
                let line = NSBox()
                line.boxType = .separator
                return line
            }
            let name = c.title.replacingOccurrences(of: "…", with: "")
            let b = IconButton(c.icon(), name) { [weak self] in self?.run(c) }
            b.toolTip = c.tip
            return b
        }
        items.forEach { addSubview($0) }
        needsLayout = true
    }
    /// Greys out what cannot work here and marks switches that are on.
    func update(enabled: (Command) -> Bool, on: (Command) -> Bool) {
        for (c, b) in buttons {
            b.isEnabled = enabled(c)
            b.alphaValue = b.isEnabled ? 1 : 0.35
            b.isOn = on(c)
        }
    }

    override func layout() {
        super.layout()
        if upright { return layoutUpright() }
        func width(_ v: NSView) -> CGFloat { v is IconButton ? Self.button.width : Self.gap }
        let y = ((bounds.height - Self.button.height) / 2).rounded()
        let fits = items.reduce(0) { $0 + width($1) } <= bounds.width - 2 * Self.margin
        let end = bounds.width - Self.margin - (fits ? 0 : Self.button.width)
        var x = Self.margin
        hiddenCommands = []
        for (id, v) in zip(ids, items) {
            let w = width(v)
            v.isHidden = x + w > end || !hiddenCommands.isEmpty
            if v.isHidden, let c = Command(rawValue: id) { hiddenCommands.append(c) }
            v.frame = v is IconButton ? .init(x: x, y: y, width: w, height: Self.button.height) : .init(x: x + 5, y: y + 4, width: 1, height: Self.button.height - 8)
            x += w
        }
        more.isHidden = fits
        more.frame = .init(x: end, y: y, width: Self.button.width, height: Self.button.height)
    }
    private func layoutUpright() {
        func height(_ v: NSView) -> CGFloat { v is IconButton ? Self.button.height + 2 : Self.gap }
        let total = items.reduce(0) { $0 + height($1) }, fits = total <= bounds.height - 2 * Self.margin
        let end = Self.margin + (fits ? 0 : Self.button.height)
        let x = ((bounds.width - Self.button.width) / 2).rounded()
        // From the top down, in the middle of the space there is.
        var y = fits ? ((bounds.height + total) / 2).rounded() : bounds.height - Self.margin
        hiddenCommands = []
        for (id, v) in zip(ids, items) {
            y -= height(v)
            v.isHidden = y < end || !hiddenCommands.isEmpty
            if v.isHidden, let c = Command(rawValue: id) { hiddenCommands.append(c) }
            v.frame = v is IconButton ? .init(x: x, y: y, width: Self.button.width, height: Self.button.height) : .init(x: x + 5, y: y + 5, width: Self.button.width - 10, height: 1)
        }
        more.isHidden = fits
        more.frame = .init(x: x, y: Self.margin, width: Self.button.width, height: Self.button.height)
    }
    /// Between its buttons, the column is the divider that people drag.
    override func hitTest(_ p: NSPoint) -> NSView? {
        let v = super.hitTest(p)
        return upright && v === self && NSApp.currentEvent?.type != .rightMouseDown ? nil : v
    }
    override func draw(_: NSRect) {
        if upright {
            NSColor.windowBackgroundColor.setFill()
            bounds.fill()
            NSColor.separatorColor.setFill()
            NSRect(x: 0, y: 0, width: 1, height: bounds.height).fill()
            NSRect(x: bounds.maxX - 1, y: 0, width: 1, height: bounds.height).fill()
            return
        }
        NSColor.separatorColor.setFill()
        NSRect(x: 0, y: 0, width: bounds.width, height: 1).fill()
    }

    // MARK: Menus

    private func item(_ title: String, image: NSImage? = nil, enabled: Bool = true, _ f: @escaping () -> Void) -> NSMenuItem {
        let i = ActionItem(title, f)
        i.image = image
        i.isEnabled = enabled
        return i
    }
    private func showMore() {
        let m = NSMenu()
        m.autoenablesItems = false
        for c in hiddenCommands { m.addItem(item(c.title, image: c.icon(16), enabled: buttons[c]?.isEnabled ?? true) { [weak self] in self?.run(c) }) }
        m.popUp(positioning: nil, at: .init(x: 0, y: more.bounds.height + 4), in: more)
    }
    override func menu(for e: NSEvent) -> NSMenu? { menu(at: items.firstIndex { !$0.isHidden && $0.frame.insetBy(dx: -4, dy: -6).contains(convert(e.locationInWindow, from: nil)) }) }
    func menu(at index: Int?) -> NSMenu {
        let m = NSMenu()
        m.autoenablesItems = false
        func change(_ f: (inout [String]) -> Void) {
            var new = ids
            f(&new)
            Store.shared.update { $0[keyPath: self.saved] = new }
        }
        if let i = index {
            let name = Command(rawValue: ids[i]).map { "“\($0.title.replacingOccurrences(of: "…", with: ""))”" } ?? "Separator"
            m.addItem(item("Remove \(name)") { change { $0.remove(at: i) } })
            m.addItem(item(upright ? "Move Up" : "Move Left", enabled: i > 0) { change { $0.swapAt(i, i - 1) } })
            m.addItem(item(upright ? "Move Down" : "Move Right", enabled: i < ids.count - 1) { change { $0.swapAt(i, i + 1) } })
            m.addItem(item("Insert Separator") { change { $0.insert(Self.separator, at: i) } })
            m.addItem(.separator())
        }
        let add = NSMenu()
        add.autoenablesItems = false
        for c in Self.available where !ids.contains(c.rawValue) {
            add.addItem(item(c.title.replacingOccurrences(of: "…", with: ""), image: c.icon(16)) { change { $0.insert(c.rawValue, at: index.map { $0 + 1 } ?? $0.count) } })
        }
        let sub = NSMenuItem(title: "Add Button", action: nil, keyEquivalent: "")
        sub.submenu = add
        sub.isEnabled = add.numberOfItems > 0
        m.addItem(sub)
        m.addItem(item("Use Standard Buttons") { Store.shared.update { $0[keyPath: self.saved] = self.upright ? Self.centre : Self.standard } })
        m.addItem(.separator())
        m.addItem(item(upright ? "Hide Centre Buttons" : "Hide Toolbar") { Store.shared.update { if self.upright { $0.showCentre = false } else { $0.showToolbar = false } } })
        return m
    }
}

final class ActionItem: NSMenuItem {
    private var run: () -> Void = {}
    convenience init(_ title: String, _ run: @escaping () -> Void) {
        self.init(title: title, action: #selector(fire), keyEquivalent: "")
        self.run = run
        target = self
    }
    @objc private func fire() { run() }
}

/// A flat button that shows its shape only under the pointer.
@MainActor
final class IconButton: NSButton {
    private var run: () -> Void = {}
    private var hovering = false { didSet { needsDisplay = true } }
    var isOn = false {
        didSet {
            setAccessibilityValue(isOn)
            needsDisplay = true
        }
    }
    convenience init(_ picture: NSImage?, _ name: String, _ run: @escaping () -> Void) {
        self.init(frame: .zero)
        self.run = run
        isBordered = false
        title = ""
        imagePosition = .imageOnly
        imageScaling = .scaleNone
        image = picture
        contentTintColor = .labelColor
        refusesFirstResponder = true
        toolTip = name
        setAccessibilityLabel(name)
        target = self
        action = #selector(fire)
    }
    @objc private func fire() { run() }
    private var hover: NSTrackingArea?
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        // Only our own: the tooltip has one here as well.
        hover.map(removeTrackingArea)
        let a = NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow], owner: self)
        addTrackingArea(a)
        hover = a
    }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .arrow) }
    override func mouseEntered(with _: NSEvent) { hovering = true }
    override func mouseExited(with _: NSEvent) { hovering = false }
    override func draw(_ r: NSRect) {
        if isEnabled, hovering || isOn || isHighlighted {
            (isOn ? NSColor.controlAccentColor.withAlphaComponent(0.16) : NSColor.labelColor.withAlphaComponent(isHighlighted ? 0.16 : 0.08)).setFill()
            NSBezierPath(roundedRect: bounds.insetBy(dx: 1, dy: 0), xRadius: 6, yRadius: 6).fill()
        }
        super.draw(r)
    }
}
