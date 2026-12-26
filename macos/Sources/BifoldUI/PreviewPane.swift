import AppKit
import Quartz

/// Shows the file under the cursor beside the panels. Reading happens in the
/// background, and only for ordinary files that are on this Mac.
@MainActor
final class PreviewPane: NSView {
    private(set) var path = ""
    let name = label("", weight: .semibold), info = label("", size: 11, color: .secondaryLabelColor)
    let note = label("", color: .secondaryLabelColor, wrap: true)
    private let host = NSView()
    private let scroll = NSTextView.scrollableTextView()
    var text: NSTextView { scroll.documentView as! NSTextView }
    private(set) var picture: QLPreviewView?
    private var token = 0, seen = ""
    private var pending: DispatchWorkItem?

    init(close: @escaping () -> Void) {
        super.init(frame: .init(x: 0, y: 0, width: 300, height: 400))
        let shut = IconButton(NSImage(systemSymbolName: "xmark", accessibilityDescription: nil), tr("Close"), close)
        let titles = stack([name, info], .vertical, spacing: 2)
        let head = stack([titles, shut])
        head.distribution = .fill
        shut.setContentHuggingPriority(.required, for: .horizontal)
        shut.setAccessibilityIdentifier("close-preview")
        titles.setContentHuggingPriority(.init(1), for: .horizontal)
        let all = stack([head, host], .vertical, spacing: 8)
        for v in [head, host] as [NSView] { v.widthAnchor.constraint(equalTo: all.widthAnchor).isActive = true }
        for v in [name, info] { v.widthAnchor.constraint(lessThanOrEqualTo: titles.widthAnchor).isActive = true }
        host.setContentHuggingPriority(.init(1), for: .vertical)
        fill(all, .init(top: 8, left: 10, bottom: 10, right: 10))
        let w = widthAnchor.constraint(greaterThanOrEqualToConstant: 200)
        w.isActive = true
        note.alignment = .center
        info.lineBreakMode = .byTruncatingTail
        text.isEditable = false
        text.isRichText = false
        text.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
        text.textContainerInset = .init(width: 4, height: 6)
        text.setAccessibilityLabel(tr("File content"))
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(tr("Preview Pane"))
        say(tr("Select a file to see it here."))
    }
    required init?(coder: NSCoder) { nil }

    /// What is under the cursor now. Walking quickly through a list reads
    /// nothing until the cursor rests.
    func show(_ row: Row?, in place: Location) {
        guard let row, !row.isParent else { return clear() }
        let at = place.child(row.name), key = "\(at.display)|\(row.size)|\(row.mtime)"
        guard key != seen else { return }
        let changed = at.display != path
        (seen, path) = (key, at.display)
        token += 1
        pending?.cancel()
        name.stringValue = row.isDisguised ? Disguise.of(row.name).shown : row.name
        name.textColor = row.isDisguised ? .systemRed : .labelColor
        name.toolTip = name.stringValue
        info.stringValue = [row.isDir && !row.sizeKnown ? nil : bytes(row.size), date(row.mtime)].compactMap { $0 }.joined(separator: " · ")
        guard at.isLocal else { return say(row.isDir ? "" : tr("Files in archives and on servers are not fetched for the preview. Use View to look at this one.")) }
        if changed { say("") }
        let t = token, file = at.path
        let work = DispatchWorkItem { [weak self] in MainActor.assumeIsolated { self?.read(file, t, row.size, row.mtime) } }
        pending = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.12, execute: work)
    }
    func clear() {
        token += 1
        pending?.cancel()
        (path, seen) = ("", "")
        (name.stringValue, info.stringValue) = ("", "")
        say(tr("Select a file to see it here."))
    }

    private enum Content: Sendable { case system, text(String, more: Bool), note(String) }
    private func read(_ file: String, _ t: Int, _ size: Int64, _ time: Int64) {
        let looks = Viewer.hasPreview(file)
        let elsewhere = tr("This file is not on this Mac yet. Opening it downloads it."), special = tr("There is nothing to show for this item.")
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let c = Self.content(file, looks, elsewhere: elsewhere, special: special)
            DispatchQueue.main.async { MainActor.assumeIsolated {
                guard let self, self.token == t else { return }
                switch c {
                case .system: self.system(file)
                case .note(let s): self.say(s)
                case .text(let s, let more):
                    self.text.string = s
                    if more { self.info.stringValue = [bytes(size), tr("only the beginning is shown"), date(time)].joined(separator: " · ") }
                    self.put(self.scroll)
                    self.text.scrollToBeginningOfDocument(nil)
                }
            } }
        }
    }
    private nonisolated static func content(_ file: String, _ looks: Bool, elsewhere: String, special: String) -> Content {
        var s = stat()
        guard stat(file, &s) == 0 else { return .note(String(cString: strerror(errno))) }
        let kind = s.st_mode & S_IFMT
        if kind == S_IFDIR { return .system }
        // Reading a pipe or a device could wait for ever.
        guard kind == S_IFREG else { return .note(special) }
        if s.st_flags & 0x4000_0000 != 0 { return .note(elsewhere) } // SF_DATALESS
        if looks { return .system }
        do {
            guard let p = try Engine.call("probe", ["path": file]) as? JSON, p["binary"] as? Bool == false,
                  let t = try Engine.call("text", ["path": file, "offset": 0, "max": 128 * 1024]) as? JSON else { return .system }
            return .text(t["text"] as? String ?? "", more: ((t["next"] as? NSNumber)?.int64Value ?? 0) < s.st_size)
        } catch { return .note(error.localizedDescription) }
    }
    private func system(_ file: String) {
        if picture == nil {
            picture = QLPreviewView(frame: .zero, style: .compact)
            picture?.autostarts = false
        }
        guard let picture else { return }
        put(picture)
        // The same file may have new content.
        if (picture.previewItem as? NSURL)?.path == file { picture.refreshPreviewItem() } else { picture.previewItem = URL(fileURLWithPath: file) as NSURL }
    }
    private func say(_ s: String) {
        note.stringValue = s
        host.subviews.forEach { $0.removeFromSuperview() }
        picture?.previewItem = nil
        text.string = ""
        note.translatesAutoresizingMaskIntoConstraints = false
        host.addSubview(note)
        NSLayoutConstraint.activate([note.centerYAnchor.constraint(equalTo: host.centerYAnchor), note.leadingAnchor.constraint(equalTo: host.leadingAnchor, constant: 8), note.trailingAnchor.constraint(equalTo: host.trailingAnchor, constant: -8)])
    }
    private func put(_ v: NSView) {
        guard v.superview !== host else { return }
        host.subviews.forEach { $0.removeFromSuperview() }
        host.fill(v)
    }
}
