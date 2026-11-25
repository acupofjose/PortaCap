//! The handle that keeps a capture running, shared by the fake and the real device.

use std::sync::mpsc;
use std::thread::JoinHandle;

/// Extra work to do before waiting for the capture thread, such as shutting down a media
/// source so a blocked frame read returns.
pub(crate) type StopHook = Box<dyn FnOnce() + Send>;

/// A running capture. Dropping it stops the capture thread and waits for it to finish.
pub struct RunningCapture {
    stop_sender: mpsc::Sender<()>,
    capture_thread: Option<JoinHandle<()>>,
    stop_hook: Option<StopHook>,
}

impl RunningCapture {
    pub(crate) fn new(
        stop_sender: mpsc::Sender<()>,
        capture_thread: JoinHandle<()>,
        stop_hook: Option<StopHook>,
    ) -> Self {
        Self { stop_sender, capture_thread: Some(capture_thread), stop_hook }
    }
}

impl Drop for RunningCapture {
    fn drop(&mut self) {
        // The thread may already be gone; ignore send errors.
        let _ = self.stop_sender.send(());
        if let Some(hook) = self.stop_hook.take() {
            hook();
        }
        if let Some(thread) = self.capture_thread.take()
            && thread.join().is_err()
        {
            tracing::error!("capture thread panicked while stopping");
        }
    }
}
