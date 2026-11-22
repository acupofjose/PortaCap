//! AVFoundation string constants (media types, device types, notification names).

use objc2_foundation::NSString;

/// Accepts a framework constant whether the binding crate exposes it as
/// `&'static NSString` or as `Option<&'static NSString>` (constants that may
/// be missing on older macOS are sometimes exposed as `Option`).
fn constant(value: impl Into<Option<&'static NSString>>) -> Option<&'static NSString> {
    value.into()
}

/// `AVMediaTypeVideo`.
pub fn media_type_video() -> Option<&'static NSString> {
    // SAFETY: reading an immutable framework constant that lives for the
    // whole process.
    constant(unsafe { objc2_av_foundation::AVMediaTypeVideo })
}

/// `AVMediaTypeAudio`.
pub fn media_type_audio() -> Option<&'static NSString> {
    // SAFETY: as above.
    constant(unsafe { objc2_av_foundation::AVMediaTypeAudio })
}

/// `AVCaptureDeviceTypeExternal`: USB cameras and capture cards (macOS 14+).
pub fn device_type_external() -> Option<&'static NSString> {
    // SAFETY: as above.
    constant(unsafe { objc2_av_foundation::AVCaptureDeviceTypeExternal })
}

/// `AVCaptureDeviceWasConnectedNotification`.
pub fn device_connected_notification() -> Option<&'static NSString> {
    // SAFETY: as above.
    constant(unsafe { objc2_av_foundation::AVCaptureDeviceWasConnectedNotification })
}

/// `AVCaptureDeviceWasDisconnectedNotification`.
pub fn device_disconnected_notification() -> Option<&'static NSString> {
    // SAFETY: as above.
    constant(unsafe { objc2_av_foundation::AVCaptureDeviceWasDisconnectedNotification })
}
