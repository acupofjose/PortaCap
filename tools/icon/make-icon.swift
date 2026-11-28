// Builds the PortaCap app icon from the artwork in tools/icon/art.png (a PNG with a
// transparent background).
//
// Usage (from the repository root):
//   swift tools/icon/make-icon.swift [--no-tile] [--keep-iconset]
//
// By default the artwork sits on a dark teal rounded-square tile, the shape macOS app icons
// have had since Big Sur. --no-tile draws the bare artwork instead, filling the canvas.
//
// Outputs:
//   packaging/macos/PortaCap.icns   the icon the app bundle ships
//   docs/icon-preview.png           a 1024x1024 preview for humans
//   packaging/ios/Assets.xcassets/AppIcon.appiconset/AppIcon.png
//                                   the iPad icon: the same plate and artwork, but square,
//                                   opaque and filling the canvas, because iPadOS rounds the
//                                   corners itself and App Store icons may not be transparent
//
// The artwork is cropped to its visible pixels and scaled to fill the icon, so there is
// no dead space around it. Only tools present on every Mac are used (CoreGraphics, iconutil).

import CoreGraphics
import Foundation
import ImageIO

let usesTile = !CommandLine.arguments.contains("--no-tile")

/// Size of the tile as a share of the canvas. Apple's macOS icon grid is an 824 pt rounded
/// square on a 1024 pt canvas; the rest is room for the drop shadow.
let tileFraction: CGFloat = 824.0 / 1024.0
/// Share of the tile (or, without a tile, the canvas) that the artwork may fill.
let fillFraction: CGFloat = usesTile ? 0.86 : 0.95

let scriptUrl = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let toolsDir = scriptUrl.deletingLastPathComponent()
let repoRoot = toolsDir.deletingLastPathComponent().deletingLastPathComponent()
let fileManager = FileManager.default
let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!

guard let source = CGImageSourceCreateWithURL(
    toolsDir.appendingPathComponent("art.png") as CFURL, nil),
    let fullArt = CGImageSourceCreateImageAtIndex(source, 0, nil)
else { fatalError("cannot read tools/icon/art.png") }

/// The smallest rectangle (in image coordinates, origin top-left) that holds visible pixels.
func visibleBounds(of image: CGImage) -> CGRect {
    let width = image.width, height = image.height
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    pixels.withUnsafeMutableBytes { buffer in
        let context = CGContext(
            data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8,
            bytesPerRow: width * 4, space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
    }
    var minX = width, maxX = 0, minY = height, maxY = 0
    for y in 0..<height {
        for x in 0..<width where pixels[(y * width + x) * 4 + 3] > 24 {
            minX = min(minX, x); maxX = max(maxX, x); minY = min(minY, y); maxY = max(maxY, y)
        }
    }
    return CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1)
}

let art = fullArt.cropping(to: visibleBounds(of: fullArt))!

/// The plate's gradient: dark teal, lighter towards the top.
func drawPlateGradient(_ context: CGContext, rect: CGRect) {
    let gradient = CGGradient(
        colorsSpace: colorSpace,
        colors: [
            CGColor(red: 0.13, green: 0.36, blue: 0.38, alpha: 1),
            CGColor(red: 0.03, green: 0.10, blue: 0.12, alpha: 1),
        ] as CFArray, locations: [0, 1])!
    context.drawLinearGradient(
        gradient, start: CGPoint(x: 0, y: rect.maxY), end: CGPoint(x: 0, y: rect.minY), options: [])
}

/// The artwork centred in `rect`, filling `fillFraction` of it, with a soft shadow.
func drawArt(_ context: CGContext, in rect: CGRect, canvas: CGFloat) {
    let scale = rect.width * fillFraction / CGFloat(max(art.width, art.height))
    let drawSize = CGSize(width: CGFloat(art.width) * scale, height: CGFloat(art.height) * scale)
    let drawRect = CGRect(
        x: rect.midX - drawSize.width / 2, y: rect.midY - drawSize.height / 2,
        width: drawSize.width, height: drawSize.height)
    context.setShadow(
        offset: CGSize(width: 0, height: -canvas * 0.012), blur: canvas * 0.02,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.45))
    context.draw(art, in: drawRect)
}

/// The rounded-square plate behind the artwork.
func drawTile(_ context: CGContext, rect: CGRect, canvas: CGFloat) {
    let path = CGPath(
        roundedRect: rect, cornerWidth: rect.width * 0.225, cornerHeight: rect.width * 0.225,
        transform: nil)
    context.saveGState()
    context.setShadow(
        offset: CGSize(width: 0, height: -canvas * 0.012), blur: canvas * 0.03,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.5))
    context.setFillColor(CGColor(red: 0.04, green: 0.12, blue: 0.14, alpha: 1))
    context.addPath(path)
    context.fillPath()
    context.restoreGState()

    context.saveGState()
    context.addPath(path)
    context.clip()
    drawPlateGradient(context, rect: rect)
    context.restoreGState()
}

func drawIcon(pixelSize: Int) -> CGImage {
    let context = CGContext(
        data: nil, width: pixelSize, height: pixelSize, bitsPerComponent: 8, bytesPerRow: 0,
        space: colorSpace, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high
    let canvas = CGFloat(pixelSize)
    let tileSide = usesTile ? canvas * tileFraction : canvas
    let tileRect = CGRect(
        x: (canvas - tileSide) / 2, y: (canvas - tileSide) / 2, width: tileSide, height: tileSide)
    if usesTile { drawTile(context, rect: tileRect, canvas: canvas) }
    drawArt(context, in: tileRect, canvas: canvas)
    return context.makeImage()!
}

/// The iPad icon: the plate fills the whole square and there is no alpha channel.
func drawIosIcon(pixelSize: Int) -> CGImage {
    let context = CGContext(
        data: nil, width: pixelSize, height: pixelSize, bitsPerComponent: 8, bytesPerRow: 0,
        space: colorSpace, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    context.interpolationQuality = .high
    let canvas = CGFloat(pixelSize)
    let rect = CGRect(x: 0, y: 0, width: canvas, height: canvas)
    drawPlateGradient(context, rect: rect)
    drawArt(context, in: rect, canvas: canvas)
    return context.makeImage()!
}

func writePng(_ image: CGImage, to url: URL) {
    guard let destination = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil)
    else { fatalError("cannot write \(url.path)") }
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else { fatalError("cannot write \(url.path)") }
}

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

let iosIconUrl = repoRoot.appendingPathComponent(
    "packaging/ios/Assets.xcassets/AppIcon.appiconset/AppIcon.png")
writePng(drawIosIcon(pixelSize: 1024), to: iosIconUrl)
print("Wrote \(iosIconUrl.path)")
if CommandLine.arguments.contains("--keep-iconset") {
    print("Iconset left in \(iconsetUrl.path)")
} else {
    try? fileManager.removeItem(at: iconsetUrl.deletingLastPathComponent())
}
