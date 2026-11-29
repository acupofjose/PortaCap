//! Runs one AVFoundation capture session on its own thread.
//!
//! The order of the setup steps matters on macOS (see spec §7.2):
//! add the input and output, lock the device, set the format and exact frame
//! duration, commit, *start running while still locked*, then unlock.
//! Unlocking before `startRunning` lets the session undo our format choice.

use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use capture_core::{
    CaptureError, CaptureRequest, FourCc, ModeChoice, NegotiationOutcome, StartReport,
    compare_requested_and_active,
};
use dispatch2::DispatchQueue;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_av_foundation::{
    AVCaptureDevice, AVCaptureDeviceInput, AVCaptureSession, AVCaptureVideoDataOutput,
};
use objc2_foundation::{NSDictionary, NSError, NSNumber, NSString, ns_string};

use crate::CaptureSinks;
use crate::discovery::find_device;
use crate::format_query::{active_mode, format_at, frame_rate_range_matching};
use crate::sample_delegate::VideoSampleDelegate;

/// Pixel format we ask AVFoundation to deliver. GPUI 0.2.2's `surface()`
/// draws only NV12 full range (`420f`), so AVFoundation converts YUY2 and
/// decodes MJPEG for us, on its own optimised path.
const OUTPUT_PIXEL_FORMAT: FourCc = FourCc::NV12_FULL_RANGE;

/// A running capture. Dropping it stops the session and waits for the
/// session thread to finish.
pub struct RunningCapture {
    stop_sender: mpsc::Sender<()>,
    session_thread: Option<JoinHandle<()>>,
}

impl RunningCapture {
    pub(crate) fn new(stop_sender: mpsc::Sender<()>, session_thread: JoinHandle<()>) -> Self {
        Self { stop_sender, session_thread: Some(session_thread) }
    }
}

impl Drop for RunningCapture {
    fn drop(&mut self) {
        // The thread may already be gone if setup failed; ignore send errors.
        let _ = self.stop_sender.send(());
        if let Some(thread) = self.session_thread.take()
            && thread.join().is_err()
        {
            tracing::error!("capture session thread panicked while stopping");
        }
    }
}

/// Starts capturing. Blocks until the device is configured (typically
/// 100–500 ms), so call it from a background thread.
///
/// # Errors
/// Returns an error if the device is gone, the mode or frame rate is not
/// offered, the device is locked by another app, or the session refuses the
/// input or output.
pub fn start_capture(
    request: CaptureRequest,
    sinks: CaptureSinks,
) -> Result<(RunningCapture, StartReport), CaptureError> {
    let (setup_sender, setup_receiver) = mpsc::sync_channel(1);
    let (stop_sender, stop_receiver) = mpsc::channel::<()>();

    let session_thread = thread::Builder::new()
        .name("portacap-capture-session".into())
        .spawn(move || {
            autoreleasepool(|_| match configure_and_start(&request, sinks) {
                Ok((live, report)) => {
                    let _ = setup_sender.send(Ok(report));
                    // Park until told to stop (or until the handle is dropped).
                    let _ = stop_receiver.recv();
                    // SAFETY: the session is configured and running.
                    unsafe { live.session.stopRunning() };
                }
                Err(error) => {
                    let _ = setup_sender.send(Err(error));
                }
            });
        })
        .map_err(|error| CaptureError::SessionSetupFailed { reason: error.to_string() })?;

    let report = setup_receiver.recv().map_err(|_| CaptureError::SessionSetupFailed {
        reason: "the capture thread stopped during setup".into(),
    })??;
    Ok((RunningCapture::new(stop_sender, session_thread), report))
}

/// Objects that must stay alive while the session runs.
struct LiveSession {
    session: Retained<AVCaptureSession>,
    // Held only to keep them alive: AVFoundation keeps weak references.
    _delegate: Retained<VideoSampleDelegate>,
    _queue: dispatch2::DispatchRetained<DispatchQueue>,
}

/// Opens the device, attaches our frame delegate and locks the requested format and
/// frame rate. Runs on the session thread; see the module header for why the order
/// of these steps matters.
fn configure_and_start(
    request: &CaptureRequest,
    sinks: CaptureSinks,
) -> Result<(LiveSession, StartReport), CaptureError> {
    let device = find_device(&request.device_unique_id).ok_or_else(|| {
        CaptureError::DeviceNotFound { unique_id: request.device_unique_id.clone() }
    })?;
    let mode_index = request.choice.mode.index;
    let format = format_at(&device, mode_index).ok_or(CaptureError::ModeNotFound { mode_index })?;
    let frame_rate_range =
        frame_rate_range_matching(&format, request.choice.frame_rate.min_frame_duration).ok_or(
            CaptureError::FrameDurationOutOfRange { requested_fps: request.choice.requested_fps() },
        )?;

    // SAFETY: a new, unconfigured session.
    let session = unsafe { AVCaptureSession::new() };
    // SAFETY: balanced by `commitConfiguration` below on every path that
    // starts the session; an abandoned session is simply dropped.
    unsafe { session.beginConfiguration() };
    #[cfg(target_os = "ios")]
    allow_camera_while_multitasking(&session);

    add_device_input(&session, &device)?;
    let queue = DispatchQueue::new("dev.portacap.video", None);
    let delegate = VideoSampleDelegate::new(sinks);
    add_video_output(&session, &delegate, &queue)?;

    // SAFETY: locking is required before changing the active format.
    unsafe { device.lockForConfiguration() }.map_err(|error| {
        CaptureError::ConfigurationLockFailed { reason: describe_error(&error) }
    })?;
    // SAFETY: the device is locked; `format` comes from this device's own
    // list and the durations from that format's own range, so AVFoundation
    // has no reason to throw.
    unsafe {
        device.setActiveFormat(&format);
        let duration = frame_rate_range.minFrameDuration();
        device.setActiveVideoMinFrameDuration(duration);
        device.setActiveVideoMaxFrameDuration(duration);
        session.commitConfiguration();
        session.startRunning();
        device.unlockForConfiguration();
    }

    let report = build_report(&device, &request.choice);
    tracing::info!(device = %request.device_unique_id, mode = %report.active_mode,
        fps = report.active_fps, outcome = ?report.outcome, "capture started");
    Ok((LiveSession { session, _delegate: delegate, _queue: queue }, report))
}

/// Adds the capture device as the session's input. Fails when another app holds it.
fn add_device_input(
    session: &AVCaptureSession,
    device: &AVCaptureDevice,
) -> Result<(), CaptureError> {
    // SAFETY: `device` is a live capture device.
    let input =
        unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(device) }.map_err(|error| {
            CaptureError::SessionSetupFailed {
                reason: format!("cannot open the device: {}", describe_error(&error)),
            }
        })?;
    // SAFETY: plain configuration calls inside begin/commitConfiguration.
    unsafe {
        if !session.canAddInput(&input) {
            return Err(CaptureError::SessionSetupFailed {
                reason: "the session refused the device input (is another app using it?)".into(),
            });
        }
        session.addInput(&input);
    }
    Ok(())
}

/// Adds an NV12 video output that hands every frame to `delegate` on `queue`.
fn add_video_output(
    session: &AVCaptureSession,
    delegate: &VideoSampleDelegate,
    queue: &DispatchQueue,
) -> Result<(), CaptureError> {
    // SAFETY: a new output object.
    let output = unsafe { AVCaptureVideoDataOutput::new() };
    let settings = output_video_settings();
    let delegate_object = ProtocolObject::from_ref(delegate);
    // SAFETY: plain configuration calls. `alwaysDiscardsLateVideoFrames` keeps
    // a queue depth of one at the end of the pipeline (Apple TN2445), which is
    // what we want for low latency. The delegate and queue outlive the session
    // because `LiveSession` holds them.
    unsafe {
        output.setAlwaysDiscardsLateVideoFrames(true);
        output.setVideoSettings(Some(&settings));
        output.setSampleBufferDelegate_queue(Some(delegate_object), Some(queue));
        if !session.canAddOutput(&output) {
            return Err(CaptureError::SessionSetupFailed {
                reason: "the session refused the video output".into(),
            });
        }
        session.addOutput(&output);
    }
    Ok(())
}

/// `{ kCVPixelBufferPixelFormatTypeKey: '420f', kCVPixelBufferIOSurfacePropertiesKey: {} }`.
///
/// The keys are written as their string values ("PixelFormatType",
/// "IOSurfaceProperties") because CoreVideo's CFString constants and
/// Foundation's NSString are the same objects underneath (toll-free bridged)
/// and comparing by value is how AVFoundation reads the dictionary.
/// IOSurface backing lets GPUI hand the frame to Metal without a copy.
fn output_video_settings() -> Retained<NSDictionary<NSString, AnyObject>> {
    let pixel_format = NSNumber::new_u32(OUTPUT_PIXEL_FORMAT.0);
    let io_surface_properties = NSDictionary::<NSString, AnyObject>::new();
    let pixel_format_value: &AnyObject = &pixel_format;
    let io_surface_value: &AnyObject = &io_surface_properties;
    NSDictionary::from_slices(
        &[ns_string!("PixelFormatType"), ns_string!("IOSurfaceProperties")],
        &[pixel_format_value, io_surface_value],
    )
}

/// The user-readable text of an `NSError`.
fn describe_error(error: &NSError) -> String {
    // SAFETY: plain property read on a live error object.
    unsafe { error.localizedDescription() }.to_string()
}

/// Compares what the device is really doing with what we asked for.
fn build_report(device: &AVCaptureDevice, requested: &ModeChoice) -> StartReport {
    match active_mode(device) {
        Some((active_mode, active_fps)) => {
            let outcome = compare_requested_and_active(requested, &active_mode, active_fps);
            StartReport { active_mode, active_fps, outcome }
        }
        None => StartReport {
            active_mode: requested.mode.clone(),
            active_fps: requested.requested_fps(),
            outcome: NegotiationOutcome::Substituted {
                requested: requested.mode.to_string(),
                actual: "unknown (the device did not report its active format)".into(),
            },
        },
    }
}

/// Keeps the picture running in Split View, Slide Over and Stage Manager. Without this iPadOS
/// interrupts the session as soon as another app shares the screen
/// (`videoDeviceNotAvailableWithMultipleForegroundApps`), and showing the console next to a
/// browser or chat is a normal way to use PortaCap. iPads without Stage Manager do not support
/// it; there the session is interrupted as before.
/// <https://developer.apple.com/documentation/avfoundation/accessing-the-camera-while-multitasking-on-ipad>
#[cfg(target_os = "ios")]
fn allow_camera_while_multitasking(session: &AVCaptureSession) {
    // SAFETY: plain property access on a session inside its configuration block, which is
    // where Apple asks for this property to be set.
    let is_supported = unsafe { session.isMultitaskingCameraAccessSupported() };
    if is_supported {
        // SAFETY: as above; only set when the session reports support.
        unsafe { session.setMultitaskingCameraAccessEnabled(true) };
    }
    tracing::info!(is_supported, "camera access while multitasking");
}
