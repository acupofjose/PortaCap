//! Keeps the iPad's screen on while PortaCap is open.
//!
//! Someone playing with a controller never touches the screen, so iPadOS would dim and lock
//! it after the Auto-Lock time. Video and game apps turn off the idle timer while they are
//! in use. iPadOS has no process activity for this, unlike macOS (`display_awake.rs`). See
//! <https://developer.apple.com/documentation/uikit/uiapplication/isidletimerdisabled>.

use objc2::MainThreadMarker;
use objc2_ui_kit::UIApplication;

/// While this value lives, the screen does not dim or lock for idleness. Dropping it turns
/// the idle timer back on. The person can still lock the iPad with its button.
///
/// UIKit allows this only on the main thread; created elsewhere, it does nothing and logs
/// a warning.
pub struct DisplayAwake {
    is_active: bool,
}

impl DisplayAwake {
    /// Turns the idle timer off. `reason` is logged, to match the macOS version.
    pub fn begin(reason: &str) -> Self {
        let is_active = set_idle_timer_disabled(true);
        if is_active {
            tracing::debug!(reason, "display kept awake");
        }
        Self { is_active }
    }
}

impl Drop for DisplayAwake {
    fn drop(&mut self) {
        if self.is_active {
            set_idle_timer_disabled(false);
        }
    }
}

/// Sets `idleTimerDisabled` on the shared application. `false` if not on the main thread.
fn set_idle_timer_disabled(is_disabled: bool) -> bool {
    let Some(main_thread) = MainThreadMarker::new() else {
        tracing::warn!("the idle timer can only be changed on the main thread");
        return false;
    };
    // SAFETY: on the main thread (checked above), as UIKit requires; a plain property write
    // on the shared application, which exists for the whole life of the app.
    unsafe { UIApplication::sharedApplication(main_thread).setIdleTimerDisabled(is_disabled) };
    true
}
