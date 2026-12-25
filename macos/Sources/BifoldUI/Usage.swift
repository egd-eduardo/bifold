import AppKit

/// A folder with the space it takes, from the engine.
@MainActor
final class UsageNode {
    let name: String, dir: Bool, unreadable: Int
    private(set) var size: Int64, files: Int
    private(set) var items: [UsageNode] = []
    let restSize: Int64, restCount: Int
    private(set) weak var parent: UsageNode?
    init(_ j: JSON, _ parent: UsageNode? = nil) {
        func n(_ k: String) -> Int64 { (j[k] as? NSNumber)?.int64Value ?? 0 }
        name = j["name"] as? String ?? ""
        dir = j["dir"] as? Bool ?? false
        (size, files, unreadable, restSize, restCount) = (n("size"), Int(n("files")), Int(n("unreadable")), n("rest_size"), Int(n("rest_count")))
        self.parent = parent
        items = (j["items"] as? [JSON] ?? []).map { UsageNode($0, self) }
    }
    var path: String { parent.map { ($0.path as NSString).appendingPathComponent(name) } ?? name }
    func remove() {
        var up = parent
        up?.items.removeAll { $0 === self }
        while let p = up {
            p.size -= size
            p.files -= files
            up = p.parent
        }
    }
}

/// Rectangles whose areas are proportional to what they stand for.
enum Treemap {
    /// `sizes` must be sorted, largest first.
    static func layout(_ sizes: [Double], in r: CGRect) -> [CGRect] {
        var out: [CGRect] = [], room = r, i = 0
        let total = sizes.reduce(0, +)
        guard total > 0, r.width > 0, r.height > 0 else { return sizes.map { _ in .zero } }
        let scale = Double(r.width * r.height) / total
        while i < sizes.count {
            let side = Double(min(room.width, room.height))
            guard side > 0.5 else { break }
            // Take items into this strip for as long as that makes them squarer.
            var j = i, sum = 0.0, best = Double.infinity
            while j < sizes.count {
                let s = sum + sizes[j] * scale, large = sizes[i] * scale, small = max(sizes[j] * scale, 1e-9)
                let worst = max(side * side * large / (s * s), s * s / (side * side * small))
                if worst > best { break }
                (best, sum, j) = (worst, s, j + 1)
            }
            let depth = sum / side, wide = room.width >= room.height
            var at = wide ? room.minY : room.minX
            for k in i ..< j {
                let len = sizes[k] * scale / depth
                out.append(wide ? .init(x: room.minX, y: at, width: depth, height: len) : .init(x: at, y: room.minY, width: len, height: depth))
                at += len
            }
            room = wide ? .init(x: room.minX + depth, y: room.minY, width: max(0, room.width - depth), height: room.height) : .init(x: room.minX, y: room.minY + depth, width: room.width, height: max(0, room.height - depth))
            i = j
        }
        return out + Array(repeating: .zero, count: sizes.count - out.count)
    }
}

/// The folder as a picture: the larger an area, the more space it takes.
@MainActor
final class TreemapView: NSView {
    var node: UsageNode? { didSet { needsLayout = true; needsDisplay = true } }
    var selected: UsageNode? { didSet { needsDisplay = true } }
    var select: (UsageNode) -> Void = { _ in }, open: (UsageNode) -> Void = { _ in }
    private(set) var areas: [(UsageNode, NSRect)] = []
    private var inner: [(NSRect, NSColor)] = []
    override var isFlipped: Bool { true }

    static func color(_ i: Int) -> NSColor {
        let hues: [CGFloat] = [0.59, 0.09, 0.37, 0.76, 0.98, 0.50, 0.14, 0.68]
        return i < 0 ? .systemGray : NSColor(hue: hues[i % hues.count], saturation: 0.62, brightness: 0.80, alpha: 1)
    }
    override func layout() {
        super.layout()
        (areas, inner) = ([], [])
        removeAllToolTips()
        guard let node else { return }
        let rects = Treemap.layout(node.items.map { Double($0.size) } + [Double(node.restSize)], in: bounds)
        for (i, (n, r)) in zip(node.items, rects).enumerated() where r.width > 1 && r.height > 1 {
            areas.append((n, r))
            addToolTip(r, owner: self, userData: nil)
            add(n, r, Self.color(i), 0)
        }
        if let r = rects.last, r.width > 1 { inner.append((r, .quaternaryLabelColor)) }
    }
    private func add(_ n: UsageNode, _ r: NSRect, _ c: NSColor, _ depth: Int) {
        inner.append((r, c))
        let title: CGFloat = depth == 0 ? 18 : 0
        let room = NSRect(x: r.minX + 2, y: r.minY + 2 + title, width: r.width - 4, height: r.height - 4 - title)
        guard depth < 3, room.width > 24, room.height > 18, !n.items.isEmpty else { return }
        let rects = Treemap.layout(n.items.map { Double($0.size) } + [Double(n.restSize)], in: room)
        for (k, (x, q)) in zip(n.items, rects).enumerated() where q.width > 4 && q.height > 4 {
            add(x, q, c.blended(withFraction: k % 2 == 0 ? 0.16 : 0.26, of: depth % 2 == 0 ? .white : .black) ?? c, depth + 1)
        }
    }
    override func draw(_: NSRect) {
        NSColor.controlBackgroundColor.setFill()
        bounds.fill()
        for (r, c) in inner {
            c.setFill()
            NSBezierPath(roundedRect: r.insetBy(dx: 0.75, dy: 0.75), xRadius: 2.5, yRadius: 2.5).fill()
        }
        let shade = NSShadow()
        shade.shadowColor = .black.withAlphaComponent(0.55)
        shade.shadowBlurRadius = 2
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        for (n, r) in areas {
            if r.width > 46, r.height > 20 {
                ("\(n.name)  \(bytes(n.size))" as NSString).draw(in: .init(x: r.minX + 6, y: r.minY + 3, width: r.width - 10, height: 16), withAttributes: [.font: NSFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: NSColor.white, .shadow: shade, .paragraphStyle: style])
            }
            if n === selected {
                NSColor.labelColor.setStroke()
                let b = NSBezierPath(roundedRect: r.insetBy(dx: 1.5, dy: 1.5), xRadius: 3, yRadius: 3)
                b.lineWidth = 3
                b.stroke()
            }
        }
    }
    @objc func view(_: NSView, stringForToolTip _: NSView.ToolTipTag, point p: NSPoint, userData _: UnsafeMutableRawPointer?) -> String {
        areas.first { $0.1.contains(p) }.map { "\($0.0.name)\n\(bytes($0.0.size)), \(count($0.0.files, "file"))" } ?? ""
    }
    override func mouseDown(with e: NSEvent) {
        let p = convert(e.locationInWindow, from: nil)
        guard let n = areas.first(where: { $0.1.contains(p) })?.0 else { return }
        if e.clickCount == 2 { open(n) } else { select(n) }
    }
}

/// Tools › Show What Takes Up Space.
@MainActor
final class UsageWindow: ToolWindow {
    private unowned let main: MainWindow
    let table = TextTable([.init(title: "", width: 12), .init(title: tr("Name"), width: 176), .init(title: tr("Size"), width: 78, right: true), .init(title: tr("Share"), width: 60, right: true)])
    let map = TreemapView()
    private let status = label(tr("Adding up…"), size: 12, color: .secondaryLabelColor), title = label("", size: 13, weight: .semibold)
    private let up: ActionButton, show: ActionButton, trash: ActionButton
    /// Everything found; nodes know their parents only weakly.
    private var root: UsageNode?
    private(set) var node: UsageNode?
    private var job: Job?

    init(_ root: String, _ m: MainWindow) {
        main = m
        var go: () -> Void = {}, reveal: () -> Void = {}, remove: () -> Void = {}
        up = ActionButton(tr("Enclosing Folder"), symbol: "arrow.up") { go() }
        show = ActionButton(tr("Show in Panel")) { reveal() }
        trash = ActionButton(tr("Move to Trash…")) { remove() }
        let v = NSView()
        super.init(tr("Space used by “{}”", Location(root).name), size: .init(width: 980, height: 600), content: v)
        go = { [weak self] in self?.node?.parent.map { self?.enter($0) } }
        reveal = { [weak self] in self?.reveal() }
        remove = { [weak self] in self?.moveToTrash() }
        title.lineBreakMode = .byTruncatingMiddle
        title.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        status.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        status.lineBreakMode = .byTruncatingMiddle
        let middle = stack([table, map], spacing: 12), gap = NSView(), gap2 = NSView()
        for g in [gap, gap2] { g.setContentHuggingPriority(.init(1), for: .horizontal) }
        let rows = [stack([up, title, gap]), middle, stack([status, gap2, show, trash])], all = stack(rows, .vertical, spacing: 12)
        rows.forEach { $0.wide(all) }
        v.fill(all)
        table.widthAnchor.constraint(equalToConstant: 376).isActive = true
        middle.setContentHuggingPriority(.init(1), for: .vertical)
        for x in [table, map] { x.heightAnchor.constraint(equalTo: middle.heightAnchor).isActive = true }
        table.table.usesAlternatingRowBackgroundColors = false
        table.table.allowsMultipleSelection = false
        table.text = { [weak self] r, c in
            guard let n = self?.node else { return "" }
            let i = n.items[safe: r], size = i?.size ?? n.restSize
            return ["■", i?.name ?? count(n.restCount, "smaller item"), bytes(size), n.size > 0 ? String(format: "%.0f %%", Double(size) / Double(n.size) * 100) : ""][c]
        }
        table.color = { [weak self] r, c in
            let known = r < self?.node?.items.count ?? 0
            return c == 0 ? TreemapView.color(known ? r : -1) : known ? .labelColor : .secondaryLabelColor
        }
        table.open = { [weak self] r in self?.node?.items[safe: r].map { self?.open($0) } }
        map.select = { [weak self] n in
            guard let self, let i = node?.items.firstIndex(where: { $0 === n }) else { return }
            table.table.selectRowIndexes([i], byExtendingSelection: false)
            table.table.scrollRowToVisible(i)
            window.makeFirstResponder(table.table)
        }
        map.open = { [weak self] in self?.open($0) }
        NotificationCenter.default.addObserver(self, selector: #selector(changed), name: NSTableView.selectionDidChangeNotification, object: table.table)
        changed()
        title.stringValue = root
        up.isEnabled = false
        job = Job("usage", ["path": root]) { [weak self] r in
            guard let self else { return }
            job = nil
            switch r {
            case .success(let v):
                let all = UsageNode(v as? JSON ?? [:])
                self.root = all
                enter(all)
            case .failure(let e): status.stringValue = e.message
            }
        }
        job?.onProgress = { [weak self] p in if self?.job != nil { self?.status.stringValue = tr("Adding up… {}, {}", count(Int(p.itemsDone), "file"), bytes(Int64(p.bytesDone))) } }
    }
    var chosen: UsageNode? { node?.items[safe: table.table.selectedRow] }
    @objc private func changed() {
        map.selected = chosen
        show.isEnabled = chosen != nil
        trash.isEnabled = chosen != nil
    }
    func open(_ n: UsageNode) { if n.dir, !n.items.isEmpty { enter(n) } else { NSSound.beep() } }
    func enter(_ n: UsageNode) {
        let from = node
        node = n
        map.node = n
        title.stringValue = n.path
        up.isEnabled = n.parent != nil
        table.rows = n.items.count + (n.restCount > 0 ? 1 : 0)
        if let from, let i = n.items.firstIndex(where: { $0 === from }) { table.table.selectRowIndexes([i], byExtendingSelection: false) }
        changed()
        status.stringValue = tr("{} in {}", bytes(n.size), count(n.files, "file")) + (n.unreadable > 0 ? ". " + tr("{} could not be read, so the real total is higher.", count(n.unreadable, "folder")) : "")
    }
    private func reveal() {
        guard let p = chosen?.path else { return NSSound.beep() }
        main.window.makeKeyAndOrderFront(nil)
        main.active.focus()
        main.active.go(Location((p as NSString).deletingLastPathComponent), select: (p as NSString).lastPathComponent)
    }
    private func moveToTrash() {
        guard let n = chosen else { return NSSound.beep() }
        Sheet.show(on: window, tr("Move “{}” to the Trash?", n.name), tr("{}\n\nIt takes {}. The space becomes free when you empty the Trash.", n.path, bytes(n.size)), buttons: [tr("Move to Trash"), tr("Cancel")], symbol: "trash") { [self] in
            guard $0 == 0 else { return }
            OperationManager.shared.run(tr("Move “{}” to Trash", n.name), "delete", ["paths": [n.path], "permanent": false], window: window, retry: nil) { [weak self] _ in
                guard let self, !FileManager.default.fileExists(atPath: n.path) else { return }
                n.remove()
                if let node { enter(node) }
                main.refresh()
            }
        }
    }
    override func closing() { job?.cancel() }
}
