import AppKit

/// The help behind F1: topics on the left, the steps on the right.
@MainActor
final class HelpWindow: ToolWindow, NSSearchFieldDelegate {
    private(set) static var current: HelpWindow?
    let search = NSSearchField(), text = NSTextView()
    let table = TextTable([.init(title: tr("Topic"), width: 215)])
    private(set) lazy var watch = ActionButton(tr("Watch in the Video")) { [weak self] in self?.topic.flatMap { $0["video"] as? String }.map(HelpWindow.browse) }
    private let all: [JSON]
    private var shown: [Int] = []
    /// Tests open nothing.
    static var browse: (String) -> Void = { s in URL(string: s).map { _ = NSWorkspace.shared.open($0) } }

    static func show() {
        if current == nil { current = HelpWindow() }
        current?.present()
        current.map { _ = $0.window.makeFirstResponder($0.search) }
    }
    private init() {
        let help = (try? Engine.call("help")) as? JSON ?? [:]
        all = help["topics"] as? [JSON] ?? []
        let v = NSView()
        super.init(tr("Bifold Help"), size: .init(width: 820, height: 560), content: v)
        search.placeholderString = tr("Search the help")
        search.setAccessibilityLabel(tr("Search the help"))
        search.delegate = self
        table.table.allowsMultipleSelection = false
        table.table.headerView = nil
        table.hasHorizontalScroller = false
        table.text = { [weak self] r, _ in self.flatMap { $0.shown[safe: r].flatMap { i in self?.all[i]["title"] as? String } } ?? "" }
        table.selected = { [weak self] in self?.fill() }
        text.isEditable = false
        text.textContainerInset = .init(width: 14, height: 12)
        text.isVerticallyResizable = true
        text.autoresizingMask = [.width]
        text.usesFindBar = true
        let page = NSScrollView()
        page.documentView = text
        page.hasVerticalScroller = true
        page.borderType = .bezelBorder
        let left = stack([search, table], .vertical, spacing: 10)
        for x in [search, table] { x.widthAnchor.constraint(equalTo: left.widthAnchor).isActive = true }
        left.widthAnchor.constraint(equalToConstant: 240).isActive = true
        let both = stack([left, page], spacing: 12, align: .top)
        let gap = NSView()
        gap.setContentHuggingPriority(.init(1), for: .horizontal)
        let keys = ActionButton(tr("Keyboard Shortcuts")) { SettingsWindow.show(tab: "Shortcuts") }
        let film = ActionButton(tr("Watch the Overview")) { (help["overview"] as? String).map(HelpWindow.browse) }
        film.isHidden = !(help["overview"] is String)
        watch.keyEquivalent = "\r"
        let whole = stack([both, stack([keys, gap, film, watch])], .vertical, spacing: 12)
        v.fill(whole)
        for x in whole.arrangedSubviews { x.widthAnchor.constraint(equalTo: whole.widthAnchor).isActive = true }
        for x in [left, page] { x.heightAnchor.constraint(equalTo: both.heightAnchor).isActive = true }
        filter()
    }
    override func closing() { HelpWindow.current = nil }

    private var topic: JSON? { shown[safe: table.table.selectedRow].map { all[$0] } }
    private func filter() {
        shown = ((try? Engine.call("find_help", ["typed": search.stringValue])) as? [NSNumber] ?? []).map(\.intValue)
        table.rows = shown.count
        table.table.selectRowIndexes(shown.isEmpty ? [] : [0], byExtendingSelection: false)
        fill()
    }
    private func fill() {
        let out = NSMutableAttributedString()
        func add(_ s: String, _ size: CGFloat = 13, _ weight: NSFont.Weight = .regular, _ colour: NSColor = .labelColor, after: CGFloat = 9, indent: CGFloat = 0) {
            let p = NSMutableParagraphStyle()
            (p.paragraphSpacing, p.lineSpacing, p.headIndent, p.tabStops) = (after, 2, indent, [NSTextTab(textAlignment: .left, location: max(indent, 1))])
            out.append(.init(string: s + "\n", attributes: [.font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: colour, .paragraphStyle: p]))
        }
        watch.isHidden = !(topic?["video"] is String)
        if let topic {
            add(topic["title"] as? String ?? "", 19, .semibold, after: 12)
            let steps = topic["steps"] as? [String] ?? []
            for (i, s) in steps.enumerated() { add("•\t" + s, after: i == steps.count - 1 ? 18 : 9, indent: 14) }
            // As they are set now, not as they came
            for c in (topic["commands"] as? [String] ?? []).compactMap(Command.init) {
                let keys = c.shortcuts.map(\.display).joined(separator: "   ")
                add(c.title.replacingOccurrences(of: "…", with: "") + (keys.isEmpty ? "" : "\t" + keys), 12, .regular, .secondaryLabelColor, after: 3, indent: 260)
            }
        } else { add(tr("Nothing found. Try another word."), 13, .regular, .secondaryLabelColor) }
        text.textStorage?.setAttributedString(out)
        text.scroll(.zero)
    }
    func controlTextDidChange(_: Notification) { filter() }
    /// The arrow keys choose a topic while typing.
    func control(_: NSControl, textView _: NSTextView, doCommandBy s: Selector) -> Bool {
        let step = s == #selector(NSResponder.moveDown(_:)) ? 1 : s == #selector(NSResponder.moveUp(_:)) ? -1 : 0
        if step != 0, !shown.isEmpty {
            let r = min(max(table.table.selectedRow + step, 0), shown.count - 1)
            table.table.selectRowIndexes([r], byExtendingSelection: false)
            table.table.scrollRowToVisible(r)
            return true
        }
        if s == #selector(NSResponder.cancelOperation(_:)), search.stringValue.isEmpty {
            window.performClose(nil)
            return true
        }
        return false
    }
}
