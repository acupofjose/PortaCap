//! Four-character pixel format codes, as used by CoreVideo and AVFoundation.

use std::fmt;

/// A CoreVideo / CoreMedia pixel format code such as `420v` or `dmb1`.
///
/// Stored as the big-endian `u32` Apple uses (`'420v'` in C).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FourCc(pub u32);

impl FourCc {
    /// NV12, video range (16–235). What most UVC devices deliver after conversion.
    pub const NV12_VIDEO_RANGE: Self = Self::from_bytes(*b"420v");
    /// NV12, full range (0–255). The only format older GPUI `surface()` accepts.
    pub const NV12_FULL_RANGE: Self = Self::from_bytes(*b"420f");
    /// Packed 4:2:2, Y0 Cb Y1 Cr order (YUY2). Common raw UVC format.
    pub const YUY2: Self = Self::from_bytes(*b"yuvs");
    /// Packed 4:2:2, Cb Y0 Cr Y1 order (UYVY).
    pub const UYVY: Self = Self::from_bytes(*b"2vuy");
    /// Motion JPEG as AVFoundation reports it.
    pub const MJPEG: Self = Self::from_bytes(*b"dmb1");
    /// Motion JPEG as some devices report it.
    pub const JPEG: Self = Self::from_bytes(*b"jpeg");
    /// 32-bit BGRA. Used only by the debug fallback path.
    pub const BGRA: Self = Self::from_bytes(*b"BGRA");

    /// Builds a code from its four ASCII characters.
    pub const fn from_bytes(bytes: [u8; 4]) -> Self {
        Self(u32::from_be_bytes(bytes))
    }

    /// The four characters, for display. Non-printable bytes become `?`.
    pub fn as_text(self) -> String {
        self.0
            .to_be_bytes()
            .iter()
            .map(|&byte| if byte.is_ascii_graphic() || byte == b' ' { byte as char } else { '?' })
            .collect()
    }

    /// True for formats that need decoding (JPEG family).
    /// Compressed modes add decode time and artifacts, so we prefer raw ones.
    pub fn is_compressed(self) -> bool {
        self == Self::MJPEG || self == Self::JPEG
    }

    /// True for the two NV12 variants GPUI can draw without conversion.
    pub fn is_nv12(self) -> bool {
        self == Self::NV12_VIDEO_RANGE || self == Self::NV12_FULL_RANGE
    }

    /// How much we like this format when everything else is equal.
    /// Higher is better: NV12 needs no conversion, packed 4:2:2 needs a cheap
    /// one, JPEG needs a decoder.
    pub fn preference_rank(self) -> u8 {
        const UNKNOWN_RAW_RANK: u8 = 1;
        const COMPRESSED_RANK: u8 = 0;
        match self {
            Self::NV12_FULL_RANGE => 4,
            Self::NV12_VIDEO_RANGE => 3,
            Self::YUY2 | Self::UYVY => 2,
            other if other.is_compressed() => COMPRESSED_RANK,
            _ => UNKNOWN_RAW_RANK,
        }
    }

    /// A short human description, for the format table.
    pub fn description(self) -> &'static str {
        if self.is_nv12() {
            "NV12 (raw)"
        } else if self == Self::YUY2 || self == Self::UYVY {
            "YUV 4:2:2 (raw)"
        } else if self.is_compressed() {
            "MJPEG (compressed)"
        } else if self == Self::BGRA {
            "BGRA (raw)"
        } else {
            "other"
        }
    }
}

impl fmt::Display for FourCc {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.as_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_ascii_codes() {
        assert_eq!(FourCc::NV12_VIDEO_RANGE.as_text(), "420v");
        assert_eq!(FourCc::MJPEG.to_string(), "dmb1");
        // 0x34323076 is what CoreVideo returns for '420v'.
        assert_eq!(FourCc::NV12_VIDEO_RANGE.0, 0x3432_3076);
    }

    #[test]
    fn classifies_compressed_formats() {
        assert!(FourCc::MJPEG.is_compressed());
        assert!(FourCc::JPEG.is_compressed());
        assert!(!FourCc::YUY2.is_compressed());
    }

    #[test]
    fn ranks_nv12_above_packed_above_jpeg() {
        assert!(FourCc::NV12_FULL_RANGE.preference_rank() > FourCc::YUY2.preference_rank());
        assert!(FourCc::YUY2.preference_rank() > FourCc::MJPEG.preference_rank());
    }

    #[test]
    fn replaces_unprintable_bytes() {
        assert_eq!(FourCc(0x0000_0020).as_text(), "??? ");
    }
}
