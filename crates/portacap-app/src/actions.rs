//! Keyboard shortcuts. Single keys, because during play the user is holding
//! a controller and reaches for the laptop only now and then.

use gpui::{App, KeyBinding, actions};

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
    cx.on_action(|_: &Quit, cx: &mut App| cx.quit());
}

/// Shortcut list for the info panel.
pub const SHORTCUT_HELP: &[(&str, &str)] = &[
    ("F / ⌃⌘F", "full screen (Esc leaves)"),
    ("Tab", "stats overlay"),
    ("I", "this panel"),
    (",  / ⌘,", "settings: pick device, mode, audio input"),
    ("S / A", "scaling mode / aspect"),
    ("D", "next capture device"),
    ("V / ⇧V", "next video mode / automatic mode"),
    ("M, ↑ ↓", "mute, volume"),
    ("[ ]", "audio earlier / later (A/V sync)"),
    ("⇧A", "next audio input"),
    ("⌘Q", "quit"),
];
