//! Getting a thread ready for Media Foundation: COM, then `MFStartup` once per process.

use std::marker::PhantomData;
use std::sync::OnceLock;

use capture_core::CaptureError;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFStartup};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// COM is set up on this thread while the value lives. Create it before any Media
/// Foundation object and let it drop after the last one.
pub(crate) struct ComThread {
    /// Whether our `CoInitializeEx` succeeded and must be balanced on drop.
    owns_initialization: bool,
    /// COM initialization belongs to one thread, so this value must not move: a raw pointer
    /// makes the type neither `Send` nor `Sync`.
    _same_thread: PhantomData<*const ()>,
}

impl ComThread {
    /// Joins this thread to COM's multithreaded apartment and starts Media Foundation.
    ///
    /// # Errors
    /// If COM or Media Foundation cannot start (for example Windows "N" editions without the
    /// Media Feature Pack).
    pub(crate) fn enter() -> Result<Self, CaptureError> {
        // SAFETY: plain COM setup for the current thread; no pointers are passed.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // A thread already in a single-threaded apartment (GPUI's UI thread) answers
        // RPC_E_CHANGED_MODE; Media Foundation works there too, and we must not uninitialize.
        if result.is_err() && result != RPC_E_CHANGED_MODE {
            let reason = format!("COM could not start: {}", windows::core::Error::from(result));
            return Err(CaptureError::SessionSetupFailed { reason });
        }
        let guard = Self { owns_initialization: result.is_ok(), _same_thread: PhantomData };
        start_media_foundation()?;
        Ok(guard)
    }
}

impl Drop for ComThread {
    fn drop(&mut self) {
        if self.owns_initialization {
            // SAFETY: balances the successful `CoInitializeEx` in `enter`, on the same thread
            // (the value is not `Send`, so it cannot move).
            unsafe { CoUninitialize() };
        }
    }
}

/// Calls `MFStartup` the first time and remembers the answer. Media Foundation stays
/// started for the life of the process, which saves start-up time on every device listing.
fn start_media_foundation() -> Result<(), CaptureError> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    let result = STARTED.get_or_init(|| {
        // SAFETY: no pointers; `MFStartup` may be called from any thread.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(|error| error.to_string())
    });
    result.clone().map_err(|error| CaptureError::SessionSetupFailed {
        reason: format!("Media Foundation could not start: {error}"),
    })
}
