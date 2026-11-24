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

/// Binds every shortcut and the global quit action.
pub fn register(cx: &mut App) {
    let player = Some(PLAYER_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, player),
        KeyBinding::new("f", ToggleFullScreen, player),
        KeyBinding::new("escape", ExitFullScreen, player),
        KeyBinding::new("tab", ToggleStats, player),
        KeyBinding::new("i", ToggleInfo, player),
        KeyBinding::new(",", ToggleSettings, player),
        KeyBinding::new("cmd-,", ToggleSettings, player),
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
    cx.on_action(|_: &Quit, cx: &mut App| quit(cx));
}

/// Closes every window, then quits.
///
/// Quitting with the window still open logged "handling active status change for window:
/// window not found": while the app terminates, AppKit tells the window it lost focus, GPUI
/// queues that news for the window, and GPUI has already dropped the window by the time the
/// queue runs. A window closed first has no AppKit delegate left to send it. Closing it also
/// drops the player view, which saves the window size and other settings.
///
/// Deferred because ⌘Q arrives while GPUI is updating the window, and a window cannot be
/// updated (here: closed) again from inside its own update.
fn quit(cx: &mut App) {
    cx.defer(|cx| {
        for window in cx.windows() {
            if let Err(error) = window.update(cx, |_, window, _| window.remove_window()) {
                tracing::warn!(%error, "could not close the window before quitting");
            }
        }
        cx.quit();
    });
}

/// Fills the macOS menu bar. Without this the app has no menus at all, and macOS shows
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
    ("F / ⌃⌘F", "full screen (Esc leaves)"),
    ("Tab", "stats overlay"),
    ("I", "status bar: device, mode, signal, audio"),
    (",  / ⌘,", "settings: pick device, mode, audio input"),
    ("S / A", "scaling mode / aspect"),
    ("D", "next capture device"),
    ("V / ⇧V", "next video mode / automatic mode"),
    ("M, ↑ ↓", "mute, volume"),
    ("[ ]", "audio earlier / later (A/V sync)"),
    ("⇧A", "next audio input"),
    ("⌘Q", "quit"),
];
