//! Keeps the display from sleeping while PortaCap is open.
//!
//! Someone watching a game with a controller in hand never touches the Mac, so macOS would
//! dim and then sleep the display after its idle timeout. Video players avoid that with an
//! `NSProcessInfo` activity that disables idle display sleep; the same activity also keeps
//! App Nap away. See
//! <https://developer.apple.com/documentation/foundation/processinfo/1415995-beginactivity>.

use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

/// While this value lives, the display does not sleep or dim for idleness, the Mac does not
/// idle-sleep, and App Nap leaves the app alone. Dropping it ends the activity.
///
/// The user can still sleep the Mac or the display on purpose (menu, lid, hot corner).
pub struct DisplayAwake {
    activity: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl DisplayAwake {
    /// Starts the activity. `reason` is shown by `pmset -g assertions` and Activity Monitor.
    pub fn begin(reason: &str) -> Self {
        let options =
            NSActivityOptions::UserInitiated | NSActivityOptions::IdleDisplaySleepDisabled;
        let activity = NSProcessInfo::processInfo()
            .beginActivityWithOptions_reason(options, &NSString::from_str(reason));
        tracing::debug!(reason, "display kept awake");
        Self { activity }
    }
}

impl Drop for DisplayAwake {
    fn drop(&mut self) {
        // SAFETY: `activity` is exactly the token `beginActivityWithOptions:reason:` returned,
        // which is the type `endActivity:` expects, and it is ended only once.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.activity) };
    }
}
