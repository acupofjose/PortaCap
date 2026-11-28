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

use std::io;
use std::path::{Path, PathBuf};

use capture_core::{CaptureDevice, MakerThread, UsbSpeed, VendorTiming};
#[cfg(target_os = "windows")]
use capture_core::{InBetweenMaker, MakerError};
use nvidia_frame_generation::{GraphicsCard, InstallError, InstallProgress};

/// The HDMI input timing of `device`, read through its chip's factory HID interface, if the
/// model is on `signal-probe`'s tested list and the reading makes sense. Blocks for the HID
/// transfers, so call it from a background thread.
pub fn read_hdmi_input(device: &CaptureDevice) -> Option<VendorTiming> {
    if !is_hdmi_input_readable(device) {
        return None;
    }
    let mut channel = HidChannel::open(&device.unique_id)?;
    signal_probe::read_input_timing(device.usb_ids, &mut channel)
        .inspect_err(|error| tracing::debug!(%error, "no HDMI input timing"))
        .ok()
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
#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
pub fn nvidia_folder_problem(_folder: &Path) -> Option<String> {
    None
}

/// The computer's graphics cards, to suggest the right NVIDIA download.
#[cfg(target_os = "windows")]
pub fn graphics_cards() -> Vec<GraphicsCard> {
    nvidia_frame_generation::graphics_cards()
}

/// NVIDIA frame generation is not offered on macOS, so no card is looked for.
#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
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
    format!("macOS {}", capture_macos::macos_version())
}

/// The operating system and its version, for the About window and bug reports.
#[cfg(target_os = "windows")]
pub fn system_description() -> String {
    format!("Windows {}", capture_windows::windows_version())
}
