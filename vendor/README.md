# Vendored code

## `gpui-pre-apple/`

`gpui-pre-apple` 0.3.14 from crates.io (Apache License 2.0, see `gpui-pre-apple/LICENSE-APACHE`),
GPUI's Apple renderer by Zed Industries, at the version gpui-kit 0.11.0 pins.

**Modified:** `gpui-pre-apple/src/shaders.metal` samples video surfaces nearest-neighbour
when they are drawn at a whole-number scale, so PortaCap's integer scaling mode stays sharp.
That is the only change; the full diff is `docs/patches/gpui-pre-apple-0.3.14-sharp-surface.patch`
and the reasons are in `docs/DECISIONS.md` (D-012, D-014).

## `gpui-pre/` and `gpui-pre-windows/`

`gpui-pre` and `gpui-pre-windows` 0.3.14 from crates.io (Apache License 2.0, see
`LICENSE-APACHE` in each), GPUI's core and its Windows renderer, at the same version as above.
Examples, tests and docs of the crates are left out.

**Modified,** so that video surfaces work on Windows (D-018). Every change is behind
`cfg(target_os = "windows")` or in the Windows crate, so the macOS app is built from the same
code as before.

- `gpui-pre`: `elements/surface.rs` adds `Nv12Frame` and lets `surface()` take it;
  `window.rs` adds `paint_nv12_surface`; `scene.rs` carries the frame in `PaintSurface`.
- `gpui-pre-windows`: `directx_renderer/surface.rs` (new) uploads the two planes and draws
  them; `shaders.hlsl` adds the surface shader (BT.601, full or video range, sharp at
  whole-number scales like the Metal patch); `directx_renderer.rs` and `build.rs` register it.
- Both: a surface may mix an earlier picture of the same size into the current one, for the
  in-between pictures of D-020 (`Nv12Frame::mixed_with`).

The full diffs are `docs/patches/gpui-pre-0.3.14-nv12-surface.patch` and
`docs/patches/gpui-pre-windows-0.3.14-nv12-surface.patch`; apply each from the crate's folder
with `patch -p1`.
