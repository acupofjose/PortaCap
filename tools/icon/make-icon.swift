// Builds the PortaCap app icon from the artwork in tools/icon/art-cutout.png.
//
// Usage (from the repository root):
//   swift tools/icon/cut-out-background.swift   # only when tools/icon/source-art.jpg changes
//   swift tools/icon/make-icon.swift [--keep-iconset]
//
// Outputs:
//   packaging/macos/PortaCap.icns   the icon the app bundle ships
//   docs/icon-preview.png           a 1024x1024 preview for humans
//
// The artwork is cropped to its visible pixels and scaled to fill the icon, so there is
// no dead space around it. Only tools present on every Mac are used (CoreGraphics, iconutil).

import CoreGraphics
import Foundation
import ImageIO

/// Share of the icon's width or height the artwork may fill. The rest is a thin margin
/// that keeps the soft shadow from being clipped.
let fillFraction: CGFloat = 0.95

let scriptUrl = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let toolsDir = scriptUrl.deletingLastPathComponent()
let repoRoot = toolsDir.deletingLastPathComponent().deletingLastPathComponent()
let fileManager = FileManager.default
let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!

guard let source = CGImageSourceCreateWithURL(
    toolsDir.appendingPathComponent("art-cutout.png") as CFURL, nil),
    let fullArt = CGImageSourceCreateImageAtIndex(source, 0, nil)
else { fatalError("run tools/icon/cut-out-background.swift first") }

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

func drawIcon(pixelSize: Int) -> CGImage {
    let context = CGContext(
        data: nil, width: pixelSize, height: pixelSize, bitsPerComponent: 8, bytesPerRow: 0,
        space: colorSpace, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high
    let canvas = CGFloat(pixelSize)
    let scale = canvas * fillFraction / CGFloat(max(art.width, art.height))
    let drawSize = CGSize(width: CGFloat(art.width) * scale, height: CGFloat(art.height) * scale)
    let drawRect = CGRect(
        x: (canvas - drawSize.width) / 2, y: (canvas - drawSize.height) / 2,
        width: drawSize.width, height: drawSize.height)
    context.setShadow(
        offset: CGSize(width: 0, height: -canvas * 0.012), blur: canvas * 0.02,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.45))
    context.draw(art, in: drawRect)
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
if CommandLine.arguments.contains("--keep-iconset") {
    print("Iconset left in \(iconsetUrl.path)")
} else {
    try? fileManager.removeItem(at: iconsetUrl.deletingLastPathComponent())
}
