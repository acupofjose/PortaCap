# Vendored code

## `gpui/`

GPUI 0.2.2 from crates.io (Apache License 2.0, see `gpui/LICENSE-APACHE`), by Zed Industries.

**Modified:** `gpui/src/platform/mac/shaders.metal` samples video surfaces nearest-neighbour
when they are drawn at a whole-number scale, so PortaCap's integer scaling mode stays sharp.
That is the only change; the full diff is `docs/patches/gpui-0.2.2-sharp-surface.patch` and
the reasons are in `docs/DECISIONS.md` (D-012).
