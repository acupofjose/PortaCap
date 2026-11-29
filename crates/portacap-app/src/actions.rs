//! Keyboard shortcuts. Single keys, because during play the user is holding
//! a controller and reaches for the laptop only now and then.

use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};
use gpui_kit::component::GlobalState;

/// Key context set on the player view; bindings below only fire inside it.
pub const PLAYER_CONTEXT: &str = "PortaCapPlayer";

/// Whether the app draws its own menu bar in the title bar. macOS has the system's menu bar at
/// the top of the screen; Windows shows none, so without this the menus could not be reached.
/// The iPad app has no title bar: its commands are in the settings sheet.
pub const HAS_WINDOW_MENU_BAR: bool = cfg!(target_os = "windows");

actions!(
    portacap,
    [
        Quit,
        ToggleFullScreen,
        ExitFullScreen,
        ToggleStats,
        ToggleInfo,
        ToggleSettings,
        NextScalingMode,
        NextAspect,
        NextDevice,
        NextVideoMode,
        AutomaticVideoMode,
        ToggleMute,
        VolumeUp,
        VolumeDown,
        AudioLater,
        AudioEarlier,
        NextAudioInput,
        ReportIssue,
        ShowLicenses,
        CheckForUpdates,
        ShowAbout,
    ]
);

// The system's usual shortcuts: ⌘ on macOS, Ctrl on Windows. GPUI's "secondary-" modifier
// would say this once, but `KeyBinding::new` panics on it (it only parses in keymap files).
#[cfg(any(target_os = "macos", target_os = "ios"))]
const QUIT_KEYS: &str = "cmd-q";
#[cfg(any(target_os = "macos", target_os = "ios"))]
const SETTINGS_KEYS: &str = "cmd-,";
#[cfg(any(target_os = "macos", target_os = "ios"))]
const FULL_SCREEN_KEYS: &str = "ctrl-cmd-f";
#[cfg(target_os = "windows")]
const QUIT_KEYS: &str = "ctrl-q";
#[cfg(target_os = "windows")]
const SETTINGS_KEYS: &str = "ctrl-,";
#[cfg(target_os = "windows")]
const FULL_SCREEN_KEYS: &str = "f11";

/// Binds every shortcut and the global quit action.
pub fn register(cx: &mut App) {
    let player = Some(PLAYER_CONTEXT);
    cx.bind_keys([
        KeyBinding::new(QUIT_KEYS, Quit, None),
        KeyBinding::new(FULL_SCREEN_KEYS, ToggleFullScreen, player),
        KeyBinding::new("f", ToggleFullScreen, player),
        KeyBinding::new("escape", ExitFullScreen, player),
        KeyBinding::new("tab", ToggleStats, player),
        KeyBinding::new("i", ToggleInfo, player),
        KeyBinding::new(",", ToggleSettings, player),
        KeyBinding::new(SETTINGS_KEYS, ToggleSettings, player),
        KeyBinding::new("s", NextScalingMode, player),
        KeyBinding::new("a", NextAspect, player),
        KeyBinding::new("d", NextDevice, player),
        KeyBinding::new("v", NextVideoMode, player),
        KeyBinding::new("shift-v", AutomaticVideoMode, player),
        KeyBinding::new("m", ToggleMute, player),
        KeyBinding::new("up", VolumeUp, player),
        KeyBinding::new("down", VolumeDown, player),
        KeyBinding::new("]", AudioLater, player),
        KeyBinding::new("[", AudioEarlier, player),
        KeyBinding::new("shift-a", NextAudioInput, player),
    ]);
    // GPUI may log "handling active status change for window ...: window not found" while
    // quitting: AppKit reports the window losing focus after GPUI has let go of it. It is
    // harmless; closing the window first did not stop it (D-016).
    cx.on_action(|_: &Quit, cx: &mut App| cx.quit());
}

/// Installs the menus. macOS shows them in its menu bar (without this the app has none at
/// all); elsewhere the title bar draws them from gpui-kit's copy (see
/// [`HAS_WINDOW_MENU_BAR`]). Call after `gpui_kit::init` and before the window opens. Shortcut
/// hints next to each item come from the key bindings above.
pub fn register_menus(cx: &mut App) {
    cx.set_menus(menus());
    GlobalState::init(cx);
    GlobalState::global_mut(cx).set_app_menus(menus().into_iter().map(Menu::owned).collect());
}

/// Every menu, in menu bar order.
fn menus() -> Vec<Menu> {
    vec![application_menu(), video_menu(), audio_menu(), view_menu(), help_menu()]
}

fn menu(name: &'static str, items: Vec<MenuItem>) -> Menu {
    Menu { name: name.into(), disabled: false, items }
}

/// The first menu. Its title is the app name macOS shows in bold; outside an app bundle macOS
/// uses the executable name for that title instead.
fn application_menu() -> Menu {
    let mut items = vec![MenuItem::action("Settings…", ToggleSettings), MenuItem::separator()];
    // macOS fills the Services submenu itself; other systems have nothing like it.
    if cfg!(target_os = "macos") {
        items.push(MenuItem::os_submenu("Services", SystemMenuType::Services));
        items.push(MenuItem::separator());
    }
    items.push(MenuItem::action("Quit PortaCap", Quit));
    menu("PortaCap", items)
}

fn video_menu() -> Menu {
    menu(
        "Video",
        vec![
            MenuItem::action("Next Capture Device", NextDevice),
            MenuItem::action("Next Video Mode", NextVideoMode),
            MenuItem::action("Automatic Video Mode", AutomaticVideoMode),
            MenuItem::separator(),
            MenuItem::action("Next Scaling Mode", NextScalingMode),
            MenuItem::action("Next Aspect", NextAspect),
        ],
    )
}

fn audio_menu() -> Menu {
    menu(
        "Audio",
        vec![
            MenuItem::action("Mute / Unmute", ToggleMute),
            MenuItem::action("Volume Up", VolumeUp),
            MenuItem::action("Volume Down", VolumeDown),
            MenuItem::separator(),
            MenuItem::action("Audio Later", AudioLater),
            MenuItem::action("Audio Earlier", AudioEarlier),
            MenuItem::action("Next Audio Input", NextAudioInput),
        ],
    )
}

fn view_menu() -> Menu {
    menu(
        "View",
        vec![
            MenuItem::action("Full Screen", ToggleFullScreen),
            MenuItem::action("Stats Overlay", ToggleStats),
            MenuItem::action("Status Bar", ToggleInfo),
        ],
    )
}

fn help_menu() -> Menu {
    menu(
        "Help",
        vec![
            MenuItem::action("Report an Issue…", ReportIssue),
            MenuItem::action("Open Source Licenses", ShowLicenses),
            MenuItem::separator(),
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::action("About PortaCap", ShowAbout),
        ],
    )
}

/// The shortcuts this system's app offers, for the help list. An iPad app always fills its
/// window and may not quit itself (GPUI does nothing for either there), so those two are
/// left out on iPad.
pub fn shortcut_help() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    let left_out: &[&str] =
        if cfg!(target_os = "ios") { &[FULL_SCREEN_HELP, QUIT_HELP] } else { &[] };
    SHORTCUT_HELP.iter().filter(move |(keys, _)| !left_out.contains(keys))
}

/// Every shortcut with its meaning; see [`shortcut_help`].
const SHORTCUT_HELP: &[(&str, &str)] = &[
    (FULL_SCREEN_HELP, "full screen (Esc leaves)"),
    ("Tab", "stats overlay"),
    ("I", "status bar: device, mode, signal, audio"),
    (SETTINGS_HELP, "settings: pick device, mode, audio input"),
    ("S / A", "scaling mode / aspect"),
    ("D", "next capture device"),
    (VIDEO_MODE_HELP, "next video mode / automatic mode"),
    ("M, ↑ ↓", "mute, volume"),
    ("[ ]", "audio earlier / later (A/V sync)"),
    (NEXT_AUDIO_INPUT_HELP, "next audio input"),
    (QUIT_HELP, "quit"),
];

#[cfg(any(target_os = "macos", target_os = "ios"))]
const FULL_SCREEN_HELP: &str = "F / ⌃⌘F";
#[cfg(any(target_os = "macos", target_os = "ios"))]
const SETTINGS_HELP: &str = ",  / ⌘,";
#[cfg(any(target_os = "macos", target_os = "ios"))]
const QUIT_HELP: &str = "⌘Q";
#[cfg(any(target_os = "macos", target_os = "ios"))]
const VIDEO_MODE_HELP: &str = "V / ⇧V";
/// The next-audio-input shortcut as this system writes it, for help text and messages.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub const NEXT_AUDIO_INPUT_HELP: &str = "⇧A";
#[cfg(target_os = "windows")]
const FULL_SCREEN_HELP: &str = "F / F11";
#[cfg(target_os = "windows")]
const SETTINGS_HELP: &str = ",  / Ctrl+,";
#[cfg(target_os = "windows")]
const QUIT_HELP: &str = "Ctrl+Q";
#[cfg(target_os = "windows")]
const VIDEO_MODE_HELP: &str = "V / Shift+V";
/// The next-audio-input shortcut as this system writes it, for help text and messages.
#[cfg(target_os = "windows")]
pub const NEXT_AUDIO_INPUT_HELP: &str = "Shift+A";

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    /// `KeyBinding::new` panics on a key string it cannot parse, which would stop the app at
    /// launch; this catches a bad one on every system the tests run on.
    #[gpui::test]
    fn every_shortcut_parses(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register(cx);
            register_menus(cx);
        });
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn shortcut_help_uses_no_mac_key_symbols() {
        for (keys, meaning) in SHORTCUT_HELP {
            let has_mac_symbol = keys.chars().any(|key| "⌘⇧⌃⌥".contains(key));
            assert!(!has_mac_symbol, "{keys}: {meaning}");
        }
    }

    #[gpui::test]
    fn gpui_kit_gets_a_copy_of_the_menus_for_the_window_menu_bar(cx: &mut TestAppContext) {
        cx.update(|cx| {
            register_menus(cx);
            let menus = GlobalState::global(cx).app_menus();
            let names: Vec<&str> = menus.iter().map(|menu| menu.name.as_ref()).collect();
            assert_eq!(names, ["PortaCap", "Video", "Audio", "View", "Help"]);
            let has_system_menu = menus
                .iter()
                .flat_map(|menu| &menu.items)
                .any(|item| matches!(item, gpui::OwnedMenuItem::SystemMenu(_)));
            assert_eq!(has_system_menu, cfg!(target_os = "macos"));
        });
    }
}
