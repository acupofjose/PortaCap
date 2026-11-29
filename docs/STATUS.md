# Status

Last updated: 2026-11-29, iPad demo device, Help entries, interruptions, privacy manifest and keyboard (I1–I4, part); mode policy, settings and player state (D-023).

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
| M0 | GPUI `surface()` shows synthetic NV12 at 60 fps | ✅ fake device (release: 60.0 fps, 0 underruns) | ✅ real window on a MacBook Pro |
| M1 | Discovery, format table, hot-plug | ✅ | ⚠️ discovery and format table seen with an MS2130 stick (345f:2133); hot-plug not tested |
| M2 | Live video, mode lock, substitution report, unplug/replug | ✅ | ⚠️ live video `Exact` at 1080p NV12 and a mode lock work on the stick (user-confirmed); unplug/replug not tested |
| M3 | Audio passthrough, drift correction, MS2109 fix, mute/volume | ✅ (logic tested) | ⚠️ audio passes through on the MS2130 (user-confirmed) after the USB2/USB3 name fix; drift over time, MS2109 fix, A/V sync not measured |
| M4 | Scaling modes, full screen, HDCP help, saved settings, settings panel | ✅ | ⚠️ settings panel and menu bar seen; full screen, cursor hide and HDCP help not checked |
| M5 | Inferred source fps (✅ tested); MS2130 HID probe | ⚠️ HDMI input timing read on both systems (D-007, ✅ decoding tested); USB link speed from IOKit ✅ | ⚠️ USB speed read as USB 3 on the stick; HDMI input read on Windows and macOS at 1080p and 1440p |
| M6 | Bundle, sign, TCC prompts | ✅ script | ⚠️ ad-hoc bundle builds, verifies and launches via LaunchServices; Developer ID signing, notarisation and the TCC prompt text not checked |

## Settings sheet, title bar and status bar

Press `,` (or `⌘,`, or the gear in the title bar; in full screen the "Settings" button at the
bottom left) to slide in the settings sheet from the left. Tabs: **Video** (capture device; video
mode: automatic switch and resolution, refresh rate and codec selects, D-019), **Picture** (scaling, aspect, frame-rate ceiling, compressed modes), **Audio**
(audio input or automatic, sound, volume, delay), **Info** (stats overlay switch, device / HDMI
signal / audio details, shortcuts). Choices save to `settings.json` at once. Esc, the ✕ or a
click beside the sheet closes it, and it slides out as it slid in. Code: `settings_sheet.rs`
(the tabs), `player_view/panel_actions.rs` (turns clicks into commands), `player_state.rs`
(what the commands do), `player_view/chrome.rs` (the sliding panel and backdrop).

The title bar is gpui-kit's (`TitleBar`), drawn in a transparent macOS title area, with buttons
for the status bar and settings; it is left out in full screen. The status bar (`I`, or the
title-bar button; saved, on by default) replaces the old info panel: device · mode · USB link on
the left, the first warning in the middle, picture state and audio on the right. The picture is
placed in the space between the two bars (`VideoView::reserved_height`).

The sheet is drawn inside the player view (not gpui-kit's sheet layer any more), so the
single-key shortcuts should keep working while it is open; not yet checked by hand. Esc closes
the sheet first, then leaves full screen.

## Window, stats overlay and Help menu

- The window reopens at the size it had when PortaCap last closed (`settings.window_size`).
- The stats overlay (`Tab`) starts in the top-right corner and can be dragged; its place is
  saved (`settings.stats_overlay`).
- Help menu: Report an Issue, Open Source Licenses, Check for Updates, About (D-016).
- Unbundled runs show "PortaCap" in the menu bar (embedded `Info.plist`, D-016).

## Device testing log

How to run the remaining hardware checks: `docs/HARDWARE_TESTS.md` (`scripts/hwtest.sh`).


- 2026-11-22, MacBook Pro. First with no capture card: fake-device runs pass; camera permission was undecided for the agent's process, so no real frames from it. Then the user ran the app with an MS2130 stick (USB3 Video, 345f:2133, audio "USB2 Digital Audio"): video ran well (1080p NV12, `Exact`), audio initially failed because "USB3" and "USB2" were treated as different words (fixed). Also found and fixed: overlays drawn off screen, no menu bar.
- 2026-11-22, `hwtest baseline` on the MS2130 stick (USB3 Video 345f:2133, link read as USB 3): **PASS**, but short (about 10 s of stats). Mode 1920×1080 NV12 from the 240 fps range, locked at 120 fps (the display ceiling), `Exact`; arrival 120.0 fps; game content 59–60 fps; arrival→draw p95 about 5 ms; 0 underruns; 2 skipped frames; audio on `USB2 Digital Audio`. The audio buffer fell steadily from 35.9 to 27.5 ms over those 10 s; it may be settling to its target, so the 10-minute `drift` step decides.
- 2026-11-22, `hwtest drift` (5.5 of 8 minutes, stopped early): **FAIL on the checker, audio fine**. 0 new underruns; audio buffer settled to about 15 ms with no creep (-0.41 ms/min); arrival 120.00 fps. 1110 skipped frames in 332 s, nearly all in the first two minutes, flat afterwards; cause unknown (possibly other load on the Mac). Not re-run; re-run `drift` for 10 minutes on an idle Mac to settle it.
- 2026-11-22, `hwtest signal`: **PASS**. live -> black -> live, about 7.6 s without picture, picture recovered, no crash. The 3-second help-popup delay was exercised; whether the help text read well is the user's judgement and is not recorded.
- 2026-11-22, `hwtest fullscreen`: **PASS** after relaxing the checker. Pointer hid on its own and came back on mouse move; full screen entered and left cleanly. The first run failed only because the checker wanted a hide 2-8 s after entering, but the mouse had already been still, so the app (2 s idle delay) hid it after 0.8 s. User confirmed the pointer disappears.
- 2026-11-22, `hwtest scaling`: **PASS on the checker** (all 5 scaling modes and 3 aspects shown, no crash). The user confirmed Integer mode looks crisp (the D-012 shader patch works on real hardware). Observation worth chasing: `skipped` stays flat while the window is in full screen but climbs by about 115 per second in bursts (once windowed for about 12 s, and right after entering full screen). That fits the display pulling fewer than 120 frames/s in those moments (window not at 120 Hz, or throttled), and it also explains the skips in the failed `drift` run. The `presentation` step should look at it.
- 2026-11-22, `hwtest presentation` (2 min, built-in display): **FAIL, but a stick finding, not a presentation one**. The run used the 2560×1440 60 fps NV12 mode (picked with V). The stick delivered only 40.0 fps in it (jitter about 7 ms, so a steady 25 ms cadence), 0 skipped frames, arrival→draw p95 about 8 ms, 0 underruns. So the stick advertises 1440p60 but delivers 40 fps, probably a USB or chip limit. The checker first compared against the initial 1080p120 start; it now uses the last start. Still to do: repeat with a true 1080p60 mode, and consider an app warning when delivered fps is well below the mode's fps. The user's verdict on motion smoothness is not recorded.
- 2026-11-22, under-delivery warning (info panel and stats overlay): user confirmed it shows on the MS2130 in the 2560×1440 60 fps mode, where the stick delivers about 40 fps. Whether it clears again on a good mode was not reported.
- 2026-11-22, `hwtest mode_lock`: **PASS**. 4 distinct modes started, automatic mode restored with Shift-V, no capture_failed, audio running after every mode change.
- 2026-11-22, `hwtest hotplug`: first run **FAIL**, found a real bug: after the stick was unplugged the app fell back to OBS Virtual Camera and saved that as the remembered device, so the replugged stick never took over. Fixed (only user choices or the already-remembered device update it; the model id covers a port change; `device_to_start` in capture-core is tested). Second run **PASS**: unplug detected, device lost reported, replug restarted capture by itself, video at the source rate, audio running.
- 2026-11-22, `hwtest av_sync`: **PASS on the checker**. The user could hear no difference between offsets of -10 to +15 ms, so the default of 0 stays (no best offset to record). Real finding: at -10 ms the audio buffer sank to about 5 ms and the output underran over 200 times (audible dropouts); at -5 ms there were none. The lowest offset is now -5 ms (a saved lower value is clamped on load). Larger steps (50-100 ms) would be needed to judge sync by eye; not tried.
- 2026-11-22, `hwtest tcc`: first run FAIL only because the script gave the bundle an empty RUST_LOG (empty log); fixed. Second run **PASS**: camera NotDetermined -> Granted, capture started, audio running. User confirmed both prompts appeared, the icon showed, and the menu title read PortaCap. The bundle id is now com.acupofjose.portacap, so macOS asks for camera and microphone again on the next launch.
- 2026-11-23, user report: a game at night was shown as "no picture" (black). Cause: the check averaged a few sample points. Fixed (D-013): the whole frame is scanned and only a frame with no pixel above near-black counts as blank. Fake-device runs: test card stays live, `black` is still detected. **Not yet re-checked on the real night scene.**
- 2026-11-24, branch `spike/gpui-kit` (D-014): GPUI moved to `gpui-pre` 0.3.14 with gpui-kit 0.11.0; the settings panel uses kit buttons, button groups, switches and group boxes. Fake-device smoke run (release): 60.0 fps arriving, 0 underruns, arrival→draw p95 7.3 ms. Panel screenshot checked with the fake device. **Not yet checked:** real capture stick, integer-scaling crispness with the re-applied shader patch, pointer hiding in full screen (now via `NSCursor`), clicking each control, bundle and TCC prompts on macOS 15.
- 2026-11-24, same branch: settings moved to a gpui-kit sheet on the left with tabs, the info panel became a status bar (`I`), and the title bar is gpui-kit's. Fake-device screenshots checked with the sheet open and closed; the user clicked device switching in the first kit panel and it worked. **Not yet checked:** clicking each control in the sheet, the title-bar buttons, dragging the window by the new title bar, full screen without the title bar.
- 2026-11-24, same branch: UI animations (sheet slide, hovers) ran at about 60 fps while video played, against 120 fps without video on a ProMotion display. Cause: each new video frame woke a redraw off the display's beat, which took the drawable the next display tick needed. Asking the `CAMetalDisplayLink` for 120 Hz did not help. Fix: while frames arrive, the video view redraws on every display tick (`request_animation_frame`) and takes the newest frame there; the capture wake-up only restarts it after idle. Fake device, release, sheet toggled every 1.5 s: median frame gap during the slide 16.6 ms → 8.3 ms with video (8.3 ms without); video still 60.0 fps, 0 skipped, arrival→draw p95 6.4 ms. The window now redraws at the display rate while video plays (about 25 µs of layout per frame). **Not yet checked:** a real capture stick, a 60 Hz external display.
- 2026-11-24, same branch: the settings sheet slides out on close (own panel with gpui-kit's `Presence`; test checks it is still drawn and moving left 100 ms after closing, and gone after). Window size and stats-overlay position are remembered (tests: resize then close saves the size; dragging the overlay 300 px left and 200 px down moves it exactly and saves it). Help menu with Report an Issue, Open Source Licenses (433 libraries), Check for Updates and About (tests: About and Licenses dialogs open from a menu-style dispatch). Menu bar name: screenshots show "portacap" from the old binary and "PortaCap" from the new one. **Not yet checked:** the dialogs, the sliding panel and overlay dragging were not looked at on screen, because the screen was in use; Check for Updates against GitHub was not run from the app (the repository has no release yet, so it should say so).
- 2026-11-24, same branch, user run (fake device): update check answered "no releases" as expected. The "window not found" error still appeared on quit with the window-first quit, while the app quit normally; per the user it is ignored and the workaround removed (D-016). The player view got an accessibility id, role and label so GPUI stops logging "focused element has no accessibility node"; not yet re-run with assistive technology on.
- 2026-11-24, `main`, `hwtest baseline` with the MS2130 stick, five runs. Runs 1–4 found and fixed (D-017): GPUI's 30 fps inactive-window throttle, a stall from listing audio devices on every sheet render, OBS picked before the stick, and display-tick pacing adding latency. Run 5 (90 s, hybrid pacing): **PASS** after the checker change. 447 dropped frames, but only 69 lost pictures, and 67 of those fell in the two full-screen switches (macOS animation; user confirmed). Outside them 2 lost pictures in 90 s, including a full clock-drift wave. 0 underruns, content 58–60 fps. **Still to re-run on this build:** scaling, presentation (true 1080p60), fullscreen, hotplug, and a 10-minute `drift`.
- 2026-11-24, Windows port step one (D-018): the app builds for Windows with the fake device only; video drawn as BGRA images converted on the CPU. Checked from the Mac: `cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings` passes, the NV12→BGRA conversion and the Windows fake device have unit tests, and the Mac build, clippy and tests are unchanged. **Not yet run on Windows at all**: no window has been opened there, the GitHub `windows-app` CI job has not run yet, and linking was not tried from the Mac. Real capture, hot-plug, display-awake and pointer hiding are placeholders on Windows.
- 2026-11-24, Windows port step two (D-018): Media Foundation capture in `capture-windows`: device list and modes, capture into the mailbox as NV12, hot-plug via `CM_Register_Notification`, display kept awake via `SetThreadExecutionState`, MacroSilicon chips preferred when nothing is remembered. Portable parts tested on the Mac (mode grouping, subtype mapping, device-path USB ids, strided NV12 copy, device choice). `cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings` passes. **None of it has run on Windows**: no device has been listed or opened, no frame read, hot-plug and display-awake unchecked. Step three (zero-copy DirectX drawing) postponed, see D-018.
- 2026-11-26, user report: the full-screen pointer stayed visible after switching to another app and back. The view asked the system to hide it only when its own state changed, so it did not ask again. Now the rule applies only to the window in use, and activation changes start it over. Covered by a GPUI test; **not yet checked** in the running app.
- 2026-11-26, GitHub CI for `e45cdce`, the first run to reach the Windows tests one at a time: the Linux job passed. Windows hung for two hours in `help_menu_opens_about_and_licenses`: fake frames woke the view faster than a slow machine could draw, so the test never went idle (reproduced on the Mac by slowing drawing by 30 ms). macOS failed the overlay drag test, which compared the left edge of a box anchored on the right. Both tests are fixed; the Windows work of 2026-11-27 made the same two fixes on its own, and the merged result is checked on the Mac. The GitHub runners have not run it. The access violation seen on Windows when the tests ran in parallel is **still unexplained**.
- 2026-11-27, **first runs on Windows** (Windows 11 Pro 10.0.26200, NVIDIA RTX 5070, MS2130 345f:2133 on USB 3, PlayStation 5 home screen as the source; short automated runs, audio muted). Before any change the app built and ran: fake device fine; on the stick 1080p arrived at 120 fps with about 59 fps of new pictures, using about 1.23 processor cores and 126 MB. Found and fixed: the app could hang on quit because a waiting Media Foundation read did not return after shutdown (reader now asynchronous; 4 of 4 runs quit cleanly), and asking for full-range NV12 had made Media Foundation switch the stick to MJPEG at twice the rate without saying so (colour range now follows the device, D-018). USB link read as USB 3. Also added: menus in the title bar, settings in `%APPDATA%`, update check, pointer hiding, icon and version information, `bundle.ps1`, `hwtest.ps1`.
- 2026-11-27, **open: under-delivery warning on the stick.** Automatic mode is now 1080p raw NV12 from the 240 fps range locked at 120 fps, and the stick delivers 59.94 fps in it, so the "delivers only 60 fps" warning shows. 59.94 is the usual HDMI rate, so the stick probably sends each source picture once (before, the MJPEG stream repeated them). Not proven; not tried with a 120 Hz source. The mode choice (D-009) is unchanged.
- 2026-11-27, **DirectX video surface** (D-018 step 3), same PC and stick, window 1280×720, three pairs of 30 s runs, old image path → new surface: processor use 0.46 / 0.45 / 0.38 → 0.16 / 0.16 / 0.13 cores, working set 94-97 → 76-82 MB, private memory 128-135 → 88-94 MB, arrival→draw p95 unchanged at about 7.4 ms (it ends before drawing, so it does not show the removed conversion), 0-1 lost pictures. Screenshots with the fake device: identical to the old path inside every colour bar and in the one-pixel checkerboard; bar edges differ slightly (colour is now filtered at half resolution). A temporary build that labelled the test card video range showed all 9 sampled colours exactly as computed. At a ×2 scale the checkerboard has exactly two colours (sharp); at a non-whole scale it is smoothed. Menus and the stats overlay draw over the video; a debug build compiled the shader at run time. **Not checked:** other graphics cards, recovery after a lost graphics device, integer scaling by eye, 120 fps content.
- 2026-11-27, **open: audio underruns on Windows** (same PC and stick, output to a SteelSeries Sonar virtual device, audio muted). Most runs have none or one every 5-10 s, with the old and new video path alike. In 3 of 54 short runs of the new build, underruns instead came steadily from the first second (about 6 per second, up to 219 in 35 s); 0 of 14 runs of the old build did this, and 40 further runs of the new build (28 with temporary timing logs in the audio callbacks, 12 without) did not reproduce it, so no link to the video change is shown either way. Likely, not proven: the 20 ms audio buffer target (`BASE_BUFFER_MS`) is too tight for a 22 ms Windows output buffer, so an occasional large output request empties it. Raising the audio delay in Settings › Audio adds buffer; not tried as a cure. To do: reproduce with another output device and log callback sizes.
- 2026-11-27, Windows, other observations: closing the window logs several `Invalid window handle` errors from GPUI (also before these changes). The fake device is less even than on the Mac (jitter about 6.5 ms, around 30-60 lost pictures in a short run, against the checker's limit of 30) and its audio buffer starts anywhere between 12 and 500 ms. **Not yet checked on Windows** (see `docs/WINDOWS_TESTS.md`): hot-plug, pointer hiding on screen, display kept awake, camera privacy setting, clicking through the menus, logging to a terminal, signing, a PC without development tools, Check for Updates against GitHub. **Not re-checked since these changes:** the macOS build and app, and the CI jobs.
- 2026-11-27, user report: **the full-screen pointer does not stay hidden on Windows.** Watched on the user's PC (Windows 11, release build of 6544dd6, full screen in front): the pointer was hidden, then came back 113 s after the last input and stayed. Windows asks a window for its cursor at times when the mouse has not moved; GPUI answered with the arrow, and the app asked for hiding only once. Now Windows is asked on every draw (at least four times a second) while the pointer should stay hidden, and an open dialog keeps the pointer visible. Unit tests, clippy and fmt pass. Checked on screen the same day with the fake device and a script that moves the mouse and sends the cursor request (`WM_SETCURSOR`) while the mouse is still: the old build showed the pointer and kept it, the new one hid it again within 30 ms. In both, it hid 2 s after a move, stayed visible with settings open, and hid again after minimise and restore. The user then tried the new build and reported that it works (length of the session not recorded). **Not yet checked:** an open dialog in full screen.
- 2026-11-27, **HDMI input timing read and followed (Windows)** (D-007, D-009; same PC and stick, PlayStation 5). A read-only script matched the console's video information at 2560×1440 59.94 Hz and followed it to 1920×1080. Reading stalls the stick's video (about 60 ms and three frames per full reading; 141.6 against 144.0 fps arriving with a reading every 2 s), so the app reads only before a capture starts and around interruptions of the picture. One 30 s release run in automatic mode with a 1080p input: 1920×1080 NV12 chosen, `Exact`, input read once at start, 59.9 fps arriving, 0 skipped, 0 lost pictures; the under-delivery warning still shows (120 fps mode, 60 fps source). Unit tests, clippy and fmt pass. **Not yet checked at that point:** following a resolution change (see the next entry), unplugged HDMI, interlaced input, HDR or HDCP effects, the settings sheet's text on screen, effect of a reading on audio, anything on macOS (not compiled since this change).
- 2026-11-27, user run, **automatic mode follows the input**: confirmed working. Log: Shift+V switched a saved 1440p mode to automatic (1080p chosen, `Exact`); 1080p → 1440p and back each restarted capture in the matching mode, `Exact`, about 2 s and 4 s after the picture was interrupted. All four resolution changes in two runs interrupted the picture long enough to be noticed (two of them under a saved mode, which correctly stayed). Some interruptions looked short (about 0.3 s between log lines, near the 0.25 s check interval), so a shorter one could be missed. Frame rate delivered at 1440p was not measured.
- 2026-11-27, user report, **sound on Windows**: the stick's audio was heard through PortaCap (same PC and stick; length of the session and output device not recorded). The audio underruns above remain open.
- 2026-11-27, **video mode as three selects** (D-019): the mode list in Settings › Video is now an
  automatic switch plus resolution, refresh rate and codec selects; the status bar names the
  rate in use. Windows: fmt, clippy (`-D warnings`) and all tests pass, including grouping and
  fallback tests in `capture-core` and headless app tests that click a select, pick a row with
  the keyboard and then use `V`, `⇧V`, `↑` and `Esc` on the fake device.
  Then checked on screen (release build, 1280×720 window, mouse, temporary muted settings):
  on the fake device, resolution and rate picks, the codec moving to MJPEG at 30 fps, `Esc`,
  `V`, `⇧V`, `,` and switching automatic off; on the stick, the resolution list (11 sizes,
  opening upwards) and rate list (6 to 240 fps at 1080p) drawn in full, picks of 1080p and
  60 fps, and automatic returning to 1440p. Found: at 1080p 60 the codec list had an entry
  shown as `????` (most likely RGB24, from the code and `ffmpeg -list_options`); picking it
  streamed NV12 with the "Device chose a different mode" warning (fixed in the next entry).
  **Not checked:** a list long enough to scroll, the MJPEG and YUV 4:2:2 picks on the stick,
  the picture by eye in each mode, full screen, and anything on macOS (not compiled).
- 2026-11-27, **unnamed format hidden and codec help added** (D-019): Windows formats without a
  four-character code are left out of the mode list, and a "?" beside Codec opens a card about
  each codec with a recommendation. Windows: fmt, clippy (`-D warnings`) and all tests pass,
  including a headless app test that opens the card by pointing, clicks, and closes it by
  moving away. A temporary program listing the stick's modes (read only) showed 32 modes in
  YUY2, NV12 and MJPEG and none unnamed.
  Then checked on screen (release build, same PC and stick, PlayStation 5 sending 4K, 1280×720
  window, temporary muted settings): the card drew in full above the "?", opened by pointing
  and by clicking, stayed while the pointer was on it and closed when it left; at 4K60 it
  marked YUV 4:2:2 as not offered and NV12 as recommended, at 1080p60 all three were offered;
  the 1080p60 codec list read NV12, YUV 4:2:2 and MJPEG only. **Open:** at 1080p60, picking
  MJPEG and picking YUV 4:2:2 each streamed NV12 (log: "the device streams another format than
  the chosen one"; status bar warning), as the saved MJPEG modes in a later entry did (fixed
  in the next entry). **Not checked:** the picture by eye in each mode, full screen, and
  anything on macOS (not compiled).
- 2026-11-27, **picked codec now streamed on Windows** (D-018; same PC and stick, PlayStation 5
  sending 4K). The device format is now set with `SetNativeMediaType`. A scratch program using
  `capture-windows` started each of the stick's 32 modes at its fastest and slowest rate for
  2.5 s: all 64 reported the chosen format, size and rate (`Exact`), MJPEG and YUY2 included,
  and 52 delivered frames, 51 of them close to the rate (6 fps modes arrived at 5). The other,
  3840×2160 MJPEG at 60, gave 11 fps in that pass, then 59.9 fps in two 8 s runs, with 50, 30,
  25 and 15 also at their rates. fmt, clippy (`-D warnings`) and all tests pass. **Open:** every 800×600 and 1360×768
  mode, NV12 included, delivers no picture. The stick sends frames; the rows are padded to 832
  and 1408 bytes, and `copy_frame` takes the shorter unpadded length for the locked buffer, so
  the copy refuses them. The same read of the buffer was there before this change.
  **Not checked:** the picture by eye, the app's own window after the fix, processor load when
  decoding MJPEG, other capture devices, and anything on macOS (not compiled).
- 2026-11-27, **800×600 and 1360×768 pictures fixed** (same PC, stick and source). The locked
  buffer's length now comes from `Lock2DSize`. A test on a buffer made by Media Foundation, with
  padded and unpadded rows, failed with the old length and passes now; fmt, clippy
  (`-D warnings`) and all tests pass. The same scratch program then got `Exact` and frames in all
  64 runs. Four 800×600 and 1360×768 rates were each measured for only 2.5 s; two MJPEG runs
  that gave 47-48 fps there (1360×768 and 1280×1024 at 60) gave 59.9 in two 8 s runs each.
  Saved 800×600 and 1360×768 pictures in NV12, YUV 4:2:2 and MJPEG, converted by a script,
  showed the console's menu whole and undistorted. **Open:** in those pictures and at 1280×720,
  dark areas of video-range raw frames would be drawn about 6 levels (of 255) darker than the
  same areas of full-range frames; which the source sent is not known. The ranges are the ones
  the stick or the reader reports (D-018).
  **Not checked:** these sizes in the app's own window, the release build on screen after both
  fixes, other capture devices, and anything on macOS (not compiled).
- 2026-11-27, Windows, **1440p and 4K mode frame rates** (same PC and stick; release build of 5d58abe; PlayStation 5 sending 2560×1440 at 59.94 Hz; muted unattended runs of 25 s with a saved mode, the first 5 s left out; each mode twice). Arriving fps (medians): 1440p NV12 at 60 → 59.7-59.9; 1440p NV12 at 120 → 120.0, about 59.7 of them different pictures; 4K NV12 at 30 → 30.0; 4K NV12 at 60 → 58.2-58.5; saved MJPEG modes (1440p60 → 59.2-59.9, 4K30 → 30.0, 4K60 → 58.0-58.5) streamed as NV12 with the "Device chose a different mode" notice. At most one lost picture per run. Audio underruns 0-6 per run, except 91 in one 4K30 MJPEG run (6 in the repeat). **Not checked:** the picture by eye, a 4K source, a 120 Hz source.
- 2026-11-27, Windows, **unplug/replug and a 4K console test** (same PC and stick; release build of 5d58abe; one 77 s session, automatic mode, 2560×1440 NV12 at 120). `hwtest hotplug` rules: **PASS**. The card left twice (about 8 s and 6.5 s); each time video and audio restarted by themselves about 5 s after it reappeared, `Exact`. The user confirmed both were cable pulls, the second while the console was on 4K. Found: after each restart the audio buffer began near 106 ms (12-19 ms in the first start) and fell about 1 ms per second; while disconnected after the second loss the stats line showed `audio_buffer_ms=2482000.0`. Found: during the console's 4K step the HDMI input read **1920×2160** at 59.95 Hz, so automatic mode used 1440p. Likely the reader does not allow for 4K 60 Hz being sent with half the horizontal timing (4:2:0); not proven. Frames kept arriving (120 fps, about 58 different pictures, not black). **Not checked:** the picture or sound by eye and ear, following into a 4K mode.
- 2026-11-27, **half-width 4K reading fixed in code** (D-007): 1920×2160 and 2048×2160 are now reported as 3840×2160 and 4096×2160. A unit test with halved standard timings failed before the change and passes after it. Then checked on the stick (same PC; release build of 5d58abe plus this fix; PlayStation 5 switched from 1440p to 2160p): the input read 3840×2160 at 59.95 Hz, capture changed to 3840×2160 NV12 at 60 (`Exact`) about 4 s after the picture was interrupted, and the user reported that the picture looked right. About 12 s of steady play at 59.9 fps arriving, 0 audio underruns, 14 lost pictures (all in the last 5 s before quitting), no under-delivery warning. The app was quit about 17 s after the change. **Not checked:** changing back from 4K, sound at 4K by ear, a longer session, 4K at 30 Hz, 4096×2160.
- 2026-11-27, Windows, **in-between pictures, first step** (D-020; off by default; a blend stands
  in for a generator). `fmt`, `clippy -D warnings` and the workspace tests pass, and the changed
  video shader compiles with `fxc`. **Not checked:** a real device, and anything on macOS (not
  compiled).
- 2026-11-28, Windows, **in-between pictures on screen with the fake device** (release build of
  a02bf22 plus the step above; 143 Hz screen, RTX 5070; setting on; one 10 s run each).
  `30in60`: 280 of about 300 new pictures got an in-between one, 0 cut short, 0 lost pictures,
  arrival→draw p95 20.3 ms (includes the hold); a capture of the window showed the half-and-half
  mix on the changing counter block and the edge of the sweeping bar. `normal`: only 418 of
  about 600, 0 cut short, 32 lost pictures, and the pacer reported an unsteady source at the end.
  The fake device itself is uneven on Windows (see the 2026-11-27 entry): timed without a
  window, its frames came about 16 ms or 29-32 ms apart, with 459-477 of 599 gaps within a
  quarter of 16.7 ms. Waiting with `thread::sleep` instead of `recv_timeout` put all 599 within
  it in a throwaway program.
- 2026-11-28, Windows, **fake device timing fixed** (`fake-capture`'s loop now waits with
  `thread::sleep`), and the two runs above repeated (same PC and settings, release build).
  `normal`: 605 of about 610 new pictures got an in-between one, 0 cut short, 0 lost pictures,
  jitter 0.48 ms, arrival→draw p95 13.3 ms. `30in60`: 301 of about 305, 0 cut short, 0 lost,
  jitter 0.41 ms, p95 20.7 ms. Both p95 figures include the hold. `fmt`, clippy and the workspace
  tests pass. **Not checked:** how the motion looks to the eye, the same runs with the setting
  off, the underruns and audio over a longer run, and the fake device on macOS since the change.
- 2026-11-28, Windows, **room for a real generator** (D-020): the pacer waits for a picture
  that takes time, and a maker thread runs it. `fmt`, clippy and the workspace tests pass, with
  new tests using stand-in makers. The app has no generator yet. **Not checked:** the app on
  screen since this change (the stats line's wording changed), and anything on macOS.
- 2026-11-28, Windows, **frame generation pacing on an idle PC** (144 Hz screen, fake device
  `normal` and `30in60`, release build, 20 s runs). Found there: a frame was taken, and the
  picture in between asked for, only at the next screen refresh. It is now asked for as the
  frame arrives, and a real picture that the next one overtakes always gets one refresh (the
  stats line counts it as "delayed"). With the change, the blend showed an in-between picture
  for about 600 new pictures at 30 a second and 1,195 at 60, none late or delayed, none lost.
  NVIDIA's generator was run the same way; its figures are not recorded here (D-020, licence).
  Some runs logged up to three audio underruns, with the blend as well; not compared with the
  setting off.
  **Not checked:** the capture stick, motion by eye, other screen refresh rates.
- 2026-11-28, Windows, **NVIDIA frame generation** (D-020, `crates/nvidia-frame-generation`),
  on an RTX 5070 with driver 621.01 and the runtime from `nvidia-vfx` 0.2.0.0. The ignored
  tests pass: NV12 colours survive the trip through the card in both ranges, a moving test
  square is drawn between its two positions, and the app's pacing code gets a finished picture
  from the card. `fmt`, clippy and the workspace tests pass.
  On screen with the fake device (`normal`, `30in60`; release build, window captures):
  generated pictures reached the window between real ones, in the right colours. With a folder
  that has no runtime, the message appeared and plain video carried on. That run showed three
  faults, since fixed and seen fixed in a second run (the third by test only): a long message
  ran off both sides of the window, the stats line still said "measuring", and drawing stayed
  tied to the display after the failure.
  **Not checked then:** pacing (the screen was not refreshing at its full rate during these
  runs; see the entry above), the folder button, the capture stick, motion in games by
  eye, sound while it runs, another card or runtime version, NVIDIA's SDK installer folder
  layout, and compiling on macOS or Linux.
- 2026-11-28, `main` merged with the Windows work of 2026-11-27: on the Mac fmt, clippy
  (`-D warnings`) and all tests pass, and the Windows clippy cross-check passes.
- 2026-11-28, **HDMI input reading written for macOS** (D-007), the one feature Windows had
  and the Mac lacked. Reading and following reuse the code Windows runs; only the HID
  transport is new. fmt, clippy and tests pass. To check with
  the 345f:2133 stick plugged in, run the app and open the stats overlay (HDMI input), or
  `PORTACAP_STICK_ID=<unique id> cargo test -p capture-macos reads_the_input_timing --
  --ignored --nocapture`. The unique id is the `device` field of the app's `capture started` log line. Both send only
  the read command.
- 2026-11-28, **HDMI input read on a Mac** (MS2130 345f:2133, interface `FF00:0001` with
  4096-byte feature reports, as on Windows): the ignored test read 2560×1440 at 59.95 Hz,
  241.5 MHz pixel clock. **Not checked:** the same value in the running app, following a
  resolution change, 1080p and 4K, and lost frames while reading. A run of the app from an
  automated shell got no camera permission, so no video was captured.
- 2026-11-28, user run, **automatic mode follows the input on macOS** (debug build of the
  uncommitted tree, same stick, USB 3): camera permission granted; Shift+V to automatic chose
  2560×1440 NV12 at 60 fps, `Exact`, and read 2560×1440 at 59.94 Hz. Source to 1080p: read
  1920×1080 and restarted in 1080p NV12 at 60, `Exact`, about 4.6 s after the picture went
  black; back to 1440p about 5.0 s after. Audio restarted each time. The log was read from
  the terminal. The user then checked Settings › Info and the stats overlay by eye: both seemed
  to work. **Not checked:** frame rates (no stats were logged), lost frames while reading, and
  4K.
- 2026-11-28, **repeating camera question fixed** (macOS): a bare binary started from another
  app's shell asked for camera permission 594 times in 25 seconds. The app now asks at most
  once per launch and otherwise shows help (`capture_core::PermissionStep`, tested). A real
  run on the fix branch logged two permission lines. The user saw the new help message in the
  app.
- 2026-11-28, Windows, **NVIDIA download from inside the app** (D-020; same PC, RTX 5070,
  driver 621.01). `fmt`, `clippy -D warnings`, the workspace tests and the licence list check
  pass; the installer is tested with small stand-in packages read from disk. Run through the
  installer, a copy of NVIDIA's real package already on this PC matched the fixed SHA-256 and
  unpacked; the ignored NVIDIA tests pass with those files. NVIDIA's address answered a headers
  request with the expected size. In the app (release build, fake device, a test download
  folder): the card line named the RTX 5070; the offer showed size, licence links and a greyed
  **Download and install**, which did nothing when clicked; with files already in the folder,
  **Use the downloaded NVIDIA files** put them to use and the NVIDIA card made in-between
  pictures. **Not checked:** a real download from NVIDIA through the app, its progress and
  Cancel on screen, accepting the licence and the links by hand, a failed download on screen,
  quitting during a download, a clean PC, other cards or drivers, and compiling on macOS or
  Linux.
- 2026-11-28, user run, **real NVIDIA download through the app** (same PC, release build of the
  tree above): the user ran it and reported that it works. Seen afterwards on disk: 18
  libraries in `%LOCALAPPDATA%\PortaCap\nvidia\0.2.0.0\nvvfx\libs`, no partial download left,
  and the settings pointing at that folder. **Not reported:** which steps were tried, such as
  Cancel and carrying on, and what was on screen.
- 2026-11-28, **iPad milestone I0** (D-021, `docs/IPAD.md`): the app builds for
  `aarch64-apple-ios-sim` and runs in the iOS 26.5 simulator (iPad Pro 11-inch M5) with
  `SIMCTL_CHILD_PORTACAP_FAKE=normal`. Built with `packaging/ios/bundle-simulator.sh target/ios
  --release --features runtime-shaders` (this Mac lacks the Metal Toolchain). Seen: the test card
  drawn through `surface()`, `Exact` 1080p60 NV12, 60 fps arriving; a tap on Settings opens the
  sheet; picking the second test pattern restarted capture, was saved in the app container's
  `Library/Application Support/PortaCap/settings.json` and came back after a relaunch; the clock
  and battery are hidden. In the simulator, arrival→draw p95 was about 16 ms with about 6 lost
  pictures per second (Mac: about 6 ms, none); the simulator draws on the Mac's graphics card,
  so this says nothing about an iPad. fmt, clippy (`-D warnings`) for macOS, the iOS simulator
  and Windows, all Mac tests and a Mac fake-device smoke run pass.
  **Open:** audio fails on iOS ("The requested stream configuration is not supported", I2);
  the status bar at the bottom runs under the home-indicator area and the sheet ignores the
  safe area (I3); Check for Updates and the window-size setting are still there on iPad.
  Later the same day, with the Metal Toolchain installed: a build without `runtime-shaders`
  (precompiled shaders) drew the test card, 60.1 fps arriving, and a `PORTACAP_SMOKE=6` run
  ended by itself. **Not checked:** a real iPad, a capture card, the keyboard shortcuts,
  portrait.
- 2026-11-28, **first real iPad run** (iPad Pro 11-inch M1, iPadOS 26, built and signed with
  `packaging/ios/PortaCap.xcodeproj`): the fake device ran at 59.9 fps, arrival→draw p95
  4.9 ms, no lost pictures. With the MS2130 stick: the camera prompt appeared, "USB3 Video" was
  found, 1920×1080 NV12 was locked (`Exact`) and the picture looked right to the user; unplugging
  was noticed. **Open:** no sound (cpal on iOS only offers "Default Device", so no input
  matched; I2); the replug was not seen in the log; the mode was logged as 240 fps, while the Mac
  tops out at 120 (not checked).
- 2026-11-28, **touch layout** (I3, part): on iPad the controls are one size larger
  (`touch_layout.rs`), the status bar and settings sheet pad for the safe area, a tap shows the
  settings button, and a swipe from the left edge opens Settings. iPadOS 26 shows a windowed app
  even with `UIRequiresFullScreen`; its leading-edge gesture then reports only its start and
  cancels the touches, so Settings opens as soon as the gesture starts (`edge_swipe.rs`; a touch
  pan from the edge is the fallback, tested). The window buttons are drawn over the top-left
  corner outside the safe area, so the sheet's title is pushed down on iPad. Seen in the
  simulator: the swipe opens the sheet with the larger controls. On the iPad the user found
  the swipe worked well, but the controls still small and the status bar text too close to
  the edges. Buttons, selects and list rows now get at least 48 × 48 pixels on iPad
  (`touch_target`; gpui-kit's large button is only 32 tall), − and + and "Look again" 40, the
  switches are the large size, and the status bar text keeps 24 pixels from each side (8 on
  the desktop, which is gpui-kit's own padding and had been lost to the safe-area change).
  Then the settings tabs: on iPad they are gpui-kit's large size and share the sheet's width
  evenly, and the status bar text is centred in the whole bar (bottom safe area included),
  which still keeps it clear of the home indicator. Seen in the simulator (a tap on "Info"
  switches tab); installed on the iPad, **not yet tried there**.
- 2026-11-28, **iPad app icon**: `tools/icon/make-icon.swift` also writes a 1024 × 1024 opaque
  iPad icon (the Mac icon's plate and artwork, filling the square) into
  `packaging/ios/Assets.xcassets`. The Xcode project compiles the catalog
  (`ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon`) and `bundle-simulator.sh` runs `actool`
  itself. The Mac `.icns` came out byte-identical. Seen on the simulator's home screen;
  installed on the iPad.
- 2026-11-29, **iPad sound** (I2, part): cpal's iOS backend reports a buffer range of 0 to 0
  and refuses every fixed buffer size, which was the "requested stream configuration is not
  supported" error; `audio-passthrough` now asks for no size there. The app sets up the audio
  session itself (`capture-macos/src/audio_session.rs`: play and record, speaker and Bluetooth
  A2DP output, 48 kHz, 5 ms I/O buffer), lists inputs from it and makes the matched input the
  preferred one before cpal opens "Default Device". On every system, sound that piled up while
  the output was opening is now dropped when playing starts: the first iPad output took 1.8 s
  to open, and on the Mac the test tone now sits at 15–17 ms instead of about 41 ms (two runs,
  no underruns). On the iPad (fake device, 10 s): session at 48 kHz with a 5.3 ms buffer, about
  20 ms buffered, no underruns, and the user heard the tone. In the simulator 3 and 16
  underruns in two 6 s runs (its sound goes through the Mac). The iPad's shortcut list no
  longer offers full screen and quit, which GPUI ignores there. The Help entries (Check for
  Updates, Report an Issue, licences, About) are not reachable on iPad at all: like the Mac,
  it has no buttons for them in Settings, and unlike the Mac, no menu bar (fixed the next day,
  below). **Not checked:** the capture stick's sound, headphones, Bluetooth, unplugging, and
  interruptions such as calls or Siri (handled the next day, below, but not tried).
- 2026-11-29, **iPad without the stick** (I1–I4, part):
  - **Demo device.** The iPad's device list ends with "Demo (test pattern and tone)", the fake
    device under its own id (`DEMO_DEVICE_ID`), so App Review and anyone without a card can
    see the app work. It never starts by itself (`device_to_start` skips it, tested), so nobody
    hears its tone uninvited, and any real device that appears takes over from it. The empty
    screen on iPad points to it. Seen in the simulator: listed, not started on launch or
    relaunch, started when tapped, with picture and tone.
  - **Help on iPad.** Settings › Info has Report an Issue, Open Source Licenses and About;
    Check for Updates is left out (the App Store updates the app). The licence list is now
    generated for iPad too (`third_party_licenses-ios.tsv`, 411 libraries; it used Windows'
    list before). Seen in the simulator: both dialogs open.
  - **Interruptions and route changes.** `AudioSessionWatcher` (`capture-macos`) reopens the
    sound streams after an interruption ends (call, Siri, alarm), when a device appears or goes
    (headphones, AirPods, the card), and after a media server reset (set up again from
    scratch). The capture session asks for camera access while multitasking, so the picture
    keeps running in Split View and Stage Manager on iPads that support it (iPadOS 26 ignores
    `UIRequiresFullScreen`). **Not checked:** any of this happening; only built.
  - **Privacy manifest.** `packaging/ios/PrivacyInfo.xcprivacy`: no tracking, no collected
    data; file timestamps (C617.1) and system boot time (35F9.1), as the binary calls `stat`
    and `clock_gettime`. In the Xcode build and the simulator bundle.
  - **Vendored `gpui-pre-ios`** (`vendor/README.md`): the home indicator fades out while
    nobody touches the screen, and hardware keyboard keys now reach key bindings (upstream
    read keys only through its text field). Seen in the simulator: Up raised the volume to
    85 %, the indicator faded. The simulator cannot type letters as key presses, so letter
    shortcuts are **not checked**. Portrait works in the simulator (camera and microphone
    prompts, empty screen, Settings).
  - CI lints the iPad app for the simulator on the `macos-arm64` runner. Installed and started
    on the iPad (it lists the demo device). fmt, clippy for macOS, Windows and the iOS
    simulator, and `cargo test --workspace` pass.
- 2026-11-28, **publishing releases to GitHub** (D-022): GitHub had no releases and no
  workflow that made one. A `v*` tag on Gitea now publishes the disk image and the Windows zip
  on Gitea and GitHub, and fails without Developer ID signing and notarization, or without
  release notes rewritten in the tagged commit (`docs/releases/<tag>.md`), which become the
  release text. Tested on the Mac: the release script against a stand-in GitHub and temporary
  repositories, and the two signing steps with stand-in tools. The owner reports having added
  the token to Gitea. **Not yet run:** the workflow itself, the token, and anything against the
  real GitHub.
- 2026-11-28, **styled disk image**: the Mac download now opens as a 660 × 400 window with a
  drawn background, the app and the Applications link in fixed places, and the app icon on the
  volume. Tested on macOS 26 in dark mode with ad-hoc signed images: the window looked as
  intended, also with a second copy mounted. **Not checked:** light mode, macOS 15, a signed
  and notarized image, and a build on the Gitea runner.
- 2026-11-28, **first release published from Gitea, and GitHub Actions removed** (D-022):
  tag `v1.2.0` published the disk image and the Windows zip on Gitea and on GitHub, with the
  written notes as the text of both. The released files were not downloaded or opened. The last
  GitHub workflow run, on the released commit, passed on Linux and macOS and crashed in the
  Windows tests with an access violation, during or just before
  `a_menu_choice_reaches_the_player_when_nothing_had_the_focus`, with one test at a time. The
  Windows job of the Gitea build passed. The crash is **unexplained**; Windows tests now run
  only on the Gitea runner.
- 2026-11-28, **one mode policy** (D-023, step 1): `capture_core::mode_policy` decides the
  mode and whether it is the saved one or automatic, and only an automatic session follows the
  HDMI input. A saved mode the device does not offer now counts as automatic, so the input is
  followed (before, it never was). `V` steps through the resolutions the select lists. Unit
  tests (9 new, capture-core), the app tests, clippy and fmt pass. **Not checked on
  hardware:** following the input under a saved mode the device lost, and `V` on the stick.
- 2026-11-28, **settings as the only truth** (D-023, step 2): the player no longer keeps its
  own copies of volume, mute, A/V offset, scaling, aspect and the stats switch, and writes the
  settings file at most every 500 ms while changes keep coming (once at close). A hand-edited
  A/V offset outside −5…200 ms is clamped on load. Unit tests (5 new), the app tests, clippy
  and fmt pass. **Not checked by hand:** holding the volume key, then quitting, keeps the
  last volume.
- 2026-11-28, **player state behind commands** (D-023, step 3): `player_state.rs` holds the
  devices, the session, the permission step, the HDMI input timing, the settings and the
  status line, with no GPUI and no platform types. Keys, clicks and finished background jobs
  become commands; `PlayerView` runs the effects and draws. Every finished job carries its
  session id, so an audio restart or HDMI reading that comes back after a device switch is
  thrown away, and a start that finishes after its device was unplugged is stopped. Status
  messages are no longer drawn over the picture while the settings sheet is open. 23 plain
  tests of the state (4 window tests became plain ones); the window tests, clippy (macOS, Windows,
  iPad), fmt and a fake-device smoke run pass. **Not checked:** the Windows-only window tests
  (compiled, not run), and on hardware: unplugging during a start, switching device while the
  audio input changes.
- To test without a capture card: run `cargo run -p portacap-app --release` from your own
  Terminal, allow the camera prompt, then open the settings sheet (`,`) and pick a camera.
  The built-in camera is not NV12 60 fps, so expect a "device chose a different mode" notice.

## Known gaps

- Windows: see the 2026-11-27 entries above and `docs/WINDOWS_TESTS.md`. HDCP state and EDID are not reported over UVC on either system.
- Following the HDMI input on macOS is not checked at 4K, and the frames lost while reading are not measured there.
- The pointer hides after 2 s without movement in full screen (`CursorStyle::None`). Built, **not yet seen** in full screen.
- Integer scaling samples brightness nearest-neighbour through a patched GPUI shader (D-012, now `vendor/gpui-pre-apple`). It compiles and the app runs with it, but the crispness has **not been checked by eye** yet.
- USB link speed is read from IOKit for USB cameras (`capture-macos/src/usb_speed.rs`); the mode-list guess is only a fallback.
- The fake device draws its test card on the CPU; in debug builds it may run below 60 fps.
  Use `--release` for timing checks.
- ProMotion: frame-driven redraws are expected to keep presentation at the source rate; measure
  on hardware (spec open question).
