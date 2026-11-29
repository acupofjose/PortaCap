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

## D-007 — MS2130 HDMI probe: allow-list, read command only

The MS2130's factory HID interface can read the HDMI input timing, but the same interface can
write flash. Sending unverified bytes to a user's capture stick risks bricking it. At first the
crate only reported *that* a probe was possible, and the reader was to land only after checking
the referenced projects' commands and licences on a spare device.

**Updated 2026-11-27: the reader is in, on Windows.** The owner approved testing on their own
stick (345f:2133) instead of a spare. A read-only script, then this reader's addresses,
matched the console's own video information at 2560×1440 and followed it to 1920×1080.

- **Command:** HID feature report 1, `0xB5` (read memory) and an address. It is the only
  command in the code; `ReadRequest` and `TimingRegister` cannot express another.
- **Devices:** only 345f:2133, only an interface with usage `FF00:0001` and 4096-byte feature
  reports. 534d:2130 and 534d:2131 stay listed as untested and are not read.
- **Trust:** the addresses are reverse-engineered, so a reading is shown only if totals, the
  second copies of the size, the line period and the ranges all agree, and only next to a live
  picture. It is labelled experimental.
- **Half-width 4K:** with a 4K source the tested stick reported 1920×2160. HDMI can carry 4K at
  50 and 60 Hz as YCbCr 4:2:0, with two pixels to a clock tick, so a reading of 1920×2160 or
  2048×2160 is reported with its width and pixel clock doubled. This goes by the size alone:
  the colour format is not read, because that would need a register not on the list.
- **Traffic, and why so little:** the chip stops delivering video while it answers. Streaming
  1080p, one register read took about 8 ms and the eight of a full reading about 60 ms, with
  gaps up to 83 ms and about three frames lost per reading; in the app, polling every 2 s
  lowered 144 fps arriving to 141.6. So there is no periodic reading. The input is read just
  before a capture starts, every 2 s while the picture is black or stopped, and twice more
  once it is back. A source that changed resolution without ever interrupting the picture
  would go unnoticed.
- **Sources:** addresses and format from github.com/rhgndf/ms2130-video-analyzer (no licence
  file; only the facts are used, no code), report id 1 as in
  github.com/danilobreda/ms2131-1440p-firmware (MIT). No code was copied from either.
- **Layout:** protocol and decoding in `signal-probe` (portable, tested), with the test for
  which interface may be opened; one transport in `capture-windows` and one in
  `capture-macos`, which therefore depend on `signal-probe`.
- **macOS transport** (added 2026-11-28, for parity with Windows): `IOHIDDevice`, matched to
  the camera by the registry's `locationID` and USB ids, and held to the same usage and
  4096-byte feature reports. It sends and asks for the 9 bytes of report 1, because IOKit
  passes on exactly the length it is given. On 2026-11-28 the app read the input from the
  tested stick and followed it from 2560×1440 to 1920×1080 and back.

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

**Added 2026-11-27: automatic mode follows the HDMI input** (owner's request), where it can
be read (D-007). Among playable modes one of exactly the input's size now wins, even if it is
MJPEG and a raw mode of another size exists, so the device does not scale the picture. Without
an exact match, the input's size replaces the preferred 1080p. A hand-picked mode still wins
and is never changed. While running, a new size read twice in a row restarts the capture
(`capture_core::InputResolutionFollower`). The frame rate is chosen as before.

## D-010 — Bundle by script, not `cargo-bundle`

`packaging/macos/bundle.sh` builds the `.app` with `cp`, `sed`, `plutil`, `codesign` and
`ditto`, which every Mac has. No extra tool to install on the CI runner.

Releases ship as a disk image (`.dmg`, since 2026-11-24; a `.zip` before). People expect to
open an image and drag the app to Applications, and an app left in Downloads runs translocated
from a random read-only path. `packaging/macos/make-dmg.sh` uses only tools every Mac has.

The image's window is styled (since 2026-11-28) with a background drawn by
`tools/dmg/make-background.swift` and a Finder layout saved once by `tools/dmg/make-layout.sh`.
Both results are committed and copied into each image. Tools such as `create-dmg` arrange the
window during the build by scripting Finder, which needs a desktop session and a permission
prompt on the runner, and `dmgbuild` needs Python packages installed there.

Notarization is done twice (app, then image), because a ticket staples only to the exact file
Apple checked: the stapled app keeps working offline once copied out, and the stapled image
passes Gatekeeper when opened.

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
- **Not yet used:** Slider, Notification (Select since D-019).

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

## D-018 — The Windows port, in steps

Asked for on 2026-11-24. macOS stays the main target; Windows comes in steps, each usable on
its own:

1. **Build and run with the fake device** (done 2026-11-24).
2. **Real capture through Media Foundation** in `capture-windows` (done 2026-11-24, first run
   on Windows 2026-11-27).
3. **An NV12 video surface in GPUI's DirectX renderer,** like the Metal one (D-012; done
   2026-11-27).
4. **Packaging, Windows-style menus and services** (done 2026-11-27).

What has been tried on real hardware is in `docs/STATUS.md`.

How step one is built:

- **One seam.** `portacap-app/src/platform.rs` re-exports `capture-macos` on macOS and the new
  `capture-windows` on Windows. Both offer the same names (`start_capture`,
  `start_fake_capture`, `HotplugWatcher`, `DisplayAwake`, `CapturedFrame`, …), so the app's
  code is shared. Frames differ in type; `frame_bridge.rs` hands either kind to GPUI.
- **Shared pieces moved to the portable crates**, so both backends use one copy with tests:
  `CapturedFrame<Buffer>` and `CaptureSinks<Buffer>`, `CaptureRequest`, `StartReport`,
  `AccessState` and the fake device list (`capture-core`); the fake device's timing loop
  (`fake_capture::run_frame_loop`).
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
  `llvm`). GitHub Actions built and tested on `windows-latest` until it was removed on
  2026-11-28 (D-022). Since 2026-11-27 Gitea Actions does so on a self-hosted PC (label
  `windows-x64`).

Step two, real capture (2026-11-24):

- **Media Foundation's source reader.** `MFEnumDeviceSources` lists video capture devices;
  the device path is the unique id, and USB ids come from it (`UsbIds::from_device_path`).
  The model id is the name plus USB ids, so a device moved to another port is still
  recognised. Opening a device selects one of its *native media types* (choosing MJPEG or raw,
  size and rate on the device) and then asks the reader for NV12; with
  `MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING` the reader decodes MJPEG and converts
  YUY2 itself. Each capture owns one thread, which copies every frame into an `Nv12Image`
  (`copy_from_strided` drops pitch padding and the extra rows decoders add, 1080 → 1088).
  The locked buffer's length comes from `IMF2DBuffer2::Lock2DSize` (`frame_copy.rs`):
  `GetContiguousLength` leaves out row padding, which lost every 800×600 and 1360×768 frame.
- **Asynchronous reading** (2026-11-27). The first version called `ReadSample` and waited. With
  the MS2130 a waiting read did not return after the source was shut down, so the app could
  not quit. The reader now calls back (`reader_callback.rs`), and the capture thread waits on a
  channel that also carries the stop request.
- **The output type names no colour range** (2026-11-27). Asking for full-range NV12 from a
  device whose NV12 is video range made Media Foundation silently switch the device to MJPEG at
  twice the rate and decode that. Without a range, raw NV12 passes through untouched, and the
  reader says which range it delivers (`ColourRange`). The shader and the black-picture check
  follow that range.
- **The device format is set with `SetNativeMediaType`** (2026-11-27). Selecting it with
  `SetCurrentMediaType` and then asking for NV12 let the reader move the MS2130 to its own NV12
  format, so picking MJPEG or YUY2 streamed NV12. A scratch program tried both ways, and setting
  the format on the media source, a reader without video processing and an output type copied
  from the native one; only `IMFSourceReaderEx::SetNativeMediaType` kept both MJPEG and YUY2.
- **Pure parts are portable and tested.** Media Foundation lists one native type per rate;
  `video_modes_from_native_types` groups them into the app's modes, `native_type_for_choice`
  finds the native type again, and `FourCc::from_media_foundation_subtype` maps subtypes
  (NV12, YUY2, UYVY, MJPG, RGB32) to the codes negotiation already knows. Other formats that
  Windows names by number, such as RGB24, are left out of the mode list (D-019).
- **Hot-plug** uses `CM_Register_Notification` for the camera interface class
  (`KSCATEGORY_VIDEO_CAMERA`); the callback only tells the app to list devices again.
- **Display awake** uses `SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED |
  ES_SYSTEM_REQUIRED)` on the UI thread while the app is open, cleared on drop.
- **Which device starts.** With nothing remembered, a MacroSilicon chip (most capture sticks)
  wins over other USB devices, then any USB device, then the first. This matters on Windows,
  where a laptop's own webcam is a USB device too; it holds on macOS as well.

Step three, the video surface (2026-11-27):

- **Why.** Until then each frame was converted to BGRA on the CPU and drawn as an image. On a
  Windows 11 PC with an MS2130 at 1080p60 the app used about 0.4 processor cores; with the
  surface the same measurement gave 0.05 to 0.16.
- **Two vendored crates.** In gpui-pre 0.3.14 the video surface exists only for macOS in GPUI's
  core crate, and the DirectX renderer's `draw_surfaces` is empty. `vendor/gpui-pre` gains a
  frame type for Windows (`Nv12Frame`, sharing the picture's buffer) and
  `vendor/gpui-pre-windows` the pipeline and shader. See `vendor/README.md`.
- **Upload, not shared textures.** Luma goes into an `R8` texture and colour into an `R8G8`
  texture, rewritten when a new frame is drawn. The shader converts BT.601, full or video
  range, with the same constants as the Metal shader, and samples brightness nearest-neighbour
  at whole-number scales (the D-012 rule).
- **What is still copied.** One copy in memory (out of the Media Foundation buffer, so the
  buffer goes straight back to the device's small pool) and one upload to the graphics card.
  Keeping frames on the graphics card throughout would mean giving Media Foundation GPUI's
  Direct3D device (`MF_SOURCE_READER_D3D_MANAGER`) and sharing textures between threads. Not
  worth it at the measured load; raw NV12 from a USB device starts in memory anyway.

Step four, the rest (2026-11-27):

- **Menus.** Windows has no system menu bar, so the title bar draws gpui-kit's `AppMenuBar`.
  Full screen hides the title bar, so the settings sheet's Info tab has the Window and Help
  actions.
- **Packaging.** `packaging/windows/bundle.ps1` builds a zip with the C runtime linked in, so
  nothing else has to be installed, and signs it if given a certificate. The icon and version
  information are linked by `build.rs` through `embed-resource`; the application manifest
  stays GPUI's. A release build uses the "windows" subsystem and attaches to the terminal it was
  started from, so logs still show there.
- **Services.** USB link speed is asked of the hub the device is plugged into (read-only
  queries, D-007). The pointer is hidden with `SetCursor(None)`, repeated on every draw while
  it should stay hidden, because Windows can bring it back without any mouse movement. Settings are
  saved in `%APPDATA%\PortaCap`. The update check uses the `curl.exe` that comes with Windows.

## D-019 — Three selects for the video mode

- **Want** (owner's request, 2026-11-27): the one long list of modes was hard to read.
- **We chose:** an automatic switch and three gpui-kit selects, resolution → refresh rate →
  codec. Each narrows the next: every resolution can be picked, the rates are those of that
  resolution, the codecs those of that resolution and rate. Only combinations the device offers
  can be shown (`capture_core::mode_selection`).
- **Moving the others:** a new resolution or rate keeps the current rate and codec if offered;
  otherwise it takes the nearest rate (the faster of two equally near) and then the codec that is
  cheapest to show (`FourCc::preference_rank`).
- **Rates** are the top rate of each range the device lists, because a capture is locked to the
  range's shortest frame duration. Rates within 0.05 fps count as one, so 59.94 and 60 stay
  apart. A saved rate now matches a range that tops out at it before any range that merely
  covers it, or a saved 30 could come back as 60.
- **Saved choices** keep their format (size, pixel format, rate). Picking a value locks the
  mode; switching automatic off locks the mode in use without restarting the capture.
- **Keyboard:** gpui-kit leaves the focus on a select after its menu closes, where the arrow
  keys would reopen it, so the focus goes back to the player. It also does if the menu leaves
  the screen while open. `V` and `⇧V` behave as before.
- The status bar and the "Mode:" message name the rate in use; the old text showed the fastest
  rate the mode lists.
- **Numbered formats are hidden** (owner's request, 2026-11-27). Windows names some formats by
  a Direct3D number instead of four characters; RGB24 showed as `????`, and picking it on the
  MS2130 streamed NV12. `video_modes_from_native_types` leaves such formats out, so they are
  gone from the selects, `V`, automatic choice and saved choices. RGB32 stays (it has a name),
  and a device that offers nothing else keeps them. A choice saved for a hidden format falls
  back to automatic choice.
- **Codec help** (owner's request, 2026-11-27): a "?" beside Codec opens a gpui-kit hover card,
  so pointing and clicking both work; it cannot be opened from the keyboard. It explains each
  kind of codec the device offers (`capture_core::codec_help`) and recommends the first in
  preference order at the picked size and rate. Automatic mode can still take MJPEG, for
  instance to match the HDMI input's size (D-009).

## D-020 — Frame generation: timing, a stand-in blend, and NVIDIA's effect

- **Want** (owner's request, 2026-11-27): in-between pictures for smoother motion. This breaks
  the spec's goal of at most one display frame of added delay, so it is **off unless switched
  on** (Settings › Picture › Experimental), and Windows only.
- **Two sources** of in-between pictures: NVIDIA frame generation when the user points PortaCap
  at its runtime or has PortaCap download it, and otherwise a stand-in in which the video surface mixes the two
  neighbouring pictures half and half, on the graphics card. AMD cards are left for later (no
  card to test with).
- **Delay:** a picture in between needs the one after it. On arrival of a new picture the screen
  shows the in-between one, and the real one half a source period later (8 ms at 60 new
  pictures a second, 17 ms at 30), rounded to screen refreshes. The latency figure in the stats
  overlay counts a picture when it is first drawn by itself, so it includes this. A real
  picture that the next one overtakes before its turn still gets one refresh, so none is
  skipped; the stats overlay counts it as delayed.
- **Pacing** (`capture_core::FramePacer`, pure and tested): it acts only while new pictures come
  at a steady 20 or more a second and the screen refreshes about twice per new picture (60 fps
  needs about 110 Hz or more; 30 fps needs 60 Hz or more). Otherwise the newest picture is shown.
  While the setting is on, drawing is paced to the display (D-017), which can add up to one
  refresh of delay even when the pacer is not acting.
- **A generator takes time**, so it runs on its own thread (`capture_core::MakerThread`), is
  asked on every new picture as it arrives (not at the refresh after, which would waste part of
  its time), and only its newest answer counts. The earlier real picture stays
  up until the answer is there, for at most half a source period; later than that, the newest
  picture is shown without one. It is asked only while the pacer is acting. If it fails, only
  real pictures are shown, the app says why, and switching the setting off and on tries again.
- **NVIDIA** (`crates/nvidia-frame-generation`): the "Video Frame Generation" effect of the Video
  Effects runtime, in its middle quality mode. Both pictures are uploaded and turned into BGRA,
  the effect runs, and the result comes back as NV12 in ordinary memory, shown like a captured
  picture, so the renderer needs no change. NVIDIA's image functions do both conversions on the
  graphics card, with the BT.601 matrix the video surface draws with. Handing the result to the
  renderer inside the card would save the copies and is not done.
- **Nothing of NVIDIA's is shipped.** Its licence does not allow the runtime in a public
  repository, and distributing it with an app carries conditions the project does not meet. The
  user installs it and chooses the folder holding its libraries, or has PortaCap download it;
  PortaCap loads the libraries from that one folder only, while it runs. The declarations follow
  NVIDIA's MIT-licensed headers (`crates/nvidia-frame-generation/LICENSE-NVIDIA-HEADERS`).
- **Download from inside the app** (owner's request, 2026-11-28): the user's own computer
  fetches NVIDIA's `nvidia-vfx` package from NVIDIA's package index
  (<https://pypi.nvidia.com/nvidia-vfx/>); PortaCap hosts and passes on nothing.
  - It starts only after the user has switched on that they accept NVIDIA's terms; the sheet
    links the three licence texts, and the copies inside the package are kept with the
    libraries. NVIDIA's pages as read on 2026-11-28 say nothing about an app starting the
    download, for or against; this has not had a legal review.
  - One version, 0.2.0.0, the one PortaCap was tried with. Its address, size and SHA-256 are
    fixed in the code, so nothing else is ever unpacked or loaded. A newer version needs a code
    change.
  - The card decides whether it is offered. DirectX gives each card's PCI device number, whose
    block says the chip generation: Ada and Blackwell (RTX 40 and 50) are suggested, older
    cards and other makers are not offered it, newer numbers may try. A driver older than
    570.65 is pointed out.
  - Windows' own `curl.exe` and `tar.exe` transfer and unzip, as the update check does. The
    transfer comes through a pipe, so curl stops when PortaCap does, and an interrupted
    download carries on later.
  - Files go to `%LOCALAPPDATA%\PortaCap\nvidia\<version>`: only the libraries and licence
    texts, about 563 MB. The downloaded file is deleted afterwards. Nothing removes the folder
    again; the user can delete it.
- **Two traps**, found by running it: the effect needs a CUDA stream before it loads, and it
  keeps the address of each image description it is given, although the header says it copies
  it. A moved description makes the run fail with "pixel format is not accommodated".
- **New pictures** are told from repeats by comparing brightness at every fourth pixel
  (`Nv12Image::is_new_picture_after`), because an MS2130's repeats are not byte-identical and
  the 144-point fingerprint cannot allow for that. Changes too small to pass the limit are
  shown as they arrive, without anything in between.
- **GPUI:** the vendored NV12 surface can mix in an earlier picture; it keeps a second pair of
  textures for that, and each picture is still uploaded once (`vendor/README.md`).

## D-021 — The iPad app, from the same workspace

- **Want** (owner's request, 2026-11-28): an iPad app on the App Store with as much of the Mac
  app as iPadOS allows. Plan and parity table: `docs/IPAD.md`.
- **We chose:** the same GPUI and gpui-kit, on `gpui-pre-ios` (GPUI's UIKit platform, same
  snapshot as `gpui-pre`). It draws with the shared Metal renderer, so the vendored
  `gpui-pre-apple`, its `surface()` for `CVPixelBuffer` and the D-012 shader patch apply as they
  are. gpui-kit leaves `application()` out on iOS; `main` builds the application from the
  platform itself.
- **One Apple backend:** `capture-macos` builds for macOS and iOS. Its AVFoundation code is
  shared; IOKit (USB link speed, the HID transport) and AppKit (pointer hiding) are macOS only,
  and the display is kept awake with UIKit's idle timer on iPadOS (`idle_timer.rs`). The app's
  `platform.rs` answers "unknown" for the HDMI input and the USB speed, and does nothing for
  pointer hiding. The crate keeps its name for now.
- **iPad only, iPadOS 17+:** external cameras need iPadOS 17; iPhones do not offer them to apps.
- **Lost on iPad:** HDMI input reading (no HID access for apps), USB link speed (no IOKit
  registry), Check for Updates (App Store rules, not yet removed from the menus).
- **Shortcuts** use the Mac's keys (⌘) with a hardware keyboard; there is no window menu bar.
- **Smoke runs** exit the process on iOS, because UIKit apps cannot quit and GPUI only warns.
- **Packaging:** `packaging/ios/bundle-simulator.sh` builds an ad-hoc-signed bundle for the
  simulator. The `runtime-shaders` feature compiles GPUI's shaders at launch, for Macs without
  Xcode's Metal Toolchain; release builds must not use it.

## D-022 — GitHub releases are published from Gitea

- **Problem** (found 2026-11-28): Check for Updates reads GitHub releases, but nothing made
  any: the GitHub workflow only checks the code, and tags published a Gitea release with the
  Mac app alone.
- **We chose** (owner's choice): the Gitea workflow builds both downloads and publishes them to
  GitHub, so the Apple signing key and notary login stay on the owner's Mac. The other way,
  building releases on GitHub, needs both stored there as secrets.
- **Written notes** (owner's request): each tag needs `docs/releases/<tag>.md` (summary, bug
  fixes, platform changes), written by an agent before tagging and read by the owner. They are
  the text of both releases; GitHub's generated list of commits is not used.
- **Regenerated for every tag** (owner's rule): an earlier draft is never reused, so nothing
  committed after it is left out. The script checks that the tagged commit changes the file; it
  cannot check what the notes say.
- **No GitHub Actions** (owner's choice, 2026-11-28): the GitHub workflow was removed, since
  releases come from Gitea and its jobs run the same checks. Pull requests opened on GitHub are
  no longer checked automatically.
- **One secret:** a fine-grained GitHub token limited to this repository, stored in Gitea.
- **One script, standard library only** (`tools/release/publish_release.py`, tested), so the
  runner needs no extra tool. It runs on the Mac runner, whose git is recent enough.
- **Safety:** a draft is filled and then published; a published release and an existing tag are
  never changed; GitHub's `main` only moves forward.

## D-023 — One mode policy, then one settings truth, then a player state behind effects

An architecture review (2026-11-28) found the player's logic spread across `PlayerView` and
five `impl PlayerView` files, with real bugs where the pieces meet. The owner chose to deepen
it in three steps, each its own change, from the bottom up:

1. **Mode policy** (`capture_core::mode_policy`, done 2026-11-28). One call,
   `decide_mode(modes, preferences, input_resolution)`, returns the mode and its **choice
   source**: `Saved` (the saved mode, which the device offers) or `Automatic`. Only an
   automatic session follows the HDMI input (`mode_for_new_input`). Before, five places built
   the choice and three of them worked out "picked by hand?" from the settings alone.
   - **A saved mode the device does not offer gives an automatic choice** (owner's choice),
     and the saved mode stays in the settings, so the lock returns when the device offers it
     again. Before, negotiation ignored it but input following still treated the session as
     hand-picked, so it never followed the input, against D-009.
   - **No override source.** A picked mode was passed past negotiation as an override, but
     every pick is saved first, so the policy finds it as the saved mode. Removed.
   - **`V` steps through the resolutions the selects list** and locks like a pick (D-019),
     instead of stepping through the raw mode list.
2. **Settings as the only truth** (done 2026-11-28). Volume, mute, A/V offset, scaling,
   aspect and the stats switch live only in `Settings`; setters there keep the limits (the
   A/V offset is now also clamped when a hand-edited file loads). Changes are pushed one way
   to the video view (`set_picture_fit`) and the audio, and nothing copies them back. A change
   is written at once after a quiet spell, otherwise by the tick at most every 500 ms
   (`SaveSchedule`), and always on close. Scaling and aspect are typed in memory and stay
   labels in the file, so old files load unchanged.
3. **Player state** (done 2026-11-28, `player_state.rs`). A module with no GPUI and no
   platform types takes every input as a command, with the current time passed in, and
   returns effects (start, stop, restart audio, read the HDMI input, save, pass values to the
   video view and the audio). `PlayerView` runs the effects and draws; the handles that keep a
   session running stay with it, by session id. Every finished background job carries that
   id, so a stale result is thrown away and its handles are dropped off the UI thread. Keys
   and the settings sheet send the same commands, and the state always sets a status
   message; the window does not draw it while the settings sheet is open, which shows the
   value itself (owner's choice). The window-only parts stay in the view: pointer hiding,
   the sheet, menus, window size tracking and NVIDIA's download.

**Why this order:** the player state uses the mode policy and the settings. Making those deep
first means it calls them instead of absorbing their rules.
