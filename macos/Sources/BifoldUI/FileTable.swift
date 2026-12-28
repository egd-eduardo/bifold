import AppKit
import Quartz
import UniformTypeIdentifiers

@MainActor
enum Icons {
    private static var cache: [String: NSImage] = [:]
    static let link = NSImage(systemSymbolName: "arrowshape.turn.up.right.circle.fill", accessibilityDescription: tr("Link"))!
    static let warning = NSImage(systemSymbolName: "exclamationmark.triangle.fill", accessibilityDescription: tr("Misleading name"))!
    static let up = NSImage(systemSymbolName: "arrow.turn.left.up", accessibilityDescription: tr("Enclosing folder"))!

    /// By type, from a cache, so scrolling never waits for the disk.
    static func icon(for r: Row, in dir: Location) -> NSImage {
        if r.isParent { return up }
        let ext = (r.name as NSString).pathExtension.lowercased()
        if r.isDir {
            // Applications and other bundles have pictures of their own.
            guard !dir.isArchive, !ext.isEmpty, let t = UTType(filenameExtension: ext), t.conforms(to: .package) else { return get("/") { NSWorkspace.shared.icon(for: .folder) } }
            let p = dir.child(r.name).path
            return get(p) { NSWorkspace.shared.icon(forFile: p) }
        }
        return get("." + ext) { NSWorkspace.shared.icon(for: UTType(filenameExtension: ext) ?? .data) }
    }
    private static func get(_ key: String, _ make: () -> NSImage) -> NSImage {
        if let i = cache[key] { return i }
        if cache.count > 2000 { cache.removeAll() }
        let i = make()
        cache[key] = i
        return i
    }
}

@MainActor
protocol FileTableOwner: AnyObject {
    var listing: Listing? { get }
    var isActive: Bool { get }
    func tableGotFocus()
    func cursorMoved()
    func marksChanged()
    func typed(_ s: String)
    func openCursorItem()
    func perform(_ c: Command) -> Bool
    func perform(_ a: Addon)
    func targetURLs() -> [URL]
    func drop(_ urls: [URL], on row: Int?, move: Bool)
    func dropFolder(_ row: Int?) -> String?
    func menu(forRow row: Int) -> NSMenu
}

/// The cursor is the table's selected row; marks are kept by the engine. That
/// split is what lets the keyboard walk around without losing a selection.
final class FileTable: NSTableView, QLPreviewPanelDataSource, QLPreviewPanelDelegate {
    weak var owner: FileTableOwner?
    private var previews: [URL] = []

    override var acceptsFirstResponder: Bool { true }
    override func becomeFirstResponder() -> Bool {
        owner?.tableGotFocus()
        DispatchQueue.main.async { self.updatePreview() }
        return super.becomeFirstResponder()
    }
    func moveCursor(to row: Int) {
        guard row >= 0, row < numberOfRows else { return }
        selectRowIndexes([row], byExtendingSelection: false)
        scrollRowToVisible(row)
        owner?.cursorMoved()
    }
    func redrawRows() {
        enumerateAvailableRowViews { v, row in
            (v as? FileRowView)?.update(self, row)
            v.needsDisplay = true
        }
        reloadData(forRowIndexes: IndexSet(integersIn: Range(rows(in: visibleRect)) ?? 0..<0), columnIndexes: IndexSet(integersIn: 0..<numberOfColumns))
    }

    // MARK: Keyboard

    override func keyDown(with e: NSEvent) {
        let s = Shortcut(event: e)
        let mods = s.flags
        if mods.isSubset(of: [.shift]), let step = step(s.key) { return walk(step, marking: mods.contains(.shift)) }
        if let c = Command.lookup(s), owner?.perform(c) == true { return }
        if let a = Addon.lookup(s) { return owner?.perform(a) ?? () }
        if mods.isSubset(of: [.shift]), let t = e.characters, let c = t.unicodeScalars.first, !CharacterSet.controlCharacters.contains(c), c.value < 0xF700 {
            owner?.typed(t)
            return
        }
        if s.key == "escape" { owner?.typed("") }
    }
    private func step(_ key: String) -> Int? {
        let page = max(1, Int(visibleRect.height / (rowHeight + intercellSpacing.height)) - 1)
        return ["up": -1, "down": 1, "pageup": -page, "pagedown": page, "home": -numberOfRows, "end": numberOfRows][key]
    }
    private func walk(_ by: Int, marking: Bool) {
        let from = max(0, selectedRow)
        let to = min(max(0, from + by), numberOfRows - 1)
        if marking, let l = owner?.listing {
            // Like Total Commander: marks what the cursor leaves behind.
            let on = !(l[from]?.selected ?? false)
            let last = abs(by) == 1 ? from : to
            for r in min(from, last)...max(from, last) { l.select(r, on) }
            owner?.marksChanged()
        }
        moveCursor(to: to)
    }

    // MARK: Mouse

    override func mouseDown(with e: NSEvent) {
        window?.makeFirstResponder(self)
        guard let l = owner?.listing else { return }
        let r = row(at: convert(e.locationInWindow, from: nil))
        guard r >= 0 else {
            if e.modifierFlags.isDisjoint(with: [.command, .shift]) { clearMarks() }
            return
        }
        let wasMarked = l[r]?.selected ?? false
        if e.modifierFlags.contains(.command) {
            let c = selectedRow
            // A first ⌘-click extends the highlighted item, as in Finder.
            if l.selected.isEmpty, c >= 0, c != r { l.select(c, true) }
            l.select(r, !wasMarked)
            owner?.marksChanged()
        } else if e.modifierFlags.contains(.shift) {
            for i in min(max(0, selectedRow), r)...max(max(0, selectedRow), r) { l.select(i, true) }
            owner?.marksChanged()
        } else if !wasMarked {
            clearMarks()
        }
        moveCursor(to: r)
        if e.clickCount == 2, e.modifierFlags.isDisjoint(with: [.command, .shift]) {
            owner?.openCursorItem()
            return
        }
        while let n = window?.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if n.type == .leftMouseUp {
                if wasMarked, e.modifierFlags.isDisjoint(with: [.command, .shift]) { clearMarks() }
                return
            }
            if hypot(n.locationInWindow.x - e.locationInWindow.x, n.locationInWindow.y - e.locationInWindow.y) > 4 { return drag(e) }
        }
    }
    private func clearMarks() {
        guard let l = owner?.listing, !l.selected.isEmpty else { return }
        _ = try? l.call("select_all", ["on": false])
        owner?.marksChanged()
    }
    private func drag(_ e: NSEvent) {
        let urls = owner?.targetURLs() ?? []
        guard !urls.isEmpty else { return }
        let at = convert(e.locationInWindow, from: nil)
        beginDraggingSession(with: urls.enumerated().map { i, u in
            let d = NSDraggingItem(pasteboardWriter: u as NSURL)
            d.setDraggingFrame(.init(x: at.x + CGFloat(min(i, 5)) * 4, y: at.y - 16 + CGFloat(min(i, 5)) * 4, width: 32, height: 32), contents: i < 6 ? NSWorkspace.shared.icon(forFile: u.path) : nil)
            return d
        }, event: e, source: self).draggingFormation = .pile
    }
    override func draggingSession(_: NSDraggingSession, sourceOperationMaskFor _: NSDraggingContext) -> NSDragOperation { [.copy, .move, .link, .generic] }
    override func draggingSession(_: NSDraggingSession, endedAt _: NSPoint, operation _: NSDragOperation) { _ = owner?.perform(.refresh) }

    override func menu(for e: NSEvent) -> NSMenu? {
        window?.makeFirstResponder(self)
        let r = row(at: convert(e.locationInWindow, from: nil))
        if r >= 0 {
            if owner?.listing?[r]?.selected == false { clearMarks() }
            moveCursor(to: r)
        }
        return owner?.menu(forRow: r)
    }

    // MARK: Standard Edit menu

    @objc func copy(_: Any?) {
        let urls = owner?.targetURLs() ?? []
        guard !urls.isEmpty else { return NSSound.beep() }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects(urls as [NSURL])
    }
    @objc func paste(_: Any?) { pasteFiles(move: false) }
    /// ⌥⌘V moves, as in Finder.
    @objc func pasteAndMove(_: Any?) { pasteFiles(move: true) }
    private func pasteFiles(move: Bool) {
        let urls = NSPasteboard.general.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        if urls.isEmpty { NSSound.beep() } else { owner?.drop(urls, on: nil, move: move) }
    }
    override func selectAll(_: Any?) { _ = owner?.perform(.markAll) }

    // MARK: Quick Look

    override func acceptsPreviewPanelControl(_: QLPreviewPanel!) -> Bool { true }
    override func beginPreviewPanelControl(_ p: QLPreviewPanel!) {
        p.dataSource = self
        p.delegate = self
        updatePreview()
    }
    override func endPreviewPanelControl(_ p: QLPreviewPanel!) { if p.dataSource === self { p.dataSource = nil } }
    func updatePreview() {
        previews = owner?.targetURLs() ?? []
        guard QLPreviewPanel.sharedPreviewPanelExists(), let q = QLPreviewPanel.shared(), q.isVisible else { return }
        // The system does not notice by itself that the other panel has the keyboard now.
        if q.dataSource !== self, window?.firstResponder === self {
            q.updateController()
            // It asks the window in front, which can be the preview itself.
            if q.dataSource !== self { beginPreviewPanelControl(q) }
        }
        if q.dataSource === self { q.reloadData() }
    }
    nonisolated func numberOfPreviewItems(in _: QLPreviewPanel!) -> Int { MainActor.assumeIsolated { previews.count } }
    nonisolated func previewPanel(_: QLPreviewPanel!, previewItemAt i: Int) -> QLPreviewItem! { MainActor.assumeIsolated { previews[i] as NSURL } }
    nonisolated func previewPanel(_: QLPreviewPanel!, handle e: NSEvent!) -> Bool {
        MainActor.assumeIsolated {
            guard e.type == .keyDown else { return false }
            let k = Shortcut(event: e).key
            guard k == "up" || k == "down" else { return false }
            keyDown(with: e)
            return true
        }
    }
}

final class FileRowView: NSTableRowView {
    private var marked = false, cursor = false, active = false, odd = false
    func update(_ t: FileTable, _ row: Int) {
        (marked, cursor, active, odd) = (t.owner?.listing?[row]?.selected ?? false, t.selectedRow == row, t.owner?.isActive ?? false, row % 2 == 1)
        for v in subviews { (v as? FileCell)?.tint(cursor: cursor, active: active) }
    }
    override var isEmphasized: Bool { get { false } set {} }
    override func drawSelection(in _: NSRect) {}
    override func drawBackground(in r: NSRect) {
        if let c = Look.now.shown {
            // Marks are told by the colour of the text, so that the cursor stays plain.
            (cursor ? active ? c.cursor : c.idle : odd ? c.band : c.back).setFill()
            return bounds.fill()
        }
        super.drawBackground(in: r)
        let box = NSBezierPath(roundedRect: bounds.insetBy(dx: 4, dy: 0.5), xRadius: 5, yRadius: 5)
        if marked {
            NSColor.controlAccentColor.withAlphaComponent(active ? 0.24 : 0.14).setFill()
            box.fill()
        }
        guard cursor else { return }
        if active {
            NSColor.controlAccentColor.withAlphaComponent(marked ? 0.30 : 0.16).setFill()
            box.fill()
        }
        (active ? NSColor.controlAccentColor : .tertiaryLabelColor).setStroke()
        let line = NSBezierPath(roundedRect: bounds.insetBy(dx: 4.75, dy: 1.25), xRadius: 4.5, yRadius: 4.5)
        line.lineWidth = 1.5
        line.stroke()
    }
}

final class FileCell: NSTableCellView {
    private let picture = NSImageView()
    private let badge = NSImageView()
    private let text = label("")
    private var isMarked = false, isDim = false, isOdd = false
    init(id: NSUserInterfaceItemIdentifier, withIcon: Bool, right: Bool) {
        super.init(frame: .zero)
        identifier = id
        textField = text
        text.alignment = right ? .right : .left
        text.translatesAutoresizingMaskIntoConstraints = false
        addSubview(text)
        var c = [text.centerYAnchor.constraint(equalTo: centerYAnchor), text.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -4)]
        if withIcon {
            imageView = picture
            picture.imageScaling = .scaleProportionallyDown
            badge.image = Icons.link
            badge.contentTintColor = .secondaryLabelColor
            for v in [picture, badge] {
                v.translatesAutoresizingMaskIntoConstraints = false
                addSubview(v)
            }
            c += [
                picture.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6), picture.centerYAnchor.constraint(equalTo: centerYAnchor),
                picture.widthAnchor.constraint(equalToConstant: 18), picture.heightAnchor.constraint(equalToConstant: 18),
                badge.trailingAnchor.constraint(equalTo: picture.trailingAnchor, constant: 3), badge.bottomAnchor.constraint(equalTo: picture.bottomAnchor, constant: 1),
                badge.widthAnchor.constraint(equalToConstant: 10), badge.heightAnchor.constraint(equalToConstant: 10),
                text.leadingAnchor.constraint(equalTo: picture.trailingAnchor, constant: 7),
            ]
        } else {
            c.append(text.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 4))
        }
        NSLayoutConstraint.activate(c)
    }
    required init?(coder: NSCoder) { nil }
    func set(_ s: String, icon: NSImage?, link: Bool, dim: Bool, secondary: Bool, size: CGFloat, warning: String? = nil, marked: Bool = false, cursor: Bool = false, active: Bool = false) {
        text.stringValue = s
        text.font = Look.font(secondary ? size - 1 : size, digits: secondary)
        text.textColor = secondary ? .secondaryLabelColor : dim ? .tertiaryLabelColor : .labelColor
        picture.image = icon
        picture.contentTintColor = .secondaryLabelColor
        picture.alphaValue = dim ? 0.55 : 1
        badge.isHidden = !link && warning == nil
        badge.image = warning == nil ? Icons.link : Icons.warning
        badge.contentTintColor = warning == nil ? .secondaryLabelColor : .systemRed
        if warning != nil { text.textColor = .systemRed }
        toolTip = warning
        (isMarked, isDim, isOdd) = (marked, dim, warning != nil)
        tint(cursor: cursor, active: active)
    }
    /// With colours of the person's own, the text has to fit what is behind it.
    func tint(cursor: Bool, active: Bool) {
        guard let c = Look.now.shown else { return }
        text.textColor = cursor ? active ? isMarked ? c.markedOnCursor : c.onCursor : isMarked ? c.markedOnIdle : c.onIdle
            : isMarked ? c.marked : isOdd ? c.odd : isDim ? c.faint : c.text
        picture.contentTintColor = text.textColor
        badge.contentTintColor = isOdd ? c.odd : text.textColor
    }
}

func permissions(_ m: UInt32) -> String {
    guard m != 0 else { return "" }
    return (0..<9).map { m & (0o400 >> UInt32($0)) != 0 ? ["r", "w", "x"][$0 % 3] : "-" }.joined()
}
