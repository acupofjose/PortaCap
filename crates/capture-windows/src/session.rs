//! A running capture from a real device: one thread reads NV12 frames from Media
//! Foundation's source reader and delivers them to the app.

use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use capture_core::{
    CaptureError, CaptureRequest, FrameSample, ModeChoice, NativeMediaType, Nv12Image, StartReport,
    compare_requested_and_active, monotonic_micros, native_type_for_choice,
};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFActivate, IMFMediaSource, IMFMediaType, IMFSample, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFCreateMediaType, MFMediaType_Video,
    MFNominalRange_0_255, MFVideoFormat_NV12,
};
use windows::core::Interface;

use crate::com_thread::ComThread;
use crate::discovery::find_activation;
use crate::media_types::{
    FIRST_VIDEO_STREAM, OpenedSource, describe_media_type, native_media_types,
};
use crate::running_capture::RunningCapture;
use crate::{CaptureSinks, CapturedFrame};

/// The device's media source, handed to the thread that stops the capture.
struct StoppableSource(IMFMediaSource);

// SAFETY: Media Foundation media sources are free-threaded: their methods, `Shutdown`
// included, may be called from any thread (they live in the multithreaded apartment).
unsafe impl Send for StoppableSource {}

/// Starts capturing. Blocks until the device is configured, so call it from a background
/// thread.
///
/// # Errors
/// If the device is gone, blocked by the camera privacy setting, in use by another app, or
/// does not offer the chosen mode.
pub fn start_capture(
    request: CaptureRequest,
    sinks: CaptureSinks,
) -> Result<(RunningCapture, StartReport), CaptureError> {
    let (setup_sender, setup_receiver) = mpsc::sync_channel(1);
    let (stop_sender, stop_receiver) = mpsc::channel::<()>();
    let source_for_stop: Arc<Mutex<Option<StoppableSource>>> = Arc::default();
    let source_slot = Arc::clone(&source_for_stop);
    let thread = thread::Builder::new()
        .name("portacap-capture".into())
        .spawn(move || run_session(&request, &sinks, &setup_sender, &stop_receiver, &source_slot))
        .map_err(|error| CaptureError::SessionSetupFailed { reason: error.to_string() })?;
    let setup = setup_receiver.recv().unwrap_or_else(|_| {
        Err(CaptureError::SessionSetupFailed { reason: "the capture thread ended".into() })
    });
    let report = match setup {
        Ok(report) => report,
        Err(error) => {
            let _ = thread.join();
            return Err(error);
        }
    };
    // A blocked `ReadSample` returns once the source shuts down, so stopping never waits
    // for a frame that a silent device will not send.
    let stop_hook = Box::new(move || {
        let source = source_for_stop.lock().ok().and_then(|mut slot| slot.take());
        if let Some(StoppableSource(source)) = source {
            // SAFETY: the source is live (we hold a reference); see `StoppableSource`.
            let _ = unsafe { source.Shutdown() };
        }
    });
    Ok((RunningCapture::new(stop_sender, thread, Some(stop_hook)), report))
}

/// What the capture thread needs after setup: the device, and the frame layout.
struct Session {
    activation: IMFActivate,
    opened: OpenedSource,
    /// Picture size the app asked for.
    width: usize,
    height: usize,
    /// Rows in each buffer's luma plane; decoders may pad (1080 → 1088).
    plane_rows: usize,
}

/// The capture thread: sets up, reports, then reads frames until told to stop.
fn run_session(
    request: &CaptureRequest,
    sinks: &CaptureSinks,
    setup_sender: &mpsc::SyncSender<Result<StartReport, CaptureError>>,
    stop_receiver: &mpsc::Receiver<()>,
    source_for_stop: &Mutex<Option<StoppableSource>>,
) {
    let com = match ComThread::enter() {
        Ok(com) => com,
        Err(error) => {
            let _ = setup_sender.send(Err(error));
            return;
        }
    };
    let (session, report) = match set_up(request) {
        Ok(ready) => ready,
        Err(error) => {
            let _ = setup_sender.send(Err(error));
            return;
        }
    };
    if let Ok(mut slot) = source_for_stop.lock() {
        *slot = Some(StoppableSource(session.opened.source.clone()));
    }
    tracing::info!(device = %request.device_unique_id, mode = %report.active_mode, "capture started");
    let _ = setup_sender.send(Ok(report));
    read_frames(&session, sinks, stop_receiver);
    session.opened.shut_down(&session.activation);
    drop(com);
}

/// Opens the device, selects the chosen native type and asks the reader for NV12.
fn set_up(request: &CaptureRequest) -> Result<(Session, StartReport), CaptureError> {
    let activation = find_activation(&request.device_unique_id)?.ok_or_else(|| {
        CaptureError::DeviceNotFound { unique_id: request.device_unique_id.clone() }
    })?;
    let opened = OpenedSource::open(&activation)?;
    let configured = configure(&opened, &request.choice);
    let (native, plane_rows) = match configured {
        Ok(configured) => configured,
        Err(error) => {
            opened.shut_down(&activation);
            return Err(error);
        }
    };
    let active_fps = native.fps().unwrap_or_default();
    let report = StartReport {
        active_mode: request.choice.mode.clone(),
        active_fps,
        outcome: compare_requested_and_active(&request.choice, &request.choice.mode, active_fps),
    };
    let width = request.choice.mode.width as usize;
    let height = request.choice.mode.height as usize;
    Ok((Session { activation, opened, width, height, plane_rows }, report))
}

/// Selects the device format for `choice` and sets NV12 output. Returns the native type
/// and the luma plane's row count.
fn configure(
    opened: &OpenedSource,
    choice: &ModeChoice,
) -> Result<(NativeMediaType, usize), CaptureError> {
    let types = native_media_types(&opened.reader);
    let mode_not_found = || CaptureError::ModeNotFound { mode_index: choice.mode.index };
    let index = native_type_for_choice(&types, choice).ok_or_else(mode_not_found)?;
    let native =
        types.iter().find(|native| native.index == index).copied().ok_or_else(mode_not_found)?;
    let setup_failed =
        |error: windows::core::Error| CaptureError::SessionSetupFailed { reason: error.message() };
    // Setting a native type selects that format on the device itself (MJPEG or raw, size,
    // rate); the NV12 output type set next makes the reader decode or convert from it.
    // SAFETY: `reader` is live and `index` came from its own native type list.
    unsafe {
        let device_type =
            opened.reader.GetNativeMediaType(FIRST_VIDEO_STREAM, index).map_err(setup_failed)?;
        opened
            .reader
            .SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &device_type)
            .map_err(setup_failed)?;
        let output = nv12_output_type(&native).map_err(setup_failed)?;
        opened
            .reader
            .SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &output)
            .map_err(setup_failed)?;
    }
    // SAFETY: `reader` is live and its output type is set.
    let current =
        unsafe { opened.reader.GetCurrentMediaType(FIRST_VIDEO_STREAM) }.map_err(setup_failed)?;
    let plane_rows = describe_media_type(0, &current).map_or(native.height, |active| active.height);
    Ok((native, plane_rows as usize))
}

/// An NV12 output type with the device type's size and rate, full range (0-255) like the
/// macOS path, so blank detection and colours match.
fn nv12_output_type(native: &NativeMediaType) -> windows::core::Result<IMFMediaType> {
    let pack = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
    // SAFETY: a new, empty media type; every key below is a valid static.
    unsafe {
        let output = MFCreateMediaType()?;
        output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        output.SetUINT64(&MF_MT_FRAME_SIZE, pack(native.width, native.height))?;
        let rate = pack(native.frame_rate_numerator, native.frame_rate_denominator);
        output.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
        output.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_0_255.0 as u32)?;
        Ok(output)
    }
}

/// Reads and delivers frames until a stop message, the end of the stream, or an error
/// (an unplugged device ends with an error; hot-plug tells the app).
fn read_frames(session: &Session, sinks: &CaptureSinks, stop_receiver: &mpsc::Receiver<()>) {
    loop {
        if !matches!(stop_receiver.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        let mut flags = 0_u32;
        let mut sample: Option<IMFSample> = None;
        // SAFETY: valid out pointers; blocks until a frame, an error, or source shutdown.
        let result = unsafe {
            session.opened.reader.ReadSample(
                FIRST_VIDEO_STREAM,
                0,
                None,
                Some(&raw mut flags),
                None,
                Some(&raw mut sample),
            )
        };
        if let Err(error) = result {
            // Stopping shuts the source down, which ends a waiting read with an error.
            let is_stopping = !matches!(stop_receiver.try_recv(), Err(mpsc::TryRecvError::Empty));
            if !is_stopping {
                tracing::warn!(%error, "capture stopped reading frames");
            }
            return;
        }
        let stream_ended =
            MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 | MF_SOURCE_READERF_ERROR.0 as u32;
        if flags & stream_ended != 0 {
            tracing::warn!(flags, "capture stream ended");
            return;
        }
        let Some(sample) = sample else { continue };
        let arrival_micros = monotonic_micros();
        let Some(buffer) = copy_frame(&sample, session) else { continue };
        let luma = buffer.luma_summary();
        let sample =
            FrameSample { arrival_micros, is_blank: luma.is_blank, fingerprint: luma.fingerprint };
        sinks.deliver(CapturedFrame { buffer, sample });
    }
}

/// Copies the NV12 picture out of a Media Foundation sample.
fn copy_frame(sample: &IMFSample, session: &Session) -> Option<Nv12Image> {
    // SAFETY: `sample` is live; the result is a new reference to one contiguous buffer.
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }.ok()?;
    let buffer: IMF2DBuffer = buffer.cast().ok()?;
    let mut scanline: *mut u8 = std::ptr::null_mut();
    let mut pitch = 0_i32;
    // SAFETY: valid out pointers; unlocked below on every path.
    unsafe { buffer.Lock2D(&raw mut scanline, &raw mut pitch) }.ok()?;
    let image = locked_picture(&buffer, scanline, pitch, session);
    // SAFETY: balances the successful `Lock2D` above.
    let _ = unsafe { buffer.Unlock2D() };
    image
}

/// Reads the picture while `buffer` is locked.
fn locked_picture(
    buffer: &IMF2DBuffer,
    scanline: *mut u8,
    pitch: i32,
    session: &Session,
) -> Option<Nv12Image> {
    // NV12 is always top-down; a negative pitch would mean a bottom-up RGB buffer.
    let pitch = usize::try_from(pitch).ok().filter(|pitch| *pitch > 0)?;
    if scanline.is_null() {
        return None;
    }
    // SAFETY: the buffer is locked and live.
    let length = unsafe { buffer.GetContiguousLength() }.ok()?;
    // SAFETY: while locked, `scanline` points to the buffer's `length` readable bytes, and
    // nothing writes them. The slice does not outlive this function, which runs before the
    // unlock. `copy_from_strided` checks every row it reads lies inside the slice.
    let bytes = unsafe { std::slice::from_raw_parts(scanline.cast_const(), length as usize) };
    Nv12Image::copy_from_strided(session.width, session.height, pitch, session.plane_rows, bytes)
}
