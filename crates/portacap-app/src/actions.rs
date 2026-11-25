//! Keyboard shortcuts. Single keys, because during play the user is holding
//! a controller and reaches for the laptop only now and then.

use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};

/// Key context set on the player view; bindings below only fire inside it.
pub const PLAYER_CONTEXT: &str = "PortaCapPlayer";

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
#[cfg(target_os = "macos")]
const QUIT_KEYS: &str = "cmd-q";
#[cfg(target_os = "macos")]
const SETTINGS_KEYS: &str = "cmd-,";
#[cfg(target_os = "macos")]
const FULL_SCREEN_KEYS: &str = "ctrl-cmd-f";
#[cfg(not(target_os = "macos"))]
const QUIT_KEYS: &str = "ctrl-q";
#[cfg(not(target_os = "macos"))]
const SETTINGS_KEYS: &str = "ctrl-,";
#[cfg(not(target_os = "macos"))]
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

/// Fills the macOS menu bar (Windows has none; GPUI keeps the list but shows nothing). Without this the app has no menus at all, and macOS shows
/// nothing at the top of the screen for it. Shortcut hints next to each item come from
/// the key bindings above. The first menu's title is the app name macOS shows in bold;
/// outside an app bundle macOS uses the executable name for that title instead.
pub fn register_menus(cx: &mut App) {
    cx.set_menus(vec![
        Menu {
            name: "PortaCap".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Settings…", ToggleSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Quit PortaCap", Quit),
            ],
        },
        Menu {
            name: "Video".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Next Capture Device", NextDevice),
                MenuItem::action("Next Video Mode", NextVideoMode),
                MenuItem::action("Automatic Video Mode", AutomaticVideoMode),
                MenuItem::separator(),
                MenuItem::action("Next Scaling Mode", NextScalingMode),
                MenuItem::action("Next Aspect", NextAspect),
            ],
        },
        Menu {
            name: "Audio".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Mute / Unmute", ToggleMute),
                MenuItem::action("Volume Up", VolumeUp),
                MenuItem::action("Volume Down", VolumeDown),
                MenuItem::separator(),
                MenuItem::action("Audio Later", AudioLater),
                MenuItem::action("Audio Earlier", AudioEarlier),
                MenuItem::action("Next Audio Input", NextAudioInput),
            ],
        },
        Menu {
            name: "View".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Full Screen", ToggleFullScreen),
                MenuItem::action("Stats Overlay", ToggleStats),
                MenuItem::action("Status Bar", ToggleInfo),
            ],
        },
        Menu {
            name: "Help".into(),
            disabled: false,
            items: vec![
                MenuItem::action("Report an Issue…", ReportIssue),
                MenuItem::action("Open Source Licenses", ShowLicenses),
                MenuItem::separator(),
                MenuItem::action("Check for Updates…", CheckForUpdates),
                MenuItem::action("About PortaCap", ShowAbout),
            ],
        },
    ]);
}

/// Shortcut list for the settings sheet's Info tab.
pub const SHORTCUT_HELP: &[(&str, &str)] = &[
    (FULL_SCREEN_HELP, "full screen (Esc leaves)"),
    ("Tab", "stats overlay"),
    ("I", "status bar: device, mode, signal, audio"),
    (SETTINGS_HELP, "settings: pick device, mode, audio input"),
    ("S / A", "scaling mode / aspect"),
    ("D", "next capture device"),
    ("V / ⇧V", "next video mode / automatic mode"),
    ("M, ↑ ↓", "mute, volume"),
    ("[ ]", "audio earlier / later (A/V sync)"),
    ("⇧A", "next audio input"),
    (QUIT_HELP, "quit"),
];

#[cfg(target_os = "macos")]
const FULL_SCREEN_HELP: &str = "F / ⌃⌘F";
#[cfg(target_os = "macos")]
const SETTINGS_HELP: &str = ",  / ⌘,";
#[cfg(target_os = "macos")]
const QUIT_HELP: &str = "⌘Q";
#[cfg(not(target_os = "macos"))]
const FULL_SCREEN_HELP: &str = "F / F11";
#[cfg(not(target_os = "macos"))]
const SETTINGS_HELP: &str = ",  / Ctrl+,";
#[cfg(not(target_os = "macos"))]
const QUIT_HELP: &str = "Ctrl+Q";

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
}
