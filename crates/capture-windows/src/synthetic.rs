//! The fake capture device on Windows: the shared test pattern, kept in memory.

use std::sync::{Arc, mpsc};
use std::thread;

use capture_core::{
    CaptureError, FrameSample, ModeChoice, NegotiationOutcome, Nv12Image, StartReport,
    monotonic_micros,
};
use fake_capture::pattern::Nv12Planes;
use fake_capture::{FrameTick, Scenario, TestPattern, run_frame_loop};

use crate::running_capture::RunningCapture;
use crate::{CaptureSinks, CapturedFrame};

/// Starts the fake device in `scenario` with the chosen mode.
///
/// # Errors
/// Returns an error if the mode has an odd size, or the worker thread cannot be started.
pub fn start_fake_capture(
    scenario: Scenario,
    choice: &ModeChoice,
    sinks: CaptureSinks,
) -> Result<(RunningCapture, StartReport), CaptureError> {
    let width = choice.mode.width as usize;
    let height = choice.mode.height as usize;
    if render_frame(&TestPattern::new(width, height), width, height, 0).is_none() {
        let reason = format!("the test pattern cannot be drawn at {width}×{height}");
        return Err(CaptureError::SessionSetupFailed { reason });
    }
    let (stop_sender, stop_receiver) = mpsc::channel::<()>();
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
    // The worker may already be gone (the unplugged scenario); ignore send errors.
    let request_stop = move || {
        let _ = stop_sender.send(());
    };
    Ok((RunningCapture::new(request_stop, worker), report))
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
            tracing::error!("fake device: could not draw a frame");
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

/// Draws picture `picture_index` into a new NV12 image. A fresh image per frame means the
/// capture thread never writes into one the UI is still drawing.
fn render_frame(
    pattern: &TestPattern,
    width: usize,
    height: usize,
    picture_index: u64,
) -> Option<Nv12Image> {
    let mut bytes = vec![0_u8; Nv12Image::byte_length(width, height)];
    let (luma, chroma) = bytes.split_at_mut(width * height);
    let mut planes = Nv12Planes { luma, luma_stride: width, chroma, chroma_stride: width };
    pattern.draw(picture_index, &mut planes);
    Nv12Image::new(width, height, Arc::from(bytes))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use capture_core::{CadenceTracker, FrameMailbox, choose_mode};

    use super::*;

    #[test]
    fn the_fake_device_delivers_frames_until_dropped() {
        let modes = capture_core::fake_device_modes();
        let choice = choose_mode(&modes, &capture_core::NegotiationPreferences::default())
            .expect("the fake device offers a usable mode");
        let sinks = CaptureSinks {
            frames: FrameMailbox::new(),
            cadence: Arc::new(Mutex::new(CadenceTracker::default())),
            wake_ui: Arc::new(|| {}),
        };
        let frames = sinks.frames.clone();
        let (running, report) =
            start_fake_capture(Scenario::Normal, &choice, sinks).expect("fake capture starts");
        assert_eq!(report.outcome, NegotiationOutcome::Exact);
        let deadline = Instant::now() + Duration::from_secs(2);
        let frame = loop {
            if let Some(frame) = frames.take() {
                break frame;
            }
            assert!(Instant::now() < deadline, "no frame within 2 s");
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(frame.buffer.width(), choice.mode.width as usize);
        assert!(!frame.sample.is_blank);
        drop(running);
    }
}
