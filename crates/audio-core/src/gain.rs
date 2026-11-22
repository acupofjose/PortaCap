//! Volume and mute without clicks.
//!
//! Jumping straight to a new volume makes an audible click ("zipper noise").
//! We slide to it over a few milliseconds instead. Mute is just a slide to
//! zero, so the streams keep running and unmuting is instant.

use crate::StereoFrame;

/// Time to slide from one volume to another.
const RAMP_SECONDS: f32 = 0.02;

/// Smoothly changing output gain.
#[derive(Debug, Clone)]
pub struct GainRamp {
    current_gain: f32,
    target_gain: f32,
    step_per_frame: f32,
}

impl GainRamp {
    /// Creates a ramp for audio at `sample_rate_hz`, starting at `volume`.
    pub fn new(sample_rate_hz: u32, volume: f32) -> Self {
        let gain = perceived_to_linear(volume);
        Self {
            current_gain: gain,
            target_gain: gain,
            step_per_frame: 1.0 / (RAMP_SECONDS * sample_rate_hz.max(1) as f32),
        }
    }

    /// Sets the volume (0.0–1.0, as the slider shows it) and mute state.
    pub fn set(&mut self, volume: f32, is_muted: bool) {
        self.target_gain = if is_muted { 0.0 } else { perceived_to_linear(volume) };
    }

    /// Applies the gain to one frame, moving one step toward the target.
    pub fn apply(&mut self, frame: StereoFrame) -> StereoFrame {
        let difference = self.target_gain - self.current_gain;
        self.current_gain += difference.clamp(-self.step_per_frame, self.step_per_frame);
        [frame[0] * self.current_gain, frame[1] * self.current_gain]
    }
}

/// Loudness feels roughly logarithmic, so a squared curve makes the volume
/// slider feel even across its travel.
fn perceived_to_linear(volume: f32) -> f32 {
    let volume = volume.clamp(0.0, 1.0);
    volume * volume
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_ramps_down_without_jumping() {
        let mut ramp = GainRamp::new(48_000, 1.0);
        ramp.set(1.0, true);
        let first = ramp.apply([1.0, 1.0]);
        assert!(first[0] > 0.99, "first frame barely changes");
        for _ in 0..2_000 {
            ramp.apply([1.0, 1.0]);
        }
        let silenced = ramp.apply([1.0, 1.0]);
        assert!(silenced[0].abs() < f32::EPSILON && silenced[1].abs() < f32::EPSILON);
    }

    #[test]
    fn half_volume_is_quarter_gain() {
        let mut ramp = GainRamp::new(48_000, 0.5);
        assert!((ramp.apply([1.0, 1.0])[0] - 0.25).abs() < 1e-6);
    }
}
