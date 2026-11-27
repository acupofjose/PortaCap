//! The handle that keeps a capture running, shared by the fake and the real device.

use std::thread::JoinHandle;

/// Asks the capture thread to end. Must not block.
type StopRequest = Box<dyn FnOnce() + Send>;

/// A running capture. Dropping it stops the capture thread and waits for it to finish.
pub struct RunningCapture {
    request_stop: Option<StopRequest>,
    capture_thread: Option<JoinHandle<()>>,
}

impl RunningCapture {
    /// Wraps `capture_thread`, which ends soon after `request_stop` runs.
    pub(crate) fn new(
        request_stop: impl FnOnce() + Send + 'static,
        capture_thread: JoinHandle<()>,
    ) -> Self {
        Self { request_stop: Some(Box::new(request_stop)), capture_thread: Some(capture_thread) }
    }
}

impl Drop for RunningCapture {
    fn drop(&mut self) {
        if let Some(request_stop) = self.request_stop.take() {
            request_stop();
        }
        if let Some(thread) = self.capture_thread.take()
            && thread.join().is_err()
        {
            tracing::error!("capture thread panicked while stopping");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;

    use super::RunningCapture;

    #[test]
    fn dropping_asks_the_thread_to_stop_and_waits_for_it() {
        let (sender, receiver) = mpsc::channel::<()>();
        let has_ended = Arc::new(AtomicBool::new(false));
        let ended_flag = Arc::clone(&has_ended);
        let worker = thread::spawn(move || {
            let _ = receiver.recv();
            ended_flag.store(true, Ordering::SeqCst);
        });
        let request_stop = move || {
            let _ = sender.send(());
        };
        drop(RunningCapture::new(request_stop, worker));
        assert!(has_ended.load(Ordering::SeqCst));
    }
}
