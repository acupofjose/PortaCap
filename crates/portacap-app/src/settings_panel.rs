//! The settings panel: a click-driven overlay for choosing the capture device,
//! video mode and audio input, and for changing the saved preferences.
//!
//! This file only *draws*. The player view fills in [`PanelData`] and
//! handles each [`PanelAction`], so what a click does is not decided here.

use display_geometry::{AspectOverride, ScalingMode};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString, div, prelude::*, px,
    rgba,
};

use crate::player_view::PlayerView;

/// Translucent black behind the panel text.
const PANEL_BACKGROUND: u32 = 0x0a_0a_0a_f0;
/// Highlight for the option that is currently chosen.
const SELECTED_BACKGROUND: u32 = 0x2f_6f_eb_c0;
/// Highlight under the mouse.
const HOVER_BACKGROUND: u32 = 0xff_ff_ff_20;
/// Frame-rate ceilings offered in the panel. 120 suits ProMotion MacBook Pros.
pub const REFRESH_CHOICES_HZ: [f64; 2] = [60.0, 120.0];

/// Something the user can click in the panel.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelAction {
    /// Capture from the device with this unique id.
    SelectDevice(String),
    /// List the capture devices again.
    RefreshDevices,
    /// Lock the video mode at this index, or `None` to let PortaCap choose.
    SelectMode(Option<usize>),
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
    /// Mute or unmute.
    ToggleMute,
    /// Change the volume by this fraction (0–1 scale).
    ChangeVolume(f32),
    /// Change the audio delay by this many milliseconds.
    ChangeAvOffset(i32),
    /// Show or hide the stats overlay.
    ToggleStats,
    /// Close the panel.
    Close,
}

/// One capture device as the panel lists it.
#[derive(Debug, Clone)]
pub struct DeviceRow {
    /// AVFoundation unique id.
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
    /// Labels of the modes the active device offers, by mode index.
    pub modes: Vec<String>,
    /// Index of the mode in use.
    pub active_mode_index: Option<usize>,
    /// True if the user locked a mode for this device model.
    pub has_saved_mode: bool,
    /// Audio inputs CoreAudio lists. Empty for the fake device.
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
    /// Output volume, 0–100.
    pub volume_percent: u32,
    /// Whether audio is muted.
    pub is_muted: bool,
    /// Audio delay in milliseconds.
    pub av_offset_ms: i32,
    /// Whether the stats overlay is on.
    pub show_stats: bool,
}

/// Draws the panel centred over the video.
pub fn render(data: &PanelData, cx: &mut Context<PlayerView>) -> AnyElement {
    let body = panel_root()
        .id("settings-panel")
        .w(px(620.0))
        .max_h_full()
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
        .rounded_md()
        .bg(rgba(PANEL_BACKGROUND))
        .text_sm()
        .child(header(cx))
        .child(device_section(data, cx))
        .child(mode_section(data, cx))
        .child(audio_input_section(data, cx))
        .child(picture_section(data, cx))
        .child(audio_section(data, cx))
        .child(other_section(data, cx));
    // `top_0`/`left_0` matter: an absolute box without them is placed where it would
    // have sat in the flow, which is below the full-height video view, off screen.
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .p_4()
        .flex()
        .items_center()
        .justify_center()
        .child(body)
        .into_any_element()
}

/// The panel's outer box. Tests can look it up by name to check where it was laid out.
fn panel_root() -> gpui::Div {
    let root = div();
    #[cfg(test)]
    let root = root.debug_selector(|| "settings-panel".to_string());
    root
}

fn header(cx: &mut Context<PlayerView>) -> AnyElement {
    div()
        .flex()
        .justify_between()
        .items_center()
        .child(div().text_lg().font_weight(FontWeight::BOLD).child("Settings"))
        .child(button(("settings-close", 0), "Close (Esc)", false, PanelAction::Close, cx))
        .into_any_element()
}

fn device_section(data: &PanelData, cx: &mut Context<PlayerView>) -> AnyElement {
    let mut rows: Vec<AnyElement> = Vec::new();
    for (index, device) in data.devices.iter().enumerate() {
        let is_active = data.active_device_id.as_deref() == Some(device.unique_id.as_str());
        rows.push(button(
            ("settings-device", index),
            &device.label,
            is_active,
            PanelAction::SelectDevice(device.unique_id.clone()),
            cx,
        ));
    }
    if rows.is_empty() {
        rows.push(note("No capture device found. Plug one in; the list updates by itself."));
    }
    rows.push(button(
        ("settings-refresh", 0),
        "Look again",
        false,
        PanelAction::RefreshDevices,
        cx,
    ));
    section("Capture device", rows)
}

fn mode_section(data: &PanelData, cx: &mut Context<PlayerView>) -> AnyElement {
    if data.modes.is_empty() {
        return section("Video mode", vec![note("Choose a device first.")]);
    }
    let mut rows = vec![button(
        ("settings-mode-auto", 0),
        &automatic_mode_label(data),
        !data.has_saved_mode,
        PanelAction::SelectMode(None),
        cx,
    )];
    for (index, label) in data.modes.iter().enumerate() {
        let is_chosen = data.has_saved_mode && data.active_mode_index == Some(index);
        rows.push(button(
            ("settings-mode", index),
            label,
            is_chosen,
            PanelAction::SelectMode(Some(index)),
            cx,
        ));
    }
    section("Video mode", rows)
}

/// Label of the "Automatic" video mode row. While capturing it names the mode automatic
/// selection actually settled on, so the user can see what "automatic" resolved to.
fn automatic_mode_label(data: &PanelData) -> String {
    let chosen_label = data.active_mode_index.and_then(|index| data.modes.get(index));
    match chosen_label {
        Some(label) if !data.has_saved_mode => format!("Automatic: now using {label}"),
        _ => "Automatic (best mode PortaCap can find)".to_string(),
    }
}

/// Label of the "Automatic" audio input row. Names the input automatic matching found, if any.
fn automatic_audio_label(data: &PanelData) -> String {
    match data.active_audio_input.as_deref() {
        Some(name) if !data.is_audio_input_pinned => format!("Automatic: now using {name}"),
        _ => "Automatic (match the video device)".to_string(),
    }
}

fn audio_input_section(data: &PanelData, cx: &mut Context<PlayerView>) -> AnyElement {
    if data.audio_inputs.is_empty() {
        return section("Audio input", vec![note("The test pattern plays its own test tone.")]);
    }
    let mut rows = vec![button(
        ("settings-audio-auto", 0),
        &automatic_audio_label(data),
        !data.is_audio_input_pinned,
        PanelAction::SelectAudioInput(None),
        cx,
    )];
    for (index, name) in data.audio_inputs.iter().enumerate() {
        let is_pinned_choice =
            data.is_audio_input_pinned && data.active_audio_input.as_deref() == Some(name.as_str());
        rows.push(button(
            ("settings-audio-input", index),
            name,
            is_pinned_choice,
            PanelAction::SelectAudioInput(Some(name.clone())),
            cx,
        ));
    }
    section("Audio input", rows)
}

fn picture_section(data: &PanelData, cx: &mut Context<PlayerView>) -> AnyElement {
    let scaling_buttons = ScalingMode::ALL.iter().enumerate().map(|(index, mode)| {
        button(
            ("settings-scaling", index),
            mode.label(),
            *mode == data.scaling,
            PanelAction::SetScaling(*mode),
            cx,
        )
    });
    let scaling_row = choice_line("Scaling", scaling_buttons.collect());
    let aspect_buttons = AspectOverride::ALL.iter().enumerate().map(|(index, aspect)| {
        button(
            ("settings-aspect", index),
            aspect.label(),
            *aspect == data.aspect,
            PanelAction::SetAspect(*aspect),
            cx,
        )
    });
    let aspect_row = choice_line("Aspect", aspect_buttons.collect());
    let refresh_buttons = REFRESH_CHOICES_HZ.iter().enumerate().map(|(index, hz)| {
        button(
            ("settings-refresh-ceiling", index),
            &format!("{hz:.0} fps"),
            (data.refresh_ceiling_hz - hz).abs() < 0.5,
            PanelAction::SetRefreshCeiling(*hz),
            cx,
        )
    });
    let refresh_row = choice_line("Highest frame rate", refresh_buttons.collect());
    let compressed_row = choice_line(
        "Compressed (MJPEG) modes",
        vec![button(
            ("settings-compressed", 0),
            if data.allow_compressed_modes { "Allowed" } else { "Not allowed" },
            data.allow_compressed_modes,
            PanelAction::ToggleCompressedModes,
            cx,
        )],
    );
    section("Picture", vec![scaling_row, aspect_row, refresh_row, compressed_row])
}

fn audio_section(data: &PanelData, cx: &mut Context<PlayerView>) -> AnyElement {
    let mute_row = choice_line(
        "Sound",
        vec![button(
            ("settings-mute", 0),
            if data.is_muted { "Muted" } else { "On" },
            data.is_muted,
            PanelAction::ToggleMute,
            cx,
        )],
    );
    let volume_row = choice_line(
        &format!("Volume {} %", data.volume_percent),
        vec![
            button(("settings-volume-down", 0), "−", false, PanelAction::ChangeVolume(-0.05), cx),
            button(("settings-volume-up", 0), "+", false, PanelAction::ChangeVolume(0.05), cx),
        ],
    );
    let offset_row = choice_line(
        &format!("Audio delay {:+} ms", data.av_offset_ms),
        vec![
            button(("settings-offset-down", 0), "−", false, PanelAction::ChangeAvOffset(-5), cx),
            button(("settings-offset-up", 0), "+", false, PanelAction::ChangeAvOffset(5), cx),
        ],
    );
    section("Audio", vec![mute_row, volume_row, offset_row])
}

fn other_section(data: &PanelData, cx: &mut Context<PlayerView>) -> AnyElement {
    let stats_row = choice_line(
        "Stats overlay",
        vec![button(
            ("settings-stats", 0),
            if data.show_stats { "Shown" } else { "Hidden" },
            data.show_stats,
            PanelAction::ToggleStats,
            cx,
        )],
    );
    section("Other", vec![stats_row, note("Press , to open or close this panel.")])
}

// ----- building blocks --------------------------------------------------------

fn section(title: &str, rows: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().font_weight(FontWeight::BOLD).child(SharedString::from(title.to_string())))
        .children(rows)
        .into_any_element()
}

/// A label on the left and a row of buttons on the right.
fn choice_line(label: &str, buttons: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(div().child(SharedString::from(label.to_string())))
        .child(div().flex().gap_1().children(buttons))
        .into_any_element()
}

fn note(text: &str) -> AnyElement {
    div().text_xs().opacity(0.7).child(SharedString::from(text.to_string())).into_any_element()
}

/// A clickable row or chip. `is_selected` paints it as the current choice.
fn button(
    id: (&'static str, usize),
    label: &str,
    is_selected: bool,
    action: PanelAction,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_sm()
        .cursor_pointer()
        .when(is_selected, |element| element.bg(rgba(SELECTED_BACKGROUND)))
        .hover(|style| style.bg(rgba(HOVER_BACKGROUND)))
        .child(SharedString::from(label.to_string()))
        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.apply_panel_action(action.clone(), cx);
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel_data(has_saved_mode: bool, active_mode_index: Option<usize>) -> PanelData {
        PanelData {
            devices: Vec::new(),
            active_device_id: None,
            modes: vec!["1280×720 · 60 fps".to_string(), "1920×1080 · 120 fps".to_string()],
            active_mode_index,
            has_saved_mode,
            audio_inputs: Vec::new(),
            active_audio_input: None,
            is_audio_input_pinned: false,
            scaling: ScalingMode::default(),
            aspect: AspectOverride::default(),
            allow_compressed_modes: false,
            refresh_ceiling_hz: 120.0,
            volume_percent: 100,
            is_muted: false,
            av_offset_ms: 0,
            show_stats: false,
        }
    }

    #[test]
    fn automatic_row_names_the_mode_automatic_chose() {
        let label = automatic_mode_label(&panel_data(false, Some(1)));
        assert_eq!(label, "Automatic: now using 1920×1080 · 120 fps");
    }

    #[test]
    fn automatic_row_keeps_generic_text_when_a_mode_is_locked_or_unknown() {
        let generic = "Automatic (best mode PortaCap can find)";
        assert_eq!(automatic_mode_label(&panel_data(true, Some(1))), generic);
        assert_eq!(automatic_mode_label(&panel_data(false, None)), generic);
    }

    #[test]
    fn automatic_audio_row_names_the_matched_input() {
        let mut data = panel_data(false, Some(0));
        data.active_audio_input = Some("USB2 Digital Audio".to_string());
        assert_eq!(automatic_audio_label(&data), "Automatic: now using USB2 Digital Audio");
        data.is_audio_input_pinned = true;
        assert_eq!(automatic_audio_label(&data), "Automatic (match the video device)");
        data.is_audio_input_pinned = false;
        data.active_audio_input = None;
        assert_eq!(automatic_audio_label(&data), "Automatic (match the video device)");
    }
}
