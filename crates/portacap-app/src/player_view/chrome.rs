//! The window chrome around the picture: the title bar, the status bar and the settings sheet.
//!
//! Kept apart from `player_view.rs` so that file stays about capture and the picture. The
//! title bar replaces macOS's own (the window uses a transparent title area), and is left out
//! in full screen, where macOS hides the title area anyway. The settings sheet is drawn here
//! too, over everything under the title bar.

use capture_core::{NegotiationOutcome, SignalReport};
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, SharedString, Window, div, prelude::*, px,
};
use gpui_kit::base::motion::{Presence, Transition};
use gpui_kit::component::{
    ActiveTheme, IconName, Selectable, Sizable, TITLE_BAR_HEIGHT, TitleBar,
    button::{Button, ButtonVariants},
    status_bar::StatusBar,
};

use super::PlayerView;
use crate::help_text;
use crate::settings_sheet::{SHEET_WIDTH, SettingsSheet};

/// Height of the status bar under the picture, in logical pixels. Fixed so the picture can be
/// placed exactly in the space left over (see `VideoView::reserved_height`).
const STATUS_BAR_HEIGHT: f32 = 28.0;
/// How long the settings sheet takes to slide in or out.
const SHEET_SLIDE_DURATION: Duration = Duration::from_millis(200);
/// How dark the backdrop behind the open settings sheet is (0 clear, 1 black).
const BACKDROP_OPACITY: f32 = 0.35;

impl PlayerView {
    /// Height the title bar and status bar take from the window right now.
    pub(super) fn reserved_height(&self, window: &Window) -> f32 {
        let title = if window.is_fullscreen() { 0.0 } else { f32::from(TITLE_BAR_HEIGHT) };
        let status = if self.settings.show_status_bar { STATUS_BAR_HEIGHT } else { 0.0 };
        title + status
    }

    /// Opens or closes the settings sheet. It slides in or out over the next frames. Opening
    /// it lists the audio inputs again (see [`Self::refresh_audio_inputs`]).
    pub(super) fn set_settings_open(&mut self, is_open: bool) {
        if is_open && !self.is_settings_open {
            self.needs_audio_input_refresh = true;
        }
        self.is_settings_open = is_open;
    }

    /// Shows or hides the status bar and remembers the choice.
    pub(super) fn toggle_status_bar_now(&mut self) {
        self.settings.show_status_bar = !self.settings.show_status_bar;
        self.settings.save();
    }

    /// The settings sheet: a panel sliding in from the left over the picture and status bar,
    /// with a dimmed backdrop that closes it when clicked. `None` once it has slid out.
    ///
    /// Drawn by the player itself rather than gpui-kit's sheet layer, because the kit's sheet
    /// only animates opening and vanishes at once on close. gpui-kit's `Presence` plays the
    /// same eased slide both ways, and reverses smoothly if the sheet is toggled mid-slide.
    pub(super) fn settings_sheet_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let slide = Presence::new("settings-sheet", self.is_settings_open)
            .transition(Transition::new(SHEET_SLIDE_DURATION))
            .sample(window, cx);
        if !slide.should_render() {
            return None;
        }
        let shown = slide.progress.clamp(0.0, 1.0);
        let content = self.settings_sheet_content(cx);
        let title_height = if window.is_fullscreen() { px(0.0) } else { TITLE_BAR_HEIGHT };
        let theme = cx.theme();
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(BACKDROP_OPACITY * shown))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::close_settings_on_click));
        let panel = div()
            .id("settings-panel")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-SHEET_WIDTH * (1.0 - shown)))
            .w(px(SHEET_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .border_r_1()
            .border_color(theme.border)
            .shadow_xl()
            .occlude()
            .child(Self::settings_sheet_header(cx))
            .child(div().flex_1().min_h_0().px_4().pb_4().child(content));
        let layer = div()
            .absolute()
            .top(title_height)
            .left_0()
            .right_0()
            .bottom_0()
            .child(backdrop)
            .child(panel);
        Some(layer.into_any_element())
    }

    /// "Settings" and a close button along the top of the sheet.
    fn settings_sheet_header(cx: &mut Context<Self>) -> impl IntoElement {
        let close_button = Button::new("settings-close")
            .ghost()
            .small()
            .icon(IconName::Close)
            .tooltip("Close (Esc)")
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.set_settings_open(false);
                cx.notify();
            }));
        div()
            .flex()
            .items_center()
            .justify_between()
            .pl_4()
            .pr_3()
            .py_2()
            .font_weight(FontWeight::SEMIBOLD)
            .child("Settings")
            .child(close_button)
    }

    fn close_settings_on_click(
        &mut self,
        _: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_settings_open(false);
        cx.notify();
    }

    /// The sheet's content view, made on first use so it keeps its tab between openings.
    pub(super) fn settings_sheet_content(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Entity<SettingsSheet> {
        if let Some(content) = &self.settings_sheet {
            return content.clone();
        }
        let player = cx.entity();
        let content = cx.new(|cx| SettingsSheet::new(&player, cx));
        self.settings_sheet = Some(content.clone());
        content
    }

    /// The title bar: app name on the left, status bar and settings buttons on the right.
    /// `None` in full screen.
    pub(super) fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if window.is_fullscreen() {
            return None;
        }
        let status_bar_button = Button::new("title-status-bar")
            .ghost()
            .xsmall()
            .icon(IconName::PanelBottom)
            .tooltip("Status bar (I)")
            .selected(self.settings.show_status_bar)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.toggle_status_bar_now();
                cx.notify();
            }));
        let settings_button = Button::new("title-settings")
            .ghost()
            .xsmall()
            .icon(IconName::Settings)
            .tooltip("Settings (,)")
            .selected(self.is_settings_open)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.set_settings_open(!view.is_settings_open);
                cx.notify();
            }));
        let content = div()
            .flex()
            .flex_1()
            .items_center()
            .justify_between()
            .pr_2()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("PortaCap"))
            .child(div().flex().gap_1().child(status_bar_button).child(settings_button));
        Some(TitleBar::new().child(content).into_any_element())
    }

    /// The status bar: device and mode on the left, warnings in the middle, picture and
    /// audio state on the right. `None` while hidden.
    pub(super) fn status_bar(&self, report: &SignalReport, cx: &App) -> Option<AnyElement> {
        if !self.settings.show_status_bar {
            return None;
        }
        let theme = cx.theme();
        let picture = report.describe().into_iter().next().unwrap_or_default();
        let mut bar = StatusBar::new()
            .h(px(STATUS_BAR_HEIGHT))
            .bg(theme.title_bar)
            .border_color(theme.title_bar_border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .left(div().child(SharedString::from(self.device_summary())))
            .right(div().child(SharedString::from(picture)))
            .right(div().child(SharedString::from(self.audio_summary())));
        if let Some(warning) = self.first_warning() {
            bar = bar.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .overflow_hidden()
                    .text_color(theme.warning)
                    .child(gpui_kit::component::Icon::new(IconName::TriangleAlert).xsmall())
                    .child(div().truncate().child(SharedString::from(warning))),
            );
        }
        Some(bar.into_any_element())
    }

    /// "Device · mode · USB link", or what is going on when nothing is capturing.
    fn device_summary(&self) -> String {
        let Some(active) = &self.active else {
            return if self.is_starting { "Starting capture…" } else { "No capture device" }
                .to_string();
        };
        let mut parts = vec![active.device.name.clone(), active.report.active_mode.to_string()];
        if let Some(speed) = active.usb_speed {
            parts.push(speed.label().to_string());
        }
        parts.join(" · ")
    }

    /// "Audio: input · volume", or why there is no sound.
    fn audio_summary(&self) -> String {
        let Some(active) = &self.active else { return "Audio: off".to_string() };
        if active.audio.passthrough.is_none() {
            return "Audio: not playing".to_string();
        }
        let input = active.audio.input_name.as_deref().unwrap_or("automatic");
        if self.audio_control.is_muted() {
            return format!("Audio: {input} · muted");
        }
        format!("Audio: {input} · {:.0} %", self.audio_control.volume() * 100.0)
    }

    /// The most important problem worth a glance: a substituted mode, a slow USB link, a
    /// device delivering fewer frames than promised, or an audio problem.
    fn first_warning(&self) -> Option<String> {
        let active = self.active.as_ref()?;
        if let NegotiationOutcome::Substituted { requested, actual } = &active.report.outcome {
            return Some(format!("Asked for {requested}, got {actual}"));
        }
        if active.looks_like_usb2 {
            return Some(help_text::USB2_WARNING.to_string());
        }
        if let Some(warning) = self.under_delivery_warning(&self.cadence_snapshot()) {
            return Some(warning);
        }
        active.audio.problem.clone()
    }
}
