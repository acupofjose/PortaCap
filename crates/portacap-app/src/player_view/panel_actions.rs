//! What the settings sheet's buttons do, and the data they are drawn from.
//!
//! Kept apart from `player_view.rs` so that file stays about the window itself.
//! The keyboard shortcuts and the panel share these methods, so a device or
//! mode switch behaves the same however it was asked for.

use std::path::PathBuf;

use capture_core::{ModeChange, ModeChoice, ModeOptions, apply_mode_change, mode_summary};
use gpui::{App, Context, PathPromptOptions};

use super::PlayerView;
use crate::nvidia_setup::NvidiaSetupView;
use crate::platform;
use crate::settings::SavedModeSetting;
use crate::settings_sheet::{DeviceRow, PanelAction, PanelData};

impl PlayerView {
    /// Copies what the panel shows out of the view.
    ///
    /// Cheap: it runs on every frame the sheet is drawn, which is every display refresh while
    /// the sheet is open. The audio input list is the one fetched in the background when the
    /// sheet opened or the devices changed, never listed here.
    pub(crate) fn panel_data(&self, cx: &App) -> PanelData {
        self.panel_data_with_audio(self.audio_input_names.clone(), cx)
    }

    /// Like [`Self::panel_data`], with the audio input list given (tests supply their own).
    pub(super) fn panel_data_with_audio(&self, audio_inputs: Vec<String>, cx: &App) -> PanelData {
        let video = self.video_view.read(cx);
        let active = self.active.as_ref();
        PanelData {
            devices: self
                .devices
                .iter()
                .map(|device| DeviceRow {
                    unique_id: device.unique_id.clone(),
                    label: device.menu_label(),
                })
                .collect(),
            active_device_id: active.map(|active| active.device.unique_id.clone()),
            mode_options: active
                .and_then(|active| ModeOptions::for_choice(&active.modes, &active.choice)),
            is_starting: self.is_starting,
            has_saved_mode: active.is_some_and(|active| {
                self.settings.saved_modes.contains_key(&active.device.model_id)
            }),
            audio_inputs,
            active_audio_input: active.and_then(|active| active.audio.input_name.clone()),
            is_audio_input_pinned: active.is_some_and(|active| {
                self.settings.audio_pairings.contains_key(&active.device.name)
            }),
            scaling: video.scaling_mode,
            aspect: video.aspect_override,
            allow_compressed_modes: self.settings.allow_compressed_modes,
            refresh_ceiling_hz: self.settings.display_refresh_hz,
            frame_generation: self.settings.frame_generation,
            nvidia_runtime_folder: self
                .settings
                .nvidia_runtime_folder
                .as_ref()
                .map(|folder| folder.display().to_string()),
            frame_generation_failure: video.frame_generation_failure().map(str::to_string),
            volume_percent: (self.audio_control.volume() * 100.0).round() as u32,
            is_muted: self.audio_control.is_muted(),
            av_offset_ms: self.audio_control.av_offset_ms(),
            show_stats: self.show_stats,
            show_status_bar: self.settings.show_status_bar,
            details: self.detail_sections(),
            nvidia_setup: self.nvidia_setup_view(),
        }
    }

    /// The NVIDIA download area, shown while no folder of NVIDIA's files is in use.
    fn nvidia_setup_view(&self) -> Option<NvidiaSetupView> {
        let is_wanted = platform::CAN_MIX_PICTURES
            && (self.settings.nvidia_runtime_folder.is_none() || self.nvidia_setup.is_installing());
        is_wanted.then(|| self.nvidia_setup.view())
    }

    /// Carries out one click in the settings sheet.
    pub(crate) fn apply_panel_action(&mut self, action: PanelAction, cx: &mut Context<Self>) {
        match action {
            PanelAction::SelectDevice(unique_id) => self.select_device(&unique_id, cx),
            PanelAction::RefreshDevices => self.refresh_devices(cx),
            PanelAction::ChangeMode(change) => self.change_mode(change, cx),
            PanelAction::SetAutomaticMode(true) => self.use_automatic_mode(cx),
            PanelAction::SetAutomaticMode(false) => self.keep_current_mode(cx),
            PanelAction::SelectAudioInput(name) => self.select_audio_input(name, cx),
            PanelAction::SetScaling(mode) => self.set_scaling(mode, cx),
            PanelAction::SetAspect(aspect) => self.set_aspect(aspect, cx),
            PanelAction::ToggleCompressedModes => self.toggle_compressed_modes(cx),
            PanelAction::SetRefreshCeiling(hz) => self.set_refresh_ceiling(hz, cx),
            PanelAction::ToggleFrameGeneration => self.toggle_frame_generation(cx),
            PanelAction::ChooseNvidiaFolder => Self::choose_nvidia_folder(cx),
            PanelAction::ForgetNvidiaFolder => self.set_nvidia_folder(None, cx),
            PanelAction::OpenNvidiaLicence(index) => Self::open_nvidia_licence(index, cx),
            PanelAction::ToggleNvidiaLicenceAccepted => {
                self.nvidia_setup.toggle_licence_accepted();
            }
            PanelAction::DownloadNvidiaRuntime => self.download_nvidia_runtime(cx),
            PanelAction::CancelNvidiaDownload => self.nvidia_setup.cancel(),
            PanelAction::UseDownloadedNvidiaRuntime => self.use_downloaded_nvidia_runtime(cx),
            PanelAction::ToggleMute => self.toggle_mute_now(cx),
            PanelAction::ChangeVolume(step) => self.change_volume(step.clamp(-1.0, 1.0), cx),
            PanelAction::ChangeAvOffset(step_ms) => self.change_av_offset(step_ms, cx),
            PanelAction::ToggleStats => {
                self.show_stats = !self.show_stats;
                self.save_view_settings(cx);
            }
            PanelAction::ToggleStatusBar => self.toggle_status_bar_now(),
        }
        cx.notify();
    }

    /// Switches capture to the device with `unique_id`.
    pub(super) fn select_device(&mut self, unique_id: &str, cx: &mut Context<Self>) {
        let already_active =
            self.active.as_ref().is_some_and(|active| active.device.unique_id == unique_id);
        if self.is_starting || already_active {
            return;
        }
        let Some(device) =
            self.devices.iter().find(|device| device.unique_id == unique_id).cloned()
        else {
            self.show_status("That device is no longer connected");
            return;
        };
        self.show_status(&format!("Switching to {}", device.name));
        self.remember_preferred_device(&device);
        self.start_device(device, None, cx);
    }

    /// Locks the mode at `index` of the active device's list, at its fastest rate.
    pub(super) fn select_mode(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(mode) = self.active.as_ref().and_then(|active| active.modes.get(index)) else {
            return;
        };
        // Use the fastest rate of that mode; the user can tell from the stats.
        let Some(frame_rate) =
            mode.frame_rate_ranges.iter().copied().max_by(|a, b| a.max_fps.total_cmp(&b.max_fps))
        else {
            return;
        };
        let choice = ModeChoice { mode: mode.clone(), frame_rate };
        self.lock_mode(choice, cx);
    }

    /// Locks the mode that differs from the one in use by `change`.
    fn change_mode(&mut self, change: ModeChange, cx: &mut Context<Self>) {
        let Some(active) = self.active.as_ref() else { return };
        let Some(choice) = apply_mode_change(&active.modes, &active.choice, change) else {
            return;
        };
        self.lock_mode(choice, cx);
    }

    /// Turns automatic selection off without changing the picture: locks the mode in use.
    fn keep_current_mode(&mut self, cx: &mut Context<Self>) {
        let Some(choice) = self.active.as_ref().map(|active| active.choice.clone()) else {
            return;
        };
        self.lock_mode(choice, cx);
    }

    /// Remembers `choice` for this device model and captures in it, restarting only if it is
    /// not the mode already in use.
    fn lock_mode(&mut self, choice: ModeChoice, cx: &mut Context<Self>) {
        let Some(active) = self.active.as_ref() else { return };
        if self.is_starting {
            return;
        }
        let is_in_use = active.choice == choice;
        self.settings.saved_modes.insert(
            active.device.model_id.clone(),
            SavedModeSetting {
                width: choice.mode.width,
                height: choice.mode.height,
                pixel_format: choice.mode.pixel_format.as_text(),
                fps: choice.requested_fps(),
            },
        );
        self.settings.save();
        self.show_status(&format!("Mode: {}", mode_summary(&choice.mode, choice.requested_fps())));
        if !is_in_use {
            self.restart_active(Some(choice), cx);
        }
    }

    /// Forgets the hand-picked mode so negotiation chooses again.
    pub(super) fn use_automatic_mode(&mut self, cx: &mut Context<Self>) {
        let Some(model_id) = self.active.as_ref().map(|active| active.device.model_id.clone())
        else {
            return;
        };
        self.settings.saved_modes.remove(&model_id);
        self.settings.save();
        self.show_status("Mode: automatic");
        self.restart_active(None, cx);
    }

    /// Uses `input_name` for audio, or goes back to matching by name when it is `None`.
    pub(super) fn select_audio_input(
        &mut self,
        input_name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active.as_ref() else { return };
        if let Some(name) = &input_name {
            self.settings.audio_pairings.insert(active.device.name.clone(), name.clone());
            self.show_status(&format!("Audio input: {name}"));
        } else {
            self.settings.audio_pairings.remove(&active.device.name);
            self.show_status("Audio input: automatic");
        }
        self.settings.save();
        self.restart_audio(input_name, cx);
    }

    fn set_scaling(&mut self, mode: display_geometry::ScalingMode, cx: &mut Context<Self>) {
        self.video_view.update(cx, |video, cx| {
            video.scaling_mode = mode;
            cx.notify();
        });
        self.save_view_settings(cx);
    }

    fn set_aspect(&mut self, aspect: display_geometry::AspectOverride, cx: &mut Context<Self>) {
        self.video_view.update(cx, |video, cx| {
            video.aspect_override = aspect;
            cx.notify();
        });
        self.save_view_settings(cx);
    }

    /// Both negotiation settings only matter when a mode is chosen, so the
    /// active device restarts to apply them (a hand-picked mode still wins).
    fn toggle_compressed_modes(&mut self, cx: &mut Context<Self>) {
        self.settings.allow_compressed_modes = !self.settings.allow_compressed_modes;
        self.settings.save();
        self.restart_active_if_automatic(cx);
    }

    fn set_refresh_ceiling(&mut self, hz: f64, cx: &mut Context<Self>) {
        if (self.settings.display_refresh_hz - hz).abs() < f64::EPSILON {
            return;
        }
        self.settings.display_refresh_hz = hz;
        self.settings.save();
        self.restart_active_if_automatic(cx);
    }

    fn toggle_frame_generation(&mut self, cx: &mut Context<Self>) {
        self.settings.frame_generation = !self.settings.frame_generation;
        self.settings.save();
        self.apply_frame_generation(cx);
    }

    /// Asks for the NVIDIA runtime folder with the system's folder dialog.
    fn choose_nvidia_folder(cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use folder".into()),
        });
        cx.spawn(async move |player, cx| {
            // No folder: the dialog was closed, or could not be shown.
            let Ok(Ok(Some(folders))) = chosen.await else { return };
            let Some(folder) = folders.into_iter().next() else { return };
            // The window may have closed meanwhile; then there is nothing to set.
            let _ = player.update(cx, |view, cx| view.accept_nvidia_folder(folder, cx));
        })
        .detach();
    }

    /// Takes `folder` as the NVIDIA runtime folder if it holds the libraries. Returns whether
    /// it was taken; if not, the status line already says why.
    pub(super) fn accept_nvidia_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) -> bool {
        let problem = platform::nvidia_folder_problem(&folder);
        match &problem {
            Some(problem) => self.show_status(problem),
            None => self.set_nvidia_folder(Some(folder), cx),
        }
        cx.notify();
        problem.is_none()
    }

    fn set_nvidia_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.settings.nvidia_runtime_folder = folder;
        self.settings.save();
        self.apply_frame_generation(cx);
    }

    /// Passes the frame generation settings on to the video view.
    fn apply_frame_generation(&mut self, cx: &mut Context<Self>) {
        let is_on = self.settings.frame_generation;
        let folder = self.settings.nvidia_runtime_folder.clone();
        self.video_view.update(cx, |video, cx| {
            video.set_frame_generation(is_on, folder.as_deref());
            cx.notify();
        });
    }

    fn restart_active_if_automatic(&mut self, cx: &mut Context<Self>) {
        let has_saved_mode = self
            .active
            .as_ref()
            .is_some_and(|active| self.settings.saved_modes.contains_key(&active.device.model_id));
        if !has_saved_mode && !self.is_starting {
            self.restart_active(None, cx);
        }
    }

    fn toggle_mute_now(&mut self, cx: &mut Context<Self>) {
        let is_muted = !self.audio_control.is_muted();
        self.audio_control.set_muted(is_muted);
        self.save_view_settings(cx);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::{Path, PathBuf};

    use crate::platform::FAKE_DEVICE_ID;
    use capture_core::FourCc;
    use display_geometry::{AspectOverride, ScalingMode};
    use fake_capture::Scenario;
    use gpui::{AppContext, Entity, TestAppContext, VisualTestContext, Window, WindowHandle};
    use gpui_kit::base::Root;

    use super::*;
    use crate::settings::Settings;
    use crate::settings_sheet::SettingsTab;

    /// A player view inside gpui-kit's root view, as `main` opens it, so sheets can be shown.
    pub(in crate::player_view) struct TestPlayer {
        pub(in crate::player_view) window: WindowHandle<Root>,
        view: Entity<PlayerView>,
    }

    /// Opens a view on the fake devices, silent, saving to a temporary file.
    pub(in crate::player_view) fn open_view(
        cx: &mut TestAppContext,
        name: &str,
    ) -> (TestPlayer, PathBuf) {
        let path =
            std::env::temp_dir().join(format!("portacap-{}-{name}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let settings = Settings {
            file: Some(path.clone()),
            volume: 0.0,
            is_muted: true,
            ..Settings::default()
        };
        // The fake device delivers frames from its own thread, as a real one would. GPUI's
        // test scheduler treats activity from other threads as an error unless told to allow it.
        cx.executor().allow_parking();
        // The settings sheet reads gpui-kit's theme, which `init` installs.
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.add_window(|window, cx| {
            let player = cx.new(|cx| {
                let mut player = PlayerView::new(settings, Some(Scenario::Normal), window, cx);
                // Frames must not redraw the window by themselves here. In a debug build a
                // redraw can take longer than the gap between frames, and then
                // `run_until_parked` would never return (seen on Windows).
                player.wake_video = futures::channel::mpsc::unbounded().0;
                player
            });
            view = Some(player.clone());
            Root::new(player, window, cx)
        });
        cx.run_until_parked();
        let view = view.expect("the window built its view");
        (TestPlayer { window, view }, path)
    }

    pub(in crate::player_view) fn update<R>(
        player: &TestPlayer,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut PlayerView, &mut Window, &mut Context<PlayerView>) -> R,
    ) -> R {
        player
            .window
            .update(cx, |_, window, cx| player.view.update(cx, |view, cx| f(view, window, cx)))
            .expect("window alive")
    }

    fn click(player: &TestPlayer, cx: &mut TestAppContext, action: PanelAction) {
        update(player, cx, |view, _, cx| view.apply_panel_action(action, cx));
        cx.run_until_parked();
    }

    fn read<R>(
        player: &TestPlayer,
        cx: &mut TestAppContext,
        f: impl FnOnce(&PlayerView, &App) -> R,
    ) -> R {
        update(player, cx, |view, _, cx| f(view, cx))
    }

    /// Draws one frame, lets animations (such as the sheet's slide) finish, then draws again.
    fn draw(player: &TestPlayer, cx: &mut TestAppContext) -> VisualTestContext {
        let mut visual = VisualTestContext::from_window(player.window.into(), cx);
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual.run_until_parked();
        visual.executor().advance_clock(std::time::Duration::from_secs(2));
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual
    }

    /// Draws one frame without letting time pass.
    pub(in crate::player_view) fn draw_now(
        player: &TestPlayer,
        cx: &mut TestAppContext,
    ) -> VisualTestContext {
        let mut visual = VisualTestContext::from_window(player.window.into(), cx);
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual
    }

    /// Whether the last drawn frame had the sheet in it.
    fn is_sheet_drawn(visual: &mut VisualTestContext) -> bool {
        visual.debug_bounds("settings-sheet").is_some()
    }

    #[gpui::test]
    fn panel_lists_devices_and_switches_between_them(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "devices");
        let data = read(&player, cx, PlayerView::panel_data);
        assert_eq!(data.devices.len(), 2, "both fake devices are listed");
        assert_eq!(data.active_device_id.as_deref(), Some(FAKE_DEVICE_ID));

        let second_id = data.devices[1].unique_id.clone();
        click(&player, cx, PanelAction::SelectDevice(second_id.clone()));
        let (active_id, last_id) = read(&player, cx, |view, _| {
            (
                view.active.as_ref().map(|active| active.device.unique_id.clone()),
                view.settings.last_device_id.clone(),
            )
        });
        assert_eq!(active_id.as_deref(), Some(second_id.as_str()));
        assert_eq!(last_id.as_deref(), Some(second_id.as_str()));
        let _ = std::fs::remove_file(path);
    }

    fn mode_options(player: &TestPlayer, cx: &mut TestAppContext) -> ModeOptions {
        read(player, cx, PlayerView::panel_data).mode_options.expect("capturing")
    }

    /// The mode saved for the first fake device, from the settings file.
    fn saved_mode(path: &Path) -> Option<SavedModeSetting> {
        let text = std::fs::read_to_string(path).expect("settings were written");
        let saved: Settings = serde_json::from_str(&text).expect("settings parse");
        saved.saved_modes.get(&crate::platform::fake_devices()[0].model_id).cloned()
    }

    #[gpui::test]
    fn panel_locks_and_releases_a_video_mode(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "modes");
        let options = mode_options(&player, cx);
        assert_eq!(options.resolutions.len(), 2, "the fake device has two sizes");
        assert!(!read(&player, cx, PlayerView::panel_data).has_saved_mode);

        let smaller = options.resolutions[1];
        click(&player, cx, PanelAction::ChangeMode(ModeChange::Resolution(smaller)));
        assert!(read(&player, cx, PlayerView::panel_data).has_saved_mode);
        assert_eq!(mode_options(&player, cx).resolution, smaller);
        assert_eq!(saved_mode(&path).map(|saved| saved.height), Some(smaller.height));

        click(&player, cx, PanelAction::SetAutomaticMode(true));
        assert!(!read(&player, cx, PlayerView::panel_data).has_saved_mode);
        assert_eq!(mode_options(&player, cx).resolution, options.resolution);
        assert_eq!(saved_mode(&path), None);
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn a_new_refresh_rate_moves_the_codec_with_it(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "rates");
        // The fake device offers 30 fps only as MJPEG.
        click(&player, cx, PanelAction::ChangeMode(ModeChange::FrameRate(30.0)));
        let options = mode_options(&player, cx);
        assert_eq!(options.pixel_formats, [FourCc::MJPEG]);
        let saved = saved_mode(&path).expect("locked");
        assert_eq!((saved.height, saved.pixel_format.as_str()), (1080, "dmb1"));
        assert!((saved.fps - 30.0).abs() < 0.001);
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn turning_automatic_off_keeps_the_picture_running(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "keep-mode");
        let before = mode_options(&player, cx);
        update(&player, cx, |view, _, cx| {
            view.apply_panel_action(PanelAction::SetAutomaticMode(false), cx);
            assert!(view.active.is_some() && !view.is_starting, "no restart");
        });
        assert!(read(&player, cx, PlayerView::panel_data).has_saved_mode);
        assert_eq!(mode_options(&player, cx), before);
        assert_eq!(saved_mode(&path).map(|saved| saved.height), Some(before.resolution.height));
        let _ = std::fs::remove_file(path);
    }

    /// Opens the named select by clicking it.
    fn open_select(player: &TestPlayer, cx: &mut TestAppContext, select: &'static str) {
        let mut visual = draw(player, cx);
        let bounds = visual.debug_bounds(select).expect("the select is drawn");
        visual.simulate_click(bounds.center(), gpui::Modifiers::default());
        draw(player, cx);
    }

    /// Types `keys` into the window and lets it react.
    fn press(player: &TestPlayer, cx: &mut TestAppContext, keys: &str) {
        draw(player, cx).simulate_keystrokes(keys);
        draw(player, cx);
    }

    #[gpui::test]
    fn picking_in_a_select_locks_the_mode_and_leaves_the_shortcuts_working(
        cx: &mut TestAppContext,
    ) {
        let (player, path) = open_view(cx, "select");
        cx.update(crate::actions::register);
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        open_select(&player, cx, "settings-mode-resolution");
        press(&player, cx, "down enter");
        assert_eq!(mode_options(&player, cx).resolution.height, 720);
        assert_eq!(saved_mode(&path).map(|saved| saved.height), Some(720));

        // V steps from 720p to the next listed mode; Shift+V goes back to automatic.
        press(&player, cx, "v");
        assert_eq!(saved_mode(&path).map(|saved| saved.pixel_format), Some("dmb1".into()));
        press(&player, cx, "shift-v");
        assert_eq!(saved_mode(&path), None, "back to automatic");

        press(&player, cx, "escape");
        assert!(!read(&player, cx, |view, _| view.is_settings_open));
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn escape_closes_an_open_select_before_the_sheet(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "select-escape");
        cx.update(crate::actions::register);
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        open_select(&player, cx, "settings-mode-resolution");
        press(&player, cx, "escape");
        assert!(read(&player, cx, |view, _| view.is_settings_open), "only the menu closed");
        // The arrow keys belong to the player again, not to the select that was used.
        press(&player, cx, "up");
        assert!(read(&player, cx, |view, _| view.audio_control.volume()) > 0.0);
        press(&player, cx, "escape");
        assert!(!read(&player, cx, |view, _| view.is_settings_open));
        let _ = std::fs::remove_file(path);
    }

    /// Moves the pointer to `position` and lets any hover delay pass. A card that opens needs
    /// the second draw to be laid out.
    fn point_at(player: &TestPlayer, cx: &mut TestAppContext, position: gpui::Point<gpui::Pixels>) {
        draw(player, cx).simulate_mouse_move(position, None, gpui::Modifiers::default());
        draw(player, cx);
    }

    #[gpui::test]
    fn the_codec_question_mark_opens_its_card_on_hover_and_click(cx: &mut TestAppContext) {
        const CARD: &str = "settings-mode-codec-help-card";
        let (player, path) = open_view(cx, "codec-help");
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        let mark = draw(&player, cx)
            .debug_bounds("settings-mode-codec-help")
            .expect("the question mark is drawn");
        assert!(draw(&player, cx).debug_bounds(CARD).is_none(), "closed until asked for");

        point_at(&player, cx, mark.center());
        let card = draw(&player, cx).debug_bounds(CARD).expect("open");
        assert!(card.bottom() <= mark.top(), "above the mark, clear of the codec list");
        draw(&player, cx).simulate_click(mark.center(), gpui::Modifiers::default());
        assert!(draw(&player, cx).debug_bounds(CARD).is_some(), "a click keeps it open");

        point_at(&player, cx, mark.center() + gpui::point(gpui::px(600.0), gpui::px(0.0)));
        assert!(draw(&player, cx).debug_bounds(CARD).is_none(), "closed again");
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn shortcuts_work_after_the_sheet_closes_over_an_open_select(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "select-closed");
        cx.update(crate::actions::register);
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        open_select(&player, cx, "settings-mode-codec");
        update(&player, cx, |view, _, cx| {
            view.set_settings_open(false);
            cx.notify();
        });
        draw(&player, cx);
        press(&player, cx, "v");
        assert!(saved_mode(&path).is_some(), "V reached the player");
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn panel_changes_are_saved_to_the_settings_file(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "saved");
        click(&player, cx, PanelAction::SetScaling(ScalingMode::Integer));
        click(&player, cx, PanelAction::SetAspect(AspectOverride::Standard));
        click(&player, cx, PanelAction::SetRefreshCeiling(60.0));
        click(&player, cx, PanelAction::ToggleCompressedModes);
        click(&player, cx, PanelAction::ChangeVolume(0.25));
        click(&player, cx, PanelAction::ChangeAvOffset(15));

        let text = std::fs::read_to_string(&path).expect("settings were written");
        let saved: Settings = serde_json::from_str(&text).expect("settings parse");
        assert_eq!(saved.scaling_mode, "integer");
        assert_eq!(saved.aspect_override, "4:3");
        assert!((saved.display_refresh_hz - 60.0).abs() < f64::EPSILON);
        assert!(!saved.allow_compressed_modes);
        assert!((saved.volume - 0.25).abs() < 0.001);
        assert_eq!(saved.av_offset_ms, 15);
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn settings_sheet_opens_and_closes(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "sheet");
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        assert!(is_sheet_drawn(&mut draw(&player, cx)), "the sheet follows is_settings_open");

        update(&player, cx, |view, _, _| view.set_settings_open(false));
        assert!(!is_sheet_drawn(&mut draw(&player, cx)));
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn video_is_paced_only_while_the_sheet_is_on_screen(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "pacing");
        let is_paced_mode = |player: &TestPlayer, cx: &mut TestAppContext| {
            read(player, cx, |view, cx| view.video_view.read(cx).is_ui_animating)
        };
        draw(&player, cx);
        assert!(!is_paced_mode(&player, cx), "frames draw on arrival during play");
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        draw(&player, cx);
        assert!(is_paced_mode(&player, cx), "frames follow the display while the sheet shows");
        update(&player, cx, |view, _, _| view.set_settings_open(false));
        draw(&player, cx);
        assert!(!is_paced_mode(&player, cx), "back to on-arrival once the sheet has gone");
        let _ = std::fs::remove_file(path);
    }

    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn frame_generation_is_off_until_switched_on(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "frame-generation");
        let is_running = |player: &TestPlayer, cx: &mut TestAppContext| {
            read(player, cx, |view, cx| {
                view.video_view.read(cx).frame_generation_report().is_some()
            })
        };
        assert!(!is_running(&player, cx));

        click(&player, cx, PanelAction::ToggleFrameGeneration);
        assert!(is_running(&player, cx));
        let text = std::fs::read_to_string(&path).expect("settings were written");
        let saved: Settings = serde_json::from_str(&text).expect("settings parse");
        assert!(saved.frame_generation);

        click(&player, cx, PanelAction::ToggleFrameGeneration);
        assert!(!is_running(&player, cx));
        let _ = std::fs::remove_file(path);
    }

    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn the_picture_tab_draws_every_stage_of_the_nvidia_download(cx: &mut TestAppContext) {
        use crate::nvidia_setup::{DownloadOffer, tests::offered_setup};
        let (player, path) = open_view(cx, "nvidia-download");
        update(&player, cx, |view, _, cx| {
            view.nvidia_setup = offered_setup();
            view.set_settings_open(true);
            let content = view.settings_sheet_content(cx);
            content.update(cx, |sheet, cx| sheet.show_tab(SettingsTab::Picture, cx));
        });
        let offer = |player: &TestPlayer, cx: &mut TestAppContext| {
            read(player, cx, PlayerView::panel_data).nvidia_setup.expect("shown").offer
        };
        draw(&player, cx);
        let waiting = DownloadOffer::Available { is_licence_accepted: false };
        assert_eq!(offer(&player, cx), waiting);

        click(&player, cx, PanelAction::ToggleNvidiaLicenceAccepted);
        draw(&player, cx);
        assert_eq!(offer(&player, cx), DownloadOffer::Available { is_licence_accepted: true });

        // Marks an installation as running without starting one: a test must not download.
        update(&player, cx, |view, _, _| assert!(view.nvidia_setup.begin().is_some()));
        draw(&player, cx);
        assert!(matches!(offer(&player, cx), DownloadOffer::Installing { .. }));
        let _ = std::fs::remove_file(path);
    }

    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn a_folder_without_the_nvidia_runtime_is_not_saved(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "nvidia-folder");
        update(&player, cx, |view, _, cx| {
            view.accept_nvidia_folder(PathBuf::from("no such folder"), cx);
        });
        read(&player, cx, |view, _| {
            assert!(view.settings.nvidia_runtime_folder.is_none());
            let status = view.status.as_ref().map(|(text, _)| text.as_str());
            assert!(status.is_some_and(|text| text.contains("NVVideoEffects.dll")), "{status:?}");
        });
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn settings_sheet_slides_out_before_it_goes(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "sheet-close");
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        let open_x = draw(&player, cx).debug_bounds("settings-sheet").expect("open").origin.x;

        update(&player, cx, |view, _, _| view.set_settings_open(false));
        draw_now(&player, cx);
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        let mut visual = draw_now(&player, cx);
        let sliding = visual.debug_bounds("settings-sheet").expect("still drawn while sliding out");
        assert!(sliding.origin.x < open_x, "moving left: {sliding:?}");
        assert!(sliding.right() > gpui::px(0.0), "not gone yet: {sliding:?}");

        assert!(!is_sheet_drawn(&mut draw(&player, cx)), "gone once the slide finished");
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn settings_sheet_draws_every_tab(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "tabs");
        click(&player, cx, PanelAction::SelectDevice("dev.portacap.fake-device-b".into()));
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        draw(&player, cx);
        let content = update(&player, cx, |view, _, cx| view.settings_sheet_content(cx));
        for tab in SettingsTab::ALL {
            // Drawing runs every `render` and builds each control; it panics on a bad layout.
            player
                .window
                .update(cx, |_, _, cx| {
                    content.update(cx, |sheet, cx| sheet.show_tab(tab, cx));
                })
                .expect("window alive");
            draw(&player, cx);
        }
        assert!(is_sheet_drawn(&mut draw(&player, cx)));
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn settings_sheet_is_laid_out_on_the_left_inside_the_window(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "layout");
        update(&player, cx, |view, _, _| view.set_settings_open(true));
        let window_size = gpui::size(gpui::px(1280.0), gpui::px(720.0));
        VisualTestContext::from_window(player.window.into(), cx).simulate_resize(window_size);
        let mut visual = draw(&player, cx);
        let bounds = visual.debug_bounds("settings-sheet").expect("sheet was laid out");
        assert!(bounds.origin.x >= gpui::px(0.0) && bounds.origin.y >= gpui::px(0.0), "{bounds:?}");
        assert!(bounds.right() <= window_size.width / 2.0, "sheet is on the left: {bounds:?}");
        assert!(bounds.bottom() <= window_size.height, "sheet fits down: {bounds:?}");
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn stats_overlay_starts_top_right_and_its_drag_is_saved(cx: &mut TestAppContext) {
        use gpui::{Modifiers, MouseButton, point, px};
        let (player, path) = open_view(cx, "stats-drag");
        update(&player, cx, |view, _, _| view.show_stats = true);
        let window_size = gpui::size(px(1280.0), px(720.0));
        VisualTestContext::from_window(player.window.into(), cx).simulate_resize(window_size);
        let mut visual = draw(&player, cx);
        let start = visual.debug_bounds("stats-overlay").expect("stats drawn");
        assert!(start.right() > window_size.width - px(40.0), "top right: {start:?}");
        assert!(start.origin.y < px(80.0), "top right: {start:?}");

        let grab = start.center();
        let drop = point(grab.x - px(300.0), grab.y + px(200.0));
        visual.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_move(drop, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_up(drop, MouseButton::Left, Modifiers::default());
        let mut visual = draw(&player, cx);
        let moved = visual.debug_bounds("stats-overlay").expect("stats drawn");
        // Right edges: the box hangs from its right side, and its width follows the numbers.
        assert!((moved.right() - (start.right() - px(300.0))).abs() < px(1.0), "{moved:?}");
        assert!((moved.origin.y - (start.origin.y + px(200.0))).abs() < px(1.0), "{moved:?}");

        let text = std::fs::read_to_string(&path).expect("settings were written");
        let saved: Settings = serde_json::from_str(&text).expect("settings parse");
        assert!(
            (saved.stats_overlay.right - (start_right(start, window_size) + 300.0)).abs() < 1.0
        );
        let _ = std::fs::remove_file(path);
    }

    /// Gap between a box and the right edge of the window, in logical pixels.
    fn start_right(bounds: gpui::Bounds<gpui::Pixels>, window: gpui::Size<gpui::Pixels>) -> f32 {
        f32::from(window.width - bounds.right())
    }

    #[gpui::test]
    fn window_size_is_remembered_on_close(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "window-size");
        let window_size = gpui::size(gpui::px(900.0), gpui::px(600.0));
        VisualTestContext::from_window(player.window.into(), cx).simulate_resize(window_size);
        draw(&player, cx);
        let remembered = read(&player, cx, |view, _| view.settings.window_size);
        let remembered = remembered.expect("size noted after a resize");
        assert!((remembered.width - 900.0).abs() < 1.0, "{remembered:?}");

        player.window.update(cx, |_, window, _| window.remove_window()).expect("window alive");
        drop(player);
        // Dropped entities are released when GPUI next flushes its effects.
        cx.update(|_| {});
        let text = std::fs::read_to_string(&path).expect("settings were saved on close");
        let saved: Settings = serde_json::from_str(&text).expect("settings parse");
        assert_eq!(saved.window_size, Some(remembered));
        let _ = std::fs::remove_file(path);
    }

    fn is_dialog_open(player: &TestPlayer, cx: &mut TestAppContext) -> bool {
        use gpui_kit::component::WindowExt;
        let mut visual = VisualTestContext::from_window(player.window.into(), cx);
        visual.update(WindowExt::has_active_dialog)
    }

    #[gpui::test]
    fn help_menu_opens_about_and_licenses(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "help");
        cx.update(crate::help_menu::register);
        for action in [
            Box::new(crate::actions::ShowAbout) as Box<dyn gpui::Action>,
            Box::new(crate::actions::ShowLicenses),
        ] {
            let mut visual = VisualTestContext::from_window(player.window.into(), cx);
            visual.update(|window, cx| window.dispatch_action(action, cx));
            visual.run_until_parked();
            assert!(is_dialog_open(&player, cx), "dialog opened");
            draw(&player, cx);
            let mut visual = VisualTestContext::from_window(player.window.into(), cx);
            visual.update(gpui_kit::component::WindowExt::close_dialog);
            draw(&player, cx);
        }
        let _ = std::fs::remove_file(path);
    }

    #[gpui::test]
    fn status_bar_choice_is_saved(cx: &mut TestAppContext) {
        let (player, path) = open_view(cx, "status-bar");
        assert!(read(&player, cx, |view, _| view.settings.show_status_bar), "shown by default");
        update(&player, cx, |view, _, _| view.toggle_status_bar_now());
        draw(&player, cx);
        let text = std::fs::read_to_string(&path).expect("settings were written");
        let saved: Settings = serde_json::from_str(&text).expect("settings parse");
        assert!(!saved.show_status_bar);
        let _ = std::fs::remove_file(path);
    }
}
