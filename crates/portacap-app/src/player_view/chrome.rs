//! The window chrome around the picture: the title bar, the status bar and the settings sheet.
//!
//! Kept apart from `player_view.rs` so that file stays about capture and the picture. The
//! title bar replaces the system's own (the window uses a transparent title area), and is left
//! out in full screen. Where the system shows no menu bar (Windows), the title bar holds the
//! menus, and the settings sheet offers what only a menu would otherwise reach in full screen.
//! The settings sheet is drawn here too, over everything under the title bar.

use capture_core::{NegotiationOutcome, SignalReport, mode_summary};
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, SharedString, Window, div, prelude::*, px,
};
use gpui_kit::base::motion::{Presence, Transition};
use gpui_kit::component::{
    ActiveTheme, IconName, Selectable, Sizable, TITLE_BAR_HEIGHT, TitleBar, WindowExt,
    button::{Button, ButtonVariants},
    menu::AppMenuBar,
    status_bar::StatusBar,
};

use super::PlayerView;
use crate::help_text;
use crate::settings_sheet::SettingsSheet;
use crate::touch_layout::{
    CONTROL_SIZE, IS_TOUCH_FIRST, SHEET_HEADER_TOP_PADDING, SHEET_WIDTH, STATUS_BAR_HEIGHT,
    STATUS_BAR_SIDE_PADDING, TOUCH_TARGET, touch_target,
};

/// How long the settings sheet takes to slide in or out.
const SHEET_SLIDE_DURATION: Duration = Duration::from_millis(200);
/// How dark the backdrop behind the open settings sheet is (0 clear, 1 black).
const BACKDROP_OPACITY: f32 = 0.35;

/// A row for controls placed in the title bar. Outside macOS the whole bar is a window drag
/// area, and Windows takes a press on it as the start of a window move, so the controls must
/// block that area to be clickable. On macOS a pressed button already keeps the window still.
fn title_bar_controls() -> Div {
    let controls = div().flex().items_center();
    if cfg!(target_os = "macos") { controls } else { controls.occlude() }
}

impl PlayerView {
    /// Height the title bar and status bar take from the window right now. On iPad the status
    /// bar also covers the safe area below it (the home indicator), so nothing in it sits
    /// under the indicator.
    pub(super) fn reserved_height(&self, window: &Window) -> f32 {
        let title = if window.is_fullscreen() { 0.0 } else { f32::from(TITLE_BAR_HEIGHT) };
        let status = if self.settings.show_status_bar {
            STATUS_BAR_HEIGHT + f32::from(window.insets().safe_area.bottom)
        } else {
            0.0
        };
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
        let safe_area = window.insets().safe_area;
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
            // Keep the sheet's content out of the iPad's rounded corners and home indicator;
            // the insets are zero on the desktop.
            .pt(safe_area.top)
            .pb(safe_area.bottom)
            .pl(safe_area.left)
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
        let close_button = Button::new("settings-close").ghost().with_size(CONTROL_SIZE);
        let close_button = touch_target(close_button, TOUCH_TARGET)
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
            .mt(px(SHEET_HEADER_TOP_PADDING))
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

    /// The title bar: the menus (or, where the system shows them itself, the app name) on the
    /// left, status bar and settings buttons on the right. `None` in full screen.
    pub(super) fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if window.is_fullscreen() {
            return None;
        }
        let start = match &self.menu_bar {
            Some(menu_bar) => Self::window_menu(menu_bar, cx).into_any_element(),
            None => div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child("PortaCap")
                .into_any_element(),
        };
        let content = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_between()
            .pr_2()
            .child(start)
            .child(self.title_bar_buttons(cx));
        Some(TitleBar::new().child(content).into_any_element())
    }

    /// The menu bar drawn in the title bar.
    fn window_menu(menu_bar: &Entity<AppMenuBar>, cx: &mut Context<Self>) -> Div {
        let menus = title_bar_controls()
            .min_w_0()
            // A menu sends its action to whatever has focus when it opens. With the focus
            // somewhere outside the player, the player's actions would be lost.
            .capture_any_mouse_down(cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.focus_player_if_outside(window, cx);
            }))
            .child(menu_bar.clone());
        #[cfg(test)]
        let menus = menus.debug_selector(|| "window-menu".to_string());
        menus
    }

    /// The status bar and settings buttons at the right end of the title bar.
    fn title_bar_buttons(&self, cx: &mut Context<Self>) -> Div {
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
        let buttons = title_bar_controls().gap_1().child(status_bar_button).child(settings_button);
        #[cfg(test)]
        let buttons = buttons.debug_selector(|| "title-bar-buttons".to_string());
        buttons
    }

    /// Gives the keyboard back to the player, so its shortcuts work.
    pub(crate) fn focus_player(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }

    /// Gives the player the keyboard focus if it is on nothing the player contains. An open
    /// dialog keeps its focus.
    fn focus_player_if_outside(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) && !self.focus_handle.contains_focused(window, cx) {
            self.focus_handle.focus(window, cx);
        }
    }

    /// Closes any open window menu and returns the focus to the player. Needed before the title
    /// bar goes away: an open menu would keep the focus while no longer drawn, and the keyboard
    /// shortcuts would stop working.
    pub(super) fn close_window_menu(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu_bar) = &self.menu_bar else { return };
        menu_bar.update(cx, AppMenuBar::reload);
        self.focus_handle.focus(window, cx);
    }

    /// The status bar: device and mode on the left, warnings in the middle, picture and
    /// audio state on the right. `None` while hidden. Larger text on iPad.
    pub(super) fn status_bar(
        &self,
        report: &SignalReport,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        if !self.settings.show_status_bar {
            return None;
        }
        let theme = cx.theme();
        let picture = report.describe().into_iter().next().unwrap_or_default();
        // On iPad the bar grows by the bottom safe area and its text is centred in the whole
        // bar, which keeps it well clear of the thin home indicator at the very bottom.
        let safe_area = window.insets().safe_area;
        let bar = StatusBar::new()
            .h(px(STATUS_BAR_HEIGHT) + safe_area.bottom)
            .pl(safe_area.left + px(STATUS_BAR_SIDE_PADDING))
            .pr(safe_area.right + px(STATUS_BAR_SIDE_PADDING))
            .bg(theme.title_bar)
            .border_color(theme.title_bar_border);
        let bar = if IS_TOUCH_FIRST { bar.text_sm() } else { bar.text_xs() };
        let mut bar = bar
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
        let mode = mode_summary(&active.report.active_mode, active.report.active_fps);
        let mut parts = vec![active.device.name.clone(), mode];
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

#[cfg(all(test, not(target_os = "macos")))]
mod window_menu_tests;
