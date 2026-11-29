<p align="center">
  <img src="docs/header.png" alt="PortaCap: Media Capture on Windows, Mac and iPad" width="100%">
</p>

> [!WARNING]
> This project was using AI. I don’t know Rust well and wanted to leverage GPUI. If that’s an issue, just ignore the project, no big deal.

PortaCap is an HDMI capture card viewer, originally made because I was traveling with my MacBook and wanted to play games on my PS5 without dragging a monitor along with me.

It is written in Rust, has a tiny fingerprint, works on PC, Mac, and iPad, and collects absolutely zero telemetry. It makes no external requests (except when explicitly asking for updates), it literally just displays the capture card. And it does that, in my opinion, very well.

On PC, it has the option to download and use NVIDIA’s frame generation for smoother frame rates (especially for games that say, cap out at 30 FPS).

It can also be tied into OBS quite easily for streaming without the overhead of many of those larger programs.

The capture card I used is a personal one, it was cheap and offered 2k@120 fps. You can find a non-affiliate link here: [amazon](https://www.amazon.com/dp/B0FHK2N1MM).

PortaCap should work just fine with any other USB3 capture card, but it was built with some specific support for this one.

The Mac and iOS apps are signed and notarized, the Windows one is not. So you will likely get a smart screen warning for it. That is simply because I didn’t want to pay for a signing certificate.

Below is a table of what each platform supports:

As of now, this is considered a feature complete program. If bugs arise I am happy to fix them - Enjoy!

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
