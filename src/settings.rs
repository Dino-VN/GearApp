//! Persistent user preferences for GearApp (startup, background mode, alerts, updates).

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Active UI language code (e.g. `"vi"`, `"en"`, or any custom `<code>.json` in `locales/`).
    pub language: String,
    /// Launch GearApp automatically when the user logs in / boots the OS.
    pub launch_at_login: bool,
    /// Keep GearApp running in the Menu Bar / System Tray when the window is closed.
    pub run_in_background: bool,
    /// When launched at boot (`--background`), start hidden in the tray without opening a window.
    pub start_minimized: bool,
    /// Automatically check GitHub Releases on startup and periodically in the background.
    pub auto_check_updates: bool,
    /// Periodic update check interval in hours (1, 6, or 24).
    pub update_check_interval_hours: u32,
    /// Automatically download, install, and restart when a newer release is found.
    pub auto_install_updates: bool,
    /// Send native notifications at 20%, 15%, 10%, 1% battery.
    pub low_battery_alert: bool,
    /// Send native notifications on charging / fully charged / unplugged transitions.
    pub charging_alert: bool,
    /// Send native notifications when DPI changes via app or mouse button.
    pub dpi_change_alert: bool,
    /// Show interactive rotatable 3D mouse models when available (falls back to 2D renders when off).
    pub show_3d_models: bool,
    /// Active UI theme (`false` = light mist studio, `true` = dark pine slate).
    #[serde(default)]
    pub dark_mode: bool,
    /// Low-battery notification threshold percent (20, 15, 10, 5, or 1).
    #[serde(default = "default_low_battery_threshold")]
    pub low_battery_threshold: u8,
    /// Whether the user has started or dismissed the interactive Studio guide banner.
    #[serde(default)]
    pub tour_seen: bool,
    /// Selected product colorway per device ID (e.g. `"black"`, `"white"`, `"rose-red"`).
    #[serde(default)]
    pub mouse_colors: HashMap<String, String>,
}

fn default_low_battery_threshold() -> u8 {
    15
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: crate::i18n::DEFAULT_LANG.to_string(),
            launch_at_login: false,
            run_in_background: true,
            start_minimized: true,
            auto_check_updates: true,
            update_check_interval_hours: 1,
            auto_install_updates: true,
            low_battery_alert: true,
            charging_alert: true,
            dpi_change_alert: true,
            show_3d_models: true,
            dark_mode: false,
            low_battery_threshold: 15,
            tour_seen: false,
            mouse_colors: HashMap::new(),
        }
    }
}

pub fn settings_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("GearApp")
                .join("settings.json"),
        )
    }
    #[cfg(windows)]
    {
        let appdata = std::env::var_os("APPDATA")?;
        Some(PathBuf::from(appdata).join("GearApp").join("settings.json"))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("gearapp")
                .join("settings.json"),
        )
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = settings_path() else {
            return Err("Unable to resolve settings directory".into());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating settings dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing settings: {e}"))?;
        fs::write(&path, json).map_err(|e| format!("Failed writing settings: {e}"))
    }
}
