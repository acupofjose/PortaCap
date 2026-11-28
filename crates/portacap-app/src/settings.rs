//! User settings, saved as JSON in `%APPDATA%\PortaCap\` on Windows and in
//! `~/Library/Application Support/PortaCap/` on macOS.
//!
//! Every field has a default, so an old or partly broken file still loads.
//! A file that does not parse at all is ignored (and logged), never fatal.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;

use capture_core::{NegotiationPreferences, SavedMode};
use serde::{Deserialize, Serialize};

/// Lowest frame-rate ceiling accepted from the settings file.
const MIN_REFRESH_HZ: f64 = 24.0;
/// Highest frame-rate ceiling accepted from the settings file (fastest panels today).
const MAX_REFRESH_HZ: f64 = 500.0;
/// Smallest window size restored from the settings file, in logical pixels.
pub const MIN_WINDOW_SIZE: (f32, f32) = (480.0, 270.0);
/// Largest window size restored from the settings file (an 8K display, generously).
const MAX_WINDOW_EDGE: f32 = 16_384.0;
/// Gap between the stats overlay and the picture's top-right corner by default.
const OVERLAY_MARGIN: f32 = 8.0;
/// How much of the stats overlay must stay inside the picture when it is dragged, so it
/// can always be grabbed again.
const OVERLAY_GRAB_MARGIN: f32 = 48.0;

/// Everything PortaCap remembers between launches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a flat record of independent saved preferences, one per switch"
)]
#[serde(default)]
pub struct Settings {
    /// Unique id of the device used last time.
    pub last_device_id: Option<String>,
    /// Model id of that device, to find it again if it returns in another USB port.
    pub last_device_model_id: Option<String>,
    /// Mode picked by hand, per device model id.
    pub saved_modes: HashMap<String, SavedModeSetting>,
    /// Audio input picked by hand, per video device name.
    pub audio_pairings: HashMap<String, String>,
    /// Output volume, 0–1.
    pub volume: f32,
    /// Whether audio starts muted.
    pub is_muted: bool,
    /// Extra audio delay in milliseconds (negative = less buffering).
    pub av_offset_ms: i32,
    /// Scaling mode label (see `display_geometry::ScalingMode::label`).
    pub scaling_mode: String,
    /// Aspect override label.
    pub aspect_override: String,
    /// Whether MJPEG modes may be chosen automatically.
    pub allow_compressed_modes: bool,
    /// Highest frame rate worth capturing. 120 suits high-refresh displays.
    pub display_refresh_hz: f64,
    /// Whether in-between pictures are shown for smoother motion, at the cost of delay
    /// (experimental, Windows only, D-020).
    pub frame_generation: bool,
    /// Folder holding NVIDIA's Video Effects libraries, which the user installs. With one,
    /// the in-between pictures are made by the NVIDIA card; without, they are blended.
    pub nvidia_runtime_folder: Option<PathBuf>,
    /// Whether the stats overlay is visible.
    pub show_stats: bool,
    /// Whether the status bar (device, mode, signal, audio) is shown under the picture.
    pub show_status_bar: bool,
    /// Window size when PortaCap last closed (not full screen). `None` before the first run.
    pub window_size: Option<WindowSize>,
    /// Where the stats overlay was dragged to.
    pub stats_overlay: OverlayOffset,
    /// Where this struct is saved. `None` means the standard location; tests
    /// point it at a temporary file so they never touch the real settings.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

/// Size of the window's content in logical pixels.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct WindowSize {
    /// Width in logical pixels.
    pub width: f32,
    /// Height in logical pixels.
    pub height: f32,
}

impl WindowSize {
    /// The size, or `None` if no window could have had it (not a number, too small, too large).
    pub fn sanitized(self) -> Option<Self> {
        let is_usable = |value: f32, minimum: f32| {
            value.is_finite() && (minimum..=MAX_WINDOW_EDGE).contains(&value)
        };
        let is_valid =
            is_usable(self.width, MIN_WINDOW_SIZE.0) && is_usable(self.height, MIN_WINDOW_SIZE.1);
        is_valid.then_some(self)
    }
}

/// Where a floating overlay sits, as the gap between its top-right corner and the top-right
/// corner of the picture area. Measured from the right so the default (top right) stays in
/// the corner when the window is resized.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OverlayOffset {
    /// Gap to the right edge, in logical pixels.
    pub right: f32,
    /// Gap to the top edge, in logical pixels.
    pub top: f32,
}

impl Default for OverlayOffset {
    fn default() -> Self {
        Self { right: OVERLAY_MARGIN, top: OVERLAY_MARGIN }
    }
}

impl OverlayOffset {
    /// The offset moved by a mouse drag of `(delta_x, delta_y)`: right and down are positive.
    #[must_use]
    pub fn dragged(self, delta_x: f32, delta_y: f32) -> Self {
        Self { right: self.right - delta_x, top: self.top + delta_y }
    }

    /// The offset kept inside an area of `area_width` × `area_height`, so at least a grab
    /// handle's worth of the overlay stays visible after the window shrinks. Not-a-number
    /// values from a hand-edited file fall back to the default.
    #[must_use]
    pub fn clamped(self, area_width: f32, area_height: f32) -> Self {
        if !self.right.is_finite() || !self.top.is_finite() {
            return Self::default();
        }
        let max_right = (area_width - OVERLAY_GRAB_MARGIN).max(0.0);
        let max_top = (area_height - OVERLAY_GRAB_MARGIN).max(0.0);
        Self { right: self.right.clamp(0.0, max_right), top: self.top.clamp(0.0, max_top) }
    }
}

/// A hand-picked mode, stored by value (see `capture_core::SavedMode`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SavedModeSetting {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Four-character pixel format.
    pub pixel_format: String,
    /// Frame rate.
    pub fps: f64,
}

impl From<&SavedModeSetting> for SavedMode {
    fn from(setting: &SavedModeSetting) -> Self {
        SavedMode {
            width: setting.width,
            height: setting.height,
            pixel_format: setting.pixel_format.clone(),
            fps: setting.fps,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            last_device_id: None,
            last_device_model_id: None,
            saved_modes: HashMap::new(),
            audio_pairings: HashMap::new(),
            volume: 0.8,
            is_muted: false,
            av_offset_ms: 0,
            scaling_mode: "fit".into(),
            aspect_override: "source".into(),
            allow_compressed_modes: true,
            display_refresh_hz: 120.0,
            frame_generation: false,
            nvidia_runtime_folder: None,
            show_stats: false,
            show_status_bar: true,
            window_size: None,
            stats_overlay: OverlayOffset::default(),
            file: None,
        }
    }
}

impl Settings {
    /// Loads settings, falling back to defaults on any problem.
    pub fn load() -> Self {
        let Some(path) = settings_path() else { return Self::default() };
        let loaded = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                tracing::warn!(%error, path = %path.display(), "ignoring unreadable settings");
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        loaded.sanitized()
    }

    /// Replaces numbers no UI control could have produced with their defaults.
    ///
    /// The file is plain JSON that anyone can edit by hand. A refresh ceiling of 0 or
    /// 1e300, or a volume of 50, must not reach the mode negotiation or the audio gain.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        if !self.volume.is_finite() || !(0.0..=1.0).contains(&self.volume) {
            self.volume = defaults.volume;
        }
        if !self.display_refresh_hz.is_finite()
            || !(MIN_REFRESH_HZ..=MAX_REFRESH_HZ).contains(&self.display_refresh_hz)
        {
            self.display_refresh_hz = defaults.display_refresh_hz;
        }
        self.window_size = self.window_size.and_then(WindowSize::sanitized);
        if !self.stats_overlay.right.is_finite() || !self.stats_overlay.top.is_finite() {
            self.stats_overlay = defaults.stats_overlay;
        }
        self
    }

    /// Saves settings. Failures are logged; losing a preference is not
    /// worth interrupting a game for.
    ///
    /// Writes to a temporary file next to the real one and renames it over, so a crash
    /// or full disk mid-write leaves the old settings intact instead of a cut-off file.
    pub fn save(&self) {
        let Some(path) = self.file.clone().or_else(settings_path) else { return };
        let temporary_path = path.with_extension("json.tmp");
        let result = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
            let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
            std::fs::write(&temporary_path, text)?;
            std::fs::rename(&temporary_path, &path)
        });
        if let Err(error) = result {
            tracing::warn!(%error, path = %path.display(), "could not save settings");
            let _ = std::fs::remove_file(&temporary_path);
        }
    }

    /// Negotiation preferences for the device with `model_id`.
    pub fn negotiation_preferences(&self, model_id: &str) -> NegotiationPreferences {
        NegotiationPreferences {
            preferred_resolution: Some((1920, 1080)),
            // Read from the device when the capture starts, where that is possible.
            input_resolution: None,
            display_refresh_hz: self.display_refresh_hz,
            allow_compressed: self.allow_compressed_modes,
            saved_mode: self.saved_modes.get(model_id).map(SavedMode::from),
        }
    }
}

/// Where PortaCap puts NVIDIA's files when it downloads them (D-020). Not beside the
/// settings: hundreds of megabytes do not belong in the roaming folder, which a network may
/// copy between computers. `None` where the system names no such folder, as on macOS.
pub fn nvidia_download_folder() -> Option<PathBuf> {
    nvidia_download_folder_from(|name| std::env::var_os(name))
}

/// [`nvidia_download_folder`] with the environment passed in as `variable`.
fn nvidia_download_folder_from(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    // An empty value would make a path relative to wherever the app was started from.
    let local_data = variable("LOCALAPPDATA").filter(|value| !value.is_empty())?;
    Some(PathBuf::from(local_data).join("PortaCap").join("nvidia"))
}

/// Where settings live. `PORTACAP_SETTINGS_PATH` overrides it, so tests and
/// experiments never touch the real file.
fn settings_path() -> Option<PathBuf> {
    settings_path_from(|name| std::env::var_os(name))
}

/// [`settings_path`] with the environment passed in as `variable`, so tests can try any
/// environment without changing the real one. `None` if the system gives no place to save.
fn settings_path_from(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = variable("PORTACAP_SETTINGS_PATH") {
        return Some(PathBuf::from(path));
    }
    Some(application_data_directory(variable)?.join("PortaCap").join("settings.json"))
}

/// The user's roaming application data folder. `HOME` is normally unset on Windows.
#[cfg(target_os = "windows")]
fn application_data_directory(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    // An empty value would make a path relative to wherever the app was started from.
    variable("APPDATA").filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// The user's Application Support folder (also used by the portable build on other systems).
#[cfg(not(target_os = "windows"))]
fn application_data_directory(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let home = variable("HOME")?;
    Some(PathBuf::from(home).join("Library").join("Application Support"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_fills_in_defaults() {
        let loaded: Settings = serde_json::from_str(r#"{ "volume": 0.3 }"#).expect("valid json");
        assert!((loaded.volume - 0.3).abs() < f32::EPSILON);
        assert_eq!(loaded.scaling_mode, "fit");
        assert!(!loaded.frame_generation, "off unless chosen");
    }

    #[test]
    fn out_of_range_numbers_fall_back_to_defaults() {
        let loaded: Settings =
            serde_json::from_str(r#"{ "volume": 50.0, "display_refresh_hz": 0.0 }"#)
                .expect("valid json");
        let sanitized = loaded.sanitized();
        let defaults = Settings::default();
        assert!((sanitized.volume - defaults.volume).abs() < f32::EPSILON);
        assert!((sanitized.display_refresh_hz - defaults.display_refresh_hz).abs() < f64::EPSILON);
    }

    #[test]
    fn in_range_numbers_are_kept() {
        let loaded = Settings { volume: 0.25, display_refresh_hz: 60.0, ..Settings::default() };
        let sanitized = loaded.sanitized();
        assert!((sanitized.volume - 0.25).abs() < f32::EPSILON);
        assert!((sanitized.display_refresh_hz - 60.0).abs() < f64::EPSILON);
    }

    #[test]
    fn unusable_window_sizes_are_dropped() {
        let tiny = WindowSize { width: 10.0, height: 10.0 };
        let huge = WindowSize { width: 1e9, height: 720.0 };
        let broken = WindowSize { width: f32::NAN, height: 720.0 };
        let normal = WindowSize { width: 1280.0, height: 720.0 };
        assert_eq!(tiny.sanitized(), None);
        assert_eq!(huge.sanitized(), None);
        assert_eq!(broken.sanitized(), None);
        assert_eq!(normal.sanitized(), Some(normal));
    }

    #[test]
    fn overlay_defaults_to_the_top_right_corner() {
        let offset = OverlayOffset::default();
        assert!(offset.right < 20.0 && offset.top < 20.0, "{offset:?}");
    }

    #[test]
    fn dragging_right_and_down_moves_towards_the_right_edge_and_down() {
        let offset = OverlayOffset { right: 100.0, top: 10.0 }.dragged(30.0, 20.0);
        assert!((offset.right - 70.0).abs() < f32::EPSILON);
        assert!((offset.top - 30.0).abs() < f32::EPSILON);
    }

    #[test]
    fn overlay_stays_grabbable_inside_the_picture() {
        let far = OverlayOffset { right: 5000.0, top: -40.0 }.clamped(800.0, 600.0);
        assert!(far.right <= 800.0 - OVERLAY_GRAB_MARGIN, "{far:?}");
        assert!(far.top >= 0.0, "{far:?}");
        let broken = OverlayOffset { right: f32::NAN, top: 0.0 }.clamped(800.0, 600.0);
        assert_eq!(broken, OverlayOffset::default());
    }

    /// The second save renames over an existing file, which not every system call allows.
    #[test]
    fn save_replaces_the_file_and_leaves_no_temporary() {
        let directory = std::env::temp_dir().join(format!("portacap-test-{}", std::process::id()));
        let path = directory.join("settings.json");
        let mut settings = Settings { file: Some(path.clone()), ..Settings::default() };
        for volume in [0.25, 0.5] {
            settings.volume = volume;
            settings.save();
            let text = std::fs::read_to_string(&path).expect("settings were written");
            let saved: Settings = serde_json::from_str(&text).expect("settings parse");
            assert!((saved.volume - volume).abs() < f32::EPSILON, "{}", saved.volume);
            assert!(!path.with_extension("json.tmp").exists());
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// An environment holding only the given variables.
    fn environment<'a>(
        variables: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<OsString> + 'a {
        |name| {
            variables.iter().find(|(key, _)| *key == name).map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn the_override_variable_wins() {
        let variables =
            [("PORTACAP_SETTINGS_PATH", "elsewhere.json"), ("APPDATA", "data"), ("HOME", "home")];
        let path = settings_path_from(environment(&variables));
        assert_eq!(path, Some(PathBuf::from("elsewhere.json")));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_saves_under_app_data_without_needing_home() {
        let variables = [("APPDATA", r"C:\Users\player\AppData\Roaming")];
        let path = settings_path_from(environment(&variables));
        let expected = r"C:\Users\player\AppData\Roaming\PortaCap\settings.json";
        assert_eq!(path, Some(PathBuf::from(expected)));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_without_app_data_has_no_settings_file() {
        assert_eq!(settings_path_from(environment(&[("HOME", "home")])), None);
        assert_eq!(settings_path_from(environment(&[("APPDATA", "")])), None);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn macos_saves_under_application_support() {
        let path = settings_path_from(environment(&[("HOME", "/Users/player")]));
        let expected = "/Users/player/Library/Application Support/PortaCap/settings.json";
        assert_eq!(path, Some(PathBuf::from(expected)));
        assert_eq!(settings_path_from(environment(&[])), None);
    }

    #[test]
    fn nvidia_files_go_under_local_app_data() {
        let variables = [("LOCALAPPDATA", "local"), ("APPDATA", "roaming")];
        let folder = nvidia_download_folder_from(environment(&variables));
        assert_eq!(folder, Some(PathBuf::from("local").join("PortaCap").join("nvidia")));
        assert_eq!(nvidia_download_folder_from(environment(&[("LOCALAPPDATA", "")])), None);
        assert_eq!(nvidia_download_folder_from(environment(&[])), None);
    }

    #[test]
    fn round_trips_through_json() {
        let mut settings = Settings::default();
        settings.saved_modes.insert(
            "UVC Camera VendorID_21325 ProductID_8496".into(),
            SavedModeSetting { width: 1280, height: 720, pixel_format: "yuvs".into(), fps: 60.0 },
        );
        let text = serde_json::to_string(&settings).expect("serialises");
        let loaded: Settings = serde_json::from_str(&text).expect("parses");
        assert_eq!(loaded, settings);
    }
}
