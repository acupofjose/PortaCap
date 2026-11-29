# PortaCap for iPad — port plan

Status: accepted 2026-11-28 (D-021). I0 is done; I1 to I4 are under way. What can be done
without a capture card is done (demo device, Help entries, interruption handling, privacy
manifest, home indicator, hardware keyboard); the stick's picture and sound on an iPad are not
yet tried. Progress is in `STATUS.md`.

Goal: ship PortaCap on the App Store for iPad, built from this workspace, with as much of the
Mac app's behaviour as iPadOS allows. App Store distribution was a non-goal in `SPEC.md` §2;
this plan changes that for iPad only.

## What was checked

- `gpui-pre` 0.3.14 (our pinned GPUI) ships a UIKit backend, `gpui-pre-ios`, already in
  `Cargo.lock`. It draws with the same Metal renderer as macOS (`gpui-pre-apple`), so our
  vendored crate, its `surface()` support for `CVPixelBuffer` and the sharp-scaling shader patch
  (D-012) apply to iPad unchanged.
- gpui-kit 0.11.0 supports mobile on purpose: it leaves out `gpui_kit::application()` on iOS
  and expects `Application::with_platform(gpui_ios::current_platform(false))`.
- A scratch app using the vendored `gpui-pre`, `gpui-pre-ios`, gpui-kit (a `Button`), cpal 0.15.3
  and `objc2-av-foundation` built for `aarch64-apple-ios-sim` and ran in the iOS simulator: the
  kit button was drawn. It was drawn under the status bar, so the app must pad for the safe area.
- The build needed `runtime_shaders` because this Mac lacks Xcode's Metal Toolchain
  (`xcodebuild -downloadComponent MetalToolchain`). Release builds should precompile shaders.
- Today `portacap-app` compiles to an empty binary on iOS: every module is behind
  `cfg(any(target_os = "macos", target_os = "windows"))`.

Not checked: a real capture card on an iPad, audio on iPadOS, anything on a device.

## Platform facts that shape the plan

| Fact | Consequence |
|---|---|
| External UVC cameras (`AVCaptureDeviceTypeExternal`) work on iPadOS 17+ with USB-C. Apple does not promise them on iPhone; developers report they do not work there ([forum 775883](https://developer.apple.com/forums/thread/775883)). | iPad only (`UIDeviceFamily` = 2), iPadOS 17 minimum. |
| AVFoundation on iPadOS has the same discovery, format, frame-duration and connect/disconnect APIs we use on macOS. | `capture-macos` can be shared, with a few modules gated. |
| IOKit's USB and HID user-space APIs are not available to iPad apps. HIDDriverKit is not offered on iPadOS, and DriverKit extensions need M-series iPads plus entitlements Apple grants case by case ([forum 789712](https://developer.apple.com/forums/thread/789712), [forum 707559](https://developer.apple.com/forums/thread/707559)). | No HDMI input reading (D-007) and no USB link-speed reading on iPad. |
| Only M-series iPads (Pro M1+, Air M1+) have USB 3 ports; other USB-C iPads are USB 2. | Raw 1080p60 needs an M-series iPad; on others the app falls back to MJPEG, as on a USB 2 Mac. |
| cpal 0.15.3's iOS backend uses the default input and output only, ignores `BufferSize::Fixed` and does not configure `AVAudioSession`. | We set up `AVAudioSession` ourselves (category, preferred USB input, I/O buffer length) before opening cpal streams. |
| Camera capture stops when the app goes to the background and can be interrupted (Split View, Stage Manager, calls). | New handling for session interruptions and audio-session interruptions. |
| Apps on the App Store may not update themselves and need a privacy manifest and usage strings. | Remove "Check for Updates" on iPad; add `PrivacyInfo.xcprivacy`, camera and microphone strings. |
| The iOS simulator has no external cameras, and App Review has no capture card. | The fake device must be reachable in the shipped app (demo mode), and review notes need a video of the app with hardware. |

## Feature parity

| Feature (Mac) | iPad | How |
|---|---|---|
| Device discovery, hot-plug | Yes | Same AVFoundation code. |
| Format table, mode lock, automatic mode (D-009), three selects (D-019) | Yes | `capture-core` unchanged; same `activeFormat` / frame-duration code. Check: on iOS, setting `activeFormat` switches the session preset to `inputPriority` by itself. |
| Zero-copy NV12 video, under-delivery warning, lost-picture stats | Yes | Same `surface()` path and renderer. |
| Scaling modes, aspect, integer scaling | Yes | `display-geometry` and the shader patch are shared. |
| "No picture" / HDCP help (D-013) | Yes | `luma_plane` is pure. |
| Audio passthrough, drift correction, MS2109 fix, volume, mute, A/V offset | Yes | `audio-core` unchanged; new `AVAudioSession` setup; input chosen by matching names against `availableInputs` and `setPreferredInput`. Drift correction stays: the USB input and the iPad output have separate clocks. |
| Audio input choice (⇧A) | Yes | List comes from `AVAudioSession` instead of cpal. |
| HDMI input reading and following (D-007) | **No** | No HID access. Automatic mode keeps D-009 without the input reading; Settings › Info says the input cannot be read on iPad. |
| USB link speed | Partly | Falls back to the existing guess from the mode list (`usb_link.rs`). |
| Settings sheet, status bar, stats overlay | Yes | Same views, sized for touch. Hover cards (codec help) open on tap. |
| Keyboard shortcuts | Yes, with a hardware keyboard | `gpui-pre-ios` did not deliver key-downs without a focused text field; the vendored copy now does (`vendor/README.md`). Full screen and quit are left out of the list. |
| Full screen, title bar | Different | iPad apps are full screen already; hide the status bar and home indicator while video plays. No title bar; a floating settings button that hides after 2 s, like the full-screen button on the Mac. |
| Pointer hiding | Different | Not needed for touch; with a trackpad, hide the pointer with `UIPointerInteraction` if it shows over video. |
| Display kept awake | Yes | `UIApplication.idleTimerDisabled` while capturing. |
| Remembered window size | No | Not applicable. |
| Help menu: Report an Issue, Licenses, About | Yes | Buttons in Settings › Info, as on Windows; links open in Safari. The licence list is iPad's own. |
| Check for Updates | **No** | The App Store updates the app. Left out of Settings › Info on iPad. |
| Saved settings | Yes | `~/Library/Application Support` resolves inside the app container; the existing code works. |
| Camera permission help (`PermissionStep`) | Yes | "Open Settings" uses `UIApplication.openSettingsURLString`. |
| Fake device (`PORTACAP_FAKE`) | Yes | Environment variables are not available to App Store users, so the device list ends with a demo device (test pattern and tone). It starts only when picked. |

## Code changes

1. **Workspace.** Add `aarch64-apple-ios` and `aarch64-apple-ios-sim` checks. The five portable
   crates must build for iOS unchanged (verify, then add to CI).
2. **`capture-macos` → shared Apple backend.** Change the crate gate from `target_os = "macos"`
   to `any(target_os = "macos", target_os = "ios")`. Gate the macOS-only modules
   (`io_registry`, `usb_speed`, `hid_channel`, `pointer`, `display_awake`) and add iOS versions
   where needed (`display_awake` via the idle timer; HID and USB speed return `None`). Add
   session-interruption notifications. Rename the crate to `capture-apple` in its own commit,
   or keep the name and document it; the rename is clearer.
3. **`audio-passthrough`.** New `audio_session.rs` (iOS only): category `playAndRecord` with
   `defaultToSpeaker`, `allowBluetoothA2DP`, preferred USB input, preferred I/O buffer of
   about 5 ms, sample rate 48 kHz; interruption and route-change handling restart the streams.
   Uses `objc2-avf-audio`; `unsafe` stays in this crate, as now.
4. **`portacap-app`.**
   - `main.rs`: an iOS entry that starts `Application::with_platform(gpui_ios::current_platform(false))`.
   - `platform.rs`: an iOS arm; `read_hdmi_input` returns `None`.
   - Leave out on iOS: `help_menu.rs` (menus), `update_check.rs`, window size, title bar,
     `pointer_hiding.rs` (keep its timer for hiding the floating button).
   - Layout: safe-area padding, larger touch targets, settings sheet as a side panel in
     landscape and a full-height sheet in portrait, an About tab.
   - Gestures: tap shows the controls, two-finger tap toggles the stats overlay (proposed).
5. **Packaging.** A small Xcode project in `ios/` that runs `cargo build` for the right target
   in a build phase and copies the binary into the bundle, plus `Info.plist`, asset catalog
   (icon), launch screen, `PrivacyInfo.xcprivacy`, `ITSAppUsesNonExemptEncryption = NO`,
   `UIRequiresFullScreen`, landscape and portrait. Xcode handles archive, signing and upload.
   A plain script (as `bundle.sh` for the Mac, D-010) works for the simulator but not for App
   Store upload without re-creating what Xcode does.
6. **Docs and CI.** `CLAUDE.md` (crate map, platform rules), `SPEC.md` (targets, non-goals),
   `STATUS.md` (milestones for iPad), a `macos-arm64` CI step that builds for the iOS simulator.

## Milestones

| # | Milestone | Done when |
|---|---|---|
| I0 | App runs in the simulator with the fake device | Test card at 60 fps in `surface()`, settings sheet opens, settings save. |
| I1 | Capture on an iPad | Device list, mode lock and automatic mode with an MS2130 on an M-series iPad; hot-plug; interruptions. |
| I2 | Audio | Sound from the stick through the iPad speaker and headphones; drift stays flat for 10 minutes; MS2109 fix. |
| I3 | iPad UI | Touch layout, safe area, hidden home indicator, keyboard shortcuts, About tab, demo device. |
| I4 | App Store | Signed archive uploaded to TestFlight; privacy manifest; review notes with a hardware video; screenshots. |

## What the developer must do

- Apple Developer Program membership (needed for TestFlight and the App Store).
- An M-series iPad with USB-C for testing, and the MS2130 stick.
- Download the Metal Toolchain once: `xcodebuild -downloadComponent MetalToolchain`.
- App Store Connect record, bundle id (proposed `com.acupofjose.portacap`, shared with the Mac app
  only if a Mac App Store build is ever wanted), screenshots, privacy answers, review video.

## Risks

- `gpui-pre-ios` is young (about 3,600 lines). It is vendored with patches for the home
  indicator and hardware keys (`vendor/README.md`); expect more.
- App Review may reject an app that does nothing without accessories. Mitigation: demo device,
  a clear empty state that names supported hardware, and a review video.
- External camera behaviour on iPadOS (format locking, MJPEG on USB 2, audio from the same
  stick) is untested by us; I1 and I2 may change the parity table.
- `UIRequiresFullScreen` is deprecated in recent iPadOS; if it is ignored, the app must handle
  being resized in Stage Manager, which GPUI's window code should already do.
