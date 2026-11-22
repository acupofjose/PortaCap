# PortaCap

Play your game console on your Mac. PortaCap shows the picture and plays the sound from a USB
HDMI capture device (MS2130 sticks, Elgato HD60 X, Cam Link 4K, …) with as little delay as
the hardware allows. Built in Rust with [GPUI](https://www.gpui.rs) for Apple Silicon Macs.

> **Status:** first implementation. The platform-free crates are tested; the macOS crates
> have not been compiled yet. See [`docs/STATUS.md`](docs/STATUS.md) before you start.

## What it does

- Finds capture devices and follows them as you plug them in and out.
- Reads every video mode the device offers and picks the best one for games: smooth 60 fps
  first, raw over MJPEG, 1080p preferred. Or step through modes by hand (`V`).
- Tells you what it knows about the HDMI signal (and what macOS cannot tell anyone).
- Plays the device's audio with drift correction, so the delay stays put over hours. Fixes the
  MS2109 "96 kHz mono" audio bug automatically.
- Fit / fill / stretch / integer / 1:1 scaling, 16:9 or 4:3 override, full screen.
- Explains black screens (HDCP) per console.

## Requirements

- Apple Silicon Mac, macOS 14 or later.
- Rust stable (edition 2024): `rustup default stable`.
- Xcode Command Line Tools: `xcode-select --install`.

## Build and run

```sh
cargo run --release -p portacap-app          # real devices
PORTACAP_FAKE=normal cargo run -p portacap-app   # no hardware: moving test card + tone
```

Fake device scenarios: `normal`, `30in60` (game at 30 fps in a 60 fps signal), `black`
(HDCP-style black screen), `disappear` (unplugs after 8 s).

Build the signed app bundle:

```sh
cargo build --release -p portacap-app
packaging/macos/bundle.sh target/release/portacap dist            # ad-hoc signed
packaging/macos/bundle.sh target/release/portacap dist "Developer ID Application: You (TEAMID)"
```

To share the app with other Macs, sign with a Developer ID identity and notarize it. Create the
notary credentials once (it asks for an app-specific password from appleid.apple.com):

```sh
xcrun notarytool store-credentials portacap-notary --apple-id <your Apple ID> --team-id 33JAVP3L8P
packaging/macos/notarize.sh dist portacap-notary    # submits, waits, staples, re-zips
```

macOS asks for **camera** and **microphone** access on first launch: that is how macOS lets
apps read capture devices. To see the prompt again:
`tccutil reset Camera com.acupofjose.portacap && tccutil reset Microphone com.acupofjose.portacap`.

## Shortcuts

| Key | Action |
|---|---|
| `F` or `⌃⌘F` | full screen (`Esc` leaves) |
| `Tab` | stats overlay (fps, jitter, latency, audio buffer) |
| `I` | info panel: device, all video modes, HDMI signal, audio, shortcuts |
| `S` / `A` | next scaling mode / aspect override |
| `D` | next capture device |
| `V` / `⇧V` | next video mode (remembered per model) / back to automatic |
| `M`, `↑`, `↓` | mute, volume |
| `[` / `]` | audio earlier / later |
| `⇧A` | next audio input (remembered per device) |
| `⌘Q` | quit |

## Travel tips

- Set the console to **1080p** output. Many sticks tell the console they accept 4K, then
  downscale, which costs time and frame rate.
- **PS5:** turn off Settings > System > HDMI > Enable HDCP *before* you leave, while you still
  have a TV. Switch, Switch 2 and Xbox turn HDCP off for games by themselves.
- Plug the stick straight into a USB-C / Thunderbolt port with a short USB 3 cable. On USB 2
  you get MJPEG only (PortaCap warns you in the info panel).

## Project layout

| Path | What |
|---|---|
| `crates/capture-core` | devices, video modes, negotiation, frame mailbox, timing, signal report |
| `crates/display-geometry` | scaling maths |
| `crates/audio-core` | MS2109 fix, drift control, resampler, volume ramp, device matching |
| `crates/fake-capture` | test card, frame timing, test tone |
| `crates/signal-probe` | vendor HDMI info (allow-list; reader not implemented yet) |
| `crates/capture-macos` | AVFoundation capture (the only `unsafe` capture code) |
| `crates/audio-passthrough` | CoreAudio streams via cpal |
| `crates/portacap-app` | the GPUI app |
| `docs/` | spec, decisions, status, latency log |
| `packaging/macos` | Info.plist, entitlements, bundle script |

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings   # on a Mac
cargo test --workspace                                   # on a Mac
cargo test                                               # anywhere: portable crates only
```

Conventions and the rules for AI coding agents are in [`CLAUDE.md`](CLAUDE.md).

## Continuous integration (Gitea Actions)

`.gitea/workflows/build.yml` runs two jobs:

1. **Portable crates** on any Linux runner (`ubuntu-latest`): format, clippy, tests.
2. **App** on a self-hosted Apple Silicon Mac with the label `macos-arm64`: clippy and tests
   for the whole workspace, release build, bundle, sign, and upload
   `PortaCap-<version>-macos-arm64.zip` as an artifact. The runner signs with the Developer ID
   identity in its keychain when there is one (ad-hoc otherwise) and notarizes when the
   `portacap-notary` keychain profile exists. Tags `v*` also publish a Gitea release.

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

Actions must be enabled for the repository (Settings > Repository > Actions). The optional
smoke test opens a window, so it only runs when the repository variable
`PORTACAP_RUN_SMOKE=1` is set and the runner has a logged-in GUI session.

## Licence

MIT OR Apache-2.0.
