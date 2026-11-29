//! The stats overlay: a small box of numbers that the user can drag anywhere over the
//! picture. It starts in the top-right corner; where it was dropped is saved with the
//! settings, so it comes back there on the next launch.
//!
//! The drag is tracked by hand (mouse down on the box, moves and release on the whole
//! window) instead of GPUI's drag and drop, which is for carrying a payload to a drop target
//! and draws a separate preview.

use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point,
    Window, prelude::*, px,
};

use super::PlayerView;
use crate::overlays;
use crate::player_state::Command;
use crate::settings::OverlayOffset;

/// A drag of the stats overlay in progress.
#[derive(Debug, Clone, Copy)]
pub(super) struct OverlayDrag {
    /// Mouse position when the button went down.
    start_mouse: Point<Pixels>,
    /// Overlay position at that moment.
    start_offset: OverlayOffset,
}

impl PlayerView {
    /// The stats box at its saved place, or `None` while stats are hidden.
    pub(super) fn stats_overlay(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.state.settings().show_stats {
            return None;
        }
        let offset = self.stats_offset_in(window);
        let cursor = if self.overlay_drag.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        };
        let panel = overlays::stats_panel(self.stats_lines(cx));
        #[cfg(test)]
        let panel = panel.debug_selector(|| "stats-overlay".to_string());
        let panel = panel
            .id("stats-overlay")
            .absolute()
            .top(px(offset.top))
            .right(px(offset.right))
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start_overlay_drag));
        Some(panel.into_any_element())
    }

    /// Follows the mouse while the stats box is being dragged. Called for every mouse move
    /// over the window, so the drag keeps going when the pointer outruns the box.
    pub(super) fn continue_overlay_drag(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.overlay_drag else { return };
        // The button was let go outside the window, where no mouse-up reached us.
        if event.pressed_button != Some(MouseButton::Left) {
            self.finish_overlay_drag(cx);
            return;
        }
        let delta = event.position - drag.start_mouse;
        let (area_width, area_height) = self.picture_area_size(window);
        let offset = drag
            .start_offset
            .dragged(f32::from(delta.x), f32::from(delta.y))
            .clamped(area_width, area_height);
        self.send(Command::MoveStatsOverlay(offset), cx);
    }

    /// Ends a drag and saves where the box was dropped.
    pub(super) fn finish_overlay_drag(&mut self, cx: &mut Context<Self>) {
        if self.overlay_drag.take().is_some() {
            self.send(Command::FinishStatsOverlayMove, cx);
        }
    }

    fn start_overlay_drag(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.overlay_drag = Some(OverlayDrag {
            start_mouse: event.position,
            start_offset: self.stats_offset_in(window),
        });
        cx.stop_propagation();
        cx.notify();
    }

    /// The saved position, kept inside the picture area as it is now.
    fn stats_offset_in(&self, window: &Window) -> OverlayOffset {
        let (area_width, area_height) = self.picture_area_size(window);
        self.state.settings().stats_overlay.clamped(area_width, area_height)
    }

    /// Width and height of the picture area: the window minus the title and status bars.
    fn picture_area_size(&self, window: &Window) -> (f32, f32) {
        let viewport = window.viewport_size();
        let height = f32::from(viewport.height) - self.reserved_height(window);
        (f32::from(viewport.width), height.max(0.0))
    }
}
