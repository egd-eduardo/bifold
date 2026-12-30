import AppKit

/// Bifold's own toolbar pictures, drawn on an 18 × 18 grid with the origin at
/// the bottom left. They are vectors, so they stay sharp at any scale.
extension Command {
    func icon(_ size: CGFloat = 18) -> NSImage? {
        guard symbol != nil else { return nil }
        let i = NSImage(size: .init(width: size, height: size), flipped: false) { r in
            guard let c = NSGraphicsContext.current?.cgContext else { return false }
            c.scaleBy(x: r.width / 18, y: r.height / 18)
            Pen.draw(self)
            return true
        }
        i.accessibilityDescription = title.replacingOccurrences(of: "…", with: "")
        return i
    }
}

private func rgb(_ hex: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
}
/// Light, dark and outline shade of one colour.
private struct Paint {
    let light: NSColor, dark: NSColor, edge: NSColor
    init(_ l: Int, _ d: Int, _ e: Int) { (light, dark, edge) = (rgb(l), rgb(d), rgb(e)) }
    static let yellow = Paint(0xFFE58A, 0xF7B52C, 0xB97A10), blue = Paint(0x7CC4FF, 0x2478E5, 0x1550A8), green = Paint(0x8BE28B, 0x2BA84A, 0x187A33)
    static let red = Paint(0xFF9A8A, 0xE23B35, 0xA31F1F), orange = Paint(0xFFC073, 0xF0801F, 0xAE5208), purple = Paint(0xCFA8FF, 0x8A4FDB, 0x5C2BA3)
    static let paper = Paint(0xFFFFFF, 0xE6EDF6, 0x7688A0), steel = Paint(0xE4EAF1, 0x9AA8B8, 0x5F6E80), box = Paint(0xE9BE86, 0xBF8345, 0x835322)
    static let night = Paint(0x4A5568, 0x1D2430, 0x10151D), teal = Paint(0x8FE6E0, 0x1FA8A6, 0x117775), pink = Paint(0xFFB3CF, 0xE8568F, 0xA82D60)
}

/// The ground for a command that has no picture of its own.
enum Tile {
    private static let paints: [Paint] = [.blue, .green, .orange, .purple, .teal, .pink]
    static var count: Int { paints.count }
    static func draw(_ i: Int, _ letter: String) {
        Pen.fill(Pen.rect(1.2, 1.2, 15.6, 15.6, 3.6), paints[i % paints.count])
        let t = NSAttributedString(string: letter, attributes: [.font: NSFont.systemFont(ofSize: 11, weight: .bold), .foregroundColor: NSColor.white]), s = t.size()
        t.draw(at: .init(x: 9 - s.width / 2, y: 9 - s.height / 2))
    }
}

private enum Pen {
    // MARK: Strokes and fills

    static func path(_ p: [(CGFloat, CGFloat)], closed: Bool = true) -> NSBezierPath {
        let b = NSBezierPath()
        for (i, q) in p.enumerated() { i == 0 ? b.move(to: .init(x: q.0, y: q.1)) : b.line(to: .init(x: q.0, y: q.1)) }
        if closed { b.close() }
        b.lineJoinStyle = .round
        b.lineCapStyle = .round
        return b
    }
    static func rect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: CGFloat = 0) -> NSBezierPath { .init(roundedRect: .init(x: x, y: y, width: w, height: h), xRadius: r, yRadius: r) }
    static func oval(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> NSBezierPath { .init(ovalIn: .init(x: x, y: y, width: w, height: h)) }
    static func fill(_ b: NSBezierPath, _ p: Paint, edge: CGFloat = 0.8) {
        NSGradient(starting: p.dark, ending: p.light)?.draw(in: b, angle: 90)
        guard edge > 0 else { return }
        p.edge.setStroke()
        b.lineWidth = edge
        b.stroke()
    }
    static func line(_ p: [(CGFloat, CGFloat)], _ c: NSColor, _ w: CGFloat = 1) {
        let b = path(p, closed: false)
        c.setStroke()
        b.lineWidth = w
        b.stroke()
    }
    static func at(_ x: CGFloat, _ y: CGFloat, _ scale: CGFloat = 1, turn: CGFloat = 0, _ f: () -> Void) {
        NSGraphicsContext.saveGraphicsState()
        let t = NSAffineTransform()
        t.translateX(by: x, yBy: y)
        t.rotate(byDegrees: turn)
        t.scale(by: scale)
        t.concat()
        f()
        NSGraphicsContext.restoreGraphicsState()
    }
    static func text(_ s: String, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat, _ c: NSColor) {
        (s as NSString).draw(at: .init(x: x, y: y), withAttributes: [.font: NSFont.systemFont(ofSize: size, weight: .heavy), .foregroundColor: c])
    }

    // MARK: Things

    static func folder(_ p: Paint = .yellow) {
        fill(path([(1, 3), (1, 14.5), (6.5, 14.5), (8, 12.8), (16, 12.8), (16, 3)]), Paint(0xF5B93A, 0xD98F14, 0xB97A10).tinted(p))
        fill(rect(1, 2.5, 15.6, 8.8, 1), p)
        line([(2.2, 10.3), (15.4, 10.3)], .white.withAlphaComponent(0.6), 0.7)
    }
    static func sheet(_ x: CGFloat = 3, _ y: CGFloat = 1.5, _ w: CGFloat = 11.5, _ h: CGFloat = 15, lines: [NSColor] = [rgb(0x5B9BEA), rgb(0x9DB0C6), rgb(0x9DB0C6), rgb(0x9DB0C6)]) {
        let f = w * 0.3
        fill(path([(x, y), (x, y + h), (x + w - f, y + h), (x + w, y + h - f), (x + w, y)]), .paper)
        fill(path([(x + w - f, y + h), (x + w - f, y + h - f), (x + w, y + h - f)]), Paint(0xD5E2F2, 0xB4C6DC, 0x7688A0), edge: 0.6)
        for (i, c) in lines.enumerated() {
            let ly = y + h - f - 1.6 - CGFloat(i) * (h * 0.17)
            if ly > y + 1 { line([(x + 2, ly), (x + w - 2, ly)], c, 1) }
        }
    }
    /// Points right, centred on the origin.
    static func arrow(_ p: Paint, _ s: CGFloat = 1) {
        at(0, 0, s) { fill(path([(-6, -2.4), (-6, 2.4), (0, 2.4), (0, 6), (7, 0), (0, -6), (0, -2.4)]), p, edge: 0.9 / s) }
    }
    static func lens(_ x: CGFloat, _ y: CGFloat, _ s: CGFloat = 1) {
        at(x, y, s) {
            line([(2.6, -2.6), (6, -6)], Paint.box.edge, 3)
            line([(2.8, -2.8), (5.8, -5.8)], Paint.orange.dark, 1.7)
            fill(oval(-4, -4, 8, 8), Paint(0xF2FAFF, 0xA5D5FA, 0x47586C), edge: 1.4)
            line([(-1.9, 0.6), (-0.4, 2.1)], .white, 1.1)
        }
    }
    static func disc(_ x: CGFloat, _ y: CGFloat, _ p: Paint, _ mark: () -> Void) {
        at(x, y) {
            NSColor.white.setFill()
            oval(-4.5, -4.5, 9, 9).fill()
            fill(oval(-3.9, -3.9, 7.8, 7.8), p, edge: 0.6)
            mark()
        }
    }
    static func plus(_ x: CGFloat = 13.2, _ y: CGFloat = 4.7) { disc(x, y, .green) { line([(-2, 0), (2, 0)], .white, 1.5); line([(0, -2), (0, 2)], .white, 1.5) } }
    static func tick(_ x: CGFloat = 13.2, _ y: CGFloat = 4.7) { disc(x, y, .green) { line([(-1.9, 0), (-0.5, -1.5), (2, 1.6)], .white, 1.4) } }
    static func cross(_ x: CGFloat = 13.2, _ y: CGFloat = 4.7) { disc(x, y, .red) { line([(-1.5, -1.5), (1.5, 1.5)], .white, 1.4); line([(-1.5, 1.5), (1.5, -1.5)], .white, 1.4) } }
    static func pencil(_ x: CGFloat, _ y: CGFloat, _ s: CGFloat = 1) {
        at(x, y, s, turn: 45) {
            fill(path([(0, 0), (3, 1.8), (3, -1.8)]), Paint(0xFFE9C7, 0xEBC48E, 0x835322), edge: 0.6)
            fill(path([(0, 0), (1.2, 0.7), (1.2, -0.7)]), .night, edge: 0)
            fill(rect(3, -1.8, 8, 3.6), .yellow, edge: 0.7)
            line([(3.3, 0.1), (10.8, 0.1)], Paint.orange.dark, 1)
            fill(rect(11, -1.8, 1.3, 3.6), .steel, edge: 0.6)
            fill(rect(12.3, -1.8, 2, 3.6, 0.8), .pink, edge: 0.6)
        }
    }
    static func can() {
        fill(path([(3.8, 13), (4.8, 1.2), (13.2, 1.2), (14.2, 13)]), .steel)
        for x in [6.6, 9, 11.4] as [CGFloat] { line([(x, 3), (x, 11.2)], Paint.steel.edge, 0.9) }
        fill(rect(7, 14.6, 4, 2.2, 0.8), .red, edge: 0.7)
        fill(rect(2.4, 12.8, 13.2, 2.4, 1), .red)
    }
    static func parcel() {
        fill(rect(1.6, 1.4, 14.8, 9.4, 0.6), .box)
        fill(path([(1.6, 10.8), (3.6, 13.6), (14.4, 13.6), (16.4, 10.8)]), Paint(0xF6D9AE, 0xD9A565, 0x835322))
        fill(rect(7.6, 1.8, 2.8, 11.6), Paint(0xFFF0B8, 0xF2CE62, 0xC09A2C), edge: 0.4)
    }
    static func window(_ l: Paint, _ r: Paint) {
        fill(rect(1, 2, 16, 14, 1.4), .paper)
        fill(rect(1, 13, 16, 3, 1), .steel, edge: 0.7)
        fill(rect(2.4, 3.4, 5.9, 8.4, 0.5), l, edge: 0.6)
        fill(rect(9.7, 3.4, 5.9, 8.4, 0.5), r, edge: 0.6)
    }
    static func ring(_ from: CGFloat, _ to: CGFloat, _ p: Paint) {
        let b = NSBezierPath()
        b.appendArc(withCenter: .init(x: 9, y: 9), radius: 5.7, startAngle: from, endAngle: to, clockwise: true)
        for (c, w) in [(p.edge, 3.4), (p.dark, 2)] as [(NSColor, CGFloat)] {
            c.setStroke()
            b.lineWidth = w
            b.stroke()
        }
        let a = to * .pi / 180
        at(9 + 5.7 * cos(a), 9 + 5.7 * sin(a), turn: to - 90) { fill(path([(-0.4, -3.4), (-0.4, 3.4), (4, 0)]), p, edge: 0.7) }
    }
    static func eye() {
        let b = NSBezierPath()
        b.move(to: .init(x: 0.8, y: 9))
        b.curve(to: .init(x: 17.2, y: 9), controlPoint1: .init(x: 5, y: 16.4), controlPoint2: .init(x: 13, y: 16.4))
        b.curve(to: .init(x: 0.8, y: 9), controlPoint1: .init(x: 13, y: 1.6), controlPoint2: .init(x: 5, y: 1.6))
        fill(b, Paint(0xFFFFFF, 0xDCE7F3, 0x47586C), edge: 1.1)
        fill(oval(5, 5, 8, 8), .blue, edge: 0.8)
        fill(oval(7.1, 7.1, 3.8, 3.8), .night, edge: 0)
        NSColor.white.setFill()
        oval(9.3, 9.6, 1.9, 1.9).fill()
    }
    static func boxes(_ on: [Bool]) {
        for (i, c) in on.enumerated() {
            let y = 11.8 - CGFloat(i) * 5
            fill(rect(1.6, y, 4.2, 4.2, 0.8), .paper, edge: 0.8)
            if c { line([(2.5, y + 2.2), (3.5, y + 1), (5.6, y + 4.2)], Paint.green.dark, 1.5) }
            line([(8, y + 2.1), (16, y + 2.1)], c ? Paint.blue.dark : Paint.steel.dark, 1.8)
        }
    }

    static func padlock(_ x: CGFloat, _ y: CGFloat, _ s: CGFloat = 1) {
        at(x, y, s) {
            for (c, w) in [(Paint.steel.edge, 2.6), (Paint.steel.light, 1.2)] as [(NSColor, CGFloat)] {
                let b = NSBezierPath()
                b.move(to: .init(x: -2.4, y: 0))
                b.line(to: .init(x: -2.4, y: 2.2))
                b.appendArc(withCenter: .init(x: 0, y: 2.2), radius: 2.4, startAngle: 180, endAngle: 0, clockwise: true)
                b.line(to: .init(x: 2.4, y: 0))
                c.setStroke()
                b.lineWidth = w
                b.stroke()
            }
            fill(rect(-4, -5, 8, 6, 1), .yellow, edge: 0.8)
            fill(oval(-0.9, -2.9, 1.8, 1.8), .night, edge: 0)
        }
    }

    // MARK: Commands

    static func draw(_ c: Command) {
        switch c {
        case .refresh:
            ring(165, 20, .green)
            ring(-15, -160, .blue)
        case .back: at(9.5, 9, turn: 180) { arrow(.blue, 1.12) }
        case .forward: at(8.5, 9) { arrow(.blue, 1.12) }
        case .up: at(9, 8.5, turn: 90) { arrow(.green, 1.12) }
        case .home:
            fill(rect(12, 11, 2.2, 5), .box, edge: 0.7)
            fill(rect(3.4, 1.6, 11.2, 8.6), Paint(0xFFF7E2, 0xF3DDB0, 0x9A7A45))
            fill(rect(7.4, 1.6, 3.4, 5.4), .blue, edge: 0.7)
            fill(path([(0.8, 8.6), (9, 16.6), (17.2, 8.6), (15.4, 8), (2.6, 8)]), .red)
        case .view:
            sheet(2, 1.5)
            lens(10.4, 7.4, 0.95)
        case .edit:
            sheet(2, 1.5)
            pencil(6.4, 3.4, 0.86)
        case .rename:
            fill(rect(1, 3, 16, 8, 1.4), .paper)
            text("ab", 2.6, 2.7, 7, Paint.blue.dark)
            pencil(9.4, 5, 0.74)
        case .copy:
            sheet(1.2, 4.2, 9.6, 12.4)
            sheet(7, 1.2, 9.6, 12.4)
        case .move:
            sheet(1.2, 1.8, 10.4, 14.2)
            at(11.4, 7) { arrow(.orange, 0.82) }
        case .makeDir:
            folder()
            plus()
        case .newFile:
            sheet(2, 1.5)
            plus()
        case .trash: can()
        case .deletePermanently:
            can()
            cross()
        case .pack:
            parcel()
            at(9, 11.6, turn: -90) { arrow(.green, 0.78) }
        case .unpack:
            parcel()
            at(9, 10.8, turn: 90) { arrow(.orange, 0.88) }
        case .testArchive:
            parcel()
            tick()
        case .find:
            folder()
            lens(10.2, 7.8, 0.98)
        case .multiRename:
            fill(rect(0.8, 9.4, 11.4, 7, 1.2), .paper)
            text("A1", 2.1, 8.7, 6.6, Paint.red.dark)
            fill(rect(5.8, 1.4, 11.4, 7, 1.2), .paper)
            text("B2", 7, 0.7, 6.6, Paint.blue.dark)
            at(2.9, 5.2, turn: -45) { arrow(.green, 0.38) }
        case .compareFolders:
            at(0, 8, 0.56) { folder() }
            at(8, 0.4, 0.56) { folder(.blue) }
            at(13.4, 13.4) { arrow(.green, 0.5) }
            at(4.2, 4.2, turn: 180) { arrow(.green, 0.5) }
        case .compareFiles:
            sheet(0.8, 2, 7.6, 14, lines: [rgb(0x9DB0C6), Paint.red.dark, rgb(0x9DB0C6), rgb(0x9DB0C6)])
            sheet(9.6, 2, 7.6, 14, lines: [rgb(0x9DB0C6), Paint.green.dark, rgb(0x9DB0C6), rgb(0x9DB0C6)])
        case .usage:
            for (r, p) in [(rect(1.2, 1.6, 7.6, 14.8, 1), .blue), (rect(9.4, 8.6, 7.4, 7.8, 1), .orange), (rect(9.4, 1.6, 4, 6.4, 0.8), .green), (rect(14, 1.6, 2.8, 6.4, 0.8), .purple)] as [(NSBezierPath, Paint)] { fill(r, p) }
        case .duplicates:
            sheet(1.2, 4.2, 9.6, 12.4, lines: [Paint.purple.dark, Paint.purple.light, Paint.purple.light])
            sheet(7, 1.2, 9.6, 12.4, lines: [Paint.purple.dark, Paint.purple.light, Paint.purple.light])
        case .swapPanels:
            window(.blue, .orange)
            at(9.4, 9.6) { arrow(.paper, 0.44) }
            at(8.6, 5.6, turn: 180) { arrow(.paper, 0.44) }
        case .samePath:
            window(.green, .green)
            for y in [6.4, 8.9] as [CGFloat] {
                line([(6.4, y), (11.6, y)], Paint.green.edge, 2.6)
                line([(6.4, y), (11.6, y)], .white, 1.5)
            }
        case .openInOther:
            window(.blue, .paper)
            at(9.6, 7.6) { arrow(.green, 0.62) }
        case .newTab:
            window(.blue, .blue)
            plus()
        case .lockTab:
            window(.blue, .blue)
            padlock(12.6, 6)
        case .toggleHidden: eye()
        case .folderSizes:
            for (a, b, p) in [(90, 230, Paint.blue), (230, 330, .orange), (330, 450, .green)] as [(CGFloat, CGFloat, Paint)] {
                let s = NSBezierPath()
                s.move(to: .init(x: 9, y: 9))
                s.appendArc(withCenter: .init(x: 9, y: 9), radius: 7.6, startAngle: a, endAngle: b)
                s.close()
                s.lineJoinStyle = .round
                fill(s, p)
            }
        case .quickLook:
            fill(rect(1, 2.4, 16, 13.2, 1.2), .paper)
            fill(rect(2.6, 4, 12.8, 10), Paint(0xD6F0FF, 0x6DBCF5, 0x3E7FB8), edge: 0.5)
            fill(oval(4, 9.6, 3.4, 3.4), .yellow, edge: 0.4)
            fill(path([(2.8, 4.2), (6.4, 8.4), (8.6, 6.2), (11.4, 10.2), (15.2, 5.6), (15.2, 4.2)]), .green, edge: 0.5)
        case .togglePreview:
            fill(rect(1, 2, 16, 14, 1.4), .paper)
            fill(rect(1, 13, 16, 3, 1), .steel, edge: 0.7)
            for y in [4.6, 7.2, 9.8] as [CGFloat] { line([(2.8, y), (7, y)], Paint.steel.edge, 1.2) }
            fill(rect(8.8, 3.4, 6.8, 8.4, 0.5), Paint(0xD6F0FF, 0x6DBCF5, 0x3E7FB8), edge: 0.6)
            fill(path([(9.4, 3.9), (11.6, 7.4), (13, 6), (15, 8.4), (15, 3.9)]), .green, edge: 0.4)
        case .properties:
            fill(oval(1.2, 1.2, 15.6, 15.6), .blue)
            NSColor.white.setFill()
            oval(7.7, 11.6, 2.6, 2.6).fill()
            line([(7.4, 9.3), (9.2, 9.3), (9.2, 4.6)], .white, 2)
            line([(7, 4.6), (11.2, 4.6)], .white, 1.6)
        case .terminal:
            fill(rect(1, 2, 16, 14, 2), .steel)
            fill(rect(2.4, 3.4, 13.2, 11.2, 1), .night, edge: 0.6)
            line([(4.6, 11.6), (7.2, 9.2), (4.6, 6.8)], rgb(0x6BF08A), 1.5)
            line([(8.8, 6.6), (12.6, 6.6)], .white, 1.4)
        case .undo, .redo:
            at(9, 9, turn: 0) {
                let flip = NSAffineTransform()
                flip.scaleX(by: c == .undo ? 1 : -1, yBy: 1)
                flip.concat()
                let b = NSBezierPath()
                b.move(to: .init(x: -3, y: 3.6))
                b.line(to: .init(x: 2, y: 3.6))
                b.appendArc(withCenter: .init(x: 2, y: -0.9), radius: 4.5, startAngle: 90, endAngle: -90, clockwise: true)
                b.line(to: .init(x: -3.4, y: -5.4))
                let p = c == .undo ? Paint.orange : Paint.green
                for (k, w) in [(p.edge, 4.4), (p.dark, 2.8)] as [(NSColor, CGFloat)] {
                    k.setStroke()
                    b.lineWidth = w
                    b.stroke()
                }
                fill(path([(-2.4, -1.4), (-2.4, 8.2), (-8, 3.4)]), p, edge: 0.9)
            }
        case .operations:
            fill(oval(1.2, 1.2, 15.6, 15.6), .purple)
            fill(oval(3.4, 3.4, 11.2, 11.2), .paper, edge: 0.5)
            line([(9, 9), (9, 13)], Paint.night.dark, 1.4)
            line([(9, 9), (11.8, 7.4)], Paint.red.dark, 1.4)
        case .settings:
            at(9, 9) {
                var p: [(CGFloat, CGFloat)] = []
                for i in 0..<8 {
                    for (d, r) in [(-15, 6), (-10, 8), (10, 8), (15, 6)] as [(CGFloat, CGFloat)] {
                        let a = (CGFloat(i) * 45 + d) * .pi / 180
                        p.append((r * cos(a), r * sin(a)))
                    }
                }
                fill(path(p), .steel)
                fill(oval(-3.2, -3.2, 6.4, 6.4), .orange)
                fill(oval(-1.3, -1.3, 2.6, 2.6), .paper, edge: 0.5)
            }
        case .reveal:
            folder(.blue)
            at(12.4, 6, turn: 45) { arrow(.orange, 0.6) }
        case .goTo:
            folder()
            at(10.6, 6.4) { arrow(.green, 0.76) }
        case .copyPath:
            sheet(2, 1.5)
            fill(rect(5.6, 2.4, 11.6, 6, 1.2), .blue, edge: 0.7)
            line([(8, 3.8), (9.4, 7)], .white, 1.3)
            line([(11.4, 3.8), (12.8, 7)], .white, 1.3)
        case .checksums, .verifyChecksums:
            sheet(2, 1.5, lines: [])
            text("#", 4, 2.6, 10, Paint.purple.dark)
            if c == .verifyChecksums { tick() }
        case .split:
            sheet(1, 2, 7, 14, lines: [])
            sheet(10, 2, 7, 14, lines: [])
            line([(9, 1), (9, 17)], Paint.red.dark, 1.2)
            at(5, 7.6, turn: 180) { arrow(.red, 0.4) }
            at(13, 7.6) { arrow(.red, 0.4) }
        case .join:
            sheet(1, 2, 7, 14, lines: [])
            sheet(10, 2, 7, 14, lines: [])
            at(5.4, 7.6) { arrow(.green, 0.5) }
            at(12.6, 7.6, turn: 180) { arrow(.green, 0.5) }
        case .places:
            fill(path([(1, 8), (3.6, 14), (14.4, 14), (17, 8)]), .paper)
            fill(rect(1, 3, 16, 5.6, 1), .steel)
            fill(oval(12.8, 4.6, 2.4, 2.4), .green, edge: 0.4)
            line([(3, 5.8), (8.4, 5.8)], Paint.steel.edge, 1)
        case .connect:
            fill(oval(1.2, 3.6, 13, 13), .blue)
            for w in [5.4, 0.01] as [CGFloat] { 
                let b = oval(7.7 - w / 2, 3.6, w, 13)
                NSColor.white.withAlphaComponent(0.75).setStroke()
                b.lineWidth = 0.9
                b.stroke()
            }
            for (y, d) in [(10.1, 6.4), (13.4, 5.2), (6.8, 5.2)] as [(CGFloat, CGFloat)] { line([(7.7 - d, y), (7.7 + d, y)], .white.withAlphaComponent(0.75), 0.9) }
            fill(rect(8.4, 1, 8.6, 3.6, 0.8), .steel, edge: 0.7)
            fill(rect(8.4, 5, 8.6, 3.6, 0.8), .steel, edge: 0.7)
            for y in [2, 6] as [CGFloat] { fill(oval(14.2, y, 1.6, 1.6), .green, edge: 0.3) }
        case .addFavourite:
            let p = (0..<10).map { i -> (CGFloat, CGFloat) in
                let a = (90 + CGFloat(i) * 36) * .pi / 180, r: CGFloat = i % 2 == 0 ? 8.4 : 3.7
                return (9 + r * cos(a), 8.5 + r * sin(a))
            }
            fill(path(p), .yellow)
        case .workspaces:
            fill(rect(4.4, 6.4, 12.4, 10, 1.4), .purple)
            fill(rect(1.2, 1.6, 13, 10.6, 1.4), .paper)
            fill(rect(1.2, 9.4, 13, 2.8, 1), .orange, edge: 0.6)
            line([(7.7, 2.4), (7.7, 9)], Paint.steel.edge, 1)
            for y in [7.3, 5] as [CGFloat] {
                line([(3, y), (6, y)], Paint.blue.dark, 1)
                line([(9.4, y), (12.4, y)], Paint.blue.dark, 1)
            }
        case .palette:
            fill(rect(1, 3.4, 16, 11.4, 1.6), .paper)
            fill(rect(2.6, 10.2, 12.8, 3, 0.8), .blue, edge: 0.6)
            line([(4, 11.7), (8, 11.7)], .white, 1.1)
            fill(rect(2.6, 7.2, 12.8, 2, 0.5), .yellow, edge: 0.4)
            line([(3.6, 5.4), (10, 5.4)], Paint.steel.edge, 1)
        case .inspect:
            sheet(1.4, 2, 10.6, 14.6)
            lens(10.6, 7.8, 0.95)
            line([(10.6, 7), (10.6, 9.6)], Paint.red.dark, 1.2)
            line([(10.6, 5.7), (10.6, 5.8)], Paint.red.dark, 1.3)
        case .addons:
            let b = path([(2, 2), (2, 12), (5, 12)], closed: false)
            b.appendArc(withCenter: .init(x: 7, y: 13.4), radius: 2.2, startAngle: 220, endAngle: -40, clockwise: true)
            b.line(to: .init(x: 12, y: 12))
            b.line(to: .init(x: 12, y: 9))
            b.appendArc(withCenter: .init(x: 13.4, y: 7), radius: 2.2, startAngle: 130, endAngle: -130, clockwise: true)
            b.line(to: .init(x: 12, y: 2))
            b.close()
            fill(b, .green)
        case .fonts:
            fill(rect(1, 1.4, 16, 15.2, 2.4), .blue)
            line([(4.4, 4.6), (8, 13.4), (11.6, 4.6)], .white, 1.8)
            line([(5.8, 7.6), (10.2, 7.6)], .white, 1.6)
            fill(oval(10.6, 1.2, 6.2, 6.2), .orange, edge: 0.7)
        case .admin:
            let s = NSBezierPath()
            s.move(to: .init(x: 9, y: 17))
            s.curve(to: .init(x: 16, y: 14.4), controlPoint1: .init(x: 11, y: 15.4), controlPoint2: .init(x: 13.4, y: 14.4))
            s.curve(to: .init(x: 9, y: 1), controlPoint1: .init(x: 16.4, y: 8), controlPoint2: .init(x: 14, y: 3.4))
            s.curve(to: .init(x: 2, y: 14.4), controlPoint1: .init(x: 4, y: 3.4), controlPoint2: .init(x: 1.6, y: 8))
            s.curve(to: .init(x: 9, y: 17), controlPoint1: .init(x: 4.6, y: 14.4), controlPoint2: .init(x: 7, y: 15.4))
            s.close()
            fill(s, .blue)
            line([(5.8, 9), (8.2, 6.4), (12.4, 11.6)], .white, 1.9)
        case .markAll: boxes([true, true, true])
        case .unmarkAll: boxes([false, false, false])
        case .invert: boxes([true, false, true])
        case .selectGroup:
            boxes([true, true, false])
            plus()
        case .filter: fill(path([(1.4, 16), (16.6, 16), (10.8, 8.4), (10.8, 2), (7.2, 4.4), (7.2, 8.4)]), .orange)
        default: fill(oval(3, 3, 12, 12), .steel)
        }
    }
}
private extension Paint {
    private init(_ l: NSColor, _ d: NSColor, _ e: NSColor) { (light, dark, edge) = (l, d, e) }
    /// The back of a folder: a darker version of its front.
    func tinted(_ p: Paint) -> Paint { Paint(p.dark, p.dark.blended(withFraction: 0.35, of: p.edge) ?? p.edge, p.edge) }
}
