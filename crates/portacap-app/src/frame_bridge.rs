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

/// Wraps `newer` for `gpui::surface` with `earlier` mixed in half and half: the in-between
/// picture of frame generation (D-020). Pictures of different sizes give `newer` alone. Both
/// are shared, not copied, and the graphics card does the mixing.
#[cfg(target_os = "windows")]
pub fn to_mixed_gpui_surface(earlier: &Nv12Image, newer: &Nv12Image) -> Option<gpui::Nv12Frame> {
    let newer = to_gpui_surface(newer)?;
    let Some(earlier) = to_gpui_surface(earlier) else { return Some(newer) };
    Some(newer.mixed_with(&earlier, 0.5))
}

/// The Apple video surface (macOS and iPadOS) cannot mix pictures, so this is `newer` alone.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn to_mixed_gpui_surface(
    _earlier: &PixelBuffer,
    newer: &PixelBuffer,
) -> Option<CFRetained<CVPixelBuffer>> {
    to_gpui_surface(newer)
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

    #[test]
    fn a_mixed_surface_carries_both_pictures() {
        let picture = |first_byte: u8, width: usize| {
            let bytes = vec![first_byte; Nv12Image::byte_length(width, 2)];
            Nv12Image::new(width, 2, bytes.into()).expect("valid picture")
        };
        let (earlier, newer) = (picture(10, 4), picture(20, 4));
        let surface = to_mixed_gpui_surface(&earlier, &newer).expect("fits a texture");
        assert!(std::ptr::eq(surface.luma().as_ptr(), newer.luma().as_ptr()));
        assert!((surface.earlier_share() - 0.5).abs() < f32::EPSILON);
        let mixed_in = surface.earlier().expect("the earlier picture");
        assert!(std::ptr::eq(mixed_in.luma().as_ptr(), earlier.luma().as_ptr()));
        assert_ne!(surface, to_gpui_surface(&newer).expect("fits a texture"));

        let other_size = to_mixed_gpui_surface(&picture(10, 8), &newer).expect("fits a texture");
        assert!(other_size.earlier().is_none());
    }
}
