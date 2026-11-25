//! The fake capture devices, as they appear in the device list, and the modes they offer.
//!
//! Every platform's fake backend uses these, so the app sees the same test devices on macOS
//! and Windows. The frames themselves come from the `fake-capture` crate.

use crate::{CaptureDevice, FourCc, FrameDuration, FrameRateRange, VideoMode};

/// The fake device's unique id. Never collides with a real device id.
pub const FAKE_DEVICE_ID: &str = "dev.portacap.fake-device";

/// The fake device, as it appears in the device list.
pub fn fake_device() -> CaptureDevice {
    CaptureDevice {
        unique_id: FAKE_DEVICE_ID.into(),
        model_id: "PortaCap Test Pattern".into(),
        name: "Test Pattern (no hardware)".into(),
        manufacturer: "PortaCap".into(),
        usb_ids: None,
    }
}

/// Two fake devices, so switching between devices can be tried without hardware.
/// They behave the same; only the names and ids differ.
pub fn fake_devices() -> Vec<CaptureDevice> {
    let second = CaptureDevice {
        unique_id: format!("{FAKE_DEVICE_ID}-b"),
        model_id: "PortaCap Test Pattern B".into(),
        name: "Second Test Pattern (no hardware)".into(),
        manufacturer: "PortaCap".into(),
        usb_ids: None,
    };
    vec![fake_device(), second]
}

/// Modes the fake device offers, shaped like a USB 3 capture stick.
pub fn fake_device_modes() -> Vec<VideoMode> {
    let fixed = |fps: f64| {
        let duration = FrameDuration { value: 1_000_000, timescale: (fps * 1_000_000.0) as i32 };
        FrameRateRange {
            min_fps: fps,
            max_fps: fps,
            min_frame_duration: duration,
            max_frame_duration: duration,
        }
    };
    let mode = |index, width, height, pixel_format, fps| VideoMode {
        index,
        width,
        height,
        pixel_format,
        frame_rate_ranges: vec![fixed(fps)],
    };
    vec![
        mode(0, 1920, 1080, FourCc::NV12_FULL_RANGE, 60.0),
        mode(1, 1280, 720, FourCc::NV12_FULL_RANGE, 60.0),
        mode(2, 1920, 1080, FourCc::MJPEG, 30.0),
    ]
}
