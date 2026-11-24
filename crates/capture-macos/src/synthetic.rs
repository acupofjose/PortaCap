//! A fake capture device that produces real IOSurface-backed `CVPixelBuffer`s.
//!
//! Lets the whole app, including the GPU drawing path, run without hardware:
//! `PORTACAP_FAKE=normal` (or `30in60`, `black`, `disappear`).

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use capture_core::{
    CaptureDevice, CaptureError, FourCc, FrameDuration, FrameRateRange, FrameSample, ModeChoice,
    NegotiationOutcome, VideoMode, monotonic_micros,
};
use fake_capture::pattern::Nv12Planes;
use fake_capture::{FrameSchedule, Scenario, TestPattern};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSString, ns_string};

use crate::pixel_buffer::PixelBuffer;
use crate::session::{RunningCapture, StartReport};
use crate::{CaptureSinks, CapturedFrame, ffi};

/// The fake device's unique id. Never collides with a real AVFoundation id.
pub const FAKE_DEVICE_ID: &str = "dev.portacap.fake-device";

/// Delivery jitter, to keep the stats HUD honest.
const FAKE_JITTER: Duration = Duration::from_micros(400);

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

/// Starts the fake device in `scenario` with the chosen mode.
///
/// # Errors
/// Returns an error if the worker thread cannot be started.
pub fn start_fake_capture(
    scenario: Scenario,
    choice: &ModeChoice,
    sinks: CaptureSinks,
) -> Result<(RunningCapture, StartReport), CaptureError> {
    let (stop_sender, stop_receiver) = mpsc::channel::<()>();
    let width = choice.mode.width as usize;
    let height = choice.mode.height as usize;
    let fps = choice.requested_fps();
    let worker = thread::Builder::new()
        .name("portacap-fake-capture".into())
        .spawn(move || run_fake_device(scenario, width, height, fps, &sinks, &stop_receiver))
        .map_err(|error| CaptureError::SessionSetupFailed { reason: error.to_string() })?;
    let report = StartReport {
        active_mode: choice.mode.clone(),
        active_fps: fps,
        outcome: NegotiationOutcome::Exact,
    };
    Ok((RunningCapture::new(stop_sender, worker), report))
}

/// The fake device's frame loop: draws and delivers frames at `fps` until told to
/// stop, imitating the chosen scenario (black picture, repeats, unplug).
fn run_fake_device(
    scenario: Scenario,
    width: usize,
    height: usize,
    fps: f64,
    sinks: &CaptureSinks,
    stop_receiver: &mpsc::Receiver<()>,
) {
    let pattern = match scenario {
        Scenario::Black => TestPattern::new(width, height).black(),
        _ => TestPattern::new(width, height),
    };
    let mut schedule = FrameSchedule::new(fps, FAKE_JITTER);
    let started = Instant::now();
    let disappear_after = scenario.disappears_after_seconds().map(Duration::from_secs);

    let mut next_due = Instant::now();
    for frame_index in 0_u64.. {
        // Pace against an absolute deadline so the time spent drawing a frame and the
        // sleep overshoot do not add to the interval and drag the rate below target.
        next_due += schedule.next_delay();
        let now = Instant::now();
        if now.saturating_duration_since(next_due) > schedule.frame_interval() {
            // Drawing is slower than the target rate: skip the backlog, no catch-up burst.
            next_due = now;
        }
        // `recv_timeout` doubles as the frame pacing sleep and the stop check.
        match stop_receiver.recv_timeout(next_due.saturating_duration_since(now)) {
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        if disappear_after.is_some_and(|limit| started.elapsed() > limit) {
            tracing::info!("fake device: simulating an unplugged device");
            // Stay alive but silent, like a stick whose USB link dropped.
            let _ = stop_receiver.recv();
            return;
        }
        let picture_index = frame_index / scenario.repeat_count();
        let Some(buffer) = render_frame(&pattern, width, height, picture_index) else {
            tracing::error!("fake device: could not create a pixel buffer");
            return;
        };
        let arrival_micros = monotonic_micros();
        let luma = buffer.luma_summary();
        let sample =
            FrameSample { arrival_micros, is_blank: luma.is_blank, fingerprint: luma.fingerprint };
        sinks.deliver(CapturedFrame { buffer, sample });
    }
}

/// Creates a new IOSurface-backed NV12 buffer and draws the pattern into it.
/// A fresh buffer per frame means we never write into one GPUI still reads.
fn render_frame(
    pattern: &TestPattern,
    width: usize,
    height: usize,
    picture_index: u64,
) -> Option<PixelBuffer> {
    let buffer = create_nv12_buffer(width, height)?;
    let raw = buffer.as_raw();
    // SAFETY: `raw` is our own fresh buffer; the lock is released below.
    if unsafe { ffi::CVPixelBufferLockBaseAddress(raw, 0) } != ffi::CV_RETURN_SUCCESS {
        return None;
    }
    // SAFETY: while locked, each plane's base address is valid for
    // `bytes_per_row * plane_height` bytes, and nobody else can see this buffer yet.
    unsafe {
        let luma_stride = ffi::CVPixelBufferGetBytesPerRowOfPlane(raw, 0);
        let chroma_stride = ffi::CVPixelBufferGetBytesPerRowOfPlane(raw, 1);
        let luma_rows = ffi::CVPixelBufferGetHeightOfPlane(raw, 0);
        let chroma_rows = ffi::CVPixelBufferGetHeightOfPlane(raw, 1);
        let luma_base = ffi::CVPixelBufferGetBaseAddressOfPlane(raw, 0).cast::<u8>();
        let chroma_base = ffi::CVPixelBufferGetBaseAddressOfPlane(raw, 1).cast::<u8>();
        if !luma_base.is_null() && !chroma_base.is_null() {
            let mut planes = Nv12Planes {
                luma: std::slice::from_raw_parts_mut(luma_base, luma_stride * luma_rows),
                luma_stride,
                chroma: std::slice::from_raw_parts_mut(chroma_base, chroma_stride * chroma_rows),
                chroma_stride,
            };
            pattern.draw(picture_index, &mut planes);
        }
        ffi::CVPixelBufferUnlockBaseAddress(raw, 0);
    }
    Some(buffer)
}

/// A new, empty IOSurface-backed NV12 full-range pixel buffer, or `None` on failure.
fn create_nv12_buffer(width: usize, height: usize) -> Option<PixelBuffer> {
    // `{ kCVPixelBufferIOSurfacePropertiesKey: {} }` asks for IOSurface
    // backing, which GPUI's Metal path needs. NSDictionary and CFDictionary
    // are toll-free bridged, so the pointer can be passed as a CFDictionaryRef.
    let empty = NSDictionary::<NSString, AnyObject>::new();
    let empty_value: &AnyObject = &empty;
    let attributes = NSDictionary::<NSString, AnyObject>::from_slices(
        &[ns_string!("IOSurfaceProperties")],
        &[empty_value],
    );
    let attributes_pointer = std::ptr::from_ref(&*attributes).cast::<std::ffi::c_void>();
    let mut raw_buffer = std::ptr::null_mut();
    // SAFETY: valid size, format and attribute dictionary; on success
    // `raw_buffer` holds a +1 reference that `adopt_retained` takes over.
    let status = unsafe {
        ffi::CVPixelBufferCreate(
            std::ptr::null(),
            width,
            height,
            FourCc::NV12_FULL_RANGE.0,
            attributes_pointer,
            &raw mut raw_buffer,
        )
    };
    if status != ffi::CV_RETURN_SUCCESS {
        return None;
    }
    // SAFETY: `CVPixelBufferCreate` succeeded, so this is an owned +1 buffer.
    unsafe { PixelBuffer::adopt_retained(raw_buffer) }
}
