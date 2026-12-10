//! The app's own preferences: which project folders appear in the sidebar,
//! and light, dark or automatic appearance.
//!
//! This holds no skill state. What is installed always comes from the CLI.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::cli::home_dir;

#[derive(Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub projects: Vec<PathBuf>,
    #[serde(default)]
    pub appearance: Appearance,
}

/// Light, dark, or following the system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::Light, Appearance::Dark, Appearance::Auto];

    /// Apply to the theme. `Auto` reads the window's (or system's) appearance.
    pub fn apply(self, window: Option<&mut gpui_kit::Window>, cx: &mut gpui_kit::App) {
        use gpui_kit::component::{Theme, ThemeMode};
        match self {
            Appearance::Auto => Theme::sync_system_appearance(window, cx),
            Appearance::Light => Theme::change(ThemeMode::Light, window, cx),
            Appearance::Dark => Theme::change(ThemeMode::Dark, window, cx),
        }
    }
}

fn config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("SKILLS_DESK_CONFIG") {
        return PathBuf::from(path);
    }
    let base = if cfg!(target_os = "macos") {
        home_dir().join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(home_dir)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config"))
    };
    base.join("Skills Desk").join("config.json")
}

impl Config {
    pub fn load() -> Self {
        std::fs::read_to_string(config_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }
}
