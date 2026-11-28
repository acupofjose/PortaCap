<p align="center">
  <img src="docs/header.png" alt="PortaCap: Media Capture on Windows, Mac and iPad" width="100%">
</p>

PortaCap lets you play your game console on your Mac. Plug in a USB HDMI capture device,
connect your console to it, and PortaCap shows the picture and plays the sound with as little
delay as it can. It is made for common capture sticks and boxes (see
[Capture cards](#capture-cards) for what has been confirmed), and runs on Macs with Apple
silicon (macOS 15 or later).

## Capture cards

✅ means seen working with PortaCap on real hardware. ❓ means not confirmed: it may well
work, but nobody has checked. Windows (x64) is a newer port.

### Our card

The card PortaCap is tested with is a generic USB 3 stick with a MacroSilicon MS2130 chip. It
shows up as "USB3 Video", with USB ID `345f:2133`.

| Feature | macOS | Windows |
|---|:---:|:---:|
| Found, with its video modes | ✅ | ✅ |
| USB 3 connection recognised | ✅ | ✅ |
| 1080p video (uncompressed NV12) | ✅ | ✅ |
| Keeping a chosen video mode | ✅ | ✅ |
| Sound | ✅ | ✅ ¹ |
| Unplugging and plugging back in | ✅ | ✅ ² |
| Reading the source's resolution over HDMI (1080p, 1440p, 4K) | ❓ ³ | ✅ |
| Changing video mode to match the source (1080p, 1440p, 4K) | ❓ ³ | ✅ |
| 1440p at the full frame rate (60 and 120 fps modes) | ❓ ⁴ | ✅ ⁵ |
| 4K video at 30 fps | ❓ | ❓ ⁶ |
| 4K video at 60 fps | ❓ | ✅ ⁷ |
| 4K output from the console | ❓ | ✅ ⁸ |

Unless a note says otherwise, the macOS results come from builds of 22 to 24 November 2026;
later changes have not been checked on a Mac.

1. Some Windows test runs had audio dropouts.
2. On Windows, video and sound restarted by themselves about 5 seconds after the card came
   back. Sound then ran about 0.1 s behind, slowly catching up.
3. On 28 November 2026 a Mac read 1080p and 1440p sources from the card and changed video
   mode to match, both ways. 4K has not been checked there.
4. In its 2560×1440 60 fps mode, the stick delivered 40 fps on a Mac.
5. Measured with a 1440p 60 Hz source, so in the 120 fps mode there were about 60 different
   pictures a second.
6. On Windows, frames arrived at 30 fps, scaled up from a 1440p source, but nobody has checked
   the picture.
7. On Windows, 59.9 fps with a 4K source in a short test, but about 58 fps when scaled up
   from a 1440p source.
8. Tested on Windows at 4K 60 Hz for under 20 seconds: the picture looked right. Sound at 4K
   has not been confirmed.

### Common USB 3 cards

| Card | macOS video | macOS sound | Windows video | Windows sound |
|---|:---:|:---:|:---:|:---:|
| **Our card:** MS2130 stick, `345f:2133` | ✅ | ✅ | ✅ | ✅ |
| Other MS2130 sticks (other USB IDs) | ❓ | ❓ | ❓ | ❓ |
| MS2131 sticks (MS2130 family with HDMI loop-out) | ❓ | ❓ | ❓ | ❓ |
| Elgato HD60 X | ❓ | ❓ | ❓ | ❓ |
| Elgato Cam Link 4K | ❓ | ❓ | ❓ | ❓ |
| AVerMedia Live Gamer Ultra (GC553) | ❓ | ❓ | ❓ | ❓ |
| Razer Ripsaw X | ❓ | ❓ | ❓ | ❓ |
| Magewell USB Capture HDMI Gen 2 | ❓ | ❓ | ❓ | ❓ |

Sticks with the older MS2109 chip are USB 2, so they are not listed. PortaCap has a fix for
their audio, but it has not been tried on a real one (❓).

Details and dates for each check are in [Project status](docs/STATUS.md).

## Documentation

- [Using PortaCap](docs/GUIDE.md): what it does, keyboard shortcuts, and tips for travelling
  with a console.
- [Building and developing](docs/DEVELOPMENT.md): how to build, sign and test it.
- [Specification](docs/SPEC.md): what PortaCap is meant to do and why.
- [Design decisions](docs/DECISIONS.md): choices made along the way, with reasons.
- [Project status](docs/STATUS.md): what works and what has been tested on real hardware.
- [Hardware tests](docs/HARDWARE_TESTS.md): how the hardware checks are run.

## License

Dual-licensed under either the [MIT license](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your option.
