# CLAUDE.md — PortaCap

## Project facts

- Spec: `docs/SPEC.md`. Decisions and their reasons: `docs/DECISIONS.md`. What works and
  what is unverified: `docs/STATUS.md`. Read STATUS before starting work.
- Rust stable (1.92+), edition 2024. macOS 15+ on Apple Silicon, Windows x64 (D-018;
  `docs/STATUS.md` says what has been tried there), and iPadOS 17+ (D-021, `docs/IPAD.md`). UI = GPUI (`gpui-pre`) plus
  the gpui-kit component library, versions pinned together in the root `Cargo.toml` (D-014).
  Do not bump them without a dedicated PR and a re-run of the M0 checks in `docs/STATUS.md`.
  Four GPUI crates are vendored with small patches (`vendor/README.md`): `gpui-pre-apple`
  (sharp video scaling, D-012), `gpui-pre` and `gpui-pre-windows` (the Windows video surface,
  D-018), and `gpui-pre-ios` (home indicator and hardware keys, D-021). A bump must re-apply
  the patches in `docs/patches/`.
- Video path on macOS: AVFoundation → `CVPixelBuffer` (NV12 full range, `420f`) →
  `gpui::surface()`, with no CPU copies of pixel data. On Windows: Media Foundation → one copy
  into `Nv12Image` → `gpui::surface()`, which uploads the planes to the graphics card. Never
  convert pixels on the CPU.
- NVIDIA frame generation (D-020) loads a runtime the user installs, or has the app download
  from NVIDIA after accepting NVIDIA's licence. Never add NVIDIA
  libraries or models to the repository or the app download, and keep speed or quality
  measurements of them out of the repository and anything public (their licence forbids
  publishing them).
- Never write to capture-device firmware, EEPROM or EDID. Vendor HID access is read-only and
  only for allow-listed chips (`crates/signal-probe`).
- Run without hardware: `PORTACAP_FAKE=normal cargo run -p portacap-app`
  (`30in60`, `black`, `disappear` also work). `PORTACAP_SMOKE=5` logs stats and quits.

## Release notes

**Rule: regenerate the release notes before every tag publish.** Do this even when
`docs/releases/v<version>.md` already exists, such as an earlier draft or a retry of a failed
release: write it again from the history as it is now, following `docs/releases/TEMPLATE.md`
(summary of changes, bug fixes, platform changes, since the previous tag). Show the new notes
to the user, and commit and tag only after they have read them. The tagged commit must change
the notes file, or the release stops. Steps: `docs/DEVELOPMENT.md`, "Releasing".

## Crate map

| Crate | Role | Dependencies |
|---|---|---|
| `capture-core` | devices, modes, negotiation, mailbox, cadence, signal report | none |
| `display-geometry` | fit / fill / stretch / integer / 1:1 placement | none |
| `audio-core` | MS2109 fix, drift control, resampler, gain, device matching | internal only |
| `fake-capture` | test pattern, frame timing, test tone | none |
| `signal-probe` | vendor HDMI input timing: allow-list, read command, decoding (D-007) | internal only |
| `capture-macos` | AVFoundation via objc2 on macOS and iPadOS, and the HID transport for `signal-probe` (macOS only); all Apple capture `unsafe` lives here | objc2 family, internal |
| `capture-windows` | Media Foundation via the `windows` crate, same names as `capture-macos`, and the HID transport for `signal-probe`; all its `unsafe` is in Windows-only modules | `windows`, internal |
| `nvidia-frame-generation` | in-between pictures from NVIDIA's runtime, loaded at run time, and its download (D-020); all its `unsafe` is in Windows-only modules | `windows`, `thiserror`, `sha2`, internal |
| `audio-passthrough` | cpal streams on their own thread | cpal, rtrb |
| `portacap-app` | GPUI window, views, settings, shortcuts | gpui, gpui-kit, gpui-ios (iPad) |

The first five build and test on any OS with no network. Keep them that way: logic that can be
pure goes there, with tests.

## Code conventions (human-readable code)

- Names: full words. `frame_duration`, not `fd`. Types `UpperCamelCase`, functions
  `snake_case`, constants `SCREAMING_SNAKE_CASE`. Booleans read as questions: `is_connected`,
  `has_signal`. Units in names: `latency_ms`, `sample_rate_hz`, `buffer_frames`.
- Small functions: aim for under 40 lines, one job each. At most about three levels of
  nesting; use early returns and `let ... else`.
- Modules: one concept per file; no `mod.rs`. Platform code only in `capture-macos`,
  `capture-windows`, `nvidia-frame-generation`, `audio-passthrough`, the app's
  `frame_bridge.rs` and `platform.rs`, and the frame-drawing functions in `video_view.rs`.
- Docs: `///` on every public item saying what, why, and errors. A `//!` header on every module
  explaining its role.
- Comments explain WHY (hardware quirks, Apple API traps), not WHAT. Link the source.
- Errors: `thiserror` enums in library crates that already have dependencies; hand-written
  `Display` in the dependency-free crates; `anyhow` only in the binary. No `unwrap()` or
  `expect()` outside tests (clippy denies `unwrap_used`).
- `unsafe`: only in `capture-macos`, `capture-windows` and `nvidia-frame-generation` (their
  Windows-only modules) and `portacap-app/src/frame_bridge.rs`. Every block has a `// SAFETY:` comment. Wrap
  Objective-C and Windows API calls in small safe functions. Never let an
  Objective-C exception cross into Rust: validate inputs before calling (e.g. frame durations
  are taken from the device's own ranges, never built by hand).
- Threads: capture and audio callbacks never block and never allocate. Use the mailbox, ring
  buffer and atomics. UI state lives in GPUI entities only. Blocking AVFoundation calls run on
  the background executor, never on the main thread.
- Logging via `tracing` with fields (`device`, `mode`). No `println!`.
- Tests next to code (`#[cfg(test)]`).

## Tooling

- `rustfmt.toml` sets edition 2024 and width 100. Run `cargo fmt --all`.
- Lints live in `[workspace.lints]` (clippy pedantic as warnings, `unwrap_used` denied).
  Allow a lint locally only with `reason = "..."`.
- Before finishing any task: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets
  -- -D warnings`, `cargo test --workspace` must pass on a Mac. On Linux, the same commands
  without `--workspace` check the portable crates. Check the Windows build from a Mac with
  `PATH=/opt/homebrew/opt/llvm/bin:$PATH cargo clippy --target x86_64-pc-windows-msvc
  --workspace --all-targets -- -D warnings` (needs `rustup target add x86_64-pc-windows-msvc`
  and Homebrew `llvm` for `llvm-rc`).
- iPad: `cargo clippy --target aarch64-apple-ios-sim -p capture-macos -p audio-passthrough
  -p portacap-app -- -D warnings`; run it with `packaging/ios/bundle-simulator.sh` (the
  simulator has no external cameras, so use the fake device). Without Xcode's Metal Toolchain
  add `--features portacap-app/runtime-shaders` (not for releases).
- CI: `.gitea/workflows/build.yml` (Linux job for portable crates, `macos-arm64` and
  `windows-x64` self-hosted runners for the app and its downloads). A `v*` tag publishes a
  release to the public GitHub repository (`docs/DEVELOPMENT.md`, "Releasing"; script and
  tests in `tools/release/`). GitHub has no workflows (D-022): do not add any.
