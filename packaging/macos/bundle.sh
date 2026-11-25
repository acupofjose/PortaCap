#!/usr/bin/env bash
# Builds PortaCap.app around a compiled binary, signs it, and packs it into a disk image.
#
# Usage:
#   packaging/macos/bundle.sh <binary> <output-dir> [signing-identity]
#
# The signing identity defaults to "-" (ad-hoc), which runs on the machine
# that built it. For other Macs use a "Developer ID Application: ..." identity
# and notarize afterwards with notarize.sh (see docs/DEVELOPMENT.md).
#
# Environment:
#   PORTACAP_VERSION  version string for Info.plist (default: from Cargo.toml)
#   PORTACAP_BUILD    build number (default: git commit count)

set -euo pipefail

binary_path="${1:?usage: bundle.sh <binary> <output-dir> [signing-identity]}"
output_dir="${2:?usage: bundle.sh <binary> <output-dir> [signing-identity]}"
signing_identity="${3:--}"

script_dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$script_dir/../.." && pwd)"

version="${PORTACAP_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo_root/Cargo.toml" | head -n 1)}"
build_number="${PORTACAP_BUILD:-$(git -C "$repo_root" rev-list --count HEAD 2>/dev/null || echo 1)}"

app_dir="$output_dir/PortaCap.app"
rm -rf "$app_dir"
mkdir -p "$app_dir/Contents/MacOS" "$app_dir/Contents/Resources"

cp "$binary_path" "$app_dir/Contents/MacOS/portacap"
sed -e "s/__VERSION__/$version/" -e "s/__BUILD__/$build_number/" \
    "$script_dir/Info.plist" > "$app_dir/Contents/Info.plist"
plutil -lint "$app_dir/Contents/Info.plist"

# Finder, the Dock and the app switcher read the icon from Resources, named by
# CFBundleIconFile in Info.plist. Regenerate with: swift tools/icon/make-icon.swift
cp "$script_dir/PortaCap.icns" "$app_dir/Contents/Resources/PortaCap.icns"

# Hardened runtime + entitlements, so camera/microphone behave the same as
# in a notarized release build. A real identity also gets Apple's secure timestamp,
# which notarization requires; an ad-hoc signature has no use for one (and signing
# offline then still works).
if [ "$signing_identity" = "-" ]; then
    timestamp_flag="--timestamp=none"
else
    timestamp_flag="--timestamp"
fi
codesign --force --deep --options runtime "$timestamp_flag" \
    --entitlements "$script_dir/entitlements.plist" \
    --sign "$signing_identity" "$app_dir"
codesign --verify --strict --verbose=2 "$app_dir"

"$script_dir/make-dmg.sh" "$app_dir" "$output_dir/PortaCap-$version-macos-arm64.dmg" \
    "$signing_identity"
