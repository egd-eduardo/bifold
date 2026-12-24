import AppKit

/// Tabs of one panel. Hidden while there is only one.
@MainActor
final class TabBar: NSView {
    var select: (Int) -> Void = { _ in }
    var close: (Int) -> Void = { _ in }
    private let row = stack([], spacing: 2)
    init() {
        super.init(frame: .zero)
        fill(row, .init(top: 4, left: 6, bottom: 0, right: 6))
        row.distribution = .fillEqually
        heightAnchor.constraint(equalToConstant: 30).isActive = true
        setAccessibilityRole(.tabGroup)
    }
    required init?(coder: NSCoder) { nil }
    func set(_ names: [String], active: Int, focused: Bool) {
        isHidden = names.count < 2
        row.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for (i, n) in names.enumerated() {
            row.addArrangedSubview(TabItem(n, on: i == active, focused: focused, select: { [weak self] in self?.select(i) }, close: { [weak self] in self?.close(i) }))
        }
    }
}
private final class TabItem: NSView {
    private let select: () -> Void
    private let on: Bool, focused: Bool
    init(_ name: String, on: Bool, focused: Bool, select: @escaping () -> Void, close: @escaping () -> Void) {
        (self.select, self.on, self.focused) = (select, on, focused)
        super.init(frame: .zero)
        let x = ActionButton("", symbol: "xmark", close)
        x.isBordered = false
        x.controlSize = .small
        x.symbolConfiguration = .init(pointSize: 8, weight: .bold)
        x.toolTip = "Close tab"
        x.setAccessibilityLabel("Close \(name)")
        let l = label(name, size: 12, weight: on ? .medium : .regular, color: on ? .labelColor : .secondaryLabelColor)
        l.alignment = .center
        l.setContentHuggingPriority(.init(1), for: .horizontal)
        fill(stack([x, l], spacing: 4), .init(top: 2, left: 8, bottom: 2, right: 10))
        widthAnchor.constraint(lessThanOrEqualToConstant: 260).isActive = true
        setAccessibilityElement(true)
        setAccessibilityRole(.radioButton)
        setAccessibilityLabel(name)
        setAccessibilityValue(on)
    }
    required init?(coder: NSCoder) { nil }
    override func accessibilityPerformPress() -> Bool {
        select()
        return true
    }
    override func mouseDown(with _: NSEvent) { select() }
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
        places.toolTip = "Volumes and favourites"
        places.setAccessibilityLabel("Volumes and favourites")
        let pen = ActionButton("", symbol: "character.cursor.ibeam") { [weak self] in self?.beginEditing() }
        pen.isBordered = false
        pen.contentTintColor = .tertiaryLabelColor
        pen.toolTip = "Type a path (⌘L)"
        pen.setAccessibilityLabel("Type a path")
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
            let b = ActionButton(l.path == NSHomeDirectory() && !l.isArchive ? "Home" : l.name) { [weak self] in self?.go(l) }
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
        let items: [(Command, String)] = [(.view, "View"), (.edit, "Edit"), (.copy, "Copy"), (.move, "Move"), (.makeDir, "New Folder"), (.trash, "Trash")]
        let row = stack([], spacing: 6)
        row.distribution = .fillEqually
        for (c, t) in items {
            let b = ActionButton("") { run(c) }
            let key = c.shortcuts.first?.display ?? ""
            let s = NSMutableAttributedString(string: key + "  ", attributes: [.foregroundColor: NSColor.tertiaryLabelColor, .font: NSFont.systemFont(ofSize: 11, weight: .semibold)])
            s.append(.init(string: t, attributes: [.foregroundColor: NSColor.labelColor, .font: NSFont.systemFont(ofSize: 12)]))
            b.attributedTitle = s
            b.bezelStyle = .texturedRounded
            b.toolTip = c.shortcuts.map(\.display).joined(separator: " or ")
            b.setAccessibilityLabel(t)
            b.refusesFirstResponder = true
            row.addArrangedSubview(b)
        }
        fill(row, .init(top: 6, left: 10, bottom: 8, right: 10))
    }
    required init?(coder: NSCoder) { nil }
}
