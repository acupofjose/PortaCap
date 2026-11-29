//! Starting and stopping capture and audio. Every function here blocks
//! (hardware setup takes 100–500 ms), so the player view only calls them
//! from GPUI's background executor.

use crate::platform;
use crate::platform::{CaptureRequest, CaptureSinks, RunningCapture, StartReport};
use audio_core::{AudioQuirk, find_matching_audio_device};
use audio_passthrough::{AudioPassthrough, AudioSource, PassthroughControl};
use capture_core::{
    CaptureDevice, ModeChoice, NegotiationPreferences, UsbSpeed, VendorTiming, VideoMode,
    choose_mode, is_test_device, looks_like_usb2_link,
};
use fake_capture::Scenario;

/// Shown when no audio input belongs to the device; names the key that picks one.
#[cfg(target_os = "macos")]
const NO_AUDIO_INPUT_PROBLEM: &str = "No matching audio input found. Press ⇧A to pick one.";
#[cfg(not(target_os = "macos"))]
const NO_AUDIO_INPUT_PROBLEM: &str = "No matching audio input found. Press Shift+A to pick one.";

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
    /// The HDMI input timing read just before capture started, where it can be read.
    pub input_timing: Option<VendorTiming>,
    /// The input resolution known when the mode was chosen: that timing's, else the last one
    /// read before.
    pub input_resolution: Option<(u32, u32)>,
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
    /// The input resolution last read from this device, used if reading it now fails.
    pub known_input_resolution: Option<(u32, u32)>,
    /// Audio input the user paired with this device before.
    pub remembered_audio_input: Option<String>,
    /// Set when running the fake device.
    pub fake_scenario: Option<Scenario>,
    /// Where frames go.
    pub sinks: CaptureSinks,
    /// Shared audio knobs.
    pub audio_control: PassthroughControl,
}

/// Lists devices: the fake ones when `PORTACAP_FAKE` is set, else real ones, followed by the
/// demo device where the platform offers it.
pub fn list_devices(fake_scenario: Option<Scenario>) -> Vec<CaptureDevice> {
    if fake_scenario.is_some() {
        return platform::fake_devices();
    }
    let mut devices = platform::list_video_devices();
    if platform::OFFERS_DEMO_DEVICE {
        devices.push(capture_core::demo_device());
    }
    devices
}

/// The test pattern to show for `device`: the one `PORTACAP_FAKE` asked for, the plain one
/// for the demo device, and none for real hardware.
pub fn test_scenario(device: &CaptureDevice, fake_scenario: Option<Scenario>) -> Option<Scenario> {
    fake_scenario.or_else(|| is_test_device(&device.unique_id).then_some(Scenario::Normal))
}

/// Starts video, then audio. Audio problems do not stop video.
///
/// # Errors
/// Returns a user-facing message if video cannot start.
pub fn start_device(plan: StartPlan) -> Result<ActiveCapture, String> {
    let scenario = test_scenario(&plan.device, plan.fake_scenario);
    let modes = match scenario {
        Some(_) => platform::fake_device_modes(),
        None => platform::find_video_device_modes(&plan.device.unique_id)
            .ok_or_else(|| format!("{} is no longer connected", plan.device.name))?,
    };
    // Read before capture starts: the chip stops delivering video while it answers.
    let input_timing = match scenario {
        Some(_) => None,
        None => platform::read_hdmi_input(&plan.device),
    };
    let input_resolution =
        input_timing.map(|timing| (timing.width, timing.height)).or(plan.known_input_resolution);
    let preferences = NegotiationPreferences { input_resolution, ..plan.preferences };
    let choice = plan
        .mode_override
        .or_else(|| choose_mode(&modes, &preferences))
        .ok_or_else(|| format!("{} offers no usable video mode", plan.device.name))?;

    let (capture, report) = match scenario {
        Some(scenario) => platform::start_fake_capture(scenario, &choice, plan.sinks),
        None => platform::start_capture(
            CaptureRequest {
                device_unique_id: plan.device.unique_id.clone(),
                choice: choice.clone(),
            },
            plan.sinks,
        ),
    }
    .map_err(|error| error.to_string())?;

    let usb_speed = if scenario.is_some() { None } else { read_usb_speed(&plan.device) };
    let audio = start_audio(
        &plan.device,
        scenario.is_some(),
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
        input_timing,
        input_resolution,
        audio,
        _capture: capture,
    })
}

/// Reads the USB link speed of `device`, if it is a USB device the system can find.
fn read_usb_speed(device: &CaptureDevice) -> Option<UsbSpeed> {
    let speed = platform::read_usb_speed(&device.unique_id);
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
        let names = platform::audio_input_names();
        let Some(index) = find_matching_audio_device(&device.name, &names, preferred_input) else {
            tracing::warn!(device = %device.name, inputs = ?names, "no audio input matches this device");
            return AudioState {
                quirk,
                problem: Some(NO_AUDIO_INPUT_PROBLEM.into()),
                ..AudioState::default()
            };
        };
        let name = names[index].clone();
        (AudioSource::Device { name: name.clone(), quirk }, name)
    };
    let prepared = match &source {
        AudioSource::Device { name, .. } => platform::prepare_audio(Some(name)),
        AudioSource::TestTone => platform::prepare_audio(None),
    };
    let started = prepared.and_then(|()| {
        audio_passthrough::start_passthrough(source, control).map_err(|error| error.to_string())
    });
    match started {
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
                problem: Some(error),
                ..AudioState::default()
            }
        }
    }
}

/// The input after `current` in the list of audio inputs, wrapping around.
pub fn next_audio_input(current: Option<&str>) -> Option<String> {
    let names = platform::audio_input_names();
    if names.is_empty() {
        return None;
    }
    let next_index = current
        .and_then(|current| names.iter().position(|name| name == current))
        .map_or(0, |index| (index + 1) % names.len());
    Some(names[next_index].clone())
}
