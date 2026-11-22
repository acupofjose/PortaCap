# Status

Last updated: 2026-11-22, first implementation.

## How this code was written

The first version was written in one pass on a Linux machine **without network access and
without a Mac**. So:

- **Verified:** the five portable crates (`capture-core`, `display-geometry`, `audio-core`,
  `fake-capture`, `signal-probe`) compile, pass `clippy -D warnings` with the workspace lints,
  and pass their 68 unit tests. All Rust files parse and are `rustfmt`-clean.
- **Not yet compiled:** `capture-macos`, `audio-passthrough` and `portacap-app`. They follow the
  documented APIs of objc2 0.6 / objc2-av-foundation 0.3, cpal 0.15 and gpui 0.2.2, but expect
  a round of small compile fixes on the first macOS CI run (method names, `unsafe` markings,
  import paths). Fix those first; do not redesign.

## First Mac build: checklist

1. `cargo build -p portacap-app` and fix compile errors. Likely spots:
   - `capture-macos`: exact objc2 method names and whether constants are `Option`.
   - `portacap-app`: gpui 0.2.2 names (`focus`, `is_fullscreen`, `viewport_size`,
     `f32::from(Pixels)`, `background_executor().timer`).
   - `core-video` / `core-foundation` versions must match gpui's (see D-001).
2. Commit the generated `Cargo.lock` (this is an application).
3. `PORTACAP_FAKE=normal cargo run -p portacap-app` — test card should move smoothly;
   Tab shows ~60 fps arriving, `30in60` shows game 30 fps, `black` shows the HDCP help.
4. Bundle with `packaging/macos/bundle.sh`, launch from Finder, check the camera and
   microphone prompts show the Info.plist text.
5. Real device: plug in, check the format table (I) against
   `ffmpeg -f avfoundation -list_devices true -i ""` / QuickTime.

## Milestones (from the spec)

| # | Milestone | Code | Verified on hardware |
|---|---|---|---|
| M0 | GPUI `surface()` shows synthetic NV12 at 60 fps | ✅ fake device | ❌ |
| M1 | Discovery, format table, hot-plug | ✅ | ❌ |
| M2 | Live video, mode lock, substitution report, unplug/replug | ✅ | ❌ |
| M3 | Audio passthrough, drift correction, MS2109 fix, mute/volume | ✅ (logic tested) | ❌ |
| M4 | Scaling modes, full screen, HDCP help, saved settings | ✅ | ❌ |
| M5 | Inferred source fps (✅ tested); MS2130 HID probe | ⚠️ probe not implemented (D-007) | ❌ |
| M6 | Bundle, sign, TCC prompts | ✅ script | ❌ |

## Settings panel

Press `,` (or `⌘,`, or click "⚙ Settings") to open a click-driven panel: capture device, video
mode (or automatic), audio input (or automatic), scaling, aspect, frame-rate ceiling, compressed
modes, mute, volume, audio delay, stats. Choices save to `settings.json` at once. Code:
`settings_panel.rs` (drawing) and `player_view/panel_actions.rs` (what clicks do).
Built and lint-clean; **not yet clicked through** (no UI automation here). The fake device
lists one device, so device switching needs two real capture devices to test.

## Device testing log

- 2026-11-22, MacBook Pro, no capture card connected. AVFoundation lists OBS Virtual Camera,
  the built-in camera and an iPhone (Continuity Camera). Camera permission was still "not
  determined" for the agent's process, so no real frames were captured. Fake-device runs pass
  (release: 60.0 fps, 0 underruns). M1–M4 on real hardware: **not yet tested**.
- To test without a capture card: run `cargo run -p portacap-app --release` from your own
  Terminal, allow the camera prompt, then open the settings panel (`,`) and pick a camera.
  The built-in camera is not NV12 60 fps, so expect a "device chose a different mode" notice.

## Known gaps

- Cursor does not auto-hide in full screen (needs a GPUI cursor API check).
- Integer and 1:1 modes place the picture on whole pixels, but GPUI's surface sampler is
  linear, so pixels are not perfectly sharp.
- USB link speed is guessed from the mode list, not read from IOKit (open question in spec).
- The fake device draws its test card on the CPU; in debug builds it may run below 60 fps.
  Use `--release` for timing checks.
- ProMotion: frame-driven redraws are expected to keep presentation at the source rate; measure
  on hardware (spec open question).
