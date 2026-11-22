//! When the fake device delivers each frame, with optional timing jitter.
//!
//! Real USB delivery is not perfectly even. A little jitter in the fake
//! device keeps the HUD and the frame pacing honest during demos.

use std::time::Duration;

/// Produces the delay before each next frame.
#[derive(Debug, Clone)]
pub struct FrameSchedule {
    frame_interval: Duration,
    jitter_limit: Duration,
    random_state: u64,
}

impl FrameSchedule {
    /// A schedule at `frames_per_second`, with each delay moved randomly by
    /// up to `jitter_limit` either way.
    pub fn new(frames_per_second: f64, jitter_limit: Duration) -> Self {
        let frames_per_second = if frames_per_second > 0.0 { frames_per_second } else { 60.0 };
        Self {
            frame_interval: Duration::from_secs_f64(1.0 / frames_per_second),
            jitter_limit,
            // Any non-zero seed works for xorshift; fixed so runs repeat.
            random_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    /// The nominal time between frames.
    pub fn frame_interval(&self) -> Duration {
        self.frame_interval
    }

    /// The delay before the next frame.
    pub fn next_delay(&mut self) -> Duration {
        if self.jitter_limit.is_zero() {
            return self.frame_interval;
        }
        let limit_micros = self.jitter_limit.as_micros() as i64;
        let span = 2 * limit_micros + 1;
        let offset_micros = (self.next_random() % span as u64) as i64 - limit_micros;
        let interval_micros = self.frame_interval.as_micros() as i64;
        let delay_micros = (interval_micros + offset_micros).max(0);
        Duration::from_micros(delay_micros as u64)
    }

    /// xorshift64: tiny, fast, good enough for jitter.
    fn next_random(&mut self) -> u64 {
        let mut state = self.random_state;
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.random_state = state;
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_jitter_delays_are_exact() {
        let mut schedule = FrameSchedule::new(60.0, Duration::ZERO);
        assert_eq!(schedule.next_delay(), schedule.frame_interval());
    }

    #[test]
    fn jitter_stays_within_limit_and_averages_out() {
        let limit = Duration::from_micros(500);
        let mut schedule = FrameSchedule::new(60.0, limit);
        let nominal = schedule.frame_interval().as_micros() as i64;
        let mut total = 0_i64;
        for _ in 0..10_000 {
            let delay = schedule.next_delay().as_micros() as i64;
            assert!((delay - nominal).abs() <= 500);
            total += delay;
        }
        let average = total / 10_000;
        assert!((average - nominal).abs() < 20);
    }
}
