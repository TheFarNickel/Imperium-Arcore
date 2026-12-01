use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::SourceFilter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    Sidebar,
    TopTabs,
}

impl LayoutMode {
    pub fn label(self) -> &'static str {
        match self {
            LayoutMode::Sidebar => "Sidebar",
            LayoutMode::TopTabs => "Top Tabs",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            LayoutMode::Sidebar => LayoutMode::TopTabs,
            LayoutMode::TopTabs => LayoutMode::Sidebar,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Dark => "Dark",
            ThemeMode::Light => "Light",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperPreference {
    Auto,
    Paru,
    Yay,
    Makepkg,
}

impl HelperPreference {
    pub fn label(self) -> &'static str {
        match self {
            HelperPreference::Auto => "Auto",
            HelperPreference::Paru => "paru",
            HelperPreference::Yay => "yay",
            HelperPreference::Makepkg => "makepkg",
        }
    }

    pub fn next(self) -> Self {
        match self {
            HelperPreference::Auto => HelperPreference::Paru,
            HelperPreference::Paru => HelperPreference::Yay,
            HelperPreference::Yay => HelperPreference::Makepkg,
            HelperPreference::Makepkg => HelperPreference::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultSource {
    All,
    Official,
    Aur,
    Flatpak,
}

impl DefaultSource {
    pub fn label(self) -> &'static str {
        match self {
            DefaultSource::All => "All",
            DefaultSource::Official => "Official",
            DefaultSource::Aur => "AUR",
            DefaultSource::Flatpak => "Flatpak",
        }
    }

    pub fn next(self) -> Self {
        match self {
            DefaultSource::All => DefaultSource::Official,
            DefaultSource::Official => DefaultSource::Aur,
            DefaultSource::Aur => DefaultSource::Flatpak,
            DefaultSource::Flatpak => DefaultSource::All,
        }
    }

    pub fn to_source_filter(self) -> SourceFilter {
        match self {
            DefaultSource::All => SourceFilter::All,
            DefaultSource::Official => SourceFilter::Official,
            DefaultSource::Aur => SourceFilter::Aur,
            DefaultSource::Flatpak => SourceFilter::Flatpak,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_appimage_dir() -> String {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Applications").to_string_lossy().into_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub layout: LayoutMode,
    pub theme: ThemeMode,
    pub aur_helper: HelperPreference,
    pub default_source: DefaultSource,
    #[serde(default = "default_appimage_dir")]
    pub appimage_dir: String,
    #[serde(default = "default_true")]
    pub tui_icons: bool,
    #[serde(default = "default_true")]
    pub show_promo: bool,
    #[serde(default)]
    pub remember_password: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            layout: LayoutMode::Sidebar,
            theme: ThemeMode::System,
            aur_helper: HelperPreference::Auto,
            default_source: DefaultSource::All,
            appimage_dir: default_appimage_dir(),
            tui_icons: true,
            show_promo: true,
            remember_password: false,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("imperium-arcore/config.json");
            }
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".config/imperium-arcore/config.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(content) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        std::fs::write(path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_roundtrip() {
        let path = std::env::temp_dir().join("imperium-arcore-config-test.json");
        let _ = std::fs::remove_file(&path);
        let custom = AppConfig {
            layout: LayoutMode::TopTabs,
            theme: ThemeMode::Dark,
            aur_helper: HelperPreference::Yay,
            default_source: DefaultSource::Flatpak,
            appimage_dir: "/tmp/apps".into(),
            tui_icons: false,
            show_promo: false,
            remember_password: true,
        };
        custom.save_to(&path).unwrap();
        assert_eq!(AppConfig::load_from(&path), custom);
        let _ = std::fs::remove_file(&path);
    }
}
