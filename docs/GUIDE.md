# Using PortaCap

## What it does

- Finds capture devices and follows them as you plug them in and out.
- Reads every video mode the device offers and picks the best one for games: smooth 60 fps
  first, raw over MJPEG, 1080p preferred. Or step through modes by hand (`V`).
- Tells you what it knows about the HDMI signal (and what macOS cannot tell anyone).
- Plays the device's audio with drift correction, so the delay stays put over hours. Fixes the
  MS2109 "96 kHz mono" audio bug automatically.
- Fit / fill / stretch / integer / 1:1 scaling, 16:9 or 4:3 override, full screen.
- Explains black screens (HDCP) per console.

## Shortcuts

| Key | Action |
|---|---|
| `F` or `⌃⌘F` | full screen (`Esc` leaves) |
| `Tab` | stats overlay (fps, jitter, latency, audio buffer); drag it anywhere, it stays there |
| `I` | status bar under the picture: device, mode, signal, audio, warnings |
| `,` or `⌘,` | settings sheet: video, picture, audio, and an Info tab with details and shortcuts |
| `S` / `A` | next scaling mode / aspect override |
| `D` | next capture device |
| `V` / `⇧V` | next video mode (remembered per model) / back to automatic |
| `M`, `↑`, `↓` | mute, volume |
| `[` / `]` | audio earlier / later |
| `⇧A` | next audio input (remembered per device) |
| `⌘Q` | quit |

PortaCap remembers the window size and where you dragged the stats overlay. The **Help** menu
has Report an Issue (opens the GitHub issues page), Open Source Licenses, Check for Updates
(asks GitHub for the newest release; nothing is checked unless you choose it) and About, which
shows the version and build and can copy them for a bug report.

## Travel tips

- Set the console to **1080p** output. Many sticks tell the console they accept 4K, then
  downscale, which costs time and frame rate.
- **PS5:** turn off Settings > System > HDMI > Enable HDCP *before* you leave, while you still
  have a TV. Switch, Switch 2 and Xbox turn HDCP off for games by themselves.
- Plug the stick straight into a USB-C / Thunderbolt port with a short USB 3 cable. On USB 2
  you get MJPEG only (PortaCap warns you in the status bar).
