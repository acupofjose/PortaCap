//! The resolution, refresh rate and codec selects of the settings sheet.
//!
//! What each select may offer, and what a pick leads to, is decided in
//! `capture_core::mode_selection`. This module keeps gpui-kit's select state in step with those
//! options and hands each pick to the player view.

use capture_core::{ModeChange, ModeOptions, frame_rate_label, pixel_format_labels};
use gpui::{
    AnyElement, App, AppContext, Context, DismissEvent, Entity, Focusable, IntoElement,
    SharedString, Subscription, Window, div, prelude::*,
};
use gpui_kit::component::{
    Sizable,
    select::{Select, SelectEvent, SelectItem, SelectState},
};

use super::codec_help::codec_help;
use super::{PanelAction, SettingsSheet, apply, stacked_line};
use crate::touch_layout::{CONTROL_SIZE, TOUCH_TARGET, touch_target};

/// One row of a select: its text, and the change picking it asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct ModeItem {
    label: SharedString,
    change: ModeChange,
}

impl SelectItem for ModeItem {
    type Value = ModeChange;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &ModeChange {
        &self.change
    }
}

/// What one select offers and which row is picked.
#[derive(Debug, Clone, PartialEq)]
struct SelectContent {
    items: Vec<ModeItem>,
    picked: ModeChange,
}

/// The rows of the resolution, refresh rate and codec selects, in that order.
fn contents(options: &ModeOptions) -> [SelectContent; 3] {
    let item = |label: String, change| ModeItem { label: label.into(), change };
    let resolutions = options
        .resolutions
        .iter()
        .map(|&resolution| item(resolution.to_string(), ModeChange::Resolution(resolution)))
        .collect();
    let frame_rates = options
        .frame_rates
        .iter()
        .map(|&fps| item(frame_rate_label(fps), ModeChange::FrameRate(fps)))
        .collect();
    let pixel_formats = pixel_format_labels(&options.pixel_formats)
        .into_iter()
        .zip(&options.pixel_formats)
        .map(|(label, &format)| item(label, ModeChange::PixelFormat(format)))
        .collect();
    [
        SelectContent { items: resolutions, picked: ModeChange::Resolution(options.resolution) },
        SelectContent { items: frame_rates, picked: ModeChange::FrameRate(options.frame_rate) },
        SelectContent {
            items: pixel_formats,
            picked: ModeChange::PixelFormat(options.pixel_format),
        },
    ]
}

type ModeSelectState = SelectState<Vec<ModeItem>>;

/// The label above each select and its element id, in the order of [`contents`].
const SELECTS: [(&str, &str); 3] = [
    ("Resolution", "settings-mode-resolution"),
    ("Refresh rate", "settings-mode-frame-rate"),
    (CODEC_LABEL, "settings-mode-codec"),
];

const CODEC_LABEL: &str = "Codec";

/// The three selects' state, kept between draws so an open menu stays open.
pub struct ModeSelects {
    states: [Entity<ModeSelectState>; 3],
    /// The options the states were last filled from.
    shown: Option<ModeOptions>,
    _subscriptions: Vec<Subscription>,
}

impl ModeSelects {
    /// Creates three empty selects that report their picks to `cx`'s sheet.
    pub fn new(window: &mut Window, cx: &mut Context<SettingsSheet>) -> Self {
        let states =
            [(); 3].map(|()| cx.new(|cx| ModeSelectState::new(Vec::new(), None, window, cx)));
        let subscriptions = states
            .iter()
            .flat_map(|state| {
                [
                    cx.subscribe_in(state, window, SettingsSheet::pick_mode),
                    cx.subscribe_in(state, window, SettingsSheet::leave_closed_select),
                ]
            })
            .collect();
        Self { states, shown: None, _subscriptions: subscriptions }
    }

    /// Shows `options`. Leaves alone what already matches, so calling this on every draw does
    /// not cause another one. A pick the player did not carry out is put back.
    pub fn sync(
        &mut self,
        options: &ModeOptions,
        window: &mut Window,
        cx: &mut Context<SettingsSheet>,
    ) {
        let has_new_items = self.shown.as_ref() != Some(options);
        for (state, content) in self.states.iter().zip(contents(options)) {
            state.update(cx, |state, cx| {
                if has_new_items {
                    state.set_items(content.items, window, cx);
                }
                if has_new_items || state.selected_value() != Some(&content.picked) {
                    state.set_selected_value(&content.picked, window, cx);
                }
            });
        }
        self.shown = Some(options.clone());
    }

    /// The three selects, each under its label, with the codec help beside "Codec".
    pub fn rows(&self, cx: &App) -> Vec<AnyElement> {
        let mut help = self.shown.as_ref().map(|options| codec_help(options, cx));
        self.states
            .iter()
            .zip(SELECTS)
            .map(|(state, (label, id))| {
                let select = Select::new(state)
                    .id(id)
                    .accessibility_label(label)
                    .with_size(CONTROL_SIZE)
                    .map(|select| touch_target(select, TOUCH_TARGET))
                    .into_any_element();
                // Tests look the row up by name to click the select.
                let row = div().w_full().child(select);
                #[cfg(test)]
                let row = row.debug_selector(move || id.to_string());
                let help = if label == CODEC_LABEL { help.take() } else { None };
                let heading = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(SharedString::from(label))
                    .children(help);
                stacked_line(heading.into_any_element(), row.into_any_element())
            })
            .collect()
    }
}

impl SettingsSheet {
    /// Hands a pick in one of the mode selects to the player view.
    fn pick_mode(
        &mut self,
        _: &Entity<ModeSelectState>,
        event: &SelectEvent<Vec<ModeItem>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SelectEvent::Confirm(Some(change)) = event else { return };
        apply(&self.player, PanelAction::ChangeMode(*change), cx);
    }

    /// gpui-kit leaves the keyboard on a select after its menu closes, where the arrow keys
    /// would open it again instead of changing the volume. Hands the keyboard back.
    fn leave_closed_select(
        &mut self,
        select: &Entity<ModeSelectState>,
        _: &DismissEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !select.focus_handle(cx).is_focused(window) {
            return;
        }
        // The player view outlives the sheet; if it is gone there is nothing to focus.
        let _ = self.player.update(cx, |view, cx| view.focus_player(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use capture_core::{FourCc, Resolution};

    use super::*;

    #[test]
    fn rows_read_as_plain_values_and_pick_the_one_in_use() {
        let full_hd = Resolution { width: 1920, height: 1080 };
        let options = ModeOptions {
            resolutions: vec![full_hd],
            frame_rates: vec![60.0, 59.94],
            pixel_formats: vec![FourCc::NV12_VIDEO_RANGE, FourCc::MJPEG],
            device_pixel_formats: vec![FourCc::NV12_VIDEO_RANGE, FourCc::MJPEG],
            resolution: full_hd,
            frame_rate: 59.94,
            pixel_format: FourCc::MJPEG,
        };
        let labels: Vec<Vec<String>> = contents(&options)
            .iter()
            .map(|content| content.items.iter().map(|item| item.label.to_string()).collect())
            .collect();
        assert_eq!(labels[0], ["1920×1080"]);
        assert_eq!(labels[1], ["60 fps", "59.94 fps"]);
        assert_eq!(labels[2], ["NV12 (raw)", "MJPEG (compressed)"]);
        for content in contents(&options) {
            assert!(content.items.iter().any(|item| item.change == content.picked));
        }
    }
}
