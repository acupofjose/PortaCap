# PortaCap — Project Spec

A native macOS app in Rust with a GPUI interface that shows a game console's HDMI output,
captured by a USB HDMI capture device, on an Apple Silicon M5 Mac, with audio passthrough.
Main use: playing a console on a MacBook screen while travelling.

Changes made while implementing are recorded in `DECISIONS.md`; progress in `STATUS.md`.

## 1. Goals

1. Find USB capture devices and follow them as they are plugged in and out.
2. Read and show every format the device advertises: resolution, frame-rate ranges, pixel
   format (FourCC) and whether it is compressed.
3. Pick a format automatically or by hand, lock it, and say clearly when the device refuses.
4. Report what can be known about the HDMI source signal, and say plainly what cannot.
5. Play the matching USB audio input through the Mac's output with low latency, volume, mute
   and clock-drift correction.
6. Add at most one display frame of latency between frame arrival and drawing.
7. Fit / fill / stretch / integer / 1:1 scaling, aspect override, full screen.
8. Code that people can read (see `CLAUDE.md`).

## 2. Non-goals

Recording or streaming; getting around HDCP (we detect black frames and explain); HDR capture
(not available on macOS for these devices); Linux; writing EDID or firmware; Mac App Store
distribution; iPhone. Windows was a non-goal until 2026-11-24; a port has started (D-018) and
macOS stays the main target. An iPad app for the App Store started on 2026-11-28 (D-021,
`IPAD.md`).

## 3. Targets

| Item | Target |
|---|---|
| Mac | Apple Silicon M5, e.g. MacBook Pro 14": 3× Thunderbolt 4/USB4, ProMotion up to 120 Hz, fixed 59.94/60 Hz modes |
| macOS | 14 or later (`AVCaptureDeviceTypeExternal`) |
| Capture devices, tier 1 | MS2130/MS2131 USB 3 sticks, Elgato HD60 X, Elgato Cam Link 4K |
| Capture devices, tier 2 | MS2109 USB 2 sticks (MJPEG for 1080p60, broken audio descriptors) |
| Consoles | PS5 / PS5 Pro, PS4, Switch / Switch 2 (docked), Xbox Series / One |

Travel hardware: an MS2130 stick gives raw 1080p60 YUV 4:2:2 over USB 3 for about US$20. The
HD60 X adds 4K60 passthrough. Avoid MS2109 sticks for 60 fps play. Plug straight into a
USB-C/Thunderbolt port: raw 1080p60 needs about 2 Gb/s (1920×1080×2 bytes×60), far beyond
USB 2's 480 Mb/s.

## 4. Architecture

```
 Console ──HDMI──▶ Capture device ──USB (UVC video + UAC audio)──▶ macOS
   video: AVCaptureSession (serial queue) → CMSampleBuffer → CVPixelBuffer (IOSurface, 420f)
          → FrameMailbox (1 slot, newest wins) → wake GPUI → VideoView → surface() → Metal
   audio: cpal input (matched UAC device) → quirk fix → SPSC ring (~15 ms)
          → drift-corrected resampler (±0.1 %) → gain ramp → cpal output
   hot-plug: AVCaptureDeviceWas{Connected,Disconnected}Notification → re-list devices
```

Module responsibilities:

- **Discovery** — `AVCaptureDeviceDiscoverySession` with the External device type, video media.
  Always off the main thread: Apple says hardware calls block for 100–500 ms.
- **Hot-plug** — connect/disconnect notifications, not KVO on the device list (reported to
  miss unplugs).
- **Format query** — `AVCaptureDevice.formats`: FourCC and dimensions from the
  `CMFormatDescription`; `videoSupportedFrameRateRanges` with exact frame durations.
- **Negotiation** — pure function over the modes; see D-009 for the order.
- **Capture session** — §7.
- **Signal info** — measured cadence + active format + optional vendor probe, each labelled
  with a confidence.
- **Audio** — §9.
- **Rendering** — newest `CVPixelBuffer` in a one-slot mailbox, painted with `surface()` in a
  leaf view; redraw only when a frame arrives.
- **UI / settings** — device and mode switching, format table, signal panel, audio panel,
  scaling, stats overlay; settings in `~/Library/Application Support/PortaCap/settings.json`.

## 5. Crates

GPUI (D-001), objc2 0.6 + objc2-av-foundation / -core-media / -foundation 0.3, block2,
dispatch2, cpal (D-003), rtrb, thiserror / anyhow, tracing, serde. Avoid `nokhwa`: it hands
back CPU frames and loses the zero-copy path.

## 6. GPUI integration

- `surface(CVPixelBuffer)` samples the buffer in Metal. Older GPUI accepts NV12 full range
  (`420f`) only and assumes BT.601; PRs #61291 (BGRA) and #67294 (BT.709/2020, video range)
  change this upstream. #65563 fixed pooled buffers being recycled while the GPU read them.
- Keep each buffer alive until GPUI has drawn it (our handles are reference-counted).
- Capture queue → mailbox → one notify on a **leaf** entity. Do not loop
  `request_animation_frame` while playing; one GPUI video player starved its window that way.
- Prior art: cijiugechu/gpui-video-player, ajianaz/crastu PR #17 (VideoToolbox → surface at
  ~3 % of a core), bokuweb/gpui-cef, noahsmaximum/maxcap (AVFoundation capture viewer,
  late frames dropped, ~1–2 ms arrival→present).

## 7. Capture pipeline

1. **Permissions first.** Camera (and microphone) authorisation; prompt if undetermined; if
   denied, show a screen that opens System Settings. A capture card *is* a camera to TCC.
2. **Session setup, in this order:**
   - `beginConfiguration`; add `AVCaptureDeviceInput`.
   - Add `AVCaptureVideoDataOutput` with `alwaysDiscardsLateVideoFrames = true` (queue depth 1,
     Apple TN2445), `videoSettings = { PixelFormatType: '420f', IOSurfaceProperties: {} }`, and a
     serial delegate queue.
   - Do not use `AVCaptureSessionPresetInputPriority` (unavailable on macOS).
   - `lockForConfiguration`; set `activeFormat`; set min and max frame duration to the
     **exact** `minFrameDuration` of that format's range (cards report 60 fps as e.g.
     1000000/60000240; a hand-made `1/60` can be out of range and throws).
   - `commitConfiguration`, `startRunning`, **then** `unlockForConfiguration` — unlocking
     earlier lets the session undo the format (Apple Developer Forums 85173).
   - Read `activeFormat` back; report a substitution; also verify by measuring frame intervals.
3. **Format table:** resolution, FourCC (`420v`, `yuvs`, `dmb1` = MJPEG …), fps range,
   raw/compressed. Warn when the pattern looks like USB 2 (1080p60 only as MJPEG).

## 8. HDMI side: what is and is not possible

The capture device presents an EDID to the console, and the console picks its output from it.
MS213x default EDIDs advertise up to 4K60 although the MS2130 captures at most 4K30 input, so
set the console to **1080p** to match the USB mode.

| Information | Source | Availability |
|---|---|---|
| USB output modes | `AVCaptureDevice.formats` | all UVC devices |
| Active mode | `activeFormat` + measured cadence | yes |
| Game frame rate | repeated-frame detection on sampled pixels | inferred |
| No signal / black | no frames, or black frames | heuristic |
| HDMI input timing | MS2130 factory HID (reverse-engineered) | MS2130 only, experimental |
| EDID, HDCP state, input colour space | — | not exposed by UVC/AVFoundation |

Never write to the device. The MS2130 HID interface can write flash; firmware repos warn it
may brick the stick.

## 9. Audio passthrough

- **Matching:** pairing chosen by the user wins; otherwise shared name words ("USB3 Video" ↔
  "USB3 Audio"); otherwise ask (⇧A cycles inputs and remembers the choice).
- **Pipeline:** cpal input → SPSC ring → cpal output, fixed 256-frame callbacks (cpal's default
  buffer can be large); always request a size explicitly.
- **Drift:** separate clocks drift (measured: 95.9975 kHz vs 48.0005 kHz). Keep ring fill near
  a target (~15 ms) by nudging the resampler by up to ±0.1 %.
- **MS2109 quirk** (`534d:2109`, also `534d:0021`): descriptors say 96 kHz mono, data is 48 kHz
  stereo starting one sample late (channels look swapped). Re-pair samples after dropping the
  first one.
- **Volume / mute:** smoothed ramp; mute keeps streams running.
- **A/V sync:** video is drawn on arrival; audio adds its buffer; user offset with `[` `]`.

## 10. Console play

- Latency target: ≤ 1 display frame added by the app; ≤ 50 ms glass-to-glass at 1080p60 on
  MS2130 / HD60 X (engineering goal, measure with a 240 fps phone camera; log in
  `docs/latency.md`).
- Rules: drop late frames, never queue; no CPU pixel copies; MJPEG only as fallback.
- 60 fps on a 120 Hz ProMotion panel divides evenly; if judder appears, use a fixed 60 Hz
  display mode.
- HDCP help screen (black / no frames):
  - PS5: Settings > System > HDMI > turn off "Enable HDCP" (change it with the PS5 on a TV).
  - PS4: HDCP on by default; turn off in system settings.
  - Switch / Switch 2: off for games, on in media apps; use the dock's HDMI.
  - Xbox: off for games automatically, on in media apps.

## 11. Packaging

Info.plist with `NSCameraUsageDescription`, `NSMicrophoneUsageDescription` (macOS kills the
app without the camera string), `LSMinimumSystemVersion` 15.0, stable bundle id. Hardened
runtime with `com.apple.security.device.camera` and `.audio-input` entitlements. Ad-hoc sign
for local use; Developer ID + notarization to share. Test the *bundled* app: a `cargo run`
binary inherits the terminal's camera permission and hides TCC bugs.
`tccutil reset Camera com.acupofjose.portacap` resets the prompt.

## 12. Milestones

M0 GPUI surface spike · M1 discovery + formats + hot-plug · M2 live video + mode lock ·
M3 audio passthrough · M4 console UX · M5 signal info · M6 bundle & sign.
Acceptance criteria and progress: `STATUS.md`.

## 13. Testing

- Without hardware: `fake-capture` (moving test card, 30-in-60, black, disappearing device,
  stereo test tone) through the real IOSurface/GPUI path; unit tests for negotiation, scaling,
  frame-rate validation, audio quirks, drift convergence, signal inference.
- `PORTACAP_SMOKE=<seconds>` logs stats and quits.
- With hardware, per release: MS2130 on USB 3 and USB 2, HD60 X, PS5 with HDCP on and off,
  Switch 2 docked, unplug/replug mid-game, sleep/wake, switching audio output, 30-minute soak
  under 10 % CPU.

## 14. Risks and open questions

- GPUI API churn and no current crates.io release → pinned version, GPUI code isolated in
  `video_view.rs` / `frame_bridge.rs` / `player_view.rs`; the player's rules live apart from
  it in `player_state.rs` (D-023).
- Upstream may push `CVPixelBuffer` support out of GPUI's scope → keep an eye on Zed
  discussion #64849.
- Devices that ignore the frame-rate lock → measure and report.
- Resolved: USB link speed is read via IOKit. Open: `hidapi` on the MS2130 while AVFoundation holds the video
  interface? Does GPUI keep 60 Hz presentation on ProMotion with frame-driven redraws?

## Sources

- GPUI status and surfaces: github.com/zed-industries/zed issues #66275, discussions #55271 and
  #64849, PRs #65563 and #67294; crates.io/crates/gpui; crates.io/crates/gpui-ce;
  lib.rs/crates/gpui-unofficial; github.com/ajianaz/crastu/pull/17; github.com/bokuweb/gpui-cef.
- Capture: docs.rs/objc2-av-foundation; github.com/noahsmaximum/maxcap; Apple TN2445
  (developer.apple.com/library/archive/technotes/tn2445); Apple Developer Forums threads 85173,
  765249, 766106, 792147.
- Devices: ultrasemi.com (MS2109 / MS2130 tables); help.elgato.com (HD60 X resolutions, HDCP);
  elgato.com (Cam Link 4K, HD60 X); support.atomos.com (Xbox HDCP).
- HDMI probe: github.com/BertoldVdb/ms-tools; github.com/rhgndf/ms2130-video-analyzer;
  github.com/damnnfo/ms2130-firmware.
- Audio: github.com/ToadKing/mono-to-stereo; github.com/kunichiko/MS2109-mono-to-stereo-mac;
  github.com/A-Dunstan/ms2109_stereo_patch; docs.rs/cpal; github.com/RustAudio/cpal/issues/1427.
- Mac: support.apple.com (MacBook Pro M5 specs); Apple Info.plist key reference.
