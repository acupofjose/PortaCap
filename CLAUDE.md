# CLAUDE.md — PortaCap

## Agent rule (mandatory)

- ALL Claude Code agents AND subagents MUST use the **caveman** skill for every reply.
  - Install once: `claude plugin marketplace add JuliusBrussee/caveman && claude plugin install caveman@caveman`
    (or `npx skills add JuliusBrussee/caveman`). Turn it on with `/caveman`.
  - When spawning a subagent, the task prompt MUST begin with:
    "Use the caveman skill for all replies."
  - Every agent definition in `.claude/agents/*.md` MUST say: "Always use the caveman skill."
- Caveman changes **agent chat style only**. It does NOT apply to code, identifiers, comments,
  doc comments, commit messages, PR descriptions, README/docs, or error strings shown to users.
  Those stay full, clear, human-readable English.

## Project facts

- Spec: `docs/SPEC.md`. Decisions and their reasons: `docs/DECISIONS.md`. What works and
  what is unverified: `docs/STATUS.md`. Read STATUS before starting work.
- Rust stable, edition 2024. macOS 14+ on Apple Silicon. UI = GPUI (version pinned in the root
  `Cargo.toml`, see D-001). Do not bump GPUI without a dedicated PR and a re-run of the M0
  checks in `docs/STATUS.md`. GPUI is vendored in `vendor/gpui` with one shader patch
  (D-012); a bump must re-apply `docs/patches/gpui-0.2.2-sharp-surface.patch`.
- Video path: AVFoundation → `CVPixelBuffer` (NV12 full range, `420f`) → `gpui::surface()`.
  No CPU copies of pixel data.
- Never write to capture-device firmware, EEPROM or EDID. Vendor HID access is read-only and
  only for allow-listed chips (`crates/signal-probe`).
- Run without hardware: `PORTACAP_FAKE=normal cargo run -p portacap-app`
  (`30in60`, `black`, `disappear` also work). `PORTACAP_SMOKE=5` logs stats and quits.

## Crate map

| Crate | Role | Dependencies |
|---|---|---|
| `capture-core` | devices, modes, negotiation, mailbox, cadence, signal report | none |
| `display-geometry` | fit / fill / stretch / integer / 1:1 placement | none |
| `audio-core` | MS2109 fix, drift control, resampler, gain, device matching | internal only |
| `fake-capture` | test pattern, frame timing, test tone | none |
| `signal-probe` | vendor HDMI info (allow-list; reader not implemented) | internal only |
| `capture-macos` | AVFoundation via objc2; all capture `unsafe` lives here | objc2 family |
| `audio-passthrough` | cpal streams on their own thread | cpal, rtrb |
| `portacap-app` | GPUI window, views, settings, shortcuts | gpui |

The first five build and test on any OS with no network. Keep them that way: logic that can be
pure goes there, with tests.

## Code conventions (human-readable code)

- Names: full words. `frame_duration`, not `fd`. Types `UpperCamelCase`, functions
  `snake_case`, constants `SCREAMING_SNAKE_CASE`. Booleans read as questions: `is_connected`,
  `has_signal`. Units in names: `latency_ms`, `sample_rate_hz`, `buffer_frames`.
- Small functions: aim for under 40 lines, one job each. At most about three levels of
  nesting; use early returns and `let ... else`.
- Modules: one concept per file; no `mod.rs`. Platform code only in `capture-macos`,
  `audio-passthrough` and the app's `frame_bridge.rs`.
- Docs: `///` on every public item saying what, why, and errors. A `//!` header on every module
  explaining its role.
- Comments explain WHY (hardware quirks, Apple API traps), not WHAT. Link the source.
- Errors: `thiserror` enums in library crates that already have dependencies; hand-written
  `Display` in the dependency-free crates; `anyhow` only in the binary. No `unwrap()` or
  `expect()` outside tests (clippy denies `unwrap_used`).
- `unsafe`: only in `capture-macos` and `portacap-app/src/frame_bridge.rs`. Every block has a
  `// SAFETY:` comment. Wrap Objective-C calls in small safe functions. Never let an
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
  without `--workspace` check the portable crates.
- CI: `.gitea/workflows/build.yml` (Linux job for portable crates, `macos-arm64` runner for the
  app and bundle).
