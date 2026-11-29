//! The player's state and rules, with no GPUI and no platform types (D-023).
//!
//! Every input arrives as a [`Command`]: a key, a click in the settings sheet, a background job
//! that finished, or the periodic tick. [`PlayerState::handle`] applies it and returns the
//! [`Effect`]s the window must carry out: start or stop a session, restart the audio, read the
//! HDMI input, save the settings, or pass values on to the video view and the audio. The window
//! runs the effects on its executors and draws from the state; it decides nothing itself.
//!
//! Every background job carries the [`SessionId`] it was started for. A result for a session
//! that has ended is thrown away, so a slow job can never land on the wrong device.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use audio_core::AudioQuirk;
use capture_core::{
    AccessState, CaptureDevice, ChoiceSource, ModeChange, ModeChoice, ModeDecision, ModeOptions,
    NegotiationOutcome, NegotiationPreferences, PermissionStep, SignalPresence, StartReport,
    UsbSpeed, VendorTiming, VideoMode, apply_mode_change, device_to_start, mode_for_new_input,
    mode_summary,
};
use display_geometry::{AspectOverride, ScalingMode};

use crate::input_timing::{InputTimingState, log_input_timing};
use crate::settings::{OverlayOffset, SaveSchedule, Settings, WindowSize};

/// How long a status message stays up.
const STATUS_DURATION: Duration = Duration::from_secs(2);

/// One start of one capture device. Ids only grow, so an old one never comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionId(u64);

/// What is known about a session's audio.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioFacts {
    /// Name of the input in use, if one was found.
    pub input_name: Option<String>,
    /// Descriptor fix in use.
    pub quirk: AudioQuirk,
    /// What the running audio does, in plain words; `None` while no audio runs.
    pub description: Option<String>,
    /// Why there is no audio, in plain words.
    pub problem: Option<String>,
}

/// What is known about a running session. The handles that keep it running stay with the
/// window.
#[derive(Debug, Clone)]
pub struct SessionFacts {
    /// The device.
    pub device: CaptureDevice,
    /// Every mode it offers.
    pub modes: Vec<VideoMode>,
    /// The mode asked for.
    pub choice: ModeChoice,
    /// Why that mode.
    pub choice_source: ChoiceSource,
    /// What the device did.
    pub report: StartReport,
    /// USB link speed read from the system, when known.
    pub usb_speed: Option<UsbSpeed>,
    /// True if the link is USB 2 or slower: from the real speed when known, else guessed.
    pub looks_like_usb2: bool,
    /// The HDMI input timing read just before capture started, where it can be read.
    pub input_timing: Option<VendorTiming>,
    /// The input resolution known when the mode was chosen.
    pub input_resolution: Option<(u32, u32)>,
    /// Whether the HDMI input of this device can be read during play.
    pub can_read_hdmi_input: bool,
    /// The audio.
    pub audio: AudioFacts,
}

/// Everything a session start needs from the state. The window adds what only it has.
#[derive(Debug, Clone, PartialEq)]
pub struct StartRequest {
    /// The session this start is for.
    pub session: SessionId,
    /// Device to start.
    pub device: CaptureDevice,
    /// Stored negotiation preferences; the mode policy adds the input resolution.
    pub preferences: NegotiationPreferences,
    /// The input resolution last read from this device, used if reading it now fails.
    pub known_input_resolution: Option<(u32, u32)>,
    /// Audio input the user paired with this device before.
    pub remembered_audio_input: Option<String>,
}

/// Something that happened or that the user asked for.
#[derive(Debug, Clone)]
pub enum Command {
    /// The periodic tick, with what the picture is doing.
    Tick(SignalPresence),
    /// The window is closing.
    Closing,
    /// The camera permission was checked.
    PermissionChecked(AccessState),
    /// The devices were listed.
    DevicesListed(Vec<CaptureDevice>),
    /// A session start ended.
    StartFinished(SessionId, Result<Box<SessionFacts>, String>),
    /// A session's audio was restarted.
    AudioRestarted(SessionId, AudioFacts),
    /// A session's HDMI input was read.
    HdmiInputRead(SessionId, Option<VendorTiming>),
    /// Capture from the device with this unique id.
    SelectDevice(String),
    /// Capture from the next device in the list.
    NextDevice,
    /// Lock the mode that differs from the one in use by this change.
    ChangeMode(ModeChange),
    /// Lock the next resolution the mode selects list.
    NextResolution,
    /// Turn automatic mode on (forget the saved mode) or off (save the mode in use).
    SetAutomaticMode(bool),
    /// Allow or forbid MJPEG modes in automatic mode.
    ToggleCompressedModes,
    /// Set the highest frame rate worth capturing.
    SetRefreshCeiling(f64),
    /// Use this audio input, or match by name when `None`.
    SelectAudioInput(Option<String>),
    /// The system's audio session needs its sound streams opened again (iPad: after an
    /// interruption, a route change or a media server reset). Reopens them with the
    /// remembered input, without a status message.
    ReopenAudio,
    /// Mute or unmute.
    ToggleMute,
    /// Change the volume by this step.
    ChangeVolume(f32),
    /// Change the A/V offset by this many milliseconds.
    ChangeAvOffset(i32),
    /// Fit the picture this way.
    SetScaling(ScalingMode),
    /// Force this picture shape.
    SetAspect(AspectOverride),
    /// Step to the next scaling mode.
    NextScaling,
    /// Step to the next aspect override.
    NextAspect,
    /// Show or hide the stats overlay.
    ToggleStats,
    /// Show or hide the status bar.
    ToggleStatusBar,
    /// Turn in-between pictures on or off.
    ToggleFrameGeneration,
    /// Use NVIDIA's runtime from this folder, or none. The window has checked the folder.
    SetNvidiaFolder(Option<PathBuf>),
    /// Show a message the window produced.
    ShowStatus(String),
    /// The window has this size now.
    WindowResized(WindowSize),
    /// The stats overlay is being dragged here.
    MoveStatsOverlay(OverlayOffset),
    /// The stats overlay was dropped.
    FinishStatsOverlayMove,
}

/// Something the window must do.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Show the system's camera and microphone question.
    AskPermission,
    /// List the capture devices in the background.
    ListDevices,
    /// Start a session in the background, after the sessions stopped before it are gone.
    Start(StartRequest),
    /// Stop this session in the background.
    Stop(SessionId),
    /// Restart the audio of this session with this input (or matching by name).
    RestartAudio {
        /// The session.
        session: SessionId,
        /// Its device.
        device: CaptureDevice,
        /// The input to use.
        input_name: Option<String>,
    },
    /// Read the HDMI input of this session's device in the background.
    ReadHdmiInput {
        /// The session.
        session: SessionId,
        /// Its device.
        device: CaptureDevice,
    },
    /// Write these settings to the settings file.
    Save(Box<Settings>),
    /// Pass the audio settings on to the audio.
    SetAudio {
        /// Output volume, 0–1.
        volume: f32,
        /// Whether the sound is muted.
        is_muted: bool,
        /// Extra audio delay in milliseconds.
        av_offset_ms: i32,
    },
    /// Pass the picture fit on to the video view.
    SetPictureFit(ScalingMode, AspectOverride),
    /// Pass frame generation on to the video view.
    SetFrameGeneration {
        /// Whether in-between pictures are wanted.
        is_on: bool,
        /// NVIDIA's runtime folder, if one is in use.
        nvidia_folder: Option<PathBuf>,
    },
    /// Forget the frames and statistics of the session that ended.
    ClearPicture,
}

/// Where the capture stands.
#[derive(Debug)]
enum Phase {
    Idle,
    Starting { session: SessionId, device: CaptureDevice },
    Running { session: SessionId, facts: Box<SessionFacts> },
}

/// The player's state. See the module documentation.
#[derive(Debug)]
pub struct PlayerState {
    settings: Settings,
    saves: SaveSchedule,
    permission_step: PermissionStep,
    devices: Vec<CaptureDevice>,
    phase: Phase,
    start_error: Option<String>,
    last_session: u64,
    input_timing: InputTimingState,
    status: Option<(String, Instant)>,
    /// The time of the command being handled.
    now: Instant,
    effects: Vec<Effect>,
}

impl PlayerState {
    /// A state with `settings`, writing them at most once per `save_interval`.
    pub fn new(settings: Settings, save_interval: Duration) -> Self {
        Self {
            settings,
            saves: SaveSchedule::new(save_interval),
            permission_step: PermissionStep::default(),
            devices: Vec::new(),
            phase: Phase::Idle,
            start_error: None,
            last_session: 0,
            input_timing: InputTimingState::default(),
            status: None,
            now: Instant::now(),
            effects: Vec::new(),
        }
    }

    /// Writes the settings at most once per `save_interval` from now on. Window tests write
    /// every change at once, so they can read the file right after a click.
    #[cfg(test)]
    pub fn set_save_interval(&mut self, save_interval: Duration) {
        self.saves = SaveSchedule::new(save_interval);
    }

    /// Applies `command`, which happened at `now`, and returns what the window must do.
    pub fn handle(&mut self, command: Command, now: Instant) -> Vec<Effect> {
        self.now = now;
        match command {
            Command::Tick(presence) => self.tick(presence),
            Command::Closing => self.save_now(),
            Command::PermissionChecked(access) => self.permission_checked(access),
            Command::DevicesListed(devices) => self.devices_listed(devices),
            Command::StartFinished(session, result) => self.start_finished(session, result),
            Command::AudioRestarted(session, audio) => self.audio_restarted(session, audio),
            Command::HdmiInputRead(session, timing) => self.hdmi_input_read(session, timing),
            command => self.handle_choice(command),
        }
        std::mem::take(&mut self.effects)
    }

    // ----- what the window draws from -----------------------------------

    /// The settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The capture devices listed last.
    pub fn devices(&self) -> &[CaptureDevice] {
        &self.devices
    }

    /// The running session, if there is one.
    pub fn session(&self) -> Option<&SessionFacts> {
        match &self.phase {
            Phase::Running { facts, .. } => Some(facts),
            Phase::Idle | Phase::Starting { .. } => None,
        }
    }

    /// Whether a session is starting.
    pub fn is_starting(&self) -> bool {
        matches!(self.phase, Phase::Starting { .. })
    }

    /// Why the last start failed, until the next one.
    pub fn start_error(&self) -> Option<&str> {
        self.start_error.as_deref()
    }

    /// Where this launch stands with the camera permission.
    pub fn permission_step(&self) -> PermissionStep {
        self.permission_step
    }

    /// The HDMI input timing of the running session's device, if it was read.
    pub fn input_reading(&self) -> Option<VendorTiming> {
        self.session().and_then(|facts| self.input_timing.reading_for(&facts.device.unique_id))
    }

    /// The status message to show, if one is up.
    pub fn status_text(&self) -> Option<&str> {
        self.status.as_ref().map(|(text, _)| text.as_str())
    }

    /// Whether the running session's mode is the saved one, not an automatic choice.
    pub fn has_saved_mode(&self) -> bool {
        self.session().is_some_and(|facts| facts.choice_source == ChoiceSource::Saved)
    }

    // ----- the tick, permissions and devices ----------------------------

    fn tick(&mut self, presence: SignalPresence) {
        if self.status.as_ref().is_some_and(|(_, shown)| self.now - *shown > STATUS_DURATION) {
            self.status = None;
        }
        if self.saves.is_due(self.now) {
            self.save_now();
        }
        let Phase::Running { session, facts } = &self.phase else { return };
        if !facts.can_read_hdmi_input || !self.input_timing.is_read_due(presence, self.now) {
            return;
        }
        let read = Effect::ReadHdmiInput { session: *session, device: facts.device.clone() };
        self.input_timing.start_read(presence, self.now);
        self.effects.push(read);
    }

    fn permission_checked(&mut self, access: AccessState) {
        tracing::info!(event = "permissions", camera = ?access, "hwtest");
        self.permission_step = self.permission_step.after(access);
        match self.permission_step {
            PermissionStep::UseCamera => self.effects.push(Effect::ListDevices),
            PermissionStep::Ask => self.effects.push(Effect::AskPermission),
            PermissionStep::NotChecked
            | PermissionStep::ShowRefused
            | PermissionStep::ShowUnanswered => {}
        }
    }

    fn devices_listed(&mut self, devices: Vec<CaptureDevice>) {
        let names: Vec<&str> = devices.iter().map(|device| device.name.as_str()).collect();
        tracing::info!(event = "devices", count = names.len(), names = ?names, "hwtest");
        self.devices = devices;
        let is_listed = |device: &CaptureDevice| {
            self.devices.iter().any(|listed| listed.unique_id == device.unique_id)
        };
        let is_gone = match &self.phase {
            Phase::Idle => false,
            Phase::Starting { device, .. } => !is_listed(device),
            Phase::Running { facts, .. } => !is_listed(&facts.device),
        };
        if is_gone {
            tracing::info!(event = "device_lost", "hwtest");
            // A start still running for this device is now stale; its result is thrown away.
            self.stop_session();
            self.show_status("Capture device disconnected");
        }
        if !self.is_starting() {
            self.start_preferred_device();
        }
    }

    /// Starts the device to use now, if that is not the one running.
    fn start_preferred_device(&mut self) {
        let active_id = self.session().map(|facts| facts.device.unique_id.as_str());
        let to_start = device_to_start(
            &self.devices,
            self.settings.last_device_id.as_deref(),
            self.settings.last_device_model_id.as_deref(),
            active_id,
        )
        .cloned();
        if let Some(device) = to_start {
            self.start(device);
        }
    }

    // ----- starting and stopping ----------------------------------------

    /// Starts `device` in a new session, stopping the one that runs now.
    fn start(&mut self, device: CaptureDevice) {
        let is_same_device =
            self.session().is_some_and(|facts| facts.device.unique_id == device.unique_id);
        let known_input_resolution = self.input_timing.followed_resolution(is_same_device);
        self.stop_session();
        self.last_session += 1;
        let session = SessionId(self.last_session);
        self.start_error = None;
        self.effects.push(Effect::Start(StartRequest {
            session,
            preferences: self.settings.negotiation_preferences(&device.model_id),
            known_input_resolution,
            remembered_audio_input: self.settings.audio_pairings.get(&device.name).cloned(),
            device: device.clone(),
        }));
        self.phase = Phase::Starting { session, device };
    }

    /// Stops the running session and forgets a starting one.
    fn stop_session(&mut self) {
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        if let Phase::Running { session, .. } = phase {
            self.effects.push(Effect::Stop(session));
        }
        self.input_timing.clear();
        self.effects.push(Effect::ClearPicture);
    }

    /// Starts the running session's device again, so the mode policy chooses anew.
    fn restart(&mut self) {
        if let Some(device) = self.session().map(|facts| facts.device.clone()) {
            self.start(device);
        }
    }

    fn start_finished(&mut self, session: SessionId, result: Result<Box<SessionFacts>, String>) {
        let is_current =
            matches!(&self.phase, Phase::Starting { session: current, .. } if *current == session);
        if !is_current {
            // Stopped or replaced while it started: what it set up is not wanted.
            if result.is_ok() {
                self.effects.push(Effect::Stop(session));
            }
            return;
        }
        match result {
            Ok(facts) => self.session_started(session, facts),
            Err(message) => {
                tracing::warn!(%message, "could not start capture");
                tracing::info!(event = "capture_failed", message = message.as_str(), "hwtest");
                self.start_error = Some(message);
                self.phase = Phase::Idle;
            }
        }
    }

    fn session_started(&mut self, session: SessionId, facts: Box<SessionFacts>) {
        if let NegotiationOutcome::Substituted { actual, .. } = &facts.report.outcome {
            self.show_status(&format!("Device chose a different mode: {actual}"));
        }
        log_session_start(&facts);
        // Only remember a device the user chose or that is the remembered one. A fallback
        // started while the preferred stick was unplugged must not replace it, or the stick
        // could never take the picture back when replugged.
        if self.is_preferred_or_unset(&facts.device) {
            self.remember_preferred_device(&facts.device);
        }
        let device_id = &facts.device.unique_id;
        self.input_timing.start_capture(device_id, facts.input_timing, facts.input_resolution);
        self.phase = Phase::Running { session, facts };
    }

    fn audio_restarted(&mut self, session: SessionId, audio: AudioFacts) {
        if let Phase::Running { session: current, facts } = &mut self.phase
            && *current == session
        {
            facts.audio = audio;
        }
    }

    fn hdmi_input_read(&mut self, session: SessionId, timing: Option<VendorTiming>) {
        let Phase::Running { session: current, facts } = &self.phase else {
            self.input_timing.abandon_read();
            return;
        };
        if *current != session {
            self.input_timing.abandon_read();
            return;
        }
        let device_id = facts.device.unique_id.clone();
        if self.input_timing.finish_read(device_id, timing) {
            log_input_timing(timing);
        }
        self.follow_input_resolution(timing);
    }

    /// Restarts the session when the input has settled on a resolution that automatic mode
    /// would capture differently. A saved mode stays (the mode policy decides).
    fn follow_input_resolution(&mut self, timing: Option<VendorTiming>) {
        let Some((width, height)) = self.input_timing.observe_resolution(timing) else { return };
        let Some(facts) = self.session() else { return };
        let preferences = self.settings.negotiation_preferences(&facts.device.model_id);
        let current = ModeDecision { choice: facts.choice.clone(), source: facts.choice_source };
        if mode_for_new_input(&facts.modes, &preferences, &current, (width, height)).is_none() {
            return;
        }
        self.show_status(&format!("Input is {width}×{height}: changing video mode"));
        self.restart();
    }

    // ----- what the user chose ------------------------------------------

    fn handle_choice(&mut self, command: Command) {
        match command {
            Command::SelectDevice(unique_id) => self.select_device(&unique_id),
            Command::NextDevice => self.next_device(),
            Command::ChangeMode(change) => self.change_mode(change),
            Command::NextResolution => self.next_resolution(),
            Command::SetAutomaticMode(true) => self.use_automatic_mode(),
            Command::SetAutomaticMode(false) => self.keep_current_mode(),
            Command::ToggleCompressedModes => self.toggle_compressed_modes(),
            Command::SetRefreshCeiling(hz) => self.set_refresh_ceiling(hz),
            Command::SelectAudioInput(input_name) => self.select_audio_input(input_name),
            Command::ReopenAudio => self.reopen_audio(),
            command => self.handle_view_choice(command),
        }
    }

    fn handle_view_choice(&mut self, command: Command) {
        match command {
            Command::ToggleMute => self.toggle_mute(),
            Command::ChangeVolume(step) => self.change_volume(step),
            Command::ChangeAvOffset(step_ms) => self.change_av_offset(step_ms),
            Command::SetScaling(mode) => self.set_picture_fit(mode, self.settings.aspect_override),
            Command::SetAspect(aspect) => self.set_picture_fit(self.settings.scaling_mode, aspect),
            Command::NextScaling => {
                let next = self.settings.scaling_mode.next();
                self.set_picture_fit(next, self.settings.aspect_override);
            }
            Command::NextAspect => {
                let next = self.settings.aspect_override.next();
                self.set_picture_fit(self.settings.scaling_mode, next);
            }
            Command::ToggleStats => {
                self.settings.show_stats = !self.settings.show_stats;
                self.settings_changed();
            }
            Command::ToggleStatusBar => {
                self.settings.show_status_bar = !self.settings.show_status_bar;
                self.settings_changed();
            }
            command => self.handle_window_report(command),
        }
    }

    fn handle_window_report(&mut self, command: Command) {
        match command {
            Command::ToggleFrameGeneration => {
                self.settings.frame_generation = !self.settings.frame_generation;
                self.frame_generation_changed();
            }
            Command::SetNvidiaFolder(folder) => {
                self.settings.nvidia_runtime_folder = folder;
                self.frame_generation_changed();
            }
            Command::ShowStatus(text) => self.show_status(&text),
            // Written when the window closes, like the rest.
            Command::WindowResized(size) => self.settings.window_size = Some(size),
            Command::MoveStatsOverlay(offset) => self.settings.stats_overlay = offset,
            Command::FinishStatsOverlayMove => self.settings_changed(),
            _ => {}
        }
    }

    fn select_device(&mut self, unique_id: &str) {
        let is_active = self.session().is_some_and(|facts| facts.device.unique_id == unique_id);
        if self.is_starting() || is_active {
            return;
        }
        let found = self.devices.iter().find(|device| device.unique_id == unique_id).cloned();
        let Some(device) = found else {
            self.show_status("That device is no longer connected");
            return;
        };
        self.switch_to(device);
    }

    fn next_device(&mut self) {
        if self.devices.is_empty() || self.is_starting() {
            return;
        }
        let current_index = self.session().and_then(|facts| {
            self.devices.iter().position(|device| device.unique_id == facts.device.unique_id)
        });
        let next_index = current_index.map_or(0, |index| (index + 1) % self.devices.len());
        self.switch_to(self.devices[next_index].clone());
    }

    /// Starts `device` because the user asked for it, and returns to it after an unplug.
    fn switch_to(&mut self, device: CaptureDevice) {
        self.show_status(&format!("Switching to {}", device.name));
        self.remember_preferred_device(&device);
        self.start(device);
    }

    /// True if `device` is the remembered one (by id or model), or nothing is remembered yet.
    fn is_preferred_or_unset(&self, device: &CaptureDevice) -> bool {
        let Some(preferred_id) = &self.settings.last_device_id else {
            return true;
        };
        *preferred_id == device.unique_id
            || self.settings.last_device_model_id.as_deref() == Some(device.model_id.as_str())
    }

    fn remember_preferred_device(&mut self, device: &CaptureDevice) {
        self.settings.last_device_id = Some(device.unique_id.clone());
        self.settings.last_device_model_id = Some(device.model_id.clone());
        self.settings_changed();
    }

    // ----- video modes --------------------------------------------------

    fn change_mode(&mut self, change: ModeChange) {
        let Some(facts) = self.session() else { return };
        if let Some(choice) = apply_mode_change(&facts.modes, &facts.choice, change) {
            self.lock_mode(&choice);
        }
    }

    /// Steps to the next resolution the mode selects list and locks it (D-019).
    fn next_resolution(&mut self) {
        let Some(facts) = self.session() else { return };
        let Some(options) = ModeOptions::for_choice(&facts.modes, &facts.choice) else { return };
        if let Some(next) = options.next_resolution() {
            self.change_mode(ModeChange::Resolution(next));
        }
    }

    /// Turns automatic mode off without changing the picture: saves the mode in use.
    fn keep_current_mode(&mut self) {
        if let Some(choice) = self.session().map(|facts| facts.choice.clone()) {
            self.lock_mode(&choice);
        }
    }

    /// Saves `choice` for the running device's model and captures in it.
    fn lock_mode(&mut self, choice: &ModeChoice) {
        let Phase::Running { facts, .. } = &mut self.phase else { return };
        let is_in_use = facts.choice == *choice;
        if is_in_use {
            // No restart needed, but the mode in use is now the saved one.
            facts.choice_source = ChoiceSource::Saved;
        }
        let model_id = facts.device.model_id.clone();
        self.settings.lock_mode(&model_id, choice);
        self.settings_changed();
        self.show_status(&format!("Mode: {}", mode_summary(&choice.mode, choice.requested_fps())));
        // The saved mode is in the settings now, so the mode policy picks it.
        if !is_in_use {
            self.restart();
        }
    }

    /// Forgets the saved mode so the mode policy chooses again.
    fn use_automatic_mode(&mut self) {
        let Some(model_id) = self.session().map(|facts| facts.device.model_id.clone()) else {
            return;
        };
        self.settings.saved_modes.remove(&model_id);
        self.settings_changed();
        self.show_status("Mode: automatic");
        self.restart();
    }

    /// Both negotiation settings only matter when a mode is chosen, so an automatic session
    /// restarts to apply them; a saved mode stays.
    fn toggle_compressed_modes(&mut self) {
        self.settings.allow_compressed_modes = !self.settings.allow_compressed_modes;
        self.settings_changed();
        self.restart_if_automatic();
    }

    fn set_refresh_ceiling(&mut self, hz: f64) {
        if (self.settings.display_refresh_hz - hz).abs() < f64::EPSILON {
            return;
        }
        self.settings.display_refresh_hz = hz;
        self.settings_changed();
        self.restart_if_automatic();
    }

    fn restart_if_automatic(&mut self) {
        let is_automatic =
            self.session().is_some_and(|facts| facts.choice_source == ChoiceSource::Automatic);
        if is_automatic {
            self.restart();
        }
    }

    // ----- audio and picture --------------------------------------------

    fn select_audio_input(&mut self, input_name: Option<String>) {
        let Phase::Running { session, facts } = &self.phase else { return };
        let (session, device) = (*session, facts.device.clone());
        if let Some(name) = &input_name {
            self.settings.audio_pairings.insert(device.name.clone(), name.clone());
            self.show_status(&format!("Audio input: {name}"));
        } else {
            self.settings.audio_pairings.remove(&device.name);
            self.show_status("Audio input: automatic");
        }
        self.settings_changed();
        self.effects.push(Effect::RestartAudio { session, device, input_name });
    }

    fn reopen_audio(&mut self) {
        let Phase::Running { session, facts } = &self.phase else { return };
        let (session, device) = (*session, facts.device.clone());
        let input_name = self.settings.audio_pairings.get(&device.name).cloned();
        self.effects.push(Effect::RestartAudio { session, device, input_name });
    }

    fn toggle_mute(&mut self) {
        let is_muted = self.settings.toggle_mute();
        self.show_status(if is_muted { "Muted" } else { "Sound on" });
        self.audio_changed();
    }

    fn change_volume(&mut self, step: f32) {
        let volume = self.settings.change_volume(step);
        self.show_status(&format!("Volume {:.0} %", volume * 100.0));
        self.audio_changed();
    }

    fn change_av_offset(&mut self, step_ms: i32) {
        let offset = self.settings.change_av_offset(step_ms);
        self.show_status(&format!("Audio offset {offset:+} ms"));
        self.audio_changed();
    }

    fn audio_changed(&mut self) {
        self.effects.push(Effect::SetAudio {
            volume: self.settings.volume,
            is_muted: self.settings.is_muted,
            av_offset_ms: self.settings.av_offset_ms,
        });
        self.settings_changed();
    }

    fn set_picture_fit(&mut self, scaling: ScalingMode, aspect: AspectOverride) {
        if scaling != self.settings.scaling_mode {
            self.show_status(&format!("Scaling: {}", scaling.label()));
        }
        if aspect != self.settings.aspect_override {
            self.show_status(&format!("Aspect: {}", aspect.label()));
        }
        self.settings.scaling_mode = scaling;
        self.settings.aspect_override = aspect;
        self.effects.push(Effect::SetPictureFit(scaling, aspect));
        self.settings_changed();
    }

    fn frame_generation_changed(&mut self) {
        self.effects.push(Effect::SetFrameGeneration {
            is_on: self.settings.frame_generation,
            nvidia_folder: self.settings.nvidia_runtime_folder.clone(),
        });
        self.settings_changed();
    }

    // ----- small helpers ------------------------------------------------

    fn show_status(&mut self, text: &str) {
        tracing::info!(event = "status", text, "hwtest");
        self.status = Some((text.to_string(), self.now));
    }

    /// Notes that the settings changed; they are written now, or by a later tick when the
    /// last write was very recent.
    fn settings_changed(&mut self) {
        if self.saves.changed(self.now) {
            self.save_now();
        }
    }

    fn save_now(&mut self) {
        self.effects.push(Effect::Save(Box::new(self.settings.clone())));
        self.saves.saved(self.now);
    }
}

/// Logs a session start, for hardware tests.
fn log_session_start(facts: &SessionFacts) {
    tracing::info!(
        event = "capture_started",
        device = facts.device.name.as_str(),
        mode = facts.report.active_mode.to_string().as_str(),
        fps = facts.report.active_fps,
        outcome = outcome_name(&facts.report.outcome),
        usb_speed = ?facts.usb_speed,
        audio_input = ?facts.audio.input_name,
        audio_running = facts.audio.description.is_some(),
        audio_problem = ?facts.audio.problem,
        "hwtest"
    );
}

fn outcome_name(outcome: &NegotiationOutcome) -> &'static str {
    match outcome {
        NegotiationOutcome::Exact => "Exact",
        NegotiationOutcome::Substituted { .. } => "Substituted",
    }
}

#[cfg(test)]
mod tests;
