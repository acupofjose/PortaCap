//! PortaCap: shows a game console on your computer or iPad through a USB HDMI capture device.
//!
//! This file only starts things: logging, settings, key bindings and the
//! window. The real work lives in `player_view.rs`.

// A release build on Windows is a window program, so starting it opens no console window.
// `main` attaches to the starting terminal's console instead, so logs still show there.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod actions;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod build_info;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod capture_control;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod frame_bridge;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod help_menu;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod help_text;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod in_between;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod input_timing;
mod nvidia_setup;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod overlays;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod platform;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod player_state;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod player_view;
mod settings;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod settings_sheet;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod touch_layout;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod update_check;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
mod video_view;

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
fn main() {
    use gpui::{App, AppContext};

    // Before anything is written, or the first log lines would be lost.
    #[cfg(target_os = "windows")]
    capture_windows::attach_parent_console();
    init_logging();
    // The menu bar shows "PortaCap" for unbundled runs because build.rs embeds an Info.plist.
    let settings = settings::Settings::load();
    let fake_scenario = std::env::var("PORTACAP_FAKE")
        .ok()
        .map(|value| fake_capture::Scenario::from_setting(&value));

    application().with_assets(gpui_kit::assets::Assets).run(move |cx: &mut App| {
        gpui_kit::init(cx);
        // Dark chrome around a video picture; the panel floats over the game.
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
        actions::register(cx);
        help_menu::register(cx);
        actions::register_menus(cx);
        let options = window_options(&settings, cx);
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| player_view::PlayerView::new(settings, fake_scenario, window, cx))
        });
        if let Err(error) = opened {
            tracing::error!(%error, "could not open the main window");
            cx.quit();
            return;
        }
        cx.activate(true);
    });
}

/// The GPUI application on the desktop platform gpui-kit picks.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn application() -> gpui::Application {
    gpui_kit::application()
}

/// The GPUI application on UIKit. gpui-kit leaves the platform to mobile apps.
#[cfg(target_os = "ios")]
fn application() -> gpui::Application {
    gpui::Application::with_platform(gpui_ios::current_platform(false))
}

/// A window of the size it had last time, with gpui-kit's title bar.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn window_options(settings: &settings::Settings, cx: &mut gpui::App) -> gpui::WindowOptions {
    use gpui::{Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
    use gpui_kit::component::TitleBar;

    let window_size = settings.window_size.unwrap_or(DEFAULT_WINDOW_SIZE);
    let bounds = Bounds::centered(None, size(px(window_size.width), px(window_size.height)), cx);
    // gpui-kit's title bar draws the title area itself; the system keeps the hidden window
    // title for its window lists (the Window menu and Mission Control, or the taskbar).
    let (min_width, min_height) = settings::MIN_WINDOW_SIZE;
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(min_width), px(min_height))),
        titlebar: Some(TitlebarOptions {
            title: Some("PortaCap".into()),
            ..TitleBar::title_bar_options()
        }),
        ..frame_rate_options(TitleBar::window_options())
    }
}

/// The iPad app fills its scene, so only the frame rates are set.
#[cfg(target_os = "ios")]
fn window_options(_settings: &settings::Settings, _cx: &mut gpui::App) -> gpui::WindowOptions {
    frame_rate_options(gpui::WindowOptions::default())
}

/// Frame rates while the window is not in use and in Low Power Mode.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "ios"))]
fn frame_rate_options(options: gpui::WindowOptions) -> gpui::WindowOptions {
    gpui::WindowOptions {
        // GPUI draws an inactive window at about 30 fps by default. People watch the game
        // while another app has focus (a chat, a guide), so keep full rate. In Low Power
        // Mode allow 60 fps, which is what consoles send, instead of GPUI's 30.
        inactive_frame_interval: None,
        low_power_frame_interval: Some(std::time::Duration::from_micros(16_667)),
        ..options
    }
}

/// Window size on the very first launch; later launches reuse the last size.
#[cfg(any(target_os = "macos", target_os = "windows"))]
const DEFAULT_WINDOW_SIZE: settings::WindowSize =
    settings::WindowSize { width: 1280.0, height: 720.0 };

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "ios")))]
fn main() {
    // The pure crates build and test everywhere; the app itself runs on macOS, Windows and
    // iPadOS.
    init_logging();
    let _ = settings::Settings::default();
    eprintln!("PortaCap runs on macOS, Windows and iPadOS only.");
    std::process::exit(1);
}

/// Logs to standard output. Set `RUST_LOG=debug` for more detail.
#[cfg(not(target_os = "ios"))]
fn init_logging() {
    tracing_subscriber::fmt().with_env_filter(log_filter()).with_target(false).init();
}

/// Logs to standard output and to `Library/Logs/portacap.log` in the app's container,
/// started afresh at each launch. The iPad's only USB-C port holds the capture stick while
/// testing, so no console is attached; the file is fetched afterwards with
/// `xcrun devicectl device copy from` (see `docs/IPAD.md`).
#[cfg(target_os = "ios")]
fn init_logging() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let file_layer = open_log_file().map(|file| {
        tracing_subscriber::fmt::layer()
            .with_writer(std::sync::Mutex::new(file))
            .with_ansi(false)
            .with_target(false)
    });
    tracing_subscriber::registry()
        .with(log_filter())
        .with(tracing_subscriber::fmt::layer().with_target(false))
        .with(file_layer)
        .init();
}

/// The log file in the app's container, emptied. `None` if it cannot be created; the app
/// then logs to standard output only.
#[cfg(target_os = "ios")]
fn open_log_file() -> Option<std::fs::File> {
    let home = std::env::var_os("HOME")?;
    let directory = std::path::PathBuf::from(home).join("Library").join("Logs");
    std::fs::create_dir_all(&directory).ok()?;
    std::fs::File::create(directory.join("portacap.log")).ok()
}

/// `RUST_LOG` if set, otherwise `info`.
fn log_filter() -> tracing_subscriber::EnvFilter {
    tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
}
