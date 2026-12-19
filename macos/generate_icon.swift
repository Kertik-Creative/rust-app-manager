import AppKit
import CoreGraphics
import Foundation

guard CommandLine.arguments.count >= 2 else {
    fputs("Usage: swift generate_icon.swift <output-AppIcon.icns>\n", stderr)
    exit(1)
}

let outputIcnsPath = CommandLine.arguments[1]
let fm = FileManager.default
let workDir = fm.temporaryDirectory.appendingPathComponent("mac-app-manager-icon-\(UUID().uuidString)", isDirectory: true)
let iconsetDir = workDir.appendingPathComponent("AppIcon.iconset", isDirectory: true)
try fm.createDirectory(at: iconsetDir, withIntermediateDirectories: true)
defer { try? fm.removeItem(at: workDir) }

func renderIconPNG(pixelSize: Int, to url: URL) throws {
    let s = CGFloat(pixelSize)
    let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
    guard let ctx = CGContext(
        data: nil,
        width: pixelSize,
        height: pixelSize,
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: colorSpace,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else {
        throw NSError(domain: "IconGen", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to create CGContext"])
    }

    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    ctx.clear(CGRect(x: 0, y: 0, width: s, height: s))

    // Apple HIG macOS squircle bounds (~80.5% of canvas so Dock sizing matches system apps).
    let inset = s * 0.0975
    let bodyRect = CGRect(x: inset, y: inset, width: s - inset * 2, height: s - inset * 2)
    let corner = bodyRect.width * 0.225
    let bodyPath = CGPath(roundedRect: bodyRect, cornerWidth: corner, cornerHeight: corner, transform: nil)

    // Soft outer drop shadow for 64px+.
    if pixelSize >= 64 {
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: -s * 0.018),
            blur: s * 0.04,
            color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.30)
        )
        ctx.setFillColor(CGColor(srgbRed: 0.20, green: 0.25, blue: 0.65, alpha: 1.0))
        ctx.addPath(bodyPath)
        ctx.fillPath()
        ctx.restoreGState()
    }

    // Indigo -> Azure diagonal gradient fill.
    ctx.saveGState()
    ctx.addPath(bodyPath)
    ctx.clip()
    let gradColors = [
        CGColor(srgbRed: 91.0 / 255.0, green: 95.0 / 255.0, blue: 199.0 / 255.0, alpha: 1.0),
        CGColor(srgbRed: 0.0 / 255.0, green: 120.0 / 255.0, blue: 212.0 / 255.0, alpha: 1.0),
    ] as CFArray
    let locs: [CGFloat] = [0.0, 1.0]
    if let grad = CGGradient(colorsSpace: colorSpace, colors: gradColors, locations: locs) {
        ctx.drawLinearGradient(
            grad,
            start: CGPoint(x: bodyRect.minX, y: bodyRect.maxY),
            end: CGPoint(x: bodyRect.maxX, y: bodyRect.minY),
            options: []
        )
    }
    // Subtle top-edge inner highlight.
    ctx.setStrokeColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.22))
    ctx.setLineWidth(max(1.0, s * 0.012))
    ctx.addPath(bodyPath)
    ctx.strokePath()
    ctx.restoreGState()

    // 2x2 rounded app tiles inside the squircle (top-right tile highlighted sky-cyan).
    let innerPad = bodyRect.width * 0.215
    let gap = bodyRect.width * 0.085
    let tileSize = (bodyRect.width - innerPad * 2 - gap) / 2.0
    let tileRadius = max(1.0, tileSize * 0.23)

    let whiteTile = CGColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.95)
    let cyanTile = CGColor(srgbRed: 125.0 / 255.0, green: 211.0 / 255.0, blue: 252.0 / 255.0, alpha: 1.0)

    for row in 0..<2 {
        for col in 0..<2 {
            // CGContext y=0 is bottom: row 0 = bottom, row 1 = top.
            let tx = bodyRect.minX + innerPad + CGFloat(col) * (tileSize + gap)
            let ty = bodyRect.minY + innerPad + CGFloat(row) * (tileSize + gap)
            let tileRect = CGRect(x: tx, y: ty, width: tileSize, height: tileSize)
            let tilePath = CGPath(roundedRect: tileRect, cornerWidth: tileRadius, cornerHeight: tileRadius, transform: nil)

            ctx.saveGState()
            if pixelSize >= 64 {
                ctx.setShadow(
                    offset: CGSize(width: 0, height: -s * 0.008),
                    blur: s * 0.018,
                    color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.18)
                )
            }
            let isTopRight = (row == 1 && col == 1)
            ctx.setFillColor(isTopRight ? cyanTile : whiteTile)
            ctx.addPath(tilePath)
            ctx.fillPath()
            ctx.restoreGState()
        }
    }

    guard let cgImage = ctx.makeImage() else {
        throw NSError(domain: "IconGen", code: 2, userInfo: [NSLocalizedDescriptionKey: "Failed to create CGImage"])
    }
    let rep = NSBitmapImageRep(cgImage: cgImage)
    rep.size = NSSize(width: pixelSize, height: pixelSize)
    guard let pngData = rep.representation(using: .png, properties: [:]) else {
        throw NSError(domain: "IconGen", code: 3, userInfo: [NSLocalizedDescriptionKey: "Failed to encode PNG"])
    }
    try pngData.write(to: url, options: .atomic)
}

let entries: [(String, Int)] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
]

for (filename, px) in entries {
    try renderIconPNG(pixelSize: px, to: iconsetDir.appendingPathComponent(filename))
}

let outURL = URL(fileURLWithPath: outputIcnsPath)
try fm.createDirectory(at: outURL.deletingLastPathComponent(), withIntermediateDirectories: true)

let proc = Process()
proc.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
proc.arguments = ["-c", "icns", iconsetDir.path, "-o", outURL.path]
try proc.run()
proc.waitUntilExit()
guard proc.terminationStatus == 0 else {
    fputs("iconutil failed with status \(proc.terminationStatus)\n", stderr)
    exit(proc.terminationStatus)
}
print("Generated \(outURL.path)")
