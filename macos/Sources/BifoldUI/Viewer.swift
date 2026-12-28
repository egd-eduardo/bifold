import AppKit
import Quartz

/// Text, hexadecimal and system previews. Large files load as you scroll.
@MainActor
final class Viewer: ToolWindow, NSToolbarDelegate {
    private let path: String
    private let scroll = NSTextView.scrollableTextView()
    private var text: NSTextView { scroll.documentView as! NSTextView }
    private let info = label("", size: 11, color: .secondaryLabelColor)
    private let host = NSView()
    private lazy var preview = QLPreviewView(frame: .zero, style: .normal)!
    private let mode = NSSegmentedControl(labels: [tr("Text"), tr("Hex"), tr("Preview")], trackingMode: .selectOne, target: nil, action: nil)
    private let encoding = popup([("", tr("Automatic")), ("utf-8", "UTF-8"), ("windows-1252", tr("Western (Windows)")), ("iso-8859-2", tr("Central European")), ("windows-1251", tr("Cyrillic")), ("utf-16le", "UTF-16 LE"),
                                  ("utf-16be", "UTF-16 BE"), ("shift_jis", tr("Japanese (Shift JIS)")), ("euc-kr", tr("Korean")), ("gb18030", tr("Chinese (GB18030)")), ("big5", tr("Chinese (Big5)"))], "")
    private let wrap = check(tr("Wrap lines"), true)
    private var next: Int64 = 0, size: Int64 = 0, loading = false

    static func show(_ path: String) { Viewer(path).present() }
    private static let texts: Set<String> = ["txt", "log", "ini", "xml", "json", "csv", "html", "htm", "md", "yml", "yaml", "toml", "conf", "cfg", "plist", "sh", "py", "js", "ts", "css", "c", "h", "cpp", "rs", "swift", "go", "java", "rb", "sql", "svg"]

    init(_ path: String) {
        self.path = path
        let v = NSView()
        super.init((path as NSString).lastPathComponent, size: .init(width: 860, height: 640), content: v)
        window.representedURL = URL(fileURLWithPath: path)
        let gap = NSView()
        let bar = stack([mode, encoding, wrap, gap, info], spacing: 12)
        gap.setContentHuggingPriority(.init(1), for: .horizontal)
        let all = stack([bar, host], .vertical, spacing: 10)
        for x in [bar, host] as [NSView] { x.widthAnchor.constraint(equalTo: all.widthAnchor).isActive = true }
        v.fill(all)
        host.setContentHuggingPriority(.init(1), for: .vertical)
        for (c, s) in [(mode, #selector(changed)), (encoding, #selector(changed)), (wrap, #selector(rewrap))] as [(NSControl, Selector)] { (c.target, c.action) = (self, s) }
        text.isEditable = false
        text.isRichText = false
        text.usesFindBar = true
        text.isIncrementalSearchingEnabled = true
        dress()
        NotificationCenter.default.addObserver(self, selector: #selector(dress), name: Store.changed, object: nil)
        text.textContainerInset = .init(width: 8, height: 8)
        text.setAccessibilityLabel(tr("File content"))
        scroll.borderType = .bezelBorder
        scroll.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: scroll.contentView)

        let probe = (try? Engine.call("probe", ["path": path])) as? JSON
        let binary = probe?["binary"] as? Bool ?? true
        // Documents and pictures look best in the system's own preview.
        let isText = Self.texts.contains((path as NSString).pathExtension.lowercased()) || !binary && !(path as NSString).pathExtension.lowercased().hasSuffix("pdf")
        mode.selectedSegment = isText && !binary ? 0 : Self.hasPreview(path) ? 2 : 1
        changed()
    }
    static func hasPreview(_ p: String) -> Bool {
        guard let t = try? URL(fileURLWithPath: p).resourceValues(forKeys: [.contentTypeKey]).contentType else { return false }
        return [.image, .pdf, .audiovisualContent, .presentation, .spreadsheet, .font, .rtf, .threeDContent].contains { t.conforms(to: $0) } || ["docx", "doc", "pages", "numbers", "key", "epub"].contains((p as NSString).pathExtension.lowercased())
    }
    @objc private func dress() { Look.dress(text, 12) }
    @objc private func changed() {
        host.subviews.forEach { $0.removeFromSuperview() }
        encoding.isEnabled = mode.selectedSegment == 0
        wrap.isEnabled = mode.selectedSegment == 0
        if mode.selectedSegment == 2 {
            host.fill(preview)
            preview.previewItem = URL(fileURLWithPath: path) as NSURL
            info.stringValue = bytes((try? FileManager.default.attributesOfItem(atPath: path)[.size] as? Int64) ?? 0)
            return
        }
        host.fill(scroll)
        text.string = ""
        next = 0
        rewrap()
        more()
        text.scrollToBeginningOfDocument(nil)
        window.makeFirstResponder(text)
    }
    @objc private func rewrap() {
        let on = wrap.on && mode.selectedSegment == 0
        let big = CGFloat.greatestFiniteMagnitude
        scroll.hasHorizontalScroller = !on
        text.isHorizontallyResizable = !on
        text.maxSize = .init(width: big, height: big)
        text.textContainer?.widthTracksTextView = on
        text.textContainer?.containerSize = .init(width: on ? scroll.contentSize.width : big, height: big)
        if on { text.setFrameSize(.init(width: scroll.contentSize.width, height: text.frame.height)) }
    }
    private func more() {
        guard !loading else { return }
        loading = true
        defer { loading = false }
        do {
            let hex = mode.selectedSegment == 1
            var a: JSON = ["path": path, "offset": next]
            if hex { a["rows"] = 8192 } else {
                a["max"] = 512 * 1024
                if !encoding.value.isEmpty { a["encoding"] = encoding.value }
            }
            guard let p = try Engine.call(hex ? "hex" : "text", a) as? JSON else { return }
            text.textStorage?.append(NSAttributedString(string: p["text"] as? String ?? "", attributes: [.font: text.font ?? .monospacedSystemFont(ofSize: 12, weight: .regular), .foregroundColor: Look.now.shown?.text ?? .textColor]))
            next = (p["next"] as? NSNumber)?.int64Value ?? 0
            size = (p["size"] as? NSNumber)?.int64Value ?? 0
            info.stringValue = (hex ? "" : "\(p["encoding"] as? String ?? "") · ") + bytes(size) + (next < size ? " · " + tr("{}% loaded", next * 100 / max(size, 1)) : "")
        } catch {
            text.string = error.localizedDescription
            (next, size) = (0, 0)
        }
    }
    @objc private func scrolled() {
        guard next < size, let d = scroll.documentView, scroll.contentView.bounds.maxY > d.frame.height - 1500 else { return }
        more()
    }
}
