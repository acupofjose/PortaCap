//! The USB link speed of a capture device, asked of the hub it is plugged into.
//!
//! Windows has no "speed" property on a device. The hub driver knows it, so this walks up
//! the device tree from the camera interface until the parent is a USB hub, then asks that
//! hub about the port. Both requests are queries answered by the hub driver; nothing is sent
//! to the capture device and nothing is written (D-007). The method is the one Microsoft's
//! `USBView` sample uses:
//! <https://learn.microsoft.com/windows-hardware/drivers/usbcon/usb-3-0-driver-stack-faq>.

use std::mem::offset_of;

use capture_core::UsbSpeed;
use windows::Win32::Devices::Usb::{
    GUID_DEVINTERFACE_USB_HUB, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX,
    IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2, USB_NODE_CONNECTION_INFORMATION_EX,
    USB_NODE_CONNECTION_INFORMATION_EX_V2,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::{Owned, PCWSTR};

use crate::device_tree::DeviceNode;

/// Room for the connection information and the list of up to 30 pipes that follows it.
const CONNECTION_BUFFER_BYTES: usize = 512;
/// Size of the version 2 request, which is also the size of its answer.
const CONNECTION_V2_BYTES: usize = size_of::<USB_NODE_CONNECTION_INFORMATION_EX_V2>();
/// The `Usb300` bit of `SupportedUsbProtocols`: tells the hub we understand USB 3 answers.
const ASKS_ABOUT_USB_3: u32 = 1 << 2;

/// One port of a USB hub, where a device is plugged in.
struct HubPort {
    /// The hub's device interface path, NUL-terminated.
    hub_path: Vec<u16>,
    /// The port number, counted from 1.
    number: u32,
}

/// The link speed of the USB device behind `device_unique_id` (a camera interface path), or
/// `None` if it is not a USB device or Windows does not say.
pub fn read_usb_speed(device_unique_id: &str) -> Option<UsbSpeed> {
    let port = find_hub_port(DeviceNode::of_interface(device_unique_id)?)?;
    let hub = open_hub(&port.hub_path)?;
    let speed_code = port.speed_code(*hub)?;
    // Hubs report SuperSpeed devices as high speed in the first answer; only the second one
    // tells. It fails on USB 2 hubs, where the first answer is right.
    let link_flags = port.link_flags(*hub).unwrap_or(0);
    UsbSpeed::from_hub_report(speed_code, link_flags)
}

/// Walks up from `node` to the device that hangs directly on a hub. A capture stick is a
/// composite device, so the camera is one or more steps below it.
fn find_hub_port(node: DeviceNode) -> Option<HubPort> {
    let mut child = node;
    loop {
        let parent = child.parent()?;
        if let Some(hub_path) = parent.interface_path(&GUID_DEVINTERFACE_USB_HUB) {
            return Some(HubPort { hub_path, number: child.address()? });
        }
        child = parent;
    }
}

/// Opens a hub for queries. No read or write access is asked for.
fn open_hub(path: &[u16]) -> Option<Owned<HANDLE>> {
    // SAFETY: `path` is NUL-terminated (see `DeviceNode::interface_path`).
    let handle = unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };
    let handle = handle.inspect_err(|error| tracing::debug!(%error, "cannot open the hub")).ok()?;
    // SAFETY: a new handle that nothing else closes.
    Some(unsafe { Owned::new(handle) })
}

impl HubPort {
    /// The port's `USB_DEVICE_SPEED` number.
    fn speed_code(&self, hub: HANDLE) -> Option<u8> {
        let mut buffer = [0_u8; CONNECTION_BUFFER_BYTES];
        buffer[..4].copy_from_slice(&self.number.to_le_bytes());
        ask_hub(hub, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, &mut buffer)?;
        Some(buffer[offset_of!(USB_NODE_CONNECTION_INFORMATION_EX, Speed)])
    }

    /// The port's `USB_NODE_CONNECTION_INFORMATION_EX_V2_FLAGS`.
    fn link_flags(&self, hub: HANDLE) -> Option<u32> {
        let mut buffer = [0_u8; CONNECTION_V2_BYTES];
        let request = [self.number, CONNECTION_V2_BYTES as u32, ASKS_ABOUT_USB_3];
        let (words, _) = buffer.as_chunks_mut::<4>();
        for (bytes, value) in words.iter_mut().zip(request) {
            *bytes = value.to_le_bytes();
        }
        ask_hub(hub, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2, &mut buffer)?;
        let start = offset_of!(USB_NODE_CONNECTION_INFORMATION_EX_V2, Flags);
        let flags = buffer.get(start..start + 4)?;
        Some(u32::from_le_bytes(flags.try_into().ok()?))
    }
}

/// Sends one query to the hub driver. `buffer` holds the question and receives the answer.
fn ask_hub(hub: HANDLE, query: u32, buffer: &mut [u8]) -> Option<()> {
    let length = u32::try_from(buffer.len()).ok()?;
    let pointer = buffer.as_mut_ptr();
    let mut returned = 0_u32;
    // SAFETY: input and output are the same live buffer of `length` bytes, and the call is
    // synchronous (no overlapped structure), so nothing uses it afterwards.
    let result = unsafe {
        DeviceIoControl(
            hub,
            query,
            Some(pointer.cast_const().cast()),
            length,
            Some(pointer.cast()),
            length,
            Some(&raw mut returned),
            None,
        )
    };
    result.inspect_err(|error| tracing::debug!(%error, query, "the hub did not answer")).ok()
}
