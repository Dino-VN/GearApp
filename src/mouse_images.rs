//! Disk- and memory-cached official ATK / VXE / MAD R product renders with
//! studio white-matte edge decontamination and premultiplied Lanczos3 2x
//! supersampling so dark UI cards show zero jagged white fringes.
//!
//! Each mouse model's official render is downloaded at most once, defringed &
//! downscaled once, and cached permanently on disk:
//! - macOS: `~/Library/Caches/GearApp/mouse-images/<key>-v2.png`
//! - Windows: `%LOCALAPPDATA%\GearApp\cache\mouse-images\<key>-v2.png`

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui::{Image, ImageFormat};
use image::RgbaImage;
use image::imageops::FilterType;

macro_rules! oss {
    ($rel:literal) => {
        concat!("https://bpcdn.atkgear.com/device/ossAssets/", $rel)
    };
}

/// Resolve a mouse model name to its default ATK Hub v3 `(cache_key, image_url)`.
pub fn resolve_mouse_image(model_name: &str) -> Option<(&'static str, &'static str)> {
    let lower = model_name.to_ascii_lowercase();
    let is_v2 = lower.contains("2.0") || lower.contains("v2") || lower.contains("v3");

    if lower.contains("a9") {
        if lower.contains("mag") {
            Some(("a9-mag-rose-red", oss!("a9-mag/rose-red.webp")))
        } else if lower.contains("sprigatito") {
            Some(("a9-sprigatito", oss!("a9/sprigatito.webp")))
        } else if lower.contains("wireless charging") {
            Some(("a9-black-gold", oss!("a9/black-gold.webp")))
        } else if lower.contains("a9 se 3.0") || lower.contains("a9 2.0 nk") {
            Some(("a9-white", oss!("a9/white.webp")))
        } else {
            Some(("a9-black", oss!("a9/black.webp")))
        }
    } else if lower.contains("x1") {
        if is_v2 || lower.contains("extreme") || lower.contains("gt") || lower.contains("air") {
            Some(("x1-v2-black", oss!("x1/sky-x1-v2-black.webp")))
        } else {
            Some(("x1-black", oss!("x1/black.webp")))
        }
    } else if lower.contains("f1") {
        if is_v2
            || lower.contains("extreme")
            || lower.contains("ultimate")
            || lower.contains("leviatan")
        {
            Some(("f1-v2-black", oss!("f1/sky-f1-v2-black.webp")))
        } else {
            Some((
                "f1-black",
                "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-kLVeKquv.webp",
            ))
        }
    } else if lower.contains("z1") {
        if is_v2 {
            Some(("z1-v2-black", oss!("z1/sky-z1-v2-black.webp")))
        } else {
            Some(("z1-black", oss!("z1/black.webp")))
        }
    } else if lower.contains("u2") {
        if is_v2 {
            Some(("u2-v2-black", oss!("u2/sky-u2-v2-black.webp")))
        } else {
            Some(("u2-black", oss!("u2/black.webp")))
        }
    } else if lower.contains("y9") {
        Some(("y9-black", oss!("y9/black.webp")))
    } else if lower.contains("zero") {
        Some(("zero-black", oss!("zero/black.webp")))
    } else if lower.contains("duckbill") {
        Some(("duckbill-white", oss!("duck-bill/white.webp")))
    } else if lower.contains("ghost") {
        Some(("ghost-black", oss!("ghost/black.webp")))
    } else if lower.contains("phantom") {
        Some(("phantom-border", oss!("phantom/border.webp")))
    } else if lower.contains("fierce") {
        Some((
            "fierce-x-black",
            "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-CDKCqxhs.webp",
        ))
    } else if lower.contains("arc 01") || lower.contains("arc01") {
        Some(("arc01-red", oss!("arc01/red.webp")))
    } else if lower.contains("mad r") || lower.contains("madr") {
        Some((
            "madr-black",
            "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-DCbDiXsF.webp",
        ))
    } else if lower.contains("r1") {
        Some(("r1-black", oss!("r1/black.webp")))
    } else if lower.contains("v3") {
        Some(("v3-black", oss!("v3/black.webp")))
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

fn is_valid_png(bytes: &[u8]) -> bool {
    bytes.len() > 512 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
}

/// Permanent v2 disk cache path storing the pre-defringed, Lanczos3 2x PNG.
fn disk_cache_path(key: &str) -> Option<PathBuf> {
    Some(cache_dir()?.join(format!("{key}-v2.png")))
}

fn read_cached_png(key: &str) -> Option<Arc<Image>> {
    let path = disk_cache_path(key)?;
    let bytes = fs::read(path).ok()?;
    if !is_valid_png(&bytes) {
        return None;
    }
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

/// Remove studio white-matte fringe around cutout edges and downscale via
/// premultiplied-alpha Lanczos3 to crisp 2x UI resolution (max height 480px),
/// eliminating both white halos and GPU non-mipmapped jagged aliasing.
fn process_webp_to_clean_png(webp_bytes: &[u8]) -> Option<Vec<u8>> {
    let dyn_img = image::load_from_memory_with_format(webp_bytes, image::ImageFormat::WebP).ok()?;
    let mut rgba = dyn_img.to_rgba8();
    defringe_and_bleed_edges(&mut rgba);

    let (w, h) = rgba.dimensions();
    const TARGET_MAX_H: u32 = 480;
    let final_rgba = if h > TARGET_MAX_H {
        let new_h = TARGET_MAX_H;
        let new_w = ((w as f64 * new_h as f64 / h as f64).round() as u32).max(1);
        resize_premultiplied(&rgba, new_w, new_h)
    } else {
        rgba
    };

    let mut png_bytes = Vec::with_capacity(96 * 1024);
    final_rgba
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .ok()?;
    Some(png_bytes)
}

/// Replace white-matted edge RGB values with the true opaque interior color of
/// the mouse shell (preserves white/silver mice untouched while completely
/// eliminating white halos on dark/colored mice).
fn defringe_and_bleed_edges(img: &mut RgbaImage) {
    let (w, h) = img.dimensions();
    let orig = img.clone();

    // 1. Identify opaque/semi-transparent pixels within 2px of transparency.
    let mut near_transparent = vec![false; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            if orig.get_pixel(x, y)[3] < 200 {
                continue;
            }
            let y0 = y.saturating_sub(2);
            let y1 = (y + 2).min(h - 1);
            let x0 = x.saturating_sub(2);
            let x1 = (x + 2).min(w - 1);
            'check: for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if orig.get_pixel(nx, ny)[3] < 200 {
                        near_transparent[(y * w + x) as usize] = true;
                        break 'check;
                    }
                }
            }
        }
    }

    // 2. For every edge pixel (semi-transparent OR 1-2px opaque rim near
    //    transparency), sample the true interior opaque pixels to recover the
    //    authentic shell color without white studio background spill.
    for y in 0..h {
        for x in 0..w {
            let p = *orig.get_pixel(x, y);
            let a = p[3];

            if a < 18 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                continue;
            }

            let idx = (y * w + x) as usize;
            if a >= 252 && !near_transparent[idx] {
                continue;
            }

            let y0 = y.saturating_sub(5);
            let y1 = (y + 5).min(h - 1);
            let x0 = x.saturating_sub(5);
            let x1 = (x + 5).min(w - 1);

            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            let mut sw = 0.0f32;

            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let np = orig.get_pixel(nx, ny);
                    if np[3] >= 250 && !near_transparent[(ny * w + nx) as usize] {
                        let dx = nx as f32 - x as f32;
                        let dy = ny as f32 - y as f32;
                        let wgt = 1.0 / (1.0 + dx * dx + dy * dy);
                        sr += np[0] as f32 * wgt;
                        sg += np[1] as f32 * wgt;
                        sb += np[2] as f32 * wgt;
                        sw += wgt;
                    }
                }
            }

            if sw == 0.0 {
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let np = orig.get_pixel(nx, ny);
                        if np[3] >= 245 {
                            let dx = nx as f32 - x as f32;
                            let dy = ny as f32 - y as f32;
                            let wgt = 1.0 / (1.0 + dx * dx + dy * dy);
                            sr += np[0] as f32 * wgt;
                            sg += np[1] as f32 * wgt;
                            sb += np[2] as f32 * wgt;
                            sw += wgt;
                        }
                    }
                }
            }

            if sw <= 0.0 {
                continue;
            }

            let ir = (sr / sw).clamp(0.0, 255.0);
            let ig = (sg / sw).clamp(0.0, 255.0);
            let ib = (sb / sw).clamp(0.0, 255.0);

            if a < 252 {
                let t = ((a as f32 - 18.0) / (252.0 - 18.0)).clamp(0.0, 1.0);
                let smooth_a = (t.powf(1.15) * 255.0).round().clamp(0.0, 255.0) as u8;
                img.put_pixel(
                    x,
                    y,
                    image::Rgba([ir.round() as u8, ig.round() as u8, ib.round() as u8, smooth_a]),
                );
            } else {
                let px_luma = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                let in_luma = 0.299 * ir + 0.587 * ig + 0.114 * ib;
                if px_luma > in_luma + 22.0 {
                    img.put_pixel(
                        x,
                        y,
                        image::Rgba([ir.round() as u8, ig.round() as u8, ib.round() as u8, a]),
                    );
                }
            }
        }
    }
}

/// Downscale in premultiplied alpha space so transparent pixels never bleed
/// color into opaque borders, then un-premultiply cleanly.
fn resize_premultiplied(src: &RgbaImage, new_w: u32, new_h: u32) -> RgbaImage {
    let mut premul = src.clone();
    for p in premul.pixels_mut() {
        let a = p[3] as f32 / 255.0;
        p[0] = (p[0] as f32 * a).round().clamp(0.0, 255.0) as u8;
        p[1] = (p[1] as f32 * a).round().clamp(0.0, 255.0) as u8;
        p[2] = (p[2] as f32 * a).round().clamp(0.0, 255.0) as u8;
    }
    let mut resized = image::imageops::resize(&premul, new_w, new_h, FilterType::Lanczos3);
    for p in resized.pixels_mut() {
        let a = p[3];
        if a == 0 {
            p[0] = 0;
            p[1] = 0;
            p[2] = 0;
        } else if a < 255 {
            let inv = 255.0 / a as f32;
            p[0] = (p[0] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            p[1] = (p[1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            p[2] = (p[2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
        }
    }
    resized
}

fn fetch_with_ureq(url: &str) -> Option<Vec<u8>> {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .new_agent();

    let mut resp = agent
        .get(url)
        .header("User-Agent", "GearApp")
        .header("Accept", "image/webp,image/*,*/*;q=0.8")
        .call()
        .ok()?;
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    is_valid_webp(&bytes).then_some(bytes)
}

fn fetch_with_system_curl(url: &str) -> Option<Vec<u8>> {
    #[cfg(windows)]
    let bin = "curl.exe";
    #[cfg(not(windows))]
    let bin = "/usr/bin/curl";

    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    cmd.arg("--ssl-no-revoke");
    cmd.args(["-fsSL", "--max-time", "15", "-A", "GearApp", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() || output.stdout.len() > 4 * 1024 * 1024 {
        return None;
    }
    is_valid_webp(&output.stdout).then_some(output.stdout)
}

fn download_and_cache(key: &str, url: &str) -> Option<Arc<Image>> {
    let raw_webp = fetch_with_ureq(url).or_else(|| fetch_with_system_curl(url))?;
    let png_bytes = process_webp_to_clean_png(&raw_webp)?;

    if let Some(path) = disk_cache_path(key) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("png.tmp");
        if fs::write(&tmp, &png_bytes).is_ok() {
            #[cfg(windows)]
            let _ = fs::remove_file(&path);
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, &png_bytes);
                let _ = fs::remove_file(&tmp);
            }
        }
    }

    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png_bytes)))
}

const RETRY_COOLDOWN: Duration = Duration::from_secs(12);
const MAX_RETRIES: u8 = 4;

pub struct MouseImageCache {
    loaded: HashMap<String, Arc<Image>>,
    in_flight: HashSet<String>,
    retry_after: HashMap<String, (Instant, u8)>,
    tx: Sender<(String, Option<Arc<Image>>)>,
    rx: Receiver<(String, Option<Arc<Image>>)>,
}

impl MouseImageCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            loaded: HashMap::new(),
            in_flight: HashSet::new(),
            retry_after: HashMap::new(),
            tx,
            rx,
        }
    }

    /// Allow previously failed downloads to retry immediately (e.g. on manual rescan).
    pub fn reset_failures(&mut self) {
        self.retry_after.clear();
    }

    /// Ensure the product render for `model_name` is loaded from memory,
    /// v2 disk cache, or queued for a one-time background download.
    pub fn ensure(&mut self, model_name: &str) {
        let Some((key, url)) = resolve_mouse_image(model_name) else {
            return;
        };
        if self.loaded.contains_key(key) || self.in_flight.contains(key) {
            return;
        }
        if let Some(&(until, attempts)) = self.retry_after.get(key)
            && (attempts >= MAX_RETRIES || Instant::now() < until)
        {
            return;
        }
        if let Some(img) = read_cached_png(key) {
            self.retry_after.remove(key);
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
                self.retry_after.remove(&key);
                self.loaded.insert(key, img);
                changed = true;
            } else {
                let attempts = self
                    .retry_after
                    .get(&key)
                    .map(|&(_, n)| n.saturating_add(1))
                    .unwrap_or(1);
                self.retry_after
                    .insert(key, (Instant::now() + RETRY_COOLDOWN, attempts));
            }
        }
        changed
    }

    /// Returns `true` if any previously failed image download is due for a retry.
    pub fn has_due_retry(&self) -> bool {
        let now = Instant::now();
        self.retry_after
            .values()
            .any(|&(until, attempts)| attempts < MAX_RETRIES && now >= until)
    }

    /// Look up the already-cached `Arc<Image>` for `model_name`.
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

    #[test]
    fn defringe_removes_white_halo_on_dark_edge() {
        let mut img = RgbaImage::from_pixel(24, 24, image::Rgba([0, 0, 0, 0]));
        for y in 6..18 {
            for x in 6..18 {
                img.put_pixel(x, y, image::Rgba([24, 26, 30, 255]));
            }
        }
        for y in 6..18 {
            img.put_pixel(5, y, image::Rgba([240, 240, 240, 128]));
        }
        defringe_and_bleed_edges(&mut img);
        let edge = img.get_pixel(5, 12);
        assert!(
            edge[0] < 40 && edge[1] < 40 && edge[2] < 40,
            "edge RGB should match dark interior, got {edge:?}"
        );
        assert!(
            edge[3] > 0 && edge[3] < 200,
            "edge alpha should stay smooth, got {}",
            edge[3]
        );
    }
}
