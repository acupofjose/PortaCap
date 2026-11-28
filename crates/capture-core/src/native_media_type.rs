//! Media Foundation's view of a capture device's formats, turned into [`VideoMode`]s.
//!
//! Windows lists a device's formats as *native media types*: one entry per resolution, pixel
//! format **and** frame rate. The app thinks in modes (a resolution and format with the frame
//! rates it offers), like AVFoundation. This module groups the native types into modes and
//! finds the native type again for the mode and rate negotiation picked. It is plain data so
//! it is tested here; `capture-windows` only reads the attributes from Media Foundation.

use crate::{FourCc, FrameDuration, FrameRateRange, ModeChoice, VideoMode, is_same_frame_rate};

/// One native media type of a device, as Media Foundation reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeMediaType {
    /// Position in the device's native type list (`GetNativeMediaType` index).
    pub index: u32,
    /// Pixel format, already mapped with [`FourCc::from_media_foundation_subtype`].
    pub pixel_format: FourCc,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Frame rate as `numerator / denominator` frames per second (`MF_MT_FRAME_RATE`).
    pub frame_rate_numerator: u32,
    /// See `frame_rate_numerator`.
    pub frame_rate_denominator: u32,
}

impl NativeMediaType {
    /// Reads `MF_MT_FRAME_SIZE` / `MF_MT_FRAME_RATE` style values, which pack two `u32`s into
    /// one `u64` (high half first). Returns `(high, low)`.
    pub fn unpack(packed: u64) -> (u32, u32) {
        ((packed >> 32) as u32, packed as u32)
    }

    /// Frames per second, or `None` for a zero numerator or denominator.
    pub fn fps(&self) -> Option<f64> {
        if self.frame_rate_numerator == 0 || self.frame_rate_denominator == 0 {
            return None;
        }
        Some(f64::from(self.frame_rate_numerator) / f64::from(self.frame_rate_denominator))
    }

    /// The rate as a fixed range (Media Foundation types have one rate each).
    fn frame_rate_range(&self) -> Option<FrameRateRange> {
        let fps = self.fps()?;
        let duration = FrameDuration {
            value: i64::from(self.frame_rate_denominator),
            timescale: i32::try_from(self.frame_rate_numerator).ok()?,
        };
        Some(FrameRateRange {
            min_fps: fps,
            max_fps: fps,
            min_frame_duration: duration,
            max_frame_duration: duration,
        })
    }

    /// `requested` as it is really streamed when the device uses this type: the same mode,
    /// with this type's size and format. Equal to `requested` when the device obeyed.
    pub fn as_active_mode(&self, requested: &VideoMode) -> VideoMode {
        VideoMode {
            width: self.width,
            height: self.height,
            pixel_format: self.pixel_format,
            ..requested.clone()
        }
    }

    fn has_same_picture(&self, mode: &VideoMode) -> bool {
        self.width == mode.width
            && self.height == mode.height
            && self.pixel_format == mode.pixel_format
    }
}

/// Groups native types into modes, in the order the device lists them. A mode's `index` is
/// its position in the returned list; its rates are sorted fastest first, without repeats.
/// Types with no usable frame rate or size are left out. So are formats Windows names by number
/// instead of a four-character code (RGB24 and its relatives), unless the device has nothing
/// else.
pub fn video_modes_from_native_types(types: &[NativeMediaType]) -> Vec<VideoMode> {
    let mut modes: Vec<VideoMode> = Vec::new();
    for native in types.iter().filter(|native| native.width > 0 && native.height > 0) {
        let Some(range) = native.frame_rate_range() else { continue };
        let position = modes.iter().position(|mode| native.has_same_picture(mode));
        let position = position.unwrap_or_else(|| {
            modes.push(VideoMode {
                index: modes.len(),
                width: native.width,
                height: native.height,
                pixel_format: native.pixel_format,
                frame_rate_ranges: Vec::new(),
            });
            modes.len() - 1
        });
        let mode = &mut modes[position];
        let is_new_rate = !mode
            .frame_rate_ranges
            .iter()
            .any(|known| is_same_frame_rate(known.max_fps, range.max_fps));
        if is_new_rate {
            mode.frame_rate_ranges.push(range);
        }
    }
    for mode in &mut modes {
        mode.frame_rate_ranges.sort_by(|a, b| b.max_fps.total_cmp(&a.max_fps));
    }
    leave_out_numbered_formats(&mut modes);
    modes
}

/// Removes the modes in formats without a four-character code and renumbers the rest. Asked for
/// RGB24, Media Foundation streamed NV12 from the MS2130 instead (2026-11-27), so such a mode
/// is no real choice. A device offering only such formats keeps them, or it could not be used.
fn leave_out_numbered_formats(modes: &mut Vec<VideoMode>) {
    if !modes.iter().any(|mode| mode.pixel_format.is_four_character_code()) {
        return;
    }
    modes.retain(|mode| mode.pixel_format.is_four_character_code());
    for (index, mode) in modes.iter_mut().enumerate() {
        mode.index = index;
    }
}

/// The native type that gives `choice`: same size and format, and the requested rate.
pub fn native_type_for_choice(types: &[NativeMediaType], choice: &ModeChoice) -> Option<u32> {
    let wanted_fps = choice.requested_fps();
    types
        .iter()
        .filter(|native| native.has_same_picture(&choice.mode))
        .find(|native| native.fps().is_some_and(|fps| is_same_frame_rate(fps, wanted_fps)))
        .map(|native| native.index)
}

impl FourCc {
    /// Maps a Media Foundation video subtype to the code the rest of PortaCap uses.
    ///
    /// Video subtype GUIDs carry a FourCC in their first field (`Data1`), stored little-endian
    /// (`MFVideoFormat_NV12` has `Data1` = `0x3231564E`, "NV12"). Known formats map to the
    /// AVFoundation-style codes already used for negotiation; others keep their own letters.
    pub fn from_media_foundation_subtype(data1: u32) -> Self {
        let code = FourCc(u32::from_be_bytes(data1.to_le_bytes()));
        match &code.0.to_be_bytes() {
            b"NV12" => Self::NV12_VIDEO_RANGE,
            b"YUY2" => Self::YUY2,
            b"UYVY" => Self::UYVY,
            b"MJPG" => Self::MJPEG,
            _ if data1 == MEDIA_FOUNDATION_RGB32 => Self::BGRA,
            _ => code,
        }
    }

    /// False for a code that is not four readable characters, such as the Direct3D format
    /// numbers Windows puts in some subtypes (`MFVideoFormat_RGB24` is 20).
    fn is_four_character_code(self) -> bool {
        self.0.to_be_bytes().iter().all(|byte| byte.is_ascii_graphic() || *byte == b' ')
    }
}

/// `MFVideoFormat_RGB32` is not a FourCC: its `Data1` is the Direct3D format number 22.
const MEDIA_FOUNDATION_RGB32: u32 = 22;

#[cfg(test)]
mod tests {
    use super::*;

    const NV12_DATA1: u32 = 0x3231_564E;
    const MJPG_DATA1: u32 = 0x4750_4A4D;

    fn native(index: u32, format: FourCc, size: (u32, u32), rate: (u32, u32)) -> NativeMediaType {
        NativeMediaType {
            index,
            pixel_format: format,
            width: size.0,
            height: size.1,
            frame_rate_numerator: rate.0,
            frame_rate_denominator: rate.1,
        }
    }

    #[test]
    fn subtypes_map_to_the_shared_codes() {
        assert_eq!(FourCc::from_media_foundation_subtype(NV12_DATA1), FourCc::NV12_VIDEO_RANGE);
        assert_eq!(FourCc::from_media_foundation_subtype(MJPG_DATA1), FourCc::MJPEG);
        assert_eq!(FourCc::from_media_foundation_subtype(0x3259_5559), FourCc::YUY2);
        assert_eq!(FourCc::from_media_foundation_subtype(22), FourCc::BGRA);
        assert_eq!(FourCc::from_media_foundation_subtype(0x3034_3248).as_text(), "H240");
    }

    #[test]
    fn packed_values_split_high_then_low() {
        assert_eq!(NativeMediaType::unpack((1920_u64 << 32) | 0x0438), (1920, 1080));
    }

    #[test]
    fn one_mode_per_picture_with_every_rate_fastest_first() {
        let types = [
            native(0, FourCc::MJPEG, (1920, 1080), (30, 1)),
            native(1, FourCc::MJPEG, (1920, 1080), (60, 1)),
            native(2, FourCc::YUY2, (1920, 1080), (5, 1)),
            native(3, FourCc::MJPEG, (1920, 1080), (60_000, 1001)),
            native(4, FourCc::MJPEG, (1920, 1080), (60, 1)),
            native(5, FourCc::MJPEG, (0, 0), (60, 1)),
            native(6, FourCc::MJPEG, (1280, 720), (0, 1)),
        ];
        let modes = video_modes_from_native_types(&types);
        assert_eq!(modes.len(), 2);
        assert_eq!((modes[0].index, modes[0].pixel_format), (0, FourCc::MJPEG));
        let rates: Vec<f64> = modes[0].frame_rate_ranges.iter().map(|r| r.max_fps).collect();
        assert_eq!(rates.len(), 3, "60, 59.94 and 30; the second 60 is a repeat");
        assert!((rates[0] - 60.0).abs() < 0.001 && (rates[2] - 30.0).abs() < 0.001);
        assert_eq!((modes[1].index, modes[1].pixel_format), (1, FourCc::YUY2));
    }

    #[test]
    fn numbered_formats_are_left_out_without_gaps_in_the_numbering() {
        let rgb24 = FourCc::from_media_foundation_subtype(20);
        let types = [
            native(0, rgb24, (1920, 1080), (60, 1)),
            native(1, FourCc::MJPEG, (1920, 1080), (60, 1)),
            native(2, rgb24, (640, 480), (60, 1)),
            native(3, FourCc::BGRA, (1280, 720), (60, 1)),
        ];
        let modes = video_modes_from_native_types(&types);
        let listed: Vec<(usize, FourCc)> =
            modes.iter().map(|mode| (mode.index, mode.pixel_format)).collect();
        assert_eq!(listed, [(0, FourCc::MJPEG), (1, FourCc::BGRA)]);
    }

    #[test]
    fn a_device_with_only_numbered_formats_keeps_them() {
        let rgb24 = FourCc::from_media_foundation_subtype(20);
        let types = [native(0, rgb24, (640, 480), (30, 1))];
        assert_eq!(video_modes_from_native_types(&types).len(), 1);
    }

    #[test]
    fn the_chosen_mode_and_rate_find_their_native_type() {
        let types = [
            native(0, FourCc::MJPEG, (1920, 1080), (30, 1)),
            native(1, FourCc::MJPEG, (1920, 1080), (60, 1)),
        ];
        let modes = video_modes_from_native_types(&types);
        let mode = modes[0].clone();
        let pick = |range_index: usize| ModeChoice {
            frame_rate: mode.frame_rate_ranges[range_index],
            mode: mode.clone(),
        };
        assert_eq!(native_type_for_choice(&types, &pick(0)), Some(1));
        assert_eq!(native_type_for_choice(&types, &pick(1)), Some(0));
    }

    #[test]
    fn a_substituted_format_shows_in_the_active_mode() {
        let raw = native(0, FourCc::NV12_VIDEO_RANGE, (1920, 1080), (120, 1));
        let requested = video_modes_from_native_types(&[raw])[0].clone();
        assert_eq!(raw.as_active_mode(&requested), requested);
        let compressed = native(1, FourCc::MJPEG, (1920, 1080), (240, 1));
        let active = compressed.as_active_mode(&requested);
        assert_eq!(active.pixel_format, FourCc::MJPEG);
        assert_eq!(active.index, requested.index);
    }

    #[test]
    fn durations_keep_the_exact_ratio() {
        let range = native(0, FourCc::MJPEG, (1, 1), (60_000, 1001)).frame_rate_range();
        let duration = range.map(|range| range.min_frame_duration);
        assert_eq!(duration, Some(FrameDuration { value: 1001, timescale: 60_000 }));
    }
}
