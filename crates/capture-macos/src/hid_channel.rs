//! The capture chip's factory HID interface, for reading the HDMI input timing (D-007).
//!
//! The interface belongs to the same USB device as the camera, so it is found by the port the
//! camera sits on: both carry the same `locationID`, which matters when two identical sticks
//! are plugged in. It is opened only for as long as one reading takes. Only a [`ReadRequest`]
//! can be sent, and that type cannot hold a write command.

use capture_core::UsbLocation;
use signal_probe::{ProbeError, REQUEST_BYTES, ReadRequest, RegisterChannel};

use crate::ffi::{CFRelease, CfObject};
use crate::io_registry::{Service, services_of_class};

/// `kIOHIDReportTypeFeature`.
const FEATURE_REPORT: u32 = 2;
/// `kIOHIDOptionsTypeNone`: open the device without taking it away from other programs.
const NO_OPTIONS: u32 = 0;
/// `kIOReturnSuccess`.
const IO_RETURN_SUCCESS: i32 = 0;
/// A reply must reach past its second word: report id, command, address and four bytes.
const SHORTEST_REPLY_BYTES: isize = 8;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDDeviceCreate(allocator: CfObject, service: u32) -> CfObject;
    fn IOHIDDeviceOpen(device: CfObject, options: u32) -> i32;
    fn IOHIDDeviceClose(device: CfObject, options: u32) -> i32;
    fn IOHIDDeviceSetReport(
        device: CfObject,
        report_type: u32,
        report_id: isize,
        report: *const u8,
        report_length: isize,
    ) -> i32;
    fn IOHIDDeviceGetReport(
        device: CfObject,
        report_type: u32,
        report_id: isize,
        report: *mut u8,
        report_length: *mut isize,
    ) -> i32;
}

/// An open factory interface.
pub struct HidChannel {
    /// An open `IOHIDDeviceRef` that this value owns. The raw pointer keeps the type on the
    /// thread that opened it.
    device: CfObject,
}

impl HidChannel {
    /// Opens the factory interface of the stick whose camera is `video_device_unique_id` (an
    /// `AVFoundation` id of a USB camera). `None` if there is none, if its reports are not
    /// the size the reader was tested with, or if macOS refuses to open it. Blocks briefly,
    /// so call it from a background thread.
    pub fn open(video_device_unique_id: &str) -> Option<Self> {
        let location = UsbLocation::from_unique_id(video_device_unique_id)?;
        let interface = services_of_class(c"IOHIDDevice")
            .into_iter()
            .find(|service| is_part_of(service, location) && is_factory_interface(service))?;
        open_interface(&interface)
    }
}

impl Drop for HidChannel {
    fn drop(&mut self) {
        // SAFETY: `device` was opened in `open_interface` and is closed only here. A failure
        // to close leaves nothing to do.
        unsafe { IOHIDDeviceClose(self.device, NO_OPTIONS) };
        // SAFETY: we own the reference from `IOHIDDeviceCreate` and release it once.
        unsafe { CFRelease(self.device) };
    }
}

/// Whether the HID interface `service` belongs to the stick at `location`: same port, vendor
/// and product.
fn is_part_of(service: &Service, location: UsbLocation) -> bool {
    service.number("LocationID") == Some(i64::from(location.location_id))
        && service.number("VendorID") == Some(i64::from(location.vendor_id))
        && service.number("ProductID") == Some(i64::from(location.product_id))
}

/// Whether the interface describes itself as the factory interface that was tested. Reads
/// what macOS already holds from the descriptor; nothing is sent to the device.
fn is_factory_interface(service: &Service) -> bool {
    let number = |key| service.number(key).and_then(|value| u32::try_from(value).ok());
    let usage_page = number("PrimaryUsagePage");
    let usage = number("PrimaryUsage");
    let feature_report_bytes = number("MaxFeatureReportSize");
    let is_match = match (usage_page, usage, feature_report_bytes) {
        (Some(page), Some(usage), Some(bytes)) => {
            signal_probe::is_factory_interface(page, usage, bytes)
        }
        _ => false,
    };
    tracing::debug!(?usage_page, ?usage, ?feature_report_bytes, is_match, "HID interface");
    is_match
}

/// Opens a HID interface for feature reports, shared with other programs.
fn open_interface(service: &Service) -> Option<HidChannel> {
    // SAFETY: `service` is a live registry entry; a null allocator means the default one.
    let device = unsafe { IOHIDDeviceCreate(std::ptr::null(), service.raw()) };
    if device.is_null() {
        return None;
    }
    // SAFETY: `device` was just created and is alive.
    let status = unsafe { IOHIDDeviceOpen(device, NO_OPTIONS) };
    if status != IO_RETURN_SUCCESS {
        tracing::warn!(status = format!("{status:#010x}"), "cannot open the HID device");
        // SAFETY: created above, never opened, released once.
        unsafe { CFRelease(device) };
        return None;
    }
    Some(HidChannel { device })
}

impl RegisterChannel for HidChannel {
    fn exchange(&mut self, request: &ReadRequest) -> Result<[u8; REQUEST_BYTES], ProbeError> {
        // Report 1 is as long as a request. Unlike Windows, IOKit sends exactly this much.
        let report_id = isize::from(request.bytes()[0]);
        let mut length = REQUEST_BYTES.cast_signed();
        // SAFETY: `request.bytes()` is a live buffer of `length` bytes, starting with the
        // report id as IOKit expects for numbered reports; the call is synchronous.
        let status = unsafe {
            IOHIDDeviceSetReport(
                self.device,
                FEATURE_REPORT,
                report_id,
                request.bytes().as_ptr(),
                length,
            )
        };
        check(status)?;
        let mut reply = [0_u8; REQUEST_BYTES];
        // The first byte names the report to fetch.
        reply[0] = request.bytes()[0];
        // SAFETY: `reply` holds `length` bytes, the function writes at most that many and
        // stores the number written in `length`.
        let status = unsafe {
            IOHIDDeviceGetReport(
                self.device,
                FEATURE_REPORT,
                report_id,
                reply.as_mut_ptr(),
                &raw mut length,
            )
        };
        check(status)?;
        if length < SHORTEST_REPLY_BYTES {
            return Err(ProbeError::Channel(format!("the reply was only {length} bytes")));
        }
        Ok(reply)
    }
}

/// An `IOReturn` as a probe result.
fn check(status: i32) -> Result<(), ProbeError> {
    if status == IO_RETURN_SUCCESS {
        return Ok(());
    }
    Err(ProbeError::Channel(format!("IOKit error {status:#010x}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_that_is_not_a_plugged_in_usb_device_has_no_channel() {
        assert!(HidChannel::open("dev.portacap.fake-device").is_none());
        assert!(HidChannel::open("6C707041-05AC-0010-0008-000000000001").is_none());
        assert!(HidChannel::open("0xdeadbeef12345678").is_none());
    }

    /// Run by hand with the tested capture stick plugged in. Reads the HDMI input, which
    /// sends only the read command:
    /// `PORTACAP_STICK_ID=<unique id> cargo test -p capture-macos -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the 345f:2133 stick and its unique id in PORTACAP_STICK_ID"]
    fn reads_the_input_timing_of_a_real_stick() {
        let unique_id = std::env::var("PORTACAP_STICK_ID").expect("PORTACAP_STICK_ID");
        let location = UsbLocation::from_unique_id(&unique_id).expect("a USB camera id");
        let ids =
            capture_core::UsbIds { vendor_id: location.vendor_id, product_id: location.product_id };
        let mut channel = HidChannel::open(&unique_id).expect("the factory interface opens");
        let timing = signal_probe::read_input_timing(Some(ids), &mut channel);
        eprintln!("input timing: {timing:?}");
        assert!(timing.is_ok());
    }
}
