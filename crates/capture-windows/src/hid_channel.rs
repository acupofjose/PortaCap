//! The capture chip's factory HID interface, for reading the HDMI input timing (D-007).
//!
//! The interface belongs to the same USB device as the camera, so it is found by walking the
//! device tree: the camera and the HID collection must hang off the same stick, which matters
//! when two identical sticks are plugged in. It is opened only for as long as one reading
//! takes. Only a [`ReadRequest`] can be sent, and that type cannot hold a write command.

use signal_probe::{FEATURE_REPORT_BYTES, ProbeError, REQUEST_BYTES, ReadRequest, RegisterChannel};
use windows::Win32::Devices::HumanInterfaceDevice::{
    GUID_DEVINTERFACE_HID, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetFeature,
    HidD_GetPreparsedData, HidD_SetFeature, HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::core::{Owned, PCWSTR};

use crate::device_tree::{DeviceNode, present_interface_paths};

/// The vendor-defined usage page of the factory interface.
const FACTORY_USAGE_PAGE: u16 = 0xFF00;
/// The usage of the factory interface on that page.
const FACTORY_USAGE: u16 = 0x0001;

/// An open factory interface.
pub struct HidChannel {
    handle: Owned<HANDLE>,
}

impl HidChannel {
    /// Opens the factory interface of the stick whose camera is `video_device_unique_id` (a
    /// camera interface path). `None` if there is none, or its reports are not the size the
    /// reader was tested with.
    pub fn open(video_device_unique_id: &str) -> Option<Self> {
        // The camera is one function of the stick; its parent is the stick itself.
        let stick = DeviceNode::of_interface(video_device_unique_id)?.parent()?;
        present_interface_paths(&GUID_DEVINTERFACE_HID)
            .into_iter()
            .filter(|path| is_part_of(path, stick))
            .filter_map(|path| open_interface(&path))
            .find(|handle| is_factory_interface(**handle))
            .map(|handle| Self { handle })
    }
}

/// Whether the HID collection at `path` belongs to `stick`: its parent is one of the stick's
/// USB functions, whose parent is the stick.
fn is_part_of(path: &[u16], stick: DeviceNode) -> bool {
    let text = String::from_utf16_lossy(path);
    DeviceNode::of_interface(text.trim_end_matches('\0'))
        .and_then(DeviceNode::parent)
        .and_then(DeviceNode::parent)
        == Some(stick)
}

/// Opens a HID interface for feature reports, shared with other programs.
fn open_interface(path: &[u16]) -> Option<Owned<HANDLE>> {
    // SAFETY: `path` is NUL-terminated (see `present_interface_paths`).
    let handle = unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };
    let handle =
        handle.inspect_err(|error| tracing::debug!(%error, "cannot open the HID device")).ok()?;
    // SAFETY: a new handle that nothing else closes.
    Some(unsafe { Owned::new(handle) })
}

/// Whether the interface describes itself as the factory interface that was tested. Asks
/// Windows, which answers from the descriptor it already holds.
fn is_factory_interface(handle: HANDLE) -> bool {
    capabilities(handle).is_some_and(|capabilities| {
        capabilities.UsagePage == FACTORY_USAGE_PAGE
            && capabilities.Usage == FACTORY_USAGE
            && usize::from(capabilities.FeatureReportByteLength) == FEATURE_REPORT_BYTES
    })
}

/// The report sizes and usage of an open HID interface.
fn capabilities(handle: HANDLE) -> Option<HIDP_CAPS> {
    let mut parsed = PHIDP_PREPARSED_DATA::default();
    // SAFETY: valid out pointer; the data is freed below.
    if !unsafe { HidD_GetPreparsedData(handle, &raw mut parsed) } {
        return None;
    }
    let mut capabilities = HIDP_CAPS::default();
    // SAFETY: `parsed` came from `HidD_GetPreparsedData` and is still alive.
    let status = unsafe { HidP_GetCaps(parsed, &raw mut capabilities) };
    // SAFETY: freed once, and not used afterwards. A failure leaves nothing to do.
    let _ = unsafe { HidD_FreePreparsedData(parsed) };
    (status == HIDP_STATUS_SUCCESS).then_some(capabilities)
}

impl RegisterChannel for HidChannel {
    fn exchange(&mut self, request: &ReadRequest) -> Result<[u8; REQUEST_BYTES], ProbeError> {
        let mut report = [0_u8; FEATURE_REPORT_BYTES];
        report[..REQUEST_BYTES].copy_from_slice(request.bytes());
        let length = FEATURE_REPORT_BYTES as u32;
        // SAFETY: `report` is a live buffer of `length` bytes; the call is synchronous.
        if !unsafe { HidD_SetFeature(*self.handle, report.as_ptr().cast(), length) } {
            return Err(last_error());
        }
        report.fill(0);
        // The first byte names the report to fetch.
        report[0] = request.bytes()[0];
        // SAFETY: as above; the function writes at most `length` bytes.
        if !unsafe { HidD_GetFeature(*self.handle, report.as_mut_ptr().cast(), length) } {
            return Err(last_error());
        }
        let mut reply = [0_u8; REQUEST_BYTES];
        reply.copy_from_slice(&report[..REQUEST_BYTES]);
        Ok(reply)
    }
}

/// The calling thread's last Windows error, as a probe error.
fn last_error() -> ProbeError {
    ProbeError::Channel(windows::core::Error::from_thread().to_string())
}
