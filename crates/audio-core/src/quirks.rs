//! Fixes for capture cards whose audio descriptors lie.
//!
//! MacroSilicon MS2109 (and the older MS2100/MS2106) sticks say "96 kHz mono"
//! in their USB descriptors, but the bytes are really 48 kHz stereo. Read as
//! stereo, the channels look swapped, because the stream starts one sample
//! late: the very first left sample is missing.
//!
//! Sources: ToadKing/mono-to-stereo, kunichiko/MS2109-mono-to-stereo-mac,
//! A-Dunstan/ms2109_stereo_patch, and the Linux `snd-usb-audio` quirk
//! discussion (alsa-devel, June 2022).

use capture_core::UsbIds;

use crate::StereoFrame;

/// MS2109 product id.
const MS2109_PRODUCT_ID: u16 = 0x2109;
/// MS2100 / MS2106 product id. Same audio bug.
const MS2100_PRODUCT_ID: u16 = 0x0021;

/// A known way a device's audio stream is broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioQuirk {
    /// The stream is what it says it is.
    #[default]
    None,
    /// "Mono 96 kHz" that is really stereo 48 kHz, one sample out of step.
    FakeMonoStereo,
}

impl AudioQuirk {
    /// Looks up the quirk for a device's USB ids.
    pub fn for_device(usb_ids: Option<UsbIds>) -> Self {
        let Some(ids) = usb_ids else { return Self::None };
        let is_affected_chip = ids.is_macrosilicon()
            && matches!(ids.product_id, MS2109_PRODUCT_ID | MS2100_PRODUCT_ID);
        if is_affected_chip { Self::FakeMonoStereo } else { Self::None }
    }

    /// Human-readable note for the audio panel.
    pub fn description(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::FakeMonoStereo => {
                Some("MS2109 fix active: 96 kHz mono stream read as 48 kHz stereo")
            }
        }
    }
}

/// Turns raw input callback samples into correct stereo frames.
///
/// Keeps a little state between callbacks, because a callback can end in the
/// middle of a stereo pair.
#[derive(Debug, Clone)]
pub struct InputFixer {
    quirk: AudioQuirk,
    input_channels: usize,
    has_skipped_first_sample: bool,
    pending_left: Option<f32>,
}

impl InputFixer {
    /// Creates a fixer for a stream with `input_channels` interleaved channels.
    pub fn new(quirk: AudioQuirk, input_channels: usize) -> Self {
        Self {
            quirk,
            input_channels: input_channels.max(1),
            has_skipped_first_sample: false,
            pending_left: None,
        }
    }

    /// The real sample rate of the fixed output, given the rate the device claims.
    pub fn output_sample_rate(&self, claimed_rate_hz: u32) -> u32 {
        match self.quirk {
            AudioQuirk::None => claimed_rate_hz,
            AudioQuirk::FakeMonoStereo => claimed_rate_hz / 2,
        }
    }

    /// Converts one callback's interleaved samples, calling `emit` per frame.
    /// Never allocates, so it is safe inside a real-time audio callback.
    pub fn process(&mut self, samples: &[f32], mut emit: impl FnMut(StereoFrame)) {
        match self.quirk {
            AudioQuirk::FakeMonoStereo => self.process_fake_mono(samples, &mut emit),
            AudioQuirk::None => self.process_normal(samples, &mut emit),
        }
    }

    fn process_normal(&self, samples: &[f32], emit: &mut impl FnMut(StereoFrame)) {
        for frame in samples.chunks_exact(self.input_channels) {
            let left = frame[0];
            // Mono becomes centred stereo; extra channels beyond two are ignored.
            let right = frame.get(1).copied().unwrap_or(left);
            emit([left, right]);
        }
    }

    fn process_fake_mono(&mut self, samples: &[f32], emit: &mut impl FnMut(StereoFrame)) {
        let mut remaining = samples;
        if !self.has_skipped_first_sample {
            // The stream opens with a right sample whose left partner was lost.
            let Some((_, rest)) = remaining.split_first() else { return };
            remaining = rest;
            self.has_skipped_first_sample = true;
        }
        for &sample in remaining {
            match self.pending_left.take() {
                None => self.pending_left = Some(sample),
                Some(left) => emit([left, sample]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms2109_ids() -> UsbIds {
        UsbIds { vendor_id: 0x534d, product_id: 0x2109 }
    }

    #[test]
    fn detects_affected_chips_only() {
        assert_eq!(AudioQuirk::for_device(Some(ms2109_ids())), AudioQuirk::FakeMonoStereo);
        let ms2130 = Some(UsbIds { vendor_id: 0x534d, product_id: 0x2130 });
        assert_eq!(AudioQuirk::for_device(ms2130), AudioQuirk::None);
        assert_eq!(AudioQuirk::for_device(None), AudioQuirk::None);
    }

    /// Builds the broken byte stream from known stereo, then checks the fixer
    /// gives the stereo back.
    #[test]
    fn fake_mono_stream_becomes_correct_stereo() {
        let true_stereo: Vec<StereoFrame> = (0..100)
            .map(|index| {
                let time = index as f32 / 48_000.0;
                let left = (2.0 * std::f32::consts::PI * 440.0 * time).sin();
                let right = (2.0 * std::f32::consts::PI * 660.0 * time).sin();
                [left, right]
            })
            .collect();
        // What the device sends: every sample interleaved, minus the first left.
        let broken: Vec<f32> = true_stereo.iter().flatten().copied().skip(1).collect();

        let mut fixer = InputFixer::new(AudioQuirk::FakeMonoStereo, 1);
        let mut repaired_frames = Vec::new();
        // Split into odd-sized callbacks to prove state carries over.
        let (first_callback, second_callback) = broken.split_at(37);
        fixer.process(first_callback, |frame| repaired_frames.push(frame));
        fixer.process(second_callback, |frame| repaired_frames.push(frame));

        // Frame 0 is lost (its left sample never arrived); the rest must match.
        assert_eq!(repaired_frames.len(), 99);
        assert_eq!(repaired_frames, true_stereo[1..].to_vec());
    }

    #[test]
    fn halves_the_claimed_rate() {
        let fixer = InputFixer::new(AudioQuirk::FakeMonoStereo, 1);
        assert_eq!(fixer.output_sample_rate(96_000), 48_000);
    }

    #[test]
    fn normal_mono_is_duplicated() {
        let mut fixer = InputFixer::new(AudioQuirk::None, 1);
        let mut frames = Vec::new();
        fixer.process(&[0.5, -0.5], |frame| frames.push(frame));
        assert_eq!(frames, vec![[0.5, 0.5], [-0.5, -0.5]]);
    }

    #[test]
    fn normal_stereo_passes_through() {
        let mut fixer = InputFixer::new(AudioQuirk::None, 2);
        let mut frames = Vec::new();
        fixer.process(&[0.1, 0.2, 0.3, 0.4], |frame| frames.push(frame));
        assert_eq!(frames, vec![[0.1, 0.2], [0.3, 0.4]]);
    }
}
