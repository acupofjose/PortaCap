//! Errors shared by every capture backend.
//!
//! This crate has no dependencies, so `Display` is written by hand instead of
//! derived with `thiserror`. Crates that already have dependencies use
//! `thiserror` (see CLAUDE.md).

use std::fmt;

/// Where the user turns camera access on, for the permission error.
#[cfg(not(target_os = "windows"))]
const PERMISSION_HINT: &str = "enable PortaCap in System Settings > Privacy & Security > Camera";
/// Where the user turns camera access on, for the permission error.
#[cfg(target_os = "windows")]
const PERMISSION_HINT: &str =
    "turn on \"Let desktop apps access your camera\" in Settings > Privacy & security > Camera";

/// Something went wrong while finding, configuring or running a capture device.
#[derive(Debug, Clone, PartialEq)]
pub enum CaptureError {
    /// The user has not granted camera access, or has denied it.
    /// macOS treats capture cards as cameras, so this blocks all video.
    PermissionDenied,
    /// No device with this unique id is connected any more.
    DeviceNotFound {
        /// AVFoundation `uniqueID` of the missing device.
        unique_id: String,
    },
    /// The requested mode index does not exist on the device.
    ModeNotFound {
        /// Index into the device's format list that was asked for.
        mode_index: usize,
    },
    /// The frame duration is outside every range the format advertises.
    /// AVFoundation throws an Objective-C exception in this case, so we check
    /// first and refuse instead of crashing.
    FrameDurationOutOfRange {
        /// Requested frames per second, for the error message.
        requested_fps: f64,
    },
    /// The device could not be locked for configuration (another app may own it).
    ConfigurationLockFailed {
        /// Text from the underlying `NSError`.
        reason: String,
    },
    /// The capture session refused an input or output.
    SessionSetupFailed {
        /// What failed, in plain words.
        reason: String,
    },
    /// The device disconnected while it was running.
    Disconnected,
}

impl fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied => {
                write!(formatter, "camera access is not allowed; {PERMISSION_HINT}")
            }
            Self::DeviceNotFound { unique_id } => {
                write!(formatter, "capture device {unique_id} is not connected")
            }
            Self::ModeNotFound { mode_index } => {
                write!(formatter, "the device has no video mode number {mode_index}")
            }
            Self::FrameDurationOutOfRange { requested_fps } => write!(
                formatter,
                "{requested_fps:.2} fps is outside the frame rates this mode supports"
            ),
            Self::ConfigurationLockFailed { reason } => {
                write!(formatter, "could not lock the device for configuration: {reason}")
            }
            Self::SessionSetupFailed { reason } => {
                write!(formatter, "could not set up the capture session: {reason}")
            }
            Self::Disconnected => write!(formatter, "the capture device was disconnected"),
        }
    }
}

impl std::error::Error for CaptureError {}
