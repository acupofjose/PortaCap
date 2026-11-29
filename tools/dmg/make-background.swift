// Draws the picture behind the icons in the Mac disk image's window:
// packaging/macos/dmg/background.tiff, which holds a 1x and a 2x version.
//
// Usage, from the repository root:   swift tools/dmg/make-background.swift
//
// The icon positions here must match tools/dmg/make-layout.sh. All measurements are in points
// from the window's top-left corner, as Finder counts them.

import AppKit
import CoreGraphics
import CoreText
import Foundation

let windowWidth: CGFloat = 660
let windowHeight: CGFloat = 400
/// Centres of the app icon and the Applications link, and the size Finder draws them at.
let appCentre = CGPoint(x: 170, y: 222)
let applicationsCentre = CGPoint(x: 490, y: 222)
let iconSize: CGFloat = 128

/// Finder writes names under icons in black on a picture background (seen on macOS 26 in dark
/// mode), so each name gets a light plate: the dark backdrop alone would hide it.
let namePlate = CGColor(red: 0.64, green: 0.77, blue: 0.78, alpha: 1)
let namePlateSize = CGSize(width: 124, height: 22)
/// Distance from an icon's centre down to the middle of its name.
let nameOffset: CGFloat = 83

/// The colour bars of the monitor in the app icon, left to right.
let colourBars: [(CGFloat, CGFloat, CGFloat)] = [
    (0.92, 0.92, 0.92), (0.96, 0.84, 0.20), (0.12, 0.84, 0.88), (0.20, 0.80, 0.28),
    (0.84, 0.14, 0.84), (0.87, 0.07, 0.09), (0.06, 0.20, 0.76),
]
let colourBarHeight: CGFloat = 8

let scriptUrl = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let repoRoot = scriptUrl.deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent()
let outputUrl = repoRoot.appendingPathComponent("packaging/macos/dmg/background.tiff")
let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!

/// A point given from the top-left corner, in Core Graphics' bottom-left coordinates.
func flipped(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
    CGPoint(x: x, y: windowHeight - y)
}

func white(_ alpha: CGFloat) -> CGColor {
    CGColor(red: 1, green: 1, blue: 1, alpha: alpha)
}

/// The dark teal of the app icon and the README banner.
func drawBackdrop(_ context: CGContext) {
    let gradient = CGGradient(
        colorsSpace: colorSpace,
        colors: [
            CGColor(red: 0.07, green: 0.09, blue: 0.10, alpha: 1),
            CGColor(red: 0.04, green: 0.19, blue: 0.20, alpha: 1),
        ] as CFArray, locations: [0, 1])!
    context.drawLinearGradient(
        gradient, start: flipped(0, 0), end: flipped(windowWidth, windowHeight),
        options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
}

/// A soft light behind the app icon, so it stands out from the dark backdrop.
func drawGlow(_ context: CGContext, at centre: CGPoint) {
    let gradient = CGGradient(
        colorsSpace: colorSpace,
        colors: [
            CGColor(red: 0.30, green: 0.80, blue: 0.80, alpha: 0.22),
            CGColor(red: 0.30, green: 0.80, blue: 0.80, alpha: 0),
        ] as CFArray, locations: [0, 1])!
    let middle = flipped(centre.x, centre.y)
    context.drawRadialGradient(
        gradient, startCenter: middle, startRadius: 0, endCenter: middle, endRadius: 140,
        options: [])
}

/// A rounded square marking where an icon sits.
func drawIconSeat(_ context: CGContext, at centre: CGPoint) {
    let side = iconSize + 12
    let origin = flipped(centre.x - side / 2, centre.y + side / 2)
    let path = CGPath(
        roundedRect: CGRect(origin: origin, size: CGSize(width: side, height: side)),
        cornerWidth: 28, cornerHeight: 28, transform: nil)
    context.setFillColor(white(0.05))
    context.addPath(path)
    context.fillPath()
    context.setStrokeColor(white(0.10))
    context.setLineWidth(1)
    context.addPath(path)
    context.strokePath()
}

func drawNamePlate(_ context: CGContext, under centre: CGPoint) {
    let origin = flipped(
        centre.x - namePlateSize.width / 2, centre.y + nameOffset + namePlateSize.height / 2)
    let radius = namePlateSize.height / 2
    context.setFillColor(namePlate)
    context.addPath(
        CGPath(
            roundedRect: CGRect(origin: origin, size: namePlateSize), cornerWidth: radius,
            cornerHeight: radius, transform: nil))
    context.fillPath()
}

/// Three chevrons pointing from the app to the Applications folder, brighter as they go.
func drawArrow(_ context: CGContext) {
    let middle = (appCentre.x + applicationsCentre.x) / 2
    context.setLineWidth(7)
    context.setLineCap(.round)
    context.setLineJoin(.round)
    for (index, alpha) in [0.30, 0.55, 0.90].enumerated() {
        let tip = middle + CGFloat(index - 1) * 28 + 8
        context.setStrokeColor(CGColor(red: 0.45, green: 0.90, blue: 0.90, alpha: alpha))
        context.move(to: flipped(tip - 16, appCentre.y - 20))
        context.addLine(to: flipped(tip, appCentre.y))
        context.addLine(to: flipped(tip - 16, appCentre.y + 20))
        context.strokePath()
    }
}

/// Text centred across the window, with its baseline `baseline` points from the top.
func drawCentred(
    _ context: CGContext, _ text: String, size: CGFloat, weight: NSFont.Weight, alpha: CGFloat,
    baseline: CGFloat
) {
    let attributes: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: size, weight: weight),
        .foregroundColor: NSColor(white: 1, alpha: alpha),
    ]
    let line = CTLineCreateWithAttributedString(
        NSAttributedString(string: text, attributes: attributes))
    let width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
    context.textPosition = flipped((windowWidth - width) / 2, baseline)
    CTLineDraw(line, context)
}

func drawColourBars(_ context: CGContext) {
    let barWidth = windowWidth / CGFloat(colourBars.count)
    for (index, colour) in colourBars.enumerated() {
        context.setFillColor(CGColor(red: colour.0, green: colour.1, blue: colour.2, alpha: 1))
        // One extra point of width hides the seams that fractional edges would leave.
        context.fill(
            CGRect(
                x: CGFloat(index) * barWidth, y: windowHeight - colourBarHeight,
                width: barWidth + 1, height: colourBarHeight))
    }
}

func drawBackground(scale: Int) -> CGImage {
    let context = CGContext(
        data: nil, width: Int(windowWidth) * scale, height: Int(windowHeight) * scale,
        bitsPerComponent: 8, bytesPerRow: 0, space: colorSpace,
        bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    context.scaleBy(x: CGFloat(scale), y: CGFloat(scale))
    drawBackdrop(context)
    drawGlow(context, at: appCentre)
    for centre in [appCentre, applicationsCentre] {
        drawIconSeat(context, at: centre)
        drawNamePlate(context, under: centre)
    }
    drawArrow(context)
    drawColourBars(context)
    drawCentred(context, "PortaCap", size: 36, weight: .bold, alpha: 1, baseline: 72)
    drawCentred(
        context, "Drag PortaCap to Applications to install", size: 15, weight: .regular,
        alpha: 0.75, baseline: 100)
    return context.makeImage()!
}

func writePng(scale: Int, to url: URL) throws {
    let bitmap = NSBitmapImageRep(cgImage: drawBackground(scale: scale))
    guard let data = bitmap.representation(using: .png, properties: [:]) else {
        fatalError("cannot encode the background")
    }
    try data.write(to: url)
}

let workUrl = FileManager.default.temporaryDirectory
    .appendingPathComponent("portacap-dmg-\(ProcessInfo.processInfo.processIdentifier)")
try FileManager.default.createDirectory(at: workUrl, withIntermediateDirectories: true)
defer { try? FileManager.default.removeItem(at: workUrl) }
try FileManager.default.createDirectory(
    at: outputUrl.deletingLastPathComponent(), withIntermediateDirectories: true)

let single = workUrl.appendingPathComponent("background.png")
let double = workUrl.appendingPathComponent("background@2x.png")
try writePng(scale: 1, to: single)
try writePng(scale: 2, to: double)

// Finder picks the sharp version on Retina screens from a TIFF that holds both.
let tiffutil = Process()
tiffutil.executableURL = URL(fileURLWithPath: "/usr/bin/tiffutil")
tiffutil.arguments = ["-cathidpicheck", single.path, double.path, "-out", outputUrl.path]
try tiffutil.run()
tiffutil.waitUntilExit()
guard tiffutil.terminationStatus == 0 else { fatalError("tiffutil failed") }

print("Wrote \(outputUrl.path)")
