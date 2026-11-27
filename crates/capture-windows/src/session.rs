//! A running capture from a real device: one thread asks Media Foundation's source reader
//! for NV12 frames, one at a time, and delivers them to the app. How the answers and the
//! stop request reach that thread is described in `reader_callback.rs`.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use capture_core::{
    CaptureError, CaptureRequest, ColourRange, FrameSample, ModeChoice, NativeMediaType, Nv12Image,
    StartReport, VideoMode, compare_requested_and_active, native_type_for_choice,
};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFActivate, IMFMediaType, IMFSample, IMFSourceReaderCallback, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFCreateMediaType, MFMediaType_Video,
    MFVideoFormat_NV12,
};
use windows::core::Interface;

use crate::com_thread::ComThread;
use crate::discovery::find_activation;
use crate::media_types::{
    FIRST_VIDEO_STREAM, OpenedSource, describe_media_type, native_media_types,
};
use crate::reader_callback::{CaptureEvent, ReadAnswer, ReaderCallback, wait_for_flush};
use crate::running_capture::RunningCapture;
use crate::{CaptureSinks, CapturedFrame};

/// How long stopping waits for the reader to drop its waiting read. It normally takes a few
/// milliseconds; after this the device is released anyway.
const FLUSH_TIMEOUT: Duration = Duration::from_millis(500);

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
    let (event_sender, events) = mpsc::channel();
    let stop_sender = event_sender.clone();
    let thread = thread::Builder::new()
        .name("portacap-capture".into())
        .spawn(move || run_session(&request, &sinks, &setup_sender, event_sender, &events))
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
    // The thread may already have ended (an unplugged device); then nobody needs the request.
    let request_stop = move || {
        let _ = stop_sender.send(CaptureEvent::Stop);
    };
    Ok((RunningCapture::new(request_stop, thread), report))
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
    /// Which range the delivered samples use.
    colour_range: ColourRange,
}

/// What configuring the reader settled on.
struct Configuration {
    /// The native type chosen for the device.
    native: NativeMediaType,
    /// See [`Session::plane_rows`].
    plane_rows: usize,
    /// See [`Session::colour_range`].
    colour_range: ColourRange,
}

impl Session {
    /// Asks for the next frame; the answer arrives as a [`CaptureEvent::Read`]. Returns
    /// `false` if the reader refuses.
    fn request_frame(&self) -> bool {
        // SAFETY: the reader is live and asynchronous, so every out pointer must be null.
        let result =
            unsafe { self.opened.reader.ReadSample(FIRST_VIDEO_STREAM, 0, None, None, None, None) };
        result.inspect_err(|error| tracing::warn!(%error, "cannot ask for the next frame")).is_ok()
    }

    /// Drops the waiting read, then releases the device.
    fn close(self, events: &mpsc::Receiver<CaptureEvent>) {
        // SAFETY: the reader is live; flushing is allowed while a read is waiting.
        match unsafe { self.opened.reader.Flush(FIRST_VIDEO_STREAM) } {
            Ok(()) if wait_for_flush(events, FLUSH_TIMEOUT) => {}
            Ok(()) => tracing::warn!("the capture device did not finish stopping in time"),
            Err(error) => tracing::debug!(%error, "could not flush the capture stream"),
        }
        self.opened.shut_down(&self.activation);
    }
}

/// The capture thread: sets up, reports, reads frames until told to stop, then releases the
/// device.
fn run_session(
    request: &CaptureRequest,
    sinks: &CaptureSinks,
    setup_sender: &mpsc::SyncSender<Result<StartReport, CaptureError>>,
    event_sender: mpsc::Sender<CaptureEvent>,
    events: &mpsc::Receiver<CaptureEvent>,
) {
    // Declared first so it drops last, after every Media Foundation object.
    let _com = match ComThread::enter() {
        Ok(com) => com,
        Err(error) => {
            let _ = setup_sender.send(Err(error));
            return;
        }
    };
    let callback = ReaderCallback::create(event_sender);
    let (session, report) = match set_up(request, &callback) {
        Ok(ready) => ready,
        Err(error) => {
            let _ = setup_sender.send(Err(error));
            return;
        }
    };
    tracing::info!(
        device = %request.device_unique_id,
        mode = %report.active_mode,
        fps = report.active_fps,
        colour_range = ?session.colour_range,
        "capture started"
    );
    let _ = setup_sender.send(Ok(report));
    read_frames(&session, sinks, events);
    session.close(events);
    tracing::info!(device = %request.device_unique_id, "capture stopped");
}

/// Opens the device, selects the chosen native type and asks the reader for NV12.
fn set_up(
    request: &CaptureRequest,
    callback: &IMFSourceReaderCallback,
) -> Result<(Session, StartReport), CaptureError> {
    let activation = find_activation(&request.device_unique_id)?.ok_or_else(|| {
        CaptureError::DeviceNotFound { unique_id: request.device_unique_id.clone() }
    })?;
    let opened = OpenedSource::open(&activation, Some(callback))?;
    let configured = configure(&opened, &request.choice);
    let Configuration { native, plane_rows, colour_range } = match configured {
        Ok(configured) => configured,
        Err(error) => {
            opened.shut_down(&activation);
            return Err(error);
        }
    };
    let active_mode = streaming_mode(&opened, &request.choice.mode);
    // The reader delivers at the requested rate, whatever the device streams.
    let active_fps = native.fps().unwrap_or_default();
    let outcome = compare_requested_and_active(&request.choice, &active_mode, active_fps);
    let report = StartReport { active_mode, active_fps, outcome };
    let width = request.choice.mode.width as usize;
    let height = request.choice.mode.height as usize;
    let session = Session { activation, opened, width, height, plane_rows, colour_range };
    Ok((session, report))
}

/// The mode the device really streams, so a format Media Foundation swapped in on its own is
/// shown rather than hidden behind the converted output.
fn streaming_mode(opened: &OpenedSource, requested: &VideoMode) -> VideoMode {
    let Some(streaming) = opened.streaming_media_type() else { return requested.clone() };
    let active = streaming.as_active_mode(requested);
    if active != *requested {
        tracing::warn!(
            requested = %requested.pixel_format,
            streaming = %active.pixel_format,
            width = active.width,
            height = active.height,
            "the device streams another format than the chosen one"
        );
    }
    active
}

/// Selects the device format for `choice` and sets NV12 output.
fn configure(opened: &OpenedSource, choice: &ModeChoice) -> Result<Configuration, CaptureError> {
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
    // SAFETY: `current` is live; a missing key returns an error.
    let nominal_range = unsafe { current.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE) }.ok();
    let colour_range = ColourRange::from_media_foundation(nominal_range, native.pixel_format);
    Ok(Configuration { native, plane_rows: plane_rows as usize, colour_range })
}

/// An NV12 output type with the device type's size and rate.
///
/// It deliberately names no colour range (`MF_MT_VIDEO_NOMINAL_RANGE`). Asking for full range
/// from a video-range NV12 device made Media Foundation silently switch the device to its
/// full-range MJPEG format at twice the rate and decode that (seen on an MS2130). Without a
/// range, raw NV12 passes through untouched and the reader reports which range it delivers.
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
        Ok(output)
    }
}

/// Reads and delivers frames until a stop request, the end of the stream, or an error (an
/// unplugged device ends with an error; hot-plug tells the app).
fn read_frames(session: &Session, sinks: &CaptureSinks, events: &mpsc::Receiver<CaptureEvent>) {
    if !session.request_frame() {
        return;
    }
    for event in events {
        match event {
            CaptureEvent::Stop => return,
            CaptureEvent::Flushed => {}
            CaptureEvent::Read(answer) => {
                if !handle_answer(session, sinks, answer) || !session.request_frame() {
                    return;
                }
            }
        }
    }
}

/// Delivers the frame in `answer`, if it has one. Returns `false` when the stream is over.
fn handle_answer(session: &Session, sinks: &CaptureSinks, answer: ReadAnswer) -> bool {
    if let Err(error) = answer.status.ok() {
        tracing::warn!(%error, "capture stopped reading frames");
        return false;
    }
    let stream_ended = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 | MF_SOURCE_READERF_ERROR.0 as u32;
    if answer.flags & stream_ended != 0 {
        tracing::warn!(flags = answer.flags, "capture stream ended");
        return false;
    }
    // An answer without a sample marks a gap in the stream; just ask again.
    let Some(sample) = answer.sample else { return true };
    let Some(buffer) = copy_frame(&sample.0, session) else { return true };
    let luma = buffer.luma_summary();
    let sample = FrameSample {
        arrival_micros: answer.arrival_micros,
        is_blank: luma.is_blank,
        fingerprint: luma.fingerprint,
    };
    sinks.deliver(CapturedFrame { buffer, sample });
    true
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
        .map(|image| image.with_colour_range(session.colour_range))
}
