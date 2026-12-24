// Draws the app icon: two folders that open like a folding door, with files
// going both ways between them. Usage: icon.swift out.iconset
// With sizes in pixels after that, it draws those for Windows instead, where an
// icon fills its square: icon.swift folder 16 20 24
import AppKit

let out = CommandLine.arguments[1]
try! FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
func rgb(_ h: Int, _ a: CGFloat = 1) -> CGColor { CGColor(srgbRed: CGFloat(h >> 16 & 255) / 255, green: CGFloat(h >> 8 & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: a) }
func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint { .init(x: x, y: y) }

/// A polygon with rounded corners.
func rounded(_ p: [(CGPoint, CGFloat)]) -> CGPath {
    let path = CGMutablePath(), last = p[p.count - 1].0, first = p[0].0
    path.move(to: pt((last.x + first.x) / 2, (last.y + first.y) / 2))
    for i in p.indices { path.addArc(tangent1End: p[i].0, tangent2End: p[(i + 1) % p.count].0, radius: p[i].1) }
    path.closeSubpath()
    return path
}

let sizes = CommandLine.arguments.dropFirst(2).compactMap { Int($0) }
for (points, scale) in sizes.isEmpty ? [16, 32, 128, 256, 512].flatMap({ p in [1, 2].map { (p, $0) } }) : sizes.map({ ($0, 1) }) {
    let px = points * scale, s = CGFloat(px) / 1024, small = px < 64
    let c = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    c.scaleBy(x: s, y: s)
    if !sizes.isEmpty {
        // Less room around the tile than on a Mac
        c.translateBy(x: 512, y: 512)
        c.scaleBy(x: 1.16, y: 1.16)
        c.translateBy(x: -512, y: -512)
    }
    func paint(_ path: CGPath, _ colors: [CGColor], _ from: CGPoint, _ to: CGPoint) {
        c.saveGState()
        c.addPath(path)
        c.clip()
        c.drawLinearGradient(CGGradient(colorsSpace: nil, colors: colors as CFArray, locations: nil)!, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
        c.restoreGState()
    }
    func shadow(_ path: CGPath, _ y: CGFloat, _ blur: CGFloat, _ alpha: CGFloat) {
        c.saveGState()
        c.setShadow(offset: .init(width: 0, height: -y * s), blur: blur * s, color: rgb(0x0A1038, alpha))
        c.addPath(path)
        c.setFillColor(rgb(0x20307A))
        c.fillPath()
        c.restoreGState()
    }

    // The tile
    let tile = CGPath(roundedRect: .init(x: 100, y: 100, width: 824, height: 824), cornerWidth: 186, cornerHeight: 186, transform: nil)
    shadow(tile, 12, 28, 0.35)
    paint(tile, [rgb(0x6A5CFF), rgb(0x3D46D6), rgb(0x1B2A86)], pt(260, 924), pt(760, 100))
    c.saveGState()
    c.addPath(tile)
    c.clip()
    c.drawRadialGradient(CGGradient(colorsSpace: nil, colors: [rgb(0x7FD4FF, 0.55), rgb(0x7FD4FF, 0)] as CFArray, locations: nil)!, startCenter: pt(512, 900), startRadius: 0, endCenter: pt(512, 900), endRadius: 560, options: [])
    c.restoreGState()

    // Each folder is a door leaf: tall at the outside, further away at the hinge.
    func folder(_ dir: CGFloat, back: [Int], front: [Int]) {
        let grow: CGFloat = small ? 1.1 : 1
        func q(_ d: CGFloat, _ v: CGFloat) -> CGPoint { pt(512 + dir * d * grow, 500 + v * (0.80 + 0.20 * d / 330) * grow) }
        let rear = rounded([(q(10, -225), 14), (q(10, 188), 14), (q(150, 188), 26), (q(186, 246), 26), (q(326, 246), 36), (q(326, -225), 44)])
        shadow(rear, 18, 40, 0.45)
        paint(rear, back.map { rgb($0) }, q(326, 240), q(10, -200))
        if !small {
            // Sheets of paper that stick out
            let sheet = rounded([(q(40, -120), 6), (q(40, 158), 14), (q(296, 158), 14), (q(296, -120), 6)])
            paint(sheet, [rgb(0xFFFFFF), rgb(0xDCE4F5)], q(296, 160), q(40, 0))
        }
        let face = rounded([(q(10, -225), 14), (q(10, small ? 130 : 112), 22), (q(326, small ? 130 : 112), 36), (q(326, -225), 44)])
        shadow(face, -4, 16, small ? 0 : 0.28)
        paint(face, front.map { rgb($0) }, q(326, 112), q(10, -225))
        if !small {
            c.setStrokeColor(rgb(0xFFFFFF, 0.55))
            c.setLineWidth(5)
            c.setLineCap(.round)
            c.move(to: q(34, 108))
            c.addLine(to: q(296, 108))
            c.strokePath()
        }
    }
    folder(-1, back: [0xF79A1E, 0xDD6B0B], front: [0xFFD75A, 0xFFA726])
    folder(1, back: [0x1C9BE8, 0x0A62BE], front: [0x74DBFF, 0x2196F3])

    // Files go both ways: an arrow to each side, one above the other.
    func arrow(_ dir: CGFloat, _ y: CGFloat) {
        let k: CGFloat = small ? 1.45 : 1
        func q(_ x: CGFloat, _ v: CGFloat) -> CGPoint { pt(512 + dir * x * k, y + v * k) }
        let a = rounded([(q(-128, -24), 22), (q(-128, 24), 22), (q(38, 24), 6), (q(38, 66), 14), (q(136, 0), 14), (q(38, -66), 14), (q(38, -24), 6)])
        shadow(a, 8, 22, small ? 0.6 : 0.5)
        paint(a, [rgb(0xFFFFFF), rgb(0xEAF0FF)], pt(512, y + 66), pt(512, y - 66))
    }
    arrow(1, small ? 520 : 508)
    if !small { arrow(-1, 372) } else { arrow(-1, 330) }

    let rep = NSBitmapImageRep(cgImage: c.makeImage()!)
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: sizes.isEmpty ? "\(out)/icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png" : "\(out)/size_\(points).png"))
}
