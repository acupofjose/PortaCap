//! The settings sheet: slides in from the left with tabs for video, picture, audio and
//! information, so the user can choose the capture device, mode and audio input and change
//! the saved preferences.
//!
//! The sheet is its own small view so it redraws whenever the player view changes, even
//! though gpui-kit draws sheets in a layer above the player. It only *draws*: the player
//! view fills in [`PanelData`] and handles each [`PanelAction`], so what a click does is
//! not decided here.

mod codec_help;
mod mode_selects;
mod nvidia_rows;

use capture_core::{ModeChange, ModeOptions};
use display_geometry::{AspectOverride, ScalingMode};
use gpui::{
    Action, AnyElement, App, ClickEvent, Context, Entity, IntoElement, Render, SharedString,
    Subscription, WeakEntity, Window, div, prelude::*, px,
};
use gpui_kit::component::{
    ActiveTheme, IconName, Selectable, Sizable,
    button::{Button, ButtonGroup, ButtonVariants},
    group_box::{GroupBox, GroupBoxVariants},
    switch::Switch,
    tab::{Tab, TabBar},
};

use crate::actions::{
    self, CheckForUpdates, HAS_WINDOW_MENU_BAR, Quit, ReportIssue, ShowAbout, ShowLicenses,
    ToggleFullScreen,
};
use crate::help_text;
use crate::nvidia_setup::NvidiaSetupView;
use crate::platform;
use crate::player_view::PlayerView;
use crate::touch_layout::{
    CONTROL_SIZE, IS_TOUCH_FIRST, SECONDARY_CONTROL_SIZE, SECONDARY_TOUCH_TARGET, TAB_SIZE,
    TOUCH_TARGET, touch_target,
};
use mode_selects::ModeSelects;

/// Frame-rate ceilings offered in the panel. 120 suits high-refresh displays.
pub const REFRESH_CHOICES_HZ: [f64; 2] = [60.0, 120.0];
/// Volume change per click of the − / + buttons (0–1 scale).
const VOLUME_STEP: f32 = 0.05;
/// Audio delay change per click of the − / + buttons, in milliseconds.
const AV_OFFSET_STEP_MS: i32 = 5;

/// Something the user can click in the panel.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelAction {
    /// Capture from the device with this unique id.
    SelectDevice(String),
    /// List the capture devices again.
    RefreshDevices,
    /// Pick another resolution, refresh rate or codec, which locks the resulting mode.
    ChangeMode(ModeChange),
    /// Let PortaCap choose the video mode (`true`), or keep the one in use (`false`).
    SetAutomaticMode(bool),
    /// Use this audio input, or `None` to match one to the video device.
    SelectAudioInput(Option<String>),
    /// Change how the picture is fitted into the window.
    SetScaling(ScalingMode),
    /// Change the picture shape override.
    SetAspect(AspectOverride),
    /// Allow or forbid automatic choice of compressed (MJPEG) modes.
    ToggleCompressedModes,
    /// Highest frame rate worth capturing.
    SetRefreshCeiling(f64),
    /// Turn frame generation on or off.
    ToggleFrameGeneration,
    /// Pick the folder holding NVIDIA's frame generation libraries.
    ChooseNvidiaFolder,
    /// Stop using NVIDIA's libraries and blend pictures instead.
    ForgetNvidiaFolder,
    /// Show one of NVIDIA's licence texts, by its place in the list.
    OpenNvidiaLicence(usize),
    /// Accept NVIDIA's licence terms, or take that back.
    ToggleNvidiaLicenceAccepted,
    /// Download NVIDIA's libraries and use them.
    DownloadNvidiaRuntime,
    /// Stop the download.
    CancelNvidiaDownload,
    /// Use the libraries downloaded earlier.
    UseDownloadedNvidiaRuntime,
    /// Mute or unmute.
    ToggleMute,
    /// Change the volume by this fraction (0–1 scale).
    ChangeVolume(f32),
    /// Change the audio delay by this many milliseconds.
    ChangeAvOffset(i32),
    /// Show or hide the stats overlay.
    ToggleStats,
    /// Show or hide the status bar.
    ToggleStatusBar,
}

/// One capture device as the panel lists it.
#[derive(Debug, Clone)]
pub struct DeviceRow {
    /// The capture backend's unique id for the device.
    pub unique_id: String,
    /// Text to show.
    pub label: String,
}

/// Everything the panel shows, copied out of the player view.
#[derive(Debug, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a flat record of independent on/off settings, one per switch in the panel"
)]
pub struct PanelData {
    /// Devices that are plugged in.
    pub devices: Vec<DeviceRow>,
    /// Unique id of the device that is capturing, if any.
    pub active_device_id: Option<String>,
    /// What the three mode selects offer and show. `None` while nothing is capturing.
    pub mode_options: Option<ModeOptions>,
    /// True while a capture is starting.
    pub is_starting: bool,
    /// True if the user locked a mode for this device model.
    pub has_saved_mode: bool,
    /// Audio inputs the system lists. Empty for the fake device.
    pub audio_inputs: Vec<String>,
    /// Audio input in use.
    pub active_audio_input: Option<String>,
    /// True if the user picked the audio input by hand.
    pub is_audio_input_pinned: bool,
    /// Current scaling mode.
    pub scaling: ScalingMode,
    /// Current aspect override.
    pub aspect: AspectOverride,
    /// Whether compressed modes may be chosen automatically.
    pub allow_compressed_modes: bool,
    /// Frame-rate ceiling for automatic mode choice.
    pub refresh_ceiling_hz: f64,
    /// Whether frame generation is on.
    pub frame_generation: bool,
    /// The NVIDIA runtime folder in use, as text. `None` blends pictures.
    pub nvidia_runtime_folder: Option<String>,
    /// Why NVIDIA frame generation has stopped, if it has.
    pub frame_generation_failure: Option<String>,
    /// Getting NVIDIA's libraries from inside the app, while none are in use.
    pub nvidia_setup: Option<NvidiaSetupView>,
    /// Output volume, 0–100.
    pub volume_percent: u32,
    /// Whether audio is muted.
    pub is_muted: bool,
    /// Audio delay in milliseconds.
    pub av_offset_ms: i32,
    /// Whether the stats overlay is on.
    pub show_stats: bool,
    /// Whether the status bar under the picture is on.
    pub show_status_bar: bool,
    /// Device, signal and audio details for the Info tab, as titled groups of lines.
    pub details: Vec<(String, Vec<String>)>,
}

/// The tabs of the settings sheet, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    /// Capture device and video mode.
    #[default]
    Video,
    /// Scaling, aspect, frame-rate ceiling and compressed modes.
    Picture,
    /// Audio input, sound, volume and delay.
    Audio,
    /// Device, signal and audio details, the stats overlay and the shortcuts.
    Info,
}

impl SettingsTab {
    /// Every tab, in display order. The tab bar reports clicks by index into this.
    pub const ALL: [Self; 4] = [Self::Video, Self::Picture, Self::Audio, Self::Info];

    /// Text on the tab.
    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Picture => "Picture",
            Self::Audio => "Audio",
            Self::Info => "Info",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0)
    }
}

/// The content of the settings sheet. gpui-kit owns the sheet itself (its frame, title,
/// close button and slide-in); this view fills it and keeps the chosen tab.
pub struct SettingsSheet {
    player: WeakEntity<PlayerView>,
    tab: SettingsTab,
    /// Made when the Video tab is first drawn, which is when a window is at hand.
    mode_selects: Option<ModeSelects>,
    _player_changes: Subscription,
}

impl SettingsSheet {
    /// Creates the content for `player`, redrawing whenever the player view changes.
    pub fn new(player: &Entity<PlayerView>, cx: &mut Context<Self>) -> Self {
        Self {
            player: player.downgrade(),
            tab: SettingsTab::default(),
            mode_selects: None,
            _player_changes: cx.observe(player, |_, _, cx| cx.notify()),
        }
    }

    /// Switches to `tab`.
    pub fn show_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(tab) = SettingsTab::ALL.get(index) {
            self.show_tab(*tab, cx);
        }
    }

    fn video_tab(
        &mut self,
        data: &PanelData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let selects = self.mode_selects.get_or_insert_with(|| ModeSelects::new(window, cx));
        if let Some(options) = &data.mode_options {
            selects.sync(options, window, cx);
        }
        let rows = selects.rows(cx);
        vec![device_section(data, &self.player), mode_section(data, rows, &self.player)]
    }
}

impl Render for SettingsSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(player) = self.player.upgrade() else { return div().into_any_element() };
        let data = player.read(cx).panel_data(cx);
        let tab_bar = TabBar::new("settings-tabs")
            .underline()
            .with_size(TAB_SIZE)
            .children(SettingsTab::ALL.iter().map(|tab| touch_tab(Tab::new().label(tab.label()))))
            .selected_index(self.tab.index())
            .on_click(cx.listener(|sheet, index: &usize, _, cx| sheet.select_tab(*index, cx)));
        let video = (self.tab == SettingsTab::Video).then(|| self.video_tab(&data, window, cx));
        let player = &self.player;
        let body = match self.tab {
            SettingsTab::Video => video.unwrap_or_default(),
            SettingsTab::Picture => picture_tab(&data, player),
            SettingsTab::Audio => audio_tab(&data, player),
            SettingsTab::Info => info_tab(&data, player, window.is_fullscreen(), cx),
        };
        sheet_root()
            .id("settings-sheet")
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(tab_bar)
            .child(
                div()
                    .id("settings-tab-body")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(body),
            )
            .into_any_element()
    }
}

/// The sheet's outer box. Tests can look it up by name to check where it was laid out.
fn sheet_root() -> gpui::Div {
    let root = div();
    #[cfg(test)]
    let root = root.debug_selector(|| "settings-sheet".to_string());
    root
}

// ----- tabs -------------------------------------------------------------------

fn picture_tab(data: &PanelData, player: &WeakEntity<PlayerView>) -> Vec<AnyElement> {
    let scaling = segmented(
        "settings-scaling",
        ScalingMode::ALL
            .iter()
            .map(|mode| choice(mode.label(), *mode == data.scaling, PanelAction::SetScaling(*mode)))
            .collect(),
        player,
    );
    let aspect = segmented(
        "settings-aspect",
        AspectOverride::ALL
            .iter()
            .map(|aspect| {
                choice(aspect.label(), *aspect == data.aspect, PanelAction::SetAspect(*aspect))
            })
            .collect(),
        player,
    );
    let refresh = segmented(
        "settings-refresh-ceiling",
        REFRESH_CHOICES_HZ
            .iter()
            .map(|hz| {
                let is_chosen = (data.refresh_ceiling_hz - hz).abs() < 0.5;
                choice(&format!("{hz:.0} fps"), is_chosen, PanelAction::SetRefreshCeiling(*hz))
            })
            .collect(),
        player,
    );
    let compressed = switch(
        "settings-compressed",
        data.allow_compressed_modes,
        PanelAction::ToggleCompressedModes,
        player,
    );
    let mut sections = vec![section(
        "Picture",
        vec![
            stacked_line(heading("Scaling"), scaling),
            stacked_line(heading("Aspect"), aspect),
            stacked_line(heading("Highest frame rate"), refresh),
            setting_line("Allow compressed (MJPEG) modes", compressed),
        ],
    )];
    if platform::CAN_MIX_PICTURES {
        sections.push(frame_generation_section(data, player));
    }
    sections
}

/// The experimental frame generation switch and what it costs.
fn frame_generation_section(data: &PanelData, player: &WeakEntity<PlayerView>) -> AnyElement {
    let frame_generation = switch(
        "settings-frame-generation",
        data.frame_generation,
        PanelAction::ToggleFrameGeneration,
        player,
    );
    let folder = data.nvidia_runtime_folder.as_deref();
    let mut rows = vec![
        setting_line("In-between pictures", frame_generation),
        text_line(
            "Experimental. Delays the game by about half a picture. The screen must refresh \
             about twice as often as the game draws.",
        ),
        text_line(&frame_generation_source(folder)),
    ];
    if let Some(failure) = &data.frame_generation_failure {
        rows.push(text_line(&help_text::frame_generation_failure(failure)));
    }
    if let Some(setup) = &data.nvidia_setup {
        rows.extend(nvidia_rows::rows(setup, player));
    }
    rows.push(nvidia_folder_buttons(folder.is_some(), player));
    section("Experimental", rows)
}

/// Says where the in-between pictures come from.
fn frame_generation_source(nvidia_folder: Option<&str>) -> String {
    match nvidia_folder {
        Some(folder) => format!("Made by your NVIDIA card, with the libraries in {folder}"),
        None => "Now a simple blend of neighbouring pictures. NVIDIA frame generation can make \
                 them instead, with NVIDIA's Video Effects runtime: download it here, or choose \
                 its folder if you installed it yourself."
            .to_string(),
    }
}

fn nvidia_folder_buttons(has_folder: bool, player: &WeakEntity<PlayerView>) -> AnyElement {
    let button = |id: &'static str, label: &'static str, action: PanelAction| {
        let button = Button::new(id).outline().xsmall().label(label);
        button.on_click(dispatch(action, player)).into_any_element()
    };
    let choose =
        button("settings-nvidia-folder", "Choose NVIDIA folder…", PanelAction::ChooseNvidiaFolder);
    let forget = has_folder.then(|| {
        button("settings-nvidia-forget", "Use the blend", PanelAction::ForgetNvidiaFolder)
    });
    div().flex().gap_2().pt_1().child(choose).children(forget).into_any_element()
}

fn audio_tab(data: &PanelData, player: &WeakEntity<PlayerView>) -> Vec<AnyElement> {
    let sound = switch("settings-mute", !data.is_muted, PanelAction::ToggleMute, player);
    let volume = stepper(
        "settings-volume",
        &format!("{} %", data.volume_percent),
        PanelAction::ChangeVolume(-VOLUME_STEP),
        PanelAction::ChangeVolume(VOLUME_STEP),
        player,
    );
    let offset = stepper(
        "settings-offset",
        &format!("{:+} ms", data.av_offset_ms),
        PanelAction::ChangeAvOffset(-AV_OFFSET_STEP_MS),
        PanelAction::ChangeAvOffset(AV_OFFSET_STEP_MS),
        player,
    );
    vec![
        audio_input_section(data, player),
        section(
            "Sound",
            vec![
                setting_line("Sound", sound),
                setting_line("Volume", volume),
                setting_line("Audio delay", offset),
            ],
        ),
    ]
}

fn info_tab(
    data: &PanelData,
    player: &WeakEntity<PlayerView>,
    is_full_screen: bool,
    cx: &App,
) -> Vec<AnyElement> {
    let stats = switch("settings-stats", data.show_stats, PanelAction::ToggleStats, player);
    let mut sections = vec![section("Overlay", vec![setting_line("Stats overlay (Tab)", stats)])];
    // With no system menu bar, and the title bar's menus gone in full screen, the sheet must
    // reach everything that only a menu or a key would otherwise offer.
    if HAS_WINDOW_MENU_BAR {
        sections.push(window_section(data, player, is_full_screen));
    }
    if SHOWS_HELP_IN_SHEET {
        sections.push(help_section());
    }
    for (title, lines) in &data.details {
        sections.push(section(title, lines.iter().map(|line| text_line(line)).collect()));
    }
    let shortcuts =
        actions::shortcut_help().map(|(keys, meaning)| shortcut_line(keys, meaning, cx)).collect();
    sections.push(section("Shortcuts", shortcuts));
    sections
}

// ----- sections ---------------------------------------------------------------

/// Status bar, full screen and quitting.
fn window_section(
    data: &PanelData,
    player: &WeakEntity<PlayerView>,
    is_full_screen: bool,
) -> AnyElement {
    let status_bar =
        switch("settings-status-bar", data.show_status_bar, PanelAction::ToggleStatusBar, player);
    let full_screen = if is_full_screen { "Leave Full Screen" } else { "Full Screen" };
    let buttons = button_row(vec![
        action_button("settings-full-screen", full_screen, Box::new(ToggleFullScreen)),
        action_button("settings-quit", "Quit PortaCap", Box::new(Quit)),
    ]);
    section("Window", vec![setting_line("Status bar (I)", status_bar), buttons])
}

/// Whether the sheet offers the Help menu's entries: where no system menu bar holds them
/// (Windows, whose menus live in the title bar and vanish in full screen, and iPadOS).
const SHOWS_HELP_IN_SHEET: bool = HAS_WINDOW_MENU_BAR || cfg!(target_os = "ios");

/// Whether PortaCap checks for updates itself. On iPadOS the App Store updates apps, and an
/// App Store app must not point to other ways of getting a newer version.
const CHECKS_FOR_UPDATES: bool = !cfg!(target_os = "ios");

/// The Help menu's entries.
fn help_section() -> AnyElement {
    let mut buttons = vec![
        action_button("settings-report-issue", "Report an Issue", Box::new(ReportIssue)),
        action_button("settings-licenses", "Open Source Licenses", Box::new(ShowLicenses)),
    ];
    if CHECKS_FOR_UPDATES {
        buttons.push(action_button(
            "settings-updates",
            "Check for Updates",
            Box::new(CheckForUpdates),
        ));
    }
    buttons.push(action_button("settings-about", "About PortaCap", Box::new(ShowAbout)));
    section("Help", vec![button_row(buttons)])
}

fn device_section(data: &PanelData, player: &WeakEntity<PlayerView>) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();
    for (index, device) in data.devices.iter().enumerate() {
        let is_active = data.active_device_id.as_deref() == Some(device.unique_id.as_str());
        rows.push(list_row(
            ("settings-device", index),
            &device.label,
            is_active,
            PanelAction::SelectDevice(device.unique_id.clone()),
            player,
        ));
    }
    if rows.is_empty() {
        rows.push(text_line("No capture device found. Plug one in; the list updates by itself."));
    }
    let refresh = Button::new("settings-refresh")
        .outline()
        .with_size(SECONDARY_CONTROL_SIZE)
        .icon(IconName::RefreshCw)
        .label("Look again")
        .on_click(dispatch(PanelAction::RefreshDevices, player));
    let refresh = touch_target(refresh, SECONDARY_TOUCH_TARGET);
    rows.push(div().pt_1().child(refresh).into_any_element());
    section("Capture device", rows)
}

/// The automatic switch and, under it, the resolution, refresh rate and codec selects.
fn mode_section(
    data: &PanelData,
    selects: Vec<AnyElement>,
    player: &WeakEntity<PlayerView>,
) -> AnyElement {
    if data.mode_options.is_none() {
        let text = if data.is_starting { "Starting capture…" } else { "Choose a device first." };
        return section("Video mode", vec![text_line(text)]);
    }
    let is_automatic = !data.has_saved_mode;
    let automatic = switch(
        "settings-mode-automatic",
        is_automatic,
        PanelAction::SetAutomaticMode(!is_automatic),
        player,
    );
    let mut rows = vec![
        setting_line("Choose automatically", automatic),
        text_line(mode_hint(data.has_saved_mode)),
    ];
    rows.extend(selects);
    section("Video mode", rows)
}

/// Says who picks the video mode, and how to change that.
fn mode_hint(has_saved_mode: bool) -> &'static str {
    if has_saved_mode {
        "Your choice is kept for this device model."
    } else {
        "PortaCap picks the mode shown below. Changing one of these turns automatic off."
    }
}

fn audio_input_section(data: &PanelData, player: &WeakEntity<PlayerView>) -> AnyElement {
    if data.audio_inputs.is_empty() {
        return section(
            "Audio input",
            vec![text_line("The test pattern plays its own test tone.")],
        );
    }
    let mut rows = vec![list_row(
        ("settings-audio-auto", 0),
        &automatic_audio_label(data),
        !data.is_audio_input_pinned,
        PanelAction::SelectAudioInput(None),
        player,
    )];
    for (index, name) in data.audio_inputs.iter().enumerate() {
        let is_pinned_choice =
            data.is_audio_input_pinned && data.active_audio_input.as_deref() == Some(name.as_str());
        rows.push(list_row(
            ("settings-audio-input", index),
            name,
            is_pinned_choice,
            PanelAction::SelectAudioInput(Some(name.clone())),
            player,
        ));
    }
    section("Audio input", rows)
}

/// Label of the "Automatic" audio input row. Names the input automatic matching found, if any.
fn automatic_audio_label(data: &PanelData) -> String {
    match data.active_audio_input.as_deref() {
        Some(name) if !data.is_audio_input_pinned => format!("Automatic: now using {name}"),
        _ => "Automatic (match the video device)".to_string(),
    }
}

// ----- building blocks --------------------------------------------------------

/// A titled, outlined group of rows.
fn section(title: &str, rows: Vec<AnyElement>) -> AnyElement {
    GroupBox::new()
        .outline()
        .title(SharedString::from(title.to_string()))
        .children(rows)
        .into_any_element()
}

/// A label on the left and one small control on the right.
fn setting_line(label: &str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(div().child(SharedString::from(label.to_string())))
        .child(control)
        .into_any_element()
}

/// A heading above a wide control, for button rows that need the sheet's full width.
fn stacked_line(heading: AnyElement, control: AnyElement) -> AnyElement {
    div().flex().flex_col().gap_1().child(heading).child(control).into_any_element()
}

/// A heading that is only text.
fn heading(text: &str) -> AnyElement {
    div().child(SharedString::from(text.to_string())).into_any_element()
}

fn text_line(text: &str) -> AnyElement {
    div().text_xs().child(SharedString::from(text.to_string())).into_any_element()
}

fn shortcut_line(keys: &str, meaning: &str, cx: &App) -> AnyElement {
    div()
        .flex()
        .gap_3()
        .text_xs()
        .child(
            div()
                .w(px(96.0))
                .flex_shrink_0()
                .text_color(cx.theme().muted_foreground)
                .child(SharedString::from(keys.to_string())),
        )
        .child(SharedString::from(meaning.to_string()))
        .into_any_element()
}

/// On a touch screen the tabs share the sheet's width, so each is a wide target; on the desktop
/// they keep the width of their labels.
fn touch_tab(tab: Tab) -> Tab {
    let tab = touch_target(tab, TOUCH_TARGET);
    if IS_TOUCH_FIRST { tab.flex_1() } else { tab }
}

/// Buttons side by side, wrapping onto more lines when they do not fit.
fn button_row(buttons: Vec<AnyElement>) -> AnyElement {
    div().flex().flex_wrap().gap_2().children(buttons).into_any_element()
}

/// A button that does what the menu item for `action` does.
fn action_button(id: &'static str, label: &'static str, action: Box<dyn Action>) -> AnyElement {
    let button = Button::new(id).outline().with_size(CONTROL_SIZE).label(label).on_click(
        move |_: &ClickEvent, window, cx| window.dispatch_action(action.boxed_clone(), cx),
    );
    let button = touch_target(button, TOUCH_TARGET);
    #[cfg(test)]
    let button = button.debug_selector(move || id.to_string());
    button.into_any_element()
}

/// A full-width row in a pick-one list (devices, audio inputs).
fn list_row(
    id: (&'static str, usize),
    label: &str,
    is_selected: bool,
    action: PanelAction,
    player: &WeakEntity<PlayerView>,
) -> AnyElement {
    let button = Button::new(id).ghost().with_size(CONTROL_SIZE);
    touch_target(button, TOUCH_TARGET)
        .w_full()
        .label(SharedString::from(label.to_string()))
        .selected(is_selected)
        .when(is_selected, |button| button.icon(IconName::Check))
        .on_click(dispatch(action, player))
        .into_any_element()
}

/// One option of a [`segmented`] row.
struct Choice {
    label: SharedString,
    is_selected: bool,
    action: PanelAction,
}

fn choice(label: &str, is_selected: bool, action: PanelAction) -> Choice {
    Choice { label: SharedString::from(label.to_string()), is_selected, action }
}

/// A row of joined buttons where exactly one is the current choice.
fn segmented(
    id: &'static str,
    choices: Vec<Choice>,
    player: &WeakEntity<PlayerView>,
) -> AnyElement {
    let buttons: Vec<Button> = choices
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            let button =
                Button::new((id, index)).label(choice.label.clone()).selected(choice.is_selected);
            let button = touch_target(button, TOUCH_TARGET);
            // A filled button marks the current choice; the others stay outlined.
            if choice.is_selected { button.primary() } else { button.outline() }
        })
        .collect();
    let actions: Vec<PanelAction> = choices.into_iter().map(|choice| choice.action).collect();
    let player = player.clone();
    ButtonGroup::new(id)
        .with_size(CONTROL_SIZE)
        .children(buttons)
        .on_click(move |clicked: &Vec<usize>, _, cx| {
            let Some(action) = clicked.first().and_then(|index| actions.get(*index)) else {
                return;
            };
            apply(&player, action.clone(), cx);
        })
        .into_any_element()
}

/// An on/off switch. `action` toggles the setting, so the requested value is not needed.
fn switch(
    id: &'static str,
    is_on: bool,
    action: PanelAction,
    player: &WeakEntity<PlayerView>,
) -> AnyElement {
    let player = player.clone();
    Switch::new(id)
        .with_size(CONTROL_SIZE)
        .checked(is_on)
        .on_click(move |_: &bool, _, cx| apply(&player, action.clone(), cx))
        .into_any_element()
}

/// − value + buttons for a number the user nudges up and down.
fn stepper(
    id: &'static str,
    value: &str,
    decrease: PanelAction,
    increase: PanelAction,
    player: &WeakEntity<PlayerView>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            Button::new((id, 0_usize))
                .outline()
                .with_size(SECONDARY_CONTROL_SIZE)
                .map(|button| touch_target(button, SECONDARY_TOUCH_TARGET))
                .icon(IconName::Minus)
                .on_click(dispatch(decrease, player)),
        )
        .child(div().min_w(px(56.0)).text_center().child(SharedString::from(value.to_string())))
        .child(
            Button::new((id, 1_usize))
                .outline()
                .with_size(SECONDARY_CONTROL_SIZE)
                .map(|button| touch_target(button, SECONDARY_TOUCH_TARGET))
                .icon(IconName::Plus)
                .on_click(dispatch(increase, player)),
        )
        .into_any_element()
}

/// Click handler that hands `action` to the player view.
fn dispatch(
    action: PanelAction,
    player: &WeakEntity<PlayerView>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let player = player.clone();
    move |_, _, cx| apply(&player, action.clone(), cx)
}

/// Hands `action` to the player view, if it is still alive.
fn apply(player: &WeakEntity<PlayerView>, action: PanelAction, cx: &mut App) {
    // The player view outlives the sheet in practice; if it is gone the click has no target.
    let _ = player.update(cx, |view, cx| view.apply_panel_action(action, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel_data() -> PanelData {
        PanelData {
            devices: Vec::new(),
            active_device_id: None,
            mode_options: None,
            is_starting: false,
            has_saved_mode: false,
            audio_inputs: Vec::new(),
            active_audio_input: None,
            is_audio_input_pinned: false,
            scaling: ScalingMode::default(),
            aspect: AspectOverride::default(),
            allow_compressed_modes: false,
            refresh_ceiling_hz: 120.0,
            frame_generation: false,
            nvidia_runtime_folder: None,
            frame_generation_failure: None,
            nvidia_setup: None,
            volume_percent: 100,
            is_muted: false,
            av_offset_ms: 0,
            show_stats: false,
            show_status_bar: true,
            details: Vec::new(),
        }
    }

    #[test]
    fn automatic_audio_row_names_the_matched_input() {
        let mut data = panel_data();
        data.active_audio_input = Some("USB2 Digital Audio".to_string());
        assert_eq!(automatic_audio_label(&data), "Automatic: now using USB2 Digital Audio");
        data.is_audio_input_pinned = true;
        assert_eq!(automatic_audio_label(&data), "Automatic (match the video device)");
        data.is_audio_input_pinned = false;
        data.active_audio_input = None;
        assert_eq!(automatic_audio_label(&data), "Automatic (match the video device)");
    }
}
