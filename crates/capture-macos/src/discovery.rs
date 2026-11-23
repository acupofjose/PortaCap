//! Finds connected capture devices and the video modes they offer.
//!
//! Every function here can block for hundreds of milliseconds while macOS
//! talks to USB hardware. Call them from a background thread.

use capture_core::{CaptureDevice, UsbIds, VideoMode};
use objc2::rc::Retained;
use objc2_av_foundation::{
    AVCaptureDevice, AVCaptureDeviceDiscoverySession, AVCaptureDevicePosition,
};
use objc2_foundation::{NSArray, NSString};

use crate::apple_strings;
use crate::format_query;

/// Lists external video capture devices (capture cards, USB cameras).
///
/// Built-in cameras and iPhone Continuity cameras are left out on purpose:
/// they are never a console.
pub fn list_video_devices() -> Vec<CaptureDevice> {
    external_video_devices().iter().map(|device| describe(&device)).collect()
}

/// Lists the video modes of the device with `unique_id`, or `None` if it is
/// not connected.
pub fn find_video_device_modes(unique_id: &str) -> Option<Vec<VideoMode>> {
    find_device(unique_id).map(|device| format_query::video_modes(&device))
}

/// Looks up a connected device by its AVFoundation `uniqueID`.
pub(crate) fn find_device(unique_id: &str) -> Option<Retained<AVCaptureDevice>> {
    let unique_id = NSString::from_str(unique_id);
    // SAFETY: `deviceWithUniqueID:` takes any string and returns nil when
    // nothing matches.
    unsafe { AVCaptureDevice::deviceWithUniqueID(&unique_id) }
}

/// Video devices of type `AVCaptureDeviceTypeExternal` (USB cameras and capture
/// cards) that AVFoundation sees now. Empty before macOS 14.
fn external_video_devices() -> Retained<NSArray<AVCaptureDevice>> {
    let (Some(external), Some(video)) =
        (apple_strings::device_type_external(), apple_strings::media_type_video())
    else {
        tracing::warn!("AVCaptureDeviceTypeExternal is unavailable; macOS 14 or newer is required");
        return NSArray::new();
    };
    let device_types = NSArray::from_slice(&[external]);
    // SAFETY: valid device-type array and media type; position "unspecified"
    // is what external devices report.
    let discovery = unsafe {
        AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &device_types,
            Some(video),
            AVCaptureDevicePosition::Unspecified,
        )
    };
    // SAFETY: plain property read.
    unsafe { discovery.devices() }
}

/// Copies the properties PortaCap needs out of a live `AVCaptureDevice`.
fn describe(device: &AVCaptureDevice) -> CaptureDevice {
    // SAFETY: plain property reads on a live device object.
    let (unique_id, model_id, name, manufacturer) = unsafe {
        (
            device.uniqueID().to_string(),
            device.modelID().to_string(),
            device.localizedName().to_string(),
            device.manufacturer().to_string(),
        )
    };
    let usb_ids = UsbIds::from_model_id(&model_id);
    CaptureDevice { unique_id, model_id, name, manufacturer, usb_ids }
}
