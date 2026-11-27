//! Plays the capture card's audio through the computer's current output.
//!
//! Pipeline (all real-time callbacks are allocation-free):
//!
//! ```text
//! input callback ── quirk fix ──▶ lock-free ring ──▶ resampler (drift-corrected)
//!                                                     └─▶ gain ramp ──▶ output callback
//! ```
//!
//! The streams live on their own thread. Other threads change volume, mute
//! and A/V offset through [`PassthroughControl`], which is just atomics.

mod control;
mod error;
mod streams;

pub use audio_core::AudioQuirk;
pub use control::{AudioStats, PassthroughControl};
pub use error::AudioError;
pub use streams::{AudioPassthrough, AudioSource, input_device_names, start_passthrough};
