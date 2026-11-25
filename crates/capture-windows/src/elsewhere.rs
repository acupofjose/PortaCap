//! Stand-ins used when this crate is built on a system other than Windows (for tests and
//! checks on a Mac or Linux): no real devices, and services that do nothing.

use capture_core::{CaptureDevice, CaptureError, CaptureRequest, StartReport, VideoMode};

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
