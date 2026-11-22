//! Keeps the audio buffer at a fixed depth even though the capture card and
//! the speakers run on different clocks.
//!
//! Measured example: an MS2109 that should run at 96 kHz ran at 95.9975 kHz
//! against an output at 48.0005 kHz. Without correction the buffer slowly
//! empties (crackles) or fills (growing delay). We watch the buffer fill and
//! nudge the resampler step by at most ±0.1 %, which nobody can hear.

/// Largest correction we ever apply: ±0.1 %.
const MAX_CORRECTION: f64 = 0.001;
/// How fast the smoothed fill level follows the measured one (per update).
const FILL_SMOOTHING: f64 = 0.02;
/// Proportional gain: correction per frame of fill error.
const PROPORTIONAL_GAIN: f64 = 0.000_002;
/// Integral gain: removes the steady offset a constant clock skew leaves.
const INTEGRAL_GAIN: f64 = 0.000_000_02;

/// A small PI controller over the ring-buffer fill level.
#[derive(Debug, Clone)]
pub struct DriftController {
    target_fill_frames: f64,
    smoothed_fill_frames: Option<f64>,
    accumulated_error: f64,
}

impl DriftController {
    /// Creates a controller that aims to keep `target_fill_frames` buffered.
    pub fn new(target_fill_frames: usize) -> Self {
        Self {
            target_fill_frames: target_fill_frames as f64,
            smoothed_fill_frames: None,
            accumulated_error: 0.0,
        }
    }

    /// Changes the target, for example when the user moves the A/V offset.
    pub fn set_target(&mut self, target_fill_frames: usize) {
        self.target_fill_frames = target_fill_frames as f64;
    }

    /// The fill level being aimed for.
    pub fn target_fill_frames(&self) -> usize {
        self.target_fill_frames as usize
    }

    /// Feeds the current fill level and returns the step multiplier for the
    /// resampler. Call once per output callback.
    pub fn update(&mut self, current_fill_frames: usize) -> f64 {
        let current = current_fill_frames as f64;
        let smoothed = match self.smoothed_fill_frames {
            Some(previous) => previous + (current - previous) * FILL_SMOOTHING,
            None => current,
        };
        self.smoothed_fill_frames = Some(smoothed);

        let error = smoothed - self.target_fill_frames;
        // Clamp the integral so a long underrun cannot wind it up forever.
        let integral_limit = MAX_CORRECTION / INTEGRAL_GAIN;
        self.accumulated_error =
            (self.accumulated_error + error).clamp(-integral_limit, integral_limit);

        let correction = error * PROPORTIONAL_GAIN + self.accumulated_error * INTEGRAL_GAIN;
        1.0 + correction.clamp(-MAX_CORRECTION, MAX_CORRECTION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resampler::PullResampler;

    /// Simulates capture and output clocks that disagree. Returns the fill
    /// level the controller saw at the last callback, and the underrun count.
    fn simulate(input_rate_hz: f64, output_rate_hz: f64) -> (f64, usize) {
        const TICK_SECONDS: f64 = 0.005; // 240-frame callbacks at 48 kHz
        const SIMULATED_SECONDS: f64 = 120.0;
        let target_frames = 720; // 15 ms
        let mut controller = DriftController::new(target_frames);
        let mut resampler = PullResampler::new(48_000, 48_000);
        let mut buffered_frames: f64 = target_frames as f64;
        let mut produced_fraction = 0.0;
        let mut underruns = 0;
        let mut fill_seen_by_controller = 0.0;
        let ticks = (SIMULATED_SECONDS / TICK_SECONDS) as usize;

        for _ in 0..ticks {
            produced_fraction += input_rate_hz * TICK_SECONDS;
            let whole = produced_fraction.floor();
            produced_fraction -= whole;
            buffered_frames += whole;

            fill_seen_by_controller = buffered_frames;
            let correction = controller.update(buffered_frames as usize);
            resampler.set_correction(correction);
            let output_frames = (output_rate_hz * TICK_SECONDS).round() as usize;
            for _ in 0..output_frames {
                let pulled = resampler.next_frame(|| {
                    if buffered_frames >= 1.0 {
                        buffered_frames -= 1.0;
                        Some([0.0, 0.0])
                    } else {
                        None
                    }
                });
                if pulled.is_none() {
                    underruns += 1;
                }
            }
        }
        (fill_seen_by_controller, underruns)
    }

    #[test]
    fn fast_capture_clock_settles_at_target() {
        let (fill, underruns) = simulate(48_002.0, 48_000.0);
        assert_eq!(underruns, 0);
        assert!((fill - 720.0).abs() < 96.0, "fill {fill} should be near 720");
    }

    #[test]
    fn slow_capture_clock_settles_at_target() {
        let (fill, underruns) = simulate(47_998.0, 48_000.0);
        assert_eq!(underruns, 0);
        assert!((fill - 720.0).abs() < 96.0, "fill {fill} should be near 720");
    }

    #[test]
    fn correction_is_bounded() {
        let mut controller = DriftController::new(100);
        for _ in 0..10_000 {
            let correction = controller.update(1_000_000);
            assert!(correction <= 1.0 + MAX_CORRECTION + f64::EPSILON);
        }
    }
}
