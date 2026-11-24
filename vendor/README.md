# Vendored code

## `gpui-pre-apple/`

`gpui-pre-apple` 0.3.14 from crates.io (Apache License 2.0, see `gpui-pre-apple/LICENSE-APACHE`),
GPUI's Apple renderer by Zed Industries, at the version gpui-kit 0.11.0 pins.

**Modified:** `gpui-pre-apple/src/shaders.metal` samples video surfaces nearest-neighbour
when they are drawn at a whole-number scale, so PortaCap's integer scaling mode stays sharp.
That is the only change; the full diff is `docs/patches/gpui-pre-apple-0.3.14-sharp-surface.patch`
and the reasons are in `docs/DECISIONS.md` (D-012, D-014).
