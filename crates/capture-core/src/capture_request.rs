//! What the app asks a capture backend for, and what the device did.

use crate::{ModeChoice, NegotiationOutcome, VideoMode};

/// What to capture.
#[derive(Debug, Clone)]
pub struct CaptureRequest {
    /// The device's unique id, as its backend reports it.
    pub device_unique_id: String,
    /// Mode and frame rate to lock.
    pub choice: ModeChoice,
}

/// What the device actually did after setup.
#[derive(Debug, Clone)]
pub struct StartReport {
    /// The mode the device is using.
    pub active_mode: VideoMode,
    /// The frame rate the device is using.
    pub active_fps: f64,
    /// Whether that matches the request.
    pub outcome: NegotiationOutcome,
}

/// Where the user stands on a system permission (camera, microphone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessState {
    /// Allowed.
    Granted,
    /// Never asked. Asking shows the system prompt.
    NotDetermined,
    /// The user said no. Only the system settings can change it.
    Denied,
    /// Blocked by a device-management profile.
    Restricted,
}
