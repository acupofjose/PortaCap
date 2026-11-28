//! Video modes a capture device advertises over USB.

use std::fmt;

use crate::fourcc::FourCc;

/// Two frame rates closer than this are the same rate. Devices round the same rate in
/// slightly different ways; 59.94 and 60 stay apart.
const SAME_RATE_TOLERANCE_FPS: f64 = 0.05;

/// True if `first_fps` and `second_fps` name the same frame rate.
pub fn is_same_frame_rate(first_fps: f64, second_fps: f64) -> bool {
    (first_fps - second_fps).abs() < SAME_RATE_TOLERANCE_FPS
}

/// An exact frame duration as a rational number of seconds (`value / timescale`).
///
/// We keep the exact numbers AVFoundation gives us. Capture cards often say
/// "60 fps" as `1000000 / 60000240`, and AVFoundation throws an exception if we
/// hand back a rounded `1 / 60` that is outside the advertised range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameDuration {
    /// Numerator: number of `timescale` units per frame.
    pub value: i64,
    /// Denominator: units per second.
    pub timescale: i32,
}

impl FrameDuration {
    /// Duration in seconds. Returns `None` for a zero or negative timescale.
    pub fn as_seconds(self) -> Option<f64> {
        if self.timescale <= 0 || self.value <= 0 {
            return None;
        }
        Some(self.value as f64 / f64::from(self.timescale))
    }

    /// Frames per second this duration means, or `None` if it is invalid.
    pub fn frames_per_second(self) -> Option<f64> {
        self.as_seconds().map(|seconds| 1.0 / seconds)
    }
}

/// One frame-rate range from `AVCaptureDeviceFormat.videoSupportedFrameRateRanges`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameRateRange {
    /// Lowest frame rate in the range.
    pub min_fps: f64,
    /// Highest frame rate in the range.
    pub max_fps: f64,
    /// Exact shortest frame duration (matches `max_fps`).
    pub min_frame_duration: FrameDuration,
    /// Exact longest frame duration (matches `min_fps`).
    pub max_frame_duration: FrameDuration,
}

impl FrameRateRange {
    /// True if `fps` falls inside this range, with a small tolerance for the
    /// rounding that capture cards put into their descriptors.
    pub fn contains_fps(&self, fps: f64) -> bool {
        const TOLERANCE_FPS: f64 = 0.01;
        fps >= self.min_fps - TOLERANCE_FPS && fps <= self.max_fps + TOLERANCE_FPS
    }
}

/// One entry of `AVCaptureDevice.formats`: a resolution, pixel format and the
/// frame rates the device offers for it.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoMode {
    /// Position in the device's format list. The macOS backend uses it to find
    /// the matching `AVCaptureDeviceFormat` again.
    pub index: usize,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel format the device sends over USB.
    pub pixel_format: FourCc,
    /// Every frame-rate range advertised for this format.
    pub frame_rate_ranges: Vec<FrameRateRange>,
}

impl VideoMode {
    /// The highest frame rate any range of this mode reaches.
    pub fn max_fps(&self) -> f64 {
        self.frame_rate_ranges.iter().map(|range| range.max_fps).fold(0.0, f64::max)
    }

    /// Number of pixels per frame.
    pub fn pixel_count(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// True if the device sends this mode as JPEG.
    pub fn is_compressed(&self) -> bool {
        self.pixel_format.is_compressed()
    }

    /// True if the mode is at least 1920×1080.
    pub fn is_full_hd_or_larger(&self) -> bool {
        self.width >= 1920 && self.height >= 1080
    }
}

impl fmt::Display for VideoMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}×{} · {:.2} fps · {} ({})",
            self.width,
            self.height,
            self.max_fps(),
            self.pixel_format,
            self.pixel_format.description()
        )
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    //! Helpers to build modes quickly in tests.

    use super::*;

    /// A range with one fixed rate, built the way real devices report it.
    pub fn fixed_rate(fps: f64) -> FrameRateRange {
        // Real devices use a microsecond-style timescale; mimic that.
        let value = (1_000_000.0 / fps).round() as i64;
        let duration = FrameDuration { value, timescale: 1_000_000 };
        FrameRateRange {
            min_fps: fps,
            max_fps: fps,
            min_frame_duration: duration,
            max_frame_duration: duration,
        }
    }

    /// A mode with a single fixed frame rate.
    pub fn mode(index: usize, width: u32, height: u32, format: FourCc, fps: f64) -> VideoMode {
        VideoMode {
            index,
            width,
            height,
            pixel_format: format,
            frame_rate_ranges: vec![fixed_rate(fps)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    #[test]
    fn frame_duration_converts_to_fps() {
        let sixty = FrameDuration { value: 1_000_000, timescale: 60_000_240 };
        let fps = sixty.frames_per_second().expect("valid duration");
        assert!((fps - 60.0).abs() < 0.001);
    }

    #[test]
    fn invalid_duration_has_no_fps() {
        assert_eq!(FrameDuration { value: 1, timescale: 0 }.frames_per_second(), None);
        assert_eq!(FrameDuration { value: 0, timescale: 60 }.frames_per_second(), None);
    }

    #[test]
    fn range_tolerates_descriptor_rounding() {
        let range = fixed_rate(59.94);
        assert!(range.contains_fps(59.945));
        assert!(!range.contains_fps(60.5));
    }

    #[test]
    fn display_is_readable() {
        let text = mode(0, 1920, 1080, FourCc::YUY2, 60.0).to_string();
        assert_eq!(text, "1920×1080 · 60.00 fps · yuvs (YUV 4:2:2 (raw))");
    }
}
