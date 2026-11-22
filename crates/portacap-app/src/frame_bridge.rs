//! Hands a captured `CVPixelBuffer` to GPUI without copying it.
//!
//! GPUI 0.2.2's `surface()` takes the `core-video` crate's `CVPixelBuffer`.
//! Our capture crate uses its own small handle. Both are just a retained
//! `CVPixelBufferRef`, so the bridge retains the same pointer once more.

use capture_macos::PixelBuffer;
use core_foundation::base::TCFType;
use core_video::pixel_buffer::{CVPixelBuffer, CVPixelBufferRef};

/// Wraps `buffer` for `gpui::surface`. The result holds its own reference,
/// so GPUI can keep drawing it after our handle is gone.
pub fn to_gpui_pixel_buffer(buffer: &PixelBuffer) -> CVPixelBuffer {
    let raw: CVPixelBufferRef = buffer.as_raw().cast();
    // SAFETY: `raw` is a live CVPixelBuffer kept alive by `buffer` for the
    // duration of this call. "Get rule" means core-video retains it itself,
    // and releases that reference when the returned value is dropped.
    unsafe { CVPixelBuffer::wrap_under_get_rule(raw) }
}
