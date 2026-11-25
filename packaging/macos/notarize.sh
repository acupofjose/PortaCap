#!/usr/bin/env bash
# Notarizes PortaCap for other Macs: first the app, then the disk image that ships it.
#
# Usage:
#   packaging/macos/notarize.sh <output-dir> [keychain-profile]
#
# <output-dir> is the directory bundle.sh wrote to. The app there must be signed with a
# "Developer ID Application" identity (not ad-hoc). The keychain profile holds your Apple
# credentials and is created once, by you, because it needs an app-specific password:
#   xcrun notarytool store-credentials portacap-notary \
#       --apple-id <your Apple ID> --team-id <your team id>
# (it prompts for the app-specific password from appleid.apple.com).
#
# Two submissions, because a ticket can only be stapled to the exact file Apple checked:
#   1. The app is notarized and stapled, so it still opens on an offline Mac after it has
#      been copied out of the disk image.
#   2. The disk image is rebuilt around the stapled app, signed, notarized and stapled, so
#      Gatekeeper accepts the download itself when it is opened.

set -euo pipefail

output_dir="${1:?usage: notarize.sh <output-dir> [keychain-profile]}"
profile="${2:-portacap-notary}"
script_dir="$(cd "$(dirname "$0")" && pwd)"

app_dir="$output_dir/PortaCap.app"
[ -d "$app_dir" ] || { echo "no app at $app_dir; run bundle.sh first" >&2; exit 1; }
dmg_path="$(ls "$output_dir"/PortaCap-*-macos-arm64.dmg | head -n 1)"

# The disk image is signed with the identity that signed the app.
signing_identity="$(codesign --display --verbose=2 "$app_dir" 2>&1 \
    | sed -n 's/^Authority=\(Developer ID Application:.*\)$/\1/p' | head -n 1)"
[ -n "$signing_identity" ] || { echo "the app is not signed with a Developer ID" >&2; exit 1; }

# Submits a file, waits for Apple, and fails unless it was accepted.
submit() {
    local result
    result="$(xcrun notarytool submit "$1" --keychain-profile "$profile" --wait 2>&1)" \
        || { echo "$result" >&2; return 1; }
    echo "$result"
    # `--wait` can exit 0 even when Apple rejected the file, so read the status itself.
    if ! grep -q "status: Accepted" <<<"$result"; then
        echo "notarization was not accepted; fetch the log with:" >&2
        echo "  xcrun notarytool log <submission id above> --keychain-profile $profile" >&2
        return 1
    fi
}

upload_path="$output_dir/notarize-upload.zip"
ditto -c -k --keepParent "$app_dir" "$upload_path"
submit "$upload_path" || { rm -f "$upload_path"; exit 1; }
rm -f "$upload_path"
xcrun stapler staple "$app_dir"
xcrun stapler validate "$app_dir"

"$script_dir/make-dmg.sh" "$app_dir" "$dmg_path" "$signing_identity"
submit "$dmg_path"
xcrun stapler staple "$dmg_path"
xcrun stapler validate "$dmg_path"
echo "Notarized and stapled: $dmg_path"
