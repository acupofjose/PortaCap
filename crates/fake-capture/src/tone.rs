//! A test tone for the fake device's audio: 440 Hz left, 660 Hz right, so a
//! swapped or collapsed channel is easy to hear.

use std::f64::consts::TAU;

/// Endless stereo sine generator.
#[derive(Debug, Clone)]
pub struct TestTone {
    sample_rate_hz: f64,
    frame_index: u64,
}

impl TestTone {
    /// Left channel pitch.
    pub const LEFT_HZ: f64 = 440.0;
    /// Right channel pitch.
    pub const RIGHT_HZ: f64 = 660.0;
    /// Quiet enough not to startle anyone.
    const AMPLITUDE: f64 = 0.2;

    /// A tone at `sample_rate_hz`.
    pub fn new(sample_rate_hz: u32) -> Self {
        Self { sample_rate_hz: f64::from(sample_rate_hz.max(1)), frame_index: 0 }
    }

    /// The next `[left, right]` frame.
    pub fn next_frame(&mut self) -> [f32; 2] {
        let time = self.frame_index as f64 / self.sample_rate_hz;
        self.frame_index += 1;
        let left = (TAU * Self::LEFT_HZ * time).sin() * Self::AMPLITUDE;
        let right = (TAU * Self::RIGHT_HZ * time).sin() * Self::AMPLITUDE;
        [left as f32, right as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_zero_and_stays_quiet() {
        let mut tone = TestTone::new(48_000);
        let [first_left, first_right] = tone.next_frame();
        assert!(first_left.abs() < f32::EPSILON && first_right.abs() < f32::EPSILON);
        for _ in 0..48_000 {
            let [left, right] = tone.next_frame();
            assert!(left.abs() <= 0.2 && right.abs() <= 0.2);
        }
    }
}
