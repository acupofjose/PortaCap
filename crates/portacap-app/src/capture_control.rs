//! Starting and stopping capture and audio. Every function here blocks
//! (hardware setup takes 100–500 ms), so the player view only calls them
//! from GPUI's background executor.

use audio_core::{AudioQuirk, find_matching_audio_device};
use audio_passthrough::{AudioPassthrough, AudioSource, PassthroughControl};
use capture_core::{
    CaptureDevice, ModeChoice, NegotiationPreferences, UsbLocation, UsbSpeed, VideoMode,
    choose_mode, looks_like_usb2_link,
};
use capture_macos::{CaptureRequest, CaptureSinks, RunningCapture, StartReport};
use fake_capture::Scenario;

/// A device that is capturing, with everything we learned while starting it.
pub struct ActiveCapture {
    /// The device.
    pub device: CaptureDevice,
    /// Every mode it offers.
    pub modes: Vec<VideoMode>,
    /// What we asked for.
    pub choice: ModeChoice,
    /// What it did.
    pub report: StartReport,
    /// USB link speed read from the system, when the device is a USB one we can find.
    pub usb_speed: Option<UsbSpeed>,
    /// True if the link is USB 2 or slower: from the real speed when known, else guessed
    /// from the mode list.
    pub looks_like_usb2: bool,
    /// Audio for this device.
    pub audio: AudioState,
    /// Keeps the session running; dropping it stops capture.
    _capture: RunningCapture,
}

/// Audio passthrough state for the active device.
#[derive(Default)]
pub struct AudioState {
    /// Running streams, if audio started.
    pub passthrough: Option<AudioPassthrough>,
    /// Name of the input in use.
    pub input_name: Option<String>,
    /// Descriptor fix in use.
    pub quirk: AudioQuirk,
    /// Why there is no audio, in plain words.
    pub problem: Option<String>,
}

/// Everything needed to start a device, gathered on the UI thread.
pub struct StartPlan {
    /// Device to start.
    pub device: CaptureDevice,
    /// A mode the user picked just now; otherwise negotiation decides.
    pub mode_override: Option<ModeChoice>,
    /// Negotiation preferences from settings.
    pub preferences: NegotiationPreferences,
    /// Audio input the user paired with this device before.
    pub remembered_audio_input: Option<String>,
    /// Set when running the fake device.
    pub fake_scenario: Option<Scenario>,
    /// Where frames go.
    pub sinks: CaptureSinks,
    /// Shared audio knobs.
    pub audio_control: PassthroughControl,
}

/// Lists devices: the fake ones when `PORTACAP_FAKE` is set, else real ones.
pub fn list_devices(fake_scenario: Option<Scenario>) -> Vec<CaptureDevice> {
    if fake_scenario.is_some() {
        return capture_macos::fake_devices();
    }
    capture_macos::list_video_devices()
}

/// Starts video, then audio. Audio problems do not stop video.
///
/// # Errors
/// Returns a user-facing message if video cannot start.
pub fn start_device(plan: StartPlan) -> Result<ActiveCapture, String> {
    let modes = match plan.fake_scenario {
        Some(_) => capture_macos::fake_device_modes(),
        None => capture_macos::find_video_device_modes(&plan.device.unique_id)
            .ok_or_else(|| format!("{} is no longer connected", plan.device.name))?,
    };
    let choice = plan
        .mode_override
        .or_else(|| choose_mode(&modes, &plan.preferences))
        .ok_or_else(|| format!("{} offers no usable video mode", plan.device.name))?;

    let (capture, report) = match plan.fake_scenario {
        Some(scenario) => capture_macos::start_fake_capture(scenario, &choice, plan.sinks),
        None => capture_macos::start_capture(
            CaptureRequest {
                device_unique_id: plan.device.unique_id.clone(),
                choice: choice.clone(),
            },
            plan.sinks,
        ),
    }
    .map_err(|error| error.to_string())?;

    let usb_speed = if plan.fake_scenario.is_some() { None } else { read_usb_speed(&plan.device) };
    let audio = start_audio(
        &plan.device,
        plan.fake_scenario.is_some(),
        plan.remembered_audio_input.as_deref(),
        plan.audio_control,
    );
    Ok(ActiveCapture {
        looks_like_usb2: usb_speed
            .map_or_else(|| looks_like_usb2_link(&modes), UsbSpeed::is_usb2_or_slower),
        usb_speed,
        device: plan.device,
        modes,
        choice,
        report,
        audio,
        _capture: capture,
    })
}

/// Reads the USB link speed of `device`, if it is a USB camera the registry knows.
fn read_usb_speed(device: &CaptureDevice) -> Option<UsbSpeed> {
    let location = UsbLocation::from_unique_id(&device.unique_id)?;
    let speed = capture_macos::read_usb_speed(location);
    tracing::info!(device = %device.name, ?speed, "USB link speed");
    speed
}

/// Finds and starts the audio input for `device`. `preferred_input` (a
/// remembered or just-picked name) wins over name matching.
pub fn start_audio(
    device: &CaptureDevice,
    is_fake: bool,
    preferred_input: Option<&str>,
    control: PassthroughControl,
) -> AudioState {
    let quirk = AudioQuirk::for_device(device.usb_ids);
    if let Some(note) = quirk.description() {
        tracing::info!(event = "audio_quirk", device = device.name.as_str(), note, "hwtest");
    }
    let (source, input_name) = if is_fake {
        (AudioSource::TestTone, "test tone".to_string())
    } else {
        let names = audio_passthrough::input_device_names();
        let Some(index) = find_matching_audio_device(&device.name, &names, preferred_input) else {
            tracing::warn!(device = %device.name, inputs = ?names, "no audio input matches this device");
            return AudioState {
                quirk,
                problem: Some("No matching audio input found. Press ⇧A to pick one.".into()),
                ..AudioState::default()
            };
        };
        let name = names[index].clone();
        (AudioSource::Device { name: name.clone(), quirk }, name)
    };
    match audio_passthrough::start_passthrough(source, control) {
        Ok(passthrough) => AudioState {
            passthrough: Some(passthrough),
            input_name: Some(input_name),
            quirk,
            problem: None,
        },
        Err(error) => {
            tracing::warn!(%error, input = %input_name, "audio passthrough failed");
            AudioState {
                input_name: Some(input_name),
                quirk,
                problem: Some(error.to_string()),
                ..AudioState::default()
            }
        }
    }
}

/// The input after `current` in the list of audio inputs, wrapping around.
pub fn next_audio_input(current: Option<&str>) -> Option<String> {
    let names = audio_passthrough::input_device_names();
    if names.is_empty() {
        return None;
    }
    let next_index = current
        .and_then(|current| names.iter().position(|name| name == current))
        .map_or(0, |index| (index + 1) % names.len());
    Some(names[next_index].clone())
}
