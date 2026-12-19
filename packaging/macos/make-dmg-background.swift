import AppKit
import Foundation

let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
let out = root.appendingPathComponent("packaging/macos/dmg-background.png")
let width = 800
let height = 480
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height,
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bitmapFormat: [], bytesPerRow: 0, bitsPerPixel: 0)!
rep.size = NSSize(width: width, height: height)
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

NSGradient(colors: [
    NSColor(calibratedRed: 0.12, green: 0.10, blue: 0.15, alpha: 1),
    NSColor(calibratedRed: 0.025, green: 0.035, blue: 0.07, alpha: 1),
])!.draw(in: NSRect(x: 0, y: 0, width: width, height: height), angle: 35)

let signal = NSBezierPath()
signal.move(to: NSPoint(x: 0, y: 62))
signal.line(to: NSPoint(x: 0, y: 120))
signal.line(to: NSPoint(x: 800, y: 382))
signal.line(to: NSPoint(x: 800, y: 324))
signal.close()
NSColor(calibratedRed: 1, green: 0.35, blue: 0.22, alpha: 0.11).setFill()
signal.fill()

for i in 0..<5 {
    let line = NSBezierPath()
    line.move(to: NSPoint(x: 34, y: CGFloat(110 + i * 12)))
    line.line(to: NSPoint(x: 180, y: CGFloat(110 + i * 12)))
    line.lineWidth = 1
    NSColor(calibratedRed: 1, green: 0.48, blue: 0.30, alpha: 0.18).setStroke()
    line.stroke()
}

if let logo = NSImage(contentsOf: root.appendingPathComponent("assets/icons/gearapp.png")) {
    logo.draw(in: NSRect(x: 34, y: 392, width: 54, height: 54), from: .zero, operation: .sourceOver, fraction: 1)
}
func draw(_ value: String, x: CGFloat, y: CGFloat, size: CGFloat, color: NSColor, weight: NSFont.Weight = .regular) {
    NSAttributedString(string: value, attributes: [
        .font: NSFont.systemFont(ofSize: size, weight: weight),
        .foregroundColor: color,
    ]).draw(at: NSPoint(x: x, y: y))
}
draw("GearApp", x: 104, y: 414, size: 24, color: .white, weight: .semibold)
draw("A clean path from download to control", x: 105, y: 395, size: 12, color: NSColor(calibratedRed: 0.76, green: 0.72, blue: 0.84, alpha: 1))
draw("DROP", x: 350, y: 263, size: 11, color: NSColor(calibratedRed: 1, green: 0.55, blue: 0.38, alpha: 0.9), weight: .semibold)
draw("GearApp → Applications", x: 325, y: 238, size: 14, color: .white, weight: .medium)
let arrow = NSBezierPath()
arrow.move(to: NSPoint(x: 292, y: 220))
arrow.line(to: NSPoint(x: 508, y: 220))
arrow.lineWidth = 2
NSColor(calibratedRed: 1, green: 0.45, blue: 0.30, alpha: 0.85).setStroke()
arrow.stroke()
draw("Eject when finished", x: 34, y: 22, size: 10, color: NSColor(calibratedRed: 0.66, green: 0.63, blue: 0.76, alpha: 1))

NSGraphicsContext.restoreGraphicsState()
try rep.representation(using: .png, properties: [:])!.write(to: out)
