//! Whether a picture's samples use the full 0-255 range or the narrower "video" range, and
//! what follows from that: the pixel format code and how dark "black" is.

use crate::{BLANK_LUMA_MAX, FourCc};

/// `MFNominalRange_0_255`, a value of Media Foundation's `MF_MT_VIDEO_NOMINAL_RANGE`.
const MEDIA_FOUNDATION_FULL_RANGE: u32 = 1;
/// `MFNominalRange_16_235`.
const MEDIA_FOUNDATION_VIDEO_RANGE: u32 = 2;

/// [`BLANK_LUMA_MAX`] expressed in video range (16 + 24 × 219 / 255, rounded up), so a
/// picture counts as black at the same brightness in both ranges.
const VIDEO_RANGE_BLANK_LUMA_MAX: u8 = 37;

/// How the numbers of an NV12 picture map to brightness and colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColourRange {
    /// Black is 0 and white is 255. JPEG pictures, and the `420f` frames macOS delivers.
    #[default]
    Full,
    /// Black is 16 and white is 235 (chroma 16-240). Raw NV12 from UVC capture devices.
    Video,
}

impl ColourRange {
    /// The range of frames Media Foundation delivers for a device format of `source_format`,
    /// given the nominal range its output type reports. Without a usable report, JPEG
    /// pictures are full range (as JFIF defines) and raw ones video range (the UVC habit).
    pub fn from_media_foundation(nominal_range: Option<u32>, source_format: FourCc) -> Self {
        match nominal_range {
            Some(MEDIA_FOUNDATION_FULL_RANGE) => Self::Full,
            Some(MEDIA_FOUNDATION_VIDEO_RANGE) => Self::Video,
            _ if source_format.is_compressed() => Self::Full,
            _ => Self::Video,
        }
    }

    /// The NV12 pixel format code for this range.
    pub fn pixel_format(self) -> FourCc {
        match self {
            Self::Full => FourCc::NV12_FULL_RANGE,
            Self::Video => FourCc::NV12_VIDEO_RANGE,
        }
    }

    /// Brightest luma value that still counts as black in this range.
    pub fn blank_luma_max(self) -> u8 {
        match self {
            Self::Full => BLANK_LUMA_MAX,
            Self::Video => VIDEO_RANGE_BLANK_LUMA_MAX,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reported_range_wins() {
        let range = ColourRange::from_media_foundation;
        assert_eq!(range(Some(1), FourCc::NV12_VIDEO_RANGE), ColourRange::Full);
        assert_eq!(range(Some(2), FourCc::MJPEG), ColourRange::Video);
    }

    #[test]
    fn without_a_report_the_source_format_decides() {
        let range = ColourRange::from_media_foundation;
        assert_eq!(range(None, FourCc::MJPEG), ColourRange::Full);
        assert_eq!(range(Some(0), FourCc::NV12_VIDEO_RANGE), ColourRange::Video);
        assert_eq!(range(None, FourCc::YUY2), ColourRange::Video);
    }

    #[test]
    fn video_black_limit_is_the_full_limit_rescaled() {
        let rescaled = 16.0 + f64::from(BLANK_LUMA_MAX) * 219.0 / 255.0;
        assert_eq!(f64::from(ColourRange::Video.blank_luma_max()), rescaled.ceil());
    }
}
