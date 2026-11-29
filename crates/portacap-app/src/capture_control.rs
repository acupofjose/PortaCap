//! Starting and stopping capture and audio. Every function here blocks
//! (hardware setup takes 100–500 ms), so the player view only calls them
//! from GPUI's background executor.

use crate::platform;
use crate::platform::{CaptureRequest, CaptureSinks, RunningCapture};
use crate::player_state::{AudioFacts, SessionFacts, StartRequest};
use audio_core::{AudioQuirk, find_matching_audio_device};
use audio_passthrough::{AudioPassthrough, AudioSource, PassthroughControl};
use capture_core::{CaptureDevice, UsbSpeed, decide_mode, is_test_device, looks_like_usb2_link};
use fake_capture::Scenario;

/// Shown when no audio input belongs to the device; names the key that picks one.
#[cfg(target_os = "macos")]
const NO_AUDIO_INPUT_PROBLEM: &str = "No matching audio input found. Press ⇧A to pick one.";
#[cfg(not(target_os = "macos"))]
const NO_AUDIO_INPUT_PROBLEM: &str = "No matching audio input found. Press Shift+A to pick one.";

/// What keeps a session running. Dropping it stops capture and audio, which blocks, so the
/// window drops it on the background executor.
pub struct SessionHandles {
    /// Running audio, if it started.
    pub audio: Option<AudioPassthrough>,
    /// Keeps the capture running; dropping it stops capture.
    _capture: RunningCapture,
}

/// Everything needed to start a device: the state's request and what only the window has.
pub struct StartPlan {
    /// What the player state asked for.
    pub request: StartRequest,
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
pub fn start_device(plan: StartPlan) -> Result<(SessionFacts, SessionHandles), String> {
    let StartPlan { request, fake_scenario, sinks, audio_control } = plan;
    let device = request.device;
    let scenario = test_scenario(&device, fake_scenario);
    let is_fake = scenario.is_some();
    let modes = match scenario {
        Some(_) => platform::fake_device_modes(),
        None => platform::find_video_device_modes(&device.unique_id)
            .ok_or_else(|| format!("{} is no longer connected", device.name))?,
    };
    // Read before capture starts: the chip stops delivering video while it answers.
    let input_timing = if is_fake { None } else { platform::read_hdmi_input(&device) };
    let input_resolution =
        input_timing.map(|timing| (timing.width, timing.height)).or(request.known_input_resolution);
    let decision = decide_mode(&modes, &request.preferences, input_resolution)
        .ok_or_else(|| format!("{} offers no usable video mode", device.name))?;

    let (capture, report) = match scenario {
        Some(scenario) => platform::start_fake_capture(scenario, &decision.choice, sinks),
        None => platform::start_capture(
            CaptureRequest {
                device_unique_id: device.unique_id.clone(),
                choice: decision.choice.clone(),
            },
            sinks,
        ),
    }
    .map_err(|error| error.to_string())?;

    let usb_speed = if is_fake { None } else { read_usb_speed(&device) };
    let (audio, audio_running) =
        start_audio(&device, is_fake, request.remembered_audio_input.as_deref(), audio_control);
    let facts = SessionFacts {
        looks_like_usb2: usb_speed
            .map_or_else(|| looks_like_usb2_link(&modes), UsbSpeed::is_usb2_or_slower),
        usb_speed,
        can_read_hdmi_input: !is_fake && platform::is_hdmi_input_readable(&device),
        device,
        modes,
        choice: decision.choice,
        choice_source: decision.source,
        report,
        input_timing,
        input_resolution,
        audio,
    };
    Ok((facts, SessionHandles { audio: audio_running, _capture: capture }))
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
) -> (AudioFacts, Option<AudioPassthrough>) {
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
            let problem = Some(NO_AUDIO_INPUT_PROBLEM.into());
            return (AudioFacts { quirk, problem, ..AudioFacts::default() }, None);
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
        Ok(passthrough) => {
            let description = Some(passthrough.description().to_string());
            let facts =
                AudioFacts { input_name: Some(input_name), quirk, description, problem: None };
            (facts, Some(passthrough))
        }
        Err(error) => {
            tracing::warn!(%error, input = %input_name, "audio passthrough failed");
            let problem = Some(error);
            (AudioFacts { input_name: Some(input_name), quirk, description: None, problem }, None)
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
