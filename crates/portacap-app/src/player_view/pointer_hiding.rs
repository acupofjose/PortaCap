//! Hiding the mouse pointer over a full-screen picture.
//!
//! The system shows the pointer again by itself when the mouse moves. It also shows it when the
//! user switches to another app, without the app hearing of any mouse movement. So the rule only
//! applies while the window is the one in use, and leaving or coming back to the window forgets
//! any earlier request. macOS is asked once each time the pointer should disappear; Windows is
//! asked on every draw while it should stay hidden (`platform::MUST_REPEAT_POINTER_HIDING`).

use std::time::{Duration, Instant};

use gpui::{Context, Window};

use super::{CURSOR_HIDE_DELAY, PlayerView};
use crate::platform;

impl PlayerView {
    /// Hides the pointer once it has rested over a full-screen picture. Called on every draw.
    pub(super) fn update_pointer_hiding(&mut self, window: &Window, is_dialog_open: bool) {
        let resting_time = self.last_mouse_move.elapsed().min(self.window_activated_at.elapsed());
        let is_hidden = should_hide_pointer(
            window.is_fullscreen() && window.is_window_active(),
            self.is_settings_open || is_dialog_open,
            resting_time,
        );
        let has_changed = self.log_pointer_change(is_hidden);
        if should_request_hiding(is_hidden, has_changed, platform::MUST_REPEAT_POINTER_HIDING) {
            platform::hide_pointer_until_mouse_moves();
        }
    }

    /// Forgets the last request to hide the pointer, and on the way back starts the delay over,
    /// so the next request comes after the system has finished switching apps.
    pub(super) fn window_activation_changed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.log_pointer_change(false);
        if window.is_window_active() {
            self.window_activated_at = Instant::now();
        }
        cx.notify();
    }
}

/// Whether the pointer should be out of sight: the picture fills the screen of the window in
/// use, no settings or dialog are open, and the pointer has rested for the hide delay.
fn should_hide_pointer(
    is_active_full_screen: bool,
    is_ui_open: bool,
    resting_time: Duration,
) -> bool {
    is_active_full_screen && !is_ui_open && resting_time > CURSOR_HIDE_DELAY
}

/// Whether to ask the system on this draw: when the pointer has just become due to hide, and
/// on a system that may have shown it again since, on every draw for as long as it is due.
fn should_request_hiding(is_hidden: bool, has_changed: bool, must_repeat: bool) -> bool {
    is_hidden && (has_changed || must_repeat)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui::TestAppContext;

    use super::{should_hide_pointer, should_request_hiding};
    use crate::player_view::panel_actions::tests::{TestPlayer, draw_now, open_view, update};

    /// Makes the mouse look still for a minute, then draws, and says whether the view has
    /// asked for the pointer to be hidden.
    fn is_hidden_after_resting(player: &TestPlayer, cx: &mut TestAppContext) -> bool {
        update(player, cx, |view, _, _| {
            let long_ago = Instant::now()
                .checked_sub(Duration::from_secs(60))
                .expect("the machine has been up for a minute");
            view.last_mouse_move = long_ago;
            view.window_activated_at = long_ago;
        });
        draw_now(player, cx);
        update(player, cx, |view, _, _| view.was_pointer_hidden)
    }

    #[test]
    fn hides_only_a_rested_pointer_in_active_full_screen_without_settings() {
        let rested = Duration::from_secs(3);
        assert!(should_hide_pointer(true, false, rested));
        assert!(!should_hide_pointer(false, false, rested));
        assert!(!should_hide_pointer(true, true, rested));
        assert!(!should_hide_pointer(true, false, Duration::from_secs(1)));
    }

    #[test]
    fn repeats_the_request_only_where_the_system_may_undo_it() {
        assert!(should_request_hiding(true, true, false));
        assert!(!should_request_hiding(true, false, false));
        assert!(should_request_hiding(true, false, true));
        assert!(!should_request_hiding(false, true, true));
    }

    #[gpui::test]
    fn hides_again_after_the_window_is_left_and_come_back_to(cx: &mut TestAppContext) {
        let (player, _) = open_view(cx, "pointer-focus");
        update(&player, cx, |_, window, _| {
            window.activate_window();
            window.toggle_fullscreen();
        });
        cx.run_until_parked();
        assert!(is_hidden_after_resting(&player, cx), "hides in full screen");

        draw_now(&player, cx).deactivate_window();
        // The system shows the pointer again here, so the view must not count it as hidden.
        assert!(!is_hidden_after_resting(&player, cx), "leaves it alone in the background");

        update(&player, cx, |_, window, _| window.activate_window());
        cx.run_until_parked();
        let is_hidden_at_once = update(&player, cx, |view, _, _| view.was_pointer_hidden);
        assert!(!is_hidden_at_once, "waits for the delay again on return");
        assert!(is_hidden_after_resting(&player, cx), "asks again on return");
    }
}
