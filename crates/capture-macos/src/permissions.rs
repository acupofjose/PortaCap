//! Camera and microphone permission (TCC).
//!
//! macOS treats a capture card as a camera and its audio as a microphone.
//! Without both grants we get no frames and no sound, with no error at all,
//! so the app checks first and shows a help screen when access is missing.

use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice};
use objc2_foundation::NSString;

use crate::apple_strings;

/// Where the user stands on a permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessState {
    /// Allowed.
    Granted,
    /// Never asked. Asking shows the system prompt.
    NotDetermined,
    /// The user said no. Only System Settings can change it.
    Denied,
    /// Blocked by a device-management profile.
    Restricted,
}

/// Camera permission state.
pub fn camera_access() -> AccessState {
    apple_strings::media_type_video().map_or(AccessState::Denied, access_for)
}

/// Microphone permission state.
pub fn microphone_access() -> AccessState {
    apple_strings::media_type_audio().map_or(AccessState::Denied, access_for)
}

/// Shows the system prompts that are still needed (camera, then microphone)
/// and calls `on_done(camera_granted, microphone_granted)` from a background
/// thread when both are answered.
pub fn request_camera_and_microphone(on_done: impl FnOnce(bool, bool) + Send + 'static) {
    let on_done = Arc::new(Mutex::new(Some(on_done)));
    request(apple_strings::media_type_video(), move |camera_granted| {
        request(apple_strings::media_type_audio(), move |microphone_granted| {
            let callback = on_done.lock().ok().and_then(|mut slot| slot.take());
            if let Some(callback) = callback {
                callback(camera_granted, microphone_granted);
            }
        });
    });
}

/// The current camera or microphone permission, without prompting the user.
/// Unknown future statuses count as denied, the safe reading.
fn access_for(media_type: &NSString) -> AccessState {
    // SAFETY: `media_type` is a valid AVMediaType constant.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media_type) };
    match status {
        AVAuthorizationStatus::Authorized => AccessState::Granted,
        AVAuthorizationStatus::NotDetermined => AccessState::NotDetermined,
        AVAuthorizationStatus::Restricted => AccessState::Restricted,
        _ => AccessState::Denied,
    }
}

/// Asks for one permission; answers immediately if it is already decided.
fn request(media_type: Option<&'static NSString>, on_answer: impl FnOnce(bool) + Send + 'static) {
    let Some(media_type) = media_type else {
        on_answer(false);
        return;
    };
    match access_for(media_type) {
        AccessState::Granted => return on_answer(true),
        AccessState::Denied | AccessState::Restricted => return on_answer(false),
        AccessState::NotDetermined => {}
    }
    // AVFoundation wants a block it may call from any thread, at most once.
    // Blocks must be `Fn`, so the one-shot callback sits behind a Mutex<Option>.
    let on_answer = Mutex::new(Some(on_answer));
    let block = RcBlock::new(move |granted: Bool| {
        let callback = on_answer.lock().ok().and_then(|mut slot| slot.take());
        if let Some(callback) = callback {
            callback(granted.as_bool());
        }
    });
    // SAFETY: valid media type; the block is retained by AVFoundation until it runs.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media_type, &block) };
}
