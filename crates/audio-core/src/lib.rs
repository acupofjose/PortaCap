//! Pure audio logic for passing capture-card audio to the Mac's speakers.
//!
//! Nothing here touches CoreAudio. The `audio-passthrough` crate wires these
//! pieces to real input and output streams. Keeping the maths here means the
//! hard parts (quirk fixes, clock drift) are unit-tested on any machine.
//!
//! Inside this crate audio is always a stream of stereo frames: `[left, right]`.

pub mod device_match;
pub mod drift;
pub mod gain;
pub mod quirks;
pub mod resampler;

/// One stereo sample pair.
pub type StereoFrame = [f32; 2];

/// Sample rate every capture card we target uses once quirks are fixed.
pub const CAPTURE_SAMPLE_RATE_HZ: u32 = 48_000;

pub use device_match::find_matching_audio_device;
pub use drift::DriftController;
pub use gain::GainRamp;
pub use quirks::{AudioQuirk, InputFixer};
pub use resampler::PullResampler;
