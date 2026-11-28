//! The question mark beside the codec select. Resting the pointer on it, which a click does
//! too, opens a card that explains each codec the device offers and marks the recommended one.
//! The words come from `capture_core::codec_help`.

use std::time::Duration;

use capture_core::ModeOptions;
use capture_core::codec_help::{CodecNote, codec_notes};
use gpui::{Anchor, AnyElement, App, IntoElement, SharedString, div, prelude::*, px};
use gpui_kit::component::{ActiveTheme, hover_card::HoverCard};

/// Wide enough for a few words a line, narrower than the sheet.
const CARD_WIDTH: f32 = 340.0;
/// Short, so a click seems to open the card; long enough to ignore a pointer passing over.
const OPEN_DELAY: Duration = Duration::from_millis(150);

/// The question mark and the card it opens, for the codecs of `options`.
pub fn codec_help(options: &ModeOptions, cx: &App) -> AnyElement {
    let notes = codec_notes(options);
    HoverCard::new("settings-mode-codec-help")
        // Opens upward: the codec select is the last row, near the bottom of the window.
        .anchor(Anchor::BottomLeft)
        .open_delay(OPEN_DELAY)
        .trigger(question_mark(cx))
        .content(move |_, _, cx| card(&notes, cx))
        .into_any_element()
}

/// A small round "?".
fn question_mark(cx: &App) -> impl IntoElement + use<> {
    let mark = div()
        .size(px(16.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(cx.theme().muted_foreground)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .cursor_pointer()
        .child("?");
    // Tests look the mark up by name to point at it.
    #[cfg(test)]
    let mark = mark.debug_selector(|| "settings-mode-codec-help".to_string());
    mark
}

fn card(notes: &[CodecNote], cx: &App) -> impl IntoElement + use<> {
    let card = div()
        .w(px(CARD_WIDTH))
        .flex()
        .flex_col()
        .gap_2()
        .text_xs()
        .children(notes.iter().map(|note| entry(note, cx)));
    #[cfg(test)]
    let card = card.debug_selector(|| "settings-mode-codec-help-card".to_string());
    card
}

/// One codec: its name, then what it is good for.
fn entry(note: &CodecNote, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_col()
        .child(div().text_sm().child(SharedString::from(title(note))))
        .child(div().text_color(cx.theme().muted_foreground).child(note.detail))
}

/// The codec's name, saying whether to pick it or why the list does not show it.
fn title(note: &CodecNote) -> String {
    let name = &note.name;
    if note.is_recommended {
        format!("{name}: recommended")
    } else if note.is_offered_now {
        name.clone()
    } else {
        format!("{name}: not at this resolution and refresh rate")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_say_which_to_pick_and_which_are_missing() {
        let note = |is_recommended, is_offered_now| CodecNote {
            name: "NV12 (raw)".to_string(),
            detail: "",
            is_recommended,
            is_offered_now,
        };
        assert_eq!(title(&note(true, true)), "NV12 (raw): recommended");
        assert_eq!(title(&note(false, true)), "NV12 (raw)");
        assert_eq!(
            title(&note(false, false)),
            "NV12 (raw): not at this resolution and refresh rate"
        );
    }
}
