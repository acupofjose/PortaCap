//! Hands a captured frame to GPUI's video surface without copying its pixels.
//!
//! On macOS and iPadOS GPUI's `surface()` takes `CFRetained<objc2_core_video::CVPixelBuffer>`. Our
//! capture crate uses its own small handle. Both are just a retained `CVPixelBufferRef`, so
//! the bridge retains the same pointer once more.
//!
//! On Windows the frame is an NV12 picture in memory. PortaCap's patch to GPUI adds a surface
//! for it (D-018), which shares the picture's buffer.

#[cfg(any(target_os = "macos", target_os = "ios"))]
use std::ptr::NonNull;

#[cfg(target_os = "windows")]
use capture_core::{ColourRange, Nv12Image};
#[cfg(any(target_os = "macos", target_os = "ios"))]
use capture_macos::PixelBuffer;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_foundation::CFRetained;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_video::CVPixelBuffer;

/// Wraps `buffer` for `gpui::surface`. The result holds its own reference,
/// so GPUI can keep drawing it after our handle is gone.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn to_gpui_surface(buffer: &PixelBuffer) -> Option<CFRetained<CVPixelBuffer>> {
    let raw = NonNull::new(buffer.as_raw().cast::<CVPixelBuffer>())?;
    // SAFETY: `raw` is a live CVPixelBuffer kept alive by `buffer` for the
    // duration of this call. `retain` adds our own reference, which is
    // released when the returned value is dropped.
    Some(unsafe { CFRetained::retain(raw) })
}

/// Wraps `picture` for `gpui::surface`. The result shares the picture's memory. Returns
/// `None` for a size no graphics card texture can have.
#[cfg(target_os = "windows")]
pub fn to_gpui_surface(picture: &Nv12Image) -> Option<gpui::Nv12Frame> {
    let width = u32::try_from(picture.width()).ok()?;
    let height = u32::try_from(picture.height()).ok()?;
    let is_full_range = picture.colour_range() == ColourRange::Full;
    gpui::Nv12Frame::new(width, height, picture.shared_bytes(), is_full_range)
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn the_surface_keeps_size_range_and_planes() {
        let picture = Nv12Image::new(4, 2, (0..12).collect::<Vec<u8>>().into())
            .expect("valid 4x2 picture")
            .with_colour_range(ColourRange::Video);
        let surface = to_gpui_surface(&picture).expect("fits a texture");
        assert_eq!((surface.width(), surface.height()), (4, 2));
        assert!(!surface.is_full_range());
        assert!(std::ptr::eq(surface.luma().as_ptr(), picture.luma().as_ptr()));
        assert_eq!(surface.chroma(), picture.chroma());
    }
}
