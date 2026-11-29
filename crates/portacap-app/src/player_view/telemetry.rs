//! Log lines that a person or a script can check after a hardware test.
//!
//! Every line is `hwtest event=<name> key=value ...` at info level, so
//! `scripts/hwtest.sh` and `tools/hwtest/check.py` can find them with a plain text
//! search. Nothing here changes behaviour; it only reports what the app saw.
//! See `docs/HARDWARE_TESTS.md`.

use std::time::{Duration, Instant};

use capture_core::{SignalPresence, monotonic_micros};

use super::PlayerView;

/// Reads `PORTACAP_LOG_STATS=<seconds>`: how often to log a stats line. Off when unset.
pub(super) fn stats_log_interval_from_env() -> Option<Duration> {
    let seconds: f64 = std::env::var("PORTACAP_LOG_STATS").ok()?.parse().ok()?;
    (seconds > 0.0).then(|| Duration::from_secs_f64(seconds))
}

impl PlayerView {
    /// Called from the overlay ticker (a few times a second).
    pub(super) fn log_telemetry(&mut self) {
        self.log_signal_change();
        self.log_periodic_stats();
    }

    /// Logs when the picture goes from live to black or missing, and back.
    fn log_signal_change(&mut self) {
        let presence = self.signal_report().presence;
        if self.last_logged_presence == Some(presence) {
            return;
        }
        self.last_logged_presence = Some(presence);
        let name = match presence {
            SignalPresence::NotCapturing => "not_capturing",
            SignalPresence::Live => "live",
            SignalPresence::NoFrames => "no_frames",
            SignalPresence::Black => "black",
        };
        tracing::info!(event = "signal", presence = name, "hwtest");
    }

    /// Logs one stats line every `PORTACAP_LOG_STATS` seconds.
    fn log_periodic_stats(&mut self) {
        let Some(interval) = self.stats_log_interval else { return };
        if self.last_stats_log.elapsed() < interval {
            return;
        }
        self.last_stats_log = Instant::now();
        let snapshot = self
            .cadence
            .lock()
            .map(|cadence| cadence.snapshot(monotonic_micros()))
            .unwrap_or_default();
        let audio = self.audio_control.stats();
        tracing::info!(
            event = "stats",
            arrival_fps = format!("{:.2}", snapshot.arrival_fps),
            content_fps = format!("{:.2}", snapshot.content_fps),
            jitter_ms = format!("{:.2}", snapshot.jitter_ms),
            latency_p95_ms =
                snapshot.latency_p95_ms.map_or_else(|| "none".into(), |ms| format!("{ms:.2}")),
            skipped = self.skipped_frames(),
            lost_pictures = self.lost_pictures(),
            audio_running = audio.is_running,
            audio_buffer_ms = format!("{:.1}", audio.buffered_ms),
            audio_underruns = audio.underrun_count,
            av_offset_ms = self.state.settings().av_offset_ms,
            "hwtest"
        );
    }

    /// Frames dropped this session because a newer one arrived before the UI drew. Most are
    /// copies of a picture that is shown anyway (see `capture_core::FrameMailbox`).
    pub(super) fn skipped_frames(&self) -> u64 {
        self.frames.replaced_count().saturating_sub(self.dropped_frames_baseline)
    }

    /// Dropped frames this session whose picture never reached the screen.
    pub(super) fn lost_pictures(&self) -> u64 {
        self.frames.lost_picture_count().saturating_sub(self.lost_pictures_baseline)
    }

    /// Logs when the pointer hides or comes back in full screen. Returns `true` on a change.
    pub(super) fn log_pointer_change(&mut self, is_hidden: bool) -> bool {
        let has_changed = self.was_pointer_hidden != is_hidden;
        if has_changed {
            self.was_pointer_hidden = is_hidden;
            tracing::info!(
                event = "pointer",
                state = if is_hidden { "hidden" } else { "shown" },
                "hwtest"
            );
        }
        has_changed
    }
}
