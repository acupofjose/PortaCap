#!/usr/bin/env bash
# Saves how Finder shows the disk image's window (size, background, icon positions) to
# packaging/macos/dmg/DS_Store, which make-dmg.sh copies into every image it builds.
#
# Usage, from the repository root:   tools/dmg/make-layout.sh
#
# Run it only when the layout or the background's size changes, in a logged-in desktop
# session: it asks Finder to arrange a scratch image, so macOS may ask whether your terminal
# may control Finder. Building a disk image needs none of this, so CI never drives Finder.
#
# The icon positions here must match tools/dmg/make-background.swift.

set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
assets_dir="$repo_root/packaging/macos/dmg"
volume_name="PortaCap"
mount_dir="/Volumes/$volume_name"

# Finder stores the background by volume name and path, so the scratch image must mount
# under the same name as the real one.
if [ -e "$mount_dir" ]; then
    echo "eject the disk image mounted at $mount_dir first" >&2
    exit 1
fi

work_dir="$(mktemp -d)"
cleanup() {
    if [ -d "$mount_dir" ]; then
        hdiutil detach "$mount_dir" -force >/dev/null || true
    fi
    rm -rf "$work_dir"
}
trap cleanup EXIT

# Stand-ins with the real names are enough: Finder records positions by name.
mkdir -p "$work_dir/content/PortaCap.app" "$work_dir/content/.background"
ln -s /Applications "$work_dir/content/Applications"
cp "$assets_dir/background.tiff" "$work_dir/content/.background/background.tiff"
hdiutil create -volname "$volume_name" -srcfolder "$work_dir/content" \
    -fs HFS+ -format UDRW -ov "$work_dir/scratch.dmg" >/dev/null
hdiutil attach "$work_dir/scratch.dmg" -nobrowse -noautoopen >/dev/null

# The bounds include the title bar, which is 32 points on top of the 400 point background.
osascript <<APPLESCRIPT
tell application "Finder"
    tell disk "$volume_name"
        open
        set current view of container window to icon view
        set toolbar visible of container window to false
        set statusbar visible of container window to false
        set pathbar visible of container window to false
        set bounds of container window to {200, 120, 860, 552}
        set view_options to the icon view options of container window
        set arrangement of view_options to not arranged
        set icon size of view_options to 128
        set text size of view_options to 13
        set shows item info of view_options to false
        set shows icon preview of view_options to false
        set background picture of view_options to file ".background:background.tiff"
        set position of item "PortaCap.app" of container window to {170, 222}
        set position of item "Applications" of container window to {490, 222}
        update without registering applications
        delay 2
        close
    end tell
end tell
APPLESCRIPT

# Finder writes .DS_Store a little after the window closes.
for _ in $(seq 1 20); do
    [ -s "$mount_dir/.DS_Store" ] && break
    sleep 0.5
done
sync
[ -s "$mount_dir/.DS_Store" ] || { echo "Finder saved no layout" >&2; exit 1; }
cp "$mount_dir/.DS_Store" "$assets_dir/DS_Store"
echo "Wrote $assets_dir/DS_Store"
