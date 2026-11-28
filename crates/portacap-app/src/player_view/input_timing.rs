//! Knows the HDMI input timing, and moves the capture mode with it.
//!
//! Reading it sends commands to the capture chip, and the chip stops delivering video while
//! it answers: a full reading takes about 60 ms and loses about three frames (measured
//! 2026-11-27, D-007). So there is no periodic reading during play. The input is read before
//! a capture starts (`capture_control`), then only while the picture is black or stopped,
//! which is what a source changing resolution looks like, and twice more once it is back.

use std::time::{Duration, Instant};

use capture_core::{
    InputResolutionFollower, NegotiationPreferences, SignalPresence, VendorTiming, choose_mode,
};
use gpui::Context;

use super::PlayerView;
use crate::platform;

/// How long after one reading started the next may start.
const READ_INTERVAL: Duration = Duration::from_secs(2);
/// Readings taken after an interrupted picture returns. Two, because a new size is only
/// believed when it is read twice in a row.
const READS_AFTER_INTERRUPTION: u8 = 2;

/// What is known about the HDMI input, and whether it needs asking again.
#[derive(Debug, Default)]
pub(super) struct InputTimingState {
    /// The latest good reading, with the id of the device it came from.
    reading: Option<(String, VendorTiming)>,
    /// A background read has not come back yet.
    is_reading: bool,
    last_started: Option<Instant>,
    /// Readings still to take now that there is a picture.
    reads_wanted: u8,
    /// Whether this capture has shown a picture; before that, missing frames are normal.
    has_been_live: bool,
    /// Notices when the input resolution changes under an automatic mode.
    follower: InputResolutionFollower,
    /// The resolution the running mode was chosen for.
    followed: Option<(u32, u32)>,
}

impl InputTimingState {
    /// The latest reading, if it came from the device `device_id`.
    pub(super) fn reading_for(&self, device_id: &str) -> Option<VendorTiming> {
        self.reading.as_ref().filter(|(id, _)| id == device_id).map(|(_, timing)| *timing)
    }

    /// Takes over from a capture that just started on `device_id`: `timing` is what was read
    /// before it started, `resolution` what its mode was chosen for. Without a timing, the
    /// input is asked again once there is a picture.
    pub(super) fn start_capture(
        &mut self,
        device_id: &str,
        timing: Option<VendorTiming>,
        resolution: Option<(u32, u32)>,
    ) {
        if timing.is_some() {
            log_input_timing(timing);
        }
        self.reading = timing.map(|timing| (device_id.to_string(), timing));
        self.reads_wanted = if timing.is_some() { 0 } else { READS_AFTER_INTERRUPTION };
        self.follower = InputResolutionFollower::new(resolution);
        self.followed = resolution;
    }

    /// The resolution last followed, if the capture about to start is of the same device.
    pub(super) fn followed_resolution(&self, is_same_device: bool) -> Option<(u32, u32)> {
        self.followed.filter(|_| is_same_device)
    }

    /// Forgets what belongs to the capture that is stopping.
    pub(super) fn clear(&mut self) {
        self.reading = None;
        self.reads_wanted = 0;
        self.has_been_live = false;
    }

    /// Whether to start a read at `now`, given what the picture is doing.
    fn is_read_due(&mut self, presence: SignalPresence, now: Instant) -> bool {
        let is_interrupted = match presence {
            SignalPresence::Black => true,
            SignalPresence::NoFrames => self.has_been_live,
            SignalPresence::Live => {
                self.has_been_live = true;
                false
            }
            SignalPresence::NotCapturing => return false,
        };
        if is_interrupted {
            self.reads_wanted = READS_AFTER_INTERRUPTION;
        }
        let is_wanted = is_interrupted || self.reads_wanted > 0;
        let is_rested = self
            .last_started
            .is_none_or(|started| now.saturating_duration_since(started) >= READ_INTERVAL);
        is_wanted && is_rested && !self.is_reading
    }

    /// Notes that a read started at `now`. Only reads taken with a picture count towards
    /// the ones wanted after an interruption.
    fn start_read(&mut self, presence: SignalPresence, now: Instant) {
        if presence == SignalPresence::Live {
            self.reads_wanted = self.reads_wanted.saturating_sub(1);
        }
        self.is_reading = true;
        self.last_started = Some(now);
    }

    /// Takes the answer for `device_id`. A failed read forgets the old one, so a timing that
    /// can no longer be confirmed is not shown. Returns `true` if what is known changed in a
    /// way worth logging: picture size or whole refresh rate.
    fn finish_read(&mut self, device_id: String, timing: Option<VendorTiming>) -> bool {
        let summary =
            |timing: &VendorTiming| (timing.width, timing.height, timing.refresh_hz.round() as u32);
        let before = self.reading.as_ref().map(|(_, timing)| summary(timing));
        let after = timing.as_ref().map(summary);
        self.is_reading = false;
        self.reading = timing.map(|timing| (device_id, timing));
        before != after
    }

    /// The new input resolution, once a change from the followed one has settled.
    fn observe_resolution(&mut self, timing: Option<VendorTiming>) -> Option<(u32, u32)> {
        let reading = timing.map(|timing| (timing.width, timing.height));
        let changed = self.follower.observe(reading)?;
        self.followed = Some(changed);
        Some(changed)
    }
}

impl PlayerView {
    /// Called from the overlay ticker: starts a read when the picture calls for one.
    pub(super) fn refresh_input_timing(
        &mut self,
        presence: SignalPresence,
        cx: &mut Context<Self>,
    ) {
        let Some(device) = self.active.as_ref().map(|active| active.device.clone()) else {
            return;
        };
        let now = Instant::now();
        if !platform::is_hdmi_input_readable(&device)
            || !self.input_timing.is_read_due(presence, now)
        {
            return;
        }
        self.input_timing.start_read(presence, now);
        let reading = cx.background_executor().spawn(async move {
            let timing = platform::read_hdmi_input(&device);
            (device.unique_id, timing)
        });
        cx.spawn(async move |this, cx| {
            let (device_id, timing) = reading.await;
            let _ = this.update(cx, |this, cx| this.finish_input_timing(device_id, timing, cx));
        })
        .detach();
    }

    fn finish_input_timing(
        &mut self,
        device_id: String,
        timing: Option<VendorTiming>,
        cx: &mut Context<Self>,
    ) {
        // An answer that arrives after the capture stopped or moved to another device is old.
        if self.active.as_ref().is_none_or(|active| active.device.unique_id != device_id) {
            self.input_timing.is_reading = false;
            return;
        }
        if self.input_timing.finish_read(device_id, timing) {
            log_input_timing(timing);
            cx.notify();
        }
        self.follow_input_resolution(timing, cx);
    }

    /// Restarts the capture when the input has settled on a resolution that automatic mode
    /// would capture differently. A mode picked by hand stays.
    fn follow_input_resolution(&mut self, timing: Option<VendorTiming>, cx: &mut Context<Self>) {
        let Some((width, height)) = self.input_timing.observe_resolution(timing) else { return };
        let Some(active) = self.active.as_ref() else { return };
        let preferences = NegotiationPreferences {
            input_resolution: Some((width, height)),
            ..self.settings.negotiation_preferences(&active.device.model_id)
        };
        let is_picked_by_hand = preferences.saved_mode.is_some();
        let choice = choose_mode(&active.modes, &preferences);
        if is_picked_by_hand || choice.as_ref() == Some(&active.choice) {
            return;
        }
        let device = active.device.clone();
        self.show_status(&format!("Input is {width}×{height}: changing video mode"));
        self.start_device(device, None, cx);
    }
}

/// Logs a change of the input timing, for hardware tests.
fn log_input_timing(timing: Option<VendorTiming>) {
    if let Some(timing) = timing {
        tracing::info!(
            event = "input_timing",
            width = timing.width,
            height = timing.height,
            refresh_hz = format!("{:.2}", timing.refresh_hz),
            "hwtest"
        );
    } else {
        tracing::info!(event = "input_timing", state = "unknown", "hwtest");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(height: u32, refresh_hz: f64) -> VendorTiming {
        VendorTiming { width: 1920, height, refresh_hz, pixel_clock_mhz: None }
    }

    /// A capture that started with a good reading and has a picture.
    fn playing() -> InputTimingState {
        let mut state = InputTimingState::default();
        state.start_capture("stick", Some(timing(1080, 59.94)), Some((1920, 1080)));
        state
    }

    fn read(state: &mut InputTimingState, presence: SignalPresence, now: Instant) {
        state.start_read(presence, now);
        state.finish_read("stick".to_string(), None);
    }

    #[test]
    fn never_reads_during_uninterrupted_play() {
        let start = Instant::now();
        let mut state = playing();
        for seconds in 0..60 {
            let now = start + Duration::from_secs(seconds);
            assert!(!state.is_read_due(SignalPresence::Live, now));
        }
    }

    #[test]
    fn missing_frames_before_the_first_picture_are_not_an_interruption() {
        let mut state = playing();
        assert!(!state.is_read_due(SignalPresence::NoFrames, Instant::now()));
    }

    #[test]
    fn reads_during_an_interruption_and_twice_after_it() {
        let start = Instant::now();
        let at = |intervals: u32| start + READ_INTERVAL * intervals;
        let mut state = playing();
        assert!(!state.is_read_due(SignalPresence::Live, at(0)));
        for (step, presence) in
            [(1, SignalPresence::NoFrames), (2, SignalPresence::Black), (3, SignalPresence::Black)]
        {
            assert!(state.is_read_due(presence, at(step)));
            read(&mut state, presence, at(step));
        }
        for step in [4, 5] {
            assert!(state.is_read_due(SignalPresence::Live, at(step)), "read {step}");
            read(&mut state, SignalPresence::Live, at(step));
        }
        assert!(!state.is_read_due(SignalPresence::Live, at(10)));
    }

    #[test]
    fn waits_for_the_running_read_and_then_for_the_interval() {
        let start = Instant::now();
        let mut state = playing();
        assert!(state.is_read_due(SignalPresence::Black, start));
        state.start_read(SignalPresence::Black, start);
        assert!(!state.is_read_due(SignalPresence::Black, start + READ_INTERVAL), "still reading");
        state.finish_read("stick".to_string(), None);
        assert!(!state.is_read_due(SignalPresence::Black, start + READ_INTERVAL / 2));
        assert!(state.is_read_due(SignalPresence::Black, start + READ_INTERVAL));
    }

    #[test]
    fn asks_again_when_the_start_could_not_read() {
        let mut state = InputTimingState::default();
        state.start_capture("stick", None, None);
        assert!(state.is_read_due(SignalPresence::Live, Instant::now()));
    }

    #[test]
    fn a_reading_belongs_to_the_device_it_came_from() {
        let state = playing();
        assert_eq!(state.reading_for("stick"), Some(timing(1080, 59.94)));
        assert_eq!(state.reading_for("other"), None);
    }

    #[test]
    fn a_failed_read_forgets_the_old_one() {
        let mut state = playing();
        assert!(state.finish_read("stick".to_string(), None));
        assert_eq!(state.reading_for("stick"), None);
    }

    #[test]
    fn a_settled_change_becomes_the_followed_resolution() {
        let mut state = playing();
        let changed = Some(timing(1440, 59.94));
        assert_eq!(state.observe_resolution(changed), None);
        assert_eq!(state.observe_resolution(changed), Some((1920, 1440)));
        assert_eq!(state.followed_resolution(true), Some((1920, 1440)));
        assert_eq!(state.followed_resolution(false), None, "another device starts fresh");
    }

    #[test]
    fn only_a_visible_change_is_reported() {
        let mut state = playing();
        assert!(!state.finish_read("stick".to_string(), Some(timing(1080, 59.95))));
        assert!(state.finish_read("stick".to_string(), Some(timing(1440, 59.94))));
    }
}
