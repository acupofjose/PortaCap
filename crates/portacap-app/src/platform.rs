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

use std::io;
use std::path::{Path, PathBuf};

use capture_core::{CaptureDevice, MakerThread, UsbSpeed, VendorTiming};
#[cfg(target_os = "windows")]
use capture_core::{InBetweenMaker, MakerError};
use nvidia_frame_generation::{GraphicsCard, InstallError, InstallProgress};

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
/// USB device's HID interface (D-021).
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

/// Whether `device` is a model whose HDMI input PortaCap reads: none on iPadOS (D-021).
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

/// Whether the device list offers the demo device next to real ones. On iPad, App Review and
/// anyone without a capture card can then see the app work (D-021).
pub const OFFERS_DEMO_DEVICE: bool = cfg!(target_os = "ios");

/// Whether frame generation can be offered: only the Windows video surface can mix two
/// pictures (D-020).
pub const CAN_MIX_PICTURES: bool = cfg!(target_os = "windows");

/// Whether `newer` shows something else than `earlier`, and is not just the source's repeat.
#[cfg(target_os = "windows")]
pub fn is_new_picture(earlier: &capture_core::Nv12Image, newer: &capture_core::Nv12Image) -> bool {
    newer.is_new_picture_after(earlier)
}

/// Frame generation is not offered on macOS, so nothing asks.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn is_new_picture(
    _earlier: &capture_macos::PixelBuffer,
    _newer: &capture_macos::PixelBuffer,
) -> bool {
    true
}

/// Starts NVIDIA frame generation on its own thread, with the libraries in `folder`. What is
/// wrong with the folder, the card or the runtime is reported by the thread's replies.
///
/// # Errors
/// Returns an error if the thread cannot be started.
#[cfg(target_os = "windows")]
pub fn start_nvidia_maker(folder: &Path) -> io::Result<MakerThread<CapturedFrame>> {
    let folder = folder.to_path_buf();
    MakerThread::start(move || NvidiaMaker::load(&folder))
}

/// NVIDIA frame generation is not offered on macOS.
///
/// # Errors
/// Always returns an error.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn start_nvidia_maker(_folder: &Path) -> io::Result<MakerThread<CapturedFrame>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Why `folder` cannot be the NVIDIA runtime folder, if files are missing from it.
#[cfg(target_os = "windows")]
pub fn nvidia_folder_problem(folder: &Path) -> Option<String> {
    let missing = nvidia_frame_generation::missing_libraries(folder);
    (!missing.is_empty()).then(|| format!("That folder has no {}", missing.join(", ")))
}

/// NVIDIA frame generation is not offered on macOS, so nothing asks.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn nvidia_folder_problem(_folder: &Path) -> Option<String> {
    None
}

/// The computer's graphics cards, to suggest the right NVIDIA download.
#[cfg(target_os = "windows")]
pub fn graphics_cards() -> Vec<GraphicsCard> {
    nvidia_frame_generation::graphics_cards()
}

/// NVIDIA frame generation is not offered on macOS, so no card is looked for.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn graphics_cards() -> Vec<GraphicsCard> {
    Vec::new()
}

/// The folder of NVIDIA libraries PortaCap downloaded into `download_folder` earlier.
#[cfg(target_os = "windows")]
pub fn downloaded_nvidia_runtime(download_folder: &Path) -> Option<PathBuf> {
    let package = &nvidia_frame_generation::RUNTIME_PACKAGE;
    nvidia_frame_generation::installed_library_folder(download_folder, package)
}

/// NVIDIA frame generation is not offered on macOS, so nothing is ever downloaded.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn downloaded_nvidia_runtime(_download_folder: &Path) -> Option<PathBuf> {
    None
}

/// Downloads NVIDIA's runtime into `download_folder` and returns the folder of libraries.
/// Blocks for as long as that takes: call it on a thread of its own.
///
/// # Errors
/// Returns why it stopped.
#[cfg(target_os = "windows")]
pub fn install_nvidia_runtime(
    download_folder: &Path,
    progress: &InstallProgress,
) -> Result<PathBuf, InstallError> {
    let package = &nvidia_frame_generation::RUNTIME_PACKAGE;
    nvidia_frame_generation::install_runtime(package, download_folder, progress)
}

/// NVIDIA frame generation is not offered on macOS.
///
/// # Errors
/// Always returns an error.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn install_nvidia_runtime(
    _download_folder: &Path,
    _progress: &InstallProgress,
) -> Result<PathBuf, InstallError> {
    Err(InstallError::Download("not offered on macOS".to_string()))
}

/// NVIDIA's frame generator working on captured frames.
#[cfg(target_os = "windows")]
struct NvidiaMaker(nvidia_frame_generation::FrameGenerator);

#[cfg(target_os = "windows")]
impl NvidiaMaker {
    fn load(folder: &Path) -> Result<Self, MakerError> {
        nvidia_frame_generation::FrameGenerator::load(folder)
            .map(Self)
            .map_err(|error| MakerError(error.to_string()))
    }
}

#[cfg(target_os = "windows")]
impl InBetweenMaker<CapturedFrame> for NvidiaMaker {
    fn make(
        &mut self,
        earlier: &CapturedFrame,
        newer: &CapturedFrame,
    ) -> Result<CapturedFrame, MakerError> {
        let (before, after) = (&earlier.buffer, &newer.buffer);
        let is_same_shape = (before.width(), before.height(), before.colour_range())
            == (after.width(), after.height(), after.colour_range());
        // Across a change of video mode nothing lies between, and that is no failure.
        if !is_same_shape {
            return Ok(newer.clone());
        }
        let buffer =
            self.0.picture_between(before, after).map_err(|error| MakerError(error.to_string()))?;
        Ok(CapturedFrame { buffer, sample: newer.sample })
    }
}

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

/// Names of the audio inputs the system offers.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn audio_input_names() -> Vec<String> {
    audio_passthrough::input_device_names()
}

/// Names of the audio inputs the audio session offers. cpal lists only "Default Device" on
/// iPadOS, and the session lists inputs only once it is set up to record, so it is set up
/// first; if that fails, the list is empty and the reason is logged.
#[cfg(target_os = "ios")]
pub fn audio_input_names() -> Vec<String> {
    if let Err(error) = capture_macos::configure_audio_session() {
        tracing::warn!(%error, "audio session not available");
        return Vec::new();
    }
    let ports = capture_macos::audio_input_ports();
    tracing::debug!(?ports, "audio inputs");
    ports.into_iter().map(|port| port.name).collect()
}

/// Watches the audio session for interruptions and route changes. Only iPadOS has one; the
/// desktop's streams follow device changes by themselves, so nothing is watched there.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub struct AudioSessionWatcher;

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl AudioSessionWatcher {
    /// Does nothing: `on_restart_needed` is never called on the desktop.
    pub fn start(_on_restart_needed: impl Fn() + Send + Sync + 'static) -> Self {
        Self
    }
}

/// Watches the iPad's audio session and calls `on_restart_needed` when the sound streams have
/// to be opened again: after an interruption, a route change or a media server restart.
#[cfg(target_os = "ios")]
pub struct AudioSessionWatcher {
    /// Keeps the observers registered while the watcher lives.
    _observers: capture_macos::AudioSessionWatcher,
}

#[cfg(target_os = "ios")]
impl AudioSessionWatcher {
    /// Starts watching. `on_restart_needed` may run on any thread: keep it short.
    pub fn start(on_restart_needed: impl Fn() + Send + Sync + 'static) -> Self {
        let observers = capture_macos::AudioSessionWatcher::start(move |change| {
            if change.needs_restart() {
                on_restart_needed();
            }
        });
        Self { _observers: observers }
    }
}

/// Gets the system ready to play sound from `input` (or from the test tone when `None`).
/// Nothing to do on the desktop, where audio-passthrough opens inputs by name.
///
/// # Errors
/// Never on the desktop.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[allow(
    clippy::unnecessary_wraps,
    reason = "the same signature as the iPadOS version, which can fail"
)]
pub fn prepare_audio(_input: Option<&str>) -> Result<(), String> {
    Ok(())
}

/// Sets up the iPad's audio session and makes `input` the input cpal records from.
///
/// # Errors
/// Returns the reason, worded for the user, if the session or the input is refused.
#[cfg(target_os = "ios")]
pub fn prepare_audio(input: Option<&str>) -> Result<(), String> {
    capture_macos::configure_audio_session().map_err(|error| error.to_string())?;
    match input {
        Some(name) => capture_macos::prefer_audio_input(name).map_err(|error| error.to_string()),
        None => Ok(()),
    }
}
