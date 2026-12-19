//! Shared OS cache paths, atomic disk writes, and HTTP fetching (`ureq` with
//! system `curl` fallback) for 2D renders and encrypted 3D mouse models.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const USER_AGENT: &str = "GearApp";

fn shared_http_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(FETCH_TIMEOUT))
            .build()
            .new_agent()
    })
}

/// Resolve the OS-appropriate GearApp cache subdirectory (e.g. `"mouse-images"`,
/// `"mouse-models"`).
pub(super) fn cache_dir(subdir: &str) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("GearApp")
                .join(subdir),
        )
    }
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(
            PathBuf::from(local)
                .join("GearApp")
                .join("cache")
                .join(subdir),
        )
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".cache")
                .join("gearapp")
                .join(subdir),
        )
    }
}

/// Atomically write `bytes` to `path` via a sibling `.tmp` file, creating parent
/// directories as needed. Best-effort fallback to direct write if rename fails.
pub(super) fn write_file_atomic(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp = PathBuf::from(tmp_os);
    if fs::write(&tmp, bytes).is_ok() {
        #[cfg(windows)]
        let _ = fs::remove_file(path);
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::write(path, bytes);
            let _ = fs::remove_file(&tmp);
        }
    }
}

fn fetch_with_ureq(url: &str, accept: Option<&str>, max_bytes: usize) -> Option<Vec<u8>> {
    let agent = shared_http_agent();

    let mut req = agent.get(url).header("User-Agent", USER_AGENT);
    if let Some(accept_hdr) = accept {
        req = req.header("Accept", accept_hdr);
    }
    let mut resp = req.call().ok()?;
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= max_bytes).then_some(bytes)
}

fn fetch_with_system_curl(url: &str, max_bytes: usize) -> Option<Vec<u8>> {
    #[cfg(windows)]
    let bin = "curl.exe";
    #[cfg(not(windows))]
    let bin = "/usr/bin/curl";

    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    cmd.arg("--ssl-no-revoke");
    cmd.args(["-fsSL", "--max-time", "15", "-A", USER_AGENT, url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() || output.stdout.len() > max_bytes {
        return None;
    }
    Some(output.stdout)
}

/// Download `url` via `ureq` (native TLS + platform root certs), falling back
/// to the system `curl` binary if `ureq` fails or returns bytes rejected by
/// `validate`.
pub(super) fn fetch_bytes(
    url: &str,
    accept: Option<&str>,
    max_bytes: usize,
    validate: impl Fn(&[u8]) -> bool,
) -> Option<Vec<u8>> {
    fetch_with_ureq(url, accept, max_bytes)
        .filter(|b| validate(b))
        .or_else(|| fetch_with_system_curl(url, max_bytes).filter(|b| validate(b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_dir_appends_requested_subdir() {
        let dir = cache_dir("mouse-images").expect("cache dir should resolve");
        assert!(dir.ends_with("mouse-images"), "got {}", dir.display());
    }

    #[test]
    fn write_file_atomic_creates_and_replaces_without_tmp_leftover() {
        let root = std::env::temp_dir().join(format!(
            "gearapp-fetch-test-{}",
            std::process::id()
        ));
        let target = root.join("nested").join("asset.bin");
        let tmp = root.join("nested").join("asset.bin.tmp");

        write_file_atomic(&target, b"first");
        assert_eq!(fs::read(&target).unwrap(), b"first");
        assert!(!tmp.exists());

        write_file_atomic(&target, b"second-payload");
        assert_eq!(fs::read(&target).unwrap(), b"second-payload");
        assert!(!tmp.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
