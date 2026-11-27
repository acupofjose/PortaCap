# Hardware tests

Some things only a real capture stick, console and Mac can show. This file is how to test
them so that **you do the physical part and the app's log shows what happened**, which can then
be checked by a script (or by Claude) without you describing it.

## How it works

1. Run `scripts/hwtest.sh <step>` in a Terminal.
2. It prints what to do, builds and starts the app with logging on, and saves the log in
   `target/hwtest/<step>-<time>.log`.
3. Do the steps. Quit the app with Cmd-Q.
4. The script checks the log and prints `PASS` or `FAIL` per rule, and saves it to
   `target/hwtest/<step>.result.txt`.
5. Tell Claude "`<step>` is done". Claude can read the log and result, re-run the check with
   `scripts/hwtest.sh check <step>`, and update `docs/STATUS.md`.

Things only you can judge (a crisp picture, whether sound and picture line up) are marked
**you judge** below. Tell Claude what you saw; the log records only what the app did.

```bash
scripts/hwtest.sh list           # all steps
scripts/hwtest.sh baseline       # run one
scripts/hwtest.sh check baseline # check the newest baseline log again
```

Each run uses its own settings file (`target/hwtest/settings-<step>.json`), so a saved mode
or scaling never leaks between steps. Try the script without hardware:
`HWTEST_FAKE=normal scripts/hwtest.sh baseline`.

## On Windows

`scripts\hwtest.ps1` takes the same steps and uses the same checker. Run it from the repository
folder; it needs Python 3.10 or newer. Quit the app with Ctrl+Q or by closing the window.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\hwtest.ps1 list
```

```powershell
powershell -ExecutionPolicy Bypass -File scripts\hwtest.ps1 baseline
```

The `tcc` step tests macOS permission prompts and is not available. `presentation` was written
for a ProMotion display; on Windows, run it on the display you play on.

## What the app logs

Lines of the form `INFO hwtest event="..." key=value`. Turn on the periodic stats line with
`PORTACAP_LOG_STATS=<seconds>` (the script uses 2). Events: `permissions`, `devices`,
`device_lost`, `capture_started`, `capture_failed`, `signal`, `status` (every on-screen
message), `stats`, `fullscreen`, `pointer`, `audio_quirk`. Code: `player_view/telemetry.rs`.

## Steps

| Step | Status item it settles | You do | You judge |
|---|---|---|---|
| `baseline` | M0/M2 on your stick: exact mode, audio on, steady fps | start, wait 30 s | picture and sound feel right |
| `hotplug` | M1 hot-plug, M2 unplug/replug | unplug USB, wait 5 s, replug | |
| `signal` | M4 HDCP / no-signal help screen | unplug HDMI (or console off) 10 s, restore | help text appeared and was useful |
| `fullscreen` | M4 full screen, pointer hide | F, keep still 5 s, move, Esc | |
| `drift` | M3 drift control over time | leave running 10 min with sound | no audible glitches |
| `usb2` | M5 USB link detection | plug into a USB 2 port or hub | the warning text in the status bar (I) |
| `av_sync` | M3 A/V offset keys | `]` ×3, `[` ×6, `]` ×3 on a clap or beep | which offset looks best (note it in STATUS) |
| `scaling` | M4 scaling modes, GPUI patch D-012 | S ×5, A ×3 | **Integer mode looks crisp**, others smooth |
| `mode_lock` | M2 mode lock / automatic | V ×3, then Shift-V | |
| `ms2109` | M3 MS2109 audio fix | use an MS2109 stick | sound is correct, not mono or wrong speed |
| `tcc` | M6 bundle, camera and microphone prompts | answer Allow twice | prompt text reads well |
| `presentation` | spec open question: ProMotion pacing | 2 min on the built-in display | motion looks even |

Not covered by a step: Developer ID signing and notarisation (needs your Apple credentials; run
`packaging/macos/bundle.sh` with your identity and `xcrun notarytool` by hand) and the MS2130 HID
probe (blocked on purpose by D-007).

## Checking the checker

`python3 -m unittest discover tools/hwtest` runs the rules against made-up logs. It runs in CI.
When a rule changes, change its test with it.
