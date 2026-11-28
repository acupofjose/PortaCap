#!/usr/bin/env bash
# Xcode build phase: builds the Rust app for the platform Xcode is building, and puts the
# binary where Xcode expects the app's executable. Xcode then signs the bundle.
#
# Runs from PortaCap.xcodeproj; reads Xcode's build settings from the environment
# (PLATFORM_NAME, CONFIGURATION, TARGET_BUILD_DIR, EXECUTABLE_PATH).

set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
# Xcode starts build phases with a minimal PATH.
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"

case "$PLATFORM_NAME" in
    iphoneos) target="aarch64-apple-ios" ;;
    iphonesimulator) target="aarch64-apple-ios-sim" ;;
    *) echo "error: unsupported platform $PLATFORM_NAME" >&2; exit 1 ;;
esac

if [ "$CONFIGURATION" = "Release" ]; then
    profile_flag="--release"
    profile_dir="release"
else
    profile_flag=""
    profile_dir="debug"
fi

# Xcode's SDKROOT and deployment target are for this platform already; cargo's own target
# directory keeps Rust's incremental builds between Xcode builds.
cargo build --manifest-path "$repo_root/Cargo.toml" -p portacap-app --target "$target" \
    $profile_flag

target_dir="${CARGO_TARGET_DIR:-$repo_root/target}"
mkdir -p "$(dirname "$TARGET_BUILD_DIR/$EXECUTABLE_PATH")"
cp "$target_dir/$target/$profile_dir/portacap" "$TARGET_BUILD_DIR/$EXECUTABLE_PATH"
