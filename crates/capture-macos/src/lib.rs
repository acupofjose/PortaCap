//! AVFoundation capture for PortaCap.
//!
//! This is the only crate (besides the small GPUI bridge in the app) that
//! talks to Apple frameworks, so it is the only place with `unsafe`. Every
//! public function here is safe: the Objective-C and C calls are wrapped in
//! small functions with `// SAFETY:` notes.
//!
//! Threads:
//! - Device listing and session start block for 100–500 ms while macOS
//!   talks to the hardware. Apple says never to do this on the main thread,
//!   so callers run them on a background executor.
//! - Each capture session lives on its own thread, which owns every
//!   Objective-C object of that session. Other threads only talk to it
//!   through a stop channel.
//! - Frames arrive on a serial dispatch queue and go into a one-slot mailbox.

#![cfg(target_os = "macos")]
// The objc2 framework crates mark some methods `unsafe` and others safe, and
// this changes between releases as methods are audited. We keep an `unsafe`
// block (with its SAFETY note) around every framework call either way, so
// an upgrade that marks a method safe does not break the build.
#![allow(unused_unsafe)]

mod apple_strings;
mod discovery;
mod display_awake;
mod ffi;
mod format_query;
mod hid_channel;
mod hotplug;
mod io_registry;
mod permissions;
mod pixel_buffer;
mod pointer;
mod sample_delegate;
mod session;
mod synthetic;
mod system_info;
mod usb_speed;

pub use capture_core::{AccessState, CaptureRequest, StartReport, WakeUi};
pub use capture_core::{FAKE_DEVICE_ID, fake_device, fake_device_modes, fake_devices};
pub use discovery::{find_video_device_modes, list_video_devices};
pub use display_awake::DisplayAwake;
pub use hid_channel::HidChannel;
pub use hotplug::HotplugWatcher;
pub use permissions::{camera_access, microphone_access, request_camera_and_microphone};
pub use pixel_buffer::PixelBuffer;
pub use pointer::hide_pointer_until_mouse_moves;
pub use session::{RunningCapture, start_capture};
pub use synthetic::start_fake_capture;
pub use system_info::macos_version;
pub use usb_speed::read_usb_speed;

/// One captured frame, ready to draw: a GPU-ready `CVPixelBuffer` (cloning only bumps a
/// reference count) and the facts recorded when it arrived.
pub type CapturedFrame = capture_core::CapturedFrame<PixelBuffer>;

/// Where a capture source delivers its output.
pub type CaptureSinks = capture_core::CaptureSinks<PixelBuffer>;
