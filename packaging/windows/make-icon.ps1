<#
.SYNOPSIS
Builds packaging\windows\portacap.ico from the Mac icon, so both systems look the same.

.DESCRIPTION
Takes the 1024x1024 picture out of packaging\macos\PortaCap.icns (artwork on its teal tile,
drawn by tools\icon\make-icon.swift from tools\icon\art.png), trims most of the transparent
margin macOS icons carry (Windows icons fill their square), and writes one .ico holding all
the sizes Explorer, the taskbar and Alt+Tab ask for. Sizes below 256 are stored as 32-bit
bitmaps, which every resource compiler and old API reads; 256 is stored as PNG.

Run it again after the artwork changes, and commit the new .ico. Works in Windows PowerShell
5.1 and needs nothing installed.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File packaging\windows\make-icon.ps1
#>
[CmdletBinding()]
param()

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$repositoryRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$icnsPath = Join-Path $repositoryRoot 'packaging\macos\PortaCap.icns'
$iconPath = Join-Path $PSScriptRoot 'portacap.ico'

$iconSizes = @(16, 20, 24, 32, 40, 48, 64, 96, 128, 256)
# Transparent border cut from each side of the 1024 pixel Mac picture. The tile starts 100
# pixels in; keeping 36 of them leaves room for its drop shadow.
$cropMargin = 64

# Returns the bytes of one entry of an .icns file: 4 byte type, 4 byte big-endian length
# (header included), then the data.
function Get-IcnsEntry([byte[]]$Icns, [string]$Type) {
    $offset = 8
    while ($offset + 8 -le $Icns.Length) {
        $entryType = [Text.Encoding]::ASCII.GetString($Icns, $offset, 4)
        $lengthBytes = [byte[]]$Icns[($offset + 4)..($offset + 7)]
        [Array]::Reverse($lengthBytes)
        $length = [BitConverter]::ToInt32($lengthBytes, 0)
        if ($length -lt 8) { break }
        if ($entryType -eq $Type) {
            $data = New-Object byte[] ($length - 8)
            [Array]::Copy($Icns, $offset + 8, $data, 0, $data.Length)
            return , $data
        }
        $offset += $length
    }
    throw "no '$Type' entry in $icnsPath"
}

# Scales the cropped source picture to a square of the given size.
function New-ScaledBitmap([System.Drawing.Image]$Source, [int]$Size) {
    $format = [System.Drawing.Imaging.PixelFormat]::Format32bppArgb
    $bitmap = New-Object System.Drawing.Bitmap -ArgumentList $Size, $Size, $format
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $attributes = New-Object System.Drawing.Imaging.ImageAttributes
    try {
        $graphics.CompositingMode = 'SourceCopy'
        $graphics.CompositingQuality = 'HighQuality'
        $graphics.InterpolationMode = 'HighQualityBicubic'
        $graphics.PixelOffsetMode = 'HighQuality'
        # Without mirrored wrapping, the filter blends the edge with transparent black.
        $attributes.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
        $target = New-Object System.Drawing.Rectangle -ArgumentList 0, 0, $Size, $Size
        $side = $Source.Width - 2 * $cropMargin
        $graphics.DrawImage($Source, $target, $cropMargin, $cropMargin, $side, $side,
            [System.Drawing.GraphicsUnit]::Pixel, $attributes)
    } finally {
        $attributes.Dispose()
        $graphics.Dispose()
    }
    return $bitmap
}

# The pixels as rows of blue, green, red, alpha bytes, top row first.
function Get-BgraBytes([System.Drawing.Bitmap]$Bitmap) {
    $area = New-Object System.Drawing.Rectangle -ArgumentList 0, 0, $Bitmap.Width, $Bitmap.Height
    $data = $Bitmap.LockBits($area, 'ReadOnly', 'Format32bppArgb')
    try {
        $bytes = New-Object byte[] ($data.Stride * $data.Height)
        [Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
    } finally {
        $Bitmap.UnlockBits($data)
    }
    return , $bytes
}

# An icon image in bitmap form: header (height doubled to count the mask), pixels bottom row
# first, then a 1 bit per pixel mask that marks the fully transparent pixels.
function ConvertTo-IconBitmap([System.Drawing.Bitmap]$Bitmap) {
    $size = $Bitmap.Width
    $pixels = Get-BgraBytes $Bitmap
    $rowBytes = $size * 4
    $maskRowBytes = [int][Math]::Floor(($size + 31) / 32) * 4
    $mask = New-Object byte[] ($maskRowBytes * $size)
    $stream = New-Object IO.MemoryStream
    $writer = New-Object IO.BinaryWriter -ArgumentList $stream
    $writer.Write([int]40)
    $writer.Write([int]$size)
    $writer.Write([int]($size * 2))
    $writer.Write([int16]1)
    $writer.Write([int16]32)
    $writer.Write([int]0)
    $writer.Write([int]($rowBytes * $size + $mask.Length))
    foreach ($unused in 1..4) { $writer.Write([int]0) }
    for ($row = $size - 1; $row -ge 0; $row--) {
        $writer.Write($pixels, $row * $rowBytes, $rowBytes)
        $maskStart = ($size - 1 - $row) * $maskRowBytes
        for ($column = 0; $column -lt $size; $column++) {
            if ($pixels[$row * $rowBytes + $column * 4 + 3] -eq 0) {
                $index = $maskStart + [int][Math]::Floor($column / 8)
                $mask[$index] = $mask[$index] -bor (0x80 -shr ($column % 8))
            }
        }
    }
    $writer.Write($mask)
    $writer.Flush()
    return , $stream.ToArray()
}

function ConvertTo-Png([System.Drawing.Bitmap]$Bitmap) {
    $stream = New-Object IO.MemoryStream
    $Bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    return , $stream.ToArray()
}

# Writes the .ico container: a 6 byte header, one 16 byte directory entry per image, then
# the images. A width or height byte of 0 means 256.
function Write-IconFile([string]$Path, [int[]]$Sizes, [object[]]$Images) {
    $stream = New-Object IO.MemoryStream
    $writer = New-Object IO.BinaryWriter -ArgumentList $stream
    $writer.Write([int16]0)
    $writer.Write([int16]1)
    $writer.Write([int16]$Sizes.Count)
    $offset = 6 + 16 * $Sizes.Count
    for ($index = 0; $index -lt $Sizes.Count; $index++) {
        $dimension = [byte]($Sizes[$index] % 256)
        $writer.Write($dimension)
        $writer.Write($dimension)
        $writer.Write([byte]0)
        $writer.Write([byte]0)
        $writer.Write([int16]1)
        $writer.Write([int16]32)
        $writer.Write([int]$Images[$index].Length)
        $writer.Write([int]$offset)
        $offset += $Images[$index].Length
    }
    foreach ($image in $Images) { $writer.Write([byte[]]$image) }
    $writer.Flush()
    [IO.File]::WriteAllBytes($Path, $stream.ToArray())
}

$png = Get-IcnsEntry ([IO.File]::ReadAllBytes($icnsPath)) 'ic10'
$sourceStream = New-Object IO.MemoryStream -ArgumentList (, $png)
$source = [System.Drawing.Image]::FromStream($sourceStream)
try {
    $images = foreach ($size in $iconSizes) {
        $bitmap = New-ScaledBitmap $source $size
        try {
            if ($size -ge 256) { , (ConvertTo-Png $bitmap) }
            else { , (ConvertTo-IconBitmap $bitmap) }
        } finally {
            $bitmap.Dispose()
        }
    }
} finally {
    $source.Dispose()
}

Write-IconFile $iconPath $iconSizes $images
Write-Host "Wrote $iconPath ($($iconSizes -join ', ') pixels)"
