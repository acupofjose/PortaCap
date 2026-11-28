//! The number that tells NVIDIA's image functions how to read and write NV12 samples.

use capture_core::ColourRange;

/// `NVCV_601`: the colour matrix the app's video surface draws with.
const MATRIX_BT601: u8 = 0x00;
/// `NVCV_VIDEO_RANGE`.
const RANGE_VIDEO: u8 = 0x00;
/// `NVCV_FULL_RANGE`.
const RANGE_FULL: u8 = 0x04;
/// `NVCV_CHROMA_COSITED`: chroma sits on the left luma sample, as in most video.
const CHROMA_COSITED: u8 = 0x00;

/// The `colorspace` byte of an `NvCVImage` holding NV12 samples of `range`.
///
/// The same value is used on the way to RGB and back, so a generated picture is shown with
/// the same colours as the captured ones around it.
#[cfg_attr(not(target_os = "windows"), allow(dead_code, reason = "used on Windows only"))]
pub(crate) fn nv12_colour_space(range: ColourRange) -> u8 {
    let range = match range {
        ColourRange::Full => RANGE_FULL,
        ColourRange::Video => RANGE_VIDEO,
    };
    MATRIX_BT601 | range | CHROMA_COSITED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_is_the_only_difference() {
        assert_eq!(nv12_colour_space(ColourRange::Video), 0);
        assert_eq!(nv12_colour_space(ColourRange::Full), 4);
    }
}
