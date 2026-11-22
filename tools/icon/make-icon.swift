// Generates the PortaCap app icon (a stylized CRT television) with CoreGraphics.
//
// Usage (from the repository root):
//   swift tools/icon/make-icon.swift [--keep-iconset]
//
// Outputs:
//   packaging/macos/PortaCap.icns   the icon the app bundle ships
//   docs/icon-preview.png           a 1024x1024 preview for humans
//
// One drawing routine renders every size, so the small sizes stay faithful to the large one.
// Fine details (scanlines, knobs, speaker grille) are skipped at tiny sizes where they would
// only turn into noise. Only tools present on every Mac are used (CoreGraphics, iconutil).

import CoreGraphics
import Foundation
import ImageIO

// MARK: - Helpers

let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!

func color(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(colorSpace: colorSpace, components: [red, green, blue, alpha])!
}

func gradient(_ stops: [(CGFloat, CGColor)]) -> CGGradient {
    CGGradient(
        colorsSpace: colorSpace,
        colors: stops.map { $0.1 } as CFArray,
        locations: stops.map { $0.0 }
    )!
}

func roundedPath(_ rect: CGRect, radius: CGFloat) -> CGPath {
    CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
}

func fillLinear(
    _ context: CGContext, path: CGPath, stops: [(CGFloat, CGColor)], from: CGPoint, to: CGPoint
) {
    context.saveGState()
    context.addPath(path)
    context.clip()
    context.drawLinearGradient(gradient(stops), start: from, end: to, options: [])
    context.restoreGState()
}

// MARK: - Drawing (all coordinates are in a 1024x1024 space, origin bottom-left)

func drawIcon(pixelSize: Int) -> CGImage {
    let context = CGContext(
        data: nil, width: pixelSize, height: pixelSize, bitsPerComponent: 8, bytesPerRow: 0,
        space: colorSpace, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    let scale = CGFloat(pixelSize) / 1024
    context.scaleBy(x: scale, y: scale)
    context.interpolationQuality = .high

    let showsDetail = pixelSize >= 64
    let showsFineDetail = pixelSize >= 128

    // Body 824 wide, plus feet below it. Together centred in the 1024 canvas.
    let bodyRect = CGRect(x: 100, y: 190, width: 824, height: 680)
    let bodyPath = roundedPath(bodyRect, radius: 150)

    drawFeet(context, bodyRect: bodyRect, showsDetail: showsDetail, scale: scale)
    drawBody(context, bodyRect: bodyRect, bodyPath: bodyPath, scale: scale)

    let screenRect = CGRect(x: 150, y: 250, width: 650, height: 560)
    drawScreen(
        context, screenRect: screenRect, showsDetail: showsDetail,
        showsFineDetail: showsFineDetail, scale: scale)

    if showsDetail {
        drawControls(context, bodyRect: bodyRect, showsFineDetail: showsFineDetail)
    }
    return context.makeImage()!
}

func drawFeet(_ context: CGContext, bodyRect: CGRect, showsDetail: Bool, scale: CGFloat) {
    let footColor = color(0.10, 0.11, 0.13)
    for footX in [bodyRect.minX + 120, bodyRect.maxX - 120 - 140] {
        let footPath = roundedPath(CGRect(x: footX, y: 140, width: 140, height: 70), radius: 28)
        context.saveGState()
        context.setShadow(
            offset: CGSize(width: 0, height: -14 * scale), blur: 24 * scale,
            color: color(0, 0, 0, 0.45))
        context.setFillColor(footColor)
        context.addPath(footPath)
        context.fillPath()
        context.restoreGState()
    }
}

func drawBody(_ context: CGContext, bodyRect: CGRect, bodyPath: CGPath, scale: CGFloat) {
    // Soft drop shadow comes from filling the body once with a shadow enabled.
    context.saveGState()
    context.setShadow(
        offset: CGSize(width: 0, height: -22 * scale), blur: 38 * scale,
        color: color(0, 0, 0, 0.5))
    context.setFillColor(color(0.12, 0.13, 0.15))
    context.addPath(bodyPath)
    context.fillPath()
    context.restoreGState()

    // Dark plastic: lighter at the top where the light hits, darker at the bottom.
    fillLinear(
        context, path: bodyPath,
        stops: [
            (0, color(0.08, 0.09, 0.10)), (0.6, color(0.17, 0.18, 0.21)),
            (1, color(0.30, 0.32, 0.36)),
        ],
        from: CGPoint(x: 0, y: bodyRect.minY), to: CGPoint(x: 0, y: bodyRect.maxY))

    // Thin rim light along the top edge so the body reads against dark backgrounds.
    context.saveGState()
    context.addPath(bodyPath)
    context.clip()
    context.setStrokeColor(color(1, 1, 1, 0.22))
    context.setLineWidth(8)
    context.addPath(roundedPath(bodyRect.insetBy(dx: 4, dy: 4), radius: 146))
    context.strokePath()
    context.restoreGState()
}

func drawScreen(
    _ context: CGContext, screenRect: CGRect, showsDetail: Bool, showsFineDetail: Bool,
    scale: CGFloat
) {
    // Recessed bezel around the glass.
    let recessRect = screenRect.insetBy(dx: -22, dy: -22)
    fillLinear(
        context, path: roundedPath(recessRect, radius: 170),
        stops: [(0, color(0.03, 0.03, 0.04)), (1, color(0.12, 0.13, 0.15))],
        from: CGPoint(x: 0, y: recessRect.minY), to: CGPoint(x: 0, y: recessRect.maxY))

    // Phosphor glow spilling onto the bezel.
    let glassPath = roundedPath(screenRect, radius: 150)
    context.saveGState()
    context.setShadow(offset: .zero, blur: 40 * scale, color: color(0.2, 1.0, 0.8, 0.55))
    context.setFillColor(color(0.1, 0.5, 0.45))
    context.addPath(glassPath)
    context.fillPath()
    context.restoreGState()

    context.saveGState()
    context.addPath(glassPath)
    context.clip()

    // Glowing phosphor with a soft vignette towards the edges.
    let center = CGPoint(x: screenRect.midX, y: screenRect.midY + 20)
    context.drawRadialGradient(
        gradient([
            (0, color(0.62, 1.00, 0.88)), (0.35, color(0.25, 0.85, 0.72)),
            (0.7, color(0.07, 0.42, 0.40)), (1, color(0.01, 0.10, 0.11)),
        ]),
        startCenter: center, startRadius: 0, endCenter: center, endRadius: 400, options: [
            .drawsAfterEndLocation
        ])

    if showsDetail { drawScanlines(context, screenRect: screenRect, isFine: showsFineDetail) }
    drawReflection(context, screenRect: screenRect)
    context.restoreGState()

    // Dark glass edge to sell the convex curve.
    context.setStrokeColor(color(0, 0, 0, 0.55))
    context.setLineWidth(10)
    context.addPath(glassPath)
    context.strokePath()
}

func drawScanlines(_ context: CGContext, screenRect: CGRect, isFine: Bool) {
    let spacing: CGFloat = isFine ? 16 : 32
    context.setFillColor(color(0, 0.08, 0.07, isFine ? 0.10 : 0.08))
    var lineY = screenRect.minY + 8
    while lineY < screenRect.maxY {
        context.fill(CGRect(x: screenRect.minX, y: lineY, width: screenRect.width, height: spacing / 3))
        lineY += spacing
    }
}

func drawReflection(_ context: CGContext, screenRect: CGRect) {
    // A diagonal band of light across the upper-left, like a window reflecting in the glass.
    let band = CGMutablePath()
    band.move(to: CGPoint(x: screenRect.minX - 10, y: screenRect.maxY + 10))
    band.addLine(to: CGPoint(x: screenRect.minX + 360, y: screenRect.maxY + 10))
    band.addLine(to: CGPoint(x: screenRect.minX - 10, y: screenRect.maxY - 360))
    band.closeSubpath()
    context.saveGState()
    // Following the glass outline (slightly inset) makes the highlight curve with the corner.
    context.addPath(roundedPath(screenRect.insetBy(dx: 18, dy: 18), radius: 132))
    context.clip()
    context.addPath(band)
    context.clip()
    context.drawLinearGradient(
        gradient([(0, color(1, 1, 1, 0.34)), (1, color(1, 1, 1, 0.03))]),
        start: CGPoint(x: screenRect.minX + 60, y: screenRect.maxY),
        end: CGPoint(x: screenRect.minX + 200, y: screenRect.maxY - 300), options: [])
    context.restoreGState()
}

func drawControls(_ context: CGContext, bodyRect: CGRect, showsFineDetail: Bool) {
    let columnX = (bodyRect.maxX + 800) / 2 - 2

    // Two knobs.
    for knobY in [CGFloat(720), CGFloat(610)] {
        let knobRect = CGRect(x: columnX - 36, y: knobY - 36, width: 72, height: 72)
        context.saveGState()
        context.setShadow(offset: CGSize(width: 0, height: -4), blur: 8, color: color(0, 0, 0, 0.6))
        context.setFillColor(color(0.2, 0.21, 0.24))
        context.fillEllipse(in: knobRect)
        context.restoreGState()
        context.drawRadialGradient(
            gradient([(0, color(0.62, 0.64, 0.68)), (1, color(0.16, 0.17, 0.20))]),
            startCenter: CGPoint(x: knobRect.midX - 8, y: knobRect.midY + 10), startRadius: 0,
            endCenter: CGPoint(x: knobRect.midX, y: knobRect.midY), endRadius: 40,
            options: [])
        context.setStrokeColor(color(0.05, 0.05, 0.06))
        context.setLineWidth(5)
        context.move(to: CGPoint(x: knobRect.midX, y: knobRect.midY))
        context.addLine(to: CGPoint(x: knobRect.midX + 18, y: knobRect.midY + 18))
        context.strokePath()
    }

    // Speaker grille.
    guard showsFineDetail else { return }
    context.setFillColor(color(0.03, 0.03, 0.04, 0.85))
    for slotIndex in 0..<5 {
        let slotY = 330 + CGFloat(slotIndex) * 32
        context.addPath(roundedPath(CGRect(x: columnX - 34, y: slotY, width: 68, height: 14), radius: 7))
        context.fillPath()
    }
}

// MARK: - Output

func writePng(_ image: CGImage, to url: URL) {
    guard let destination = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)
    else { fatalError("cannot create PNG destination for \(url.path)") }
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else { fatalError("cannot write \(url.path)") }
}

let scriptUrl = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let fileManager = FileManager.default
// The script lives in tools/icon/, so the repository root is two levels up.
let repoRoot = scriptUrl.deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent()

let iconsetUrl = fileManager.temporaryDirectory
    .appendingPathComponent("portacap-icon-\(ProcessInfo.processInfo.processIdentifier)")
    .appendingPathComponent("PortaCap.iconset")
try fileManager.createDirectory(at: iconsetUrl, withIntermediateDirectories: true)

for baseSize in [16, 32, 128, 256, 512] {
    writePng(drawIcon(pixelSize: baseSize),
             to: iconsetUrl.appendingPathComponent("icon_\(baseSize)x\(baseSize).png"))
    writePng(drawIcon(pixelSize: baseSize * 2),
             to: iconsetUrl.appendingPathComponent("icon_\(baseSize)x\(baseSize)@2x.png"))
}

try fileManager.createDirectory(
    at: repoRoot.appendingPathComponent("docs"), withIntermediateDirectories: true)
writePng(drawIcon(pixelSize: 1024), to: repoRoot.appendingPathComponent("docs/icon-preview.png"))

let icnsUrl = repoRoot.appendingPathComponent("packaging/macos/PortaCap.icns")
let iconutil = Process()
iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconsetUrl.path, "-o", icnsUrl.path]
try iconutil.run()
iconutil.waitUntilExit()
guard iconutil.terminationStatus == 0 else { fatalError("iconutil failed") }

print("Wrote \(icnsUrl.path)")
if CommandLine.arguments.contains("--keep-iconset") {
    print("Iconset left in \(iconsetUrl.path)")
} else {
    try? fileManager.removeItem(at: iconsetUrl.deletingLastPathComponent())
}
