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

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use flate2::read::DeflateDecoder;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use zeroize::Zeroizing;

use super::fetch::{cache_dir, fetch_bytes, write_file_atomic};
use super::parts::{
    PART_BOTTOM_BASE, PART_COUNT, PART_DPI_DOWN, PART_DPI_UP, PART_LEFT_CLICK, PART_PROFILE_BTN,
    PART_RIGHT_CLICK, PART_SCROLL_WHEEL, PART_SIDE_BACK, PART_SIDE_FORWARD, PART_SNIPER, Shape,
    reference_point, reference_scale,
};

mod vault {
    include!(concat!(env!("OUT_DIR"), "/model_vault.rs"));
}

const GM3D_MAGIC: &[u8; 4] = b"GM3D";
const GM3D_FORMAT_VER: u8 = 1;
const MAX_ENVELOPE_BYTES: usize = 2 * 1024 * 1024;
const MAX_VERTICES: usize = 65_535;
const MAX_TRIANGLES: usize = 120_000;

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
    let compact: String = lower
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let has = |token: &str| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == token)
    };
    if compact.contains("g502") {
        if compact.contains("g502x") {
            Some("g502-x")
        } else {
            Some("g502-hero")
        }
    } else if has("a9") {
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

static NEXT_MESH_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct MouseMesh3D {
    mesh_id: u64,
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
    /// Row-major `width * height` part ID buffer (`0xFF` = background), shared via `Arc`.
    pub pick_map: Arc<[u8]>,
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

fn disk_cache_path(slug: &str) -> Option<PathBuf> {
    // Bump when a packed mesh's handedness or pick regions change. Keeping a
    // stale cached blob here would make a bundled model fix appear ineffective.
    Some(cache_dir("mouse-models")?.join(format!("{slug}-v4.gm3d.enc")))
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
        mesh_id: NEXT_MESH_ID.fetch_add(1, Ordering::Relaxed),
        positions,
        normals,
        indices,
        radius: max_r2.sqrt().max(1.0),
        scale: reference_scale(mn, mx),
        shape: Shape::from_slug(slug)?,
    }))
}

fn save_encrypted_cache(slug: &str, bytes: &[u8]) {
    if let Some(path) = disk_cache_path(slug) {
        write_file_atomic(&path, bytes);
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
    let bytes = fetch_bytes(&url, None, MAX_ENVELOPE_BYTES, |b| {
        b.len() >= 94 + 16 && &b[0..4] == GM3D_MAGIC && b[4] == GM3D_FORMAT_VER
    })?;
    let mesh = open_encrypted_model(&bytes, slug)?;
    save_encrypted_cache(slug, &bytes);
    Some(mesh)
}

const RETRY_COOLDOWN: Duration = Duration::from_secs(15);
const MAX_RETRIES: u8 = 3;
const MAX_CACHED_MODELS: usize = 4;

pub struct MouseModelCache {
    loaded: HashMap<String, (Arc<MouseMesh3D>, u64)>,
    access_seq: u64,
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
            access_seq: 0,
            in_flight: HashSet::new(),
            retry_after: HashMap::new(),
            tx,
            rx,
        }
    }

    pub fn reset_failures(&mut self) {
        self.retry_after.clear();
    }

    pub fn clear_for_tray(&mut self) {
        self.loaded.clear();
    }

    fn insert_lru(&mut self, slug: String, mesh: Arc<MouseMesh3D>) {
        self.access_seq = self.access_seq.wrapping_add(1);
        let seq = self.access_seq;
        self.loaded.insert(slug, (mesh, seq));
        while self.loaded.len() > MAX_CACHED_MODELS {
            if let Some(oldest) = self
                .loaded
                .iter()
                .min_by_key(|(_, (_, s))| *s)
                .map(|(k, _)| k.clone())
            {
                self.loaded.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn ensure(&mut self, model_name: &str) {
        if !is_3d_vault_available() {
            return;
        }
        let Some(slug) = resolve_model_slug(model_name) else {
            return;
        };
        if let Some((_, seq)) = self.loaded.get_mut(slug) {
            self.access_seq = self.access_seq.wrapping_add(1);
            *seq = self.access_seq;
            return;
        }
        if self.in_flight.contains(slug) {
            return;
        }
        if let Some(&(until, attempts)) = self.retry_after.get(slug)
            && (attempts >= MAX_RETRIES || Instant::now() < until)
        {
            return;
        }

        // Load local encrypted cache or download on a background thread so Ed25519
        // verification, XChaCha20 decryption, and Deflate inflation never hitch the UI thread.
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
                self.insert_lru(slug, mesh);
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

    pub fn has_in_flight(&self) -> bool {
        !self.in_flight.is_empty()
    }

    pub fn get(&self, model_name: &str) -> Option<Arc<MouseMesh3D>> {
        let slug = resolve_model_slug(model_name)?;
        self.loaded.get(slug).map(|(mesh, _)| mesh.clone())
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

    fn palette(shape: Shape, color: u32, hover: Option<u8>, pressed: u8) -> [Self; PART_COUNT] {
        use super::images::{paint, x1};
        let shell = match color {
            x1::BLACK => Self::new(color, 0.48, 0.024, 0.0),
            x1::WHITE | paint::G502_WHITE => Self::new(color, 0.65, 0.095, 0.0),
            x1::RED | x1::PURPLE | x1::V1_RED | x1::V1_PURPLE => {
                Self::new(color, 0.52, 0.047, 1.42)
            }
            x1::SILVER => Self::new(color, 0.56, 0.10, 0.81),
            _ => Self::new(color, 0.64, 0.043, 0.0),
        };
        let mut finishes = [shell; PART_COUNT];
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
            (Shape::G502X | Shape::G502Hero, _) => Self::new(color, 0.58, 0.032, 0.0),
            _ => shell,
        };
        if matches!(shape, Shape::G502X | Shape::G502Hero) {
            let is_white = matches!(color, x1::WHITE | paint::G502_WHITE);
            let trim = if is_white {
                Self::new(0xc8cdd4, 0.54, 0.06, 0.0)
            } else {
                Self::new(0x23262a, 0.48, 0.036, 0.0)
            };
            let wheel = if shape == Shape::G502Hero {
                Self::new(0x2a2d32, 0.36, 0.09, 0.45)
            } else if is_white {
                Self::new(0x26292e, 0.46, 0.06, 0.15)
            } else {
                Self::new(0x1b1e22, 0.44, 0.055, 0.18)
            };
            finishes[PART_BOTTOM_BASE as usize] = Self::new(0x101214, 0.7, 0.012, 0.0);
            finishes[PART_SCROLL_WHEEL as usize] = wheel;
            finishes[PART_SIDE_FORWARD as usize] = trim;
            finishes[PART_SIDE_BACK as usize] = trim;
            finishes[PART_SNIPER as usize] = trim;
            finishes[PART_DPI_DOWN as usize] = trim;
            finishes[PART_DPI_UP as usize] = trim;
            finishes[PART_PROFILE_BTN as usize] = trim;
        } else {
            finishes[PART_SIDE_FORWARD as usize] = thumb;
            finishes[PART_SIDE_BACK as usize] = thumb;
        }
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
            if pressed & (1 << bit) != 0 {
                finishes[id as usize] = Self::new(0xfc7c5e, 0.56, 0.14, 0.0);
            }
        }
        if let Some(id) = hover
            && (id as usize) < PART_COUNT
            && !matches!(id, PART_BOTTOM_BASE | super::parts::PART_TOP_SHELL)
        {
            let is_pressed = matches!(
                (id, pressed),
                (PART_LEFT_CLICK, m) if m & 1 != 0
            ) || matches!((id, pressed), (PART_RIGHT_CLICK, m) if m & 2 != 0)
                || matches!((id, pressed), (PART_SCROLL_WHEEL, m) if m & 4 != 0)
                || matches!((id, pressed), (PART_SIDE_BACK, m) if m & 8 != 0)
                || matches!((id, pressed), (PART_SIDE_FORWARD, m) if m & 16 != 0);
            if !is_pressed {
                let f = &mut finishes[id as usize];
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
struct GBufHit {
    tri_idx: u32,
    wa: f32,
    wb: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct GeometryCacheKey {
    mesh_id: u64,
    yaw_bits: u32,
    pitch_bits: u32,
    size: u32,
    high_quality: bool,
}

#[derive(Default)]
struct RasterScratch {
    projected: Vec<[f32; 3]>,
    depth_buf: Vec<f32>,
    hit_buf: Vec<GBufHit>,
    key: Option<GeometryCacheKey>,
    min_x: usize,
    max_x: usize,
    min_y: usize,
    max_y: usize,
}

thread_local! {
    static RASTER_SCRATCH: RefCell<RasterScratch> = RefCell::new(RasterScratch::default());
}

/// Release thread-local 3D rasterizer scratch buffers (e.g. when minimizing to tray).
pub fn clear_raster_scratch() {
    RASTER_SCRATCH.with_borrow_mut(|s| {
        s.projected = Vec::new();
        s.depth_buf = Vec::new();
        s.hit_buf = Vec::new();
        s.key = None;
    });
}

/// Render to straight-alpha BGRA and a matching per-pixel button pick map
/// at full studio 2× staggered SSAA quality.
#[allow(dead_code)]
pub fn render_mouse_3d(
    mesh: &MouseMesh3D,
    yaw: f32,
    pitch: f32,
    top_color_hex: u32,
    hovered_part: Option<u8>,
    pressed_mask: u8,
    size: u32,
) -> RenderedMouse3D {
    render_mouse_3d_quality(
        mesh,
        yaw,
        pitch,
        top_color_hex,
        hovered_part,
        pressed_mask,
        size,
        true,
    )
}

/// Render the 3D mouse using a two-pass deferred G-buffer rasterizer with reusable
/// thread-local scratch buffers and geometry caching across pure material/hover updates.
///
/// - `high_quality = true`: 2× staggered sub-pixel SSAA for crisp silhouettes & seams.
/// - `high_quality = false`: 1× fast interactive pass for silky-smooth 60–120 FPS orbit dragging.
#[allow(clippy::too_many_arguments)]
pub fn render_mouse_3d_quality(
    mesh: &MouseMesh3D,
    yaw: f32,
    pitch: f32,
    top_color_hex: u32,
    hovered_part: Option<u8>,
    pressed_mask: u8,
    size: u32,
    high_quality: bool,
) -> RenderedMouse3D {
    let w = size as usize;
    let materials = Finish::palette(mesh.shape, top_color_hex, hovered_part, pressed_mask);
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let rotate = |v: [f32; 3]| rotate_yx(v, cy, sy, cp, sp);
    let dist = mesh.radius * 3.95;
    let focal = size as f32 * 1.79;
    let center = size as f32 * 0.5;
    let rows_per_px: usize = if high_quality { 2 } else { 1 };
    let total_rows = w * rows_per_px;
    let total_samples = total_rows * w;

    let geom_key = GeometryCacheKey {
        mesh_id: mesh.mesh_id,
        yaw_bits: yaw.to_bits(),
        pitch_bits: pitch.to_bits(),
        size,
        high_quality,
    };

    let mut pick_map = vec![0xffu8; w * w];
    let mut bgra = vec![0u8; 4 * w * w];

    RASTER_SCRATCH.with_borrow_mut(|scratch| {
        // Pass 1: Geometry + Early-Z G-Buffer (skipped completely when only hover/press/color changed).
        if scratch.key != Some(geom_key) {
            scratch.projected.clear();
            scratch.projected.reserve(mesh.positions.len());
            for &p in &mesh.positions {
                let [x, y, z] = rotate(p);
                let q = focal / (dist - z);
                scratch.projected.push([center + x * q, center - y * q, q]);
            }

            if scratch.depth_buf.len() < total_samples {
                scratch.depth_buf.resize(total_samples, 0.0);
                scratch.hit_buf.resize(total_samples, GBufHit::default());
            } else {
                scratch.depth_buf[..total_samples].fill(0.0);
            }

            let mut min_col = w;
            let mut max_col = 0usize;
            let mut min_row = total_rows;
            let mut max_row = 0usize;

            let projected = &scratch.projected;
            let depth_buf = &mut scratch.depth_buf[..total_samples];
            let hit_buf = &mut scratch.hit_buf[..total_samples];
            let row_scale = rows_per_px as f32;

            for (tri_idx, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                let i = tri[0] as usize;
                let j = tri[1] as usize;
                let k = tri[2] as usize;
                let [x0, y0, q0] = projected[i];
                let [x1, y1, q1] = projected[j];
                let [x2, y2, q2] = projected[k];
                let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
                if area >= -1e-6 {
                    continue;
                }
                let inv = area.recip();
                let min_fx = x0.min(x1).min(x2);
                let max_fx = x0.max(x1).max(x2);
                let min_fy = y0.min(y1).min(y2);
                let max_fy = y0.max(y1).max(y2);
                if max_fx <= 0.0 || max_fy <= 0.0 || min_fx >= size as f32 || min_fy >= size as f32
                {
                    continue;
                }
                let left = (min_fx.max(0.0) as usize).min(w);
                let right = (max_fx.ceil().max(0.0) as usize).min(w);
                let top = ((row_scale * min_fy).max(0.0) as usize).min(total_rows);
                let bottom = ((row_scale * max_fy).ceil().max(0.0) as usize).min(total_rows);
                if left >= right || top >= bottom {
                    continue;
                }
                min_col = min_col.min(left);
                max_col = max_col.max(right);
                min_row = min_row.min(top);
                max_row = max_row.max(bottom);

                // Incremental barycentric edge gradients along +X.
                let da_dx = (y1 - y2) * inv;
                let db_dx = (y2 - y0) * inv;
                let tri_u32 = tri_idx as u32;

                for row in top..bottom {
                    let (y, offset) = if high_quality {
                        (
                            (row as f32 + 0.5) * 0.5,
                            if row & 1 == 0 { 0.75 } else { 0.25 },
                        )
                    } else {
                        (row as f32 + 0.5, 0.5)
                    };
                    let x_start = left as f32 + offset;
                    let mut a = ((x1 - x_start) * (y2 - y) - (y1 - y) * (x2 - x_start)) * inv;
                    let mut b = ((x2 - x_start) * (y0 - y) - (y2 - y) * (x0 - x_start)) * inv;
                    let row_off = row * w;

                    for col in left..right {
                        let c = 1.0 - a - b;
                        if a >= -1e-5 && b >= -1e-5 && c >= -1e-5 {
                            let wa = a * q0;
                            let wb = b * q1;
                            let depth = wa + wb + c * q2;
                            let sidx = row_off + col;
                            if depth > depth_buf[sidx] {
                                depth_buf[sidx] = depth;
                                hit_buf[sidx] = GBufHit {
                                    tri_idx: tri_u32,
                                    wa,
                                    wb,
                                };
                            }
                        }
                        a += da_dx;
                        b += db_dx;
                    }
                }
            }

            scratch.min_x = min_col;
            scratch.max_x = max_col;
            scratch.min_y = min_row / rows_per_px;
            scratch.max_y = max_row.div_ceil(rows_per_px).min(w);
            scratch.key = Some(geom_key);
        }

        // Pass 2: Deferred shading strictly over winning front-most samples inside occupied bounds.
        let depth_buf = &scratch.depth_buf[..total_samples];
        let hit_buf = &scratch.hit_buf[..total_samples];
        let positions = &mesh.positions;
        let normals = &mesh.normals;
        let indices = &mesh.indices;
        let scale = mesh.scale;
        let shape = mesh.shape;

        let shade_sample = |sidx: usize, x: f32, y: f32| -> (u8, [f32; 3]) {
            let depth = depth_buf[sidx];
            let hit = hit_buf[sidx];
            let base = hit.tri_idx as usize * 3;
            let i = indices[base] as usize;
            let j = indices[base + 1] as usize;
            let k = indices[base + 2] as usize;
            let wa = hit.wa;
            let wb = hit.wb;
            let wc = depth - wa - wb;
            let inv_depth = depth.recip();

            let pi = positions[i];
            let pj = positions[j];
            let pk = positions[k];
            let p = reference_point(
                [
                    (wa * pi[0] + wb * pj[0] + wc * pk[0]) * inv_depth,
                    (wa * pi[1] + wb * pj[1] + wc * pk[1]) * inv_depth,
                    (wa * pi[2] + wb * pj[2] + wc * pk[2]) * inv_depth,
                ],
                scale,
            );

            let ni = normals[i];
            let nj = normals[j];
            let nk = normals[k];
            let n = normalize3([
                (wa * ni[0] + wb * nj[0] + wc * nk[0]) * inv_depth,
                (wa * ni[1] + wb * nj[1] + wc * nk[1]) * inv_depth,
                (wa * ni[2] + wb * nj[2] + wc * nk[2]) * inv_depth,
            ]);

            let (part, ao) = shape.surface(p, n);
            let v = normalize3([center - x, y - center, focal]);
            let rgb = materials[part as usize].shade(rotate(n), v, ao);
            (part, rgb)
        };

        if high_quality {
            for y in scratch.min_y..scratch.max_y {
                let row0 = 2 * y * w;
                let row1 = row0 + w;
                let py0 = (2 * y) as f32 * 0.5 + 0.25;
                let py1 = (2 * y + 1) as f32 * 0.5 + 0.25;
                let dst_row = y * w;
                for x in scratch.min_x..scratch.max_x {
                    let s0 = row0 + x;
                    let s1 = row1 + x;
                    let d0 = depth_buf[s0];
                    let d1 = depth_buf[s1];
                    if d0 == 0.0 && d1 == 0.0 {
                        continue;
                    }
                    let idx = dst_row + x;
                    let (part, rgb, alpha) = if d0 > 0.0 && d1 > 0.0 {
                        let (p0, c0) = shade_sample(s0, x as f32 + 0.75, py0);
                        let (p1, c1) = shade_sample(s1, x as f32 + 0.25, py1);
                        let part = if d0 >= d1 { p0 } else { p1 };
                        (
                            part,
                            [
                                (c0[0] + c1[0]) * 0.5,
                                (c0[1] + c1[1]) * 0.5,
                                (c0[2] + c1[2]) * 0.5,
                            ],
                            255u8,
                        )
                    } else if d0 > 0.0 {
                        let (p0, c0) = shade_sample(s0, x as f32 + 0.75, py0);
                        (p0, c0, 128u8)
                    } else {
                        let (p1, c1) = shade_sample(s1, x as f32 + 0.25, py1);
                        (p1, c1, 128u8)
                    };
                    pick_map[idx] = part;
                    let out = 4 * idx;
                    bgra[out] = (rgb[2].sqrt() * 255.0 + 0.5) as u8;
                    bgra[out + 1] = (rgb[1].sqrt() * 255.0 + 0.5) as u8;
                    bgra[out + 2] = (rgb[0].sqrt() * 255.0 + 0.5) as u8;
                    bgra[out + 3] = alpha;
                }
            }
        } else {
            for y in scratch.min_y..scratch.max_y {
                let row0 = y * w;
                let py = y as f32 + 0.5;
                for x in scratch.min_x..scratch.max_x {
                    let s0 = row0 + x;
                    if depth_buf[s0] == 0.0 {
                        continue;
                    }
                    let (part, rgb) = shade_sample(s0, x as f32 + 0.5, py);
                    pick_map[s0] = part;
                    let out = 4 * s0;
                    bgra[out] = (rgb[2].sqrt() * 255.0 + 0.5) as u8;
                    bgra[out + 1] = (rgb[1].sqrt() * 255.0 + 0.5) as u8;
                    bgra[out + 2] = (rgb[0].sqrt() * 255.0 + 0.5) as u8;
                    bgra[out + 3] = 255;
                }
            }
        }
    });

    let img_buf = RgbaImage::from_raw(size, size, bgra).expect("valid BGRA dimensions");
    RenderedMouse3D {
        image: Arc::new(RenderImage::new([Frame::new(img_buf)])),
        pick_map: Arc::from(pick_map),
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    use super::super::images::{resolve_variant, x1};
    use super::super::parts::PART_TOP_SHELL;
    use super::*;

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
            let color = resolve_variant(name, Some(variant)).unwrap().1;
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
            let black = resolve_variant(name, Some("black")).unwrap().1;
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
        assert_eq!(resolve_model_slug("Logitech G502 X"), Some("g502-x"));
        assert_eq!(resolve_model_slug("G502 X Lightspeed"), Some("g502-x"));
        assert_eq!(resolve_model_slug("G502 X Plus"), Some("g502-x"));
        assert_eq!(resolve_model_slug("G502X"), Some("g502-x"));
        assert_eq!(resolve_model_slug("Logitech G502-X"), Some("g502-x"));
        assert_eq!(resolve_model_slug("Logitech G502_X Lightspeed"), Some("g502-x"));
        assert_eq!(resolve_model_slug("G502 HERO"), Some("g502-hero"));
        assert_eq!(resolve_model_slug("G502 Lightspeed"), Some("g502-hero"));
        assert_eq!(resolve_model_slug("G502"), Some("g502-hero"));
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
                let color = resolve_variant(name, Some(color_id)).unwrap().1.swatch;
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

    #[test]
    fn logitech_models_verify_and_dump_quality_views() {
        if !is_3d_vault_available() {
            return;
        }
        let dump_dir =
            std::env::var_os("GEARAPP_DUMP_3D").map(|_| PathBuf::from("/tmp/g502-check"));
        if let Some(out) = &dump_dir {
            fs::create_dir_all(out).unwrap();
        }
        for (slug, color) in [("g502-x", 0x1b1d1f), ("g502-hero", 0x1b1d1f)] {
            let bytes = fs::read(format!("assets/models/{slug}.gm3d.enc")).unwrap();
            let mesh = open_encrypted_model(&bytes, slug).expect("Logitech asset decrypts");
            assert!((24_000..=32_000).contains(&(mesh.indices.len() / 3)));
            let mut total_part_hits = [0usize; PART_COUNT];
            for (label, yaw, pitch) in [
                ("three-quarter", THREE_QUARTER.0, THREE_QUARTER.1),
                ("top", TOP.0, TOP.1),
                ("side", SIDE.0, SIDE.1),
            ] {
                let rendered =
                    render_mouse_3d_quality(&mesh, yaw, pitch, color, None, 0, 512, true);
                assert!(rendered.pick_map.iter().filter(|&&p| p != 0xff).count() > 8_000);
                for &part in rendered.pick_map.iter() {
                    if (part as usize) < PART_COUNT {
                        total_part_hits[part as usize] += 1;
                    }
                }
                if label == "three-quarter" {
                    let mut wheel = (0usize, 0usize, 0usize);
                    for (i, &part) in rendered.pick_map.iter().enumerate() {
                        if part == PART_SCROLL_WHEEL {
                            wheel.0 += i % 512;
                            wheel.1 += i / 512;
                            wheel.2 += 1;
                        }
                    }
                    assert!(
                        wheel.2 > 100 && wheel.0 < 256 * wheel.2 && wheel.1 < 256 * wheel.2,
                        "{slug}: default 3/4 view should put scroll wheel in upper-left"
                    );
                }
                if let Some(out) = &dump_dir {
                    let rgba = rendered.image.as_bytes(0).unwrap();
                    let mut image = RgbaImage::from_pixel(512, 512, image::Rgba([18, 21, 27, 255]));
                    for (dst, src) in image.pixels_mut().zip(rgba.as_chunks::<4>().0) {
                        *dst = image::Rgba([src[2], src[1], src[0], src[3]]);
                    }
                    image.save(out.join(format!("{slug}-{label}.png"))).unwrap();
                    let mut map = RgbaImage::from_pixel(512, 512, image::Rgba([12, 14, 18, 255]));
                    for (dst, &part) in map.pixels_mut().zip(rendered.pick_map.iter()) {
                        *dst = match part {
                            PART_BOTTOM_BASE => image::Rgba([70, 70, 78, 255]),
                            PART_TOP_SHELL => image::Rgba([180, 180, 190, 255]),
                            PART_SCROLL_WHEEL => image::Rgba([255, 210, 50, 255]),
                            PART_LEFT_CLICK => image::Rgba([70, 140, 255, 255]),
                            PART_RIGHT_CLICK => image::Rgba([90, 220, 120, 255]),
                            PART_SIDE_FORWARD => image::Rgba([255, 100, 100, 255]),
                            PART_SIDE_BACK => image::Rgba([220, 90, 220, 255]),
                            PART_SNIPER => image::Rgba([255, 165, 50, 255]),
                            PART_DPI_DOWN => image::Rgba([80, 220, 230, 255]),
                            PART_DPI_UP => image::Rgba([140, 110, 255, 255]),
                            PART_PROFILE_BTN => image::Rgba([255, 255, 120, 255]),
                            _ => image::Rgba([12, 14, 18, 255]),
                        };
                    }
                    map.save(out.join(format!("{slug}-{label}-pick-map.png"))).unwrap();
                }
            }
            for part in [
                PART_SCROLL_WHEEL,
                PART_LEFT_CLICK,
                PART_RIGHT_CLICK,
                PART_SIDE_FORWARD,
                PART_SIDE_BACK,
                PART_SNIPER,
                PART_DPI_DOWN,
                PART_DPI_UP,
                PART_PROFILE_BTN,
            ] {
                assert!(
                    total_part_hits[part as usize] > 150,
                    "{slug} missing pick region for part {part}: {} pixels",
                    total_part_hits[part as usize]
                );
            }
            if let Some(out) = &dump_dir {
                let pick = render_mouse_3d_quality(
                    &mesh,
                    THREE_QUARTER.0,
                    THREE_QUARTER.1,
                    color,
                    None,
                    0,
                    512,
                    true,
                );
                let mut map = RgbaImage::from_pixel(512, 512, image::Rgba([12, 14, 18, 255]));
                for (dst, &part) in map.pixels_mut().zip(pick.pick_map.iter()) {
                    *dst = match part {
                        PART_BOTTOM_BASE => image::Rgba([70, 70, 78, 255]),
                        PART_TOP_SHELL => image::Rgba([180, 180, 190, 255]),
                        PART_SCROLL_WHEEL => image::Rgba([255, 210, 50, 255]),
                        PART_LEFT_CLICK => image::Rgba([70, 140, 255, 255]),
                        PART_RIGHT_CLICK => image::Rgba([90, 220, 120, 255]),
                        PART_SIDE_FORWARD => image::Rgba([255, 100, 100, 255]),
                        PART_SIDE_BACK => image::Rgba([220, 90, 220, 255]),
                        PART_SNIPER => image::Rgba([255, 165, 50, 255]),
                        PART_DPI_DOWN => image::Rgba([80, 220, 230, 255]),
                        PART_DPI_UP => image::Rgba([140, 110, 255, 255]),
                        PART_PROFILE_BTN => image::Rgba([255, 255, 120, 255]),
                        _ => image::Rgba([12, 14, 18, 255]),
                    };
                }
                map.save(out.join(format!("{slug}-pick-map.png"))).unwrap();
            }
        }
    }

    fn benchmark(slug: &str, mesh: &MouseMesh3D) {
        let mut times_hq = Vec::new();
        for i in 0..120 {
            let now = Instant::now();
            let frame = render_mouse_3d_quality(
                mesh,
                i as f32 * std::f32::consts::TAU / 120.0,
                0.76,
                x1::RED,
                None,
                0,
                480,
                true,
            );
            std::hint::black_box(frame);
            times_hq.push(now.elapsed().as_secs_f64() * 1000.0);
        }
        times_hq.sort_by(f64::total_cmp);

        let mut times_drag = Vec::new();
        for i in 0..120 {
            let now = Instant::now();
            let frame = render_mouse_3d_quality(
                mesh,
                i as f32 * std::f32::consts::TAU / 120.0,
                0.76,
                x1::RED,
                None,
                0,
                320,
                false,
            );
            std::hint::black_box(frame);
            times_drag.push(now.elapsed().as_secs_f64() * 1000.0);
        }
        times_drag.sort_by(f64::total_cmp);

        // Prime G-buffer at 480px, then measure pure hover/colorway re-shading (cache hit).
        let _ = render_mouse_3d_quality(
            mesh,
            THREE_QUARTER.0,
            THREE_QUARTER.1,
            x1::BLACK,
            None,
            0,
            480,
            true,
        );
        let mut times_hover = Vec::new();
        for i in 0..60 {
            let hov = if i % 2 == 0 {
                Some(PART_LEFT_CLICK)
            } else {
                Some(PART_RIGHT_CLICK)
            };
            let now = Instant::now();
            let frame = render_mouse_3d_quality(
                mesh,
                THREE_QUARTER.0,
                THREE_QUARTER.1,
                x1::BLACK,
                hov,
                0,
                480,
                true,
            );
            std::hint::black_box(frame);
            times_hover.push(now.elapsed().as_secs_f64() * 1000.0);
        }
        times_hover.sort_by(f64::total_cmp);

        eprintln!(
            "{slug}: 480px 2xSSAA mean {:.2}ms (med {:.2}ms, p95 {:.2}ms) | 320px drag mean {:.2}ms (med {:.2}ms, p95 {:.2}ms) | 480px hover-reshade mean {:.2}ms",
            times_hq.iter().sum::<f64>() / 120.,
            times_hq[60],
            times_hq[113],
            times_drag.iter().sum::<f64>() / 120.,
            times_drag[60],
            times_drag[113],
            times_hover.iter().sum::<f64>() / 60.,
        );
    }

    #[test]
    fn interactive_lod_and_gbuffer_reshade_preserve_pick_map() {
        let bytes = std::fs::read("assets/models/x1-v2.gm3d.enc")
            .expect("assets/models/x1-v2.gm3d.enc exists");
        let mesh = open_encrypted_model(&bytes, "x1-v2").expect("x1-v2.gm3d.enc decrypts");
        let base = render_mouse_3d_quality(
            &mesh,
            THREE_QUARTER.0,
            THREE_QUARTER.1,
            x1::BLACK,
            None,
            0,
            240,
            true,
        );
        // Same camera angle + different hover/color hits the G-buffer cache.
        let reshaded = render_mouse_3d_quality(
            &mesh,
            THREE_QUARTER.0,
            THREE_QUARTER.1,
            x1::WHITE,
            Some(PART_LEFT_CLICK),
            1 << PART_LEFT_CLICK,
            240,
            true,
        );
        assert_eq!(base.pick_map, reshaded.pick_map);
        assert_ne!(base.image.as_bytes(0), reshaded.image.as_bytes(0));

        // Interactive 1x LOD renders cleanly with all core clickable parts.
        let drag = render_mouse_3d_quality(
            &mesh,
            THREE_QUARTER.0,
            THREE_QUARTER.1,
            x1::RED,
            None,
            0,
            240,
            false,
        );
        assert!(drag.pick_map.iter().filter(|&&p| p != 0xff).count() > 2500);
        clear_raster_scratch();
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
