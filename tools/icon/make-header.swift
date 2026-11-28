// Draws the README banner (docs/header.png): the app icon next to the project name.
//
// Usage, from the repository root:   swift tools/icon/make-header.swift
// It reads docs/icon-preview.png, so run tools/icon/make-icon.swift first if the icon changed.

import AppKit
import CoreGraphics
import CoreText
import Foundation

let bannerWidth = 1600
let bannerHeight = 420
let iconSize: CGFloat = 320

let scriptUrl = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let repoRoot = scriptUrl.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
let iconUrl = repoRoot.appendingPathComponent("docs/icon-preview.png")
let headerUrl = repoRoot.appendingPathComponent("docs/header.png")

guard let iconSource = CGImageSourceCreateWithURL(iconUrl as CFURL, nil),
    let iconImage = CGImageSourceCreateImageAtIndex(iconSource, 0, nil)
else {
    fatalError("cannot read \(iconUrl.path)")
}

let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
let context = CGContext(
    data: nil, width: bannerWidth, height: bannerHeight, bitsPerComponent: 8, bytesPerRow: 0,
    space: colorSpace, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!

// Dark background, so the banner reads the same on light and dark README themes.
let background = CGGradient(
    colorsSpace: colorSpace,
    colors: [
        CGColor(red: 0.07, green: 0.09, blue: 0.10, alpha: 1),
        CGColor(red: 0.04, green: 0.16, blue: 0.16, alpha: 1),
    ] as CFArray, locations: [0, 1])!
context.drawLinearGradient(
    background, start: CGPoint(x: 0, y: bannerHeight), end: CGPoint(x: bannerWidth, y: 0),
    options: [])

let iconOriginY = (CGFloat(bannerHeight) - iconSize) / 2
context.draw(
    iconImage, in: CGRect(x: 90, y: iconOriginY, width: iconSize, height: iconSize))

func draw(_ text: String, size: CGFloat, weight: NSFont.Weight, alpha: CGFloat, at point: CGPoint) {
    let attributes: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: size, weight: weight),
        .foregroundColor: NSColor(white: 1, alpha: alpha),
    ]
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: attributes))
    context.textPosition = point
    CTLineDraw(line, context)
}

draw("PortaCap", size: 150, weight: .bold, alpha: 1, at: CGPoint(x: 460, y: 200))
draw("Media Capture on Windows, Mac and iPad", size: 52, weight: .regular, alpha: 0.78,
    at: CGPoint(x: 466, y: 130))

let image = context.makeImage()!
let bitmap = NSBitmapImageRep(cgImage: image)
try! bitmap.representation(using: .png, properties: [:])!.write(to: headerUrl)
print("Wrote \(headerUrl.path)")
