//! Tells the app when iPadOS takes the sound away, gives it back, or moves it elsewhere.
//!
//! A phone call, Siri or an alarm interrupts the audio session and stops its streams; they do
//! not start again by themselves when the interruption ends. Plugging in headphones or
//! connecting AirPods changes the route, often with another sample rate than the streams were
//! opened with. And rarely the media server restarts, which invalidates every stream and the
//! session's setup. In each case the app has to set the session up (again) and reopen its
//! streams (<https://developer.apple.com/documentation/avfaudio/handling-audio-interruptions>,
//! <https://developer.apple.com/documentation/avfaudio/responding-to-audio-route-changes>).

use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_avf_audio::{
    AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionType,
    AVAudioSessionInterruptionTypeKey, AVAudioSessionMediaServicesWereResetNotification,
    AVAudioSessionRouteChangeNotification, AVAudioSessionRouteChangeReason,
    AVAudioSessionRouteChangeReasonKey,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSString};

use crate::audio_session::forget_audio_session_setup;

/// Something that happened to the audio session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioSessionChange {
    /// Another app or the system took the sound; the streams are stopped.
    InterruptionBegan,
    /// The interruption is over; the streams must be opened again.
    InterruptionEnded,
    /// An output or input appeared or went away, such as headphones or the capture card.
    RouteChanged,
    /// The media server restarted; the session must be set up again from scratch.
    MediaServicesReset,
}

impl AudioSessionChange {
    /// Whether the app has to reopen its streams. While an interruption lasts there is nothing
    /// to do: reopening would fail.
    pub fn needs_restart(self) -> bool {
        !matches!(self, Self::InterruptionBegan)
    }
}

/// Keeps the audio session observers registered while it is alive.
pub struct AudioSessionWatcher {
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl AudioSessionWatcher {
    /// Starts watching. `on_change` runs on the thread that posts the notification, which may
    /// be any thread, so keep it short: send a message and reopen the streams elsewhere.
    pub fn start(on_change: impl Fn(AudioSessionChange) + Send + Sync + 'static) -> Self {
        let on_change: Arc<dyn Fn(AudioSessionChange) + Send + Sync> = Arc::new(on_change);
        // SAFETY: reading immutable framework constants that live for the whole process.
        let names = unsafe {
            [
                (AVAudioSessionInterruptionNotification, interruption_change as Reader),
                (AVAudioSessionRouteChangeNotification, route_change),
                (AVAudioSessionMediaServicesWereResetNotification, media_services_reset),
            ]
        };
        let observers = names
            .into_iter()
            .filter_map(|(name, read)| Some(observe(name?, read, Arc::clone(&on_change))))
            .collect();
        Self { observers }
    }
}

impl Drop for AudioSessionWatcher {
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

/// Turns a notification into the change it reports, or `None` if it needs no action.
type Reader = fn(&NSNotification) -> Option<AudioSessionChange>;

/// Registers `read` and `on_change` for the notification `name`.
fn observe(
    name: &NSString,
    read: Reader,
    on_change: Arc<dyn Fn(AudioSessionChange) + Send + Sync>,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY: the centre passes a valid notification for the duration of the call.
        let notification = unsafe { notification.as_ref() };
        if let Some(change) = read(notification) {
            tracing::info!(?change, "audio session changed");
            on_change(change);
        }
    });
    // SAFETY: getting the process-wide default centre.
    let center = unsafe { NSNotificationCenter::defaultCenter() };
    // SAFETY: a valid notification name; no sender filter; a nil queue means "run on the
    // posting thread". The centre copies the block.
    unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) }
}

/// An interruption beginning or ending.
fn interruption_change(notification: &NSNotification) -> Option<AudioSessionChange> {
    // SAFETY: reading an immutable framework constant.
    let kind = AVAudioSessionInterruptionType(number_in(notification, unsafe {
        AVAudioSessionInterruptionTypeKey
    })?);
    match kind {
        AVAudioSessionInterruptionType::Began => Some(AudioSessionChange::InterruptionBegan),
        AVAudioSessionInterruptionType::Ended => Some(AudioSessionChange::InterruptionEnded),
        _ => None,
    }
}

/// A route change that adds or removes a device. Changes the app causes itself, such as
/// choosing the input or the category, are ignored, or reopening would loop.
fn route_change(notification: &NSNotification) -> Option<AudioSessionChange> {
    // SAFETY: reading an immutable framework constant.
    let reason = AVAudioSessionRouteChangeReason(number_in(notification, unsafe {
        AVAudioSessionRouteChangeReasonKey
    })?);
    let is_device_change = reason == AVAudioSessionRouteChangeReason::NewDeviceAvailable
        || reason == AVAudioSessionRouteChangeReason::OldDeviceUnavailable;
    is_device_change.then_some(AudioSessionChange::RouteChanged)
}

/// The media server restarted: the category and activation are gone with it.
#[allow(clippy::unnecessary_wraps, reason = "every notification reader has this signature")]
fn media_services_reset(_notification: &NSNotification) -> Option<AudioSessionChange> {
    forget_audio_session_setup();
    Some(AudioSessionChange::MediaServicesReset)
}

/// The unsigned number under `key` in the notification's user info.
fn number_in(notification: &NSNotification, key: Option<&NSString>) -> Option<usize> {
    let info = notification.userInfo()?;
    let value = info.objectForKey(key?)?;
    let number = value.downcast::<NSNumber>().ok()?;
    Some(number.unsignedIntegerValue())
}
