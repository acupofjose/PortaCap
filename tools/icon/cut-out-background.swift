// Removes the background from tools/icon/source-art.jpg.
//
// Usage, from the repository root:   swift tools/icon/cut-out-background.swift
// Writes tools/icon/art-cutout.png (the artwork on a transparent background).
//
// The source image has a checkerboard drawn into its pixels (as an image generator's idea of
// "transparent"). Colour-keying that pattern would eat into the monitor's grey metal, so this
// uses macOS's own foreground-subject detection, the same engine as "Remove Background" in
// Preview and Finder's Quick Actions. Needs macOS 14 or later.

import AppKit
import CoreImage
import Foundation
import Vision

let scriptUrl = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let toolsDir = scriptUrl.deletingLastPathComponent()
let sourceUrl = toolsDir.appendingPathComponent("source-art.jpg")
let outputUrl = toolsDir.appendingPathComponent("art-cutout.png")

guard let sourceImage = CIImage(contentsOf: sourceUrl) else { fatalError("cannot read \(sourceUrl.path)") }

let request = VNGenerateForegroundInstanceMaskRequest()
let handler = VNImageRequestHandler(ciImage: sourceImage, options: [:])
try handler.perform([request])
guard let observation = request.results?.first else { fatalError("no foreground subject found") }

let maskBuffer = try observation.generateScaledMaskForImage(
    forInstances: observation.allInstances, from: handler)
let mask = CIImage(cvPixelBuffer: maskBuffer)

// Pull the mask in by a pixel so no checkerboard fringe survives on the outline.
let tightenedMask = mask.applyingFilter("CIMorphologyMinimum", parameters: [kCIInputRadiusKey: 1.0])
let cutout = sourceImage.applyingFilter(
    "CIBlendWithMask",
    parameters: [
        kCIInputBackgroundImageKey: CIImage.empty(),
        kCIInputMaskImageKey: tightenedMask,
    ])

let context = CIContext()
let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
guard let rendered = context.createCGImage(
    cutout, from: sourceImage.extent, format: .RGBA8, colorSpace: colorSpace)
else { fatalError("could not render the cut-out") }
let bitmap = NSBitmapImageRep(cgImage: rendered)
try bitmap.representation(using: .png, properties: [:])!.write(to: outputUrl)
print("Wrote \(outputUrl.path)")
