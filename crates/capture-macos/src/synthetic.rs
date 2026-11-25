//! The fake capture device on macOS: real IOSurface-backed `CVPixelBuffer`s.
//!
//! Lets the whole app, including the GPU drawing path, run without hardware:
//! `PORTACAP_FAKE=normal` (or `30in60`, `black`, `disappear`). The device list, modes and
//! frame timing are shared with other platforms (`capture_core::fake_device`,
//! `fake_capture::run_frame_loop`); only the drawing into pixel buffers lives here.

use std::sync::mpsc;
use std::thread;

use capture_core::{
    CaptureError, FourCc, FrameSample, ModeChoice, NegotiationOutcome, StartReport,
    monotonic_micros,
};
use fake_capture::pattern::Nv12Planes;
use fake_capture::{FrameTick, Scenario, TestPattern, run_frame_loop};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSString, ns_string};

use crate::pixel_buffer::PixelBuffer;
use crate::session::RunningCapture;
use crate::{CaptureSinks, CapturedFrame, ffi};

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

/// Draws and delivers the frames the shared loop asks for until told to stop.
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
    run_frame_loop(scenario, fps, stop_receiver, |tick| {
        let FrameTick::Picture(picture_index) = tick else {
            tracing::info!("fake device: simulating an unplugged device");
            return false;
        };
        let Some(buffer) = render_frame(&pattern, width, height, picture_index) else {
            tracing::error!("fake device: could not create a pixel buffer");
            return false;
        };
        let arrival_micros = monotonic_micros();
        let luma = buffer.luma_summary();
        let sample =
            FrameSample { arrival_micros, is_blank: luma.is_blank, fingerprint: luma.fingerprint };
        sinks.deliver(CapturedFrame { buffer, sample });
        true
    });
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
