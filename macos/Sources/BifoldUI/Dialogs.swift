import AppKit

// MARK: Small building blocks

@MainActor func label(_ s: String, size: CGFloat = 13, weight: NSFont.Weight = .regular, color: NSColor = .labelColor, wrap: Bool = false) -> NSTextField {
    let t = wrap ? NSTextField(wrappingLabelWithString: s) : NSTextField(labelWithString: s)
    t.font = .systemFont(ofSize: size, weight: weight)
    t.textColor = color
    if !wrap { t.lineBreakMode = .byTruncatingMiddle }
    t.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    return t
}
@MainActor func field(_ s: String = "", _ placeholder: String = "", width: CGFloat = 0) -> NSTextField {
    let t = NSTextField(string: s)
    t.placeholderString = placeholder
    t.lineBreakMode = .byTruncatingHead
    t.cell?.isScrollable = true
    if width > 0 { t.widthAnchor.constraint(equalToConstant: width).isActive = true }
    return t
}
@MainActor func check(_ title: String, _ on: Bool = false) -> NSButton {
    let b = NSButton(checkboxWithTitle: title, target: nil, action: nil)
    b.state = on ? .on : .off
    return b
}
@MainActor func popup(_ items: [(String, String)], _ selected: String) -> NSPopUpButton {
    let p = NSPopUpButton()
    for (id, title) in items {
        p.addItem(withTitle: title)
        p.lastItem?.representedObject = id
    }
    p.selectItem(at: items.firstIndex { $0.0 == selected } ?? 0)
    return p
}
@MainActor func stack(_ views: [NSView], _ o: NSUserInterfaceLayoutOrientation = .horizontal, spacing: CGFloat = 8, align: NSLayoutConstraint.Attribute? = nil) -> NSStackView {
    let s = NSStackView(views: views)
    s.orientation = o
    s.spacing = spacing
    s.alignment = align ?? (o == .horizontal ? .centerY : .leading)
    return s
}
@MainActor func form(_ rows: [(String, NSView)]) -> NSGridView {
    let g = NSGridView(views: rows.map { [label($0.0, color: .secondaryLabelColor), $0.1] })
    g.column(at: 0).xPlacement = .trailing
    g.rowAlignment = .firstBaseline
    g.rowSpacing = 10
    g.columnSpacing = 10
    for i in rows.indices {
        g.cell(atColumnIndex: 0, rowIndex: i).contentView?.setContentHuggingPriority(.required, for: .horizontal)
        g.cell(atColumnIndex: 0, rowIndex: i).contentView?.setContentCompressionResistancePriority(.required, for: .horizontal)
    }
    for (i, r) in rows.enumerated() where r.1 is NSTextField || r.1 is NSStackView {
        g.cell(atColumnIndex: 1, rowIndex: i).xPlacement = .fill
        r.1.setContentHuggingPriority(.init(1), for: .horizontal)
    }
    return g
}
extension NSPopUpButton { var value: String { selectedItem?.representedObject as? String ?? "" } }
extension NSButton { var on: Bool { state == .on } }

final class ActionButton: NSButton {
    var run: () -> Void = {}
    convenience init(_ title: String, symbol: String? = nil, _ run: @escaping () -> Void) {
        self.init(frame: .zero)
        self.title = title
        self.run = run
        bezelStyle = .rounded
        if let symbol {
            image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
            if title.isEmpty { imagePosition = .imageOnly }
        }
        target = self
        action = #selector(fire)
    }
    @objc private func fire() { run() }
}
extension NSView {
    func fill(_ child: NSView, _ inset: NSEdgeInsets = .init()) {
        child.translatesAutoresizingMaskIntoConstraints = false
        addSubview(child)
        NSLayoutConstraint.activate([
            child.leadingAnchor.constraint(equalTo: leadingAnchor, constant: inset.left), child.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -inset.right),
            child.topAnchor.constraint(equalTo: topAnchor, constant: inset.top), child.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -inset.bottom),
        ])
    }
}

func bytes(_ n: Int64) -> String { n.formatted(.byteCount(style: .file).locale(Language.locale)) }
func number(_ n: some BinaryInteger) -> String { Int64(n).formatted(.number.locale(Language.locale)) }
private let dates: DateFormatter = {
    let f = DateFormatter()
    f.locale = Language.locale
    f.dateStyle = .medium
    f.timeStyle = .short
    return f
}()
func date(_ t: Int64) -> String { t == 0 ? "–" : dates.string(from: Date(timeIntervalSince1970: TimeInterval(t))) }
/// “1 item” or “3 items”
func count(_ n: Int, _ one: String) -> String {
    Language.count(n, one)
}

// MARK: Sheets

/// A modal sheet with a title, some content and up to three buttons.
@MainActor
final class Sheet: NSObject {
    let window: NSWindow
    private weak var parent: NSWindow?
    private var done: (Int) -> Void = { _ in }
    static private(set) var current: Sheet?

    /// Buttons run right to left; the first is the default, the last cancels.
    /// `finish` gets the index of the button pressed.
    static func show(on parent: NSWindow, _ title: String, _ message: String = "", content: NSView? = nil, buttons: [String], width: CGFloat = 460,
                     destructive: Bool = false, symbol: String? = nil, focus: NSView? = nil, finish: @escaping (Int) -> Void) {
        let s = Sheet(title, message, content, buttons, width, destructive, symbol)
        s.done = finish
        s.parent = parent
        current = s
        parent.beginSheet(s.window)
        if let focus { s.window.makeFirstResponder(focus) }
    }
    private init(_ title: String, _ message: String, _ content: NSView?, _ buttons: [String], _ width: CGFloat, _ destructive: Bool, _ symbol: String?) {
        window = NSPanel(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: true)
        super.init()
        var text: [NSView] = [label(title, size: 15, weight: .semibold, wrap: true)]
        if !message.isEmpty { text.append(label(message, color: .secondaryLabelColor, wrap: true)) }
        let body = stack(text, .vertical, spacing: 6)
        if let content {
            body.addArrangedSubview(content)
            body.setCustomSpacing(16, after: body.arrangedSubviews[body.arrangedSubviews.count - 2])
            content.widthAnchor.constraint(equalTo: body.widthAnchor).isActive = true
        }
        let bar = stack([])
        bar.addView(NSView(), in: .leading)
        for (i, t) in buttons.enumerated().reversed() {
            let b = ActionButton(t) { [weak self] in self?.end(i) }
            b.controlSize = .large
            if i == 0 {
                b.keyEquivalent = "\r"
                b.hasDestructiveAction = destructive
            } else if i == buttons.count - 1 {
                b.keyEquivalent = "\u{1b}"
            }
            bar.addView(b, in: .trailing)
        }
        var main: NSView = body
        if let symbol, let img = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) {
            let v = NSImageView(image: img)
            v.symbolConfiguration = .init(pointSize: 28, weight: .regular)
            v.contentTintColor = destructive ? .systemRed : .controlAccentColor
            v.setContentHuggingPriority(.required, for: .horizontal)
            main = stack([v, body], spacing: 16, align: .top)
        }
        let all = stack([main, bar], .vertical, spacing: 20)
        main.widthAnchor.constraint(equalTo: all.widthAnchor).isActive = true
        bar.widthAnchor.constraint(equalTo: all.widthAnchor).isActive = true
        let c = NSView()
        c.fill(all, .init(top: 20, left: 20, bottom: 20, right: 20))
        c.widthAnchor.constraint(equalToConstant: width).isActive = true
        window.contentView = c
        window.setAccessibilityLabel(title)
    }
    func end(_ i: Int) {
        window.makeFirstResponder(nil)
        parent?.endSheet(window)
        window.orderOut(nil)
        if Sheet.current === self { Sheet.current = nil }
        done(i)
    }
    static func error(on w: NSWindow, _ title: String, _ e: Error) {
        show(on: w, title, e.localizedDescription, buttons: ["OK"], symbol: "exclamationmark.triangle") { _ in }
    }
    /// Ask for one line of text. `nil` is never delivered; cancelling does nothing.
    static func prompt(on w: NSWindow, _ title: String, _ message: String = "", value: String = "", placeholder: String = "", secure: Bool = false, button: String, then: @escaping (String) -> Void) {
        let f = secure ? NSSecureTextField(string: value) : field(value, placeholder)
        show(on: w, title, message, content: f, buttons: [button, tr("Cancel")], focus: f) { if $0 == 0 { then(f.stringValue) } }
    }
}

// MARK: Tables in tool windows

struct TextColumn {
    let title: String, width: CGFloat
    var right = false
}
/// A plain read-only table backed by a closure.
@MainActor
final class TextTable: NSScrollView, NSTableViewDataSource, NSTableViewDelegate {
    let table = NSTableView()
    var rows = 0 { didSet { table.reloadData() } }
    var text: (Int, Int) -> String = { _, _ in "" }
    var color: (Int, Int) -> NSColor = { _, _ in .labelColor }
    var custom: (Int, Int) -> NSView? = { _, _ in nil }
    var open: (Int) -> Void = { _ in }
    var selected: () -> Void = {}

    convenience init(_ columns: [TextColumn]) {
        self.init(frame: .zero)
        for (i, c) in columns.enumerated() {
            let t = NSTableColumn(identifier: .init("\(i)"))
            t.title = c.title
            t.width = c.width
            t.headerCell.alignment = c.right ? .right : .left
            table.addTableColumn(t)
        }
        right = Set(columns.indices.filter { columns[$0].right })
        table.usesAlternatingRowBackgroundColors = true
        table.rowHeight = 22
        table.allowsMultipleSelection = true
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(opened)
        documentView = table
        hasVerticalScroller = true
        hasHorizontalScroller = true
        borderType = .bezelBorder
    }
    private var right: Set<Int> = []
    @objc private func opened() { if table.clickedRow >= 0 { open(table.clickedRow) } }
    func numberOfRows(in _: NSTableView) -> Int { rows }
    func tableViewSelectionDidChange(_: Notification) { selected() }
    func tableView(_ t: NSTableView, viewFor c: NSTableColumn?, row: Int) -> NSView? {
        guard let c, let i = Int(c.identifier.rawValue) else { return nil }
        if let v = custom(row, i) { return v }
        let cell = t.makeView(withIdentifier: c.identifier, owner: nil) as? NSTableCellView ?? {
            let v = NSTableCellView()
            v.identifier = c.identifier
            let l = label("", size: 12)
            l.alignment = right.contains(i) ? .right : .left
            l.translatesAutoresizingMaskIntoConstraints = false
            v.addSubview(l)
            v.textField = l
            NSLayoutConstraint.activate([
                l.leadingAnchor.constraint(equalTo: v.leadingAnchor), l.trailingAnchor.constraint(equalTo: v.trailingAnchor),
                l.centerYAnchor.constraint(equalTo: v.centerYAnchor),
            ])
            return v
        }()
        cell.textField?.stringValue = text(row, i)
        cell.textField?.textColor = color(row, i)
        cell.toolTip = text(row, i)
        return cell
    }
}

/// Windows for tools. Kept alive while open, released when closed.
@MainActor
class ToolWindow: NSObject, NSWindowDelegate {
    private static var open: [ToolWindow] = []
    let window: NSWindow
    init(_ title: String, size: NSSize, content: NSView) {
        window = NSWindow(contentRect: .init(origin: .zero, size: size), styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: true)
        super.init()
        window.title = title
        window.isReleasedWhenClosed = false
        window.tabbingMode = .disallowed
        window.delegate = self
        let v = NSView()
        v.fill(content, .init(top: 16, left: 16, bottom: 16, right: 16))
        window.contentView = v
        window.setContentSize(size)
        window.minSize = .init(width: min(size.width, 480), height: min(size.height, 260))
        window.center()
        ToolWindow.open.append(self)
    }
    func present() { window.makeKeyAndOrderFront(nil) }
    func closing() {}
    func windowWillClose(_: Notification) {
        closing()
        ToolWindow.open.removeAll { $0 === self }
    }
}
