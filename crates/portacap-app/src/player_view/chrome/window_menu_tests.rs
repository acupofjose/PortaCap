//! Tests of the menus drawn in the title bar, and of the settings sheet entries that stand in
//! for them in full screen. macOS draws its menu bar itself, so these do not run there.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, size};

use super::super::panel_actions::tests::{TestPlayer, draw_now, open_view, update};
use super::*;
use crate::settings::MIN_WINDOW_SIZE;
use crate::settings_sheet::SettingsTab;
use crate::{actions, help_menu};

/// View menu (three to the right of the first), Status Bar (its third item).
const CHOOSE_STATUS_BAR: &str = "right right right down down down enter";

/// A player view set up as `main` does it: shortcuts, Help handlers and menus installed.
fn open_with_menus(cx: &mut TestAppContext, name: &str) -> (TestPlayer, PathBuf) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        actions::register(cx);
        help_menu::register(cx);
        actions::register_menus(cx);
    });
    open_view(cx, name)
}

/// Draws, lets slides and fades finish, and draws again.
fn settle(player: &TestPlayer, cx: &mut TestAppContext) -> VisualTestContext {
    draw_now(player, cx).run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    draw_now(player, cx)
}

/// Clicks at `position`. The pointer drifts one pixel while pressed, as a hand does; the test
/// platform panics if that starts a window move.
fn click_at(visual: &mut VisualTestContext, position: Point<Pixels>) {
    let drifted = point(position.x + px(1.0), position.y);
    visual.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(drifted, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_up(drifted, MouseButton::Left, Modifiers::default());
    visual.run_until_parked();
}

/// Opens the first menu in the title bar with the mouse.
fn open_first_menu(player: &TestPlayer, cx: &mut TestAppContext) {
    let mut visual = settle(player, cx);
    let menus = visual.debug_bounds("window-menu").expect("menu bar drawn");
    click_at(&mut visual, point(menus.left() + px(20.0), menus.center().y));
}

/// Presses `keys` one at a time, drawing in between as the screen would.
fn press(player: &TestPlayer, cx: &mut TestAppContext, keys: &str) {
    for key in keys.split(' ') {
        let mut visual = settle(player, cx);
        visual.simulate_keystrokes(key);
        visual.run_until_parked();
    }
    settle(player, cx);
}

fn is_player_focused(player: &TestPlayer, cx: &mut TestAppContext) -> bool {
    update(player, cx, |view, window, _| view.focus_handle.is_focused(window))
}

fn is_status_bar_shown(player: &TestPlayer, cx: &mut TestAppContext) -> bool {
    update(player, cx, |view, _, _| view.state.settings().show_status_bar)
}

fn is_full_screen(player: &TestPlayer, cx: &mut TestAppContext) -> bool {
    update(player, cx, |_, window, _| window.is_fullscreen())
}

fn is_dialog_open(player: &TestPlayer, cx: &mut TestAppContext) -> bool {
    // Not through `update`: that borrows the root view, which holds the dialogs.
    VisualTestContext::from_window(player.window.into(), cx).update(WindowExt::has_active_dialog)
}

fn close_dialog(player: &TestPlayer, cx: &mut TestAppContext) {
    VisualTestContext::from_window(player.window.into(), cx).update(WindowExt::close_dialog);
}

#[gpui::test]
fn a_menu_choice_reaches_the_player_and_returns_the_focus(cx: &mut TestAppContext) {
    let (player, path) = open_with_menus(cx, "menu-view");
    open_first_menu(&player, cx);
    assert!(!is_player_focused(&player, cx), "the open menu has the focus");
    press(&player, cx, CHOOSE_STATUS_BAR);
    assert!(!is_status_bar_shown(&player, cx));
    assert!(is_player_focused(&player, cx));
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn a_menu_choice_reaches_the_player_when_nothing_had_the_focus(cx: &mut TestAppContext) {
    let (player, path) = open_with_menus(cx, "menu-blurred");
    update(&player, cx, |_, window, cx| window.blur(cx));
    open_first_menu(&player, cx);
    press(&player, cx, CHOOSE_STATUS_BAR);
    assert!(!is_status_bar_shown(&player, cx));
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn the_help_menu_opens_about_and_closing_it_returns_the_focus(cx: &mut TestAppContext) {
    let (player, path) = open_with_menus(cx, "menu-help");
    open_first_menu(&player, cx);
    // Left of the first menu wraps to Help; up from nothing selects its last item, About.
    press(&player, cx, "left up enter");
    assert!(is_dialog_open(&player, cx));
    close_dialog(&player, cx);
    settle(&player, cx);
    assert!(is_player_focused(&player, cx));
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn entering_full_screen_closes_an_open_menu_and_keeps_shortcuts(cx: &mut TestAppContext) {
    let (player, path) = open_with_menus(cx, "menu-full-screen");
    open_first_menu(&player, cx);
    press(&player, cx, "f");
    assert!(is_full_screen(&player, cx));
    assert!(settle(&player, cx).debug_bounds("window-menu").is_none(), "no title bar");
    assert!(is_player_focused(&player, cx));
    press(&player, cx, "i");
    assert!(!is_status_bar_shown(&player, cx));
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn menus_and_buttons_fit_the_smallest_window(cx: &mut TestAppContext) {
    let (player, path) = open_with_menus(cx, "menu-narrow");
    let (width, height) = MIN_WINDOW_SIZE;
    VisualTestContext::from_window(player.window.into(), cx)
        .simulate_resize(size(px(width), px(height)));
    let mut visual = settle(&player, cx);
    let menus = visual.debug_bounds("window-menu").expect("menu bar drawn");
    let buttons = visual.debug_bounds("title-bar-buttons").expect("buttons drawn");
    // Windows draws minimize, maximize and close in squares as wide as the bar is high.
    let window_controls_left = px(width) - TITLE_BAR_HEIGHT * 3.0;
    assert!(menus.size.width > px(200.0), "all five menus show: {menus:?}");
    assert!(buttons.right() <= window_controls_left, "{buttons:?}");
    // Room is left to drag the window by.
    assert!(buttons.left() - menus.right() > px(8.0), "{menus:?} {buttons:?}");
    let _ = std::fs::remove_file(path);
}

#[gpui::test]
fn the_sheet_reaches_window_and_help_actions_in_full_screen(cx: &mut TestAppContext) {
    let (player, path) = open_with_menus(cx, "sheet-full-screen");
    let window_size = size(px(1280.0), px(720.0));
    VisualTestContext::from_window(player.window.into(), cx).simulate_resize(window_size);
    let content = update(&player, cx, |view, window, cx| {
        window.toggle_fullscreen();
        view.set_settings_open(true);
        view.settings_sheet_content(cx)
    });
    cx.update(|cx| content.update(cx, |sheet, cx| sheet.show_tab(SettingsTab::Info, cx)));
    let mut visual = settle(&player, cx);
    for name in [
        "settings-full-screen",
        "settings-quit",
        "settings-report-issue",
        "settings-licenses",
        "settings-updates",
        "settings-about",
    ] {
        let button = visual.debug_bounds(name).expect(name);
        assert!(button.bottom() <= window_size.height, "{name} needs scrolling: {button:?}");
    }
    let about = visual.debug_bounds("settings-about").expect("about button");
    click_at(&mut visual, about.center());
    assert!(is_dialog_open(&player, cx));
    close_dialog(&player, cx);

    let mut visual = settle(&player, cx);
    let leave = visual.debug_bounds("settings-full-screen").expect("full screen button");
    click_at(&mut visual, leave.center());
    assert!(!is_full_screen(&player, cx));
    let _ = std::fs::remove_file(path);
}
