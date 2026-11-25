//! Keeps the display from sleeping while PortaCap is open.
//!
//! Someone playing with a controller never touches the PC, so Windows would turn the
//! display off after its idle timeout. `SetThreadExecutionState` with `ES_DISPLAY_REQUIRED`
//! prevents that for as long as the flag is set. See
//! <https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-setthreadexecutionstate>.

use std::marker::PhantomData;

use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};

/// While this value lives, the display and the PC do not sleep for idleness. Dropping it
/// clears the request. The user can still sleep the PC on purpose.
pub struct DisplayAwake {
    /// The request belongs to the thread that made it, so the value must not move to
    /// another thread: a raw pointer makes the type neither `Send` nor `Sync`.
    _same_thread: PhantomData<*const ()>,
}

impl DisplayAwake {
    /// Starts keeping the display awake. `reason` goes to the log.
    pub fn begin(reason: &str) -> Self {
        // SAFETY: plain flags; affects only this thread's execution state.
        let previous = unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)
        };
        if previous.0 == 0 {
            tracing::warn!(reason, "could not keep the display awake");
        } else {
            tracing::debug!(reason, "display kept awake");
        }
        Self { _same_thread: PhantomData }
    }
}

impl Drop for DisplayAwake {
    fn drop(&mut self) {
        // SAFETY: plain flags; clears the request made in `begin` on this same thread.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}
