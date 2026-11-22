//! A tiny pull-based linear resampler.
//!
//! The capture card and the Mac's speakers run on separate clocks, so even
//! "48 kHz to 48 kHz" drifts apart by a few frames a second. The drift
//! controller nudges the step size by fractions of a percent; linear
//! interpolation is plenty for such small changes and costs almost nothing,
//! which matters inside a real-time callback.
//!
//! "Pull-based" means the output callback asks for one frame at a time and
//! the resampler pulls as many input frames as it needs.

use crate::StereoFrame;

/// Linear interpolating resampler with an adjustable step.
#[derive(Debug, Clone)]
pub struct PullResampler {
    /// Input frames consumed per output frame (1.0 = same rate).
    base_step: f64,
    /// Extra multiplier from the drift controller (around 1.0).
    correction: f64,
    /// Fractional read position between `previous` and `next`.
    position: f64,
    previous: StereoFrame,
    next: StereoFrame,
    is_primed: bool,
}

impl PullResampler {
    /// Creates a resampler from `input_rate_hz` to `output_rate_hz`.
    pub fn new(input_rate_hz: u32, output_rate_hz: u32) -> Self {
        Self {
            base_step: f64::from(input_rate_hz) / f64::from(output_rate_hz.max(1)),
            correction: 1.0,
            position: 0.0,
            previous: [0.0; 2],
            next: [0.0; 2],
            is_primed: false,
        }
    }

    /// Sets the drift correction multiplier. Above 1.0 consumes input faster.
    pub fn set_correction(&mut self, correction: f64) {
        self.correction = correction;
    }

    /// Produces one output frame, pulling input frames from `source`.
    /// Returns `None` if the source ran dry (an underrun); the caller plays
    /// silence and the resampler picks up where it left off.
    pub fn next_frame(
        &mut self,
        mut source: impl FnMut() -> Option<StereoFrame>,
    ) -> Option<StereoFrame> {
        if !self.is_primed {
            self.previous = source()?;
            self.next = source()?;
            self.is_primed = true;
        }
        while self.position >= 1.0 {
            let incoming = source()?;
            self.previous = self.next;
            self.next = incoming;
            self.position -= 1.0;
        }
        let blend = self.position as f32;
        let output = [
            self.previous[0] + (self.next[0] - self.previous[0]) * blend,
            self.previous[1] + (self.next[1] - self.previous[1]) * blend,
        ];
        self.position += self.base_step * self.correction;
        Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_rate_passes_samples_through() {
        let input: Vec<StereoFrame> =
            (0..10).map(|value| [value as f32, -(value as f32)]).collect();
        let mut source = input.iter().copied();
        let mut resampler = PullResampler::new(48_000, 48_000);
        let output: Vec<StereoFrame> =
            std::iter::from_fn(|| resampler.next_frame(|| source.next())).collect();
        assert_eq!(output, input[..9].to_vec());
    }

    #[test]
    fn upsampling_doubles_and_interpolates() {
        let input = [[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]];
        let mut source = input.iter().copied();
        let mut resampler = PullResampler::new(24_000, 48_000);
        let output: Vec<StereoFrame> =
            std::iter::from_fn(|| resampler.next_frame(|| source.next())).collect();
        assert_eq!(output, vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0], [1.5, 1.5]]);
    }

    #[test]
    fn underrun_returns_none_without_losing_position() {
        let mut resampler = PullResampler::new(48_000, 48_000);
        assert_eq!(resampler.next_frame(|| None), None);
        let mut source = [[1.0, 1.0], [2.0, 2.0]].into_iter();
        assert_eq!(resampler.next_frame(|| source.next()), Some([1.0, 1.0]));
    }
}
