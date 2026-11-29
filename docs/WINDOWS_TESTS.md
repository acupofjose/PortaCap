# Windows test checklist

The Windows port (D-018) first ran on Windows on 2026-11-27. Automated runs on that day
covered building, the fake device and short runs with an MS2130 stick; what they showed is in
the device testing log in `docs/STATUS.md`. This list is what still needs a person at the PC.
Write each result in that log, with the Windows version and the capture device.

You need: a Windows 10 or 11 PC (x64), the MS2130 stick, a console or other HDMI source, Rust
from <https://rustup.rs> with the Visual Studio C++ build tools it asks for, and this
repository. Run the commands in PowerShell from the repository folder. The steps in
`docs/HARDWARE_TESTS.md` also run here, with `scripts\hwtest.ps1`.

## 1. Build and checks

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

```powershell
cargo test --workspace
```

```powershell
cargo build --release -p portacap-app
```

- [ ] All three succeed.

## 2. Fake device (no hardware)

```powershell
$env:PORTACAP_FAKE="normal"; .\target\release\portacap.exe
```

- [ ] A window opens with the moving test card, colours like on the Mac (grey bars, no green
      or purple tint), and the movement looks even.
- [ ] Tab shows stats, `,` opens settings, `S` changes scaling, F11 or `F` enters full screen,
      Esc leaves it, Ctrl+Q quits.
- [ ] In Integer mode, with a window larger than the picture, pixels look square and crisp.

Clear the variable before the next steps: `Remove-Item Env:PORTACAP_FAKE`.

## 3. Real device

```powershell
.\target\release\portacap.exe
```

- [ ] With the stick plugged in, it is picked by itself (not the laptop webcam) and the
      console picture shows, with sound.
- [ ] Settings › Video lists the stick and any webcam; switching between them works.
- [ ] Settings › Video: open each of the three video mode selects. The menus are drawn in full
      and scroll if long. Pick values with the mouse: the others stay or move to a valid
      combination, the picture shows, and the status bar names the same mode. Shortcuts still
      work afterwards, and **Choose automatically** goes back.
- [ ] Pick each codec the list offers: no "Device chose a different mode" notice appears, the
      picture shows, and the status bar names that codec.
- [ ] Pick 800×600 and 1360×768 (where offered): the picture shows, straight and in colour.
- [ ] No codec reads `????`. Point at the **?** beside Codec, then click it: the card is drawn
      in full above the mark, its text is readable, the recommended codec matches the list, and
      it closes when the pointer leaves.
- [ ] Press `V` through several video modes; each one shows a picture. Note which modes show
      the "delivers only … fps" warning, and the source's own refresh rate.
- [ ] Colours look right: dark scenes are dark, not grey, and bright ones are not clipped.
- [ ] Play for 10 minutes with the stats overlay (Tab): note arrival fps, arrival→draw p95,
      skipped and lost pictures, and audio underruns. Listen for clicks.
- [ ] Minimise, restore, maximise, move to another monitor, lock and unlock the PC, and let it
      sleep and wake: the picture comes back each time.

## 4. Hot-plug

- [ ] Unplug the stick while it plays: the app notices within a few seconds and shows the
      "no capture device" help (or falls back to the webcam).
- [ ] Plug it back in: capture restarts by itself on the stick.
- [ ] Plug it into a different USB port: still recognised as the same device. In a USB 2 port
      the status bar warns about the slow link.

## 5. Full screen and display awake

- [ ] In full screen the pointer hides after 2 s without movement and comes back when moved,
      also after switching to another app and back.
- [ ] Set Settings › System › Power › "Turn off my screen after" to 1 minute. Leave the app
      playing without touching the PC for 2 minutes: the screen stays on.
- [ ] Quit the app and wait 2 minutes: the screen turns off as usual.
- [ ] `powercfg /requests` (in an administrator PowerShell) lists `portacap.exe` (`PortaCap.exe`
      for the download) under DISPLAY while the app runs.

## 6. Camera privacy

- [ ] Turn off Settings › Privacy & security › Camera › "Let desktop apps access your
      camera", start the app: it says camera access is not allowed, with the Windows wording.
      Turn it back on afterwards.

## 7. Menus and Help

- [ ] The menus in the title bar open, and each item works. In full screen, the settings
      sheet's Info tab offers the window and help actions.
- [ ] Help › About says "Windows" and the build; Open Source Licenses lists about 418
      libraries; Check for Updates answers.

## 8. The download

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\bundle.ps1
```

- [ ] On a PC without the development tools, unzip and start `PortaCap.exe`: it runs, with its
      icon in Explorer and on the taskbar. (Unsigned, so SmartScreen warns once.)
- [ ] Starting it from a terminal shows log lines there when `$env:RUST_LOG="info"` is set.
