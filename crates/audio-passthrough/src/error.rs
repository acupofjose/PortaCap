//! Audio errors, worded for the user.

/// Why audio passthrough could not start.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    /// The computer has no output device (rare; e.g. all outputs disabled).
    #[error("no audio output device is available")]
    NoOutputDevice,
    /// The capture card's audio input is not connected any more.
    #[error("audio input \"{0}\" is not connected")]
    InputNotFound(String),
    /// The device uses a sample format we do not convert.
    #[error("the audio device uses an unsupported sample format ({0})")]
    UnsupportedSampleFormat(String),
    /// The system's audio service (through cpal) refused something.
    #[error("audio device error: {0}")]
    Backend(String),
}

impl AudioError {
    /// Wraps any cpal error.
    pub(crate) fn backend(error: impl std::fmt::Display) -> Self {
        Self::Backend(error.to_string())
    }
}
