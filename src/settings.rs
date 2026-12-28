use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::themes;

fn default_theme() -> String {
    themes::SYSTEM_THEME_NAME.to_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font_size: i32,
    pub cursor_blink: bool,
    pub audible_bell: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 11,
            cursor_blink: true,
            audible_bell: true,
            theme: default_theme(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(mut settings) = serde_json::from_str::<Self>(&text) else {
            return Self::default();
        };
        settings.font_size = settings.font_size.clamp(8, 32);
        settings.theme = themes::normalize_name(&settings.theme);
        settings
    }

    pub fn save(&self) -> std::io::Result<()> {
        Self::save_to(&Self::path(), self)
    }

    pub fn save_to(path: &Path, settings: &Self) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
        fs::write(path, text)
    }

    fn path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("sirius-os").join("capella.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "capella-settings-{name}-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn missing_or_invalid_files_use_defaults() {
        let missing = Settings::load_from(&test_path("missing"));
        assert_eq!(missing.font_size, 11);
        assert_eq!(missing.theme, themes::SYSTEM_THEME_NAME);
        let path = test_path("invalid");
        fs::write(&path, "not json").unwrap();
        let invalid = Settings::load_from(&path);
        assert_eq!(invalid.font_size, 11);
        assert_eq!(invalid.theme, themes::SYSTEM_THEME_NAME);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn font_size_is_clamped_and_round_trips() {
        let path = test_path("roundtrip");
        let settings = Settings {
            font_size: 99,
            cursor_blink: false,
            audible_bell: false,
            theme: "Cobalt 2".to_owned(),
        };
        Settings::save_to(&path, &settings).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.font_size, 32);
        assert!(!loaded.cursor_blink);
        assert!(!loaded.audible_bell);
        assert_eq!(loaded.theme, "Cobalt 2");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn old_config_without_theme_uses_system() {
        let path = test_path("old-config");
        fs::write(
            &path,
            r#"{"font_size": 14, "cursor_blink": false, "audible_bell": false}"#,
        )
        .unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.font_size, 14);
        assert_eq!(loaded.theme, themes::SYSTEM_THEME_NAME);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn unknown_theme_falls_back_to_system() {
        let path = test_path("unknown-theme");
        fs::write(&path, r#"{"theme": "Definitely Not A Theme"}"#).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.theme, themes::SYSTEM_THEME_NAME);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn theme_round_trips_and_is_written_to_json() {
        let path = test_path("theme-roundtrip");
        let settings = Settings {
            theme: "Catppuccin Mocha".to_owned(),
            ..Settings::default()
        };
        Settings::save_to(&path, &settings).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"theme\": \"Catppuccin Mocha\""));
        assert_eq!(Settings::load_from(&path).theme, "Catppuccin Mocha");
        fs::remove_file(path).unwrap();
    }
}
