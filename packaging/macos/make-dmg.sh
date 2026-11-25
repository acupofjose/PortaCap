#!/usr/bin/env bash
# Packs PortaCap.app into a disk image people open and drag to Applications.
#
# Usage:
#   packaging/macos/make-dmg.sh <app> <dmg-path> [signing-identity]
#
# The image holds the app and a link to /Applications, compressed (UDZO) with HFS+ so it
# mounts on every supported macOS. With a real identity the image itself is signed too, which
# notarization of the image needs; an ad-hoc signature on an image adds nothing, so "-"
# leaves it unsigned (the app inside is still signed by bundle.sh).

set -euo pipefail

app_dir="${1:?usage: make-dmg.sh <app> <dmg-path> [signing-identity]}"
dmg_path="${2:?usage: make-dmg.sh <app> <dmg-path> [signing-identity]}"
signing_identity="${3:--}"

[ -d "$app_dir" ] || { echo "no app at $app_dir" >&2; exit 1; }

staging_dir="$(mktemp -d)"
trap 'rm -rf "$staging_dir"' EXIT
# ditto keeps the signature, extended attributes and a stapled ticket intact.
ditto "$app_dir" "$staging_dir/PortaCap.app"
ln -s /Applications "$staging_dir/Applications"

rm -f "$dmg_path"
hdiutil create -volname "PortaCap" -srcfolder "$staging_dir" \
    -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$dmg_path" >/dev/null

if [ "$signing_identity" != "-" ]; then
    codesign --force --timestamp --sign "$signing_identity" "$dmg_path"
    codesign --verify --strict --verbose=2 "$dmg_path"
fi
hdiutil verify "$dmg_path" >/dev/null
echo "Built $dmg_path"
