//! Wording of the help screens and notices, using each system's own names for things.

use capture_core::{PacingCounts, PacingState};

/// Shown when frames are black or missing.
pub const NO_PICTURE_TITLE: &str = "No picture from the console";

/// Steps for the black-screen / no-signal case. HDCP blocks capture of
/// protected HDMI; consoles differ in how to turn it off.
pub const NO_PICTURE_STEPS: &[&str] = &[
    "Check the console is on and set to output 1080p (Video Output / TV Resolution).",
    "PS5: Settings > System > HDMI > turn off \"Enable HDCP\". Change it with the PS5 on a TV.",
    "PS4: Settings > System > turn off \"Enable HDCP\".",
    "Switch / Switch 2: HDCP is off for games. Use the dock's HDMI. Leave video apps, or restart.",
    "Xbox: HDCP turns off for games by itself. Leave streaming apps if the screen stays black.",
    USB_PORT_STEP,
];

/// Which port to use; the last of the no-picture steps.
#[cfg(target_os = "macos")]
const USB_PORT_STEP: &str =
    "Plug the capture stick straight into a USB-C/Thunderbolt port, not a hub.";
/// Which port to use; the last of the no-picture steps.
#[cfg(target_os = "windows")]
const USB_PORT_STEP: &str =
    "Plug the capture stick straight into a USB 3 port on the computer, not a hub.";
/// Which port to use; the last of the no-picture steps.
#[cfg(target_os = "ios")]
const USB_PORT_STEP: &str =
    "Plug the capture stick straight into the iPad's USB-C port; an M-series iPad has USB 3.";

/// What PortaCap is, for the About window.
#[cfg(target_os = "macos")]
pub const ABOUT_DESCRIPTION: &str =
    "Plays a game console on your Mac through a USB HDMI capture device.";
/// What PortaCap is, for the About window.
#[cfg(target_os = "windows")]
pub const ABOUT_DESCRIPTION: &str =
    "Plays a game console on your PC through a USB HDMI capture device.";
/// What PortaCap is, for the About window.
#[cfg(target_os = "ios")]
pub const ABOUT_DESCRIPTION: &str =
    "Plays a game console on your iPad through a USB HDMI capture device.";

/// Shown when the device looks like it sits on a USB 2 link.
pub const USB2_WARNING: &str = "This device seems to be on a USB 2 link: raw 1080p60 does not fit, \
     so it is using MJPEG. Use a USB 3 port and cable for the best picture and latency.";

/// Shown when the device delivers fewer frames per second than its mode lists.
///
/// `arrival_fps` is what actually arrives, `mode_fps` what the mode promises.
pub fn under_delivery_warning(arrival_fps: f64, mode_fps: f64) -> String {
    format!(
        "This device delivers only {arrival_fps:.0} fps in a {mode_fps:.0} fps mode, so motion \
         will not be smooth. Pick another video mode (V), for example 1920×1080 at 60 fps."
    )
}

/// The stats overlay's line for frame generation: whether in-between pictures are shown, and
/// if not, why.
pub fn frame_generation_line(state: PacingState, counts: PacingCounts) -> String {
    let status = match state {
        PacingState::Measuring => "measuring".to_string(),
        PacingState::Active { source_period_micros } => {
            let source_fps = 1_000_000.0 / source_period_micros.max(1) as f64;
            format!("{source_fps:.0} → {:.0} fps", source_fps * 2.0)
        }
        PacingState::UnsteadySource => "waiting, source is not steady".to_string(),
        PacingState::SourceTooSlow => "waiting, under 20 pictures a second".to_string(),
        PacingState::ScreenTooSlow => "waiting, screen refresh is too slow".to_string(),
    };
    format!(
        "in-between {status} · shown {} · late {} · delayed {}",
        counts.shown, counts.late, counts.delayed
    )
}

/// The stats overlay's line once frame generation has failed; its counts mean nothing then.
pub const FRAME_GENERATION_STOPPED_LINE: &str = "in-between stopped · reason in Settings";

/// Shown when NVIDIA frame generation stops, with the runtime's reason.
pub fn frame_generation_failure(reason: &str) -> String {
    format!("NVIDIA frame generation stopped, showing plain video: {reason}")
}

/// Shown when camera permission is missing.
pub const CAMERA_PERMISSION_TITLE: &str = "PortaCap needs camera access";

/// Why, in plain words.
#[cfg(target_os = "macos")]
pub const CAMERA_PERMISSION_BODY: &str = "macOS treats capture cards as cameras and their audio as a \
     microphone. Allow PortaCap under System Settings > Privacy & Security > Camera and Microphone, \
     then reopen PortaCap.";
/// Why, in plain words.
#[cfg(target_os = "ios")]
pub const CAMERA_PERMISSION_BODY: &str = "iPadOS treats capture cards as cameras and their audio \
     as a microphone. Turn on Camera and Microphone for PortaCap in Settings > Apps > PortaCap.";
/// Why, in plain words.
#[cfg(target_os = "windows")]
pub const CAMERA_PERMISSION_BODY: &str = "Windows treats capture cards as cameras and their audio \
     as a microphone. Turn on \"Let desktop apps access your camera\" and \"…your microphone\" \
     under Settings > Privacy & security, then reopen PortaCap.";

/// Shown when the permission question was asked and nothing was decided.
#[cfg(target_os = "macos")]
pub const CAMERA_UNANSWERED_BODY: &str = "macOS did not show the camera question. This can happen \
     when PortaCap is started from another app. Quit PortaCap, open it from Finder, and click Allow \
     when macOS asks for the camera and microphone.";
/// Shown when the permission question was asked and nothing was decided.
#[cfg(target_os = "ios")]
pub const CAMERA_UNANSWERED_BODY: &str = "iPadOS did not decide about camera access. Turn on \
     Camera and Microphone for PortaCap in Settings > Apps > PortaCap, then reopen PortaCap.";
/// Shown when the permission question was asked and nothing was decided.
#[cfg(target_os = "windows")]
pub const CAMERA_UNANSWERED_BODY: &str = "Windows did not decide about camera access. Turn on \
     \"Let desktop apps access your camera\" and \"…your microphone\" under Settings > Privacy & \
     security, then reopen PortaCap.";

/// Deep link to the Camera privacy settings.
#[cfg(target_os = "macos")]
pub const CAMERA_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera";
/// Deep link to the Camera privacy settings.
// `UIApplicationOpenSettingsURLString`: the app's own page in Settings, where its camera and
// microphone switches are. iPadOS offers no deeper link.
#[cfg(target_os = "ios")]
pub const CAMERA_SETTINGS_URL: &str = "app-settings:";
/// Deep link to the Camera privacy settings.
#[cfg(target_os = "windows")]
pub const CAMERA_SETTINGS_URL: &str = "ms-settings:privacy-webcam";

/// Shown when nothing is plugged in.
#[cfg(target_os = "macos")]
pub const NO_DEVICE_TEXT: &str =
    "Plug in a USB HDMI capture device. It appears here as soon as macOS sees it.";
/// Shown when nothing is plugged in.
#[cfg(target_os = "ios")]
pub const NO_DEVICE_TEXT: &str = "Plug in a USB HDMI capture device. It appears here as soon as iPadOS sees it. To try \
     PortaCap without one, pick the demo under Settings > Video.";
/// Shown when nothing is plugged in.
#[cfg(target_os = "windows")]
pub const NO_DEVICE_TEXT: &str =
    "Plug in a USB HDMI capture device. It appears here as soon as Windows sees it.";
