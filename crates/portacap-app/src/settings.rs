//! User settings, saved as JSON in `~/Library/Application Support/PortaCap/`.
//!
//! Every field has a default, so an old or partly broken file still loads.
//! A file that does not parse at all is ignored (and logged), never fatal.

use std::collections::HashMap;
use std::path::PathBuf;

use capture_core::{NegotiationPreferences, SavedMode};
use serde::{Deserialize, Serialize};

/// Lowest frame-rate ceiling accepted from the settings file.
const MIN_REFRESH_HZ: f64 = 24.0;
/// Highest frame-rate ceiling accepted from the settings file (fastest panels today).
const MAX_REFRESH_HZ: f64 = 500.0;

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
    /// Highest frame rate worth capturing. 120 suits ProMotion MacBook Pros.
    pub display_refresh_hz: f64,
    /// Whether the stats overlay is visible.
    pub show_stats: bool,
    /// Whether the status bar (device, mode, signal, audio) is shown under the picture.
    pub show_status_bar: bool,
    /// Where this struct is saved. `None` means the standard location; tests
    /// point it at a temporary file so they never touch the real settings.
    #[serde(skip)]
    pub file: Option<PathBuf>,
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
            show_stats: false,
            show_status_bar: true,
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
            display_refresh_hz: self.display_refresh_hz,
            allow_compressed: self.allow_compressed_modes,
            saved_mode: self.saved_modes.get(model_id).map(SavedMode::from),
        }
    }
}

/// Where settings live. `PORTACAP_SETTINGS_PATH` overrides it, so tests and
/// experiments never touch the real file.
fn settings_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PORTACAP_SETTINGS_PATH") {
        return Some(PathBuf::from(path));
    }
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("PortaCap")
            .join("settings.json"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_fills_in_defaults() {
        let loaded: Settings = serde_json::from_str(r#"{ "volume": 0.3 }"#).expect("valid json");
        assert!((loaded.volume - 0.3).abs() < f32::EPSILON);
        assert_eq!(loaded.scaling_mode, "fit");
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
    fn save_replaces_the_file_and_leaves_no_temporary() {
        let directory = std::env::temp_dir().join(format!("portacap-test-{}", std::process::id()));
        let path = directory.join("settings.json");
        let settings = Settings { file: Some(path.clone()), ..Settings::default() };
        settings.save();
        assert!(path.exists());
        assert!(!path.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&directory);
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
