//! Camera and microphone permission on Windows.
//!
//! Windows shows no prompt to desktop apps: they may use the camera unless the user turned
//! off "Let desktop apps access your camera" in Settings › Privacy. So the state reads as
//! granted, and a refusal shows up when capture starts, as
//! [`CaptureError::PermissionDenied`](capture_core::CaptureError::PermissionDenied).

use capture_core::AccessState;

/// Camera permission; see the module notes.
pub fn camera_access() -> AccessState {
    AccessState::Granted
}

/// Microphone permission; see the module notes.
pub fn microphone_access() -> AccessState {
    AccessState::Granted
}

/// There is nothing to ask on Windows, so this reports both as granted at once.
pub fn request_camera_and_microphone(on_done: impl FnOnce(bool, bool) + Send + 'static) {
    on_done(true, true);
}
