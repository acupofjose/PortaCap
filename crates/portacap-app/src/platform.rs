//! The capture backend for the system the app was built for, under one set of names.
//!
//! `capture-macos` (AVFoundation) and `capture-windows` offer the same functions and types,
//! so the rest of the app writes `platform::start_capture` and compiles on both. The frame
//! type differs (a `CVPixelBuffer` on macOS, NV12 bytes in memory on Windows);
//! `frame_bridge.rs` hands either one to GPUI's video surface.

#[cfg(target_os = "macos")]
pub use capture_macos::*;
#[cfg(target_os = "windows")]
pub use capture_windows::*;

use capture_core::{CaptureDevice, UsbSpeed, VendorTiming};

/// The HDMI input timing of `device`, read through its chip's factory HID interface, if the
/// model is on `signal-probe`'s tested list and the reading makes sense. Blocks for the HID
/// transfers, so call it from a background thread.
#[cfg(target_os = "windows")]
pub fn read_hdmi_input(device: &CaptureDevice) -> Option<VendorTiming> {
    if !is_hdmi_input_readable(device) {
        return None;
    }
    let mut channel = capture_windows::HidChannel::open(&device.unique_id)?;
    signal_probe::read_input_timing(device.usb_ids, &mut channel)
        .inspect_err(|error| tracing::debug!(%error, "no HDMI input timing"))
        .ok()
}

/// Reading the HDMI input is not written for macOS, so nothing is sent to the device.
#[cfg(target_os = "macos")]
pub fn read_hdmi_input(_device: &CaptureDevice) -> Option<VendorTiming> {
    None
}

/// Whether `device` is a model whose HDMI input PortaCap reads.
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

/// The USB link speed of the capture device `device_unique_id`, if it is a USB device the
/// system can find. This takes the place of the backends' own functions of the same name,
/// whose arguments differ.
#[cfg(target_os = "windows")]
pub fn read_usb_speed(device_unique_id: &str) -> Option<UsbSpeed> {
    capture_windows::read_usb_speed(device_unique_id)
}

/// Whether a hidden pointer has to be asked for again and again. Windows shows it whenever
/// something asks the window which cursor to use, which can happen without the mouse moving;
/// GPUI then answers with the arrow, because it does not know the app hid it.
pub const MUST_REPEAT_POINTER_HIDING: bool = cfg!(target_os = "windows");

/// Whether frame generation can be offered: only the Windows video surface can mix two
/// pictures (D-020).
pub const CAN_MIX_PICTURES: bool = cfg!(target_os = "windows");

/// Whether `newer` shows something else than `earlier`, and is not just the source's repeat.
#[cfg(target_os = "windows")]
pub fn is_new_picture(earlier: &capture_core::Nv12Image, newer: &capture_core::Nv12Image) -> bool {
    newer.is_new_picture_after(earlier)
}

/// Frame generation is not offered on macOS, so nothing asks.
#[cfg(target_os = "macos")]
pub fn is_new_picture(
    _earlier: &capture_macos::PixelBuffer,
    _newer: &capture_macos::PixelBuffer,
) -> bool {
    true
}

/// The operating system and its version, for the About window and bug reports.
#[cfg(target_os = "macos")]
pub fn system_description() -> String {
    format!("macOS {}", capture_macos::macos_version())
}

/// The operating system and its version, for the About window and bug reports.
#[cfg(target_os = "windows")]
pub fn system_description() -> String {
    format!("Windows {}", capture_windows::windows_version())
}
