//! Opening the settings sheet with a swipe from the left edge (iPad).
//!
//! Two ways in, because iPadOS reports the same movement differently:
//! - A swipe from the screen's leading edge is iPadOS's back gesture. iPadOS starts it only once
//!   the finger moves away from the edge, so the sheet opens as soon as it starts. Waiting for
//!   later steps does not work: in the iPadOS 26.5 simulator, with the app in a window, the
//!   gesture starts and then reports nothing more, and the touches it took over are cancelled.
//! - When the window does not reach the screen's edge (iPadOS 26 windowing), or iPadOS does not
//!   recognise the edge gesture, the finger's pan arrives as GPUI touch scrolling. A pan that
//!   starts close to the window's left edge and moves right opens the sheet as well.
//!
//! On the desktop neither event comes from a finger, so nothing here fires.

use gpui::{
    BackGestureEvent, BackGesturePhase, Context, ScrollDelta, ScrollEvent, ScrollSource,
    TouchPhase, Window,
};

use super::PlayerView;
use crate::touch_layout::{EDGE_SWIPE_OPEN_DISTANCE, EDGE_SWIPE_START_ZONE};

impl PlayerView {
    /// Opens the settings sheet when the screen-edge gesture starts.
    pub(super) fn open_settings_on_edge_swipe(
        &mut self,
        event: &BackGestureEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::debug!(phase = ?event.phase, progress = event.progress, "edge gesture");
        if event.phase == BackGesturePhase::Started {
            self.open_settings_by_swipe("edge_gesture", cx);
        }
    }

    /// Follows a touch pan and opens the settings sheet when it is a swipe from the left edge.
    pub(super) fn follow_edge_pan(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::debug!(
            source = ?event.source,
            phase = ?event.touch_phase,
            x = f32::from(event.position.x),
            "scroll"
        );
        if event.source != ScrollSource::Touch {
            return;
        }
        let ScrollDelta::Pixels(delta) = event.delta else { return };
        let edge = f32::from(window.insets().safe_area.left);
        let start_x = f32::from(event.position.x) - edge;
        if self.edge_pan.step(event.touch_phase, start_x, f32::from(delta.x)) {
            self.open_settings_by_swipe("edge_pan", cx);
        }
    }

    fn open_settings_by_swipe(&mut self, gesture: &'static str, cx: &mut Context<Self>) {
        if self.is_settings_open {
            return;
        }
        tracing::info!(target: "hwtest", event = "settings", opened_by = gesture);
        self.set_settings_open(true);
        cx.notify();
    }
}

/// A touch pan that may be a swipe from the left edge.
#[derive(Debug, Default)]
pub(super) struct EdgePan {
    /// How far right the current pan has moved, while it is one that started at the edge.
    travel: Option<f32>,
}

impl EdgePan {
    /// Takes one step of a touch pan: its phase, where it started (from the window's usable
    /// left edge) and how far it moved sideways. Returns `true` once, when the pan becomes a
    /// swipe that should open the sheet.
    fn step(&mut self, phase: TouchPhase, start_x: f32, delta_x: f32) -> bool {
        match phase {
            TouchPhase::Started => {
                self.travel = (start_x <= EDGE_SWIPE_START_ZONE).then_some(0.0);
            }
            TouchPhase::Moved => {}
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.travel = None;
                return false;
            }
        }
        let Some(travel) = self.travel.as_mut() else { return false };
        *travel += delta_x;
        if *travel < EDGE_SWIPE_OPEN_DISTANCE {
            return false;
        }
        self.travel = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pan_from_the_edge_opens_the_sheet_once_it_has_moved_far_enough() {
        let mut pan = EdgePan::default();
        assert!(!pan.step(TouchPhase::Started, 10.0, 20.0));
        assert!(!pan.step(TouchPhase::Moved, 10.0, 30.0));
        assert!(pan.step(TouchPhase::Moved, 10.0, 20.0));
        // Only once per swipe.
        assert!(!pan.step(TouchPhase::Moved, 10.0, 200.0));
    }

    #[test]
    fn a_pan_away_from_the_edge_does_not_open_the_sheet() {
        let mut pan = EdgePan::default();
        assert!(!pan.step(TouchPhase::Started, EDGE_SWIPE_START_ZONE + 1.0, 20.0));
        assert!(!pan.step(TouchPhase::Moved, EDGE_SWIPE_START_ZONE + 1.0, 300.0));
    }

    #[test]
    fn a_pan_to_the_left_does_not_open_the_sheet() {
        let mut pan = EdgePan::default();
        assert!(!pan.step(TouchPhase::Started, 5.0, -20.0));
        assert!(!pan.step(TouchPhase::Moved, 5.0, -100.0));
    }

    #[test]
    fn a_new_pan_starts_counting_again() {
        let mut pan = EdgePan::default();
        assert!(!pan.step(TouchPhase::Started, 5.0, 50.0));
        assert!(!pan.step(TouchPhase::Ended, 5.0, 0.0));
        assert!(!pan.step(TouchPhase::Started, 5.0, 20.0));
        assert!(!pan.step(TouchPhase::Moved, 5.0, 30.0));
    }
}
