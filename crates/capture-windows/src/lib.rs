//! Windows capture for PortaCap, through Media Foundation (D-018).
//!
//! The app talks to this crate through the same names as `capture-macos`, so its code is
//! shared. Real devices are listed and opened with Media Foundation's source reader, which
//! decodes MJPEG and converts YUY2 to NV12 for us; frames are copied into an
//! [`Nv12Image`] and land in the same mailbox as on macOS. The fake test device
//! (`PORTACAP_FAKE=normal`) works everywhere.
//!
//! All Windows API calls, and so all `unsafe` code, are in the modules built only on
//! Windows. Every `unsafe` block has a `// SAFETY:` note. On other systems this crate builds
//! with stand-ins (`elsewhere.rs`) so its portable parts are tested on any machine.
//!
//! Threads: device listing blocks while Windows talks to the hardware, so the app calls it
//! from a background thread. Each capture owns one thread, which owns its Media Foundation
//! objects; other threads only send it a stop message. The source reader runs
//! asynchronously, so that thread never waits inside Media Foundation (`reader_callback.rs`
//! says why).

#[cfg(target_os = "windows")]
mod com_thread;
#[cfg(target_os = "windows")]
mod console;
#[cfg(target_os = "windows")]
mod device_tree;
#[cfg(target_os = "windows")]
mod discovery;
#[cfg(target_os = "windows")]
mod display_awake;
#[cfg(not(target_os = "windows"))]
mod elsewhere;
#[cfg(target_os = "windows")]
mod frame_copy;
#[cfg(target_os = "windows")]
mod hid_channel;
#[cfg(target_os = "windows")]
mod hotplug;
#[cfg(target_os = "windows")]
mod media_types;
mod permissions;
#[cfg(target_os = "windows")]
mod pointer;
#[cfg(target_os = "windows")]
mod reader_callback;
mod running_capture;
#[cfg(target_os = "windows")]
mod session;
mod synthetic;
#[cfg(target_os = "windows")]
mod system_version;
#[cfg(target_os = "windows")]
mod usb_speed;
#[cfg(any(target_os = "windows", test))]
mod windows_release;

pub use capture_core::{AccessState, CaptureRequest, Nv12Image, StartReport, WakeUi};
pub use capture_core::{FAKE_DEVICE_ID, fake_device, fake_device_modes, fake_devices};
#[cfg(target_os = "windows")]
pub use console::attach_parent_console;
#[cfg(target_os = "windows")]
pub use discovery::{find_video_device_modes, list_video_devices};
#[cfg(target_os = "windows")]
pub use display_awake::DisplayAwake;
#[cfg(not(target_os = "windows"))]
pub use elsewhere::{
    DisplayAwake, HotplugWatcher, attach_parent_console, find_video_device_modes,
    hide_pointer_until_mouse_moves, list_video_devices, read_usb_speed, start_capture,
    windows_version,
};
#[cfg(target_os = "windows")]
pub use hid_channel::HidChannel;
#[cfg(target_os = "windows")]
pub use hotplug::HotplugWatcher;
pub use permissions::{camera_access, microphone_access, request_camera_and_microphone};
#[cfg(target_os = "windows")]
pub use pointer::hide_pointer_until_mouse_moves;
pub use running_capture::RunningCapture;
#[cfg(target_os = "windows")]
pub use session::start_capture;
pub use synthetic::start_fake_capture;
#[cfg(target_os = "windows")]
pub use system_version::windows_version;
#[cfg(target_os = "windows")]
pub use usb_speed::read_usb_speed;

/// One captured frame, ready to draw: an NV12 picture in memory (cloning only bumps a
/// reference count) and the facts recorded when it arrived.
pub type CapturedFrame = capture_core::CapturedFrame<Nv12Image>;

/// Where a capture source delivers its output.
pub type CaptureSinks = capture_core::CaptureSinks<Nv12Image>;
