import AppKit

/// The font and colours of the lists, as the engine keeps them.
struct Look: Codable, Equatable {
    struct Colours: Codable, Equatable {
        var text = "", back = "", band = "", marked = "", cursor = ""
    }
    /// Empty for the colours of the system, the name of a scheme, or "own"
    var scheme = ""
    var font = ""
    /// Not used here: the size has a setting of its own.
    var size = 0
    var colours = Colours()

    /// Every colour that a list needs; nil for those of the system
    struct Shown {
        let text, back, band, marked, cursor, onCursor, markedOnCursor, idle, onIdle, markedOnIdle, faint, odd: NSColor
    }
    struct Told {
        var shown: Shown?
        var offered = Colours()
        var hardToRead = false
    }
    @MainActor private static var last: (Look, Told)?
    /// Asked of the engine once for each change, since every cell needs it.
    @MainActor static var now: Told {
        let l = settings.look
        if let last, last.0 == l { return last.1 }
        let d = (try? Engine.call("look", ["look": jsonObject(l)])) as? JSON ?? [:]
        var t = Told(offered: d["offered"].flatMap { fromJSON(Colours.self, $0) } ?? Colours(), hardToRead: d["hard_to_read"] as? Bool ?? false)
        if let c = d["shown"] as? [String: String] {
            func one(_ k: String) -> NSColor { NSColor(hex: c[k] ?? "") ?? .labelColor }
            t.shown = Shown(text: one("text"), back: one("back"), band: one("band"), marked: one("marked"), cursor: one("cursor"), onCursor: one("on_cursor"), markedOnCursor: one("marked_on_cursor"),
                            idle: one("idle"), onIdle: one("on_idle"), markedOnIdle: one("marked_on_idle"), faint: one("faint"), odd: one("odd"))
        }
        last = (l, t)
        return t
    }
    func answered(_ scheme: String, _ c: Colours) -> Look {
        (try? Engine.call("answer_look", ["look": jsonObject(self), "scheme": scheme, "colours": jsonObject(c)])).flatMap { fromJSON(Look.self, $0) } ?? self
    }
    static var schemes: [(String, String)] {
        let all = (try? Engine.call("schemes")) as? [[String: String]] ?? []
        return [("", tr("Like the system"))] + all.map { ($0["name"] ?? "", tr($0["title"] ?? "")) } + [("own", tr("My own colours"))]
    }
    @MainActor static func font(_ size: CGFloat, digits: Bool = false) -> NSFont {
        let f = settings.look.font
        if !f.isEmpty, let n = NSFontManager.shared.font(withFamily: f, traits: [], weight: 5, size: size) { return n }
        return digits ? .monospacedDigitSystemFont(ofSize: size, weight: .regular) : .systemFont(ofSize: size)
    }
    /// The content of a file, in letters of equal width. `size` is meant for lists with 13 points.
    @MainActor static func dress(_ t: NSTextView, _ size: CGFloat) {
        let c = now.shown
        t.font = .monospacedSystemFont(ofSize: max(8, size + settings.fontSize - 13), weight: .regular)
        t.textColor = c?.text ?? .textColor
        t.backgroundColor = c?.back ?? .textBackgroundColor
        t.enclosingScrollView?.backgroundColor = t.backgroundColor
    }
}
extension NSColor {
    convenience init?(hex: String) {
        guard hex.count == 7, hex.hasPrefix("#"), let n = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        self.init(srgbRed: CGFloat(n >> 16) / 255, green: CGFloat(n >> 8 & 255) / 255, blue: CGFloat(n & 255) / 255, alpha: 1)
    }
    var hex: String {
        guard let c = usingColorSpace(.sRGB) else { return "#000000" }
        let n = [c.redComponent, c.greenComponent, c.blueComponent].map { Int((min(max($0, 0), 1) * 255).rounded()) }
        return String(format: "#%02x%02x%02x", n[0], n[1], n[2])
    }
}

/// A scheme, a font and five colours that take effect at once.
@MainActor
final class LookPage: NSObject {
    static let sizes = 9...24
    private static let parts: [(String, WritableKeyPath<Look.Colours, String>)] = [("Text:", \.text), ("Background:", \.back), ("Every other row:", \.band), ("Selected files:", \.marked), ("Cursor:", \.cursor)]
    private static func name(_ s: String) -> String { tr(s).trimmingCharacters(in: .init(charactersIn: ":： \u{a0}\u{202f}")) }
    let scheme = popup(Look.schemes, settings.look.scheme)
    let font: NSPopUpButton
    let wells: [NSColorWell]
    let warning = label(tr("These colours are hard to read"), size: 11, color: .systemRed)

    override init() {
        var fonts = [("", tr("The system’s font"))] + NSFontManager.shared.availableFontFamilies.filter { !$0.hasPrefix(".") }.map { ($0, $0) }
        // Chosen on another computer
        if !fonts.contains(where: { $0.0 == settings.look.font }) { fonts.append((settings.look.font, settings.look.font)) }
        font = popup(fonts, settings.look.font)
        wells = Self.parts.map { p in
            let w = NSColorWell()
            w.setAccessibilityLabel(Self.name(p.0))
            w.toolTip = Self.name(p.0)
            w.widthAnchor.constraint(equalToConstant: 44).isActive = true
            w.heightAnchor.constraint(equalToConstant: 24).isActive = true
            return w
        }
        super.init()
        (scheme.target, scheme.action) = (self, #selector(choose))
        (font.target, font.action) = (self, #selector(write))
        for w in wells { (w.target, w.action) = (self, #selector(mix)) }
        show()
    }
    var colours: NSView {
        let all = zip(Self.parts, wells).map { p, w in stack([w, label(Self.name(p.0), size: 11, color: .secondaryLabelColor)], .vertical, spacing: 3, align: .centerX) }
        return stack(all, spacing: 14, align: .top)
    }
    private func show() {
        let t = Look.now
        for (p, w) in zip(Self.parts, wells) where !w.isActive { w.color = NSColor(hex: t.offered[keyPath: p.1]) ?? .white }
        scheme.selectItem(at: scheme.itemArray.firstIndex { $0.representedObject as? String == settings.look.scheme } ?? 0)
        warning.isHidden = !t.hardToRead
    }
    private func shown() -> Look.Colours {
        var c = Look.Colours()
        for (p, w) in zip(Self.parts, wells) { c[keyPath: p.1] = w.color.hex }
        return c
    }
    @objc private func choose() {
        wells.forEach { $0.deactivate() }
        // Asked before the change: reading the settings while they change is a crash.
        let l = settings.look.answered(scheme.value, Look.now.offered)
        Store.shared.update { $0.look = l }
        show()
    }
    @objc private func mix() {
        let l = settings.look.answered(settings.look.scheme, shown())
        Store.shared.update { $0.look = l }
        show()
    }
    @objc private func write() {
        let f = font.value
        Store.shared.update { $0.look.font = f }
    }
    /// The system's palette must not go on changing colours without this page.
    func close() {
        guard wells.contains(where: \.isActive) else { return }
        wells.forEach { $0.deactivate() }
        NSColorPanel.shared.close()
    }
}
