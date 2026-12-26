import AppKit

/// Small icon buttons, in a row across the top of the window or in a column
/// between the panels. A right-click changes which ones are there, and unlocks
/// them for dragging; what does not fit moves into a menu.
@MainActor
final class ButtonBar: NSView {
    nonisolated static let separator = "|"
    nonisolated static let standard = [
        "refresh", "|", "back", "forward", "up", "home", "|", "view", "edit", "copy", "move", "makeDir", "newFile", "trash", "|",
        "pack", "unpack", "|", "find", "multiRename", "compareFolders", "compareFiles", "|", "swapPanels", "samePath", "|",
        "toggleHidden", "folderSizes", "usage", "|", "connect", "quickLook", "togglePreview", "properties", "terminal", "|", "undo", "operations", "settings",
    ]
    nonisolated static let centre = ["markAll", "unmarkAll", "invert", "selectGroup", "|", "copy", "move", "|", "openInOther", "samePath", "swapPanels", "|", "compareFolders"]
    static let available = Command.allCases.filter { $0.symbol != nil }

    private let run: (Command) -> Void
    private let addon: (Addon) -> Void
    private let upright: Bool
    private var saved: WritableKeyPath<Settings, [String]> { upright ? \.centre : \.toolbar }
    private var ids: [String] = []
    private var items: [NSView] = []
    private var hiddenIds: [String] = []
    var hiddenCommands: [Command] { hiddenIds.compactMap(Command.init) }
    private lazy var more = IconButton(NSImage(systemSymbolName: "chevron.right.2", accessibilityDescription: nil), tr("More buttons")) { [weak self] in self?.showMore() }
    private static let button = NSSize(width: 30, height: 26), gap: CGFloat = 11, margin: CGFloat = 8

    init(upright: Bool = false, _ run: @escaping (Command) -> Void, addon: @escaping (Addon) -> Void) {
        (self.upright, self.run, self.addon) = (upright, run, addon)
        super.init(frame: .zero)
        if !upright { heightAnchor.constraint(equalToConstant: 34).isActive = true }
        setContentHuggingPriority(.init(1), for: .horizontal)
        setAccessibilityElement(true)
        setAccessibilityRole(.toolbar)
        setAccessibilityLabel(upright ? tr("Centre buttons") : tr("Toolbar"))
        addSubview(more)
    }
    required init?(coder: NSCoder) { nil }

    var buttons: [Command: IconButton] {
        Dictionary(zip(ids, items).compactMap { id, v in (v as? IconButton).flatMap { b in Command(rawValue: id).map { ($0, b) } } }, uniquingKeysWith: { a, _ in a })
    }
    /// The button of one of the person's own commands.
    func button(_ id: String) -> IconButton? { ids.firstIndex(of: id).flatMap { items[$0] as? IconButton } }
    private func press(_ id: String) {
        if let c = Command(rawValue: id) { run(c) } else if let a = Addon.with(id) { addon(a) }
    }
    private func name(_ id: String) -> String? { Command(rawValue: id)?.title.replacingOccurrences(of: "…", with: "") ?? Addon.with(id)?.name }
    private func icon(_ id: String, _ size: CGFloat = 18) -> NSImage? { Command(rawValue: id)?.icon(size) ?? Addon.with(id)?.icon(size) }
    func set(_ new: [String]) {
        items.forEach { $0.removeFromSuperview() }
        ids = new.filter { $0 == Self.separator || Command(rawValue: $0)?.symbol != nil || Addon.with($0) != nil }
        items = ids.map { id in
            guard id != Self.separator else {
                let line = NSBox()
                line.boxType = .separator
                return line
            }
            let b = IconButton(icon(id), name(id) ?? id) { [weak self] in self?.press(id) }
            b.toolTip = Command(rawValue: id)?.tip ?? Addon.with(id)?.tip
            if Addon.with(id)?.on == false { (b.isEnabled, b.alphaValue) = (false, 0.35) }
            b.drag = { [weak self, weak b] e in
                guard let self, let i = items.firstIndex(where: { $0 === b }) else { return false }
                return drag(i, e)
            }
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
        hiddenIds = []
        for (id, v) in zip(ids, items) {
            let w = width(v)
            v.isHidden = x + w > end || !hiddenIds.isEmpty
            if v.isHidden, id != Self.separator { hiddenIds.append(id) }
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
        hiddenIds = []
        for (id, v) in zip(ids, items) {
            y -= height(v)
            v.isHidden = y < end || !hiddenIds.isEmpty
            if v.isHidden, id != Self.separator { hiddenIds.append(id) }
            v.frame = v is IconButton ? .init(x: x, y: y, width: Self.button.width, height: Self.button.height) : .init(x: x + 5, y: y + 5, width: Self.button.width - 10, height: 1)
        }
        more.isHidden = fits
        more.frame = .init(x: x, y: Self.margin, width: Self.button.width, height: Self.button.height)
    }
    /// Between its buttons, the column is the divider that people drag.
    override func hitTest(_ p: NSPoint) -> NSView? {
        let v = super.hitTest(p)
        // A line between buttons is thin, so all the room around it counts.
        if !locked, v != nil, separator(at: convert(p, from: superview)) != nil { return self }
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

    // MARK: Dragging

    private var locked: Bool { Store.shared.value.lockBars }
    private var marker: Int? { didSet { if marker != oldValue { placeMarker() } } }
    private lazy var line: NSView = {
        let v = NSView()
        v.wantsLayer = true
        v.layer?.backgroundColor = NSColor.controlAccentColor.cgColor
        v.layer?.cornerRadius = 1
        return v
    }()
    private func placeMarker() {
        guard let at = marker else { return line.removeFromSuperview() }
        let shown = items.filter { !$0.isHidden }
        if upright {
            let y = at < shown.count ? shown[at].frame.maxY + 1 : (shown.last?.frame.minY ?? bounds.midY) - 1
            line.frame = .init(x: 4, y: y - 1, width: bounds.width - 8, height: 2)
        } else {
            let x = at < shown.count ? shown[at].frame.minX : shown.last?.frame.maxX ?? Self.margin
            line.frame = .init(x: x - 1, y: 4, width: 2, height: bounds.height - 8)
        }
        addSubview(line)
    }
    private func separator(at p: NSPoint) -> Int? {
        items.firstIndex { !($0 is IconButton) && !$0.isHidden && $0.frame.insetBy(dx: upright ? -5 : -4, dy: upright ? -4 : -4).contains(p) }
    }
    /// Where something dropped at a point goes: before the item with this number.
    func gap(at p: NSPoint) -> Int {
        items.firstIndex { !$0.isHidden && (upright ? p.y > $0.frame.midY : p.x < $0.frame.midX) } ?? items.count { !$0.isHidden }
    }
    /// Move an item to a place in this bar or the other one.
    func move(_ from: Int, to bar: ButtonBar, at: Int) {
        guard ids.indices.contains(from) else { return }
        var list = ids
        let x = list.remove(at: from)
        if bar === self {
            list.insert(x, at: min(at > from ? at - 1 : at, list.count))
            Store.shared.update { $0[keyPath: self.saved] = list }
            return
        }
        var other = bar.ids, at = min(at, other.count)
        // Each bar has a button once.
        if x != Self.separator, let i = other.firstIndex(of: x) {
            other.remove(at: i)
            if i < at { at -= 1 }
        }
        other.insert(x, at: at)
        Store.shared.update { ($0[keyPath: self.saved], $0[keyPath: bar.saved]) = (list, other) }
    }
    private func bars(_ v: NSView?) -> [ButtonBar] { (v as? ButtonBar).map { [$0] } ?? v?.subviews.flatMap(bars) ?? [] }
    /// Follow the pointer from a press until the button is let go. Returns
    /// false when it was only a click, or the buttons are locked.
    @discardableResult
    private func drag(_ from: Int, _ e: NSEvent) -> Bool {
        guard !locked, let w = window, let root = w.contentView else { return false }
        let all = bars(root).filter { !$0.isHidden }
        var ghost: NSImageView?, target: ButtonBar?
        defer {
            ghost?.removeFromSuperview()
            all.forEach { $0.marker = nil }
            NSCursor.arrow.set()
        }
        while let n = w.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .keyDown]) {
            let p = n.locationInWindow
            switch n.type {
            case .keyDown:
                // Escape
                if n.keyCode == 53, ghost != nil { return true }
            case .leftMouseUp:
                guard ghost != nil else { return false }
                // Dropped anywhere else, it stays where it was.
                if let t = target, let at = t.marker { move(from, to: t, at: at) }
                return true
            default:
                if ghost == nil {
                    guard hypot(p.x - e.locationInWindow.x, p.y - e.locationInWindow.y) > 4 else { continue }
                    let v = NSImageView(image: (items[from] as? IconButton)?.image ?? NSImage(systemSymbolName: "line.diagonal", accessibilityDescription: nil)!)
                    v.alphaValue = 0.75
                    v.setFrameSize(.init(width: 24, height: 24))
                    root.addSubview(v)
                    ghost = v
                }
                let q = root.convert(p, from: nil)
                ghost?.setFrameOrigin(.init(x: q.x - 12, y: q.y - 12))
                target = all.first { $0.bounds.contains($0.convert(p, from: nil)) }
                for b in all { b.marker = b === target ? b.gap(at: b.convert(p, from: nil)) : nil }
                (target == nil ? NSCursor.operationNotAllowed : .closedHand).set()
            }
        }
        return true
    }
    override func mouseDown(with e: NSEvent) {
        if let i = separator(at: convert(e.locationInWindow, from: nil)) { drag(i, e) } else { super.mouseDown(with: e) }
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
        for id in hiddenIds { m.addItem(item(Command(rawValue: id)?.title ?? name(id) ?? id, image: icon(id, 16), enabled: button(id)?.isEnabled ?? true) { [weak self] in self?.press(id) }) }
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
        let free = !locked
        let lock = item(tr("Lock Buttons")) { Store.shared.update { $0.lockBars = free } }
        lock.state = free ? .off : .on
        m.addItem(lock)
        if free { m.addItem(item(tr("Drag buttons to arrange them"), enabled: false) {}) }
        m.addItem(.separator())
        if let i = index {
            let name = name(ids[i]).map { tr("“{}”", $0) } ?? tr("Separator")
            if let a = Addon.with(ids[i]), let w = window { m.addItem(item(tr("Edit “{}”…", a.name)) { Addons.edit(a, on: w) {} }) }
            m.addItem(item(tr("Remove {}", name), enabled: free) { change { $0.remove(at: i) } })
            m.addItem(item(upright ? tr("Move Up") : tr("Move Left"), enabled: free && i > 0) { change { $0.swapAt(i, i - 1) } })
            m.addItem(item(upright ? tr("Move Down") : tr("Move Right"), enabled: free && i < ids.count - 1) { change { $0.swapAt(i, i + 1) } })
            m.addItem(item(tr("Insert Separator"), enabled: free) { change { $0.insert(Self.separator, at: i) } })
            m.addItem(.separator())
        }
        let add = NSMenu()
        add.autoenablesItems = false
        func offer(_ id: String) { add.addItem(item(name(id) ?? id, image: icon(id, 16)) { change { $0.insert(id, at: index.map { $0 + 1 } ?? $0.count) } }) }
        for c in Self.available where !ids.contains(c.rawValue) { offer(c.rawValue) }
        for a in settings.addons where !ids.contains(a.id) { offer(a.id) }
        let sub = NSMenuItem(title: tr("Add Button"), action: nil, keyEquivalent: "")
        sub.submenu = add
        sub.isEnabled = free && add.numberOfItems > 0
        m.addItem(sub)
        m.addItem(item(tr("Add Your Own Command…")) { [weak self] in if let self, let w = window { Addons.edit(nil, on: w, bar: saved) {} } })
        m.addItem(item(tr("Use Standard Buttons"), enabled: free) { Store.shared.update { $0[keyPath: self.saved] = self.upright ? Self.centre : Self.standard } })
        m.addItem(.separator())
        m.addItem(item(upright ? tr("Hide Centre Buttons") : tr("Hide Toolbar")) { Store.shared.update { if self.upright { $0.showCentre = false } else { $0.showToolbar = false } } })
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
    /// Follows the mouse; true when the button was moved instead of clicked.
    var drag: ((NSEvent) -> Bool)?
    override func mouseDown(with e: NSEvent) {
        if Store.shared.value.lockBars || drag == nil { return super.mouseDown(with: e) }
        if drag?(e) == false, isEnabled { performClick(nil) }
    }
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
