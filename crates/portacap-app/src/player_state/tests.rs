//! Tests of the player's rules through [`PlayerState::handle`], with no window.

use std::time::{Duration, Instant};

use capture_core::{
    AccessState, CaptureDevice, ChoiceSource, ModeChange, NegotiationOutcome, Resolution,
    SignalPresence, StartReport, VendorTiming, decide_mode, fake_device_modes, fake_devices,
};

use super::{AudioFacts, Command, Effect, PlayerState, SessionFacts, SessionId};
use crate::settings::{SavedModeSetting, Settings};

/// A player whose settings are written at once after every change.
fn player(settings: Settings) -> PlayerState {
    PlayerState::new(settings, Duration::ZERO)
}

fn devices() -> Vec<CaptureDevice> {
    fake_devices()
}

/// What a start of `device` reports, with the mode the policy picks for `settings`.
fn facts_for(
    device: &CaptureDevice,
    settings: &Settings,
    input: Option<(u32, u32)>,
) -> SessionFacts {
    let modes = fake_device_modes();
    let preferences = settings.negotiation_preferences(&device.model_id);
    let decision = decide_mode(&modes, &preferences, input).expect("a mode");
    SessionFacts {
        device: device.clone(),
        report: StartReport {
            active_mode: decision.choice.mode.clone(),
            active_fps: decision.choice.requested_fps(),
            outcome: NegotiationOutcome::Exact,
        },
        choice: decision.choice,
        choice_source: decision.source,
        modes,
        usb_speed: None,
        looks_like_usb2: false,
        input_timing: None,
        input_resolution: input,
        can_read_hdmi_input: true,
        audio: AudioFacts { input_name: Some("first".into()), ..AudioFacts::default() },
    }
}

/// The session ids of the starts among `effects`.
fn starts(effects: &[Effect]) -> Vec<(SessionId, String)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Start(request) => Some((request.session, request.device.unique_id.clone())),
            _ => None,
        })
        .collect()
}

fn stops(effects: &[Effect]) -> Vec<SessionId> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Stop(session) => Some(*session),
            _ => None,
        })
        .collect()
}

fn saves(effects: &[Effect]) -> Vec<Settings> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Save(settings) => Some((**settings).clone()),
            _ => None,
        })
        .collect()
}

/// Lists the devices and lets the start of the first one finish. Returns its session.
fn running(state: &mut PlayerState, now: Instant) -> SessionId {
    let effects = state.handle(Command::DevicesListed(devices()), now);
    let (session, unique_id) = starts(&effects)[0].clone();
    let device =
        devices().into_iter().find(|device| device.unique_id == unique_id).expect("listed");
    let facts = facts_for(&device, state.settings(), None);
    state.handle(Command::StartFinished(session, Ok(Box::new(facts))), now);
    session
}

fn timing(width: u32, height: u32) -> VendorTiming {
    VendorTiming { width, height, refresh_hz: 60.0, pixel_clock_mhz: None }
}

fn saved_mode(width: u32, height: u32) -> SavedModeSetting {
    SavedModeSetting { width, height, pixel_format: "420f".into(), fps: 60.0 }
}

#[test]
fn a_granted_permission_lists_the_devices_and_an_unanswered_one_asks() {
    let now = Instant::now();
    let mut granted = player(Settings::default());
    assert_eq!(
        granted.handle(Command::PermissionChecked(AccessState::Granted), now),
        [Effect::ListDevices]
    );
    let mut unanswered = player(Settings::default());
    let effects = unanswered.handle(Command::PermissionChecked(AccessState::NotDetermined), now);
    assert_eq!(effects, [Effect::AskPermission]);
}

#[test]
fn listing_devices_starts_one_and_remembers_it_once_it_runs() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let effects = state.handle(Command::DevicesListed(devices()), now);
    assert_eq!(starts(&effects).len(), 1);
    assert!(state.is_starting() && state.session().is_none());

    let (session, _) = starts(&effects)[0].clone();
    let facts = facts_for(&devices()[0], state.settings(), None);
    let effects = state.handle(Command::StartFinished(session, Ok(Box::new(facts))), now);
    assert!(!state.is_starting());
    assert_eq!(
        state.session().map(|facts| facts.device.unique_id.as_str()),
        Some(devices()[0].unique_id.as_str())
    );
    let saved = saves(&effects);
    assert_eq!(
        saved.last().and_then(|saved| saved.last_device_id.clone()),
        Some(devices()[0].unique_id.clone())
    );
}

#[test]
fn a_failed_start_is_shown_until_the_next_one() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let effects = state.handle(Command::DevicesListed(devices()), now);
    let (session, _) = starts(&effects)[0].clone();
    state.handle(Command::StartFinished(session, Err("no usable mode".into())), now);
    assert_eq!(state.start_error(), Some("no usable mode"));
    assert!(!state.is_starting());
    state.handle(Command::NextDevice, now);
    assert_eq!(state.start_error(), None);
}

#[test]
fn an_unplug_during_a_start_throws_the_start_away() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let effects = state.handle(Command::DevicesListed(devices()[..1].to_vec()), now);
    let (session, _) = starts(&effects)[0].clone();

    let effects = state.handle(Command::DevicesListed(Vec::new()), now);
    assert!(!state.is_starting());
    assert_eq!(state.status_text(), Some("Capture device disconnected"));
    assert_eq!(starts(&effects).len(), 0);

    let facts = facts_for(&devices()[0], state.settings(), None);
    let effects = state.handle(Command::StartFinished(session, Ok(Box::new(facts))), now);
    assert_eq!(stops(&effects), [session], "what the start set up is stopped");
    assert!(state.session().is_none());
}

#[test]
fn an_unplug_during_a_start_moves_on_to_another_device() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let effects = state.handle(Command::DevicesListed(devices()), now);
    let (first, _) = starts(&effects)[0].clone();

    let effects = state.handle(Command::DevicesListed(devices()[1..].to_vec()), now);
    let (second, second_id) = starts(&effects)[0].clone();
    assert_eq!(second_id, devices()[1].unique_id);

    let late = facts_for(&devices()[0], state.settings(), None);
    assert_eq!(
        stops(&state.handle(Command::StartFinished(first, Ok(Box::new(late))), now)),
        [first]
    );
    let facts = facts_for(&devices()[1], state.settings(), None);
    state.handle(Command::StartFinished(second, Ok(Box::new(facts))), now);
    assert_eq!(state.session().map(|facts| facts.device.unique_id.clone()), Some(second_id));
}

#[test]
fn unplugging_the_running_device_stops_its_session() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let session = running(&mut state, now);
    let effects = state.handle(Command::DevicesListed(Vec::new()), now);
    assert_eq!(stops(&effects), [session]);
    assert!(effects.contains(&Effect::ClearPicture));
    assert!(state.session().is_none());
}

#[test]
fn an_audio_restart_for_an_old_session_does_not_land_on_the_new_one() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let old = running(&mut state, now);
    let effects = state.handle(Command::SelectAudioInput(Some("second".into())), now);
    assert!(matches!(&effects[..], [.., Effect::RestartAudio { session, .. }] if *session == old));

    // The user switches device before the audio restart comes back.
    let effects = state.handle(Command::NextDevice, now);
    let (new, new_id) = starts(&effects)[0].clone();
    let device = devices().into_iter().find(|device| device.unique_id == new_id).expect("listed");
    let facts = facts_for(&device, state.settings(), None);
    state.handle(Command::StartFinished(new, Ok(Box::new(facts))), now);

    let late = AudioFacts { input_name: Some("second".into()), ..AudioFacts::default() };
    state.handle(Command::AudioRestarted(old, late), now);
    let audio = &state.session().expect("running").audio;
    assert_eq!(audio.input_name.as_deref(), Some("first"));
}

#[test]
fn an_audio_restart_for_the_running_session_is_used() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let session = running(&mut state, now);
    let audio = AudioFacts { input_name: Some("second".into()), ..AudioFacts::default() };
    state.handle(Command::AudioRestarted(session, audio), now);
    assert_eq!(state.session().and_then(|facts| facts.audio.input_name.as_deref()), Some("second"));
}

#[test]
fn a_changed_audio_session_reopens_the_remembered_input_quietly() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    assert_eq!(state.handle(Command::ReopenAudio, now).len(), 0);

    let session = running(&mut state, now);
    let device_name = state.session().expect("running").device.name.clone();
    state.handle(Command::SelectAudioInput(Some("second".into())), now);
    let status_before = state.status_text().map(str::to_string);

    let effects = state.handle(Command::ReopenAudio, now);
    let restarts: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::RestartAudio { session, device, input_name } => {
                Some((*session, device.name.clone(), input_name.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(restarts, [(session, device_name, Some("second".to_string()))]);
    assert_eq!(saves(&effects).len(), 0);
    assert_eq!(state.status_text().map(str::to_string), status_before);
}

#[test]
fn a_reading_of_an_old_session_is_ignored() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let old = running(&mut state, now);
    state.handle(Command::NextDevice, now);
    for _ in 0..2 {
        let effects = state.handle(Command::HdmiInputRead(old, Some(timing(1280, 720))), now);
        assert_eq!(starts(&effects).len(), 0);
    }
}

/// Reads the input twice, which is when a new size is believed.
fn read_input_twice(state: &mut PlayerState, session: SessionId, now: Instant) -> Vec<Effect> {
    state.handle(Command::HdmiInputRead(session, Some(timing(1280, 720))), now);
    state.handle(Command::HdmiInputRead(session, Some(timing(1280, 720))), now)
}

#[test]
fn an_automatic_session_follows_a_new_input() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let session = running(&mut state, now);
    let effects = read_input_twice(&mut state, session, now);
    assert_eq!(stops(&effects), [session]);
    assert_eq!(starts(&effects).len(), 1);
}

#[test]
fn a_session_in_its_saved_mode_stays_when_the_input_changes() {
    let now = Instant::now();
    let mut settings = Settings::default();
    settings.saved_modes.insert(devices()[0].model_id.clone(), saved_mode(1920, 1080));
    let mut state = player(settings);
    let session = running(&mut state, now);
    assert!(state.has_saved_mode());
    assert_eq!(starts(&read_input_twice(&mut state, session, now)).len(), 0);
}

#[test]
fn a_session_whose_saved_mode_is_gone_follows_the_input() {
    let now = Instant::now();
    let mut settings = Settings::default();
    settings.saved_modes.insert(devices()[0].model_id.clone(), saved_mode(3840, 2160));
    let mut state = player(settings);
    let session = running(&mut state, now);
    assert!(!state.has_saved_mode(), "the device does not offer 4K");
    assert_eq!(starts(&read_input_twice(&mut state, session, now)).len(), 1);
    assert!(state.settings().saved_modes.contains_key(&devices()[0].model_id), "still saved");
}

#[test]
fn a_tick_reads_the_input_while_the_picture_is_black() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let session = running(&mut state, now);
    let effects = state.handle(Command::Tick(SignalPresence::Black), now);
    assert!(
        matches!(&effects[..], [Effect::ReadHdmiInput { session: read, .. }] if *read == session)
    );
    assert_eq!(state.handle(Command::Tick(SignalPresence::Black), now).len(), 0, "one at a time");
}

#[test]
fn picking_a_resolution_saves_it_and_restarts_and_automatic_forgets_it() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let session = running(&mut state, now);
    let smaller = Resolution { width: 1280, height: 720 };
    let effects = state.handle(Command::ChangeMode(ModeChange::Resolution(smaller)), now);
    assert_eq!(stops(&effects), [session]);
    let model_id = devices()[0].model_id.clone();
    assert_eq!(state.settings().saved_modes.get(&model_id).map(|saved| saved.height), Some(720));
    assert_eq!(saves(&effects).len(), 1);

    let (restarted, _) = starts(&effects)[0].clone();
    let facts = facts_for(&devices()[0], state.settings(), None);
    assert_eq!(facts.choice_source, ChoiceSource::Saved);
    state.handle(Command::StartFinished(restarted, Ok(Box::new(facts))), now);
    assert!(state.has_saved_mode());

    let effects = state.handle(Command::SetAutomaticMode(true), now);
    assert!(state.settings().saved_modes.is_empty());
    assert_eq!(starts(&effects).len(), 1, "automatic chooses again");
}

#[test]
fn turning_automatic_off_saves_the_mode_in_use_without_a_restart() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    running(&mut state, now);
    let effects = state.handle(Command::SetAutomaticMode(false), now);
    assert_eq!(starts(&effects).len(), 0);
    assert!(state.has_saved_mode());
    assert_eq!(state.session().map(|facts| facts.choice_source), Some(ChoiceSource::Saved));
}

#[test]
fn the_next_resolution_steps_through_the_list() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    running(&mut state, now);
    state.handle(Command::NextResolution, now);
    let model_id = devices()[0].model_id.clone();
    let saved = state.settings().saved_modes.get(&model_id).cloned().expect("saved");
    assert_eq!((saved.height, saved.pixel_format.as_str()), (720, "420f"));
}

#[test]
fn a_new_refresh_ceiling_restarts_only_an_automatic_session() {
    let now = Instant::now();
    let mut automatic = player(Settings::default());
    running(&mut automatic, now);
    assert_eq!(starts(&automatic.handle(Command::SetRefreshCeiling(60.0), now)).len(), 1);

    let mut settings = Settings::default();
    settings.saved_modes.insert(devices()[0].model_id.clone(), saved_mode(1920, 1080));
    let mut saved = player(settings);
    running(&mut saved, now);
    assert_eq!(starts(&saved.handle(Command::SetRefreshCeiling(60.0), now)).len(), 0);
    assert!((saved.settings().display_refresh_hz - 60.0).abs() < f64::EPSILON);
}

#[test]
fn a_mute_from_a_key_or_the_sheet_reaches_the_audio_and_says_so() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    let effects = state.handle(Command::ToggleMute, now);
    assert!(effects.contains(&Effect::SetAudio { volume: 0.8, is_muted: true, av_offset_ms: 0 }));
    assert_eq!(state.status_text(), Some("Muted"));
    assert!(saves(&effects)[0].is_muted);
}

#[test]
fn picture_changes_reach_the_video_view_and_are_saved() {
    use display_geometry::{AspectOverride, ScalingMode};
    let now = Instant::now();
    let mut state = player(Settings::default());
    let effects = state.handle(Command::SetScaling(ScalingMode::Integer), now);
    assert!(effects.contains(&Effect::SetPictureFit(ScalingMode::Integer, AspectOverride::Source)));
    assert_eq!(saves(&effects)[0].scaling_mode, ScalingMode::Integer);
    state.handle(Command::NextAspect, now);
    assert_ne!(state.settings().aspect_override, AspectOverride::Source);
}

#[test]
fn quick_changes_are_written_once_and_the_last_one_by_a_later_tick() {
    let start = Instant::now();
    let mut state = PlayerState::new(Settings::default(), Duration::from_millis(500));
    assert_eq!(saves(&state.handle(Command::ChangeVolume(0.05), start)).len(), 1);
    let soon = start + Duration::from_millis(100);
    assert_eq!(saves(&state.handle(Command::ChangeVolume(0.05), soon)).len(), 0);
    let later = start + Duration::from_millis(600);
    let written = saves(&state.handle(Command::Tick(SignalPresence::NotCapturing), later));
    assert!((written[0].volume - 0.9).abs() < 0.001, "{}", written[0].volume);
    assert_eq!(saves(&state.handle(Command::Closing, later)).len(), 1, "closing always writes");
}

#[test]
fn a_status_goes_away_after_two_seconds() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    state.handle(Command::ShowStatus("hello".into()), now);
    state.handle(Command::Tick(SignalPresence::NotCapturing), now + Duration::from_secs(1));
    assert_eq!(state.status_text(), Some("hello"));
    state.handle(Command::Tick(SignalPresence::NotCapturing), now + Duration::from_secs(3));
    assert_eq!(state.status_text(), None);
}

#[test]
fn a_new_refresh_rate_moves_the_codec_with_it() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    running(&mut state, now);
    // The fake device offers 30 fps only as MJPEG.
    state.handle(Command::ChangeMode(ModeChange::FrameRate(30.0)), now);
    let model_id = devices()[0].model_id.clone();
    let saved = state.settings().saved_modes.get(&model_id).cloned().expect("saved");
    assert_eq!((saved.height, saved.pixel_format.as_str()), (1080, "dmb1"));
    assert!((saved.fps - 30.0).abs() < 0.001);
}

#[test]
fn the_status_bar_choice_is_saved() {
    let now = Instant::now();
    let mut state = player(Settings::default());
    assert!(state.settings().show_status_bar, "shown by default");
    let effects = state.handle(Command::ToggleStatusBar, now);
    assert!(!saves(&effects)[0].show_status_bar);
}
