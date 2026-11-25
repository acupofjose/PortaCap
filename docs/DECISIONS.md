# Decisions

Each entry says what we chose, why, and what would make us change it.

## D-001 — GPUI from crates.io (`=0.2.2`), not a Zed git revision

**Superseded by D-014** (GPUI is now `gpui-pre` 0.3.14, pinned by gpui-kit).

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

Releases ship as a disk image (`.dmg`, since 2026-11-24; a `.zip` before). People expect to
open an image and drag the app to Applications, and an app left in Downloads runs translocated
from a random read-only path. `packaging/macos/make-dmg.sh` uses only `hdiutil`. Notarization
is done twice (app, then image), because a ticket staples only to the exact file Apple checked:
the stapled app keeps working offline once copied out, and the stapled image passes Gatekeeper
when opened.

## D-012 — Vendored GPUI 0.2.2 with one shader change, for sharp integer scaling

**Updated by D-014:** the same patch now lives in `vendor/gpui-pre-apple` (GPUI 0.3 moved the
Metal shaders into the `gpui-pre-apple` crate). The reasoning below is unchanged.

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

## D-014 — gpui-kit for the UI, and GPUI 0.2.2 → `gpui-pre` 0.3.14

- **Want:** a better-looking settings panel and controls than hand-drawn `div`s, without
  writing a widget kit ourselves.
- **We chose:** [gpui-kit](https://gpui-kit.com) 0.11.0 (Longbridge, Apache-2.0): styled
  buttons, button groups, switches, group boxes and a theme. The settings panel, the settings
  button and the privacy button use it; the app runs in its "Default Dark" theme.
- **Cost:** gpui-kit pins its own GPUI, published as `gpui-pre = "=0.3.14"` (a snapshot of a
  recorded Zed commit). Two GPUIs cannot live in one app, so GPUI moved from 0.2.2 with it.
  That port changed:
  - `surface()` now takes `CFRetained<objc2_core_video::CVPixelBuffer>`; `frame_bridge.rs`
    retains our pointer into that type, and `core-video` / `core-foundation` are gone.
  - `CursorStyle::None` is gone and GPUI's own pointer hiding is private, so
    `capture-macos/src/pointer.rs` calls `+[NSCursor setHiddenUntilMouseMoves:]`.
  - The Metal shaders moved to the `gpui-pre-apple` crate, so the D-012 patch moved with them
    (`vendor/gpui-pre-apple`, diff in `docs/patches/gpui-pre-apple-0.3.14-sharp-surface.patch`).
  - The test scheduler now rejects work from other threads; the panel tests run the real fake
    device thread, so they call `allow_parking()`.
  - Minimum Rust 1.92 and minimum macOS 15, both from gpui-kit's own requirements.
- **Update rule:** bump `gpui-kit` and `gpui-pre` together, to the pair gpui-kit names. A newer
  `gpui-pre` alone is not supported by gpui-kit. Re-apply the shader patch and re-run M0.
- **Not yet used:** Select, Slider, Notification.

## D-015 — Settings in a sheet, info in a status bar, kit title bar

- **Settings sheet:** the sheet's content is its own small view (`SettingsSheet`) that draws
  from `PanelData` and sends `PanelAction`s back, so what a click does stays in
  `panel_actions.rs`. The player draws the sheet's frame itself (`chrome.rs`): a panel sliding
  in from the left over a dimmed backdrop, animated both ways with gpui-kit's `Presence`.
  gpui-kit's own sheet was used first, but it only animates opening and vanishes at once on
  close (2026-11-24). `Esc`, the ✕ and a click on the backdrop close it.
- **Status bar instead of the info panel:** the info panel covered a third of the game. The
  status bar sits under the picture and shows only what matters at a glance; the long details
  (HDMI signal lines, audio notes) moved to the sheet's Info tab, the mode list to the Video tab,
  and the shortcuts to the Info tab. `I` toggles it and the choice is saved.
- **Title bar:** the window uses a transparent macOS title area and gpui-kit's `TitleBar`, so
  the title bar can hold the status-bar and settings buttons. It is left out in full screen.
- **Picture placement:** the bars take height from the window, so the video view is told how
  much (`reserved_height`) and places the picture in the rest. A flex layout alone would not
  keep integer and 1:1 scaling exact.

## D-016 — Help menu, app name, quitting, remembered window

- **App name in the menu bar:** `build.rs` embeds a small `Info.plist` (`CFBundleName`
  "PortaCap") in the executable's `__TEXT,__info_plist` section. Unbundled runs (`cargo run`)
  showed the executable name "portacap": on macOS 26, setting `NSProcessInfo.processName` at
  start-up came too late, because Launch Services had already registered the name. Checked
  with screenshots of the menu bar before and after. Inside `PortaCap.app` the bundle's own
  `Info.plist` wins.
- **Quitting:** GPUI may log "handling active status change for window ...: window not found"
  on ⌘Q. AppKit reports the window losing focus while the app terminates, after GPUI has let
  go of the window. The app quits normally, so the line is ignored. Closing the window before
  quitting was tried and did not stop it (2026-11-24), so it was taken out again.
- **Saved on close:** the player view saves the settings when it is released (window closed or
  app quit), which covers
  the window size (the restore size, so full screen is not saved) and anything changed since
  the last save.
- **Stats overlay:** dragged by hand-tracked mouse events (down on the box, move and up on the
  whole window). Its place is stored as the gap to the picture's top-right corner, so the
  default corner holds when the window is resized, and is clamped so part of it is always
  inside the picture.
- **Help menu:** handled at the application level and shown as gpui-kit dialogs, deferred
  because menu actions arrive while the window is being updated.
  - *Check for Updates* runs `/usr/bin/curl` against the GitHub releases API on a background
    thread, only when chosen. One request does not justify an HTTP and TLS stack in the app.
    GitHub's 404 for "latest release" means none is published yet and is shown as such.
  - *Open Source Licenses* lists every library compiled into the app, generated from
    `Cargo.lock` by `scripts/third_party_licenses.py` and checked in. CI checks it is current.
  - *About* shows version, commit, build date and profile (from `build.rs`), the macOS version,
    and the GPUI and gpui-kit versions, with a button to copy them for a bug report.
- **Accessibility:** the player view, which holds keyboard focus, has an element id, the
  `Application` role and a label. Without them GPUI logged that the focused element had no
  accessibility node whenever assistive technology (VoiceOver, window managers) was active.

## D-017 — Video pacing, frame throttles and "lost pictures"

Found with the MS2130 stick on 2026-11-24 (`docs/STATUS.md`, device testing log).

- **Hybrid pacing.** During play the video view redraws when a frame arrives, which gives the
  lowest latency. Only while the settings sheet or a dialog is on screen does it redraw on
  every display tick, so UI animations keep the display rate (the 120 fps fix from D-015).
  Display-tick pacing all the time added latency and dropped more frames to clock drift.
- **No GPUI throttles.** GPUI slows an inactive window to about 30 fps by default
  (`inactive_frame_interval`), which halved the picture whenever another app had focus. It is
  off; the low-power interval is 60 fps instead of 30. While the app is open it holds an
  `NSProcessInfo` activity (`capture_macos::DisplayAwake`) that disables idle display sleep:
  a player with a controller never touches the Mac. The same activity keeps App Nap away,
  which otherwise naps a background app that only draws.
- **Audio device list off the render path.** Core Audio enumeration took tens of milliseconds
  and ran on every render of the sheet, stalling video. The list is read on a background
  thread when the sheet opens and cached.
- **USB device first.** With nothing remembered, a device with USB ids (a capture stick) is
  preferred over virtual cameras such as OBS.
- **Lost pictures, not dropped frames.** A 120 fps source and a 120 Hz display run on two
  clocks; every 50 s or so two frames land in one refresh and one is replaced. With 60 fps
  game content sent at 120 fps, most replaced frames are copies of a picture that is shown
  anyway. The mailbox compares frame fingerprints and counts a *lost picture* only when the
  replaced frame differs from both the picture on screen and the one replacing it. The
  hardware checker judges lost pictures and leaves out the seconds around a full-screen switch,
  where macOS holds the window's drawing during its animation.

## D-018 — Windows port, step one: the app on Windows with the fake device

Asked for on 2026-11-24. macOS stays the main target; Windows comes in steps, each usable on
its own:

1. **Build and run with the fake device.** Video is drawn as images.
2. **Real capture through Media Foundation** in `capture-windows` (built 2026-11-24, see
   below; not yet run on Windows or tested with the MS2130).
3. A zero-copy NV12 video surface in GPUI's DirectX renderer, like the Metal one (D-012).
4. Packaging, Windows-style menus and display-awake / hot-plug / pointer services.

How step one is built:

- **One seam.** `portacap-app/src/platform.rs` re-exports `capture-macos` on macOS and the new
  `capture-windows` on Windows. Both offer the same names (`start_capture`,
  `start_fake_capture`, `HotplugWatcher`, `DisplayAwake`, `CapturedFrame`, …), so the app's
  code is shared. The only `cfg` split in the views is how a frame is drawn (`video_view.rs`).
- **Shared pieces moved to the portable crates**, so both backends use one copy with tests:
  `CapturedFrame<Buffer>` and `CaptureSinks<Buffer>`, `CaptureRequest`, `StartReport`,
  `AccessState` and the fake device list (`capture-core`); the fake device's timing loop
  (`fake_capture::run_frame_loop`).
- **Video as images on Windows.** GPUI's `surface()` exists only on macOS. On Windows each
  new frame is converted from NV12 to BGRA on the CPU (`capture_core::Nv12Image::write_bgra`,
  BT.601 full range like GPUI's Metal shader) and drawn with `img()`. The previous image is
  removed from GPUI's texture atlas, which otherwise grows with every frame. This breaks the
  "no CPU copies of pixel data" rule on Windows only: about 8 MB per 1080p frame, fine for
  60 fps, doubtful for 120. Step 3 replaces it. Integer scaling is not pixel-sharp there yet.
- **Permissions.** Desktop apps get no camera prompt on Windows, so access reads as granted;
  when the privacy setting blocks desktop apps, opening the device fails with "access
  denied", which becomes the usual permission error with Windows' wording.
- **Shortcuts.** Quit and settings are ⌘Q and ⌘, on macOS, Ctrl+Q and Ctrl+, on Windows;
  full screen is ⌃⌘F on macOS and F11 on Windows. GPUI's `secondary-` modifier would cover
  both, but `KeyBinding::new` panics on it (it parses only in keymap files), so the keys are
  chosen per system.
- **`unsafe` stays in `capture-windows`**, in the modules built only on Windows, each block
  with a `// SAFETY:` note. On other systems the crate builds with stand-ins, so its portable
  parts are tested on any machine.
- **Checks.** Cross-checked from a Mac with `cargo clippy --target x86_64-pc-windows-msvc`
  (gpui-pre's default `windows-manifest` feature needs `llvm-rc` on the Mac, from Homebrew's
  `llvm`). GitHub Actions builds and tests on `windows-latest`; this Gitea has no Windows
  runner.

Step two, real capture (2026-11-24):

- **Media Foundation's source reader.** `MFEnumDeviceSources` lists video capture devices;
  the device path is the unique id, and USB ids come from it (`UsbIds::from_device_path`).
  The model id is the name plus USB ids, so a device moved to another port is still
  recognised. Opening a device selects one of its *native media types* (choosing MJPEG or raw,
  size and rate on the device) and then asks the reader for NV12 full range; with
  `MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING` the reader decodes MJPEG and converts
  YUY2 itself. Each capture owns one thread that reads frames synchronously and copies them
  into an `Nv12Image` (`copy_from_strided` drops pitch padding and the extra rows decoders
  add, 1080 → 1088). Stopping shuts the media source down, so a read waiting on a silent
  device returns at once.
- **Pure parts are portable and tested.** Media Foundation lists one native type per rate;
  `video_modes_from_native_types` groups them into the app's modes, `native_type_for_choice`
  finds the native type again, and `FourCc::from_media_foundation_subtype` maps subtypes
  (NV12, YUY2, UYVY, MJPG, RGB32) to the codes negotiation already knows.
- **Hot-plug** uses `CM_Register_Notification` for the camera interface class
  (`KSCATEGORY_VIDEO_CAMERA`); the callback only tells the app to list devices again.
- **Display awake** uses `SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED |
  ES_SYSTEM_REQUIRED)` on the UI thread while the app is open, cleared on drop.
- **Which device starts.** With nothing remembered, a MacroSilicon chip (most capture sticks)
  wins over other USB devices, then any USB device, then the first. This matters on Windows,
  where a laptop's own webcam is a USB device too; it holds on macOS as well.
- **Not done yet on Windows:** USB link speed (the app guesses from the mode list), pointer
  hiding beyond GPUI's own cursor style, and frames still take two CPU copies (out of the
  Media Foundation buffer, then NV12 → BGRA).

Step three, zero-copy drawing, is postponed: it is much bigger than the Metal patch (D-012).
In gpui-pre 0.3.14 the video surface exists only for macOS in GPUI's core crate
(`SurfaceSource`, `PaintSurface` and `Window::paint_surface` carry a `CVPixelBuffer`), and
the DirectX renderer's `draw_surfaces` is an empty stub. Doing it means vendoring and patching
two crates, `gpui-pre` itself (a frame type for Windows, the element and paint call) and
`gpui-pre-windows` (an NV12 shader and pipeline in `shaders.hlsl` and `directx_renderer.rs`),
plus giving Media Foundation GPUI's Direct3D 11 device (`MF_SOURCE_READER_D3D_MANAGER`) so
frames stay on the GPU. None of it can be run or checked from a Mac. The image path stays
until there is a Windows machine to develop it on.

