# Building and developing PortaCap

Built in Rust with [GPUI](https://www.gpui.rs) for Apple Silicon Macs and Windows PCs
(D-018).

## Requirements

On Windows: Windows 10 or 11 (x64), Rust 1.92 or later from <https://rustup.rs>, and the
Visual Studio C++ build tools with a Windows SDK (its `rc.exe` builds the icon, its `fxc.exe`
compiles GPUI's shaders in release builds).

On a Mac:

- Apple Silicon Mac, macOS 15 or later. Rust 1.92 or later.
- Rust stable (edition 2024): `rustup default stable`.
- Xcode Command Line Tools: `xcode-select --install`.

## Build and run

```sh
cargo run --release -p portacap-app          # real devices
PORTACAP_FAKE=normal cargo run -p portacap-app   # no hardware: moving test card + tone
```

Fake device scenarios: `normal`, `30in60` (game at 30 fps in a 60 fps signal), `black`
(HDCP-style black screen), `disappear` (unplugs after 8 s).

Build the signed app bundle and its disk image (`dist/PortaCap-<version>-macos-arm64.dmg`):

```sh
cargo build --release -p portacap-app
packaging/macos/bundle.sh target/release/portacap dist            # ad-hoc signed
packaging/macos/bundle.sh target/release/portacap dist "Developer ID Application: You (TEAMID)"
```

The disk image's window has a drawn background, fixed icon positions and a volume icon. They
are files in `packaging/macos/dmg/`, copied in by `make-dmg.sh`, so building an image never
drives Finder. To change the look, edit `tools/dmg/make-background.swift` and redraw:

```sh
swift tools/dmg/make-background.swift   # writes packaging/macos/dmg/background.tiff
tools/dmg/make-layout.sh                # only if icon positions or the window size changed
```

Positions appear in both files and must match. `make-layout.sh` asks Finder to arrange a
scratch image and saves the result as `packaging/macos/dmg/DS_Store`: run it in a logged-in
desktop session with no disk image named PortaCap mounted, and allow your terminal to control
Finder if macOS asks.

To share the app with other Macs, sign with a Developer ID identity and notarize it. Create the
notary credentials once (it asks for an app-specific password from appleid.apple.com):

```sh
xcrun notarytool store-credentials portacap-notary --apple-id <your Apple ID> --team-id <your team id>
packaging/macos/notarize.sh dist portacap-notary    # notarizes the app, then the .dmg
```

Build the Windows download (`dist\PortaCap-<version>-windows-x64.zip`, C runtime linked in,
no installer):

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\bundle.ps1
```

It is unsigned unless you give it a code signing certificate (see the script's help,
`Get-Help .\packaging\windows\bundle.ps1 -Detailed`). The app icon is
`packaging\windows\portacap.ico`, made from the Mac icon by
`packaging\windows\make-icon.ps1`; run that again after the artwork changes. The Mac and
iPad icons both come from `swift tools/icon/make-icon.swift`, which writes
`packaging/macos/PortaCap.icns` and `packaging/ios/Assets.xcassets/AppIcon.appiconset/AppIcon.png`
(square and opaque: iPadOS rounds the corners, and the App Store refuses icons with transparency).

macOS asks for **camera** and **microphone** access on first launch: that is how macOS lets
apps read capture devices. To see the prompt again:
`tccutil reset Camera com.acupofjose.portacap && tccutil reset Microphone com.acupofjose.portacap`.

## Project layout

| Path | What |
|---|---|
| `crates/capture-core` | devices, video modes, negotiation, frame mailbox, timing, signal report |
| `crates/display-geometry` | scaling maths |
| `crates/audio-core` | MS2109 fix, drift control, resampler, volume ramp, device matching |
| `crates/fake-capture` | test card, frame timing, test tone |
| `crates/signal-probe` | vendor HDMI input timing (allow-list, read-only; D-007) |
| `crates/capture-macos` | AVFoundation capture (the only `unsafe` capture code) |
| `crates/capture-windows` | Media Foundation capture and Windows services (D-018) |
| `crates/nvidia-frame-generation` | frame generation through NVIDIA's runtime, and the download that fetches it (Windows, D-020) |
| `crates/audio-passthrough` | audio streams via cpal (CoreAudio, WASAPI) |
| `crates/portacap-app` | the GPUI app |
| `docs/` | spec, decisions, status, latency log |
| `packaging/macos` | Info.plist, entitlements, bundle and disk image scripts, the image's window layout |
| `packaging/windows` | icon, bundle script |
| `vendor/` | GPUI crates with small patches (`vendor/README.md`) |

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings   # on a Mac
cargo test --workspace                                   # on a Mac
cargo test                                               # anywhere: portable crates only
```

The Windows build (D-018) can be checked from a Mac. It needs the Windows
target and `llvm-rc` (from Homebrew's `llvm`) for GPUI's resource file:

```sh
rustup target add x86_64-pc-windows-msvc
PATH=/opt/homebrew/opt/llvm/bin:$PATH \
  cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings
```

On a Windows PC: `$env:PORTACAP_FAKE="normal"; cargo run -p portacap-app --release`.

The NVIDIA frame generation tests need an NVIDIA card and runtime, so they are ignored by
default. In PowerShell:

```powershell
$env:PORTACAP_NVIDIA_RUNTIME = "<folder holding NVVideoEffects.dll>"
cargo test -p nvidia-frame-generation -p portacap-app -- --ignored nvidia halfway colours sizes
```

Code conventions (for people and AI coding agents) are in [`CLAUDE.md`](../CLAUDE.md).

After changing dependencies (anything that changes `Cargo.lock`), regenerate the lists of
open source libraries shown under Help › Open Source Licenses (one per system, since each
binary holds different libraries); CI fails while they are out of date:

```sh
python3 scripts/third_party_licenses.py
```

## Continuous integration

On GitHub, `.github/workflows/ci.yml` runs format, clippy and tests on Linux and on a
GitHub-hosted Apple Silicon Mac, and bundles an ad-hoc signed app. A third job builds and
tests on Windows and uploads the zip made by `packaging\windows\bundle.ps1` (D-018; see
`docs/WINDOWS_TESTS.md`). It uses no secrets.

Release builds run on Gitea Actions instead, which also publishes them to GitHub (see
"Releasing").

`.gitea/workflows/build.yml` runs these jobs:

1. **Portable crates** on any Linux runner (`ubuntu-latest`): format, clippy, tests.
2. **App** on a self-hosted Apple Silicon Mac with the label `macos-arm64`: the release
   script's tests, then for a `v*` tag a check that the release can be made, clippy and tests
   for the whole workspace, release build, bundle, sign, and upload
   `PortaCap-<version>-macos-arm64.dmg` as an artifact. The runner signs with the Developer ID
   identity in its keychain when there is one (ad-hoc otherwise) and notarizes when the
   `portacap-notary` keychain profile exists. A `v*` tag fails without both.
3. **App** on a self-hosted Windows PC with the label `windows-x64`: the licence and
   hardware-test checks, clippy and tests for the whole workspace, and the unsigned zip from
   `packaging\windows\bundle.ps1` as an artifact.
4. **Publish release** (`v*` tags only), on the Mac runner, after both apps: a Gitea release
   and a GitHub release, each with the disk image and the zip.

Set up the Mac runner once:

```sh
# On the Mac (Apple Silicon), logged in as the user that will run builds:
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
brew install node                       # Node runs actions/checkout
# Download act_runner (darwin-arm64) from https://gitea.com/gitea/act_runner/releases
act_runner register --instance https://your-gitea.example --token <runner-token> \
  --name mac-builder --labels "macos-arm64:host" --no-interactive
act_runner daemon                       # or install it as a launchd service
```

Set up the Windows runner once. It needs Git, Node.js (for the actions), Python, rustup and
the Visual Studio C++ build tools, all on the `PATH`. Download
`gitea-runner-<version>-windows-amd64.exe` from <https://gitea.com/gitea/runner/releases>,
compare its SHA-256 with `checksums.txt` from the same release, and put it in its own folder
as `gitea-runner.exe`. Then, in PowerShell in that folder:

```powershell
.\gitea-runner.exe config init
.\gitea-runner.exe config set runner.node_download false
.\gitea-runner.exe config set cache.enabled false
.\gitea-runner.exe register --config config.yaml
.\gitea-runner.exe daemon --config config.yaml
```

`register` asks for the instance URL, the registration token (repository Settings > Actions >
Runners), a name and the labels: answer `windows-x64:host`. The `.runner` file it writes is a
secret. The runner works only while `daemon` runs. In host mode a job runs as your user with no
sandbox, so register it only for repositories you trust.

Actions must be enabled for the repository (Settings > Repository > Actions). The optional
smoke test opens a window, so it only runs when the repository variable
`PORTACAP_RUN_SMOKE=1` is set and the runner has a logged-in GUI session.

## Releasing

A tag `v<version>` pushed to Gitea publishes that version. **This makes the tagged code
public**: the workflow pushes the tag, and `main` up to it, to
<https://github.com/acupofjose/PortaCap> and publishes a release there, which Help › Check for
Updates reads.

Once, give the workflow a GitHub token:

1. On GitHub: Settings > Developer settings > Personal access tokens > Fine-grained tokens.
   Give it access to the PortaCap repository only, with the repository permissions
   **Contents: Read and write** and **Workflows: Read and write** (GitHub refuses a push that
   changes `.github/workflows` without the second).
2. On Gitea: the repository's Settings > Actions > Secrets. Add the token under the name
   `RELEASE_GITHUB_TOKEN`. Replace it there when it expires.

For each release:

1. Set `version` under `[workspace.package]` in the root `Cargo.toml`, and `MARKETING_VERSION`
   (twice) in `packaging/ios/PortaCap.xcodeproj/project.pbxproj`, then update `Cargo.lock` and
   the licence lists:

   ```sh
   cargo update --workspace
   python3 scripts/third_party_licenses.py
   ```

2. **Regenerate the release notes in `docs/releases/v1.2.0.md`, every time**, even if a draft
   or an earlier attempt's file is there. Follow [`TEMPLATE.md`](releases/TEMPLATE.md): a
   summary of changes, bug fixes and platform changes. Claude Code writes them when asked for
   the release ([`CLAUDE.md`](../CLAUDE.md)); read them before going on. Then test the version
   and notes:

   ```sh
   python3 tools/release/publish_release.py notes v1.2.0
   ```

3. Commit both to `main`, push, and wait for the build to pass. If more commits are to be
   released after this, go back to step 2.
4. Tag that commit, the one that changed the notes, and push the tag:

   ```sh
   git tag -a v1.2.0 -m "PortaCap 1.2.0"
   git push origin v1.2.0
   ```

The release stops, with nothing published, when the tag does not match the version or is not on
`main`, the notes are missing, a section is empty or the tagged commit does not change them,
the token cannot push, an app fails to build or test, or the Mac app cannot be signed and
notarized. If the tag itself must move to a new commit, nothing having reached GitHub, delete
it (`git push origin :refs/tags/v1.2.0` and `git tag -d v1.2.0`), regenerate the notes and tag
again. The GitHub release stays a draft until both downloads are uploaded; if that step fails,
run the job again. A published GitHub release is never changed: delete it on GitHub first. The
release does not wait for GitHub's own checks, which start when `main` arrives there.

To try the whole path without offering anyone an update, release a test version such as
`1.2.0-rc1`: GitHub marks it as a pre-release, and Check for Updates ignores it. It is still
public.
