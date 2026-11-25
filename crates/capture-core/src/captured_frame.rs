//! A captured frame and the places a capture backend delivers it.
//!
//! Every backend (AVFoundation on macOS, the Windows backend) hands frames to the app the
//! same way: the newest one into a one-slot mailbox for the UI, the timing of every one
//! into the cadence tracker, and a wake-up when the UI has something new to draw. Only the
//! image type differs, so it is a type parameter.

use std::sync::{Arc, Mutex};

use crate::{CadenceTracker, FrameMailbox, FrameSample};

/// One captured frame, ready to draw.
#[derive(Debug, Clone)]
pub struct CapturedFrame<Buffer> {
    /// The image. On macOS a GPU-ready `CVPixelBuffer`; elsewhere CPU bytes.
    pub buffer: Buffer,
    /// Timing and brightness facts recorded when it arrived.
    pub sample: FrameSample,
}

/// Wakes the UI. Called from the capture thread when the mailbox goes from empty to full,
/// so at most once per drawn frame.
pub type WakeUi = Arc<dyn Fn() + Send + Sync>;

/// Where a capture source delivers its output.
pub struct CaptureSinks<Buffer> {
    /// Newest frame for the UI.
    pub frames: FrameMailbox<CapturedFrame<Buffer>>,
    /// Timing of *every* frame, including ones the UI never drew.
    pub cadence: Arc<Mutex<CadenceTracker>>,
    /// Called when a new frame is waiting.
    pub wake_ui: WakeUi,
}

impl<Buffer> Clone for CaptureSinks<Buffer> {
    fn clone(&self) -> Self {
        Self {
            frames: self.frames.clone(),
            cadence: Arc::clone(&self.cadence),
            wake_ui: Arc::clone(&self.wake_ui),
        }
    }
}

impl<Buffer> CaptureSinks<Buffer> {
    /// Records `frame` and wakes the UI if it was idle.
    pub fn deliver(&self, frame: CapturedFrame<Buffer>) {
        if let Ok(mut cadence) = self.cadence.lock() {
            cadence.record_frame(frame.sample);
        }
        let picture = frame.sample.fingerprint;
        if self.frames.put(frame, picture) {
            (self.wake_ui)();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn frame(fingerprint: u64) -> CapturedFrame<()> {
        let sample = FrameSample { arrival_micros: 0, is_blank: false, fingerprint };
        CapturedFrame { buffer: (), sample }
    }

    #[test]
    fn the_ui_is_woken_once_until_it_takes_the_frame() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&wakes);
        let sinks = CaptureSinks {
            frames: FrameMailbox::new(),
            cadence: Arc::new(Mutex::new(CadenceTracker::default())),
            wake_ui: Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
        };
        sinks.deliver(frame(1));
        sinks.deliver(frame(2));
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        assert!(sinks.frames.take().is_some());
        sinks.deliver(frame(3));
        assert_eq!(wakes.load(Ordering::SeqCst), 2);
    }
}
