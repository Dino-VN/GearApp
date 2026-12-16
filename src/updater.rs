//! GitHub Releases auto-updater for GearApp (`Dino-VN/GearApp`).
//!
//! Checks `https://api.github.com/repos/Dino-VN/GearApp/releases/latest` in the
//! background, compares semantic versions, downloads the matching platform
//! archive, swaps the running binary safely, and relaunches GearApp.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

pub const GITHUB_REPO: &str = "Dino-VN/GearApp";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    pub html_url: String,
    #[allow(dead_code)]
    pub notes: String,
    #[allow(dead_code)]
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
}

#[derive(Clone, Debug)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate {
        #[allow(dead_code)]
        checked_version: String,
    },
    Available(ReleaseInfo),
    Downloading { version: String },
    InstalledRestarting { version: String },
    Error(String),
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

/// Remove any `.old` executable or `.app.old` bundle left over after a self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_backup_path(&exe);
        if old.exists() {
            let _ = fs::remove_file(old);
        }
        #[cfg(target_os = "macos")]
        if let Some(app_root) = macos_app_bundle_root(&exe) {
            let old_app = old_backup_path(&app_root);
            if old_app.exists() {
                let _ = fs::remove_dir_all(old_app);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn macos_app_bundle_root(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name().and_then(|n| n.to_str()) != Some("MacOS") {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name().and_then(|n| n.to_str()) != Some("Contents") {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    if app_dir.extension().and_then(|e| e.to_str()) == Some("app") {
        Some(app_dir.to_path_buf())
    } else {
        None
    }
}

fn old_backup_path(exe: &Path) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

/// Expected archive asset name for the current OS & architecture.
pub fn platform_asset_name() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "GearApp-macos-arm64.tar.gz"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "GearApp-macos-x64.tar.gz"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "GearApp-windows-x64.zip"
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        "GearApp-windows-arm64.zip"
    } else {
        "GearApp-linux-x64.tar.gz"
    }
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    let base = trimmed.split(['-', '+']).next()?;
    let mut parts = base.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (parse_semver(candidate), parse_semver(current)) {
        (Some(c), Some(cur)) => c > cur,
        _ => false,
    }
}

fn build_http_agent(timeout_secs: u64) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(std::time::Duration::from_secs(timeout_secs)))
        .build()
        .new_agent()
}

/// Query GitHub Releases API for the latest GearApp release.
pub fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let agent = build_http_agent(12);

    let mut resp = match agent
        .get(&url)
        .header("User-Agent", &format!("GearApp/{CURRENT_VERSION}"))
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => {
            // No GitHub release published yet — treat cleanly as up to date.
            return Ok(None);
        }
        Err(e) => return Err(format!("Update check failed: {e}")),
    };

    let release: GithubRelease = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;

    let latest_ver = release.tag_name.trim_start_matches('v').to_string();
    if !is_newer_version(&latest_ver, CURRENT_VERSION) {
        return Ok(None);
    }

    let wanted = platform_asset_name();
    let matched = release.assets.iter().find(|a| a.name == wanted).or_else(|| {
        release
            .assets
            .iter()
            .find(|a| a.name.to_lowercase().contains(&wanted.to_lowercase()))
    });

    Ok(Some(ReleaseInfo {
        version: latest_ver,
        html_url: release.html_url,
        notes: release.body,
        asset_name: matched.map(|a| a.name.clone()),
        asset_download_url: matched.map(|a| a.browser_download_url.clone()),
    }))
}

/// Download the release archive, extract the binary (or full macOS `.app` bundle),
/// replace the running installation, and spawn the updated GearApp process.
pub fn download_and_install(
    release: &ReleaseInfo,
    relaunch_in_background: bool,
) -> Result<(), String> {
    let download_url = release
        .asset_download_url
        .as_deref()
        .ok_or_else(|| {
            format!(
                "No release asset matching {} found in v{}",
                platform_asset_name(),
                release.version
            )
        })?;

    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;

    let staging_dir = std::env::temp_dir().join(format!("gearapp-update-{}", release.version));
    let _ = fs::remove_dir_all(&staging_dir);
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("Failed creating update staging dir: {e}"))?;

    let agent = build_http_agent(120);

    let mut resp = agent
        .get(download_url)
        .header("User-Agent", &format!("GearApp/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    let mut archive_bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .read_to_end(&mut archive_bytes)
        .map_err(|e| format!("Failed reading update download: {e}"))?;

    if download_url.ends_with(".zip") {
        let extracted_bin = extract_binary_from_zip(&archive_bytes, &staging_dir)?;
        replace_running_binary(&current_exe, &extracted_bin)?;
    } else {
        unpack_tar_gz(&archive_bytes, &staging_dir)?;
        #[cfg(target_os = "macos")]
        {
            if let (Some(current_app), Some(new_app)) = (
                macos_app_bundle_root(&current_exe),
                find_app_bundle_recursive(&staging_dir),
            ) {
                replace_macos_app_bundle(&current_app, &new_app)?;
            } else {
                let extracted_bin = find_binary_recursive(&staging_dir, "gearapp").ok_or_else(
                    || "Updated `gearapp` binary not found inside tar.gz archive".to_string(),
                )?;
                replace_running_binary(&current_exe, &extracted_bin)?;
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let extracted_bin = find_binary_recursive(&staging_dir, "gearapp")
                .ok_or_else(|| "Updated `gearapp` binary not found inside tar.gz archive".to_string())?;
            replace_running_binary(&current_exe, &extracted_bin)?;
        }
    }

    // Relaunch the newly installed executable (`--relaunch` waits briefly for this
    // process to release the single-instance lock cleanly).
    let mut cmd = Command::new(&current_exe);
    cmd.arg("--relaunch");
    if relaunch_in_background {
        cmd.arg("--background");
    }
    let _ = cmd.spawn();
    let _ = fs::remove_dir_all(&staging_dir);
    Ok(())
}

fn unpack_tar_gz(bytes: &[u8], out_dir: &Path) -> Result<(), String> {
    let gz = flate2::read::GzDecoder::new(bytes);
    let mut archive = tar::Archive::new(gz);
    archive
        .unpack(out_dir)
        .map_err(|e| format!("Failed extracting tar.gz update: {e}"))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn find_app_bundle_recursive(dir: &Path) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.extension().and_then(|e| e.to_str()) == Some("app")
                && path.join("Contents").join("MacOS").join("gearapp").is_file()
            {
                return Some(path);
            }
            if let Some(found) = find_app_bundle_recursive(&path) {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn replace_macos_app_bundle(current_app: &Path, new_app: &Path) -> Result<(), String> {
    let parent = current_app
        .parent()
        .ok_or_else(|| "Cannot resolve parent directory of GearApp.app".to_string())?;
    let staged_app = parent.join("GearApp.app.new");
    let backup_app = old_backup_path(current_app);

    let _ = fs::remove_dir_all(&staged_app);
    let status = Command::new("/usr/bin/ditto")
        .arg(new_app)
        .arg(&staged_app)
        .status()
        .map_err(|e| format!("Failed running ditto to stage updated GearApp.app: {e}"))?;
    if !status.success() {
        let _ = fs::remove_dir_all(&staged_app);
        return Err("Failed staging updated GearApp.app bundle".into());
    }

    let _ = Command::new("/usr/bin/xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&staged_app)
        .status();

    let _ = fs::remove_dir_all(&backup_app);
    fs::rename(current_app, &backup_app)
        .map_err(|e| format!("Failed backing up existing GearApp.app: {e}"))?;
    if let Err(e) = fs::rename(&staged_app, current_app) {
        let _ = fs::rename(&backup_app, current_app);
        let _ = fs::remove_dir_all(&staged_app);
        return Err(format!("Failed installing updated GearApp.app: {e}"));
    }
    let _ = fs::remove_dir_all(&backup_app);
    Ok(())
}

fn extract_binary_from_zip(bytes: &[u8], out_dir: &Path) -> Result<PathBuf, String> {
    let cursor = io::Cursor::new(bytes);
    let mut zip =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Failed reading zip update: {e}"))?;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        let Some(rel) = entry.enclosed_name().map(PathBuf::from) else {
            continue;
        };
        let target = out_dir.join(rel);
        if entry.is_dir() {
            let _ = fs::create_dir_all(&target);
        } else {
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let mut out = fs::File::create(&target)
                .map_err(|e| format!("Failed extracting zip file: {e}"))?;
            io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Failed writing extracted file: {e}"))?;
        }
    }
    let expected = if cfg!(windows) {
        "gearapp.exe"
    } else {
        "gearapp"
    };
    find_binary_recursive(out_dir, expected)
        .ok_or_else(|| format!("Updated `{expected}` binary not found inside zip archive"))
}

fn find_binary_recursive(dir: &Path, filename: &str) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_file() {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(filename))
            {
                return Some(path);
            }
        } else if path.is_dir() {
            if let Some(found) = find_binary_recursive(&path, filename) {
                return Some(found);
            }
        }
    }
    None
}

fn replace_running_binary(current_exe: &Path, new_bin: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(new_bin, fs::Permissions::from_mode(0o755));
        let staged = current_exe.with_extension("new");
        fs::copy(new_bin, &staged)
            .map_err(|e| format!("Failed copying new binary beside app: {e}"))?;
        let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
        fs::rename(&staged, current_exe)
            .map_err(|e| format!("Failed replacing executable: {e}"))?;
        Ok(())
    }

    #[cfg(windows)]
    {
        // Windows allows renaming a running .exe, then placing the new binary at the original path.
        let backup = old_backup_path(current_exe);
        let _ = fs::remove_file(&backup);
        fs::rename(current_exe, &backup)
            .map_err(|e| format!("Failed backing up current gearapp.exe: {e}"))?;
        if let Err(e) = fs::copy(new_bin, current_exe) {
            let _ = fs::rename(&backup, current_exe);
            return Err(format!("Failed installing new gearapp.exe: {e}"));
        }
        Ok(())
    }
}

pub fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.2.0", "0.1.0"));
        assert!(is_newer_version("v1.0.0", "0.9.9"));
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.0.9", "0.1.0"));
    }
}
