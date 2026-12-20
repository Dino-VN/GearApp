//! GitHub Releases auto-updater for GearApp (`Dino-VN/GearApp`).
//!
//! Checks `https://api.github.com/repos/Dino-VN/GearApp/releases/latest` in the
//! background, compares semantic versions, downloads the matching platform
//! archive and swaps the running binary safely.

use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const GITHUB_REPO: &str = "Dino-VN/GearApp";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    #[allow(dead_code)]
    pub notes: String,
    #[allow(dead_code)]
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    /// GitHub's server-side SHA-256 digest for the selected release asset.
    /// Older releases may omit this field, in which case installation remains
    /// compatible but the archive is still structurally validated.
    pub asset_sha256: Option<String>,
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
    Downloading {
        version: String,
    },
    InstalledRestarting {
        version: String,
    },
    Error(String),
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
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
    build_http_agent_with_roots(timeout_secs, ureq::tls::RootCerts::WebPki)
}

fn build_http_agent_with_roots(timeout_secs: u64, roots: ureq::tls::RootCerts) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(roots)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(std::time::Duration::from_secs(timeout_secs)))
        .build()
        .new_agent()
}

fn build_platform_http_agent(timeout_secs: u64) -> ureq::Agent {
    // Keep a fallback for enterprise machines that install their own trusted
    // root certificate into the Windows store.
    build_http_agent_with_roots(timeout_secs, ureq::tls::RootCerts::PlatformVerifier)
}

fn check_request(
    agent: &ureq::Agent,
    url: &str,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    agent
        .get(url)
        .header("User-Agent", &format!("GearApp/{CURRENT_VERSION}"))
        .header("Accept", "application/vnd.github+json")
        .call()
}

fn download_request(
    agent: &ureq::Agent,
    url: &str,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    agent
        .get(url)
        .header("User-Agent", &format!("GearApp/{CURRENT_VERSION}"))
        .call()
}

fn is_github_asset_url(url: &str) -> bool {
    let Ok(parsed) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    parsed.scheme_str() == Some("https")
        && parsed
            .host()
            .is_some_and(|host| host.eq_ignore_ascii_case("github.com"))
        && parsed
            .path()
            .starts_with("/Dino-VN/GearApp/releases/download/")
}

fn sha256_hex_from_digest(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    sha256_hex_from_digest(&digest)
}

/// Stream `reader` directly to `dest` in 64 KiB chunks while computing SHA-256
/// and enforcing `max_bytes`, keeping peak updater RAM flat (~64 KiB).
fn stream_to_file_and_hash<R: Read>(
    mut reader: R,
    dest: &Path,
    max_bytes: u64,
) -> Result<(u64, String), String> {
    let file =
        fs::File::create(dest).map_err(|e| format!("Failed creating staged archive file: {e}"))?;
    let mut writer = BufWriter::with_capacity(64 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading update download: {e}"))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            return Err("Update archive exceeds the 128 MiB safety limit".into());
        }
        hasher.update(&buf[..n]);
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("Failed writing staged update archive: {e}"))?;
    }
    writer
        .flush()
        .map_err(|e| format!("Failed flushing staged update archive: {e}"))?;
    Ok((total, sha256_hex_from_digest(&hasher.finalize())))
}

struct StagingCleanup(PathBuf);

impl Drop for StagingCleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Query GitHub Releases API for the latest GearApp release.
pub fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
    let agent = build_http_agent(12);

    let mut resp = match check_request(&agent, &url) {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => {
            // No GitHub release published yet — treat cleanly as up to date.
            return Ok(None);
        }
        Err(webpki_error) => {
            let platform = build_platform_http_agent(12);
            match check_request(&platform, &url) {
                Ok(r) => r,
                Err(ureq::Error::StatusCode(404)) => return Ok(None),
                Err(platform_error) => {
                    return Err(format!(
                        "Update check failed: {webpki_error} (platform fallback: {platform_error})"
                    ));
                }
            }
        }
    };

    let release: GithubRelease = resp
        .body_mut()
        .read_json()
        .map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;

    let latest_ver = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    if parse_semver(&latest_ver).is_none() {
        return Err(format!(
            "GitHub release has an invalid version tag: {}",
            release.tag_name
        ));
    }
    if !is_newer_version(&latest_ver, CURRENT_VERSION) {
        return Ok(None);
    }

    let wanted = platform_asset_name();
    let matched = release
        .assets
        .iter()
        .find(|a| a.name == wanted)
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|a| a.name.to_lowercase().contains(&wanted.to_lowercase()))
        });

    Ok(Some(ReleaseInfo {
        version: latest_ver,
        notes: release.body,
        asset_name: matched.map(|a| a.name.clone()),
        asset_download_url: matched.map(|a| a.browser_download_url.clone()),
        asset_sha256: matched.and_then(|a| {
            a.digest
                .as_deref()
                .and_then(|digest| digest.strip_prefix("sha256:"))
                .map(str::to_owned)
        }),
    }))
}

/// Download the release archive, extract the binary (or full macOS `.app` bundle),
/// replace the running installation.
///
/// Relaunching is intentionally kept out of this worker. The caller must drop
/// the single-instance guard before starting the new process.
pub fn download_and_install(release: &ReleaseInfo) -> Result<(), String> {
    let download_url = release.asset_download_url.as_deref().ok_or_else(|| {
        format!(
            "No release asset matching {} found in v{}",
            platform_asset_name(),
            release.version
        )
    })?;
    if !is_github_asset_url(download_url) {
        return Err("Update asset URL is not a trusted GearApp GitHub release URL".into());
    }

    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;

    let staging_dir = std::env::temp_dir().join(format!(
        "gearapp-update-{}-{}",
        release.version,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&staging_dir);
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("Failed creating update staging dir: {e}"))?;
    let _cleanup = StagingCleanup(staging_dir.clone());

    let agent = build_http_agent(120);

    let mut resp = match download_request(&agent, download_url) {
        Ok(r) => r,
        Err(webpki_error) => {
            let platform = build_platform_http_agent(120);
            download_request(&platform, download_url).map_err(|platform_error| {
                format!("Download failed: {webpki_error} (platform fallback: {platform_error})")
            })?
        }
    };

    const MAX_UPDATE_BYTES: u64 = 128 * 1024 * 1024;
    if let Some(length) = resp
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        && length > MAX_UPDATE_BYTES
    {
        return Err(format!("Update archive is too large ({length} bytes)"));
    }
    let archive_path = staging_dir.join("archive.bin");
    let (_, actual_sha256) =
        stream_to_file_and_hash(resp.body_mut().as_reader(), &archive_path, MAX_UPDATE_BYTES)?;

    if let Some(expected) = release.asset_sha256.as_deref()
        && !actual_sha256.eq_ignore_ascii_case(expected)
    {
        return Err("Update archive checksum does not match GitHub".into());
    }

    let is_zip = release
        .asset_name
        .as_deref()
        .unwrap_or(download_url)
        .to_ascii_lowercase()
        .ends_with(".zip");
    if is_zip {
        let extracted_bin = extract_binary_from_zip(&archive_path, &staging_dir)?;
        replace_running_binary(&current_exe, &extracted_bin)?;
    } else {
        unpack_tar_gz(&archive_path, &staging_dir)?;
        #[cfg(target_os = "macos")]
        {
            if let Some(current_app) = macos_app_bundle_root(&current_exe) {
                // A bundled install must be upgraded as a complete bundle. Updating only
                // Contents/MacOS/gearapp would leave the old Info.plist, icon and resources
                // behind, and can invalidate the bundle signature.
                let new_app = find_app_bundle_recursive(&staging_dir).ok_or_else(|| {
                    "The macOS update archive does not contain a complete GearApp.app bundle"
                        .to_string()
                })?;
                validate_macos_app_bundle(&new_app, &release.version)?;
                replace_macos_app_bundle(&current_app, &new_app)?;
            } else {
                // A binary launched from a development checkout has no .app to replace.
                let extracted_bin =
                    find_binary_recursive(&staging_dir, "gearapp").ok_or_else(|| {
                        "Updated `gearapp` binary not found inside tar.gz archive".to_string()
                    })?;
                replace_running_binary(&current_exe, &extracted_bin)?;
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let extracted_bin =
                find_binary_recursive(&staging_dir, "gearapp").ok_or_else(|| {
                    "Updated `gearapp` binary not found inside tar.gz archive".to_string()
                })?;
            replace_running_binary(&current_exe, &extracted_bin)?;
        }
    }

    let _ = fs::remove_dir_all(&staging_dir);
    Ok(())
}

/// Start the freshly installed GearApp process after the current instance has
/// released its single-instance guard.
pub fn relaunch_installed(relaunch_in_background: bool) -> Result<(), String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;
    let mut cmd = Command::new(&current_exe);
    cmd.arg("--relaunch");
    if relaunch_in_background {
        cmd.arg("--background");
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to restart GearApp after update: {e}"))
}

fn unpack_tar_gz(archive_path: &Path, out_dir: &Path) -> Result<(), String> {
    let file =
        fs::File::open(archive_path).map_err(|e| format!("Failed opening tar.gz update: {e}"))?;
    let gz = flate2::read::GzDecoder::new(BufReader::with_capacity(64 * 1024, file));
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
                && path
                    .join("Contents")
                    .join("MacOS")
                    .join("gearapp")
                    .is_file()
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
fn validate_macos_app_bundle(app: &Path, expected_version: &str) -> Result<(), String> {
    let executable = app.join("Contents").join("MacOS").join("gearapp");
    let plist = app.join("Contents").join("Info.plist");
    if !executable.is_file() || !plist.is_file() {
        return Err("The macOS update contains an incomplete GearApp.app bundle".into());
    }

    let output = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .map_err(|e| format!("Failed reading updated macOS bundle version: {e}"))?;
    if !output.status.success() {
        return Err("The updated macOS app has an invalid Info.plist".into());
    }
    let bundled_version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if bundled_version != expected_version {
        return Err(format!(
            "The macOS update bundle is v{bundled_version}, expected v{expected_version}"
        ));
    }
    Ok(())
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

fn extract_binary_from_zip(archive_path: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let file =
        fs::File::open(archive_path).map_err(|e| format!("Failed opening zip update: {e}"))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| format!("Failed reading zip update: {e}"))?;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        let Some(rel) = entry.enclosed_name() else {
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
        } else if path.is_dir()
            && let Some(found) = find_binary_recursive(&path, filename)
        {
            return Some(found);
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

    #[test]
    fn update_asset_urls_are_restricted_to_gearapp_releases() {
        assert!(is_github_asset_url(
            "https://github.com/Dino-VN/GearApp/releases/download/v0.3.0/GearApp-macos-x64.tar.gz"
        ));
        assert!(!is_github_asset_url(
            "https://example.com/Dino-VN/GearApp/releases/download/v0.3.0/GearApp-macos-x64.tar.gz"
        ));
        assert!(!is_github_asset_url(
            "http://github.com/Dino-VN/GearApp/releases/download/v0.3.0/GearApp-macos-x64.tar.gz"
        ));
        assert!(!is_github_asset_url(
            "https://github.com/other/repo/releases/download/v0.3.0/GearApp-macos-x64.tar.gz"
        ));
    }

    #[test]
    fn sha256_hex_is_stable() {
        assert_eq!(
            sha256_hex(b"GearApp update"),
            "b9e4bae94380e0a140e15148ee7a48fcd8e4c2d8386e49ce7451294b5d69ad5c"
        );
    }

    #[test]
    fn streaming_hash_matches_and_enforces_size_limit() {
        let payload = b"GearApp update";
        let path =
            std::env::temp_dir().join(format!("gearapp-stream-hash-{}.bin", std::process::id()));
        let (len, digest) =
            stream_to_file_and_hash(io::Cursor::new(payload), &path, 1024).expect("stream ok");
        assert_eq!(len, payload.len() as u64);
        assert_eq!(digest, sha256_hex(payload));
        assert_eq!(fs::read(&path).expect("read back"), payload);

        let err = stream_to_file_and_hash(io::Cursor::new(payload), &path, 4)
            .expect_err("must enforce max bytes");
        assert!(err.contains("128 MiB"));
        let _ = fs::remove_file(&path);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_bundle_validation_checks_contents_and_version() {
        let root = std::env::temp_dir().join(format!(
            "gearapp-updater-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock")
                .as_nanos()
        ));
        let contents = root.join("GearApp.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).expect("create test app");
        fs::write(contents.join("MacOS/gearapp"), b"test").expect("write test executable");
        fs::write(
            contents.join("Info.plist"),
            br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>0.3.1</string></dict></plist>"#,
        )
        .expect("write test plist");
        let app = root.join("GearApp.app");
        assert!(validate_macos_app_bundle(&app, "0.3.1").is_ok());
        assert!(validate_macos_app_bundle(&app, "0.3.2").is_err());
        let _ = fs::remove_dir_all(root);
    }
}
