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

/// Hides the pointer until the mouse moves. Nothing to do: GPUI's hidden cursor style
/// already hides it over the window on Windows.
pub fn hide_pointer_until_mouse_moves() {}

/// USB link speed of a device. Not read on Windows yet; the app then guesses from the mode
/// list. The real version would walk the device tree (`CM_Get_Parent`) to the USB hub port.
pub fn read_usb_speed(_location: capture_core::UsbLocation) -> Option<capture_core::UsbSpeed> {
    None
}
