//! The capture backend for the system the app was built for, under one set of names.
//!
//! `capture-macos` (AVFoundation, also used on iPadOS) and `capture-windows` offer the same
//! functions and types, so the rest of the app writes `platform::start_capture` and compiles
//! on every system. What iPadOS cannot do (HID, USB link speed, pointer hiding) is answered
//! here with "unknown" or "nothing to do". The frame
//! type differs (a `CVPixelBuffer` on macOS, NV12 bytes in memory on Windows);
//! `frame_bridge.rs` hands either one to GPUI's video surface.

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use capture_macos::*;
#[cfg(target_os = "windows")]
pub use capture_windows::*;

use capture_core::{CaptureDevice, UsbSpeed, VendorTiming};

/// The HDMI input timing of `device`, read through its chip's factory HID interface, if the
/// model is on `signal-probe`'s tested list and the reading makes sense. Blocks for the HID
/// transfers, so call it from a background thread.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn read_hdmi_input(device: &CaptureDevice) -> Option<VendorTiming> {
    if !is_hdmi_input_readable(device) {
        return None;
    }
    let mut channel = HidChannel::open(&device.unique_id)?;
    signal_probe::read_input_timing(device.usb_ids, &mut channel)
        .inspect_err(|error| tracing::debug!(%error, "no HDMI input timing"))
        .ok()
}

/// The HDMI input timing of `device`: never known on iPadOS, which gives apps no access to a
/// USB device's HID interface (D-020).
#[cfg(target_os = "ios")]
pub fn read_hdmi_input(_device: &CaptureDevice) -> Option<VendorTiming> {
    None
}

/// Whether `device` is a model whose HDMI input PortaCap reads.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn is_hdmi_input_readable(device: &CaptureDevice) -> bool {
    matches!(
        signal_probe::supported_probe(device.usb_ids),
        signal_probe::ProbeSupport::Readable { .. }
    )
}

/// The USB link speed of the capture device `device_unique_id`, if it is a USB device the
/// system can find. This takes the place of the backends' own functions of the same name,
/// whose arguments differ.
#[cfg(target_os = "macos")]
pub fn read_usb_speed(device_unique_id: &str) -> Option<UsbSpeed> {
    capture_core::UsbLocation::from_unique_id(device_unique_id)
        .and_then(capture_macos::read_usb_speed)
}

/// Whether `device` is a model whose HDMI input PortaCap reads: none on iPadOS (D-020).
#[cfg(target_os = "ios")]
pub fn is_hdmi_input_readable(_device: &CaptureDevice) -> bool {
    false
}

/// The USB link speed of the capture device `device_unique_id`, if it is a USB device the
/// system can find. This takes the place of the backends' own functions of the same name,
/// whose arguments differ.
#[cfg(target_os = "windows")]
pub fn read_usb_speed(device_unique_id: &str) -> Option<UsbSpeed> {
    capture_windows::read_usb_speed(device_unique_id)
}

/// The USB link speed: never known on iPadOS, which has no IOKit registry for apps. The app
/// then guesses from the device's mode list, as it does for devices on other systems that the
/// registry does not describe.
#[cfg(target_os = "ios")]
pub fn read_usb_speed(_device_unique_id: &str) -> Option<UsbSpeed> {
    None
}

/// Nothing to do on iPadOS: touch has no pointer, and a trackpad's pointer fades out by itself
/// when it rests.
#[cfg(target_os = "ios")]
pub fn hide_pointer_until_mouse_moves() {}

/// Whether a hidden pointer has to be asked for again and again. Windows shows it whenever
/// something asks the window which cursor to use, which can happen without the mouse moving;
/// GPUI then answers with the arrow, because it does not know the app hid it.
pub const MUST_REPEAT_POINTER_HIDING: bool = cfg!(target_os = "windows");

/// The operating system and its version, for the About window and bug reports.
#[cfg(target_os = "macos")]
pub fn system_description() -> String {
    format!("macOS {}", capture_macos::os_version())
}

/// The operating system and its version, for the About window and bug reports.
#[cfg(target_os = "ios")]
pub fn system_description() -> String {
    format!("iPadOS {}", capture_macos::os_version())
}

/// The operating system and its version, for the About window and bug reports.
#[cfg(target_os = "windows")]
pub fn system_description() -> String {
    format!("Windows {}", capture_windows::windows_version())
}
