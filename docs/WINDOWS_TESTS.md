# Windows test checklist

The Windows port (D-018) builds and passes its checks, but has never run on Windows. This list
is the first hands-on run. Write each result in `docs/STATUS.md` (device testing log), with
the Windows version and the capture device.

You need: a Windows 10 or 11 PC (x64), the MS2130 stick, a console or other HDMI source, Rust
from <https://rustup.rs> with the Visual Studio C++ build tools it asks for, and this
repository. Run the commands in PowerShell from the repository folder.

## 1. Build and checks

```powershell
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p portacap-app
```

- [ ] All three succeed.

## 2. Fake device (no hardware)

```powershell
$env:PORTACAP_FAKE="normal"; $env:PORTACAP_SMOKE="10"; .\target\release\portacap.exe
```

- [ ] A window opens with the moving test card, colours like on the Mac (grey bars, no green
      or purple tint).
- [ ] The log shows `arriving 60.0 fps`, and the app quits by itself after 10 s.
- [ ] Run again without `PORTACAP_SMOKE`: Tab shows stats, `,` opens settings, `S` changes
      scaling, F11 or `F` enters full screen, Esc leaves it, Ctrl+Q quits.

Clear the variables before the next steps: `Remove-Item Env:PORTACAP_FAKE, Env:PORTACAP_SMOKE`.

## 3. Real device

```powershell
$env:RUST_LOG="info"; .\target\release\portacap.exe
```

- [ ] With the stick plugged in, it is picked by itself (not the laptop webcam) and the
      console picture shows.
- [ ] Settings › Device lists the stick and any webcam; switching between them works.
- [ ] The mode list matches what the stick offers (1920×1080 at 60 and 30 fps, MJPEG and
      YUY2 or NV12). Press `V` through several modes; each one shows a picture.
- [ ] Colours look right: dark scenes are dark, not grey (a grey black means the
      full-range request was ignored).
- [ ] Stats overlay (Tab): note arrival fps, arrival→draw p95, skipped and lost pictures, and
      CPU use in Task Manager (frames are copied and converted on the CPU for now).
- [ ] Audio plays from the stick's input; mute and volume work.

## 4. Hot-plug

- [ ] Unplug the stick while it plays: the app notices within a few seconds and shows the
      "no capture device" help (or falls back to the webcam).
- [ ] Plug it back in: capture restarts by itself on the stick.
- [ ] Plug it into a different USB port: still recognised as the same device.

## 5. Display stays awake

- [ ] Set Settings › System › Power › "Turn off my screen after" to 1 minute. Leave the app
      playing without touching the PC for 2 minutes: the screen stays on.
- [ ] Quit the app and wait 2 minutes: the screen turns off as usual.
- [ ] `powercfg /requests` (in an administrator PowerShell) lists `portacap.exe` under
      DISPLAY while the app runs.

## 6. Camera privacy

- [ ] Turn off Settings › Privacy & security › Camera › "Let desktop apps access your
      camera", start the app: it says camera access is not allowed, with the Windows wording.
      Turn it back on afterwards.

## 7. Help menu

Windows has no menu bar, and the app does not yet put the Help items anywhere else (D-018,
step 4). Note whether GPUI shows any menu at all.

- [ ] If a menu shows: About says "Windows" and the build; Open Source Licenses lists about
      418 libraries; Check for Updates answers.
