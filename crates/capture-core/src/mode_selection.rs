//! Picking a video mode by hand as three separate choices: resolution, then refresh rate, then
//! codec (pixel format).
//!
//! The choices narrow from left to right. Every resolution the device offers can be picked;
//! the refresh rates are those of the picked resolution; the codecs are those of the picked
//! resolution and rate. Changing an earlier choice keeps the later ones where the device offers
//! the combination, and otherwise moves them to the nearest one it does offer. Every result is
//! a [`ModeChoice`] copied from the device's own list, so a frame rate or duration is never
//! made up here.

use std::fmt;

use crate::{FourCc, FrameRateRange, ModeChoice, VideoMode, is_same_frame_rate};

/// Width and height of a video mode in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolution {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl Resolution {
    /// The size of `mode`.
    pub fn of(mode: &VideoMode) -> Self {
        Self { width: mode.width, height: mode.height }
    }

    fn pixel_count(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

impl fmt::Display for Resolution {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}×{}", self.width, self.height)
    }
}

/// One new value for one of the three choices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ModeChange {
    /// Another picture size.
    Resolution(Resolution),
    /// Another refresh rate, in frames per second, as listed in [`ModeOptions::frame_rates`].
    FrameRate(f64),
    /// Another codec.
    PixelFormat(FourCc),
}

/// What can be picked, and what is picked, for each of the three choices.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeOptions {
    /// Every resolution the device offers, largest first.
    pub resolutions: Vec<Resolution>,
    /// Refresh rates offered at the picked resolution, fastest first.
    pub frame_rates: Vec<f64>,
    /// Codecs offered at the picked resolution and rate, the cheapest to show first.
    pub pixel_formats: Vec<FourCc>,
    /// Every codec the device offers at any size, the cheapest to show first.
    pub device_pixel_formats: Vec<FourCc>,
    /// The picked resolution; one of `resolutions`.
    pub resolution: Resolution,
    /// The picked rate; one of `frame_rates`.
    pub frame_rate: f64,
    /// The picked codec; one of `pixel_formats`.
    pub pixel_format: FourCc,
}

impl ModeOptions {
    /// The options to show while `current` is the mode in use, or `None` if `modes` does not
    /// hold its size and rate (a mode of another device).
    pub fn for_choice(modes: &[VideoMode], current: &ModeChoice) -> Option<Self> {
        let resolution = Resolution::of(&current.mode);
        let frame_rates = frame_rates(modes, resolution);
        let frame_rate = closest_rate(&frame_rates, current.requested_fps())?;
        let pixel_formats = pixel_formats(modes, resolution, frame_rate);
        let pixel_format = keep_or_best_format(&pixel_formats, current.mode.pixel_format)?;
        Some(Self {
            resolutions: resolutions(modes),
            frame_rates,
            pixel_formats,
            device_pixel_formats: device_pixel_formats(modes),
            resolution,
            frame_rate,
            pixel_format,
        })
    }

    /// The resolution after the picked one in [`Self::resolutions`], back to the first after
    /// the last. `None` if the picked one is not listed.
    pub fn next_resolution(&self) -> Option<Resolution> {
        let position = self.resolutions.iter().position(|&listed| listed == self.resolution)?;
        Some(self.resolutions[(position + 1) % self.resolutions.len()])
    }
}

/// The mode to use after `change` is made while `current` is in use. `None` if the device does
/// not offer the new value.
pub fn apply_mode_change(
    modes: &[VideoMode],
    current: &ModeChoice,
    change: ModeChange,
) -> Option<ModeChoice> {
    let mut resolution = Resolution::of(&current.mode);
    let mut wanted_fps = current.requested_fps();
    let mut wanted_format = current.mode.pixel_format;
    match change {
        ModeChange::Resolution(new_resolution) => resolution = new_resolution,
        ModeChange::FrameRate(fps) => {
            let is_offered = frame_rates(modes, resolution)
                .iter()
                .any(|&offered| is_same_frame_rate(offered, fps));
            if !is_offered {
                return None;
            }
            wanted_fps = fps;
        }
        ModeChange::PixelFormat(format) => {
            wanted_format = format;
            if !pixel_formats(modes, resolution, wanted_fps).contains(&format) {
                return None;
            }
        }
    }
    let frame_rate = closest_rate(&frame_rates(modes, resolution), wanted_fps)?;
    let formats = pixel_formats(modes, resolution, frame_rate);
    let format = keep_or_best_format(&formats, wanted_format)?;
    find_choice(modes, resolution, frame_rate, format)
}

/// "60 fps", or "59.94 fps" for a rate that is not a whole number.
pub fn frame_rate_label(fps: f64) -> String {
    let text = format!("{fps:.2}");
    let text = text.strip_suffix(".00").unwrap_or(&text);
    format!("{text} fps")
}

/// A mode as the three choices read it, with the rate it runs at rather than the fastest it
/// lists: "1920×1080 · 60 fps · NV12 (raw)".
pub fn mode_summary(mode: &VideoMode, fps: f64) -> String {
    let codec = pixel_format_labels(&[mode.pixel_format]).join("");
    format!("{} · {} · {codec}", Resolution::of(mode), frame_rate_label(fps))
}

/// A name for each of `formats`, in the same order. The four-character code is added where two
/// of them would otherwise read the same (macOS offers two kinds of NV12), and stands alone for
/// formats without a description.
pub fn pixel_format_labels(formats: &[FourCc]) -> Vec<String> {
    formats
        .iter()
        .map(|format| {
            let description = format.description();
            if description == "other" {
                return format.as_text();
            }
            let is_shared =
                formats.iter().filter(|other| other.description() == description).count() > 1;
            if is_shared { format!("{description} · {format}") } else { description.to_string() }
        })
        .collect()
}

/// Every resolution with at least one frame rate, largest first.
fn resolutions(modes: &[VideoMode]) -> Vec<Resolution> {
    let mut found: Vec<Resolution> = Vec::new();
    for mode in modes.iter().filter(|mode| !mode.frame_rate_ranges.is_empty()) {
        let resolution = Resolution::of(mode);
        if !found.contains(&resolution) {
            found.push(resolution);
        }
    }
    found.sort_by_key(|resolution| std::cmp::Reverse((resolution.pixel_count(), resolution.width)));
    found
}

/// The modes of one size, in the order the device lists them.
fn modes_of_size(modes: &[VideoMode], resolution: Resolution) -> impl Iterator<Item = &VideoMode> {
    modes.iter().filter(move |mode| Resolution::of(mode) == resolution)
}

/// The top rate of every range offered at `resolution`, fastest first, without repeats. The top
/// rate is what a capture is locked to (the range's shortest frame duration).
fn frame_rates(modes: &[VideoMode], resolution: Resolution) -> Vec<f64> {
    let mut rates: Vec<f64> = modes_of_size(modes, resolution)
        .flat_map(|mode| mode.frame_rate_ranges.iter().map(|range| range.max_fps))
        .collect();
    rates.sort_by(|a, b| b.total_cmp(a));
    rates.dedup_by(|later, kept| is_same_frame_rate(*later, *kept));
    rates
}

/// The codecs that reach `fps` at `resolution`, the cheapest to show first.
fn pixel_formats(modes: &[VideoMode], resolution: Resolution, fps: f64) -> Vec<FourCc> {
    best_formats_first(
        modes_of_size(modes, resolution).filter(|mode| range_at(mode, fps).is_some()),
    )
}

/// Every codec of a mode with at least one frame rate, the cheapest to show first.
fn device_pixel_formats(modes: &[VideoMode]) -> Vec<FourCc> {
    best_formats_first(modes.iter().filter(|mode| !mode.frame_rate_ranges.is_empty()))
}

/// The formats of `modes` without repeats, ordered by `FourCc::preference_rank`.
fn best_formats_first<'a>(modes: impl Iterator<Item = &'a VideoMode>) -> Vec<FourCc> {
    let mut formats: Vec<FourCc> = Vec::new();
    for mode in modes {
        if !formats.contains(&mode.pixel_format) {
            formats.push(mode.pixel_format);
        }
    }
    // A stable sort: formats of equal rank stay in the device's order.
    formats.sort_by_key(|format| std::cmp::Reverse(format.preference_rank()));
    formats
}

/// The range of `mode` whose top rate is `fps`, taking the nearest if two are that close.
fn range_at(mode: &VideoMode, fps: f64) -> Option<FrameRateRange> {
    mode.frame_rate_ranges
        .iter()
        .filter(|range| is_same_frame_rate(range.max_fps, fps))
        .min_by(|a, b| (a.max_fps - fps).abs().total_cmp(&(b.max_fps - fps).abs()))
        .copied()
}

/// The rate nearest to `wanted_fps`; the faster one when two are equally near.
fn closest_rate(rates: &[f64], wanted_fps: f64) -> Option<f64> {
    // `rates` runs fastest first and `min_by` keeps the first of equal candidates.
    rates.iter().copied().min_by(|a, b| (a - wanted_fps).abs().total_cmp(&(b - wanted_fps).abs()))
}

/// `wanted` if it is offered, else the first (best) of `formats`.
fn keep_or_best_format(formats: &[FourCc], wanted: FourCc) -> Option<FourCc> {
    if formats.contains(&wanted) { Some(wanted) } else { formats.first().copied() }
}

/// The first listed mode with exactly this size and format that reaches `fps`.
fn find_choice(
    modes: &[VideoMode],
    resolution: Resolution,
    fps: f64,
    format: FourCc,
) -> Option<ModeChoice> {
    modes_of_size(modes, resolution).filter(|mode| mode.pixel_format == format).find_map(|mode| {
        range_at(mode, fps).map(|frame_rate| ModeChoice { mode: mode.clone(), frame_rate })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_mode::test_support::{fixed_rate, mode};

    const FULL_HD: Resolution = Resolution { width: 1920, height: 1080 };
    const QUAD_HD: Resolution = Resolution { width: 2560, height: 1440 };
    const HD: Resolution = Resolution { width: 1280, height: 720 };

    #[test]
    fn the_next_resolution_steps_down_and_wraps_around() {
        let modes = vec![
            mode(0, 1920, 1080, FourCc::YUY2, 60.0),
            mode(1, 1280, 720, FourCc::YUY2, 60.0),
            mode(2, 2560, 1440, FourCc::MJPEG, 30.0),
        ];
        let options_at = |index: usize| {
            let current = ModeChoice {
                mode: modes[index].clone(),
                frame_rate: modes[index].frame_rate_ranges[0],
            };
            ModeOptions::for_choice(&modes, &current).expect("options")
        };
        assert_eq!(options_at(2).next_resolution(), Some(FULL_HD));
        assert_eq!(options_at(0).next_resolution(), Some(HD));
        assert_eq!(options_at(1).next_resolution(), Some(QUAD_HD));
    }

    /// A mode offering each of `rates` as a fixed rate.
    fn with_rates(index: usize, size: Resolution, format: FourCc, rates: &[f64]) -> VideoMode {
        let mut mode = mode(index, size.width, size.height, format, rates[0]);
        mode.frame_rate_ranges = rates.iter().map(|&fps| fixed_rate(fps)).collect();
        mode
    }

    /// Shaped like a USB 3 stick on Windows: one mode per size and format, several rates.
    fn stick_modes() -> Vec<VideoMode> {
        vec![
            with_rates(0, HD, FourCc::NV12_VIDEO_RANGE, &[60.0, 30.0]),
            with_rates(1, FULL_HD, FourCc::MJPEG, &[120.0, 60.0, 59.94, 30.0]),
            with_rates(2, FULL_HD, FourCc::NV12_VIDEO_RANGE, &[60.0, 30.0]),
            with_rates(3, FULL_HD, FourCc::YUY2, &[60.0, 5.0]),
            with_rates(4, QUAD_HD, FourCc::MJPEG, &[50.0]),
        ]
    }

    fn choice(modes: &[VideoMode], index: usize, fps: f64) -> ModeChoice {
        find_choice(modes, Resolution::of(&modes[index]), fps, modes[index].pixel_format)
            .expect("the device offers it")
    }

    /// Size, rate and format of a choice, for short assertions.
    fn summary(choice: &ModeChoice) -> (Resolution, f64, FourCc) {
        (Resolution::of(&choice.mode), choice.requested_fps(), choice.mode.pixel_format)
    }

    fn changed(index: usize, fps: f64, change: ModeChange) -> (Resolution, f64, FourCc) {
        let modes = stick_modes();
        let result = apply_mode_change(&modes, &choice(&modes, index, fps), change);
        summary(&result.expect("a valid combination"))
    }

    #[test]
    fn lists_each_resolution_once_largest_first() {
        let modes = stick_modes();
        let options = ModeOptions::for_choice(&modes, &choice(&modes, 2, 60.0)).expect("options");
        assert_eq!(options.resolutions, [QUAD_HD, FULL_HD, HD]);
    }

    #[test]
    fn rates_come_from_every_format_of_the_resolution_without_repeats() {
        let modes = stick_modes();
        let options = ModeOptions::for_choice(&modes, &choice(&modes, 2, 60.0)).expect("options");
        assert_eq!(options.frame_rates, [120.0, 60.0, 59.94, 30.0, 5.0]);
        assert!((options.frame_rate - 60.0).abs() < f64::EPSILON);
    }

    #[test]
    fn codecs_are_only_those_of_the_resolution_and_rate_best_first() {
        let modes = stick_modes();
        let at_60 = ModeOptions::for_choice(&modes, &choice(&modes, 1, 60.0)).expect("options");
        assert_eq!(at_60.pixel_formats, [FourCc::NV12_VIDEO_RANGE, FourCc::YUY2, FourCc::MJPEG]);
        assert_eq!(at_60.pixel_format, FourCc::MJPEG, "the one in use stays picked");
        let at_120 = ModeOptions::for_choice(&modes, &choice(&modes, 1, 120.0)).expect("options");
        assert_eq!(at_120.pixel_formats, [FourCc::MJPEG]);
        assert_eq!(
            at_120.device_pixel_formats, at_60.pixel_formats,
            "the device's codecs do not narrow with the choice"
        );
    }

    #[test]
    fn a_new_resolution_keeps_rate_and_codec_where_offered() {
        let change = ModeChange::Resolution(HD);
        assert_eq!(changed(2, 30.0, change), (HD, 30.0, FourCc::NV12_VIDEO_RANGE));
    }

    #[test]
    fn a_new_resolution_moves_to_the_nearest_rate_and_an_offered_codec() {
        let to_quad_hd = ModeChange::Resolution(QUAD_HD);
        assert_eq!(changed(2, 60.0, to_quad_hd), (QUAD_HD, 50.0, FourCc::MJPEG));
        // 120 fps exists only as MJPEG at 1080p; 720p stops at 60 and has no MJPEG.
        let to_hd = ModeChange::Resolution(HD);
        assert_eq!(changed(1, 120.0, to_hd), (HD, 60.0, FourCc::NV12_VIDEO_RANGE));
    }

    #[test]
    fn a_new_rate_keeps_the_codec_or_takes_the_best_one_offered() {
        let keep = ModeChange::FrameRate(30.0);
        assert_eq!(changed(2, 60.0, keep), (FULL_HD, 30.0, FourCc::NV12_VIDEO_RANGE));
        let only_raw_yuy2 = ModeChange::FrameRate(5.0);
        assert_eq!(changed(2, 60.0, only_raw_yuy2), (FULL_HD, 5.0, FourCc::YUY2));
        let only_compressed = ModeChange::FrameRate(120.0);
        assert_eq!(changed(2, 60.0, only_compressed), (FULL_HD, 120.0, FourCc::MJPEG));
    }

    #[test]
    fn close_rates_stay_apart() {
        let ntsc = ModeChange::FrameRate(59.94);
        assert_eq!(changed(2, 60.0, ntsc), (FULL_HD, 59.94, FourCc::MJPEG));
    }

    #[test]
    fn a_new_codec_changes_nothing_else() {
        let change = ModeChange::PixelFormat(FourCc::YUY2);
        assert_eq!(changed(2, 60.0, change), (FULL_HD, 60.0, FourCc::YUY2));
    }

    #[test]
    fn values_the_device_does_not_offer_are_refused() {
        let modes = stick_modes();
        let current = choice(&modes, 2, 60.0);
        for change in [
            ModeChange::Resolution(Resolution { width: 640, height: 480 }),
            ModeChange::FrameRate(144.0),
            ModeChange::PixelFormat(FourCc::UYVY),
        ] {
            assert_eq!(apply_mode_change(&modes, &current, change), None, "{change:?}");
        }
    }

    #[test]
    fn every_listed_value_leads_to_a_mode_and_range_of_the_device() {
        let modes = stick_modes();
        for start in &modes {
            for range in &start.frame_rate_ranges {
                let current = ModeChoice { mode: start.clone(), frame_rate: *range };
                let options = ModeOptions::for_choice(&modes, &current).expect("options");
                let resolutions = options.resolutions.iter().map(|&r| ModeChange::Resolution(r));
                let rates = options.frame_rates.iter().map(|&fps| ModeChange::FrameRate(fps));
                let formats = options.pixel_formats.iter().map(|&f| ModeChange::PixelFormat(f));
                for change in resolutions.chain(rates).chain(formats) {
                    let next = apply_mode_change(&modes, &current, change).expect("a mode");
                    assert!(modes.contains(&next.mode), "{change:?}");
                    assert!(next.mode.frame_rate_ranges.contains(&next.frame_rate), "{change:?}");
                }
            }
        }
    }

    /// AVFoundation gives continuous ranges and may list one size and format more than once.
    #[test]
    fn continuous_and_repeated_formats_give_the_devices_own_range() {
        let wide = FrameRateRange { min_fps: 1.0, ..fixed_rate(60.0) };
        let mut first = mode(0, 1920, 1080, FourCc::NV12_FULL_RANGE, 60.0);
        first.frame_rate_ranges = vec![wide, fixed_rate(30.0)];
        let second = mode(1, 1920, 1080, FourCc::NV12_FULL_RANGE, 120.0);
        let modes = vec![first, second];
        let current = ModeChoice { mode: modes[0].clone(), frame_rate: wide };
        let options = ModeOptions::for_choice(&modes, &current).expect("options");
        assert_eq!(options.frame_rates, [120.0, 60.0, 30.0]);

        let at_30 = apply_mode_change(&modes, &current, ModeChange::FrameRate(30.0));
        assert_eq!(at_30.map(|choice| choice.frame_rate), Some(fixed_rate(30.0)));
        let at_120 = apply_mode_change(&modes, &current, ModeChange::FrameRate(120.0));
        assert_eq!(at_120.map(|choice| choice.mode.index), Some(1));
    }

    #[test]
    fn rates_the_device_rounds_differently_are_listed_once() {
        let modes = [
            mode(0, 1920, 1080, FourCc::NV12_VIDEO_RANGE, 60.000_24),
            mode(1, 1920, 1080, FourCc::MJPEG, 60.0),
        ];
        let current = choice(&modes, 1, 60.0);
        let options = ModeOptions::for_choice(&modes, &current).expect("options");
        assert_eq!(options.frame_rates.len(), 1);
        assert_eq!(options.pixel_formats, [FourCc::NV12_VIDEO_RANGE, FourCc::MJPEG]);
    }

    #[test]
    fn no_options_for_a_mode_of_another_device() {
        let other = choice(&stick_modes(), 4, 50.0);
        assert_eq!(ModeOptions::for_choice(&[], &other), None);
    }

    #[test]
    fn rate_labels_drop_only_an_empty_fraction() {
        assert_eq!(frame_rate_label(60.000_24), "60 fps");
        assert_eq!(frame_rate_label(59.94), "59.94 fps");
        assert_eq!(frame_rate_label(7.5), "7.50 fps");
    }

    #[test]
    fn a_summary_names_the_rate_in_use() {
        let modes = stick_modes();
        assert_eq!(mode_summary(&modes[1], 59.94), "1920×1080 · 59.94 fps · MJPEG (compressed)");
    }

    #[test]
    fn codec_labels_name_the_code_only_when_needed() {
        let plain = pixel_format_labels(&[FourCc::NV12_VIDEO_RANGE, FourCc::MJPEG]);
        assert_eq!(plain, ["NV12 (raw)", "MJPEG (compressed)"]);
        let formats =
            [FourCc::NV12_FULL_RANGE, FourCc::NV12_VIDEO_RANGE, FourCc::from_bytes(*b"H264")];
        assert_eq!(
            pixel_format_labels(&formats),
            ["NV12 (raw) · 420f", "NV12 (raw) · 420v", "H264"]
        );
    }
}
