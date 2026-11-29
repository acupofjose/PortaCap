#!/usr/bin/env bash
# Builds PortaCap.app for the iOS simulator on this Mac and signs it ad hoc.
#
# Usage:
#   packaging/ios/bundle-simulator.sh <output-dir> [extra cargo arguments...]
#
# For example `packaging/ios/bundle-simulator.sh target/ios --release`. On a Mac without
# Xcode's Metal Toolchain add `--features runtime-shaders` (or run
# `xcodebuild -downloadComponent MetalToolchain` once).
#
# The simulator has no external cameras, so start the app with the fake device:
#   xcrun simctl install booted <output-dir>/PortaCap.app
#   SIMCTL_CHILD_PORTACAP_FAKE=normal xcrun simctl launch --console booted com.acupofjose.portacap
#
# Environment:
#   PORTACAP_VERSION  version string for Info.plist (default: from Cargo.toml)
#   PORTACAP_BUILD    build number (default: git commit count)

set -euo pipefail

output_dir="${1:?usage: bundle-simulator.sh <output-dir> [extra cargo arguments...]}"
shift

script_dir="$(cd "$(dirname "$0")" && pwd)"
repo_root="$(cd "$script_dir/../.." && pwd)"
target="aarch64-apple-ios-sim"

# Compiles Assets.xcassets (the app icon, made by tools/icon/make-icon.swift) into the bundle
# as Xcode would, and adds the icon keys actool reports to the bundle's Info.plist.
add_app_icon() {
    local app="$1"
    local partial_plist
    partial_plist="$(mktemp -t portacap-icon).plist"
    xcrun actool "$script_dir/Assets.xcassets" --compile "$app" --platform iphonesimulator \
        --minimum-deployment-target 17.0 --target-device ipad --app-icon AppIcon \
        --output-partial-info-plist "$partial_plist" --output-format human-readable-text \
        > /dev/null
    /usr/libexec/PlistBuddy -c "Merge $partial_plist" "$app/Info.plist" > /dev/null
    rm -f "$partial_plist"
}

version="${PORTACAP_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo_root/Cargo.toml" | head -n 1)}"
build_number="${PORTACAP_BUILD:-$(git -C "$repo_root" rev-list --count HEAD 2>/dev/null || echo 1)}"

# Matches MinimumOSVersion in Info.plist.
export IPHONEOS_DEPLOYMENT_TARGET=17.0
cargo build --manifest-path "$repo_root/Cargo.toml" -p portacap-app --target "$target" "$@"

profile="debug"
for argument in "$@"; do
    if [ "$argument" = "--release" ]; then profile="release"; fi
done
target_dir="${CARGO_TARGET_DIR:-$repo_root/target}"
binary_path="$target_dir/$target/$profile/portacap"

app_dir="$output_dir/PortaCap.app"
rm -rf "$app_dir"
mkdir -p "$app_dir"
cp "$binary_path" "$app_dir/portacap"
# Info.plist names Xcode build settings (PortaCap.xcodeproj); fill them in by hand here.
sed -e "s/\$(MARKETING_VERSION)/$version/" -e "s/\$(CURRENT_PROJECT_VERSION)/$build_number/" \
    -e "s/\$(EXECUTABLE_NAME)/portacap/" \
    -e "s/\$(PRODUCT_BUNDLE_IDENTIFIER)/com.acupofjose.portacap/" \
    "$script_dir/Info.plist" > "$app_dir/Info.plist"
# iPad only: iPhones do not offer external cameras to apps (D-021). Xcode sets this from
# TARGETED_DEVICE_FAMILY.
plutil -insert UIDeviceFamily -json '[2]' "$app_dir/Info.plist"
add_app_icon "$app_dir"
# The App Store privacy manifest; Xcode copies it as a resource.
cp "$script_dir/PrivacyInfo.xcprivacy" "$app_dir/PrivacyInfo.xcprivacy"
plutil -lint "$app_dir/Info.plist"

codesign --force --sign - --timestamp=none "$app_dir"
printf 'Built simulator app: %s\n' "$app_dir"
