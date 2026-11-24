# Decisions

Each entry says what we chose, why, and what would make us change it.

## D-001 — GPUI from crates.io (`=0.2.2`), not a Zed git revision

- **Spec said:** pin a Zed git revision, because the crates.io release is old (October 2025).
- **We chose:** `gpui = "=0.2.2"` for the first build.
- **Why:** the first implementation was written without network access, so no Zed commit could
  be checked. 0.2.2 is a fixed, reproducible release whose API we know: `surface()` takes a
  `core_video::pixel_buffer::CVPixelBuffer` and draws NV12 full range (`420f`) only. Zed main has
  since split platform code into separate crates, so moving is a real port, not a version bump.
- **Change when:** we need a fix from newer GPUI (for example BGRA or BT.709 surfaces, PRs
  #61291 / #67294, or the pooled-buffer lifetime fix #65563). Do it in its own PR: pin a rev,
  update `frame_bridge.rs` and `video_view.rs`, re-run the M0 checks.
- **Risk to watch:** if gpui 0.2.2 depends on a different `core-video` / `core-foundation`
  minor version than the root `Cargo.toml`, `surface()` will not accept our buffer type. Match
  the versions in `cargo tree -p gpui`.

## D-002 — The logic crates have no dependencies

`capture-core`, `display-geometry`, `audio-core`, `fake-capture` and `signal-probe` use only
`std` (and each other). They build and test anywhere, offline, in under a second. The cost is
hand-written `Display` impls instead of `thiserror`. Worth it: all the tricky logic (mode
choice, drift control, the MS2109 fix, scaling) is tested on every push, even without a Mac.

## D-003 — cpal 0.15.3 instead of 0.18

The spec suggested cpal 0.18.2. Its API changed in ways we could not check offline (sample-rate
type, device naming). 0.15.3 is widely used, its API is known, and it has everything we need:
`BufferSize::Fixed`, explicit `play()`, f32 and i16 input. Upgrade in its own PR.

## D-004 — Own linear resampler instead of `rubato`

Drift correction moves the rate by at most ±0.1 %. Linear interpolation is inaudible at that
scale, costs a few multiplications per sample, never allocates, and is 60 lines we fully test.
If we ever need real rate conversion (e.g. 44.1 kHz capture to 48 kHz out with high quality),
revisit.

## D-005 — Hand-written C declarations for CoreMedia / CoreVideo

The objc2 framework crates rename and re-wrap C functions between releases (free functions vs
methods, safe vs unsafe). The C signatures themselves have been stable for over a decade, so
`capture-macos/src/ffi.rs` declares the dozen we need. Objective-C classes still come from
`objc2-av-foundation`, whose types the delegate signature must match.

## D-006 — Ask AVFoundation for `420f`

GPUI 0.2.2 can only draw NV12 full range. AVFoundation converts YUY2 and decodes MJPEG to it on
its own optimised path, and delivers IOSurface-backed buffers that Metal can sample without a
copy. `video_view.rs` still checks the format of every frame and skips (with one log line)
anything else, because the wrong format makes GPUI abort the process.

## D-007 — MS2130 HDMI probe: allow-list only, no wire protocol yet

The MS2130's factory HID interface can read the HDMI input timing, but the same interface can
write flash. Sending unverified bytes to a user's capture stick risks bricking it. The crate
reports *that* a probe is possible; the reader lands only after checking the referenced
projects' commands and licences on a spare device.

## D-008 — Every capture session owns a thread

The thread creates, runs and stops all Objective-C objects of one session. Other threads only
send "stop". This avoids reasoning about which AVFoundation objects are `Send`, keeps blocking
calls off the UI thread, and makes "stop old session, start new one" ordering simple (the
background task drops the old one before starting the new one).

## D-009 — Choosing a mode: smooth beats raw

The spec's order was "raw before MJPEG". On USB 2 sticks that picks raw 1080p at 5–10 fps,
which is unplayable. `capture-core::negotiation` first prefers modes that reach about 60 fps,
then raw over MJPEG, then the preferred resolution. Tests cover MS2109 (USB 2) and MS2130
(USB 3) mode lists.

## D-010 — Bundle by script, not `cargo-bundle`

`packaging/macos/bundle.sh` builds the `.app` with `cp`, `sed`, `plutil`, `codesign` and
`ditto`, which every Mac has. No extra tool to install on the CI runner.

## D-012 — Vendored GPUI 0.2.2 with one shader change, for sharp integer scaling

GPUI's video surface shader always samples with a linear filter, so the "integer" scaling mode
(an exact whole-number multiple of the picture) came out slightly soft: every video pixel was
blurred into its neighbours. GPUI has no per-surface sampler setting.

`vendor/gpui` is GPUI 0.2.2 from crates.io, selected by `[patch.crates-io]` in the root
`Cargo.toml`, with a single change in `src/platform/mac/shaders.metal` (the diff is in
`docs/patches/gpui-0.2.2-sharp-surface.patch`). The shader now works out how many screen pixels
each video pixel covers. When that is a whole number of at least 1, brightness is sampled
nearest-neighbour, so pixels stay square. Colour keeps smooth filtering because it is stored at
half resolution. Every other size is drawn exactly as before.

The GPUI version has not changed, so D-001 still holds. Examples, tests and docs of the crate
are left out of `vendor/gpui` to keep it small (3 MB). **When bumping GPUI, re-apply the patch
to the new `shaders.metal`, or drop the vendor directory if upstream gains a sampler option.**
Licence: GPUI is Apache-2.0; `vendor/gpui/LICENSE-APACHE` stays with it.

## D-013 — "No picture" means black across the whole frame

The black-frame check first averaged a 16×9 grid of sample points and called anything darker
than video black "no picture". A game at night has a low average but is still a picture, so it
wrongly raised the HDCP help. Now every luma byte of the frame is scanned
(`capture-core/src/luma_plane.rs`), and a frame is blank only when no pixel is above
`BLANK_LUMA_MAX` (24); the picture counts as blank only when the last 30 frames all were. A
HUD, a moon or a torch is enough to say "picture". Cost: a frame with content usually stops
within the first rows; a truly black 1080p frame reads about 2 MB, well under a millisecond.
The sparse grid is still used, only for the repeat-frame fingerprint.
