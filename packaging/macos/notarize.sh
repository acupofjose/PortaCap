#!/usr/bin/env bash
# Sends the signed PortaCap.app to Apple for notarization, then staples the ticket.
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
# After stapling, the zip is rebuilt so the ticket travels with the download and
# Gatekeeper accepts the app on a Mac that is offline.

set -euo pipefail

output_dir="${1:?usage: notarize.sh <output-dir> [keychain-profile]}"
profile="${2:-portacap-notary}"

app_dir="$output_dir/PortaCap.app"
[ -d "$app_dir" ] || { echo "no app at $app_dir; run bundle.sh first" >&2; exit 1; }

zip_path="$(ls "$output_dir"/PortaCap-*-macos-arm64.zip | head -n 1)"
upload_path="$output_dir/notarize-upload.zip"
ditto -c -k --keepParent "$app_dir" "$upload_path"

result="$(xcrun notarytool submit "$upload_path" --keychain-profile "$profile" --wait 2>&1)" \
    || { echo "$result" >&2; rm -f "$upload_path"; exit 1; }
echo "$result"
rm -f "$upload_path"

# `--wait` can exit 0 even when Apple rejected the app, so read the status itself.
if ! grep -q "status: Accepted" <<<"$result"; then
    echo "notarization was not accepted; fetch the log with:" >&2
    echo "  xcrun notarytool log <submission id above> --keychain-profile $profile" >&2
    exit 1
fi

xcrun stapler staple "$app_dir"
xcrun stapler validate "$app_dir"
rm -f "$zip_path"
ditto -c -k --keepParent "$app_dir" "$zip_path"
echo "Notarized and stapled: $zip_path"
