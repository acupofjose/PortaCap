//! What we can tell the user about the HDMI signal coming from the console.
//!
//! macOS and UVC do not report the HDMI input mode, EDID or HDCP state. We
//! combine what we *can* know (the active USB mode and measured timing) with
//! optional vendor probes, and we label every answer with how sure we are.

use std::time::{Duration, Instant};

use crate::cadence::CadenceSnapshot;
use crate::video_mode::VideoMode;

/// No frame for this long counts as "no frames".
const NO_FRAMES_AFTER_MS: f64 = 1000.0;
/// Frames needed before we judge brightness.
const MIN_FRAMES_FOR_BLACK_CHECK: u64 = 30;
/// How long "no picture" must hold before the help popup appears, in milliseconds.
/// A capture session takes a moment to start, and the HDMI signal drops out
/// briefly when a console changes resolution, so an instant popup would flash.
pub const NO_PICTURE_GRACE_MS: u64 = 3000;
/// Common source frame rates we snap the measured rate to.
const COMMON_FRAME_RATES: [f64; 7] = [24.0, 25.0, 30.0, 50.0, 59.94, 60.0, 120.0];

/// How trustworthy a piece of signal information is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    /// Read directly from a documented API.
    Reported,
    /// Worked out from measured frame timing.
    Inferred,
    /// Read through a reverse-engineered vendor interface.
    Experimental,
    /// We have no way to know.
    Unknown,
}

impl Confidence {
    /// Label for the UI.
    pub fn label(self) -> &'static str {
        match self {
            Self::Reported => "reported",
            Self::Inferred => "inferred",
            Self::Experimental => "experimental",
            Self::Unknown => "unknown",
        }
    }
}

/// Whether a picture is coming through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalPresence {
    /// No capture session is running.
    NotCapturing,
    /// Frames are arriving and are not black.
    Live,
    /// The session runs but no frames arrive.
    NoFrames,
    /// Frames arrive but are black. Usually HDCP, sometimes a sleeping console.
    Black,
}

impl SignalPresence {
    /// True when the HDCP / no-signal help screen should be offered.
    pub fn needs_help(self) -> bool {
        matches!(self, Self::NoFrames | Self::Black)
    }
}

/// Delays the "no picture" help popup until the problem has lasted
/// [`NO_PICTURE_GRACE_MS`]. The raw [`SignalPresence`] stays immediate; only
/// the popup decision goes through this gate.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPictureGate {
    /// When `needs_help()` last became true, or `None` while the picture is fine.
    problem_since: Option<Instant>,
}

impl NoPictureGate {
    /// Feeds the latest presence. Switching between no frames and black keeps
    /// the timer running, because the user still has no picture.
    pub fn update(&mut self, presence: SignalPresence, now: Instant) {
        if !presence.needs_help() {
            self.problem_since = None;
            return;
        }
        self.problem_since.get_or_insert(now);
    }

    /// True once the problem has lasted the full grace period as of `now`.
    pub fn is_popup_due(&self, now: Instant) -> bool {
        let grace = Duration::from_millis(NO_PICTURE_GRACE_MS);
        self.problem_since.is_some_and(|since| now.saturating_duration_since(since) >= grace)
    }
}

/// HDMI input timing read from a vendor interface (MS2130 HID, for example).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VendorTiming {
    /// Active width of the HDMI input.
    pub width: u32,
    /// Active height of the HDMI input.
    pub height: u32,
    /// Refresh rate of the HDMI input.
    pub refresh_hz: f64,
    /// Pixel clock, if known.
    pub pixel_clock_mhz: Option<f64>,
}

/// Everything we can say about the incoming signal right now.
#[derive(Debug, Clone, PartialEq)]
pub struct SignalReport {
    /// Whether a picture is coming through.
    pub presence: SignalPresence,
    /// The USB mode in use, as text.
    pub usb_mode: Option<String>,
    /// Frames per second arriving over USB.
    pub arrival_fps: f64,
    /// Frame rate of the game itself, snapped to a common value when close.
    pub source_fps: Option<f64>,
    /// HDMI input timing from a vendor probe, if any.
    pub vendor_timing: Option<VendorTiming>,
    /// How sure we are about the HDMI input resolution.
    pub input_resolution_confidence: Confidence,
}

impl SignalReport {
    /// Builds a report from measured timing and optional extra sources.
    pub fn infer(
        cadence: &CadenceSnapshot,
        active_mode: Option<&VideoMode>,
        vendor_timing: Option<VendorTiming>,
        is_capturing: bool,
    ) -> Self {
        let presence = presence_from(cadence, is_capturing);
        let source_fps =
            (presence == SignalPresence::Live).then(|| snap_to_common_rate(cadence.content_fps));
        // The chip may keep the last input's timing after the picture is gone (not tried),
        // so it is only shown next to a picture.
        let vendor_timing = vendor_timing.filter(|_| presence == SignalPresence::Live);
        let input_resolution_confidence =
            if vendor_timing.is_some() { Confidence::Experimental } else { Confidence::Unknown };
        Self {
            presence,
            usb_mode: active_mode.map(ToString::to_string),
            arrival_fps: cadence.arrival_fps,
            source_fps,
            vendor_timing,
            input_resolution_confidence,
        }
    }

    /// Plain-language lines for the signal panel.
    pub fn describe(&self) -> Vec<String> {
        let mut lines = vec![format!("Picture: {}", presence_text(self.presence))];
        if let Some(mode) = &self.usb_mode {
            lines.push(format!("USB mode ({}): {mode}", Confidence::Reported.label()));
        }
        if self.presence == SignalPresence::Live {
            lines.push(format!("Arriving: {:.2} fps", self.arrival_fps));
        }
        if let Some(fps) = self.source_fps {
            lines.push(format!("Game frame rate ({}): {fps:.2} fps", Confidence::Inferred.label()));
        }
        match self.vendor_timing {
            Some(timing) => lines.push(format!(
                "HDMI input ({}): {}×{} @ {:.2} Hz",
                Confidence::Experimental.label(),
                timing.width,
                timing.height,
                timing.refresh_hz
            )),
            None => lines.push("HDMI input: unknown".to_string()),
        }
        lines.push("HDCP state and EDID: not reported over UVC".to_string());
        lines
    }
}

/// Classifies the picture: not capturing, frames stopped, black (likely HDCP or a
/// sleeping console), or live. Black means every pixel of the recent frames was black,
/// and is only judged once enough frames have arrived.
fn presence_from(cadence: &CadenceSnapshot, is_capturing: bool) -> SignalPresence {
    if !is_capturing {
        return SignalPresence::NotCapturing;
    }
    let is_stalled =
        cadence.milliseconds_since_last_frame.is_none_or(|elapsed| elapsed > NO_FRAMES_AFTER_MS);
    if is_stalled {
        return SignalPresence::NoFrames;
    }
    let has_enough_frames = cadence.total_frames >= MIN_FRAMES_FOR_BLACK_CHECK;
    if has_enough_frames && cadence.is_recent_picture_blank {
        return SignalPresence::Black;
    }
    SignalPresence::Live
}

/// Short wording of `presence` for the signal panel.
fn presence_text(presence: SignalPresence) -> &'static str {
    match presence {
        SignalPresence::NotCapturing => "not capturing",
        SignalPresence::Live => "live",
        SignalPresence::NoFrames => "no frames from the device",
        SignalPresence::Black => "black (HDCP on, or console asleep)",
    }
}

/// Snaps a measured rate to a common one when within 3 %, else rounds to
/// two decimals. Measured rates wobble; "59.87 fps" helps nobody.
fn snap_to_common_rate(measured_fps: f64) -> f64 {
    const SNAP_TOLERANCE: f64 = 0.03;
    COMMON_FRAME_RATES
        .iter()
        .copied()
        .filter(|common| (measured_fps - common).abs() / common <= SNAP_TOLERANCE)
        .min_by(|a, b| (measured_fps - a).abs().total_cmp(&(measured_fps - b).abs()))
        .unwrap_or((measured_fps * 100.0).round() / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live_cadence() -> CadenceSnapshot {
        CadenceSnapshot {
            arrival_fps: 59.98,
            content_fps: 29.7,
            is_recent_picture_blank: false,
            milliseconds_since_last_frame: Some(10.0),
            total_frames: 600,
            ..CadenceSnapshot::default()
        }
    }

    #[test]
    fn live_signal_snaps_game_rate() {
        let report = SignalReport::infer(&live_cadence(), None, None, true);
        assert_eq!(report.presence, SignalPresence::Live);
        assert_eq!(report.source_fps, Some(30.0));
        assert_eq!(report.input_resolution_confidence, Confidence::Unknown);
    }

    #[test]
    fn black_frames_need_help() {
        let cadence = CadenceSnapshot { is_recent_picture_blank: true, ..live_cadence() };
        let report = SignalReport::infer(&cadence, None, None, true);
        assert_eq!(report.presence, SignalPresence::Black);
        assert!(report.presence.needs_help());
    }

    #[test]
    fn stalled_stream_is_no_frames() {
        let cadence =
            CadenceSnapshot { milliseconds_since_last_frame: Some(2500.0), ..live_cadence() };
        let report = SignalReport::infer(&cadence, None, None, true);
        assert_eq!(report.presence, SignalPresence::NoFrames);
    }

    #[test]
    fn vendor_timing_is_experimental() {
        let timing =
            VendorTiming { width: 1920, height: 1080, refresh_hz: 59.999, pixel_clock_mhz: None };
        let report = SignalReport::infer(&live_cadence(), None, Some(timing), true);
        assert_eq!(report.input_resolution_confidence, Confidence::Experimental);
        assert!(report.describe().iter().any(|line| line.contains("1920×1080")));
    }

    #[test]
    fn vendor_timing_is_dropped_without_a_picture() {
        let timing =
            VendorTiming { width: 1920, height: 1080, refresh_hz: 59.94, pixel_clock_mhz: None };
        let cadence = CadenceSnapshot { is_recent_picture_blank: true, ..live_cadence() };
        let report = SignalReport::infer(&cadence, None, Some(timing), true);
        assert_eq!(report.vendor_timing, None);
        assert_eq!(report.input_resolution_confidence, Confidence::Unknown);
    }

    #[test]
    fn odd_rates_round_instead_of_snapping() {
        assert!((snap_to_common_rate(40.123) - 40.12).abs() < 1e-9);
        assert!((snap_to_common_rate(59.91) - 59.94).abs() < 1e-9);
    }

    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn popup_waits_for_the_grace_period() {
        let start = Instant::now();
        let mut gate = NoPictureGate::default();
        gate.update(SignalPresence::NoFrames, start);
        assert!(!gate.is_popup_due(start));
        assert!(!gate.is_popup_due(at(start, NO_PICTURE_GRACE_MS - 1)));
        assert!(gate.is_popup_due(at(start, NO_PICTURE_GRACE_MS)));
    }

    #[test]
    fn recovery_resets_the_timer() {
        let start = Instant::now();
        let mut gate = NoPictureGate::default();
        gate.update(SignalPresence::Black, start);
        gate.update(SignalPresence::Live, at(start, 2000));
        gate.update(SignalPresence::Black, at(start, 2500));
        assert!(!gate.is_popup_due(at(start, 4000)));
        assert!(gate.is_popup_due(at(start, 2500 + NO_PICTURE_GRACE_MS)));
    }

    #[test]
    fn switching_between_no_frames_and_black_keeps_the_timer() {
        let start = Instant::now();
        let mut gate = NoPictureGate::default();
        gate.update(SignalPresence::NoFrames, start);
        gate.update(SignalPresence::Black, at(start, 2000));
        assert!(gate.is_popup_due(at(start, NO_PICTURE_GRACE_MS)));
    }

    #[test]
    fn live_and_not_capturing_never_show_the_popup() {
        let start = Instant::now();
        let mut gate = NoPictureGate::default();
        gate.update(SignalPresence::Live, start);
        assert!(!gate.is_popup_due(at(start, 10_000)));
        gate.update(SignalPresence::NotCapturing, at(start, 10_000));
        assert!(!gate.is_popup_due(at(start, 20_000)));
    }
}
