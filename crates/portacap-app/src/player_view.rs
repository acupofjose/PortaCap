//! The main window: owns the capture and audio state, reacts to keys and
//! hot-plug events, and draws the overlays on top of the video view.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::platform;
use crate::platform::{CaptureSinks, CapturedFrame, HotplugWatcher};
use audio_passthrough::PassthroughControl;
use capture_core::{
    CadenceSnapshot, CadenceTracker, CaptureDevice, FrameMailbox, ModeChoice, NegotiationOutcome,
    NoPictureGate, PermissionStep, SignalPresence, SignalReport, delivery_shortfall,
    device_to_start, monotonic_micros,
};
use display_geometry::{AspectOverride, ScalingMode};
use fake_capture::Scenario;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, Subscription, Window, div, prelude::*,
};

use gpui_kit::component::{
    IconName, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    menu::AppMenuBar,
};

use crate::actions::{self, PLAYER_CONTEXT};
use crate::capture_control::{self, ActiveCapture, AudioState, StartPlan};
use crate::help_text;
use crate::nvidia_setup::NvidiaSetup;
use crate::overlays;
use crate::settings::{self, Settings, WindowSize};
use crate::settings_sheet::SettingsSheet;
use crate::touch_layout;
use crate::video_view::VideoView;

mod chrome;
mod edge_swipe;
mod input_timing;
mod nvidia_actions;
mod panel_actions;
mod pointer_hiding;
mod stats_overlay;
mod telemetry;

/// How often overlays and the "no picture" check refresh.
const OVERLAY_REFRESH: Duration = Duration::from_millis(250);
/// Frames that must arrive after a capture starts before its rate is judged against the mode.
const MIN_FRAMES_BEFORE_DELIVERY_CHECK: u64 = 180;
/// In full screen, the mouse pointer hides after this long without moving. The settings button
/// uses the same delay.
const CURSOR_HIDE_DELAY: Duration = Duration::from_secs(2);
/// After launch, the settings button stays visible this long even if the mouse never moves,
/// so a new user sees where settings are.
const SETTINGS_BUTTON_LAUNCH_DURATION: Duration = Duration::from_secs(10);
/// How long a status toast stays up.
const STATUS_DURATION: Duration = Duration::from_secs(2);
/// Volume change per key press.
const VOLUME_STEP: f32 = 0.05;
/// A/V offset change per key press, and its limits.
const AV_OFFSET_STEP_MS: i32 = 5;
/// The negative end is -5 ms because a lower offset shrinks the audio buffer target to about
/// 5 ms, which is below what the output callbacks need: the hardware test measured over 200
/// underruns (audible dropouts) at -10 ms and none at -5 ms.
const AV_OFFSET_RANGE_MS: std::ops::RangeInclusive<i32> = -5..=200;

/// Things that happen off the UI thread and need the view's attention.
#[derive(Clone, Copy)]
enum BackgroundEvent {
    /// A capture device was plugged in or out.
    DevicesChanged,
    /// The user answered the camera/microphone prompt.
    PermissionsAnswered,
    /// The iPad's audio session was interrupted and freed again, or its route changed, so
    /// the sound streams have to be opened again.
    AudioSessionChanged,
}

/// The root view.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent on/off facts about the window (starting, stats, sheet, pointer)"
)]
pub struct PlayerView {
    settings: Settings,
    focus_handle: FocusHandle,
    video_view: Entity<VideoView>,
    frames: FrameMailbox<CapturedFrame>,
    cadence: Arc<Mutex<CadenceTracker>>,
    wake_video: UnboundedSender<()>,
    background_events: UnboundedSender<BackgroundEvent>,
    audio_control: PassthroughControl,
    fake_scenario: Option<Scenario>,
    /// Where this launch stands with the camera permission.
    permission_step: PermissionStep,
    devices: Vec<CaptureDevice>,
    active: Option<ActiveCapture>,
    is_starting: bool,
    start_error: Option<String>,
    /// Mailbox drop count when the current session started.
    dropped_frames_baseline: u64,
    /// Mailbox lost-picture count when the current session started.
    lost_pictures_baseline: u64,
    status: Option<(String, Instant)>,
    show_stats: bool,
    /// Whether the settings sheet should be on screen.
    is_settings_open: bool,
    /// Audio inputs for the settings sheet, listed in the background. Listing them asks the
    /// system's audio service and takes milliseconds, too slow for every frame the sheet is
    /// drawn: doing that stalled the UI and dropped about 100 frames a second (2026-11-24,
    /// MS2130).
    audio_input_names: Vec<String>,
    /// Set when the sheet opens, so the audio inputs are listed again.
    needs_audio_input_refresh: bool,
    /// The settings sheet's content view, kept so it remembers its tab.
    settings_sheet: Option<Entity<SettingsSheet>>,
    /// Getting NVIDIA's runtime from inside the app.
    nvidia_setup: NvidiaSetup,
    /// The menus drawn in the title bar, where the system shows no menu bar of its own.
    menu_bar: Option<Entity<AppMenuBar>>,
    /// When the mouse last moved over the window, for hiding the pointer in full screen
    /// and the settings button everywhere.
    last_mouse_move: Instant,
    /// A touch pan that may be a swipe from the left edge (`edge_swipe.rs`).
    edge_pan: edge_swipe::EdgePan,
    /// When the window last became the one in use; the pointer's hide delay starts over then.
    window_activated_at: Instant,
    /// When this view was created, for showing the settings button at launch.
    launched_at: Instant,
    /// Seconds between periodic stats log lines (`PORTACAP_LOG_STATS`), if enabled.
    stats_log_interval: Option<Duration>,
    last_stats_log: Instant,
    last_logged_presence: Option<SignalPresence>,
    /// Delays the no-picture popup; telemetry still sees the raw presence.
    no_picture_gate: NoPictureGate,
    /// The HDMI input timing, for devices that can be asked for it.
    input_timing: input_timing::InputTimingState,
    was_pointer_hidden: bool,
    smoke_test_deadline: Option<Instant>,
    /// A drag of the stats overlay in progress.
    overlay_drag: Option<stats_overlay::OverlayDrag>,
    /// Keeps `settings.window_size` up to date as the window is resized.
    _window_size_watch: Subscription,
    /// Saves the settings (window size included) when the window closes or the app quits.
    _save_on_close: Subscription,
    /// Hides the pointer afresh after the window was left and come back to.
    _activation_watch: Subscription,
    /// Takes the keyboard back when what had it is no longer drawn.
    _focus_lost_watch: Subscription,
    _hotplug: Option<HotplugWatcher>,
    _audio_session_watch: platform::AudioSessionWatcher,
    /// Keeps the display awake while the app is open (a player with a controller never
    /// touches the Mac), and keeps App Nap from slowing the app's timers and drawing while its
    /// window is covered or in the background: the game keeps playing there.
    _display_awake: platform::DisplayAwake,
}

impl PlayerView {
    /// Builds the view, starts the background loops and asks for permission.
    /// `fake_scenario` (from `PORTACAP_FAKE`) swaps real hardware for test devices.
    pub fn new(
        settings: Settings,
        fake_scenario: Option<Scenario>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let frames = FrameMailbox::new();
        let cadence = Arc::new(Mutex::new(CadenceTracker::new()));
        let video_view = cx.new(|_| {
            let mut video = VideoView::new(
                frames.clone(),
                Arc::clone(&cadence),
                ScalingMode::from_label(&settings.scaling_mode).unwrap_or_default(),
                AspectOverride::from_label(&settings.aspect_override).unwrap_or_default(),
            );
            video.set_frame_generation(
                settings.frame_generation,
                settings.nvidia_runtime_folder.as_deref(),
            );
            video
        });
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let wake_video = spawn_video_waker(&video_view, cx);
        let background_events = spawn_event_loop(cx);
        spawn_overlay_ticker(cx);

        let smoke_test_deadline = std::env::var("PORTACAP_SMOKE")
            .ok()
            .and_then(|seconds| seconds.parse::<u64>().ok())
            .map(|seconds| Instant::now() + Duration::from_secs(seconds));
        let audio_control = PassthroughControl::new(
            settings.volume,
            settings.is_muted,
            settings.av_offset_ms.clamp(*AV_OFFSET_RANGE_MS.start(), *AV_OFFSET_RANGE_MS.end()),
        );

        let hotplug_sender = background_events.clone();
        let hotplug = HotplugWatcher::start(move || {
            let _ = hotplug_sender.unbounded_send(BackgroundEvent::DevicesChanged);
        });
        let audio_session_sender = background_events.clone();
        let audio_session_watch = platform::AudioSessionWatcher::start(move || {
            let _ = audio_session_sender.unbounded_send(BackgroundEvent::AudioSessionChanged);
        });

        let window_size_watch =
            cx.observe_window_bounds(window, |view, window, _| view.remember_window_size(window));
        let save_on_close = cx.on_release(|view, _| view.settings.save());
        let activation_watch =
            cx.observe_window_activation(window, Self::window_activation_changed);
        // A mode select's open menu holds the keyboard. Closing the sheet or losing the
        // device takes the menu off screen, and no shortcut would arrive any more.
        let focus_lost_watch = cx.on_focus_lost(window, |view, window, cx| {
            view.focus_player(window, cx);
        });

        let mut view = Self {
            show_stats: settings.show_stats,
            settings,
            focus_handle,
            video_view,
            frames,
            cadence,
            wake_video,
            background_events,
            audio_control,
            fake_scenario,
            permission_step: PermissionStep::default(),
            devices: Vec::new(),
            active: None,
            is_starting: false,
            start_error: None,
            dropped_frames_baseline: 0,
            lost_pictures_baseline: 0,
            status: None,
            is_settings_open: false,
            overlay_drag: None,
            _window_size_watch: window_size_watch,
            _save_on_close: save_on_close,
            _activation_watch: activation_watch,
            _focus_lost_watch: focus_lost_watch,
            settings_sheet: None,
            nvidia_setup: NvidiaSetup::new(
                &platform::graphics_cards(),
                settings::nvidia_download_folder(),
            ),
            menu_bar: actions::HAS_WINDOW_MENU_BAR.then(|| AppMenuBar::new(cx)),
            audio_input_names: Vec::new(),
            needs_audio_input_refresh: false,
            last_mouse_move: Instant::now(),
            edge_pan: edge_swipe::EdgePan::default(),
            window_activated_at: Instant::now(),
            launched_at: Instant::now(),
            stats_log_interval: telemetry::stats_log_interval_from_env(),
            last_stats_log: Instant::now(),
            last_logged_presence: None,
            no_picture_gate: NoPictureGate::default(),
            input_timing: input_timing::InputTimingState::default(),
            was_pointer_hidden: false,
            smoke_test_deadline,
            _hotplug: Some(hotplug),
            _audio_session_watch: audio_session_watch,
            _display_awake: platform::DisplayAwake::begin(
                "Showing live video from a capture device",
            ),
        };
        view.check_permissions(cx);
        view
    }

    // ----- permissions and devices -------------------------------------

    fn check_permissions(&mut self, cx: &mut Context<Self>) {
        if self.fake_scenario.is_some() {
            // The fake device needs no camera; skip the prompt for demos and CI.
            self.permission_step = PermissionStep::UseCamera;
            self.refresh_devices(cx);
            return;
        }
        let access = platform::camera_access();
        tracing::info!(event = "permissions", camera = ?access, "hwtest");
        self.permission_step = self.permission_step.after(access);
        match self.permission_step {
            PermissionStep::UseCamera => self.refresh_devices(cx),
            PermissionStep::Ask => {
                let events = self.background_events.clone();
                platform::request_camera_and_microphone(move |_, _| {
                    let _ = events.unbounded_send(BackgroundEvent::PermissionsAnswered);
                });
            }
            PermissionStep::NotChecked
            | PermissionStep::ShowRefused
            | PermissionStep::ShowUnanswered => cx.notify(),
        }
    }

    fn handle_background_event(&mut self, event: BackgroundEvent, cx: &mut Context<Self>) {
        match event {
            BackgroundEvent::DevicesChanged => self.refresh_devices(cx),
            BackgroundEvent::PermissionsAnswered => self.check_permissions(cx),
            BackgroundEvent::AudioSessionChanged => {
                let Some(active) = self.active.as_ref() else { return };
                let remembered = self.settings.audio_pairings.get(&active.device.name).cloned();
                self.restart_audio(remembered, cx);
            }
        }
    }

    /// Re-lists devices in the background, then reacts to what changed.
    /// Lists the audio inputs on a background thread for the settings sheet.
    fn refresh_audio_inputs(&mut self, cx: &mut Context<Self>) {
        if self.fake_scenario.is_some() {
            return;
        }
        let listing = cx.background_executor().spawn(async { platform::audio_input_names() });
        cx.spawn(async move |this, cx| {
            let names = listing.await;
            let _ = this.update(cx, |this, cx| {
                if this.audio_input_names != names {
                    this.audio_input_names = names;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        self.refresh_audio_inputs(cx);
        let fake_scenario = self.fake_scenario;
        let listing = cx
            .background_executor()
            .spawn(async move { capture_control::list_devices(fake_scenario) });
        cx.spawn(async move |this, cx| {
            let devices = listing.await;
            let _ = this.update(cx, |this, cx| this.apply_device_list(devices, cx));
        })
        .detach();
    }

    fn apply_device_list(&mut self, devices: Vec<CaptureDevice>, cx: &mut Context<Self>) {
        self.devices = devices;
        let names: Vec<&str> = self.devices.iter().map(|device| device.name.as_str()).collect();
        tracing::info!(event = "devices", count = names.len(), names = ?names, "hwtest");
        let active_is_gone = self.active.as_ref().is_some_and(|active| {
            !self.devices.iter().any(|device| device.unique_id == active.device.unique_id)
        });
        if active_is_gone {
            tracing::info!(event = "device_lost", "hwtest");
            self.stop_active(cx);
            self.show_status("Capture device disconnected");
        }
        if !self.is_starting {
            let active_id = self.active.as_ref().map(|active| active.device.unique_id.as_str());
            let to_start = device_to_start(
                &self.devices,
                self.settings.last_device_id.as_deref(),
                self.settings.last_device_model_id.as_deref(),
                active_id,
            )
            .cloned();
            if let Some(device) = to_start {
                self.start_device(device, None, cx);
            }
        }
        cx.notify();
    }

    // ----- starting and stopping ----------------------------------------

    /// Starts `device`, stopping whatever runs now. All blocking work runs
    /// in the background; the old session is torn down there first so two
    /// sessions never fight over one device.
    fn start_device(
        &mut self,
        device: CaptureDevice,
        mode_override: Option<ModeChoice>,
        cx: &mut Context<Self>,
    ) {
        let previous = self.active.take();
        self.is_starting = true;
        self.start_error = None;
        self.reset_frame_state(cx);

        let is_same_device =
            previous.as_ref().is_some_and(|previous| previous.device.unique_id == device.unique_id);
        let plan = StartPlan {
            preferences: self.settings.negotiation_preferences(&device.model_id),
            known_input_resolution: self.input_timing.followed_resolution(is_same_device),
            remembered_audio_input: self.settings.audio_pairings.get(&device.name).cloned(),
            device,
            mode_override,
            fake_scenario: self.fake_scenario,
            sinks: self.capture_sinks(),
            audio_control: self.audio_control.clone(),
        };
        let starting = cx.background_executor().spawn(async move {
            drop(previous);
            capture_control::start_device(plan)
        });
        cx.spawn(async move |this, cx| {
            let result = starting.await;
            let _ = this.update(cx, |this, cx| this.finish_start(result, cx));
        })
        .detach();
        cx.notify();
    }

    /// True if `device` is the remembered one (by id or model), or nothing is remembered yet.
    fn is_preferred_or_unset(&self, device: &CaptureDevice) -> bool {
        let Some(preferred_id) = &self.settings.last_device_id else {
            return true;
        };
        *preferred_id == device.unique_id
            || self.settings.last_device_model_id.as_deref() == Some(device.model_id.as_str())
    }

    /// Makes `device` the one PortaCap returns to after it was unplugged.
    pub(super) fn remember_preferred_device(&mut self, device: &CaptureDevice) {
        self.settings.last_device_id = Some(device.unique_id.clone());
        self.settings.last_device_model_id = Some(device.model_id.clone());
        self.settings.save();
    }

    fn finish_start(&mut self, result: Result<ActiveCapture, String>, cx: &mut Context<Self>) {
        self.is_starting = false;
        match result {
            Ok(active) => {
                if let NegotiationOutcome::Substituted { actual, .. } = &active.report.outcome {
                    self.show_status(&format!("Device chose a different mode: {actual}"));
                }
                tracing::info!(
                    event = "capture_started",
                    device = active.device.name.as_str(),
                    mode = active.report.active_mode.to_string().as_str(),
                    fps = active.report.active_fps,
                    outcome = outcome_name(&active.report.outcome),
                    usb_speed = ?active.usb_speed,
                    audio_input = ?active.audio.input_name,
                    audio_running = active.audio.passthrough.is_some(),
                    audio_problem = ?active.audio.problem,
                    "hwtest"
                );
                // Only remember a device the user chose or that is the remembered one. A
                // fallback started while the preferred stick was unplugged must not replace
                // it, or the stick could never take the picture back when replugged.
                if self.is_preferred_or_unset(&active.device) {
                    self.remember_preferred_device(&active.device);
                }
                self.input_timing.start_capture(
                    &active.device.unique_id,
                    active.input_timing,
                    active.input_resolution,
                );
                self.active = Some(active);
            }
            Err(message) => {
                tracing::warn!(%message, "could not start capture");
                tracing::info!(event = "capture_failed", message = message.as_str(), "hwtest");
                self.start_error = Some(message);
            }
        }
        cx.notify();
    }

    /// Stops capture and audio in the background (stopping blocks).
    fn stop_active(&mut self, cx: &mut Context<Self>) {
        if let Some(active) = self.active.take() {
            cx.background_executor().spawn(async move { drop(active) }).detach();
        }
        self.reset_frame_state(cx);
    }

    fn restart_active(&mut self, mode_override: Option<ModeChoice>, cx: &mut Context<Self>) {
        if let Some(device) = self.active.as_ref().map(|active| active.device.clone()) {
            self.start_device(device, mode_override, cx);
        }
    }

    fn reset_frame_state(&mut self, cx: &mut Context<Self>) {
        if let Ok(mut cadence) = self.cadence.lock() {
            cadence.reset();
        }
        self.dropped_frames_baseline = self.frames.replaced_count();
        self.lost_pictures_baseline = self.frames.lost_picture_count();
        self.input_timing.clear();
        self.video_view.update(cx, |video, cx| {
            video.clear();
            cx.notify();
        });
    }

    fn capture_sinks(&self) -> CaptureSinks {
        let wake_video = self.wake_video.clone();
        CaptureSinks {
            frames: self.frames.clone(),
            cadence: Arc::clone(&self.cadence),
            wake_ui: Arc::new(move || {
                let _ = wake_video.unbounded_send(());
            }),
        }
    }

    /// Restarts only the audio, with `input_name` (or automatic matching).
    fn restart_audio(&mut self, input_name: Option<String>, cx: &mut Context<Self>) {
        let Some(active) = self.active.as_mut() else { return };
        let old_audio = std::mem::take(&mut active.audio);
        let device = active.device.clone();
        let is_fake = capture_control::test_scenario(&device, self.fake_scenario).is_some();
        let control = self.audio_control.clone();
        let starting = cx.background_executor().spawn(async move {
            drop(old_audio);
            capture_control::start_audio(&device, is_fake, input_name.as_deref(), control)
        });
        cx.spawn(async move |this, cx| {
            let audio = starting.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(active) = this.active.as_mut() {
                    active.audio = audio;
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ----- small helpers ------------------------------------------------

    /// Says once that NVIDIA frame generation has stopped. The settings sheet keeps the
    /// reason on screen.
    fn report_frame_generation_failure(&mut self, cx: &mut Context<Self>) {
        let failure =
            self.video_view.update(cx, |video, _| video.take_new_frame_generation_failure());
        if let Some(failure) = failure {
            self.show_status(&help_text::frame_generation_failure(&failure));
        }
    }

    fn show_status(&mut self, text: &str) {
        tracing::info!(event = "status", text, "hwtest");
        self.status = Some((text.to_string(), Instant::now()));
    }

    fn save_view_settings(&mut self, cx: &mut Context<Self>) {
        let video = self.video_view.read(cx);
        self.settings.scaling_mode = video.scaling_mode.label().to_string();
        self.settings.aspect_override = video.aspect_override.label().to_string();
        self.settings.volume = self.audio_control.volume();
        self.settings.is_muted = self.audio_control.is_muted();
        self.settings.av_offset_ms = self.audio_control.av_offset_ms();
        self.settings.show_stats = self.show_stats;
        self.settings.save();
    }

    fn signal_report(&self) -> SignalReport {
        let snapshot = self.cadence_snapshot();
        let active_mode = self.active.as_ref().map(|active| &active.report.active_mode);
        let input_timing = self
            .active
            .as_ref()
            .and_then(|active| self.input_timing.reading_for(&active.device.unique_id));
        SignalReport::infer(&snapshot, active_mode, input_timing, self.active.is_some())
    }

    /// Checked by the overlay ticker. `PORTACAP_SMOKE=<seconds>` logs the
    /// stats and quits, so a build can be checked from a script.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.status.as_ref().is_some_and(|(_, shown)| shown.elapsed() > STATUS_DURATION) {
            self.status = None;
        }
        self.report_frame_generation_failure(cx);
        if self.smoke_test_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            for line in self.stats_lines(cx) {
                tracing::info!(target: "smoke", "{line}");
            }
            quit_after_smoke_test(cx);
            return;
        }
        let presence = self.signal_report().presence;
        self.no_picture_gate.update(presence, Instant::now());
        self.refresh_input_timing(presence, cx);
        self.log_telemetry();
        cx.notify();
    }
}

/// Ends a `PORTACAP_SMOKE` run.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn quit_after_smoke_test(cx: &mut App) {
    cx.quit();
}

/// Ends a `PORTACAP_SMOKE` run. UIKit apps cannot quit themselves (GPUI only logs a warning),
/// so the process exits. Only reached with the environment variable set, which an App Store
/// install never has.
#[cfg(target_os = "ios")]
fn quit_after_smoke_test(_cx: &mut App) {
    std::process::exit(0);
}

// ----- actions ------------------------------------------------------------

impl PlayerView {
    fn toggle_full_screen(
        &mut self,
        _: &actions::ToggleFullScreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_window_menu(window, cx);
        tracing::info!(
            event = "fullscreen",
            state = if window.is_fullscreen() { "leave" } else { "enter" },
            "hwtest"
        );
        window.toggle_fullscreen();
    }

    fn exit_full_screen(
        &mut self,
        _: &actions::ExitFullScreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Escape closes the settings sheet first, and only then leaves full screen.
        if self.is_settings_open {
            self.set_settings_open(false);
            cx.notify();
        } else if window.is_fullscreen() {
            tracing::info!(event = "fullscreen", state = "leave", "hwtest");
            window.toggle_fullscreen();
        }
    }

    fn toggle_settings(
        &mut self,
        _: &actions::ToggleSettings,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_settings_open(!self.is_settings_open);
        cx.notify();
    }

    fn toggle_stats(&mut self, _: &actions::ToggleStats, _: &mut Window, cx: &mut Context<Self>) {
        self.show_stats = !self.show_stats;
        self.save_view_settings(cx);
        cx.notify();
    }

    fn toggle_info(&mut self, _: &actions::ToggleInfo, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_status_bar_now();
        cx.notify();
    }

    fn next_scaling_mode(
        &mut self,
        _: &actions::NextScalingMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = self.video_view.update(cx, |video, cx| {
            video.scaling_mode = video.scaling_mode.next();
            cx.notify();
            video.scaling_mode
        });
        self.show_status(&format!("Scaling: {}", mode.label()));
        self.save_view_settings(cx);
    }

    fn next_aspect(&mut self, _: &actions::NextAspect, _: &mut Window, cx: &mut Context<Self>) {
        let aspect = self.video_view.update(cx, |video, cx| {
            video.aspect_override = video.aspect_override.next();
            cx.notify();
            video.aspect_override
        });
        self.show_status(&format!("Aspect: {}", aspect.label()));
        self.save_view_settings(cx);
    }

    fn next_device(&mut self, _: &actions::NextDevice, _: &mut Window, cx: &mut Context<Self>) {
        if self.devices.is_empty() || self.is_starting {
            return;
        }
        let current_index = self.active.as_ref().and_then(|active| {
            self.devices.iter().position(|device| device.unique_id == active.device.unique_id)
        });
        let next_index = current_index.map_or(0, |index| (index + 1) % self.devices.len());
        let device = self.devices[next_index].clone();
        self.show_status(&format!("Switching to {}", device.name));
        self.remember_preferred_device(&device);
        self.start_device(device, None, cx);
    }

    /// Steps to the next advertised mode and remembers it for this model.
    fn next_video_mode(
        &mut self,
        _: &actions::NextVideoMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active.as_ref() else { return };
        if active.modes.is_empty() {
            return;
        }
        let next_index = (active.choice.mode.index + 1) % active.modes.len();
        self.select_mode(next_index, cx);
    }

    fn automatic_video_mode(
        &mut self,
        _: &actions::AutomaticVideoMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.use_automatic_mode(cx);
    }

    fn toggle_mute(&mut self, _: &actions::ToggleMute, _: &mut Window, cx: &mut Context<Self>) {
        let is_muted = !self.audio_control.is_muted();
        self.audio_control.set_muted(is_muted);
        self.show_status(if is_muted { "Muted" } else { "Sound on" });
        self.save_view_settings(cx);
    }

    fn volume_up(&mut self, _: &actions::VolumeUp, _: &mut Window, cx: &mut Context<Self>) {
        self.change_volume(VOLUME_STEP, cx);
    }

    fn volume_down(&mut self, _: &actions::VolumeDown, _: &mut Window, cx: &mut Context<Self>) {
        self.change_volume(-VOLUME_STEP, cx);
    }

    fn change_volume(&mut self, step: f32, cx: &mut Context<Self>) {
        let volume = (self.audio_control.volume() + step).clamp(0.0, 1.0);
        self.audio_control.set_volume(volume);
        self.audio_control.set_muted(false);
        self.show_status(&format!("Volume {:.0} %", volume * 100.0));
        self.save_view_settings(cx);
    }

    fn audio_later(&mut self, _: &actions::AudioLater, _: &mut Window, cx: &mut Context<Self>) {
        self.change_av_offset(AV_OFFSET_STEP_MS, cx);
    }

    fn audio_earlier(&mut self, _: &actions::AudioEarlier, _: &mut Window, cx: &mut Context<Self>) {
        self.change_av_offset(-AV_OFFSET_STEP_MS, cx);
    }

    fn change_av_offset(&mut self, step_ms: i32, cx: &mut Context<Self>) {
        let offset = (self.audio_control.av_offset_ms() + step_ms)
            .clamp(*AV_OFFSET_RANGE_MS.start(), *AV_OFFSET_RANGE_MS.end());
        self.audio_control.set_av_offset_ms(offset);
        self.show_status(&format!("Audio offset {offset:+} ms"));
        self.save_view_settings(cx);
    }

    /// Steps to the next audio input and remembers the pairing.
    fn next_audio_input(
        &mut self,
        _: &actions::NextAudioInput,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active.as_ref() else { return };
        if capture_control::test_scenario(&active.device, self.fake_scenario).is_some() {
            return;
        }
        let Some(next_name) = capture_control::next_audio_input(active.audio.input_name.as_deref())
        else {
            self.show_status("No audio inputs found");
            return;
        };
        self.select_audio_input(Some(next_name), cx);
    }
}

// ----- drawing --------------------------------------------------------------

impl PlayerView {
    /// A warning when the device delivers clearly fewer frames per second than its mode
    /// lists. Waits for enough frames since the capture started to measure fairly.
    fn under_delivery_warning(&self, snapshot: &CadenceSnapshot) -> Option<String> {
        let active = self.active.as_ref()?;
        if snapshot.total_frames < MIN_FRAMES_BEFORE_DELIVERY_CHECK {
            return None;
        }
        delivery_shortfall(snapshot.arrival_fps, active.report.active_fps)?;
        Some(help_text::under_delivery_warning(snapshot.arrival_fps, active.report.active_fps))
    }

    fn stats_lines(&self, cx: &App) -> Vec<String> {
        let snapshot = self.cadence_snapshot();
        let mut lines = Vec::new();
        if let Some(active) = &self.active {
            lines.push(format!(
                "{} @ {:.2} fps",
                active.report.active_mode, active.report.active_fps
            ));
        }
        lines.extend(self.under_delivery_warning(&snapshot));
        if let Some(timing) = self.signal_report().vendor_timing {
            lines.push(format!(
                "HDMI input {}×{} @ {:.2} Hz (experimental)",
                timing.width, timing.height, timing.refresh_hz
            ));
        }
        lines.push(format!(
            "arriving {:.1} fps · game {:.1} fps · jitter {:.2} ms",
            snapshot.arrival_fps, snapshot.content_fps, snapshot.jitter_ms
        ));
        lines.push(format!(
            "arrival→draw p95 {} · skipped {} · lost pictures {}",
            snapshot.latency_p95_ms.map_or_else(|| "–".to_string(), |ms| format!("{ms:.1} ms")),
            self.skipped_frames(),
            self.lost_pictures(),
        ));
        let video = self.video_view.read(cx);
        lines.extend(video.frame_generation_report().map(|(state, counts)| {
            match video.frame_generation_failure() {
                Some(_) => help_text::FRAME_GENERATION_STOPPED_LINE.to_string(),
                None => help_text::frame_generation_line(state, counts),
            }
        }));
        let audio = self.audio_control.stats();
        lines.push(format!(
            "audio {} · buffer {:.1} ms · underruns {} · volume {:.0} %{} · offset {:+} ms",
            if audio.is_running { "on" } else { "off" },
            audio.buffered_ms,
            audio.underrun_count,
            self.audio_control.volume() * 100.0,
            if self.audio_control.is_muted() { " (muted)" } else { "" },
            self.audio_control.av_offset_ms()
        ));
        lines
    }

    /// Timing facts about the frames that arrived recently.
    fn cadence_snapshot(&self) -> CadenceSnapshot {
        self.cadence.lock().map(|cadence| cadence.snapshot(monotonic_micros())).unwrap_or_default()
    }

    /// Device, signal and audio details for the settings sheet's Info tab.
    pub(super) fn detail_sections(&self) -> Vec<(String, Vec<String>)> {
        let mut sections = Vec::new();
        let Some(active) = &self.active else { return sections };
        let report = self.signal_report();
        let device = &active.device;
        let mut device_lines = vec![device.menu_label()];
        if !device.manufacturer.is_empty() {
            device_lines.push(format!("made by {}", device.manufacturer));
        }
        if let NegotiationOutcome::Substituted { requested, actual } = &active.report.outcome {
            device_lines.push(format!("asked for {requested}, got {actual}"));
        }
        if let Some(speed) = active.usb_speed {
            device_lines.push(format!("USB link: {}", speed.label()));
        }
        if active.looks_like_usb2 {
            device_lines.push(help_text::USB2_WARNING.to_string());
        }
        let snapshot = self.cadence_snapshot();
        device_lines.extend(self.under_delivery_warning(&snapshot));
        sections.push(("Device".to_string(), device_lines));

        let mut signal_lines = report.describe();
        signal_lines.push(signal_probe::supported_probe(device.usb_ids).explanation());
        sections.push(("HDMI signal".to_string(), signal_lines));

        sections.push(("Audio".to_string(), audio_lines(&active.audio)));
        sections
    }

    /// The centred help for missing camera permission, if that is what stops the picture.
    fn permission_message(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.permission_step {
            PermissionStep::ShowRefused => {
                let button = Button::new("open-privacy-settings")
                    .primary()
                    .mt_2()
                    .label("Open Privacy Settings")
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.open_url(help_text::CAMERA_SETTINGS_URL);
                    }))
                    .into_any_element();
                Some(overlays::centred_message(
                    help_text::CAMERA_PERMISSION_TITLE,
                    &[help_text::CAMERA_PERMISSION_BODY.to_string()],
                    Some(button),
                ))
            }
            // No settings button here: an app that was never asked about is not listed there.
            PermissionStep::ShowUnanswered => Some(overlays::centred_message(
                help_text::CAMERA_PERMISSION_TITLE,
                &[help_text::CAMERA_UNANSWERED_BODY.to_string()],
                None,
            )),
            PermissionStep::NotChecked | PermissionStep::Ask | PermissionStep::UseCamera => None,
        }
    }

    /// The big centred message, if one is needed right now.
    fn centred_message(&self, report: &SignalReport, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(message) = self.permission_message(cx) {
            return Some(message);
        }
        if self.is_starting {
            return Some(overlays::centred_message("Starting capture…", &[], None));
        }
        if let Some(error) = &self.start_error {
            return Some(overlays::centred_message(
                "Could not start capture",
                std::slice::from_ref(error),
                None,
            ));
        }
        if self.active.is_none() {
            let lines = [help_text::NO_DEVICE_TEXT.to_string()];
            return Some(overlays::centred_message("No capture device", &lines, None));
        }
        if report.presence.needs_help() && self.no_picture_gate.is_popup_due(Instant::now()) {
            let mut lines = vec![format!(
                "Status: {}",
                if report.presence == SignalPresence::Black { "black frames" } else { "no frames" }
            )];
            lines.extend(help_text::NO_PICTURE_STEPS.iter().map(|step| (*step).to_string()));
            return Some(overlays::centred_message(help_text::NO_PICTURE_TITLE, &lines, None));
        }
        None
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.needs_audio_input_refresh) {
            self.refresh_audio_inputs(cx);
        }
        self.update_reserved_height(window, cx);
        let report = self.signal_report();
        let stats = self.stats_overlay(window, cx);
        let settings_sheet = self.settings_sheet_layer(window, cx);
        let is_dialog_open = window.has_active_dialog(cx);
        let is_ui_animating = settings_sheet.is_some() || is_dialog_open;
        self.update_video_pacing(is_ui_animating, cx);
        let message = self.centred_message(&report, cx);
        let toast = self.status.as_ref().map(|(text, _)| overlays::status_toast(text));
        let settings_button = self.settings_button(window, cx);
        let title_bar = self.title_bar(window, cx);
        let status_bar = self.status_bar(&report, window, cx);
        self.update_pointer_hiding(window, is_dialog_open);

        // Overlays sit on the picture area only, never on the title bar or status bar.
        let picture_area = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(self.video_view.clone())
            .children(message)
            .children(stats)
            .children(settings_button)
            .children(toast);

        div()
            // The player view has keyboard focus. Without an id and a role, assistive
            // technology has no node to announce and GPUI logs that it fell back to the window.
            // "Application" suits a view that handles its own keys.
            .id("player")
            .role(gpui::Role::Application)
            .aria_label("PortaCap game picture")
            .key_context(PLAYER_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::toggle_full_screen))
            .on_action(cx.listener(Self::exit_full_screen))
            .on_action(cx.listener(Self::toggle_stats))
            .on_action(cx.listener(Self::toggle_info))
            .on_action(cx.listener(Self::toggle_settings))
            .on_action(cx.listener(Self::next_scaling_mode))
            .on_action(cx.listener(Self::next_aspect))
            .on_action(cx.listener(Self::next_device))
            .on_action(cx.listener(Self::next_video_mode))
            .on_action(cx.listener(Self::automatic_video_mode))
            .on_action(cx.listener(Self::toggle_mute))
            .on_action(cx.listener(Self::volume_up))
            .on_action(cx.listener(Self::volume_down))
            .on_action(cx.listener(Self::audio_later))
            .on_action(cx.listener(Self::audio_earlier))
            .on_action(cx.listener(Self::next_audio_input))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.continue_overlay_drag(event, window, cx);
                // Only redraw when the pointer comes back from hiding.
                let was_idle = this.last_mouse_move.elapsed() > CURSOR_HIDE_DELAY;
                this.last_mouse_move = Instant::now();
                if was_idle {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    this.finish_overlay_drag();
                    cx.notify();
                }),
            )
            // A tap on a touch screen moves no pointer, so a press also counts as activity:
            // it brings back the settings button that hides while nothing happens.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.last_mouse_move = Instant::now();
                    cx.notify();
                }),
            )
            .on_back_gesture(cx.listener(Self::open_settings_on_edge_swipe))
            .on_scroll(cx.listener(Self::follow_edge_pan))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(gpui::black())
            .text_color(gpui::white())
            .children(title_bar)
            .child(picture_area)
            .children(status_bar)
            .children(settings_sheet)
    }
}

impl PlayerView {
    /// Notes the window's size for the next launch. Uses the restore size, so a window in
    /// full screen comes back at the size it had before.
    fn remember_window_size(&mut self, window: &Window) {
        let size = window.window_bounds().get_bounds().size;
        let window_size =
            WindowSize { width: f32::from(size.width), height: f32::from(size.height) };
        if let Some(window_size) = window_size.sanitized() {
            self.settings.window_size = Some(window_size);
        }
    }

    /// Tells the video view whether UI is open over the picture, so it draws on display
    /// refreshes (smooth UI animation) or on frame arrival (lowest latency). See `video_view.rs`.
    fn update_video_pacing(&self, is_ui_animating: bool, cx: &mut Context<Self>) {
        if self.video_view.read(cx).is_ui_animating == is_ui_animating {
            return;
        }
        self.video_view.update(cx, |video, cx| {
            video.is_ui_animating = is_ui_animating;
            cx.notify();
        });
    }

    /// Tells the video view how much of the window the bars take, when that changed.
    fn update_reserved_height(&self, window: &Window, cx: &mut Context<Self>) {
        let reserved_height = self.reserved_height(window);
        let has_changed = (self.video_view.read(cx).reserved_height - reserved_height).abs() > 0.1;
        if has_changed {
            self.video_view.update(cx, |video, cx| {
                video.reserved_height = reserved_height;
                cx.notify();
            });
        }
    }

    /// A small gear in the bottom-left corner of the picture that opens the settings sheet.
    /// Only in full screen; in a window the title bar has the settings button.
    ///
    /// It shows for the first seconds after launch, then only while the mouse is moving
    /// (it hides on the same idle delay as the pointer), so it never sits over the game.
    fn settings_button(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_visible = window.is_fullscreen()
            && is_settings_button_visible(
                self.launched_at.elapsed(),
                self.last_mouse_move.elapsed(),
                self.is_settings_open,
            );
        if !is_visible {
            return None;
        }
        let button = Button::new("open-settings")
            .ghost()
            .with_size(touch_layout::CONTROL_SIZE)
            .map(|button| touch_layout::touch_target(button, touch_layout::TOUCH_TARGET))
            .icon(IconName::Settings)
            .label("Settings")
            .tooltip(",")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.set_settings_open(true);
                cx.notify();
            }));
        Some(
            div()
                .absolute()
                .bottom_2()
                .left_2()
                .opacity(0.7)
                .hover(|style| style.opacity(1.0))
                .child(button)
                .into_any_element(),
        )
    }
}

/// Whether the full-screen settings button is drawn.
///
/// Hidden while the settings sheet itself is open. Otherwise shown during the launch period,
/// or until the mouse has been still for the pointer's hide delay.
fn is_settings_button_visible(
    since_launch: Duration,
    since_mouse_move: Duration,
    is_settings_open: bool,
) -> bool {
    !is_settings_open
        && (since_launch <= SETTINGS_BUTTON_LAUNCH_DURATION
            || since_mouse_move <= CURSOR_HIDE_DELAY)
}

/// "Exact" or "Substituted", for log lines (the full value has spaces and braces).
fn outcome_name(outcome: &NegotiationOutcome) -> &'static str {
    match outcome {
        NegotiationOutcome::Exact => "Exact",
        NegotiationOutcome::Substituted { .. } => "Substituted",
    }
}

fn audio_lines(audio: &AudioState) -> Vec<String> {
    let mut lines = Vec::new();
    match &audio.passthrough {
        Some(passthrough) => lines.push(passthrough.description().to_string()),
        None => lines.push("not playing".to_string()),
    }
    if let Some(problem) = &audio.problem {
        lines.push(problem.clone());
    }
    if let Some(note) = audio.quirk.description() {
        lines.push(note.to_string());
    }
    lines
}

// ----- background loops -----------------------------------------------------

/// Turns "frame waiting" pings from the capture thread into redraws of the
/// video view only.
fn spawn_video_waker(
    video_view: &Entity<VideoView>,
    cx: &mut Context<PlayerView>,
) -> UnboundedSender<()> {
    let (sender, mut receiver) = unbounded::<()>();
    let video_view = video_view.downgrade();
    cx.spawn(async move |_, cx| {
        while receiver.next().await.is_some() {
            // Only wake an idle view; a paced one draws on the next refresh anyway.
            let redrawn = video_view.update(cx, |video, cx| {
                if video.note_arrived_frame() {
                    cx.notify();
                }
            });
            if redrawn.is_err() {
                break;
            }
        }
    })
    .detach();
    sender
}

/// Delivers hot-plug and permission events to the view on the UI thread.
fn spawn_event_loop(cx: &mut Context<PlayerView>) -> UnboundedSender<BackgroundEvent> {
    let (sender, mut receiver) = unbounded::<BackgroundEvent>();
    cx.spawn(async move |this, cx| {
        while let Some(event) = receiver.next().await {
            if this.update(cx, |this, cx| this.handle_background_event(event, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    sender
}

/// Refreshes overlays a few times a second (stats, "no picture" check).
fn spawn_overlay_ticker(cx: &mut Context<PlayerView>) {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(OVERLAY_REFRESH).await;
            if this.update(cx, PlayerView::tick).is_err() {
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod settings_button_tests {
    use super::*;

    const STILL: Duration = Duration::from_secs(60);

    #[test]
    fn shows_during_launch_period_without_mouse_movement() {
        assert!(is_settings_button_visible(Duration::from_secs(9), STILL, false));
    }

    #[test]
    fn hides_after_launch_period_when_mouse_is_still() {
        assert!(!is_settings_button_visible(Duration::from_secs(11), STILL, false));
    }

    #[test]
    fn reappears_when_the_mouse_moves() {
        assert!(is_settings_button_visible(STILL, Duration::from_millis(100), false));
    }

    #[test]
    fn hidden_while_the_settings_sheet_is_open() {
        assert!(!is_settings_button_visible(Duration::ZERO, Duration::ZERO, true));
    }
}
