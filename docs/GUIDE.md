# Using PortaCap

## What it does

- Finds capture devices and follows them as you plug them in and out.
- Reads every video mode the device offers and picks the best one for games: smooth 60 fps
  first, raw over MJPEG, 1080p preferred. Or pick the resolution, refresh rate and codec
  yourself (see [Video mode](#video-mode)).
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
| `V` / `⇧V` | next resolution (remembered per model) / back to automatic |
| `M`, `↑`, `↓` | mute, volume |
| `[` / `]` | audio earlier / later |
| `⇧A` | next audio input (remembered per device) |
| `⌘Q` | quit |

PortaCap remembers the window size and where you dragged the stats overlay. The **Help** menu
has Report an Issue (opens the GitHub issues page), Open Source Licenses, Check for Updates
(asks GitHub for the newest release; nothing is checked unless you choose it) and About, which
shows the version and build and can copy them for a bug report.

## Video mode

Settings › Video has a **Choose automatically** switch and three lists:

1. **Resolution**: every picture size the device offers.
2. **Refresh rate**: the frame rates it offers at that size.
3. **Codec**: the formats it offers at that size and rate, for example NV12 (raw) or MJPEG
   (compressed).

Point at or click the **?** beside Codec to read what each of the device's codecs costs and
which one is recommended at the size and rate picked. In short: NV12 when it is offered, then
YUV 4:2:2, and MJPEG when it is the only way to get the size or rate you want.

While automatic is on, the lists show the mode PortaCap picked. Changing any of them turns
automatic off, and the choice is remembered for that device model. Changing the resolution or
refresh rate keeps your other choices where the device offers the combination, and otherwise
moves to the nearest refresh rate and the best codec it does offer. A rate or codec that is
missing from a list belongs to another combination: pick the resolution first, then the rate,
then the codec. Switch **Choose automatically** back on (or press `⇧V`) to let PortaCap pick
again; switching it off keeps the mode in use.

`V` steps to the next resolution in the list and turns automatic off, as picking it does; the
refresh rate and codec stay where the device offers them.

If the device no longer offers the mode you picked (after a firmware update, or on another
port), PortaCap chooses automatically and follows the HDMI input until it does again; your
choice stays remembered.

## In-between pictures (experimental, Windows)

Settings › Picture has an **In-between pictures** switch, off by default. It shows an extra
picture between two pictures from the console, and delays the game by about half the time between
them. It needs a screen that refreshes about twice as often as the game draws (120 Hz or more for
a 60 fps game). The stats overlay (Tab) says whether it is acting and, if not, why.

On its own the extra picture is a blend of its two neighbours, which looks like a short
cross-fade. With an NVIDIA RTX 40 or 50 series card and driver 570.65 or later, NVIDIA's frame
generation can make it instead. PortaCap can get NVIDIA's files for you. In Settings › Picture:

1. Check the line naming your graphics card. It says whether the download suits it.
2. Open and read NVIDIA's licence texts from the links, then switch on **I accept NVIDIA's
   licence terms**.
3. Press **Download and install**. It fetches 436 MB straight from NVIDIA and unpacks 563 MB
   into `%LOCALAPPDATA%\PortaCap\nvidia` (keep about 1 GB free). You can cancel; the next try
   carries on where it stopped.

PortaCap then uses the files at once. Delete that folder to get the space back.

If you already installed NVIDIA's Video Effects runtime yourself, press **Choose NVIDIA
folder…** and pick the folder that holds `NVVideoEffects.dll`. PortaCap has been tried with the
one inside NVIDIA's `nvidia-vfx` Python package (version 0.2.0.0), whose libraries are in its
`nvvfx\libs` folder. PortaCap loads the libraries from that folder, so choose only one you
installed yourself.

If NVIDIA frame generation fails, PortaCap shows the plain video and says why; switch
**In-between pictures** off and on to try again. **Use the blend** forgets the folder; a
downloaded copy stays and can be picked again with **Use the downloaded NVIDIA files**.

## Travel tips

- Set the console to **1080p** output. Many sticks tell the console they accept 4K, then
  downscale, which costs time and frame rate.
- **PS5:** turn off Settings > System > HDMI > Enable HDCP *before* you leave, while you still
  have a TV. Switch, Switch 2 and Xbox turn HDCP off for games by themselves.
- Plug the stick straight into a USB-C / Thunderbolt port with a short USB 3 cable. On USB 2
  you get MJPEG only (PortaCap warns you in the status bar).
