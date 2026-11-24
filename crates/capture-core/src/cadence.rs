//! Measures frame timing: real frame rate, jitter, repeated frames and
//! arrival-to-screen latency. Feeds both the stats HUD and signal inference.
//!
//! Times are plain microsecond counts from any monotonic clock, so tests can
//! feed made-up timestamps.

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::Instant;

/// How many recent frames to keep. Four seconds at 60 fps.
const WINDOW_FRAMES: usize = 240;

/// Microseconds since the first call, from a monotonic clock.
///
/// Every part of the app that timestamps frames uses this one clock, so
/// arrival times from the capture thread and paint times from the UI thread
/// can be subtracted from each other.
pub fn monotonic_micros() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// What we record for every frame that arrives from the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSample {
    /// When the capture callback saw the frame, in monotonic microseconds.
    pub arrival_micros: u64,
    /// True when no pixel of the whole frame was brighter than black
    /// (see [`crate::luma_plane`]).
    pub is_blank: bool,
    /// Cheap hash of sampled pixels. Equal hashes on neighbours mean the
    /// source repeated a frame (for example a 30 fps game in a 60 fps signal).
    pub fingerprint: u64,
}

/// A summary of recent timing, cheap to copy into the UI.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CadenceSnapshot {
    /// Frames per second actually arriving over USB.
    pub arrival_fps: f64,
    /// Frames per second with new content (repeats removed).
    pub content_fps: f64,
    /// Standard deviation of frame intervals, in milliseconds.
    pub jitter_ms: f64,
    /// Longest gap between two frames in the window, in milliseconds.
    pub worst_interval_ms: f64,
    /// 95th percentile of arrival-to-paint time, in milliseconds.
    pub latency_p95_ms: Option<f64>,
    /// True when the last frames were all blank (black across the whole picture).
    pub is_recent_picture_blank: bool,
    /// Milliseconds since the last frame arrived, if any ever did.
    pub milliseconds_since_last_frame: Option<f64>,
    /// Frames seen since the tracker was created.
    pub total_frames: u64,
}

/// Collects frame samples and paint latencies over a sliding window.
#[derive(Debug, Default)]
pub struct CadenceTracker {
    samples: VecDeque<FrameSample>,
    paint_latencies_micros: VecDeque<u64>,
    total_frames: u64,
}

impl CadenceTracker {
    /// Creates an empty tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a frame from the device.
    pub fn record_frame(&mut self, sample: FrameSample) {
        if self.samples.len() == WINDOW_FRAMES {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        self.total_frames += 1;
    }

    /// Records how long a frame waited between arriving and being painted.
    pub fn record_paint_latency(&mut self, latency_micros: u64) {
        if self.paint_latencies_micros.len() == WINDOW_FRAMES {
            self.paint_latencies_micros.pop_front();
        }
        self.paint_latencies_micros.push_back(latency_micros);
    }

    /// Forgets everything, for example after switching device or mode.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Summarises the window. `now_micros` must come from the same clock as
    /// the samples.
    pub fn snapshot(&self, now_micros: u64) -> CadenceSnapshot {
        let intervals = self.intervals_micros();
        CadenceSnapshot {
            arrival_fps: self.arrival_fps(),
            content_fps: self.content_fps(),
            jitter_ms: standard_deviation(&intervals) / 1000.0,
            worst_interval_ms: intervals.iter().copied().fold(0.0, f64::max) / 1000.0,
            latency_p95_ms: percentile_95(&self.paint_latencies_micros)
                .map(|micros| micros as f64 / 1000.0),
            is_recent_picture_blank: self.is_recent_picture_blank(),
            milliseconds_since_last_frame: self
                .samples
                .back()
                .map(|last| now_micros.saturating_sub(last.arrival_micros) as f64 / 1000.0),
            total_frames: self.total_frames,
        }
    }

    fn window_seconds(&self) -> Option<f64> {
        let first = self.samples.front()?;
        let last = self.samples.back()?;
        let span_micros = last.arrival_micros.saturating_sub(first.arrival_micros);
        (span_micros > 0).then(|| span_micros as f64 / 1_000_000.0)
    }

    fn arrival_fps(&self) -> f64 {
        let Some(seconds) = self.window_seconds() else { return 0.0 };
        (self.samples.len() - 1) as f64 / seconds
    }

    fn content_fps(&self) -> f64 {
        let Some(seconds) = self.window_seconds() else { return 0.0 };
        let changed_frames = self
            .samples
            .iter()
            .zip(self.samples.iter().skip(1))
            .filter(|(previous, current)| previous.fingerprint != current.fingerprint)
            .count();
        changed_frames as f64 / seconds
    }

    fn intervals_micros(&self) -> Vec<f64> {
        self.samples
            .iter()
            .zip(self.samples.iter().skip(1))
            .map(|(previous, current)| {
                current.arrival_micros.saturating_sub(previous.arrival_micros) as f64
            })
            .collect()
    }

    /// True when the last frames (about half a second at 60 fps) were all blank. One frame
    /// with any content is enough to say "picture", so a fade to black in a game does not
    /// count until it has lasted.
    fn is_recent_picture_blank(&self) -> bool {
        const RECENT_FRAMES: usize = 30;
        !self.samples.is_empty()
            && self.samples.iter().rev().take(RECENT_FRAMES).all(|sample| sample.is_blank)
    }
}

/// Population standard deviation; 0 for fewer than two values.
fn standard_deviation(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let count = values.len() as f64;
    let mean = values.iter().sum::<f64>() / count;
    let variance = values.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / count;
    variance.sqrt()
}

/// The nearest-rank 95th percentile, or `None` for no values.
/// Sorts a copy, so call it for snapshots, not per frame.
fn percentile_95(values: &VecDeque<u64>) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted: Vec<u64> = values.iter().copied().collect();
    sorted.sort_unstable();
    let index = (sorted.len() * 95).div_ceil(100).saturating_sub(1);
    sorted.get(index).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIXTY_FPS_MICROS: u64 = 16_667;

    fn feed(tracker: &mut CadenceTracker, frames: u64, fingerprint_for: impl Fn(u64) -> u64) {
        for frame in 0..frames {
            tracker.record_frame(FrameSample {
                arrival_micros: frame * SIXTY_FPS_MICROS,
                is_blank: false,
                fingerprint: fingerprint_for(frame),
            });
        }
    }

    fn record_blank_pattern(tracker: &mut CadenceTracker, is_blank_for: impl Fn(u64) -> bool) {
        for frame in 0..60 {
            tracker.record_frame(FrameSample {
                arrival_micros: frame * SIXTY_FPS_MICROS,
                is_blank: is_blank_for(frame),
                fingerprint: frame,
            });
        }
    }

    #[test]
    fn all_blank_recent_frames_mean_blank_picture() {
        let mut tracker = CadenceTracker::new();
        record_blank_pattern(&mut tracker, |_| true);
        assert!(tracker.snapshot(60 * SIXTY_FPS_MICROS).is_recent_picture_blank);
    }

    #[test]
    fn one_recent_frame_with_content_means_picture() {
        let mut tracker = CadenceTracker::new();
        record_blank_pattern(&mut tracker, |frame| frame != 50);
        assert!(!tracker.snapshot(60 * SIXTY_FPS_MICROS).is_recent_picture_blank);
    }

    #[test]
    fn no_frames_is_not_a_blank_picture() {
        assert!(!CadenceTracker::new().snapshot(0).is_recent_picture_blank);
    }

    #[test]
    fn steady_sixty_fps_has_no_jitter() {
        let mut tracker = CadenceTracker::new();
        feed(&mut tracker, 120, |frame| frame);
        let snapshot = tracker.snapshot(120 * SIXTY_FPS_MICROS);
        assert!((snapshot.arrival_fps - 60.0).abs() < 0.1);
        assert!((snapshot.content_fps - 60.0).abs() < 0.1);
        assert!(snapshot.jitter_ms < 0.001);
    }

    #[test]
    fn detects_thirty_fps_content_in_sixty_fps_signal() {
        let mut tracker = CadenceTracker::new();
        feed(&mut tracker, 120, |frame| frame / 2);
        let snapshot = tracker.snapshot(120 * SIXTY_FPS_MICROS);
        assert!((snapshot.arrival_fps - 60.0).abs() < 0.1);
        assert!((snapshot.content_fps - 30.0).abs() < 0.5);
    }

    #[test]
    fn reports_time_since_last_frame() {
        let mut tracker = CadenceTracker::new();
        feed(&mut tracker, 2, |frame| frame);
        let snapshot = tracker.snapshot(SIXTY_FPS_MICROS + 500_000);
        assert_eq!(snapshot.milliseconds_since_last_frame, Some(500.0));
    }

    #[test]
    fn latency_percentile() {
        let mut tracker = CadenceTracker::new();
        for latency in 1..=100 {
            tracker.record_paint_latency(latency * 1000);
        }
        assert_eq!(tracker.snapshot(0).latency_p95_ms, Some(95.0));
    }

    #[test]
    fn window_is_bounded() {
        let mut tracker = CadenceTracker::new();
        feed(&mut tracker, 1000, |frame| frame);
        assert_eq!(tracker.samples.len(), WINDOW_FRAMES);
        assert_eq!(tracker.snapshot(0).total_frames, 1000);
    }
}
