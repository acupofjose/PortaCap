//! Tells the app when capture devices are plugged in or pulled out.
//!
//! We listen to AVFoundation's connect/disconnect notifications rather than
//! watching the discovery session's device list: developers report that list
//! sometimes does not update on unplug (Apple Developer Forums 766106).
//! The callback only says "something changed"; the app re-lists devices on a
//! background thread, which keeps this side simple and always correct.

use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSNotification, NSNotificationCenter};

use crate::apple_strings;

/// Keeps the notification observers registered while it is alive.
pub struct HotplugWatcher {
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl HotplugWatcher {
    /// Starts watching. `on_change` runs on the thread that posts the
    /// notification (the main thread in practice), so keep it short: send a
    /// message, do not re-list devices inline.
    pub fn start(on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let on_change = Arc::new(on_change);
        // SAFETY: getting the process-wide default centre.
        let center = unsafe { NSNotificationCenter::defaultCenter() };
        let names = [
            apple_strings::device_connected_notification(),
            apple_strings::device_disconnected_notification(),
        ];
        let observers = names
            .into_iter()
            .flatten()
            .map(|name| {
                let on_change = Arc::clone(&on_change);
                let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
                    on_change();
                });
                // SAFETY: valid notification name; no sender filter; a nil queue
                // means "run on the posting thread". The centre copies the block.
                unsafe {
                    center.addObserverForName_object_queue_usingBlock(
                        Some(name),
                        None,
                        None,
                        &block,
                    )
                }
            })
            .collect();
        Self { observers }
    }
}

impl Drop for HotplugWatcher {
    fn drop(&mut self) {
        // SAFETY: getting the process-wide default centre.
        let center = unsafe { NSNotificationCenter::defaultCenter() };
        for observer in &self.observers {
            let observer_object: &AnyObject = AsRef::<AnyObject>::as_ref(&**observer);
            // SAFETY: each observer was registered with this centre in `start`.
            unsafe { center.removeObserver(observer_object) };
        }
    }
}
