// Draws the app icon: two panels joined by a hinge. Usage: icon.swift out.iconset
import AppKit

let out = CommandLine.arguments[1]
try! FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)
func rgb(_ h: Int) -> CGColor { CGColor(red: CGFloat(h >> 16 & 255) / 255, green: CGFloat(h >> 8 & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: 1) }
for (points, scale) in [16, 32, 128, 256, 512].flatMap({ p in [1, 2].map { (p, $0) } }) {
    let px = points * scale, s = CGFloat(px) / 1024
    let c = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    c.scaleBy(x: s, y: s)
    func gradient(_ a: Int, _ b: Int, _ from: CGPoint, _ to: CGPoint) {
        c.drawLinearGradient(CGGradient(colorsSpace: nil, colors: [rgb(a), rgb(b)] as CFArray, locations: nil)!, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    }
    let tile = CGPath(roundedRect: CGRect(x: 100, y: 100, width: 824, height: 824), cornerWidth: 186, cornerHeight: 186, transform: nil)
    c.saveGState()
    c.setShadow(offset: CGSize(width: 0, height: -12 * s), blur: 28 * s, color: CGColor(gray: 0, alpha: 0.32))
    c.addPath(tile); c.setFillColor(rgb(0x1F3A5F)); c.fillPath()
    c.restoreGState()
    c.saveGState()
    c.addPath(tile); c.clip()
    gradient(0x2F6FB5, 0x14305A, CGPoint(x: 512, y: 924), CGPoint(x: 512, y: 100))
    c.restoreGState()
    // Each leaf leans away from the hinge, like an open book seen from the front.
    func leaf(_ dir: CGFloat, _ light: Int, _ dark: Int) {
        let x = { (d: CGFloat) in 512 + dir * d }
        let p = CGMutablePath()
        p.move(to: CGPoint(x: x(14), y: 262))
        p.addLine(to: CGPoint(x: x(14), y: 726))
        p.addLine(to: CGPoint(x: x(276), y: 788)); p.addQuadCurve(to: CGPoint(x: x(300), y: 768), control: CGPoint(x: x(300), y: 792))
        p.addLine(to: CGPoint(x: x(300), y: 344)); p.addQuadCurve(to: CGPoint(x: x(276), y: 318), control: CGPoint(x: x(300), y: 324))
        p.closeSubpath()
        c.saveGState()
        c.addPath(p); c.clip()
        gradient(light, dark, CGPoint(x: x(300), y: 512), CGPoint(x: x(14), y: 512))
        c.restoreGState()
        guard px >= 64 else { return }
        for (i, len) in [150, 196, 120, 172].enumerated() {
            let y = 650 - CGFloat(i) * 88, slope: CGFloat = 0.225
            c.setStrokeColor(i == 1 ? rgb(0xF2A33A) : rgb(0x9DB4CF)); c.setLineWidth(26); c.setLineCap(.round)
            c.move(to: CGPoint(x: x(66), y: y + 20)); c.addLine(to: CGPoint(x: x(66 + CGFloat(len)), y: y + 20 + CGFloat(len) * slope)); c.strokePath()
        }
    }
    leaf(-1, 0xFFFFFF, 0xD3DEEA)
    leaf(1, 0xF4F8FC, 0xBFCEDF)
    let rep = NSBitmapImageRep(cgImage: c.makeImage()!)
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(out)/icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png"))
}
