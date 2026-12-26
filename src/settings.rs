use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tracing::warn;

pub const VALID_INTERVALS: &[u32] = &[30, 60, 120, 300, 0];
pub const DEFAULT_INTERVAL_SECONDS: u32 = 60;
pub const MIN_SAFE_INTERVAL_SECONDS: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub interval_seconds: u32,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub language: String,
    pub appearance: ThemePreference,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interval_seconds: DEFAULT_INTERVAL_SECONDS,
            start_minimized: false,
            close_to_tray: true,
            language: String::new(),
            appearance: ThemePreference::System,
        }
    }
}

/// Ensures auto-refresh intervals stay safe for wireless 2.4 GHz peripherals.
/// Non-zero intervals below 30 s are clamped up to 30 s; unrecognized intervals revert to 60 s.
pub fn sanitize_interval(seconds: u32) -> u32 {
    if VALID_INTERVALS.contains(&seconds) {
        return seconds;
    }
    if seconds > 0 && seconds < MIN_SAFE_INTERVAL_SECONDS {
        return MIN_SAFE_INTERVAL_SECONDS;
    }
    DEFAULT_INTERVAL_SECONDS
}

impl Settings {
    pub fn app_data_dir() -> PathBuf {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("BatteryTool");
        }
        std::env::temp_dir().join("BatteryTool")
    }

    pub fn file_path() -> PathBuf {
        Self::app_data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::file_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let raw = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                warn!(path = %path.display(), error = %err, "failed to read settings; using defaults");
                return Self::default();
            }
        };

        let mut settings: Settings = match serde_json::from_str(&raw) {
            Ok(parsed) => parsed,
            Err(err) => {
                warn!(path = %path.display(), error = %err, "invalid settings JSON; using defaults");
                return Self::default();
            }
        };

        let sanitized = sanitize_interval(settings.interval_seconds);
        if sanitized != settings.interval_seconds {
            warn!(
                configured = settings.interval_seconds,
                applied = sanitized,
                "clamped unsafe or unrecognized auto-refresh interval"
            );
            settings.interval_seconds = sanitized;
        }
        settings
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&Self::file_path())
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut to_write = self.clone();
        to_write.interval_seconds = sanitize_interval(to_write.interval_seconds);
        let serialized = serde_json::to_string_pretty(&to_write)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;

        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serialized)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Resolves persisted language tag (`"zh-CN"` / `"en-US"`) or detects from OS locale.
    pub fn resolved_language(&self) -> &'static str {
        if is_zh_tag(&self.language) {
            return "zh-CN";
        }
        if is_en_tag(&self.language) {
            return "en-US";
        }
        if let Some(locale) = sys_locale::get_locale()
            && is_zh_tag(&locale)
        {
            return "zh-CN";
        }
        "en-US"
    }
}

fn is_zh_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    lower == "zh" || lower.starts_with("zh-") || lower.starts_with("zh_")
}

fn is_en_tag(tag: &str) -> bool {
    let lower = tag.trim().to_ascii_lowercase();
    lower == "en" || lower.starts_with("en-") || lower.starts_with("en_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_are_safe() {
        let s = Settings::default();
        assert_eq!(s.interval_seconds, 60);
        assert!(!s.start_minimized);
        assert!(s.close_to_tray);
        assert_eq!(s.appearance, ThemePreference::System);
        assert!(s.language.is_empty());
    }

    #[test]
    fn unsafe_sub_30s_intervals_clamp_to_30s() {
        for unsafe_val in [1, 5, 10, 20, 29] {
            assert_eq!(sanitize_interval(unsafe_val), 30);
        }
        assert_eq!(sanitize_interval(0), 0);
        assert_eq!(sanitize_interval(30), 30);
        assert_eq!(sanitize_interval(60), 60);
        assert_eq!(sanitize_interval(120), 120);
        assert_eq!(sanitize_interval(300), 300);
        assert_eq!(sanitize_interval(45), DEFAULT_INTERVAL_SECONDS);
    }

    #[test]
    fn corrupt_json_falls_back_to_defaults() {
        let dir = std::env::temp_dir().join("batterytool-test-corrupt-settings");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        fs::write(&path, "{ not valid json !!!").unwrap();

        let loaded = Settings::load_from(&path);
        assert_eq!(loaded, Settings::default());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_keys_ignored_and_atomic_save_roundtrip() {
        let dir = std::env::temp_dir().join("batterytool-test-roundtrip-settings");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");

        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{"interval_seconds": 5, "start_minimized": true, "close_to_tray": false, "language": "zh-CN", "appearance": "dark", "legacy_unknown": 123}"#,
        )
        .unwrap();

        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.interval_seconds, 30);
        assert!(loaded.start_minimized);
        assert!(!loaded.close_to_tray);
        assert_eq!(loaded.language, "zh-CN");
        assert_eq!(loaded.appearance, ThemePreference::Dark);

        loaded.save_to(&path).unwrap();
        let reloaded = Settings::load_from(&path);
        assert_eq!(reloaded, loaded);
        assert!(!path.with_extension("json.tmp").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
