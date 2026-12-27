use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub font_size: i32,
    pub cursor_blink: bool,
    pub audible_bell: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 11,
            cursor_blink: true,
            audible_bell: true,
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
        assert_eq!(Settings::load_from(&test_path("missing")).font_size, 11);
        let path = test_path("invalid");
        fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load_from(&path).font_size, 11);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn font_size_is_clamped_and_round_trips() {
        let path = test_path("roundtrip");
        let settings = Settings {
            font_size: 99,
            cursor_blink: false,
            audible_bell: false,
        };
        Settings::save_to(&path, &settings).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.font_size, 32);
        assert!(!loaded.cursor_blink);
        assert!(!loaded.audible_bell);
        fs::remove_file(path).unwrap();
    }
}
