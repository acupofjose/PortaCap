//! Text panels drawn over the video: stats, info, help and status.
//!
//! Plain functions that turn lines of text into elements, so the player
//! view decides *what* to say and this file decides *how it looks*.

use gpui::{AnyElement, Div, FontWeight, IntoElement, SharedString, div, prelude::*, rgba};

/// Translucent black behind overlay text.
const PANEL_BACKGROUND: u32 = 0x0000_00c0;

/// Small stats box in the top-left corner.
pub fn stats_panel(lines: Vec<String>) -> AnyElement {
    panel(lines).absolute().top_2().left_2().text_xs().into_any_element()
}

/// Larger info panel down the right side.
pub fn info_panel(sections: Vec<(String, Vec<String>)>) -> AnyElement {
    let mut panel_element = div()
        .absolute()
        .top_2()
        .right_2()
        .bottom_2()
        .w(gpui::px(460.0))
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .overflow_hidden()
        .rounded_md()
        .bg(rgba(PANEL_BACKGROUND))
        .text_xs();
    for (title, lines) in sections {
        panel_element = panel_element.child(section(title, lines));
    }
    panel_element.into_any_element()
}

/// A centred message with a title and steps, for "no picture" and friends.
/// `extra` goes under the steps (for example a button).
pub fn centred_message(title: &str, lines: &[String], extra: Option<AnyElement>) -> AnyElement {
    // `top_0`/`left_0` keep the overlay on the window; without them it is placed below the video.
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .max_w(gpui::px(640.0))
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .rounded_md()
                .bg(rgba(PANEL_BACKGROUND))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(SharedString::from(title.to_string())),
                )
                .children(
                    lines
                        .iter()
                        .map(|line| div().text_sm().child(SharedString::from(line.clone()))),
                )
                .children(extra),
        )
        .into_any_element()
}

/// One-line message at the bottom, for things like "volume 60 %".
pub fn status_toast(text: &str) -> AnyElement {
    div()
        .absolute()
        .bottom_4()
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .px_3()
                .py_1()
                .rounded_md()
                .bg(rgba(PANEL_BACKGROUND))
                .text_sm()
                .child(SharedString::from(text.to_string())),
        )
        .into_any_element()
}

fn panel(lines: Vec<String>) -> Div {
    div()
        .p_2()
        .flex()
        .flex_col()
        .rounded_md()
        .bg(rgba(PANEL_BACKGROUND))
        .children(lines.into_iter().map(|line| div().child(SharedString::from(line))))
}

fn section(title: String, lines: Vec<String>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(div().font_weight(FontWeight::BOLD).child(SharedString::from(title)))
        .children(lines.into_iter().map(|line| div().child(SharedString::from(line))))
}
