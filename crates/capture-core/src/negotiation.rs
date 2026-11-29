//! Picks which video mode to ask the capture device for.
//!
//! This is a pure function over the advertised modes, so it is fully
//! unit-tested. The rules, in priority order:
//!
//! 1. A mode the user saved earlier wins, if the device still offers it.
//! 2. Smooth play beats everything else: a mode that reaches the "playable"
//!    frame rate (60 fps, or the display refresh if lower) beats one that
//!    does not. A raw 1080p at 10 fps over USB 2 is useless for games.
//! 3. When the HDMI input's resolution is known, a mode of exactly that size
//!    beats one that would make the device scale the picture.
//! 4. Raw (uncompressed) beats MJPEG, because MJPEG adds decode time and
//!    artifacts.
//! 5. Closer to the target resolution (the input's, else the preferred one),
//!    then faster, then larger, then the format GPUI can draw most cheaply.

use crate::fourcc::FourCc;
use crate::video_mode::{FrameRateRange, VideoMode, is_same_frame_rate};

/// Frame rate we treat as "good enough for games" when the display is faster.
const PLAYABLE_FPS: f64 = 59.0;

/// A mode the user picked before, stored in settings by value, not by index,
/// because format indexes can change between macOS versions and devices.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedMode {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Four-character pixel format, e.g. `"420v"`.
    pub pixel_format: String,
    /// Frame rate the user chose.
    pub fps: f64,
}

/// What the user and the display want from negotiation.
#[derive(Debug, Clone, PartialEq)]
pub struct NegotiationPreferences {
    /// Preferred width and height, if any. `None` means "largest playable".
    pub preferred_resolution: Option<(u32, u32)>,
    /// Width and height arriving at the device's HDMI input, when it can be read. Takes the
    /// place of `preferred_resolution`, and a mode of this size beats a raw one of another.
    pub input_resolution: Option<(u32, u32)>,
    /// Highest useful frame rate: the display's refresh rate.
    pub display_refresh_hz: f64,
    /// Whether MJPEG modes may be chosen at all.
    pub allow_compressed: bool,
    /// A mode chosen by hand in an earlier session.
    pub saved_mode: Option<SavedMode>,
}

impl Default for NegotiationPreferences {
    fn default() -> Self {
        Self {
            preferred_resolution: Some((1920, 1080)),
            input_resolution: None,
            display_refresh_hz: 60.0,
            allow_compressed: true,
            saved_mode: None,
        }
    }
}

/// The mode and frame-rate range we will ask the device for.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeChoice {
    /// The chosen mode.
    pub mode: VideoMode,
    /// The range whose exact `min_frame_duration` we will lock.
    pub frame_rate: FrameRateRange,
}

impl ModeChoice {
    /// Frame rate we will request.
    pub fn requested_fps(&self) -> f64 {
        self.frame_rate.max_fps
    }
}

/// Whether the device gave us what we asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum NegotiationOutcome {
    /// The active mode matches the request.
    Exact,
    /// The device picked something else. Shown in the UI.
    Substituted {
        /// What we asked for, for the message.
        requested: String,
        /// What the device is using.
        actual: String,
    },
}

/// Chooses the best mode for the given preferences, or `None` if the device
/// offers nothing usable.
pub fn choose_mode(
    modes: &[VideoMode],
    preferences: &NegotiationPreferences,
) -> Option<ModeChoice> {
    if let Some(saved) = &preferences.saved_mode
        && let Some(choice) = find_saved_mode(modes, saved)
    {
        return Some(choice);
    }

    let fps_ceiling = preferences.display_refresh_hz.max(1.0);
    let playable_fps = PLAYABLE_FPS.min(fps_ceiling - 1.0);

    modes
        .iter()
        .filter(|mode| preferences.allow_compressed || !mode.is_compressed())
        .filter_map(|mode| best_range_under(mode, fps_ceiling).map(|range| (mode, range)))
        .max_by(|(mode_a, range_a), (mode_b, range_b)| {
            let score_a = ModeScore::new(mode_a, range_a, preferences, playable_fps);
            let score_b = ModeScore::new(mode_b, range_b, preferences, playable_fps);
            score_a.cmp(&score_b)
        })
        .map(|(mode, range)| ModeChoice { mode: mode.clone(), frame_rate: range })
}

/// Compares what we asked for with what the device reports as active.
pub fn compare_requested_and_active(
    requested: &ModeChoice,
    active_mode: &VideoMode,
    active_fps: f64,
) -> NegotiationOutcome {
    const FPS_TOLERANCE: f64 = 0.1;
    let same_shape = requested.mode.width == active_mode.width
        && requested.mode.height == active_mode.height
        && requested.mode.pixel_format == active_mode.pixel_format;
    let same_rate = (requested.requested_fps() - active_fps).abs() <= FPS_TOLERANCE;
    if same_shape && same_rate {
        return NegotiationOutcome::Exact;
    }
    NegotiationOutcome::Substituted {
        requested: format!("{} @ {:.2} fps", requested.mode, requested.requested_fps()),
        actual: format!("{active_mode} @ {active_fps:.2} fps"),
    }
}

/// Guesses that the device sits on a USB 2 link.
///
/// UVC devices on USB 2 cannot fit raw 1080p60 (about 2 Gb/s) into 480 Mb/s,
/// so they offer 1080p60 only as MJPEG and raw 1080p at a low rate. If we see
/// that pattern we warn the user to use a USB 3 port and cable. IOKit can give
/// the real link speed; that is an open question in the spec.
pub fn looks_like_usb2_link(modes: &[VideoMode]) -> bool {
    let full_hd = |mode: &&VideoMode| mode.is_full_hd_or_larger();
    let fast_compressed = modes
        .iter()
        .filter(full_hd)
        .any(|mode| mode.is_compressed() && mode.max_fps() >= PLAYABLE_FPS);
    let fast_raw = modes
        .iter()
        .filter(full_hd)
        .any(|mode| !mode.is_compressed() && mode.max_fps() >= PLAYABLE_FPS);
    fast_compressed && !fast_raw
}

/// The hand-picked mode, if the device still offers it: first a range whose top rate is the
/// saved one, else any range covering it. A range is locked at its top rate, so taking the
/// first range that covers the saved rate could turn a saved 30 fps into 60. Only modes from
/// the device's own list can be returned, so a stale or edited settings file can never ask
/// AVFoundation for something unsupported.
pub(crate) fn find_saved_mode(modes: &[VideoMode], saved: &SavedMode) -> Option<ModeChoice> {
    find_saved_range(modes, saved, |range| is_same_frame_rate(range.max_fps, saved.fps))
        .or_else(|| find_saved_range(modes, saved, |range| range.contains_fps(saved.fps)))
}

/// The first mode of the saved size and format with a range that `is_wanted`.
fn find_saved_range(
    modes: &[VideoMode],
    saved: &SavedMode,
    is_wanted: impl Fn(&FrameRateRange) -> bool,
) -> Option<ModeChoice> {
    modes
        .iter()
        .filter(|mode| {
            mode.width == saved.width
                && mode.height == saved.height
                && mode.pixel_format.as_text() == saved.pixel_format
        })
        .find_map(|mode| {
            mode.frame_rate_ranges
                .iter()
                .find(|range| is_wanted(range))
                .map(|range| ModeChoice { mode: mode.clone(), frame_rate: *range })
        })
}

/// The fastest range of `mode` that does not exceed the display refresh.
/// If every range is faster than the display, use the slowest one: running
/// a 120 fps source on a 60 Hz panel still works, it just drops frames.
fn best_range_under(mode: &VideoMode, fps_ceiling: f64) -> Option<FrameRateRange> {
    let by_max_fps = |a: &&FrameRateRange, b: &&FrameRateRange| a.max_fps.total_cmp(&b.max_fps);
    let under_ceiling = mode
        .frame_rate_ranges
        .iter()
        .filter(|range| range.max_fps <= fps_ceiling + 0.5)
        .max_by(by_max_fps);
    under_ceiling.or_else(|| mode.frame_rate_ranges.iter().min_by(by_max_fps)).copied()
}

/// Ranking key for one candidate. Fields compare in declaration order.
#[allow(
    clippy::struct_excessive_bools,
    reason = "yes-or-no rules of one ranking, compared in order"
)]
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ModeScore {
    is_playable: bool,
    matches_input_resolution: bool,
    is_uncompressed: bool,
    matches_target_resolution: bool,
    /// Negative distance from the target pixel count, so closer is larger.
    closeness_to_target: i64,
    fps_millis: u64,
    pixel_count: u64,
    format_rank: u8,
}

impl ModeScore {
    fn new(
        mode: &VideoMode,
        range: &FrameRateRange,
        preferences: &NegotiationPreferences,
        playable_fps: f64,
    ) -> Self {
        let has_size = |(width, height)| mode.width == width && mode.height == height;
        let target = preferences.input_resolution.or(preferences.preferred_resolution);
        let closeness_to_target = target.map_or(0, |(width, height)| {
            let distance = mode.pixel_count().abs_diff(u64::from(width) * u64::from(height));
            -i64::try_from(distance).unwrap_or(i64::MAX)
        });
        Self {
            is_playable: range.max_fps >= playable_fps,
            matches_input_resolution: preferences.input_resolution.is_some_and(has_size),
            is_uncompressed: !mode.is_compressed(),
            matches_target_resolution: target.is_some_and(has_size),
            closeness_to_target,
            // Rounded to whole millihertz so the score can be `Ord`.
            fps_millis: (range.max_fps * 1000.0).round() as u64,
            pixel_count: mode.pixel_count(),
            format_rank: rank_for_gpui(mode.pixel_format),
        }
    }
}

/// How well GPUI can draw `format`; higher is better (see `FourCc::preference_rank`).
fn rank_for_gpui(format: FourCc) -> u8 {
    format.preference_rank()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_mode::test_support::mode;

    /// Modes an MS2109 reports on USB 2 (see spec §7.3).
    fn ms2109_modes() -> Vec<VideoMode> {
        vec![
            mode(0, 1920, 1080, FourCc::YUY2, 5.0),
            mode(1, 1280, 720, FourCc::YUY2, 10.0),
            mode(2, 1920, 1080, FourCc::MJPEG, 60.0),
            mode(3, 1280, 720, FourCc::MJPEG, 60.0),
        ]
    }

    /// Modes an MS2130 reports on USB 3.
    fn ms2130_modes() -> Vec<VideoMode> {
        vec![
            mode(0, 1920, 1080, FourCc::YUY2, 60.0),
            mode(1, 1280, 720, FourCc::YUY2, 60.0),
            mode(2, 2560, 1440, FourCc::MJPEG, 30.0),
            mode(3, 1920, 1080, FourCc::MJPEG, 60.0),
            mode(4, 3840, 2160, FourCc::MJPEG, 30.0),
        ]
    }

    #[test]
    fn usb3_device_gets_raw_1080p60() {
        let choice =
            choose_mode(&ms2130_modes(), &NegotiationPreferences::default()).expect("a mode");
        assert_eq!(choice.mode.index, 0);
        assert!((choice.requested_fps() - 60.0).abs() < 0.01);
    }

    #[test]
    fn usb2_device_prefers_smooth_mjpeg_over_slideshow_raw() {
        let choice =
            choose_mode(&ms2109_modes(), &NegotiationPreferences::default()).expect("a mode");
        assert_eq!(choice.mode.index, 2, "1080p60 MJPEG beats 1080p5 raw");
    }

    #[test]
    fn refusing_compression_falls_back_to_raw() {
        let preferences =
            NegotiationPreferences { allow_compressed: false, ..NegotiationPreferences::default() };
        let choice = choose_mode(&ms2109_modes(), &preferences).expect("a mode");
        assert!(!choice.mode.is_compressed());
    }

    #[test]
    fn saved_mode_wins_when_still_offered() {
        let preferences = NegotiationPreferences {
            saved_mode: Some(SavedMode {
                width: 1280,
                height: 720,
                pixel_format: "yuvs".into(),
                fps: 60.0,
            }),
            ..NegotiationPreferences::default()
        };
        let choice = choose_mode(&ms2130_modes(), &preferences).expect("a mode");
        assert_eq!(choice.mode.index, 1);
    }

    #[test]
    fn a_saved_rate_beats_a_faster_range_that_covers_it() {
        use crate::video_mode::test_support::fixed_rate;
        let mut wide = mode(0, 1920, 1080, FourCc::YUY2, 60.0);
        wide.frame_rate_ranges[0].min_fps = 1.0;
        wide.frame_rate_ranges.push(fixed_rate(30.0));
        let saved = |fps| NegotiationPreferences {
            saved_mode: Some(SavedMode {
                width: 1920,
                height: 1080,
                pixel_format: "yuvs".into(),
                fps,
            }),
            ..NegotiationPreferences::default()
        };
        let modes = [wide];
        let at_30 = choose_mode(&modes, &saved(30.0)).expect("a mode");
        assert!((at_30.requested_fps() - 30.0).abs() < 0.01);
        // No range stops at 45, so the range covering it is still used.
        let at_45 = choose_mode(&modes, &saved(45.0)).expect("a mode");
        assert!((at_45.requested_fps() - 60.0).abs() < 0.01);
    }

    #[test]
    fn stale_saved_mode_is_ignored() {
        let preferences = NegotiationPreferences {
            saved_mode: Some(SavedMode {
                width: 640,
                height: 480,
                pixel_format: "yuvs".into(),
                fps: 30.0,
            }),
            ..NegotiationPreferences::default()
        };
        let choice = choose_mode(&ms2130_modes(), &preferences).expect("a mode");
        assert_eq!(choice.mode.index, 0);
    }

    fn for_input(width: u32, height: u32) -> NegotiationPreferences {
        NegotiationPreferences {
            input_resolution: Some((width, height)),
            ..NegotiationPreferences::default()
        }
    }

    #[test]
    fn captures_at_the_input_resolution() {
        for (width, height, index) in [(1920, 1080, 0), (1280, 720, 1)] {
            let choice = choose_mode(&ms2130_modes(), &for_input(width, height)).expect("a mode");
            assert_eq!(choice.mode.index, index, "{width}×{height}");
        }
    }

    #[test]
    fn a_compressed_mode_of_the_input_size_beats_a_scaled_raw_one() {
        let mut modes = ms2130_modes();
        modes.push(mode(5, 2560, 1440, FourCc::MJPEG, 60.0));
        let choice = choose_mode(&modes, &for_input(2560, 1440)).expect("a mode");
        assert_eq!(choice.mode.index, 5);
    }

    #[test]
    fn an_input_size_only_offered_at_a_slow_rate_is_scaled_instead() {
        // 1440p and 4K stop at 30 fps here, and smooth play beats the matching size.
        let choice = choose_mode(&ms2130_modes(), &for_input(3840, 2160)).expect("a mode");
        assert!(choice.requested_fps() >= PLAYABLE_FPS);
    }

    #[test]
    fn an_unoffered_input_size_gets_the_closest_raw_mode() {
        let choice = choose_mode(&ms2130_modes(), &for_input(720, 480)).expect("a mode");
        assert_eq!(choice.mode.index, 1, "720p is closest to 480p");
    }

    #[test]
    fn refusing_compression_holds_for_the_input_size_too() {
        let preferences =
            NegotiationPreferences { allow_compressed: false, ..for_input(2560, 1440) };
        let choice = choose_mode(&ms2130_modes(), &preferences).expect("a mode");
        assert!(!choice.mode.is_compressed());
    }

    #[test]
    fn saved_mode_wins_over_the_input_resolution() {
        let preferences = NegotiationPreferences {
            saved_mode: Some(SavedMode {
                width: 1280,
                height: 720,
                pixel_format: "yuvs".into(),
                fps: 60.0,
            }),
            ..for_input(1920, 1080)
        };
        let choice = choose_mode(&ms2130_modes(), &preferences).expect("a mode");
        assert_eq!(choice.mode.index, 1);
    }

    #[test]
    fn picks_display_rate_from_a_wide_range() {
        let mut wide = mode(0, 1920, 1080, FourCc::YUY2, 120.0);
        wide.frame_rate_ranges.push(crate::video_mode::test_support::fixed_rate(60.0));
        let choice = choose_mode(&[wide], &NegotiationPreferences::default()).expect("a mode");
        assert!((choice.requested_fps() - 60.0).abs() < 0.01);
    }

    #[test]
    fn empty_list_gives_no_choice() {
        assert_eq!(choose_mode(&[], &NegotiationPreferences::default()), None);
    }

    #[test]
    fn detects_usb2_pattern() {
        assert!(looks_like_usb2_link(&ms2109_modes()));
        assert!(!looks_like_usb2_link(&ms2130_modes()));
    }

    #[test]
    fn reports_substitution() {
        let modes = ms2130_modes();
        let requested = choose_mode(&modes, &NegotiationPreferences::default()).expect("a mode");
        assert_eq!(
            compare_requested_and_active(&requested, &modes[0], 60.0),
            NegotiationOutcome::Exact
        );
        assert!(matches!(
            compare_requested_and_active(&requested, &modes[0], 30.0),
            NegotiationOutcome::Substituted { .. }
        ));
    }
}
