//! What reaches the capture thread: frames from Media Foundation, and the request to stop.
//!
//! The source reader runs asynchronously. `ReadSample` returns at once and Media Foundation
//! answers later on one of its own threads, through [`ReaderCallback`]. The callback only
//! passes the answer to the capture thread over a channel, which also carries the stop
//! request, so the capture thread never waits inside Media Foundation.
//!
//! A synchronous `ReadSample` must not be used: with an MS2130 stick (345f:2133) a waiting
//! read did not return after another thread shut the media source down, although
//! `Shutdown` itself succeeded. Stopping then hung whenever no frame happened to arrive
//! during the shutdown, so the app could not quit (seen 2026-11-27). See
//! <https://learn.microsoft.com/windows/win32/medfound/using-the-source-reader-in-asynchronous-mode>.

#![allow(
    clippy::ref_as_ptr,
    clippy::inline_always,
    reason = "both come from the code `#[implement]` writes"
)]

use std::sync::mpsc;
use std::time::{Duration, Instant};

use capture_core::monotonic_micros;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaEvent, IMFSample, IMFSourceReaderCallback, IMFSourceReaderCallback_Impl,
};
use windows::core::{HRESULT, Ref, implement};

/// One message to the capture thread.
pub(crate) enum CaptureEvent {
    /// Media Foundation answered a `ReadSample`.
    Read(ReadAnswer),
    /// Media Foundation finished a `Flush`: no read is waiting any more.
    Flushed,
    /// The app wants the capture to end.
    Stop,
}

/// The answer to one `ReadSample`.
pub(crate) struct ReadAnswer {
    /// Whether the read worked.
    pub(crate) status: HRESULT,
    /// `MF_SOURCE_READERF_*` bits, such as end of stream.
    pub(crate) flags: u32,
    /// The frame, when there is one.
    pub(crate) sample: Option<DeliveredSample>,
    /// When the answer arrived, from [`monotonic_micros`].
    pub(crate) arrival_micros: u64,
}

/// A frame on its way from Media Foundation's thread to the capture thread.
pub(crate) struct DeliveredSample(pub(crate) IMFSample);

// SAFETY: Media Foundation samples are free-threaded: they are made on its work-queue
// threads (multithreaded apartment) and may be read and released from any thread there.
unsafe impl Send for DeliveredSample {}

/// Receives the source reader's answers and passes them on.
#[implement(IMFSourceReaderCallback)]
pub(crate) struct ReaderCallback {
    events: mpsc::Sender<CaptureEvent>,
}

impl ReaderCallback {
    /// A callback object that sends to `events`, ready to hand to the source reader.
    pub(crate) fn create(events: mpsc::Sender<CaptureEvent>) -> IMFSourceReaderCallback {
        Self { events }.into()
    }

    /// Passes `event` on. The capture thread may already be gone, then nobody needs it.
    fn pass_on(&self, event: CaptureEvent) {
        let _ = self.events.send(event);
    }
}

impl IMFSourceReaderCallback_Impl for ReaderCallback_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _stream_index: u32,
        flags: u32,
        _timestamp: i64,
        sample: Ref<'_, IMFSample>,
    ) -> windows::core::Result<()> {
        let arrival_micros = monotonic_micros();
        let sample = sample.cloned().map(DeliveredSample);
        self.pass_on(CaptureEvent::Read(ReadAnswer { status, flags, sample, arrival_micros }));
        Ok(())
    }

    fn OnFlush(&self, _stream_index: u32) -> windows::core::Result<()> {
        self.pass_on(CaptureEvent::Flushed);
        Ok(())
    }

    fn OnEvent(
        &self,
        _stream_index: u32,
        _event: Ref<'_, IMFMediaEvent>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Waits until the reader reports a finished flush, for at most `timeout`. Frames and stop
/// requests that arrive meanwhile are dropped. Returns whether the flush was reported.
pub(crate) fn wait_for_flush(events: &mpsc::Receiver<CaptureEvent>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining) {
            Ok(CaptureEvent::Flushed) => return true,
            Ok(CaptureEvent::Read(_) | CaptureEvent::Stop) => {}
            Err(_) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::S_OK;

    use super::*;

    #[test]
    fn the_callback_passes_answers_to_the_channel() {
        let (sender, receiver) = mpsc::channel();
        let callback = ReaderCallback::create(sender);
        // SAFETY: calls our own object through its interface, without a sample.
        unsafe { callback.OnReadSample(S_OK, 0, 7, 0, None) }.expect("the callback accepts it");
        // SAFETY: calls our own object through its interface.
        unsafe { callback.OnFlush(0) }.expect("the callback accepts it");
        assert!(matches!(receiver.try_recv(), Ok(CaptureEvent::Read(answer)) if answer.flags == 7));
        assert!(matches!(receiver.try_recv(), Ok(CaptureEvent::Flushed)));
    }

    #[test]
    fn waiting_for_a_flush_skips_other_events() {
        let (sender, receiver) = mpsc::channel();
        sender.send(CaptureEvent::Stop).expect("the receiver lives");
        sender.send(CaptureEvent::Flushed).expect("the receiver lives");
        assert!(wait_for_flush(&receiver, Duration::from_secs(1)));
    }

    #[test]
    fn waiting_for_a_flush_gives_up_after_the_timeout() {
        let (_sender, receiver) = mpsc::channel();
        assert!(!wait_for_flush(&receiver, Duration::from_millis(20)));
    }
}
