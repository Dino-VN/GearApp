//! Cross-platform "Launch at Login / Boot" registration for macOS and Windows.
//!
//! - macOS: writes/removes `~/Library/LaunchAgents/com.dino.gearapp.plist`
//! - Windows: writes/removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GearApp`

#[cfg(target_os = "macos")]
use std::fs;
#[cfg(target_os = "macos")]
use std::path::PathBuf;

/// Apply the desired launch-at-login state to the OS.
pub fn apply_autostart(enabled: bool, start_minimized: bool) -> Result<(), String> {
    if enabled {
        enable_autostart(start_minimized)
    } else {
        disable_autostart()
    }
}

/// Check whether GearApp is currently registered to start with the OS.
pub fn is_autostart_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_plist_path().is_some_and(|p| p.exists())
    }
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .ok()
            .and_then(|key| key.get_value::<String, _>("GearApp").ok())
            .is_some()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
fn macos_plist_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join("com.dino.gearapp.plist"),
    )
}

#[cfg(target_os = "macos")]
fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(target_os = "macos")]
fn enable_autostart(start_minimized: bool) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate GearApp executable: {e}"))?;
    let exe_str = exe.to_string_lossy();
    let Some(plist_path) = macos_plist_path() else {
        return Err("Could not locate ~/Library/LaunchAgents".into());
    };
    if let Some(parent) = plist_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating LaunchAgents directory: {e}"))?;
    }

    let bg_arg = if start_minimized {
        "\n        <string>--background</string>"
    } else {
        ""
    };

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.dino.gearapp</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>{}
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#,
        xml_escape(&exe_str),
        bg_arg
    );

    fs::write(&plist_path, plist).map_err(|e| format!("Failed writing LaunchAgent plist: {e}"))
}

#[cfg(target_os = "macos")]
fn disable_autostart() -> Result<(), String> {
    let Some(plist_path) = macos_plist_path() else {
        return Ok(());
    };
    if plist_path.exists() {
        fs::remove_file(&plist_path)
            .map_err(|e| format!("Failed removing LaunchAgent plist: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn enable_autostart(start_minimized: bool) -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate GearApp executable: {e}"))?;
    let cmd = if start_minimized {
        format!("\"{}\" --background", exe.display())
    } else {
        format!("\"{}\"", exe.display())
    };

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        .map_err(|e| format!("Failed opening Windows Run registry key: {e}"))?;
    key.set_value("GearApp", &cmd)
        .map_err(|e| format!("Failed setting Windows Run registry value: {e}"))
}

#[cfg(windows)]
fn disable_autostart() -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        winreg::enums::KEY_SET_VALUE,
    ) {
        let _ = key.delete_value("GearApp");
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn enable_autostart(_start_minimized: bool) -> Result<(), String> {
    Err("Autostart is currently implemented for macOS and Windows".into())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn disable_autostart() -> Result<(), String> {
    Ok(())
}
