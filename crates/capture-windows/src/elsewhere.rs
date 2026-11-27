//! Stand-ins used when this crate is built on a system other than Windows (for tests and
//! checks on a Mac or Linux): no real devices, and services that do nothing.

use capture_core::{CaptureDevice, CaptureError, CaptureRequest, StartReport, UsbSpeed, VideoMode};

use crate::{CaptureSinks, RunningCapture};

/// No real devices outside Windows.
pub fn list_video_devices() -> Vec<CaptureDevice> {
    Vec::new()
}

/// No real devices outside Windows.
pub fn find_video_device_modes(_unique_id: &str) -> Option<Vec<VideoMode>> {
    None
}

/// Real capture needs Windows.
///
/// # Errors
/// Always.
#[allow(clippy::needless_pass_by_value, reason = "same signature as the Windows version")]
pub fn start_capture(
    _request: CaptureRequest,
    _sinks: CaptureSinks,
) -> Result<(RunningCapture, StartReport), CaptureError> {
    Err(CaptureError::SessionSetupFailed { reason: "real capture needs Windows".into() })
}

/// The USB link speed is read through Windows' hub driver, so never outside Windows.
pub fn read_usb_speed(_device_unique_id: &str) -> Option<UsbSpeed> {
    None
}

/// Does nothing outside Windows.
pub fn hide_pointer_until_mouse_moves() {}

/// There is no Windows version to read outside Windows.
pub fn windows_version() -> String {
    "unknown version".to_string()
}

/// Does nothing outside Windows, where a program keeps the terminal it was started from.
pub fn attach_parent_console() {}

/// Does nothing outside Windows.
pub struct HotplugWatcher;

impl HotplugWatcher {
    /// Does nothing outside Windows.
    pub fn start(_on_change: impl Fn() + Send + Sync + 'static) -> Self {
        Self
    }
}

/// Does nothing outside Windows.
pub struct DisplayAwake;

impl DisplayAwake {
    /// Does nothing outside Windows.
    pub fn begin(_reason: &str) -> Self {
        Self
    }
}
