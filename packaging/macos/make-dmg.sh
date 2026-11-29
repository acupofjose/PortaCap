#!/usr/bin/env bash
# Packs PortaCap.app into a disk image people open and drag to Applications.
#
# Usage:
#   packaging/macos/make-dmg.sh <app> <dmg-path> [signing-identity]
#
# The image holds the app and a link to /Applications, compressed (UDZO) with HFS+ so it
# mounts on every supported macOS. Its window has a drawn background with the two icons in
# fixed places, and the mounted volume has the app's icon. Both come from files in this
# directory, so nothing here drives Finder: see tools/dmg/ for how dmg/ is made.
#
# With a real identity the image itself is signed too, which notarization of the image needs;
# an ad-hoc signature on an image adds nothing, so "-" leaves it unsigned (the app inside is
# still signed by bundle.sh).

set -euo pipefail

app_dir="${1:?usage: make-dmg.sh <app> <dmg-path> [signing-identity]}"
dmg_path="${2:?usage: make-dmg.sh <app> <dmg-path> [signing-identity]}"
signing_identity="${3:--}"
script_dir="$(cd "$(dirname "$0")" && pwd)"

[ -d "$app_dir" ] || { echo "no app at $app_dir" >&2; exit 1; }

work_dir="$(mktemp -d)"
staging_dir="$work_dir/content"
mount_dir="$work_dir/volume"
scratch_path="$work_dir/scratch.dmg"
is_mounted=false
cleanup() {
    if "$is_mounted"; then
        hdiutil detach "$mount_dir" -force >/dev/null || true
    fi
    rm -rf "$work_dir"
}
trap cleanup EXIT

mkdir -p "$staging_dir/.background" "$mount_dir"
# ditto keeps the signature, extended attributes and a stapled ticket intact.
ditto "$app_dir" "$staging_dir/PortaCap.app"
ln -s /Applications "$staging_dir/Applications"
# The saved layout finds the background by this name and by the volume name "PortaCap".
cp "$script_dir/dmg/background.tiff" "$staging_dir/.background/background.tiff"
cp "$script_dir/dmg/DS_Store" "$staging_dir/.DS_Store"
cp "$script_dir/PortaCap.icns" "$staging_dir/.VolumeIcon.icns"

# Finder shows .VolumeIcon.icns only when the volume's root carries the "custom icon" flag,
# which `hdiutil create` does not copy from the folder. So the image is first made writable,
# flagged, and then compressed.
hdiutil create -volname "PortaCap" -srcfolder "$staging_dir" \
    -fs HFS+ -format UDRW -ov "$scratch_path" >/dev/null
hdiutil attach "$scratch_path" -nobrowse -noautoopen -mountpoint "$mount_dir" >/dev/null
is_mounted=true
# Finder's 32 bytes of folder information, with only the custom icon flag (0x0400) set.
xattr -wx com.apple.FinderInfo \
    "0000000000000000040000000000000000000000000000000000000000000000" "$mount_dir"
# macOS starts an event log on any writable volume; it has no place in a download.
rm -rf "$mount_dir/.fseventsd"
hdiutil detach "$mount_dir" >/dev/null
is_mounted=false

rm -f "$dmg_path"
hdiutil convert "$scratch_path" -format UDZO -imagekey zlib-level=9 -o "$dmg_path" >/dev/null

if [ "$signing_identity" != "-" ]; then
    codesign --force --timestamp --sign "$signing_identity" "$dmg_path"
    codesign --verify --strict --verbose=2 "$dmg_path"
fi
hdiutil verify "$dmg_path" >/dev/null
echo "Built $dmg_path"
