//! Hands a captured `CVPixelBuffer` to GPUI without copying it.
//!
//! GPUI's `surface()` takes `CFRetained<objc2_core_video::CVPixelBuffer>`.
//! Our capture crate uses its own small handle. Both are just a retained
//! `CVPixelBufferRef`, so the bridge retains the same pointer once more.

use std::ptr::NonNull;

use capture_macos::PixelBuffer;
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

/// Wraps `buffer` for `gpui::surface`. The result holds its own reference,
/// so GPUI can keep drawing it after our handle is gone.
pub fn to_gpui_pixel_buffer(buffer: &PixelBuffer) -> Option<CFRetained<CVPixelBuffer>> {
    let raw = NonNull::new(buffer.as_raw().cast::<CVPixelBuffer>())?;
    // SAFETY: `raw` is a live CVPixelBuffer kept alive by `buffer` for the
    // duration of this call. `retain` adds our own reference, which is
    // released when the returned value is dropped.
    Some(unsafe { CFRetained::retain(raw) })
}
