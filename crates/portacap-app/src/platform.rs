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

use capture_core::UsbSpeed;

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
