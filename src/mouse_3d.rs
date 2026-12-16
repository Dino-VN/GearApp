//! Encrypted 3D mouse model loader, RAM-only decryptor, and pure-Rust studio
//! software rasterizer for GPUI.
//!
//! Security & anti-RE design:
//! - Encrypted `.gm3d.enc` assets on GitHub & in local disk cache (never plaintext on disk).
//! - Ed25519 signature verified BEFORE decryption (embedded public key only).
//! - XChaCha20-Poly1305 AEAD with BLAKE3 keyed KDF + versioned AAD (`key_id + slug`).
//! - Build-time obfuscated master key from CI secret (`build.rs` -> `$OUT_DIR/model_vault.rs`).
//! - Temporary plaintext buffer zeroized immediately after parsing (`Zeroizing`).
//! - Pure-Rust CPU rasterizer uploads only a flat 2D BGRA `RenderImage` to GPUI,
//!   so no 3D vertex/index buffers ever touch GPU VRAM.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use flate2::read::DeflateDecoder;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use zeroize::Zeroizing;

mod vault {
    include!(concat!(env!("OUT_DIR"), "/model_vault.rs"));
}

const GM3D_MAGIC: &[u8; 4] = b"GM3D";
const GM3D_FORMAT_VER: u8 = 1;
const MAX_ENVELOPE_BYTES: usize = 2 * 1024 * 1024;
const MAX_VERTICES: usize = 65_535;
const MAX_TRIANGLES: usize = 120_000;

pub const PART_BOTTOM_BASE: u8 = 0;
#[allow(dead_code)]
pub const PART_TOP_SHELL: u8 = 1;
pub const PART_SCROLL_WHEEL: u8 = 2;
pub const PART_LEFT_CLICK: u8 = 3;
pub const PART_RIGHT_CLICK: u8 = 4;
pub const PART_SIDE_FORWARD: u8 = 5;
pub const PART_SIDE_BACK: u8 = 6;

const GITHUB_MODEL_BASE: &str =
    "https://raw.githubusercontent.com/Dino-VN/GearApp/main/assets/models";

/// Map a connected mouse model name to its 3D `.gm3d.enc` slug (when available).
/// Models without a packed 3D asset return `None` and fall back seamlessly to 2D renders.
pub fn resolve_model_slug(model_name: &str) -> Option<&'static str> {
    let lower = model_name.to_ascii_lowercase();
    let is_v2 = lower.contains("2.0") || lower.contains("v2") || lower.contains("v3");
    if lower.contains("x1") && (is_v2 || lower.contains("extreme") || lower.contains("gt") || lower.contains("air")) {
        Some("x1-v2")
    } else {
        None
    }
}

/// Returns `true` if this build was compiled with a 3D model vault key.
pub fn is_3d_vault_available() -> bool {
    vault::stage_bias().is_some()
}

#[derive(Clone)]
pub struct MouseMesh3D {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub parts: Vec<u8>,
    pub indices: Vec<u32>,
    pub radius: f32,
}

#[derive(Clone)]
pub struct RenderedMouse3D {
    pub image: Arc<RenderImage>,
    /// Row-major `width * height` part ID buffer (`0xFF` = background).
    pub pick_map: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl RenderedMouse3D {
    /// Look up the 3D mouse part under normalized UV coordinates `(u, v)` in `[0.0, 1.0]`.
    pub fn pick_uv(&self, u: f32, v: f32) -> Option<u8> {
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        let x = ((u * self.width as f32) as u32).min(self.width.saturating_sub(1));
        let y = ((v * self.height as f32) as u32).min(self.height.saturating_sub(1));
        let p = *self.pick_map.get((y * self.width + x) as usize)?;
        (p != 0xFF).then_some(p)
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
                .join("mouse-models"),
        )
    }
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(
            PathBuf::from(local)
                .join("GearApp")
                .join("cache")
                .join("mouse-models"),
        )
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".cache")
                .join("gearapp")
                .join("mouse-models"),
        )
    }
}

fn disk_cache_path(slug: &str) -> Option<PathBuf> {
    Some(cache_dir()?.join(format!("{slug}.gm3d.enc")))
}

/// Also check local repo/bundle `assets/models/<slug>.gm3d.enc` for local dev & offline bundles.
fn local_asset_candidates(slug: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let rel = format!("assets/models/{slug}.gm3d.enc");
    out.push(PathBuf::from(&rel));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join(&rel));
            out.push(dir.join(format!("../Resources/models/{slug}.gm3d.enc")));
        }
    }
    out
}

fn derive_asset_key(master: &[u8; 32], key_id: u8, slug: &str) -> Zeroizing<[u8; 32]> {
    let mut input = Zeroizing::new(Vec::with_capacity(33 + slug.len()));
    input.extend_from_slice(master);
    input.push(key_id);
    input.extend_from_slice(slug.as_bytes());
    Zeroizing::new(blake3::derive_key("GearApp GM3D v1", &input))
}

fn build_aad(key_id: u8, slug: &str) -> Vec<u8> {
    let mut aad = Vec::with_capacity(16 + slug.len());
    aad.extend_from_slice(b"GM3D:v1:");
    aad.push(key_id);
    aad.push(b':');
    aad.extend_from_slice(slug.as_bytes());
    aad
}

fn decode_oct_normal(ox: i8, oy: i8) -> [f32; 3] {
    let mut x = (ox as f32 / 127.0).clamp(-1.0, 1.0);
    let mut y = (oy as f32 / 127.0).clamp(-1.0, 1.0);
    let z = 1.0 - x.abs() - y.abs();
    if z < 0.0 {
        let nx = (1.0 - y.abs()) * if x >= 0.0 { 1.0 } else { -1.0 };
        let ny = (1.0 - x.abs()) * if y >= 0.0 { 1.0 } else { -1.0 };
        x = nx;
        y = ny;
    }
    let len = (x * x + y * y + z * z).sqrt().max(1e-6);
    [x / len, y / len, z / len]
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u32> {
    let mut result = 0u32;
    let mut shift = 0u32;
    while *pos < buf.len() && shift < 35 {
        let b = buf[*pos];
        *pos += 1;
        result |= ((b & 0x7F) as u32) << shift;
        if (b & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

fn unzigzag(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

/// Verify Ed25519 signature, decrypt XChaCha20-Poly1305 strictly in RAM,
/// inflate & validate `.gm3d` payload, and zeroize intermediate plaintext buffers.
pub fn open_encrypted_model(envelope: &[u8], slug: &str) -> Option<Arc<MouseMesh3D>> {
    if envelope.len() < 94 + 16 || envelope.len() > MAX_ENVELOPE_BYTES {
        return None;
    }
    if &envelope[0..4] != GM3D_MAGIC || envelope[4] != GM3D_FORMAT_VER {
        return None;
    }
    let key_id = envelope[5];
    let nonce = &envelope[6..30];
    let sig_bytes: [u8; 64] = envelope[30..94].try_into().ok()?;
    let ciphertext = &envelope[94..];

    // 1. Verify publisher Ed25519 signature BEFORE decrypting or touching parser.
    let vk = VerifyingKey::from_bytes(&vault::VERIFY_PUB).ok()?;
    let sig = Signature::from_bytes(&sig_bytes);
    let mut sign_msg = Vec::with_capacity(30 + slug.len() + ciphertext.len());
    sign_msg.extend_from_slice(&envelope[0..30]);
    sign_msg.extend_from_slice(slug.as_bytes());
    sign_msg.extend_from_slice(ciphertext);
    vk.verify(&sign_msg, &sig).ok()?;

    // 2. Reconstruct build-time key in RAM, derive per-model subkey, decrypt.
    let master = Zeroizing::new(vault::stage_bias()?);
    let model_key = derive_asset_key(&master, key_id, slug);
    let cipher = XChaCha20Poly1305::new((&*model_key).into());
    let aad = build_aad(key_id, slug);
    let compressed = Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: &aad,
                },
            )
            .ok()?,
    );

    // 3. Inflate with strict output size bound.
    let mut raw = Zeroizing::new(Vec::new());
    DeflateDecoder::new(compressed.as_slice())
        .take(4 * 1024 * 1024)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() < 32 {
        return None;
    }

    // 4. Parse `.gm3d` header with strict vertex & triangle count limits.
    let vcount = u32::from_le_bytes(raw[0..4].try_into().ok()?) as usize;
    let tcount = u32::from_le_bytes(raw[4..8].try_into().ok()?) as usize;
    if vcount == 0 || vcount > MAX_VERTICES || tcount == 0 || tcount > MAX_TRIANGLES {
        return None;
    }

    let read_f32 = |off: usize| -> f32 {
        f32::from_le_bytes(raw[off..off + 4].try_into().unwrap())
    };
    let mn = [read_f32(8), read_f32(12), read_f32(16)];
    let mx = [read_f32(20), read_f32(24), read_f32(28)];
    let span = [
        (mx[0] - mn[0]).max(1e-5),
        (mx[1] - mn[1]).max(1e-5),
        (mx[2] - mn[2]).max(1e-5),
    ];

    let vert_bytes = vcount.checked_mul(9)?;
    let idx_start = 32usize.checked_add(vert_bytes)?;
    if idx_start > raw.len() {
        return None;
    }

    let mut positions = Vec::with_capacity(vcount);
    let mut normals = Vec::with_capacity(vcount);
    let mut parts = Vec::with_capacity(vcount);
    let mut max_r2 = 0.0f32;

    for i in 0..vcount {
        let off = 32 + i * 9;
        let qx = i16::from_le_bytes(raw[off..off + 2].try_into().ok()?) as f32;
        let qy = i16::from_le_bytes(raw[off + 2..off + 4].try_into().ok()?) as f32;
        let qz = i16::from_le_bytes(raw[off + 4..off + 6].try_into().ok()?) as f32;
        let px = mn[0] + ((qx + 32767.0) / 65534.0) * span[0];
        let py = mn[1] + ((qy + 32767.0) / 65534.0) * span[1];
        let pz = mn[2] + ((qz + 32767.0) / 65534.0) * span[2];
        max_r2 = max_r2.max(px * px + py * py + pz * pz);
        positions.push([px, py, pz]);
        normals.push(decode_oct_normal(raw[off + 6] as i8, raw[off + 7] as i8));
        parts.push(raw[off + 8].min(6));
    }

    let icount = tcount.checked_mul(3)?;
    let mut indices = Vec::with_capacity(icount);
    let mut pos = idx_start;
    let mut prev: i32 = 0;
    for _ in 0..icount {
        let delta = unzigzag(read_varint(&raw, &mut pos)?);
        let cur = prev.checked_add(delta)?;
        if cur < 0 || (cur as usize) >= vcount {
            return None;
        }
        indices.push(cur as u32);
        prev = cur;
    }

    Some(Arc::new(MouseMesh3D {
        positions,
        normals,
        parts,
        indices,
        radius: max_r2.sqrt().max(1.0),
    }))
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

    let mut resp = agent.get(url).header("User-Agent", "GearApp").call().ok()?;
    let mut bytes = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_ENVELOPE_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

fn fetch_with_curl(url: &str) -> Option<Vec<u8>> {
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
    if !output.status.success() || output.stdout.len() > MAX_ENVELOPE_BYTES {
        return None;
    }
    Some(output.stdout)
}

fn save_encrypted_cache(slug: &str, bytes: &[u8]) {
    if let Some(path) = disk_cache_path(slug) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("enc.tmp");
        if fs::write(&tmp, bytes).is_ok() {
            #[cfg(windows)]
            let _ = fs::remove_file(&path);
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::write(&path, bytes);
                let _ = fs::remove_file(&tmp);
            }
        }
    }
}

fn load_or_download_encrypted(slug: &str) -> Option<Arc<MouseMesh3D>> {
    // 1. Encrypted disk cache (never plaintext!)
    if let Some(path) = disk_cache_path(slug)
        && let Ok(bytes) = fs::read(&path)
        && let Some(mesh) = open_encrypted_model(&bytes, slug)
    {
        return Some(mesh);
    }

    // 2. Local bundled/repo encrypted file (for local testing & offline installs)
    for cand in local_asset_candidates(slug) {
        if let Ok(bytes) = fs::read(&cand)
            && let Some(mesh) = open_encrypted_model(&bytes, slug)
        {
            save_encrypted_cache(slug, &bytes);
            return Some(mesh);
        }
    }

    // 3. Download encrypted `.gm3d.enc` from GitHub, verify+decrypt in RAM, cache encrypted blob.
    let url = format!("{GITHUB_MODEL_BASE}/{slug}.gm3d.enc");
    let bytes = fetch_with_ureq(&url).or_else(|| fetch_with_curl(&url))?;
    let mesh = open_encrypted_model(&bytes, slug)?;
    save_encrypted_cache(slug, &bytes);
    Some(mesh)
}

const RETRY_COOLDOWN: Duration = Duration::from_secs(15);
const MAX_RETRIES: u8 = 3;

pub struct MouseModelCache {
    loaded: HashMap<String, Arc<MouseMesh3D>>,
    in_flight: HashSet<String>,
    retry_after: HashMap<String, (Instant, u8)>,
    tx: Sender<(String, Option<Arc<MouseMesh3D>>)>,
    rx: Receiver<(String, Option<Arc<MouseMesh3D>>)>,
}

impl MouseModelCache {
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

    pub fn reset_failures(&mut self) {
        self.retry_after.clear();
    }

    pub fn ensure(&mut self, model_name: &str) {
        if !is_3d_vault_available() {
            return;
        }
        let Some(slug) = resolve_model_slug(model_name) else {
            return;
        };
        if self.loaded.contains_key(slug) || self.in_flight.contains(slug) {
            return;
        }
        if let Some(&(until, attempts)) = self.retry_after.get(slug)
            && (attempts >= MAX_RETRIES || Instant::now() < until)
        {
            return;
        }

        let slug_owned = slug.to_string();
        self.in_flight.insert(slug_owned.clone());
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name(format!("gearapp-3d-{slug}"))
            .spawn(move || {
                let res = load_or_download_encrypted(&slug_owned);
                let _ = tx.send((slug_owned, res));
            })
            .ok();
    }

    pub fn drain_completed(&mut self) -> bool {
        let mut changed = false;
        while let Ok((slug, res)) = self.rx.try_recv() {
            self.in_flight.remove(&slug);
            if let Some(mesh) = res {
                self.retry_after.remove(&slug);
                self.loaded.insert(slug, mesh);
                changed = true;
            } else {
                let attempts = self
                    .retry_after
                    .get(&slug)
                    .map(|&(_, n)| n.saturating_add(1))
                    .unwrap_or(1);
                self.retry_after
                    .insert(slug, (Instant::now() + RETRY_COOLDOWN, attempts));
            }
        }
        changed
    }

    pub fn has_due_retry(&self) -> bool {
        let now = Instant::now();
        self.retry_after
            .values()
            .any(|&(until, attempts)| attempts < MAX_RETRIES && now >= until)
    }

    pub fn get(&self, model_name: &str) -> Option<Arc<MouseMesh3D>> {
        let slug = resolve_model_slug(model_name)?;
        self.loaded.get(slug).cloned()
    }
}

// ── Studio-Grade Pure-Rust 3D Software Rasterizer ────────────────────────────

#[inline]
fn hex_to_rgb_f32(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    ]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt().max(1e-6);
    [v[0] / l, v[1] / l, v[2] / l]
}

#[inline]
fn rotate_yx(v: [f32; 3], cy: f32, sy: f32, cp: f32, sp: f32) -> [f32; 3] {
    // Rotate around Y (yaw), then around X (pitch)
    let x1 = v[0] * cy + v[2] * sy;
    let y1 = v[1];
    let z1 = -v[0] * sy + v[2] * cy;

    let x2 = x1;
    let y2 = y1 * cp - z1 * sp;
    let z2 = y1 * sp + z1 * cp;
    [x2, y2, z2]
}

#[inline]
fn shade_part(
    part: u8,
    n: [f32; 3],
    top_rgb: [f32; 3],
    hovered_part: Option<u8>,
    pressed_mask: u8,
) -> [f32; 3] {
    let is_hovered = hovered_part == Some(part);
    let is_pressed = match part {
        PART_LEFT_CLICK => (pressed_mask & (1 << 0)) != 0,
        PART_RIGHT_CLICK => (pressed_mask & (1 << 1)) != 0,
        PART_SCROLL_WHEEL => (pressed_mask & (1 << 2)) != 0,
        PART_SIDE_BACK => (pressed_mask & (1 << 3)) != 0,
        PART_SIDE_FORWARD => (pressed_mask & (1 << 4)) != 0,
        _ => false,
    };

    // Base albedo & specular profile per material zone.
    let top_luma = 0.299 * top_rgb[0] + 0.587 * top_rgb[1] + 0.114 * top_rgb[2];
    let (mut base, spec_strength, shininess, rim_boost) = match part {
        PART_BOTTOM_BASE => ([0.075, 0.082, 0.100], 0.18, 22.0, 0.20),
        PART_SCROLL_WHEEL => ([0.135, 0.148, 0.175], 0.42, 42.0, 0.35),
        PART_SIDE_FORWARD | PART_SIDE_BACK => {
            // Side thumb buttons match the shell colorway with a subtle glossy machined accent.
            let accent = if top_luma > 0.72 {
                [top_rgb[0] * 0.74, top_rgb[1] * 0.74, top_rgb[2] * 0.76]
            } else if top_luma < 0.18 {
                [0.14, 0.155, 0.185]
            } else {
                [top_rgb[0] * 0.85, top_rgb[1] * 0.85, top_rgb[2] * 0.85]
            };
            (accent, 0.45, 48.0, 0.32)
        }
        _ => {
            // TopShell / LeftClick / RightClick take the selected colorway!
            // Keep bright whites softly sculpted (never clipped flat) and lift matte black
            // slightly so studio contours read crisply against dark surfaces.
            let calibrated = if top_luma > 0.72 {
                [top_rgb[0] * 0.78, top_rgb[1] * 0.78, top_rgb[2] * 0.80]
            } else if top_luma < 0.18 {
                [
                    (top_rgb[0] * 1.12 + 0.032).min(1.0),
                    (top_rgb[1] * 1.12 + 0.035).min(1.0),
                    (top_rgb[2] * 1.15 + 0.042).min(1.0),
                ]
            } else {
                [top_rgb[0] * 0.92, top_rgb[1] * 0.92, top_rgb[2] * 0.92]
            };
            let spec = if top_luma > 0.72 { 0.20 } else { 0.36 };
            let shin = if top_luma > 0.72 { 28.0 } else { 36.0 };
            (calibrated, spec, shin, if top_luma > 0.72 { 0.16 } else { 0.34 })
        }
    };

    // Luminous electric-blue highlight when interactive button is hovered or pressed!
    let mut emissive = [0.0f32; 3];
    if is_pressed {
        base = [
            base[0] * 0.35 + 0.23 * 0.65,
            base[1] * 0.35 + 0.58 * 0.65,
            base[2] * 0.35 + 1.00 * 0.65,
        ];
        emissive = [0.12, 0.32, 0.62];
    } else if is_hovered {
        base = [
            base[0] * 0.62 + 0.23 * 0.38,
            base[1] * 0.62 + 0.55 * 0.38,
            base[2] * 0.62 + 0.98 * 0.38,
        ];
        emissive = [0.05, 0.14, 0.30];
    }

    // 3-point studio lighting in view space (+Z points toward camera)
    let key_l = normalize3([-0.42, 0.76, 0.50]);
    let fill_l = normalize3([0.68, 0.25, 0.68]);
    let rim_l = normalize3([0.05, 0.62, -0.78]);
    let view = [0.0, 0.0, 1.0];

    let ndl_key = dot3(n, key_l).max(0.0);
    let ndl_fill = dot3(n, fill_l).max(0.0);
    let ndl_rim = dot3(n, rim_l).max(0.0);

    // Soft hemisphere ambient + subtle lower-shell occlusion
    let hemi = (n[1] * 0.5 + 0.5).clamp(0.0, 1.0);
    let amb = 0.20 + 0.22 * hemi;

    // Blinn-Phong specular from key & fill
    let h_key = normalize3([key_l[0] + view[0], key_l[1] + view[1], key_l[2] + view[2]]);
    let spec_key = dot3(n, h_key).max(0.0).powf(shininess) * spec_strength;

    let h_fill = normalize3([fill_l[0] + view[0], fill_l[1] + view[1], fill_l[2] + view[2]]);
    let spec_fill = dot3(n, h_fill).max(0.0).powf(shininess * 0.65) * (spec_strength * 0.38);

    // Fresnel studio rim light so even matte-black mice gleam sharply against dark cards
    let fresnel = (1.0 - dot3(n, view).clamp(0.0, 1.0)).powf(2.6) * rim_boost;

    let diff_r = amb + 0.78 * ndl_key + 0.28 * ndl_fill;
    let diff_g = amb + 0.78 * ndl_key + 0.29 * ndl_fill;
    let diff_b = amb * 1.04 + 0.76 * ndl_key + 0.34 * ndl_fill;

    let spec = spec_key + spec_fill;
    let rim = fresnel * (0.55 + 0.45 * hemi) + ndl_rim * 0.08;

    let r_raw = base[0] * diff_r + spec + rim * 0.85 + emissive[0];
    let g_raw = base[1] * diff_g + spec + rim * 0.92 + emissive[1];
    let b_raw = base[2] * diff_b + spec * 1.04 + rim * 1.05 + emissive[2];
    // Gentle filmic shoulder so bright white shells preserve smooth sculpted highlights.
    let tone = |x: f32| (x / (1.0 + 0.22 * x.max(0.0))).clamp(0.0, 1.0);
    [tone(r_raw), tone(g_raw), tone(b_raw)]
}

/// Render `mesh` to a BGRA `gpui::RenderImage` + per-pixel `pick_map` for 3D button hit-testing.
/// `pressed_mask`: bit 0=Left, 1=Right, 2=Middle/Scroll, 3=Back, 4=Forward.
pub fn render_mouse_3d(
    mesh: &MouseMesh3D,
    yaw: f32,
    pitch: f32,
    top_color_hex: u32,
    hovered_part: Option<u8>,
    pressed_mask: u8,
    size: u32,
) -> RenderedMouse3D {
    let w = size as usize;
    let h = size as usize;
    let top_rgb = hex_to_rgb_f32(top_color_hex);

    let (cy, sy) = (yaw.cos(), yaw.sin());
    let (cp, sp) = (pitch.cos(), pitch.sin());

    let cam_dist = mesh.radius * 3.15;
    let focal = (size as f32) * 1.24;
    let cx = size as f32 * 0.5;
    let cy_scr = size as f32 * 0.5;

    // Transform & shade all vertices once per frame (Gouraud + smooth normals on 8k verts is <0.4ms!).
    let vlen = mesh.positions.len();
    let mut sx = vec![0.0f32; vlen];
    let mut sy_arr = vec![0.0f32; vlen];
    let mut sz = vec![0.0f32; vlen];
    let mut vcol = vec![[0.0f32; 3]; vlen];

    for i in 0..vlen {
        let vp = rotate_yx(mesh.positions[i], cy, sy, cp, sp);
        let vn = normalize3(rotate_yx(mesh.normals[i], cy, sy, cp, sp));
        let depth = (cam_dist - vp[2]).max(1.0);
        let inv_d = focal / depth;
        sx[i] = cx + vp[0] * inv_d;
        sy_arr[i] = cy_scr - vp[1] * inv_d;
        sz[i] = vp[2];
        vcol[i] = shade_part(mesh.parts[i], vn, top_rgb, hovered_part, pressed_mask);
    }

    let mut zbuf = vec![f32::NEG_INFINITY; w * h];
    let mut pick_map = vec![0xFFu8; w * h];
    // GPUI RenderImage expects premultiplied/straight BGRA8 (swap R & B).
    let mut bgra = vec![0u8; w * h * 4];

    for tri in mesh.indices.chunks_exact(3) {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;

        let (x0, y0, z0) = (sx[i0], sy_arr[i0], sz[i0]);
        let (x1, y1, z1) = (sx[i1], sy_arr[i1], sz[i1]);
        let (x2, y2, z2) = (sx[i2], sy_arr[i2], sz[i2]);

        // Screen-space signed area (backface culling).
        let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
        if area.abs() < 0.05 {
            continue;
        }
        // Keep front faces (in screen coords with Y down, CCW world triangles have negative area).
        if area > 0.0 {
            continue;
        }
        let inv_area = 1.0 / area;

        let min_x = x0.min(x1).min(x2).floor().max(0.0) as usize;
        let max_x = x0.max(x1).max(x2).ceil().min((w - 1) as f32) as usize;
        let min_y = y0.min(y1).min(y2).floor().max(0.0) as usize;
        let max_y = y0.max(y1).max(y2).ceil().min((h - 1) as f32) as usize;
        if min_x > max_x || min_y > max_y {
            continue;
        }

        let c0 = vcol[i0];
        let c1 = vcol[i1];
        let c2 = vcol[i2];
        // Pick majority part ID of the triangle (preferring interactive buttons/wheel).
        let p0 = mesh.parts[i0];
        let p1 = mesh.parts[i1];
        let p2 = mesh.parts[i2];
        let tri_part = if p0 == p1 || p0 == p2 {
            p0
        } else if p1 == p2 {
            p1
        } else {
            p0.max(p1).max(p2)
        };

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let row = py * w;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let w0 = ((x1 - fx) * (y2 - fy) - (y1 - fy) * (x2 - fx)) * inv_area;
                let w1 = ((x2 - fx) * (y0 - fy) - (y2 - fy) * (x0 - fx)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * z0 + w1 * z1 + w2 * z2;
                let idx = row + px;
                if z > zbuf[idx] {
                    zbuf[idx] = z;
                    pick_map[idx] = tri_part;
                    let r = ((w0 * c0[0] + w1 * c1[0] + w2 * c2[0]) * 255.0)
                        .clamp(0.0, 255.0) as u8;
                    let g = ((w0 * c0[1] + w1 * c1[1] + w2 * c2[1]) * 255.0)
                        .clamp(0.0, 255.0) as u8;
                    let b = ((w0 * c0[2] + w1 * c1[2] + w2 * c2[2]) * 255.0)
                        .clamp(0.0, 255.0) as u8;
                    let off = idx * 4;
                    // BGRA byte order for GPUI RenderImage
                    bgra[off] = b;
                    bgra[off + 1] = g;
                    bgra[off + 2] = r;
                    bgra[off + 3] = 255;
                }
            }
        }
    }

    // Subtle 1-pixel edge anti-aliasing pass on silhouette boundary for silky smooth contour!
    let mut alpha_edge = vec![0u8; w * h];
    for y in 1..(h - 1) {
        for x in 1..(w - 1) {
            let idx = y * w + x;
            if pick_map[idx] != 0xFF {
                let mut empty_n = 0u8;
                if pick_map[idx - 1] == 0xFF { empty_n += 1; }
                if pick_map[idx + 1] == 0xFF { empty_n += 1; }
                if pick_map[idx - w] == 0xFF { empty_n += 1; }
                if pick_map[idx + w] == 0xFF { empty_n += 1; }
                if empty_n > 0 {
                    alpha_edge[idx] = match empty_n {
                        1 => 210,
                        2 => 155,
                        _ => 95,
                    };
                }
            }
        }
    }
    for (idx, &ea) in alpha_edge.iter().enumerate() {
        if ea > 0 {
            bgra[idx * 4 + 3] = ea;
        }
    }

    let img_buf = RgbaImage::from_raw(size, size, bgra).expect("valid BGRA dimensions");
    let render_img = Arc::new(RenderImage::new([Frame::new(img_buf)]));

    RenderedMouse3D {
        image: render_img,
        pick_map,
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_x1_v2_model_verifies_decrypts_and_renders() {
        if !is_3d_vault_available() {
            // Open-source builds without secret key gracefully skip 3D decryption.
            return;
        }
        let path = PathBuf::from("assets/models/x1-v2.gm3d.enc");
        if !path.exists() {
            return;
        }
        let bytes = fs::read(&path).expect("read encrypted model");
        let mesh = open_encrypted_model(&bytes, "x1-v2").expect("verify & decrypt x1-v2");
        assert!(mesh.positions.len() > 1000);
        assert!(mesh.indices.len() / 3 > 1000);

        // Tampering with a single byte must fail signature verification!
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(open_encrypted_model(&tampered, "x1-v2").is_none());

        // Swapping model slug must fail Ed25519 + AEAD AAD verification!
        assert!(open_encrypted_model(&bytes, "a9").is_none());

        let t0 = Instant::now();
        let rendered = render_mouse_3d(&mesh, -0.45, 0.58, 0xeceef2, Some(PART_SIDE_FORWARD), 0, 320);
        let ms = t0.elapsed().as_millis();
        let lit_pixels = rendered.pick_map.iter().filter(|&&p| p != 0xFF).count();
        assert!(
            lit_pixels > 5000,
            "rendered mouse should cover >5000 pixels, got {lit_pixels} ({ms}ms)"
        );

        if std::env::var("GEARAPP_DUMP_3D_SHEET").is_ok() {
            let cell = 280u32;
            let mut sheet = RgbaImage::from_pixel(cell * 3, cell * 2, image::Rgba([18, 21, 27, 255]));
            let views: [(f32, f32, u32, Option<u8>, u8); 6] = [
                (-0.46, 0.56, 0x1e222b, None, 0),
                (-0.46, 0.56, 0xeceef2, None, 0),
                (0.55, 0.48, 0x93322c, None, 0),
                (-0.55, -0.52, 0xe66b2d, None, 0),
                (-0.35, 0.85, 0x1e222b, Some(PART_SIDE_FORWARD), 1 << 4),
                (-0.30, 0.72, 0xeceef2, Some(PART_LEFT_CLICK), 1 << 0),
            ];
            for (idx, &(yaw, pitch, col, hov, pmask)) in views.iter().enumerate() {
                let r = render_mouse_3d(&mesh, yaw, pitch, col, hov, pmask, cell);
                let gx = (idx as u32 % 3) * cell;
                let gy = (idx as u32 / 3) * cell;
                let src = r.image.as_bytes(0).unwrap();
                for y in 0..cell {
                    for x in 0..cell {
                        let off = ((y * cell + x) * 4) as usize;
                        // Convert BGRA -> RGBA and alpha-blend over dark card (#12151B)
                        let b = src[off] as f32;
                        let g = src[off + 1] as f32;
                        let red = src[off + 2] as f32;
                        let a = src[off + 3] as f32 / 255.0;
                        let bg = sheet.get_pixel(gx + x, gy + y);
                        let out_r = (red * a + bg[0] as f32 * (1.0 - a)) as u8;
                        let out_g = (g * a + bg[1] as f32 * (1.0 - a)) as u8;
                        let out_b = (b * a + bg[2] as f32 * (1.0 - a)) as u8;
                        sheet.put_pixel(gx + x, gy + y, image::Rgba([out_r, out_g, out_b, 255]));
                    }
                }
            }
            sheet.save("/tmp/x1-v2-3d-sheet.png").expect("save 3d sheet");
        }
    }
}
