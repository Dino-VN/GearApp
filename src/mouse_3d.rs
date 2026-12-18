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

#[path = "mouse_parts.rs"]
mod mouse_parts;
pub use mouse_parts::*;

// These meshes point toward +Z. Face the wheel away from the viewer, keeping
// the thumb buttons visible in the three-quarter and side views.
pub const THREE_QUARTER: (f32, f32) = (0.66 - std::f32::consts::PI, 0.81);
pub const TOP: (f32, f32) = (std::f32::consts::PI, std::f32::consts::FRAC_PI_2);
pub const SIDE: (f32, f32) = (-std::f32::consts::FRAC_PI_2, 0.08);

const GITHUB_MODEL_BASE: &str =
    "https://raw.githubusercontent.com/Dino-VN/GearApp/main/assets/models";

/// Map a connected mouse model name to its 3D `.gm3d.enc` slug (when available).
/// Models without a packed 3D asset return `None` and fall back seamlessly to 2D renders.
pub fn resolve_model_slug(model_name: &str) -> Option<&'static str> {
    let lower = model_name.to_ascii_lowercase();
    let has = |token: &str| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == token)
    };
    if has("a9") {
        Some("a9")
    } else if has("f1") || has("f1s") {
        Some(if has("v3") || lower.contains("3.0") {
            "f1-v3"
        } else {
            "f1"
        })
    } else if has("r1") || has("r1s") || has("r1se") {
        Some("r1")
    } else if has("x1") || has("x1e") {
        // The original x1-v2 asset was packed from the Ultra Max scan.
        if lower.contains("ultra max") || has("ultramax") {
            Some("x1-v2")
        } else if lower.contains("2.0") || ["v2", "v3", "gt", "air"].iter().any(|token| has(token))
        {
            Some("x1-v2-standard")
        } else {
            Some("x1")
        }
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
    pub indices: Vec<u32>,
    pub radius: f32,
    /// Conversion from centered model coordinates to reference millimetres.
    scale: [f32; 3],
    shape: Shape,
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
    Some(cache_dir()?.join(format!("{slug}-v2.gm3d.enc")))
}

/// Also check local repo/bundle `assets/models/<slug>.gm3d.enc` for local dev & offline bundles.
fn local_asset_candidates(slug: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let rel = format!("assets/models/{slug}.gm3d.enc");
    out.push(PathBuf::from(&rel));
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join(&rel));
        out.push(dir.join(format!("../Resources/models/{slug}.gm3d.enc")));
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

    let read_f32 =
        |off: usize| -> f32 { f32::from_le_bytes(raw[off..off + 4].try_into().unwrap()) };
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
        // Byte 8 is the v1 vertex part hint. Resolve parts per sample instead.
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
        indices,
        radius: max_r2.sqrt().max(1.0),
        scale: reference_scale(mn, mx),
        shape: Shape::from_slug(slug)?,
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

fn load_local_encrypted(slug: &str) -> Option<Arc<MouseMesh3D>> {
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
    None
}

fn load_or_download_encrypted(slug: &str) -> Option<Arc<MouseMesh3D>> {
    if let Some(mesh) = load_local_encrypted(slug) {
        return Some(mesh);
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

        if let Some(mesh) = load_local_encrypted(slug) {
            self.retry_after.remove(slug);
            self.loaded.insert(slug.to_string(), mesh);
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

#[derive(Clone, Copy)]
struct Finish {
    diffuse: [f32; 3],
    reflection: [f32; 3],
    roughness: f32,
}

impl Finish {
    fn new(color: u32, roughness: f32, specular: f32, metal: f32) -> Self {
        // Work in approximately linear light (gamma 2), including the tinted
        // reflection from brushed finishes. Decode swatches once per frame.
        let diffuse = hex_to_rgb_f32(color).map(|c| c * c);
        let reflection = diffuse.map(|c| specular + c * metal);
        Self {
            diffuse,
            reflection,
            roughness,
        }
    }

    fn palette(shape: Shape, color: u32, hover: Option<u8>, pressed: u8) -> [Self; 7] {
        use crate::mouse_images::{paint, x1};
        let shell = match color {
            x1::BLACK => Self::new(color, 0.48, 0.024, 0.0),
            x1::WHITE => Self::new(color, 0.65, 0.095, 0.0),
            x1::RED | x1::PURPLE | x1::V1_RED | x1::V1_PURPLE => {
                Self::new(color, 0.52, 0.047, 1.42)
            }
            x1::SILVER => Self::new(color, 0.56, 0.10, 0.81),
            _ => Self::new(color, 0.64, 0.043, 0.0),
        };
        let mut finishes = [shell; 7];
        finishes[PART_BOTTOM_BASE as usize] = Self::new(0x151515, 0.66, 0.016, 0.0);
        finishes[PART_SCROLL_WHEEL as usize] = Self::new(0x141414, 0.55, 0.032, 0.0);
        // Match the shell unless the product view shows separate button trim.
        // Apply interaction colors afterwards, so releasing restores the finish.
        let thumb = match (shape, color) {
            (Shape::A9, paint::A9_BLACK_GOLD | paint::A9_WHITE_GOLD) => {
                Self::new(0xc5ac69, 0.49, 0.10, 0.64)
            }
            (Shape::A9, paint::A9_SPRIGATITO) => Self::new(0x89bb65, 0.6, 0.04, 0.0),
            (Shape::A9, x1::WHITE | paint::A9_ORANGE)
            | (Shape::F1, x1::WHITE | paint::F1_BLUE | paint::F1_LEV)
            | (
                Shape::R1,
                x1::WHITE | paint::R1_ORANGE | paint::R1_PURPLE | paint::R1_PINK | paint::R1_YELLOW,
            )
            | (Shape::X1, x1::WHITE | x1::SILVER | x1::ORANGE | x1::V1_RED | x1::V1_PURPLE) => {
                Self::new(0x202020, 0.52, 0.043, 0.0)
            }
            (Shape::X1, x1::RED) => Self::new(0x371414, 0.52, 0.04, 0.12),
            (Shape::X1, x1::PURPLE) => Self::new(0x241c32, 0.52, 0.04, 0.12),
            _ => shell,
        };
        finishes[PART_SIDE_FORWARD as usize] = thumb;
        finishes[PART_SIDE_BACK as usize] = thumb;
        for (bit, id) in [
            PART_LEFT_CLICK,
            PART_RIGHT_CLICK,
            PART_SCROLL_WHEEL,
            PART_SIDE_BACK,
            PART_SIDE_FORWARD,
        ]
        .into_iter()
        .enumerate()
        {
            let f = &mut finishes[id as usize];
            if pressed & (1 << bit) != 0 {
                *f = Self::new(0xfc7c5e, 0.56, 0.14, 0.0);
            } else if hover == Some(id) {
                let coral = Self::new(0xff9478, 0.58, 0.1, 0.0);
                for (c, b) in f.diffuse.iter_mut().zip(coral.diffuse) {
                    *c = 0.45 * *c + 0.55 * b;
                }
            }
        }
        finishes
    }

    #[inline]
    fn shade(self, n: [f32; 3], v: [f32; 3], ao: f32) -> [f32; 3] {
        let nv = dot3(n, v).clamp(0.0, 1.0);
        let a2 = self.roughness.powi(4);
        // Peak-normalized GGX lobes for a large overhead key and side fill.
        // Fold source size into roughness and intensity into the material.
        let light = |l| {
            let nl = dot3(n, l).max(0.0);
            let nh2 = ((nl + nv).powi(2) / (2.0 + 2.0 * dot3(l, v))).min(1.0);
            let d = a2 / (1.0 + (a2 - 1.0) * nh2);
            (nl, nl * d * d)
        };
        let (key, ks) = light([-0.56, 0.76, 0.33]);
        let (fill, fs) = light([0.86, 0.32, 0.395]);
        let diffuse = 0.33 + 0.12 * n[1] + 0.54 * key + 0.25 * fill;
        let rx = 2.0 * nv * n[0] - v[0];
        let ry = 2.0 * nv * n[1] - v[1];
        let strip = (1.0 - 7.5 * (rx.abs() - 0.88).powi(2)).max(0.0).powi(3);
        let spec = ks + 0.94 * fs + 0.32 * strip * (0.6 + 0.4 * ry);
        let rim = (1.0 - nv).powi(5) * (0.045 + 0.19 * (0.5 + 0.5 * n[1]));
        std::array::from_fn(|i| {
            let c = (self.diffuse[i] * diffuse + self.reflection[i] * spec + rim) * ao;
            // Soft shoulder keeps the brightest white and metallic panels sculpted.
            if c > 0.79 {
                1.0 - 0.0441 / (c - 0.58)
            } else {
                c
            }
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    depth: f32,
    rgb: [f32; 3],
    part: u8,
}

/// Render to straight-alpha BGRA and a matching per-pixel button pick map.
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
    let materials = Finish::palette(mesh.shape, top_color_hex, hovered_part, pressed_mask);
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let rotate = |v| rotate_yx(v, cy, sy, cp, sp);
    let dist = mesh.radius * 3.95;
    let focal = size as f32 * 1.79;
    let center = size as f32 * 0.5;
    let projected: Vec<_> = mesh
        .positions
        .iter()
        .map(|&p| {
            let [x, y, z] = rotate(p);
            let q = focal / (dist - z);
            [center + x * q, center - y * q, q]
        })
        .collect();

    // Two staggered samples per pixel cover silhouettes and internal seams.
    // Each row of the sample grid has one point per pixel, alternating X phase.
    let mut samples = vec![Sample::default(); 2 * w * w];
    for tri in mesh.indices.as_chunks::<3>().0 {
        let [i, j, k] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let [x0, y0, q0] = projected[i];
        let [x1, y1, q1] = projected[j];
        let [x2, y2, q2] = projected[k];
        let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
        if area >= -1e-6 {
            continue;
        }
        let inv = area.recip();
        let left = x0.min(x1).min(x2) as usize;
        let right = (x0.max(x1).max(x2).ceil() as usize).min(w);
        let top = (2.0 * y0.min(y1).min(y2)) as usize;
        let bottom = ((2.0 * y0.max(y1).max(y2)).ceil() as usize).min(w * 2);
        for row in top..bottom {
            let y = (row as f32 + 0.5) * 0.5;
            let offset = if row % 2 == 0 { 0.75 } else { 0.25 };
            for col in left..right {
                let x = col as f32 + offset;
                let a = ((x1 - x) * (y2 - y) - (y1 - y) * (x2 - x)) * inv;
                let b = ((x2 - x) * (y0 - y) - (y2 - y) * (x0 - x)) * inv;
                let c = 1.0 - a - b;
                if a.min(b).min(c) < -1e-5 {
                    continue;
                }
                let sample = &mut samples[row * w + col];
                let (a, b, c) = (a * q0, b * q1, c * q2);
                let depth = a + b + c;
                if depth <= sample.depth {
                    continue;
                }
                // Perspective-correct interpolation keeps a constant object-space
                // height perfectly level even across long oblique triangles.
                let inv_depth = depth.recip();
                let interpolate = |values: &[[f32; 3]]| -> [f32; 3] {
                    std::array::from_fn(|axis| {
                        (a * values[i][axis] + b * values[j][axis] + c * values[k][axis])
                            * inv_depth
                    })
                };
                let p = reference_point(interpolate(&mesh.positions), mesh.scale);
                let n = normalize3(interpolate(&mesh.normals));
                let (part, ao) = mesh.shape.surface(p, n);
                let v = normalize3([center - x, y - center, focal]);
                *sample = Sample {
                    depth,
                    part,
                    rgb: materials[part as usize].shade(rotate(n), v, ao),
                };
            }
        }
    }

    let mut pick_map = vec![0xff; w * w];
    let mut bgra = vec![0; 4 * w * w];
    for y in 0..w {
        for x in 0..w {
            let idx = y * w + x;
            let a = samples[2 * y * w + x];
            let b = samples[2 * y * w + x + w];
            if a.depth == 0.0 && b.depth == 0.0 {
                continue;
            }
            let full = a.depth > 0.0 && b.depth > 0.0;
            let scale = if full { 0.5 } else { 1.0 };
            pick_map[idx] = if a.depth >= b.depth { a.part } else { b.part };
            for ch in 0..3 {
                bgra[4 * idx + 2 - ch] =
                    (((a.rgb[ch] + b.rgb[ch]) * scale).sqrt() * 255.0 + 0.5) as u8;
            }
            bgra[4 * idx + 3] = if full { 255 } else { 128 };
        }
    }
    let img_buf = RgbaImage::from_raw(size, size, bgra).expect("valid BGRA dimensions");
    RenderedMouse3D {
        image: Arc::new(RenderImage::new([Frame::new(img_buf)])),
        pick_map,
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mouse_images::x1;

    #[test]
    fn black_is_neutral_and_fixed_parts_ignore_shell_paint() {
        let black = Finish::palette(Shape::X1, x1::BLACK, None, 0);
        let white = Finish::palette(Shape::X1, x1::WHITE, None, 0);
        let view = [0.0, 0.0, 1.0];
        let [r, g, b] = black[PART_TOP_SHELL as usize].shade(view, view, 1.0);
        assert_eq!(r, g);
        assert_eq!(g, b);
        assert!(r.sqrt() * 255.0 < 24.0);
        let paint = black[PART_TOP_SHELL as usize];
        assert_eq!(paint.diffuse, black[PART_SCROLL_WHEEL as usize].diffuse);
        let base = black[PART_BOTTOM_BASE as usize];
        assert!((paint.diffuse[0].sqrt() - base.diffuse[0].sqrt()).abs() < 2.0 / 255.0);
        for part in [PART_BOTTOM_BASE, PART_SCROLL_WHEEL] {
            let i = part as usize;
            assert_eq!(
                black[i].shade(view, view, 1.0),
                white[i].shade(view, view, 1.0)
            );
        }
    }

    #[test]
    fn thumb_buttons_follow_colorway_and_press_independently() {
        for (name, variant, matching) in [
            ("ATK A9", "scarlet", true),
            ("ATK A9", "green", true),
            ("ATK A9 MAG", "rose-red", true),
            ("ATK A9", "orange", false),
            ("ATK A9 Wireless Charging", "white-gold", false),
            ("ATK F1 V3", "green", true),
            ("ATK F1 Ultimate", "pink", true),
            ("ATK F1 Ultimate", "blue", false),
            ("ATK X1 2.0", "metal-red", false),
            ("VXE R1", "purple", false),
            ("VXE R1", "black", true),
        ] {
            let color = crate::mouse_images::resolve_variant(name, Some(variant))
                .unwrap()
                .1;
            assert_eq!(color.id, variant);
            let shape = Shape::from_slug(resolve_model_slug(name).unwrap()).unwrap();
            let normal = Finish::palette(shape, color.swatch, None, 0);
            let pressed = Finish::palette(shape, color.swatch, None, 1 << 4);
            let back = PART_SIDE_BACK as usize;
            let forward = PART_SIDE_FORWARD as usize;
            assert_eq!(normal[back].diffuse, normal[forward].diffuse);
            assert_eq!(
                normal[back].diffuse == normal[PART_TOP_SHELL as usize].diffuse,
                matching,
                "{name} {variant}"
            );
            assert_eq!(normal[back].diffuse, pressed[back].diffuse);
            assert_ne!(normal[forward].diffuse, pressed[forward].diffuse);
        }
    }

    const MODELS: [(&str, &str, &str); 7] = [
        ("ATK A9 Pro Max 2.0 NK", "a9", "scarlet"),
        ("ATK F1 Ultimate 2.0", "f1", "blue"),
        ("ATK F1 V3 ULTIMATE+", "f1-v3", "green"),
        ("VXE R1 PRO MAX", "r1", "purple"),
        ("ATK X1 PRO MAX", "x1", "metal-purple"),
        ("ATK X1 Ultimate 2.0", "x1-v2-standard", "metal-red"),
        ("ATK X1 Ultra Max 2.0", "x1-v2", "orange"),
    ];

    #[test]
    fn model_catalog_uses_matching_shapes_and_preserves_fallbacks() {
        for (name, slug, _) in MODELS {
            assert_eq!(resolve_model_slug(name), Some(slug));
            assert!(Shape::from_slug(slug).is_some());
            assert!(PathBuf::from(format!("assets/models/{slug}.gm3d.enc")).is_file());
            let black = crate::mouse_images::resolve_variant(name, Some("black"))
                .unwrap()
                .1;
            assert_eq!(black.swatch, x1::BLACK);
        }
        assert_eq!(resolve_model_slug("ATK Dragonfly F1 PRO"), Some("f1"));
        assert_eq!(resolve_model_slug("ATK Dragonfly F1S"), Some("f1"));
        assert_eq!(resolve_model_slug("VXE R1 SE+"), Some("r1"));
        assert_eq!(resolve_model_slug("VXE R1SE+"), Some("r1"));
        assert_eq!(resolve_model_slug("VXE R1S+"), Some("r1"));
        assert_eq!(resolve_model_slug("ATK X1E"), Some("x1"));
        assert_eq!(resolve_model_slug("ATK X1 EXTREME"), Some("x1"));
        assert_eq!(
            resolve_model_slug("ATK X1 EXTREME 2.0"),
            Some("x1-v2-standard")
        );
        assert_eq!(resolve_model_slug("ATK Z1"), None);
        assert_eq!(resolve_model_slug("Other R10"), None);
    }

    #[test]
    fn encrypted_models_verify_decrypt_and_render() {
        if !is_3d_vault_available() {
            return;
        }
        let dump = std::env::var_os("GEARAPP_DUMP_3D_SHEET").is_some();
        let cell = 420;
        let mut gallery = dump.then(|| {
            RgbaImage::from_pixel(
                cell * 5,
                cell * MODELS.len() as u32,
                image::Rgba([18, 21, 27, 255]),
            )
        });
        for (row, (name, slug, color_id)) in MODELS.into_iter().enumerate() {
            let bytes = fs::read(format!("assets/models/{slug}.gm3d.enc")).unwrap();
            let mesh = open_encrypted_model(&bytes, slug).expect("verify and decrypt");
            assert!((24_000..=32_000).contains(&(mesh.indices.len() / 3)));
            assert!(open_encrypted_model(&bytes, "wrong-slug").is_none());
            let mut tampered = bytes;
            *tampered.last_mut().unwrap() ^= 1;
            assert!(open_encrypted_model(&tampered, slug).is_none());
            let rendered = render_mouse_3d(
                &mesh,
                THREE_QUARTER.0,
                THREE_QUARTER.1,
                x1::WHITE,
                None,
                0,
                320,
            );
            let mut wheel = (0, 0, 0);
            for (i, &part) in rendered.pick_map.iter().enumerate() {
                if part == PART_SCROLL_WHEEL {
                    wheel.0 += i % 320;
                    wheel.1 += i / 320;
                    wheel.2 += 1;
                }
            }
            assert!(
                wheel.0 < 160 * wheel.2 && wheel.1 < 160 * wheel.2,
                "{slug}: default view should put the wheel in the upper left"
            );
            assert!(rendered.pick_map.iter().filter(|&&p| p != 0xff).count() > 5000);
            for part in [
                PART_LEFT_CLICK,
                PART_RIGHT_CLICK,
                PART_SCROLL_WHEEL,
                PART_SIDE_BACK,
                PART_SIDE_FORWARD,
            ] {
                let count = rendered.pick_map.iter().filter(|&&p| p == part).count();
                assert!(
                    count > 12,
                    "{slug} missing pick target {part}, {count} pixels"
                );
            }
            assert!(
                rendered
                    .image
                    .as_bytes(0)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] == 128)
            );
            if let Some(sheet) = &mut gallery {
                let color = crate::mouse_images::resolve_variant(name, Some(color_id))
                    .unwrap()
                    .1
                    .swatch;
                for (col, (yaw, pitch, paint, mask)) in [
                    (THREE_QUARTER.0, THREE_QUARTER.1, x1::BLACK, 0),
                    (THREE_QUARTER.0, THREE_QUARTER.1, color, 0),
                    (-1.43, 0.17, color, 0),
                    (-1.43, 0.17, x1::WHITE, 24),
                    (-std::f32::consts::PI, 1.45, x1::WHITE, 5),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = render_mouse_3d(&mesh, yaw, pitch, paint, None, mask, cell);
                    composite(sheet, &r, col as u32, row as u32);
                }
                if slug == "x1-v2" {
                    dump_x1(&mesh);
                }
            }
            if std::env::var_os("GEARAPP_BENCH_3D").is_some() {
                benchmark(slug, &mesh);
            }
        }
        if let Some(sheet) = gallery {
            sheet.save("/tmp/gearapp-mice-3d.png").unwrap();
        }
    }

    fn benchmark(slug: &str, mesh: &MouseMesh3D) {
        let mut times = Vec::new();
        for i in 0..120 {
            let now = Instant::now();
            let frame = render_mouse_3d(
                mesh,
                i as f32 * std::f32::consts::TAU / 120.0,
                0.76,
                x1::RED,
                None,
                0,
                480,
            );
            std::hint::black_box(frame);
            times.push(now.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{slug} 480px orbit mean {:.2} ms median {:.2} ms p95 {:.2} ms",
            times.iter().sum::<f64>() / 120.,
            times[60],
            times[113]
        );
    }
    fn dump_x1(mesh: &MouseMesh3D) {
        let cell = 540u32;
        let mut sheet = RgbaImage::from_pixel(cell * 3, cell * 3, image::Rgba([18, 21, 27, 255]));
        let views = [
            (THREE_QUARTER.0, THREE_QUARTER.1, x1::BLACK, None, 0),
            (THREE_QUARTER.0, THREE_QUARTER.1, x1::WHITE, None, 0),
            (THREE_QUARTER.0, THREE_QUARTER.1, x1::RED, None, 0),
            (THREE_QUARTER.0, THREE_QUARTER.1, x1::SILVER, None, 0),
            (THREE_QUARTER.0, THREE_QUARTER.1, x1::PURPLE, None, 0),
            (THREE_QUARTER.0, THREE_QUARTER.1, x1::ORANGE, None, 0),
            (-1.12, -0.24, x1::ORANGE, None, 0),
            (-1.36, 0.35, x1::BLACK, Some(PART_SIDE_BACK), 1 << 4),
            (
                -std::f32::consts::PI,
                1.45,
                x1::WHITE,
                Some(PART_LEFT_CLICK),
                1,
            ),
        ];
        for (idx, &(yaw, pitch, col, hov, pmask)) in views.iter().enumerate() {
            let r = render_mouse_3d(mesh, yaw, pitch, col, hov, pmask, cell);
            composite(&mut sheet, &r, idx as u32 % 3, idx as u32 / 3);
        }
        sheet
            .save("/tmp/x1-v2-3d-sheet.png")
            .expect("save 3d sheet");
    }

    fn composite(sheet: &mut RgbaImage, r: &RenderedMouse3D, col: u32, row: u32) {
        let cell = r.width;
        let (gx, gy) = (col * cell, row * cell);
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
}
