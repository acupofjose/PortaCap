//! The capture backend for the system the app was built for, under one set of names.
//!
//! `capture-macos` (AVFoundation) and `capture-windows` offer the same functions and types,
//! so the rest of the app writes `platform::start_capture` and compiles on both. The one
//! place that still differs is drawing a frame (`video_view.rs`): on macOS the frame is a
//! `CVPixelBuffer` handed to the GPU as it is; on Windows it is NV12 bytes drawn as an image.

#[cfg(target_os = "macos")]
pub use capture_macos::*;
#[cfg(target_os = "windows")]
pub use capture_windows::*;

/// The operating system and its version, for the About window and bug reports.
#[cfg(target_os = "macos")]
pub fn system_description() -> String {
    format!("macOS {}", capture_macos::macos_version())
}

/// The operating system, for the About window and bug reports.
#[cfg(target_os = "windows")]
pub fn system_description() -> String {
    "Windows".to_string()
}
