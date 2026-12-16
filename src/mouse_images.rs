//! Disk- and memory-cached official ATK / VXE / MAD R product renders.
//!
//! Each connected mouse model resolves to its official transparent top-down
//! WebP render. Images are downloaded at most once in the background and cached
//! permanently on disk:
//! - macOS: `~/Library/Caches/GearApp/mouse-images/<key>.webp`
//! - Windows: `%LOCALAPPDATA%\GearApp\cache\mouse-images\<key>.webp`
//!
//! While downloading (first launch only) or when offline, the UI seamlessly
//! falls back to the built-in vector mouse silhouette.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use gpui::{Image, ImageFormat};

macro_rules! concat_oss {
    ($rel:literal) => {
        concat!("https://bpcdn.atkgear.com/device/ossAssets/", $rel)
    };
}

/// Resolve a mouse model name to `(cache_key, image_url)`.
pub fn resolve_mouse_image(model_name: &str) -> Option<(&'static str, &'static str)> {
    let lower = model_name.to_ascii_lowercase();
    let is_v2 = lower.contains("2.0") || lower.contains("v2") || lower.contains("v3");

    if lower.contains("a9") {
        Some(("a9-black", concat_oss!("a9/black.webp")))
    } else if lower.contains("x1") {
        if is_v2 || lower.contains("extreme") || lower.contains("gt") || lower.contains("air") {
            Some(("x1-v2-black", concat_oss!("x1/sky-x1-v2-black.webp")))
        } else {
            Some(("x1-black", concat_oss!("x1/black.webp")))
        }
    } else if lower.contains("f1") {
        if is_v2 || lower.contains("extreme") || lower.contains("ultimate") || lower.contains("leviatan") {
            Some(("f1-v2-black", concat_oss!("f1/sky-f1-v2-black.webp")))
        } else {
            Some((
                "f1-black",
                "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-kLVeKquv.webp",
            ))
        }
    } else if lower.contains("z1") {
        if is_v2 {
            Some(("z1-v2-black", concat_oss!("z1/sky-z1-v2-black.webp")))
        } else {
            Some(("z1-black", concat_oss!("z1/black.webp")))
        }
    } else if lower.contains("u2") {
        if is_v2 {
            Some(("u2-v2-black", concat_oss!("u2/sky-u2-v2-black.webp")))
        } else {
            Some(("u2-black", concat_oss!("u2/black.webp")))
        }
    } else if lower.contains("y9") {
        Some(("y9-black", concat_oss!("y9/black.webp")))
    } else if lower.contains("zero") {
        Some(("zero-black", concat_oss!("zero/black.webp")))
    } else if lower.contains("duckbill") {
        Some(("duckbill-black", concat_oss!("duck-bill/black.webp")))
    } else if lower.contains("ghost") {
        Some(("ghost-black", concat_oss!("ghost/black.webp")))
    } else if lower.contains("phantom") {
        Some(("phantom-border", concat_oss!("phantom/border.webp")))
    } else if lower.contains("fierce") {
        Some((
            "fierce-x-black",
            "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-CDKCqxhs.webp",
        ))
    } else if lower.contains("arc 01") || lower.contains("arc01") {
        Some(("arc01-red", concat_oss!("arc01/red.webp")))
    } else if lower.contains("mad r") || lower.contains("madr") {
        Some((
            "madr-black",
            "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-DCbDiXsF.webp",
        ))
    } else if lower.contains("r1") {
        Some(("r1-black", concat_oss!("r1/black.webp")))
    } else if lower.contains("v3") {
        Some(("v3-black", concat_oss!("v3/black.webp")))
    } else {
        None
    }
}

fn cache_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("GearApp")
                .join("mouse-images"),
        )
    }
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(
            PathBuf::from(local)
                .join("GearApp")
                .join("cache")
                .join("mouse-images"),
        )
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".cache")
                .join("gearapp")
                .join("mouse-images"),
        )
    }
}

fn is_valid_webp(bytes: &[u8]) -> bool {
    bytes.len() > 1024 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

fn disk_cache_path(key: &str) -> Option<PathBuf> {
    Some(cache_dir()?.join(format!("{key}.webp")))
}

fn read_cached_webp(key: &str) -> Option<Arc<Image>> {
    let path = disk_cache_path(key)?;
    let bytes = fs::read(path).ok()?;
    if !is_valid_webp(&bytes) {
        return None;
    }
    Some(Arc::new(Image::from_bytes(ImageFormat::Webp, bytes)))
}

fn download_and_cache(key: &str, url: &str) -> Option<Arc<Image>> {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .new_agent();

    let mut resp = agent
        .get(url)
        .header("User-Agent", "GearApp")
        .call()
        .ok()?;
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    if !is_valid_webp(&bytes) {
        return None;
    }

    if let Some(path) = disk_cache_path(key) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("webp.tmp");
        if fs::write(&tmp, &bytes).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }

    Some(Arc::new(Image::from_bytes(ImageFormat::Webp, bytes)))
}

pub struct MouseImageCache {
    loaded: HashMap<String, Arc<Image>>,
    in_flight: HashSet<String>,
    failed: HashSet<String>,
    tx: Sender<(String, Option<Arc<Image>>)>,
    rx: Receiver<(String, Option<Arc<Image>>)>,
}

impl MouseImageCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            loaded: HashMap::new(),
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            tx,
            rx,
        }
    }

    /// Ensure the product render for `model_name` is loaded from memory, disk cache,
    /// or queued for a one-time background download.
    pub fn ensure(&mut self, model_name: &str) {
        let Some((key, url)) = resolve_mouse_image(model_name) else {
            return;
        };
        if self.loaded.contains_key(key)
            || self.in_flight.contains(key)
            || self.failed.contains(key)
        {
            return;
        }
        if let Some(img) = read_cached_webp(key) {
            self.loaded.insert(key.to_string(), img);
            return;
        }

        let key_owned = key.to_string();
        let url_owned = url.to_string();
        self.in_flight.insert(key_owned.clone());
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name(format!("gearapp-img-{key}"))
            .spawn(move || {
                let res = download_and_cache(&key_owned, &url_owned);
                let _ = tx.send((key_owned, res));
            })
            .ok();
    }

    /// Drain completed background downloads into memory. Returns `true` if any new image arrived.
    pub fn drain_completed(&mut self) -> bool {
        let mut changed = false;
        while let Ok((key, res)) = self.rx.try_recv() {
            self.in_flight.remove(&key);
            if let Some(img) = res {
                self.loaded.insert(key, img);
                changed = true;
            } else {
                self.failed.insert(key);
            }
        }
        changed
    }

    /// Look up the already-cached `Arc<Image>` for a mouse model name.
    pub fn get(&self, model_name: &str) -> Option<Arc<Image>> {
        let (key, _) = resolve_mouse_image(model_name)?;
        self.loaded.get(key).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_official_renders_for_atk_models() {
        assert_eq!(
            resolve_mouse_image("ATK A9 Pro Max 2.0 NK").map(|(k, _)| k),
            Some("a9-black")
        );
        assert_eq!(
            resolve_mouse_image("ATK X1 Ultra Max 2.0").map(|(k, _)| k),
            Some("x1-v2-black")
        );
        assert_eq!(
            resolve_mouse_image("ATK F1 Ultimate 2.0").map(|(k, _)| k),
            Some("f1-v2-black")
        );
        assert_eq!(
            resolve_mouse_image("VXE R1 PRO MAX").map(|(k, _)| k),
            Some("r1-black")
        );
        assert_eq!(
            resolve_mouse_image("MAD R MAJOR+").map(|(k, _)| k),
            Some("madr-black")
        );
    }
}
