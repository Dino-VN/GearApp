//! Pure wire-protocol codecs and safety validators for **AULA `BytechMechanical`** keyboards
//! (`F75` / `F75 Pro`, `F87` / `F87 Pro`, `F99`, `F99 Pro`, `F68`).
//!
//! Zero OS / HID / UI dependencies: covers PSD model verification across all 6 models,
//! 520-byte wired Feature Report `0x06`, 20-byte 2.4G dongle Report `0x13` (with indexed
//! reassembly), 128-byte LED & settings block RMW (including key debounce `block[3]`),
//! `RgbTab` palette slots, 3-plane per-key RGB, and lossless Layer-0 / Fn keymap translation.

use crate::device::{KeyboardLayoutKind, KeyboardProtocol, KeyboardRgbState, KeyboardState};

/// All 6 supported AULA `BytechMechanical` (Sinowealth) keyboard models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AulaModel {
    /// AULA F75 / F75 Pro (80-key 75% + rotary knob at slot 84 + side bar).
    F75,
    /// AULA F87 (87-key TKL, no knob).
    F87,
    /// AULA F87 Pro (87-key TKL, no knob).
    F87Pro,
    /// AULA F99 (99-key 96% / 1800-compact with numpad, no knob, ambient strip at `0x1C..0x1F`).
    F99,
    /// AULA F99 Pro (100-key 96% with numpad + rotary knob + side bar).
    F99Pro,
    /// AULA F68 (67-key 65%, no knob, custom LED mode `0x113` / 19).
    F68,
}

impl AulaModel {
    /// Custom per-key RGB hardware mode low byte (`19` = `0x113` on F68, `21` = `0x115` on others).
    pub const fn custom_rgb_mode(self) -> u8 {
        match self {
            Self::F68 => MODE_PER_KEY_F68,
            Self::F75 | Self::F87 | Self::F87Pro | Self::F99 | Self::F99Pro => MODE_PER_KEY_OEM,
        }
    }

    /// Default maximum hardware brightness (`9` on F75, `4` on F87/F87Pro/F99/F99Pro/F68).
    pub const fn max_brightness(self) -> u8 {
        match self {
            Self::F75 => 9,
            Self::F87 | Self::F87Pro | Self::F99 | Self::F99Pro | Self::F68 => 4,
        }
    }

    /// True if this model has a physical rotary knob controlled by LED block byte `26`.
    pub const fn has_knob(self) -> bool {
        matches!(self, Self::F75 | Self::F99Pro)
    }

    /// True if this model has a side light bar / ambient strip controlled in the LED block.
    pub const fn has_side_bar(self) -> bool {
        matches!(self, Self::F75 | Self::F99 | Self::F99Pro)
    }

    /// Physical keycap layout for this AULA model.
    pub const fn layout(self) -> KeyboardLayoutKind {
        match self {
            Self::F75 => KeyboardLayoutKind::Layout75Knob80,
            Self::F87 | Self::F87Pro => KeyboardLayoutKind::LayoutTklAulaF87,
            Self::F99 => KeyboardLayoutKind::Layout96F99,
            Self::F99Pro => KeyboardLayoutKind::Layout96AulaF99Pro,
            Self::F68 => KeyboardLayoutKind::Layout65AulaF68,
        }
    }

    /// Layer-0 keyboard protocol tag for this AULA model.
    pub const fn protocol(self) -> KeyboardProtocol {
        match self {
            Self::F75 => KeyboardProtocol::AulaF75,
            Self::F87 | Self::F87Pro => KeyboardProtocol::AulaF87,
            Self::F99 => KeyboardProtocol::AulaF99,
            Self::F99Pro => KeyboardProtocol::AulaF99Pro,
            Self::F68 => KeyboardProtocol::AulaF68,
        }
    }
}

/// Verified 6-byte hardware PSDs for **AULA F75 / F75 Pro** (including legacy revisions).
pub const AULA_F75_PSDS: &[[u8; 6]] = &[
    [0x03, 0x00, 0x00, 0x00, 0x00, 0xCD], // AULA F75 Tri-Mode (hub.aulacn.com / KB.ini)
    [0x03, 0x00, 0x00, 0x00, 0x00, 0xC6], // AULA F75 legacy hardware rev
    [0x03, 0x00, 0x00, 0x00, 0x00, 0xE1], // AULA F75 wired-only
    [0x03, 0x00, 0x00, 0x00, 0x01, 0x91], // AULA F75 KR
    [0x03, 0x00, 0x00, 0x00, 0x03, 0xC2], // AULA F75 / F75 Pro wild rev
    [0x03, 0x00, 0x00, 0x00, 0x03, 0x66], // AULA F75 / F75 Pro wild rev
];

/// Verified 6-byte hardware PSDs for **AULA F87**.
pub const AULA_F87_PSDS: &[[u8; 6]] = &[
    [0x03, 0x00, 0x00, 0x00, 0x00, 0x8F], // AULA F87 (hub.aulacn.com)
];

/// Verified 6-byte hardware PSDs for **AULA F87 Pro** (including legacy revision).
pub const AULA_F87_PRO_PSDS: &[[u8; 6]] = &[
    [0x03, 0x00, 0x00, 0x00, 0x03, 0xE3], // AULA F87 Pro (hub.aulacn.com)
    [0x03, 0x00, 0x00, 0x00, 0x00, 0x0B], // AULA F87 Pro legacy rev
];

/// Verified 6-byte hardware PSDs for standard **AULA F99** (tri-mode, wired-only, Noctis).
pub const AULA_F99_PSDS: &[[u8; 6]] = &[
    [0x03, 0x00, 0x00, 0x00, 0x00, 0xA4], // AULA F99 Tri-Mode
    [0x03, 0x00, 0x00, 0x00, 0x00, 0x9A], // AULA F99 Wired / alt batch
    [0x03, 0x00, 0x00, 0x00, 0x03, 0xC3], // AULA F99 Noctis
];

/// Verified 6-byte hardware PSDs for **AULA F99 Pro**.
pub const AULA_F99_PRO_PSDS: &[[u8; 6]] = &[
    [0x03, 0x00, 0x00, 0x00, 0x01, 0x58], // AULA F99 Pro (hub.aulacn.com)
];

/// Verified 6-byte hardware PSDs for **AULA F68**.
pub const AULA_F68_PSDS: &[[u8; 6]] = &[
    [0x06, 0x00, 0x00, 0x00, 0x00, 0xB6], // AULA F68 (hub.aulacn.com)
];

// ── USB Identifiers & HID Interfaces ──────────────────────────────────────────

pub const AULA_WIRED_VID: u16 = 0x258A;
pub const AULA_WIRED_PID: u16 = 0x010C;
pub const AULA_F68_WIRED_PID: u16 = 0x019D;
pub const AULA_WIRED_USAGE_PAGE: u16 = 0xFF00;
pub const AULA_WIRED_USAGE: u16 = 0x0001;

pub const AULA_DONGLE_VID: u16 = 0x3554;
pub const AULA_DONGLE_PID: u16 = 0xFA09;
pub const AULA_F68_DONGLE_VID: u16 = 0x258A;
pub const AULA_F68_DONGLE_PID: u16 = 0x0150;
pub const AULA_DONGLE_USAGE_PAGE: u16 = 0xFF02;
pub const AULA_DONGLE_USAGE: u16 = 0x0002;

// ── Transport Framing Constants ───────────────────────────────────────────────

pub const WIRED_REPORT_ID: u8 = 0x06;
pub const WIRED_PACKET_LEN: usize = 520;
pub const WIRED_MAX_CHUNK: usize = 512;

pub const DONGLE_REPORT_ID: u8 = 0x13;
pub const DONGLE_PACKET_LEN: usize = 20;
pub const DONGLE_MAX_CHUNK: usize = 14;

// Wired command IDs (read = write | 0x80)
pub(super) const WCMD_KEYMAP: u8 = 0x03;
pub(super) const WCMD_LED_BLOCK: u8 = 0x04;
pub(super) const WCMD_PER_KEY: u8 = 0x06;
pub(super) const WCMD_RGB_TAB: u8 = 0x0A;
pub(super) const WCMD_FACTORY_RESET: u8 = 0x11;
pub(super) const WCMD_READ_PSD: u8 = 0x82;
pub(super) const WCMD_READ_BATTERY: u8 = 0x87;

// 2.4G Dongle command IDs (read = write | 0x40)
pub(super) const DCMD_KEYMAP: u8 = 0x01;
pub(super) const DCMD_PER_KEY: u8 = 0x02;
pub(super) const DCMD_LED_BLOCK: u8 = 0x04;
pub(super) const DCMD_PSD: u8 = 0x05;
pub(super) const DCMD_FACTORY_RESET: u8 = 0x06;
pub(super) const DCMD_LINK_STATUS: u8 = 0x07;
pub(super) const DCMD_RGB_TAB: u8 = 0x09;
pub(super) const DCMD_EVENT: u8 = 0x0A;
pub(super) const DCMD_READ_BATTERY: u8 = 0x4A;

// Payload sizes
pub(super) const LED_BLOCK_LEN: usize = 128;
const LED_MAGIC_OFFSET: usize = 126;
pub(super) const PER_KEY_PLANES_LEN: usize = 378; // 3 * 126
pub(super) const PER_KEY_WIRED_LEN: usize = 384; // 378 + 6 trailing zeros
pub(super) const KEYMAP_WIRED_LEN: usize = 512; // 128 * 4, magic 5A A5 at [510..512]
pub(super) const KEYMAP_DONGLE_LEN: usize = 504; // 126 * 4
pub(super) const RGB_TAB_WIRED_LEN: usize = 512; // magic 5A A5 at [506..508]
pub(super) const RGB_TAB_DONGLE_LEN: usize = 490; // 23 * 21 + 7B tail
pub(super) const LED_COUNT: usize = 126;
pub(super) const KNOB_MATRIX_SLOT: usize = 84;

// Verified 128B LED & settings block offsets
pub(super) const OFF_DEBOUNCE: usize = 3; // 0x03: Key debounce level 0..=4 (~1..5 ms)
pub(super) const OFF_SELF_DEFINE: usize = 9;
pub(super) const OFF_ACTIVE_MODE: usize = 10;
pub(super) const OFF_CUSTOM_GROUP: usize = 11;
const OFF_WIN_LOCK: usize = 15;
const OFF_SIDE_BAR: usize = 18;
const OFF_SLEEP_30S: usize = 24;
const OFF_KNOB_MODE: usize = 26;
const OFF_OS_MODE: usize = 27;
pub(super) const OFF_F99_AMBIENT_MODE: usize = 28; // 0x1C: 0=Off, 1=Stream/Rainbow, 2=Breath, 3=Static
pub(super) const OFF_F99_AMBIENT_BRIGHT: usize = 30; // 0x1E: 0..=4
const OFF_SLOTS_BASE: usize = 58; // 0x3A: 58 + 2*(hw - 1)
pub(super) const OFF_F99_CUSTOM_BRIGHT: usize = 117; // 0x75: verified F99 per-key brightness offset

pub(super) const MODE_PER_KEY_F68: u8 = 19; // 0x113 (275) on AULA F68
pub(super) const MODE_PER_KEY_OEM: u8 = 21; // 0x115 (277) on F75/F87/F87Pro/F99/F99Pro
pub(super) const MODE_PER_KEY_ALT: u8 = 32;
const COLOR_NIBBLE_DAZZLE: u8 = 7;

const DEFAULT_PALETTE_7: [(u8, u8, u8); 7] = [
    (0xFF, 0x00, 0x00), // 0: Red
    (0x00, 0xFF, 0x00), // 1: Green
    (0x00, 0x00, 0xFF), // 2: Blue
    (0xFF, 0xFF, 0x00), // 3: Yellow
    (0xFF, 0x00, 0xFF), // 4: Magenta
    (0x00, 0xFF, 0xFF), // 5: Cyan
    (0xFF, 0xFF, 0xFF), // 6: White
];

// ── Pure Protocol Helpers (Unit-Tested) ───────────────────────────────────────

/// True if `(vid, pid)` belongs exclusively to **AULA F68** (`258A:019D` wired or `258A:0150` 2.4G).
pub const fn is_aula_f68_vid_pid(vid: u16, pid: u16) -> bool {
    (vid == AULA_WIRED_VID && pid == AULA_F68_WIRED_PID)
        || (vid == AULA_F68_DONGLE_VID && pid == AULA_F68_DONGLE_PID)
}

/// Verify the 6-byte hardware PSD belongs to a standard **AULA F99** (99-key, no knob).
#[cfg_attr(not(test), allow(dead_code))]
pub fn is_aula_f99_psd(psd: &[u8]) -> bool {
    psd.len() >= 6 && AULA_F99_PSDS.iter().any(|known| psd[..6] == *known)
}

/// Verify the 6-byte hardware PSD belongs to a verified **AULA F75 / F75 Pro** revision.
///
/// Strictly allowlist-based so sibling Sinowealth boards sharing `258A:010C` / `3554:FA09`
/// (all MCHOSE models, Kreo Swarm, LEOBOG Hi75C Pro, etc.) are NEVER misidentified as AULA.
#[cfg_attr(not(test), allow(dead_code))]
pub fn is_aula_f75_psd(psd: &[u8]) -> bool {
    psd.len() >= 6 && AULA_F75_PSDS.iter().any(|known| psd[..6] == *known)
}

/// Classify a 6-byte hardware PSD into one of the 6 supported [`AulaModel`] variants,
/// or `None` for any unknown / MCHOSE / non-AULA board.
pub fn detect_aula_model(psd: &[u8]) -> Option<AulaModel> {
    if psd.len() < 6 {
        return None;
    }
    let id = &psd[..6];
    if AULA_F75_PSDS.iter().any(|k| id == *k) {
        Some(AulaModel::F75)
    } else if AULA_F87_PSDS.iter().any(|k| id == *k) {
        Some(AulaModel::F87)
    } else if AULA_F87_PRO_PSDS.iter().any(|k| id == *k) {
        Some(AulaModel::F87Pro)
    } else if AULA_F99_PSDS.iter().any(|k| id == *k) {
        Some(AulaModel::F99)
    } else if AULA_F99_PRO_PSDS.iter().any(|k| id == *k) {
        Some(AulaModel::F99Pro)
    } else if AULA_F68_PSDS.iter().any(|k| id == *k) {
        Some(AulaModel::F68)
    } else {
        None
    }
}

/// Build a 520-byte Wired Feature Report `0x06` packet.
pub fn build_wired_packet(
    cmd: u8,
    sub: u8,
    total_packets: u8,
    packet_index: u8,
    chunk_len: u16,
    payload: &[u8],
) -> [u8; WIRED_PACKET_LEN] {
    let mut pkt = [0u8; WIRED_PACKET_LEN];
    pkt[0] = WIRED_REPORT_ID;
    pkt[1] = cmd;
    pkt[2] = sub;
    pkt[3] = 0x00;
    pkt[4] = total_packets;
    pkt[5] = packet_index;
    let [lo, hi] = chunk_len.to_le_bytes();
    pkt[6] = lo;
    pkt[7] = hi;
    let copy_len = payload.len().min(WIRED_MAX_CHUNK);
    pkt[8..8 + copy_len].copy_from_slice(&payload[..copy_len]);
    pkt
}

/// Compute 2.4G dongle checksum: `sum(pkt[0..19]) & 0xFF`.
pub fn dongle_checksum(pkt_19: &[u8]) -> u8 {
    pkt_19
        .iter()
        .take(19)
        .copied()
        .fold(0u8, |acc, b| acc.wrapping_add(b))
}

/// Build a single 20-byte 2.4G Report `0x13` packet.
pub fn build_dongle_packet(
    cmd: u8,
    total_packets: u8,
    packet_index: u8,
    sub: u8,
    payload: &[u8],
) -> [u8; DONGLE_PACKET_LEN] {
    let mut pkt = [0u8; DONGLE_PACKET_LEN];
    let chunk_len = payload.len().min(DONGLE_MAX_CHUNK);
    pkt[0] = DONGLE_REPORT_ID;
    pkt[1] = cmd;
    pkt[2] = total_packets;
    pkt[3] = packet_index;
    pkt[4] = ((sub & 0x0F) << 4) | (chunk_len as u8 & 0x0F);
    pkt[5..5 + chunk_len].copy_from_slice(&payload[..chunk_len]);
    pkt[19] = dongle_checksum(&pkt[..19]);
    pkt
}

/// Chunk an arbitrary payload into 20-byte 2.4G Report `0x13` packets.
pub fn chunk_dongle_payload(cmd: u8, sub: u8, data: &[u8]) -> Vec<[u8; DONGLE_PACKET_LEN]> {
    if data.is_empty() {
        return vec![build_dongle_packet(cmd, 1, 0, sub, &[])];
    }
    let total = data.len().div_ceil(DONGLE_MAX_CHUNK);
    let mut out = Vec::with_capacity(total);
    for (idx, chunk) in data.chunks(DONGLE_MAX_CHUNK).enumerate() {
        out.push(build_dongle_packet(cmd, total as u8, idx as u8, sub, chunk));
    }
    out
}

/// Check whether a 2.4G reply packet indicates a NAK / CRC error (`r[2] & 0x80 != 0`).
pub fn is_dongle_nak(reply: &[u8]) -> bool {
    reply.len() >= 3 && (reply[2] & 0x80) != 0
}

/// Parsed unsolicited 2.4G dongle event (`13 0A ...`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DongleEvent {
    /// Battery status: `(percentage 0..=100, charging)`.
    Battery(u8, bool),
    /// Wireless RF link change: `online`.
    Link(bool),
}

/// Parse battery `(pct, flags)` pair from 2.4G `0x4A` reply or `13 0A .. 05 <pct> <flags>` event.
///
/// **CRITICAL:** `flags & 0x10 != 0` indicates USB cable / charging; bit 0 (`0x01`) is set
/// while discharging on battery!
pub fn parse_dongle_battery_bytes(pct: u8, flags: u8) -> (u8, bool) {
    (pct.min(100), (flags & 0x10) != 0)
}

/// Parse an unsolicited `13 0A` 2.4G dongle notification packet.
pub fn parse_dongle_event(pkt: &[u8]) -> Option<DongleEvent> {
    if pkt.len() < 8 || pkt[0] != DONGLE_REPORT_ID || pkt[1] != DCMD_EVENT {
        return None;
    }
    match pkt[5] {
        0x05 => {
            let (pct, charging) = parse_dongle_battery_bytes(pkt[6], pkt[7]);
            Some(DongleEvent::Battery(pct, charging))
        }
        0x02 => Some(DongleEvent::Link(pkt[6] != 0)),
        _ => None,
    }
}

/// Validate the 128-byte LED & settings block trailer magic `[0x5A, 0xA5]` at bytes `126..128`.
pub fn is_valid_led_block(block: &[u8]) -> bool {
    block.len() >= LED_BLOCK_LEN
        && block[LED_MAGIC_OFFSET] == 0x5A
        && block[LED_MAGIC_OFFSET + 1] == 0xA5
}

/// Locate the per-effect table base inside the 128B LED block via `0xFF 0xFF` / `0xFF 0xF0`
/// marker (`findSecond255Index` in `SPEC.md` §3.2), falling back to `OFF_SLOTS_BASE` (`0x3A`).
fn effect_table_base(block: &[u8; LED_BLOCK_LEN]) -> usize {
    for i in 0..LED_BLOCK_LEN.saturating_sub(4) {
        if block[i] == 0xFF && (block[i + 1] == 0xFF || block[i + 1] == 0xF0) {
            return i + 2;
        }
    }
    OFF_SLOTS_BASE
}

/// Byte offset of per-effect `(brightness, speed|color)` slot inside the 128B LED block.
#[cfg_attr(not(test), allow(dead_code))]
pub fn led_effect_slot_offset(hw_effect: u8) -> Option<usize> {
    if (1..=34).contains(&hw_effect) {
        Some(OFF_SLOTS_BASE + 2 * (hw_effect as usize - 1))
    } else {
        None
    }
}

fn led_effect_slot_offset_in_block(block: &[u8; LED_BLOCK_LEN], hw_effect: u8) -> Option<usize> {
    if !(1..=34).contains(&hw_effect) {
        return None;
    }
    let off = effect_table_base(block) + 2 * (hw_effect as usize - 1);
    (off + 1 < LED_MAGIC_OFFSET).then_some(off)
}

/// Reassemble indexed 14-byte chunks (`0..total`) into a contiguous payload buffer.
///
/// Always appends all 14 bytes `pkt[5..19]` for every packet in index order (`0..total`) so
/// chunks containing trailing zeros never shift subsequent offsets (crucial for Layer 1 Fn reads).
pub fn reassemble_dongle_chunks(
    slots: &[Option<[u8; DONGLE_MAX_CHUNK]>],
    total: usize,
) -> Option<Vec<u8>> {
    if total == 0 || slots.len() < total || !slots[..total].iter().all(Option::is_some) {
        return None;
    }
    let mut out = Vec::with_capacity(total * DONGLE_MAX_CHUNK);
    for slot in &slots[..total] {
        out.extend_from_slice(&slot.unwrap());
    }
    Some(out)
}

/// Read RGB triplet for built-in effect `hw` (`1..=18`) and palette color index `c` (`0..=6`).
pub fn rgb_tab_color(rgb_tab: &[u8], hw_effect: u8, color_idx: u8) -> (u8, u8, u8) {
    let idx = (color_idx as usize).min(6);
    let off = (hw_effect as usize) * 21 + idx * 3;
    if off + 2 < rgb_tab.len() {
        (rgb_tab[off], rgb_tab[off + 1], rgb_tab[off + 2])
    } else {
        DEFAULT_PALETTE_7[idx]
    }
}

/// Write an arbitrary RGB color into slot 0 of `RgbTab` for built-in effect `hw` (`1..=18`).
pub fn set_rgb_tab_slot0(rgb_tab: &mut Vec<u8>, hw_effect: u8, color: (u8, u8, u8), wired: bool) {
    let target_len = if wired {
        RGB_TAB_WIRED_LEN
    } else {
        RGB_TAB_DONGLE_LEN
    };
    if rgb_tab.len() < target_len {
        *rgb_tab = default_rgb_tab(wired);
    }
    let off = (hw_effect as usize) * 21;
    if off + 2 < rgb_tab.len() {
        rgb_tab[off] = color.0;
        rgb_tab[off + 1] = color.1;
        rgb_tab[off + 2] = color.2;
    }
    if wired && rgb_tab.len() >= RGB_TAB_WIRED_LEN {
        rgb_tab[506] = 0x5A;
        rgb_tab[507] = 0xA5;
    }
}

/// Build a safe default `RgbTab` buffer when none has been read yet.
pub fn default_rgb_tab(wired: bool) -> Vec<u8> {
    let len = if wired {
        RGB_TAB_WIRED_LEN
    } else {
        RGB_TAB_DONGLE_LEN
    };
    let mut tab = vec![0u8; len];
    for eff in 0..23usize {
        for (c, &(r, g, b)) in DEFAULT_PALETTE_7.iter().enumerate() {
            let off = eff * 21 + c * 3;
            if off + 2 < len {
                tab[off] = r;
                tab[off + 1] = g;
                tab[off + 2] = b;
            }
        }
    }
    if wired {
        tab[506] = 0x5A;
        tab[507] = 0xA5;
    }
    tab
}

/// Decode the 128-byte LED & settings block (+ optional `RgbTab`) into `KeyboardState` for `model`.
pub fn apply_led_block_to_state_for(
    model: AulaModel,
    block: &[u8; LED_BLOCK_LEN],
    rgb_tab: &[u8],
    kb: &mut KeyboardState,
) {
    let custom_mode = model.custom_rgb_mode();
    let raw_mode = block[OFF_ACTIVE_MODE];
    let is_per_key = raw_mode == custom_mode
        || raw_mode == MODE_PER_KEY_ALT
        || (block[OFF_SELF_DEFINE] == 1 && raw_mode != 0);

    if is_per_key {
        kb.rgb.mode = custom_mode;
        let raw_b = match model {
            AulaModel::F99 | AulaModel::F99Pro => {
                let b75 = block[OFF_F99_CUSTOM_BRIGHT];
                if b75 != 0 {
                    b75
                } else {
                    led_effect_slot_offset_in_block(block, custom_mode)
                        .map(|o| block[o])
                        .unwrap_or(0)
                }
            }
            _ => led_effect_slot_offset_in_block(block, custom_mode)
                .map(|o| block[o])
                .unwrap_or(0),
        };
        if model.max_brightness() < 9 && raw_b > model.max_brightness() {
            kb.max_brightness = 9;
        }
        kb.rgb.brightness = raw_b.min(kb.max_brightness.max(1));
        kb.rgb.dazzle = false;
    } else if raw_mode == 0 {
        kb.rgb.mode = 0;
        kb.rgb.brightness = 0;
    } else {
        let clamped = raw_mode.clamp(1, 18);
        let hw = normalize_bytech_rgb_mode(clamped);
        kb.rgb.mode = hw;
        if let Some(off) = led_effect_slot_offset_in_block(block, hw)
            .or_else(|| led_effect_slot_offset_in_block(block, clamped))
        {
            let raw_b = block[off];
            if model.max_brightness() < 9 && raw_b > model.max_brightness() {
                kb.max_brightness = 9;
            }
            kb.rgb.brightness = raw_b.min(kb.max_brightness.max(1));
            let sc = block[off + 1];
            kb.rgb.speed = ((sc >> 4) & 0x0F).min(4);
            let color_nibble = sc & 0x0F;
            kb.rgb.dazzle = color_nibble == COLOR_NIBBLE_DAZZLE;
            if !kb.rgb.dazzle && color_nibble <= 6 {
                kb.rgb.color = rgb_tab_color(rgb_tab, hw, color_nibble);
            }
        }
    }

    kb.aula_debounce_level = Some(block[OFF_DEBOUNCE].min(4));
    kb.win_key_lock = block[OFF_WIN_LOCK] != 0;
    let sleep_secs = (block[OFF_SLEEP_30S].min(40) as u16) * 30;
    kb.sleep.rf24_idle_secs = sleep_secs;
    kb.sleep.bt_idle_secs = sleep_secs;
    kb.mac_mode = block[OFF_OS_MODE] == 2;

    kb.aula_knob_mode = if model.has_knob() {
        Some(if block[OFF_KNOB_MODE] == 1 { 1 } else { 0 })
    } else {
        None
    };

    kb.aula_side_bar_mode = match model {
        AulaModel::F75 => Some(block[OFF_SIDE_BAR].min(3)),
        AulaModel::F99 | AulaModel::F99Pro => Some(block[OFF_F99_AMBIENT_MODE].min(3)),
        AulaModel::F87 | AulaModel::F87Pro | AulaModel::F68 => None,
    };
}

/// Decode the 128-byte LED & settings block (+ optional `RgbTab`) into `KeyboardState` (AULA F75).
#[cfg_attr(not(test), allow(dead_code))]
pub fn apply_led_block_to_state(
    block: &[u8; LED_BLOCK_LEN],
    rgb_tab: &[u8],
    kb: &mut KeyboardState,
) {
    apply_led_block_to_state_for(AulaModel::F75, block, rgb_tab, kb);
}

/// Alias for [`apply_led_block_to_state_for`] matching `SPEC.md` §3.2 naming.
#[cfg_attr(not(test), allow(dead_code))]
pub fn decode_led_block_into_state(
    model: AulaModel,
    block: &[u8; LED_BLOCK_LEN],
    rgb_tab: &[u8],
    kb: &mut KeyboardState,
) {
    apply_led_block_to_state_for(model, block, rgb_tab, kb);
}

/// True when `mode` is one of the 14 built-in dynamic/static RGB modes supported by
/// AULA `BytechMechanical` firmware (`hub.aulacn.com` `VDj0r1Lm.js` `effectMode()`):
/// `1, 2, 3, 4, 5, 7, 8, 10, 11, 12, 13, 15, 16, 17`.
///
/// Modes `6` (Wave/Rainbow Wheel), `9` (Shadow Disappear), `14` (Retinue Scanning),
/// and `18` (Rotating Storm) are NOT present in any AULA `BytechMechanical` firmware.
pub const fn is_supported_bytech_rgb_mode(mode: u8) -> bool {
    matches!(
        mode,
        1 | 2 | 3 | 4 | 5 | 7 | 8 | 10 | 11 | 12 | 13 | 15 | 16 | 17
    )
}

/// Map an unsupported AULA `BytechMechanical` built-in mode ID onto its closest supported
/// firmware mode (`6 -> 11`, `9 -> 12`, `14 -> 13`, `18 -> 15`).
pub const fn normalize_bytech_rgb_mode(mode: u8) -> u8 {
    match mode {
        0 => 0,
        6 => 11,  // Wave -> Neon Stream
        9 => 12,  // Shadow Disappear -> Reaction
        14 => 13, // Retinue Scanning -> Sine Wave
        18 => 15, // Rotating Storm -> Rotating Windmill
        m if is_supported_bytech_rgb_mode(m) => m,
        _ => 11,
    }
}

/// Apply `KeyboardRgbState` into a 128B LED block in-place for `model` (preserving unknown bytes).
pub fn encode_rgb_into_led_block_for(
    model: AulaModel,
    block: &mut [u8; LED_BLOCK_LEN],
    rgb: KeyboardRgbState,
    max_brightness: u8,
) {
    let custom_mode = model.custom_rgb_mode();
    let max_b = max_brightness.clamp(1, 9);
    let is_custom = rgb.mode == custom_mode
        || rgb.mode == MODE_PER_KEY_OEM
        || rgb.mode == MODE_PER_KEY_F68
        || rgb.mode == MODE_PER_KEY_ALT;
    if rgb.mode == 0 {
        block[OFF_SELF_DEFINE] = 0;
        block[OFF_ACTIVE_MODE] = 0;
    } else if is_custom {
        block[OFF_SELF_DEFINE] = 1;
        block[OFF_ACTIVE_MODE] = custom_mode;
        block[OFF_CUSTOM_GROUP] = 0x20;
        let bri = rgb.brightness.min(max_b);
        match model {
            AulaModel::F99 | AulaModel::F99Pro => block[OFF_F99_CUSTOM_BRIGHT] = bri,
            _ => {
                if let Some(off) = led_effect_slot_offset_in_block(block, custom_mode) {
                    block[off] = bri;
                }
            }
        }
    } else {
        let hw = normalize_bytech_rgb_mode(rgb.mode.clamp(1, 18));
        block[OFF_SELF_DEFINE] = 0;
        block[OFF_ACTIVE_MODE] = hw;
        if let Some(off) = led_effect_slot_offset_in_block(block, hw) {
            block[off] = rgb.brightness.min(max_b);
            let color_nibble = if rgb.dazzle { COLOR_NIBBLE_DAZZLE } else { 0 };
            block[off + 1] = (rgb.speed.min(4) << 4) | color_nibble;
        }
    }
}

/// Apply `KeyboardRgbState` into a 128B LED block in-place (AULA F75).
#[cfg_attr(not(test), allow(dead_code))]
pub fn encode_rgb_into_led_block(block: &mut [u8; LED_BLOCK_LEN], rgb: KeyboardRgbState) {
    encode_rgb_into_led_block_for(AulaModel::F75, block, rgb, 9);
}

/// Apply hardware key debounce level (`block[3]`, `0..=4`, ~1–5 ms) into a 128B LED block in-place.
pub fn encode_aula_debounce_into_led_block(block: &mut [u8; LED_BLOCK_LEN], level: u8) -> u8 {
    let clamped = level.min(4);
    block[OFF_DEBOUNCE] = clamped;
    clamped
}

/// Apply Win-Lock and OS mode (Windows/Mac) into a 128B LED block in-place.
///
/// Preserves Android OS mode (`block[27] == 1`) if Mac mode was not actively toggled off.
pub fn encode_options_into_led_block(
    block: &mut [u8; LED_BLOCK_LEN],
    win_lock: bool,
    mac_mode: bool,
    prev_mac_mode: bool,
) {
    block[OFF_WIN_LOCK] = u8::from(win_lock);
    if mac_mode {
        block[OFF_OS_MODE] = 2;
    } else if prev_mac_mode || block[OFF_OS_MODE] != 1 {
        block[OFF_OS_MODE] = 0;
    }
}

/// Apply wireless sleep timer (30s units, `0..=40` = 0..1200s) into a 128B LED block in-place.
pub fn encode_sleep_into_led_block(block: &mut [u8; LED_BLOCK_LEN], secs: u16) -> u16 {
    let units = (secs / 30).min(40) as u8;
    block[OFF_SLEEP_30S] = units;
    (units as u16) * 30
}

/// Apply Knob mode (only when `model.has_knob()`) and Side/Ambient Light Strip mode
/// (only when `model.has_side_bar()`) into a 128B LED block without clobbering unused bytes
/// on models that lack those features (`F87`, `F87Pro`, `F68`).
pub fn encode_aula_extras_into_led_block_for(
    model: AulaModel,
    block: &mut [u8; LED_BLOCK_LEN],
    knob_mode: u8,
    side_bar_mode: u8,
) {
    if model.has_knob() {
        block[OFF_KNOB_MODE] = knob_mode.min(1);
    }
    if model.has_side_bar() {
        let side = side_bar_mode.min(3);
        match model {
            AulaModel::F75 => {
                block[OFF_SIDE_BAR] = side;
            }
            AulaModel::F99 | AulaModel::F99Pro => {
                block[OFF_F99_AMBIENT_MODE] = side;
                if side > 0 && block[OFF_F99_AMBIENT_BRIGHT] == 0 {
                    block[OFF_F99_AMBIENT_BRIGHT] = 4;
                }
            }
            AulaModel::F87 | AulaModel::F87Pro | AulaModel::F68 => {}
        }
    }
}

/// Apply Knob mode (`0`=Media, `1`=Lighting) and Side Light Bar mode (`0..=3`) into a 128B LED block (F75).
#[cfg_attr(not(test), allow(dead_code))]
pub fn encode_aula_extras_into_led_block(
    block: &mut [u8; LED_BLOCK_LEN],
    knob_mode: u8,
    side_bar_mode: u8,
) {
    encode_aula_extras_into_led_block_for(AulaModel::F75, block, knob_mode, side_bar_mode);
}

/// Encode per-key RGB into 3 planar 126-byte arrays for `model`.
pub fn encode_per_key_planes_for(
    model: AulaModel,
    per_key_rgb: &[(u8, u8, u8)],
    wired: bool,
) -> Vec<u8> {
    let len = if wired {
        PER_KEY_WIRED_LEN
    } else {
        PER_KEY_PLANES_LEN
    };
    let mut buf = vec![0u8; len];
    for idx in 0..LED_COUNT {
        if model == AulaModel::F75 && idx == KNOB_MATRIX_SLOT {
            continue;
        }
        let (r, g, b) = per_key_rgb.get(idx).copied().unwrap_or((0, 0, 0));
        buf[idx] = r;
        buf[LED_COUNT + idx] = g;
        buf[LED_COUNT * 2 + idx] = b;
    }
    buf
}

/// Encode per-key RGB into 3 planar 126-byte arrays (AULA F75).
#[cfg_attr(not(test), allow(dead_code))]
pub fn encode_per_key_planes(per_key_rgb: &[(u8, u8, u8)], wired: bool) -> Vec<u8> {
    encode_per_key_planes_for(AulaModel::F75, per_key_rgb, wired)
}

/// Decode 3 planar 126-byte RGB arrays (`>= 378` bytes) into a 128-entry `per_key_rgb` vector.
pub fn decode_per_key_planes_for(model: AulaModel, buf: &[u8]) -> Vec<(u8, u8, u8)> {
    let mut out = vec![(0u8, 0u8, 0u8); 128];
    if buf.len() < PER_KEY_PLANES_LEN {
        return out;
    }
    for (idx, dst) in out.iter_mut().enumerate().take(LED_COUNT) {
        if model == AulaModel::F75 && idx == KNOB_MATRIX_SLOT {
            continue;
        }
        *dst = (buf[idx], buf[LED_COUNT + idx], buf[LED_COUNT * 2 + idx]);
    }
    out
}

/// Decode 3 planar 126-byte RGB arrays (`>= 378` bytes) into a 128-entry `per_key_rgb` vector (F75).
#[cfg_attr(not(test), allow(dead_code))]
pub fn decode_per_key_planes(buf: &[u8]) -> Vec<(u8, u8, u8)> {
    decode_per_key_planes_for(AulaModel::F75, buf)
}

/// Convert a GearApp internal 4-byte keymap entry into AULA Sinowealth wire format (`SPEC.md` §4.3).
pub fn encode_aula_keymap_entry(entry: [u8; 4]) -> [u8; 4] {
    match entry[0] {
        // Standard key, pure modifier (0xE0..=0xE7), or modifier+key combo -> [00, mod, 00, hid].
        0 => {
            let mod_mask = entry[1];
            let key = entry[2];
            if (0xE0..=0xE7).contains(&key) {
                let bit = 1u8 << (key - 0xE0);
                [0x00, mod_mask | bit, 0x00, 0x00]
            } else {
                [0x00, mod_mask, 0x00, key]
            }
        }
        // Mouse button: GearApp [1, btn, 0, 0] (or legacy Akko [1, 0, 240..=244, 0]) -> [01, btn, 01, 00].
        1 => {
            let btn = if entry[1] != 0 {
                entry[1]
            } else if (240..=244).contains(&entry[2]) {
                entry[2] - 239
            } else {
                0
            };
            [0x01, btn, 0x01, 0x00]
        }
        // Consumer / Media: GearApp [3, 0, lo, hi] -> AULA wire [02, 00, hi, lo].
        3 => [0x02, 0x00, entry[3], entry[2]],
        // Macro trigger: GearApp [9, mode, idx, count] -> AULA wire [03, mode, count, idx].
        9 => [0x03, entry[1], entry[3], entry[2]],
        // Fn / Fn2 layer shift: GearApp [10, 1, 0, 0] -> [0D, 00, 00, 00]; [10, 2, 0, 0] -> [0D, 01, 00, 00].
        10 => [0x0D, entry[1].saturating_sub(1), 0x00, 0x00],
        // System / built-in Fn special (0x07): lossless [11, b1, b2, b3] -> [07, b1, b2, b3].
        11 => [0x07, entry[1], entry[2], entry[3]],
        // Onboard lighting / built-in Fn (0x08): lossless [12, b1, b2, b3] -> [08, b1, b2, b3].
        12 => [0x08, entry[1], entry[2], entry[3]],
        // Unknown / disabled.
        _ => [0x00, 0x00, 0x00, 0x00],
    }
}

/// Convert a GearApp internal 4-byte keymap entry for a specific Layer-0 matrix slot and model.
pub fn encode_aula_keymap_entry_for_slot_model(
    model: AulaModel,
    slot: usize,
    entry: [u8; 4],
) -> [u8; 4] {
    if model == AulaModel::F75 && slot == KNOB_MATRIX_SLOT && entry == [3, 0, 0xE2, 0] {
        return [0x07, 0x00, 0x00, 0x1D];
    }
    encode_aula_keymap_entry(entry)
}

/// Convert a GearApp internal 4-byte keymap entry for a specific Layer-0 matrix slot (AULA F75).
#[cfg_attr(not(test), allow(dead_code))]
pub fn encode_aula_keymap_entry_for_slot(slot: usize, entry: [u8; 4]) -> [u8; 4] {
    encode_aula_keymap_entry_for_slot_model(AulaModel::F75, slot, entry)
}

/// Convert an AULA Sinowealth 4-byte wire keymap entry into GearApp internal `[u8; 4]` format
/// (`SPEC.md` §4.3).
///
/// Decodes all standard, modifier, combo (both byte orders), mouse (both forms), consumer
/// (canonical & `HV` swapped forms), macro (`0x03`), Fn/Fn2 (`0x0D`), system (`0x07` -> `11`),
/// and lighting (`0x08` -> `12`) entries losslessly. Any other opaque `b0` (such as F87 advanced
/// keys `0x20..=0x22`) stays preserved in the cached raw 512B layer buffer during RMW writes.
pub fn decode_aula_keymap_entry(wire: [u8; 4]) -> [u8; 4] {
    match wire[0] {
        0x00 => {
            let mod_mask = wire[1];
            let hid = if wire[3] != 0 { wire[3] } else { wire[2] };
            if hid == 0 && mod_mask != 0 && mod_mask.is_power_of_two() {
                let key = 0xE0 + mod_mask.trailing_zeros() as u8;
                [0, 0, key, 0]
            } else {
                [0, mod_mask, hid, 0]
            }
        }
        // Mouse buttons: both [01, btn, 01, 00] and [01, btn, 00, 01] -> [1, btn, 0, 0].
        0x01 => [1, wire[1], 0, 0],
        // Consumer / Media: canonical [02, 00, hi, lo] and swapped HV forms -> [3, 0, lo, hi].
        0x02 => {
            let (hi, lo) = (wire[2], wire[3]);
            if hi != 0
                && lo == 0
                && matches!(
                    hi,
                    0x6F | 0x70 | 0xB5 | 0xB6 | 0xB7 | 0xCD | 0xE2 | 0xE9 | 0xEA
                )
            {
                [3, 0, hi, 0]
            } else if matches!(
                (hi, lo),
                (0x83, 0x01)
                    | (0x8A, 0x01)
                    | (0x92, 0x01)
                    | (0x94, 0x01)
                    | (0x23, 0x02)
                    | (0x2A, 0x02)
            ) {
                [3, 0, hi, lo]
            } else {
                [3, 0, lo, hi]
            }
        }
        // Macro trigger: [03, mode, count, idx] -> [9, mode, idx, count].
        0x03 => [9, wire[1], wire[3], wire[2]],
        // System / built-in Fn special: [07, b1, b2, b3] -> [11, b1, b2, b3] (lossless).
        0x07 => [11, wire[1], wire[2], wire[3]],
        // Onboard lighting / built-in Fn: [08, b1, b2, b3] -> [12, b1, b2, b3] (lossless).
        0x08 => [12, wire[1], wire[2], wire[3]],
        // Fn / Fn2 shift: [0D, 00, 00, 00] -> [10, 1, 0, 0]; [0D, 01, 00, 00] -> [10, 2, 0, 0].
        0x0D => [10, wire[1].saturating_add(1), 0, 0],
        // Other opaque codes (e.g. 0x20/0x21/0x22 advanced keys on F87) preserved in raw buffer.
        _ => [0, 0, 0, 0],
    }
}

/// Decode a raw AULA keymap layer buffer (504B or 512B) into a 128-entry GearApp keymap.
pub fn decode_aula_keymap_layer(raw: &[u8]) -> Vec<[u8; 4]> {
    let mut out = vec![[0u8; 4]; 128];
    let slots = (raw.len() / 4).min(LED_COUNT);
    for (slot, dst) in out.iter_mut().enumerate().take(slots) {
        let off = slot * 4;
        let wire = [raw[off], raw[off + 1], raw[off + 2], raw[off + 3]];
        *dst = decode_aula_keymap_entry(wire);
    }
    out
}

// ── Unit Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::super::{default_aula_f75_state, default_aula_f99_state, default_aula_model_state};
    use super::*;

    #[test]
    fn psd_matching_accepts_all_six_aula_models_and_rejects_mchose_and_siblings() {
        // 1. AULA F75 / F75 Pro (including all legacy revisions)
        for psd in [
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xCD], // Tri-mode (hub.aulacn.com / KB.ini)
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xC6], // Legacy rev
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xE1], // Wired-only
            [0x03, 0x00, 0x00, 0x00, 0x01, 0x91], // F75 KR
            [0x03, 0x00, 0x00, 0x00, 0x03, 0xC2], // Wild rev
            [0x03, 0x00, 0x00, 0x00, 0x03, 0x66], // Wild rev
        ] {
            assert!(is_aula_f75_psd(&psd), "expected F75 match for {psd:02X?}");
            assert_eq!(detect_aula_model(&psd), Some(AulaModel::F75));
        }

        // 2. AULA F87
        assert_eq!(
            detect_aula_model(&[0x03, 0x00, 0x00, 0x00, 0x00, 0x8F]),
            Some(AulaModel::F87)
        );

        // 3. AULA F87 Pro (current + legacy 00 0B)
        for psd in [
            [0x03, 0x00, 0x00, 0x00, 0x03, 0xE3],
            [0x03, 0x00, 0x00, 0x00, 0x00, 0x0B],
        ] {
            assert_eq!(detect_aula_model(&psd), Some(AulaModel::F87Pro));
        }

        // 4. AULA F99 (tri-mode + legacy revs)
        for psd in [
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xA4], // Tri-Mode
            [0x03, 0x00, 0x00, 0x00, 0x00, 0x9A], // Wired / alt batch
            [0x03, 0x00, 0x00, 0x00, 0x03, 0xC3], // Noctis
        ] {
            assert!(is_aula_f99_psd(&psd), "expected F99 match for {psd:02X?}");
            assert!(!is_aula_f75_psd(&psd), "F99 must NOT match F75: {psd:02X?}");
            assert_eq!(detect_aula_model(&psd), Some(AulaModel::F99));
        }

        // 5. AULA F99 Pro
        assert_eq!(
            detect_aula_model(&[0x03, 0x00, 0x00, 0x00, 0x01, 0x58]),
            Some(AulaModel::F99Pro)
        );

        // 6. AULA F68
        assert_eq!(
            detect_aula_model(&[0x06, 0x00, 0x00, 0x00, 0x00, 0xB6]),
            Some(AulaModel::F68)
        );
        assert!(is_aula_f68_vid_pid(AULA_WIRED_VID, AULA_F68_WIRED_PID));
        assert!(is_aula_f68_vid_pid(
            AULA_F68_DONGLE_VID,
            AULA_F68_DONGLE_PID
        ));
        assert!(!is_aula_f68_vid_pid(AULA_WIRED_VID, AULA_WIRED_PID));
        assert!(!is_aula_f68_vid_pid(AULA_DONGLE_VID, AULA_DONGLE_PID));

        // MCHOSE & unrelated Sinowealth boards MUST be rejected
        for other in [
            [0x03, 0x00, 0x00, 0x00, 0x01, 0x15], // MCHOSE G75 Pro
            [0x03, 0x00, 0x00, 0x00, 0x03, 0x35], // MCHOSE G75 V2 (1K)
            [0x03, 0x00, 0x00, 0x00, 0x01, 0x20], // Unlisted MCHOSE / sibling
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xBE], // Kreo Swarm
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xA3], // LEOBOG Hi75C Pro
            [0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // Uninitialized / empty
            [0x03, 0x01, 0x00, 0x00, 0x00, 0xCD], // Non-zero byte 1
        ] {
            assert!(!is_aula_f75_psd(&other), "F75 must reject {other:02X?}");
            assert!(!is_aula_f99_psd(&other), "F99 must reject {other:02X?}");
            assert_eq!(detect_aula_model(&other), None, "must reject {other:02X?}");
        }
        assert_eq!(detect_aula_model(&[0x03, 0x00, 0x00]), None);
    }

    #[test]
    fn f68_uses_0x113_custom_mode_and_does_not_clobber_knob_or_sidebar() {
        let mut block = [0u8; LED_BLOCK_LEN];
        block[3] = 3; // debounce level 3
        block[18] = 0xAA; // unused side bar byte on F68
        block[26] = 0xBB; // unused knob byte on F68
        block[28] = 0xCC; // unused ambient byte on F68
        block[56] = 0xFF;
        block[57] = 0xFF;
        block[126] = 0x5A;
        block[127] = 0xA5;

        // Encoding extras on F68 / F87 / F87Pro must NOT clobber knob (26) or side bar (18/28)
        for no_extra_model in [AulaModel::F68, AulaModel::F87, AulaModel::F87Pro] {
            let mut b = block;
            encode_aula_extras_into_led_block_for(no_extra_model, &mut b, 1, 3);
            assert_eq!(b[18], 0xAA);
            assert_eq!(b[26], 0xBB);
            assert_eq!(b[28], 0xCC);
        }

        // F68 custom LED mode encodes as 0x113 (block[9]=1, block[10]=19)
        let f68_pk = KeyboardRgbState {
            mode: MODE_PER_KEY_F68,
            brightness: 4,
            speed: 2,
            color: (0x38, 0x98, 0xFF),
            dazzle: false,
            option: 0,
        };
        encode_rgb_into_led_block_for(AulaModel::F68, &mut block, f68_pk, 4);
        assert_eq!(block[OFF_SELF_DEFINE], 1);
        assert_eq!(block[OFF_ACTIVE_MODE], 19);
        assert_eq!(block[led_effect_slot_offset(19).unwrap()], 4);

        let mut kb_f68 = default_aula_model_state(AulaModel::F68, true);
        let tab = default_rgb_tab(false);
        decode_led_block_into_state(AulaModel::F68, &block, &tab, &mut kb_f68);
        assert_eq!(kb_f68.rgb.mode, 19);
        assert_eq!(kb_f68.rgb.brightness, 4);
        assert_eq!(kb_f68.aula_debounce_level, Some(3));
        assert_eq!(kb_f68.aula_knob_mode, None);
        assert_eq!(kb_f68.aula_side_bar_mode, None);

        // Meanwhile F87 / F75 / F99Pro use 0x115 (block[9]=1, block[10]=21)
        let mut block_f87 = block;
        let f87_pk = KeyboardRgbState {
            mode: MODE_PER_KEY_OEM,
            brightness: 3,
            speed: 2,
            color: (0x38, 0x98, 0xFF),
            dazzle: false,
            option: 0,
        };
        encode_rgb_into_led_block_for(AulaModel::F87, &mut block_f87, f87_pk, 4);
        assert_eq!(block_f87[OFF_SELF_DEFINE], 1);
        assert_eq!(block_f87[OFF_ACTIVE_MODE], 21);
        assert_eq!(block_f87[led_effect_slot_offset(21).unwrap()], 3);

        let mut kb_f87 = default_aula_model_state(AulaModel::F87, false);
        decode_led_block_into_state(AulaModel::F87, &block_f87, &tab, &mut kb_f87);
        assert_eq!(kb_f87.rgb.mode, 21);
        assert_eq!(kb_f87.rgb.brightness, 3);
        assert_eq!(kb_f87.aula_debounce_level, Some(3));
    }

    #[test]
    fn f99_and_f99_pro_led_block_uses_ambient_strip_28_and_custom_brightness_117() {
        let mut block = [0u8; LED_BLOCK_LEN];
        block[3] = 1; // debounce level 1
        block[26] = 0x77; // Untouched knob byte on F99
        block[28] = 2; // Ambient strip mode (Breathing/Gradient)
        block[30] = 0; // Strip brightness starts 0
        block[126] = 0x5A;
        block[127] = 0xA5;

        // Encoding F99 extras writes offset 28, ensures brightness at 30, and never clobbers 26
        encode_aula_extras_into_led_block_for(AulaModel::F99, &mut block, 1, 3);
        assert_eq!(block[26], 0x77);
        assert_eq!(block[OFF_F99_AMBIENT_MODE], 3);
        assert_eq!(block[OFF_F99_AMBIENT_BRIGHT], 4);

        // Encoding F99 Pro extras writes BOTH knob (26) and ambient strip (28)
        let mut pro_block = block;
        encode_aula_extras_into_led_block_for(AulaModel::F99Pro, &mut pro_block, 1, 2);
        assert_eq!(pro_block[OFF_KNOB_MODE], 1);
        assert_eq!(pro_block[OFF_F99_AMBIENT_MODE], 2);

        // Encoding F99 per-key mode 21 writes custom brightness at 0x75 (117)
        let pk_rgb = KeyboardRgbState {
            mode: MODE_PER_KEY_OEM,
            brightness: 4,
            speed: 2,
            color: (0x38, 0x98, 0xFF),
            dazzle: false,
            option: 0,
        };
        encode_rgb_into_led_block_for(AulaModel::F99, &mut block, pk_rgb, 4);
        assert_eq!(block[OFF_SELF_DEFINE], 1);
        assert_eq!(block[OFF_ACTIVE_MODE], MODE_PER_KEY_OEM);
        assert_eq!(block[OFF_F99_CUSTOM_BRIGHT], 4);

        let mut kb = default_aula_f99_state(true);
        let tab = default_rgb_tab(false);
        apply_led_block_to_state_for(AulaModel::F99, &block, &tab, &mut kb);
        assert_eq!(kb.rgb.mode, MODE_PER_KEY_OEM);
        assert_eq!(kb.rgb.brightness, 4);
        assert_eq!(kb.max_brightness, 4);
        assert_eq!(kb.aula_debounce_level, Some(1));
        assert_eq!(kb.aula_knob_mode, None);
        assert_eq!(kb.aula_side_bar_mode, Some(3));

        // If hardware already reports brightness > 4 on F99, max_brightness scales up to 9
        block[OFF_F99_CUSTOM_BRIGHT] = 8;
        apply_led_block_to_state_for(AulaModel::F99, &block, &tab, &mut kb);
        assert_eq!(kb.max_brightness, 9);
        assert_eq!(kb.rgb.brightness, 8);
    }

    #[test]
    fn debounce_block3_rmw_clamps_and_preserves_other_bytes() {
        let mut block = [0u8; LED_BLOCK_LEN];
        block[1] = 0x05;
        block[3] = 0x02;
        block[24] = 10;
        block[126] = 0x5A;
        block[127] = 0xA5;

        assert_eq!(encode_aula_debounce_into_led_block(&mut block, 0), 0);
        assert_eq!(block[OFF_DEBOUNCE], 0);
        assert_eq!(encode_aula_debounce_into_led_block(&mut block, 4), 4);
        assert_eq!(block[OFF_DEBOUNCE], 4);
        // Clamped above 4
        assert_eq!(encode_aula_debounce_into_led_block(&mut block, 9), 4);
        assert_eq!(block[OFF_DEBOUNCE], 4);
        // Other bytes & trailer untouched
        assert_eq!(block[1], 0x05);
        assert_eq!(block[24], 10);
        assert!(is_valid_led_block(&block));

        let mut kb = default_aula_f75_state(false);
        decode_led_block_into_state(AulaModel::F75, &block, &default_rgb_tab(true), &mut kb);
        assert_eq!(kb.aula_debounce_level, Some(4));

        // Out-of-range firmware byte clamps cleanly on decode
        block[OFF_DEBOUNCE] = 0xFF;
        decode_led_block_into_state(AulaModel::F75, &block, &default_rgb_tab(true), &mut kb);
        assert_eq!(kb.aula_debounce_level, Some(4));
    }

    #[test]
    fn wired_520b_packet_framing_matches_spec() {
        // Wired PSD query: [0x06, 0x82, 0x01, 0x00, 0x01, 0x00, 0x06, 0x00, 0...]
        let psd_req = build_wired_packet(WCMD_READ_PSD, 0x01, 1, 0, 6, &[]);
        assert_eq!(psd_req.len(), 520);
        assert_eq!(
            &psd_req[..8],
            &[0x06, 0x82, 0x01, 0x00, 0x01, 0x00, 0x06, 0x00]
        );
        assert!(psd_req[8..].iter().all(|&b| b == 0));

        // Wired 0x83 Fn keymap read: len = 504 (0x01F8 = [0xF8, 0x01]), sub = 1
        let fn_req = build_wired_packet(WCMD_KEYMAP | 0x80, 1, 1, 0, KEYMAP_DONGLE_LEN as u16, &[]);
        assert_eq!(
            &fn_req[..8],
            &[0x06, 0x83, 0x01, 0x00, 0x01, 0x00, 0xF8, 0x01]
        );

        // Per-key 384B (0x0180 LE)
        let payload = [0xAA; 16];
        let pk = build_wired_packet(WCMD_PER_KEY, 0x00, 1, 0, 384, &payload);
        assert_eq!(&pk[..8], &[0x06, 0x06, 0x00, 0x00, 0x01, 0x00, 0x80, 0x01]);
        assert_eq!(&pk[8..24], &payload);
    }

    #[test]
    fn dongle_20b_chunking_indexed_reassembly_and_nak_detection() {
        // 2.4G PSD probe: [0x13, 0x05, 0x01, 0x00, 0x00, ..., 0x19]
        let psd = build_dongle_packet(DCMD_PSD, 1, 0, 0, &[]);
        assert_eq!(psd.len(), 20);
        assert_eq!(&psd[..5], &[0x13, 0x05, 0x01, 0x00, 0x00]);
        assert_eq!(psd[19], 0x19);

        // Link status probe: [0x13, 0x07, 0x01, 0x00, 0x00, ..., 0x1B]
        let link = build_dongle_packet(DCMD_LINK_STATUS, 1, 0, 0, &[]);
        assert_eq!(link[19], 0x1B);

        // 128-byte LED block chunks into ceil(128 / 14) = 10 packets (last packet has 2 bytes)
        let data: Vec<u8> = (0u8..128).collect();
        let pkts = chunk_dongle_payload(DCMD_LED_BLOCK, 2, &data);
        assert_eq!(pkts.len(), 10);
        assert_eq!(pkts[0][2], 10);
        assert_eq!(pkts[0][3], 0);
        assert_eq!(pkts[0][4], (2 << 4) | 14);
        assert_eq!(&pkts[0][5..19], &data[0..14]);
        assert_eq!(pkts[9][3], 9);
        assert_eq!(pkts[9][4], (2 << 4) | 2);
        assert_eq!(&pkts[9][5..7], &data[126..128]);
        for p in &pkts {
            assert_eq!(p[19], dongle_checksum(&p[..19]));
        }

        // Out-of-order 36-packet Layer 1 reassembly preserves all 14B per packet (no mid-stream trim!)
        let mut expected_504 = vec![0u8; KEYMAP_DONGLE_LEN];
        expected_504[0..4].copy_from_slice(&[0x07, 0x00, 0x00, 0x05]);
        // Chunk 1 has trailing zeros — must NOT shift chunk 2's offset!
        expected_504[14..18].copy_from_slice(&[0x08, 0x01, 0x00, 0x00]);
        expected_504[500..504].copy_from_slice(&[0x0D, 0x00, 0x00, 0x00]);

        let total_pkts = expected_504.len() / DONGLE_MAX_CHUNK; // 36
        let mut slots: Vec<Option<[u8; DONGLE_MAX_CHUNK]>> = vec![None; total_pkts];
        // Insert in reverse order to verify out-of-order reassembly
        for idx in (0..total_pkts).rev() {
            let mut c = [0u8; DONGLE_MAX_CHUNK];
            c.copy_from_slice(&expected_504[idx * 14..(idx + 1) * 14]);
            slots[idx] = Some(c);
        }
        let reassembled = reassemble_dongle_chunks(&slots, total_pkts).unwrap();
        assert_eq!(reassembled, expected_504);

        // Missing packet returns None
        slots[17] = None;
        assert!(reassemble_dongle_chunks(&slots, total_pkts).is_none());

        // NAK detection
        let mut ack = [0u8; 20];
        ack[0] = 0x13;
        ack[1] = 0x04;
        ack[2] = 0x0A;
        assert!(!is_dongle_nak(&ack));
        ack[2] = 0x8A;
        assert!(is_dongle_nak(&ack));
    }

    #[test]
    fn led_block_rmw_preserves_unknown_bytes_and_validates_magic() {
        let mut block = [0u8; LED_BLOCK_LEN];
        assert!(!is_valid_led_block(&block));

        // Populate factory/unknown bytes that MUST never be clobbered
        block[0] = 0x00;
        block[1] = 0x03; // polling_level
        block[3] = 0x02; // debounce
        block[27] = 0x01; // Android OS mode
        block[126] = 0x5A;
        block[127] = 0xA5;
        assert!(is_valid_led_block(&block));

        // Toggle Win lock WITHOUT touching Mac mode -> Android (1) preserved!
        encode_options_into_led_block(&mut block, true, false, false);
        assert_eq!(block[OFF_WIN_LOCK], 1);
        assert_eq!(block[OFF_OS_MODE], 1);

        // Enable Mac mode -> 2, then disable Mac mode -> 0 (Windows)
        encode_options_into_led_block(&mut block, true, true, false);
        assert_eq!(block[OFF_OS_MODE], 2);
        encode_options_into_led_block(&mut block, false, false, true);
        assert_eq!(block[OFF_WIN_LOCK], 0);
        assert_eq!(block[OFF_OS_MODE], 0);

        // Sleep timer in 30s units (clamped to 40 = 1200s)
        assert_eq!(encode_sleep_into_led_block(&mut block, 180), 180);
        assert_eq!(block[OFF_SLEEP_30S], 6);
        assert_eq!(encode_sleep_into_led_block(&mut block, 9999), 1200);
        assert_eq!(block[OFF_SLEEP_30S], 40);

        // Knob mode + Side light bar mode
        encode_aula_extras_into_led_block(&mut block, 1, 3);
        assert_eq!(block[OFF_KNOB_MODE], 1);
        assert_eq!(block[OFF_SIDE_BAR], 3);

        // Built-in RGB effect 11 (Neon Stream), custom color via RgbTab
        let mut rgb_tab = default_rgb_tab(true);
        set_rgb_tab_slot0(&mut rgb_tab, 11, (0x12, 0x34, 0x56), true);
        assert_eq!(rgb_tab[506], 0x5A);
        assert_eq!(rgb_tab[507], 0xA5);

        let rgb_in = KeyboardRgbState {
            mode: 11,
            brightness: 8,
            speed: 4,
            color: (0x12, 0x34, 0x56),
            dazzle: false,
            option: 0,
        };
        encode_rgb_into_led_block(&mut block, rgb_in);
        let slot11 = led_effect_slot_offset(11).unwrap();
        assert_eq!(slot11, 78); // 58 + 2*(11-1)
        assert_eq!(block[OFF_SELF_DEFINE], 0);
        assert_eq!(block[OFF_ACTIVE_MODE], 11);
        assert_eq!(block[slot11], 8);
        assert_eq!(block[slot11 + 1], 4 << 4);

        // Decode back into KeyboardState
        let mut kb = default_aula_f75_state(false);
        apply_led_block_to_state(&block, &rgb_tab, &mut kb);
        assert_eq!(kb.rgb.mode, 11);
        assert_eq!(kb.rgb.brightness, 8);
        assert_eq!(kb.rgb.speed, 4);
        assert!(!kb.rgb.dazzle);
        assert_eq!(kb.rgb.color, (0x12, 0x34, 0x56));
        assert_eq!(kb.aula_debounce_level, Some(2));
        assert_eq!(kb.aula_knob_mode, Some(1));
        assert_eq!(kb.aula_side_bar_mode, Some(3));
        assert_eq!(kb.sleep.rf24_idle_secs, 1200);
        assert!(!kb.win_key_lock);
        assert!(!kb.mac_mode);

        // Per-key mode 21 encoding
        let pk_rgb = KeyboardRgbState {
            mode: 21,
            brightness: 7,
            speed: 2,
            color: (0xFF, 0x00, 0x00),
            dazzle: false,
            option: 0,
        };
        encode_rgb_into_led_block(&mut block, pk_rgb);
        assert_eq!(block[OFF_SELF_DEFINE], 1);
        assert_eq!(block[OFF_ACTIVE_MODE], 21);
        assert_eq!(block[OFF_CUSTOM_GROUP], 0x20);
        assert_eq!(block[led_effect_slot_offset(21).unwrap()], 7);

        // Unknown/factory bytes strictly untouched!
        assert_eq!(block[0], 0x00);
        assert_eq!(block[1], 0x03);
        assert_eq!(block[3], 0x02);
        assert_eq!(block[126], 0x5A);
        assert_eq!(block[127], 0xA5);
    }

    #[test]
    fn per_key_planar_rgb_roundtrips_wired_and_dongle() {
        let mut colors = vec![(0u8, 0u8, 0u8); 128];
        colors[0] = (0xFF, 0x10, 0x20); // Esc
        colors[14] = (0x38, 0x98, 0xFF); // W
        colors[89] = (0x00, 0xEE, 0x44); // Right arrow
        colors[KNOB_MATRIX_SLOT] = (0xAA, 0xBB, 0xCC); // Knob has no LED -> masked out

        let wired_buf = encode_per_key_planes(&colors, true);
        assert_eq!(wired_buf.len(), 384);
        assert_eq!(&wired_buf[378..384], &[0; 6]);
        assert_eq!(wired_buf[14], 0x38);
        assert_eq!(wired_buf[126 + 14], 0x98);
        assert_eq!(wired_buf[252 + 14], 0xFF);
        assert_eq!(wired_buf[KNOB_MATRIX_SLOT], 0);

        let decoded_w = decode_per_key_planes(&wired_buf);
        assert_eq!(decoded_w[0], (0xFF, 0x10, 0x20));
        assert_eq!(decoded_w[14], (0x38, 0x98, 0xFF));
        assert_eq!(decoded_w[89], (0x00, 0xEE, 0x44));
        assert_eq!(decoded_w[KNOB_MATRIX_SLOT], (0, 0, 0));

        let dongle_buf = encode_per_key_planes(&colors, false);
        assert_eq!(dongle_buf.len(), 378);
        let decoded_d = decode_per_key_planes(&dongle_buf);
        assert_eq!(decoded_d, decoded_w);
    }

    #[test]
    fn keymap_entry_lossless_roundtrips_all_sinowealth_opcodes() {
        // 0x00: No-op / disabled
        assert_eq!(encode_aula_keymap_entry([0, 0, 0, 0]), [0, 0, 0, 0]);
        assert_eq!(decode_aula_keymap_entry([0, 0, 0, 0]), [0, 0, 0, 0]);

        // 0x00: Normal HID key (A = 0x04)
        let w_a = encode_aula_keymap_entry([0, 0, 0x04, 0]);
        assert_eq!(w_a, [0x00, 0x00, 0x00, 0x04]);
        assert_eq!(decode_aula_keymap_entry(w_a), [0, 0, 0x04, 0]);

        // 0x00: Pure modifiers (0xE0..=0xE7)
        for bit in 0..8u8 {
            let hid = 0xE0 + bit;
            let w = encode_aula_keymap_entry([0, 0, hid, 0]);
            assert_eq!(w, [0x00, 1u8 << bit, 0x00, 0x00]);
            assert_eq!(decode_aula_keymap_entry(w), [0, 0, hid, 0]);
        }

        // 0x00: Modifier + key combo — BOTH [00, mod, 00, hid] AND [00, mod, hid, 00]!
        let w_copy = encode_aula_keymap_entry([0, 0x01, 0x06, 0]);
        assert_eq!(w_copy, [0x00, 0x01, 0x00, 0x06]);
        assert_eq!(decode_aula_keymap_entry(w_copy), [0, 0x01, 0x06, 0]);
        // Alternate HV preset byte order [00, mod, hid, 00] decodes identically & re-encodes canonically
        assert_eq!(
            decode_aula_keymap_entry([0x00, 0x01, 0x06, 0x00]),
            [0, 0x01, 0x06, 0]
        );
        assert_eq!(
            decode_aula_keymap_entry([0x00, 0x04, 0x3D, 0x00]), // Alt+F4 alt form
            [0, 0x04, 0x3D, 0]
        );
        assert_eq!(
            encode_aula_keymap_entry(decode_aula_keymap_entry([0x00, 0x04, 0x3D, 0x00])),
            [0x00, 0x04, 0x00, 0x3D]
        );

        // 0x01: Mouse buttons — BOTH [01, btn, 01, 00] AND [01, btn, 00, 01]
        for btn in 1..=5u8 {
            assert_eq!(
                decode_aula_keymap_entry([0x01, btn, 0x01, 0x00]),
                [1, btn, 0, 0]
            );
            assert_eq!(
                decode_aula_keymap_entry([0x01, btn, 0x00, 0x01]),
                [1, btn, 0, 0]
            );
            assert_eq!(
                encode_aula_keymap_entry([1, btn, 0, 0]),
                [0x01, btn, 0x01, 0x00]
            );
        }

        // 0x02: Consumer / Media — canonical AND HV swapped forms
        let w_calc = encode_aula_keymap_entry([3, 0, 0x92, 0x01]);
        assert_eq!(w_calc, [0x02, 0x00, 0x01, 0x92]);
        assert_eq!(decode_aula_keymap_entry(w_calc), [3, 0, 0x92, 0x01]);
        // Swapped 2-byte HV form 0x02009201 -> [3, 0, 0x92, 0x01] -> [0x02, 0x00, 0x01, 0x92]
        assert_eq!(
            decode_aula_keymap_entry([0x02, 0x00, 0x92, 0x01]),
            [3, 0, 0x92, 0x01]
        );
        // Swapped 1-byte HV forms (Vol+, Vol-, Mute, Play/Pause, Next, Prev, Stop, Bright+/-)
        for usage in [0x6Fu8, 0x70, 0xB5, 0xB6, 0xB7, 0xCD, 0xE2, 0xE9, 0xEA] {
            let dec_canon = decode_aula_keymap_entry([0x02, 0x00, 0x00, usage]);
            let dec_swapped = decode_aula_keymap_entry([0x02, 0x00, usage, 0x00]);
            assert_eq!(dec_canon, [3, 0, usage, 0]);
            assert_eq!(dec_swapped, [3, 0, usage, 0]);
            assert_eq!(
                encode_aula_keymap_entry(dec_swapped),
                [0x02, 0x00, 0x00, usage]
            );
        }

        // 0x03: Macro trigger [03, mode, count, idx] <-> [9, mode, idx, count]
        let w_macro = encode_aula_keymap_entry([9, 0x01, 0x02, 0x05]);
        assert_eq!(w_macro, [0x03, 0x01, 0x05, 0x02]);
        assert_eq!(decode_aula_keymap_entry(w_macro), [9, 0x01, 0x02, 0x05]);

        // 0x07: System / Built-in Fn [07, b1, b2, b3] <-> [11, b1, b2, b3] (lossless!)
        for sys in [
            [0x07, 0x00, 0x00, 0x05], // BT1
            [0x07, 0x00, 0x00, 0x1D], // Knob dual-mode Mute/Next
            [0x07, 0x01, 0x02, 0x03],
        ] {
            let dec = decode_aula_keymap_entry(sys);
            assert_eq!(dec, [11, sys[1], sys[2], sys[3]]);
            assert_eq!(encode_aula_keymap_entry(dec), sys);
        }

        // 0x08: Onboard Lighting / Built-in Fn [08, b1, b2, b3] <-> [12, b1, b2, b3] (lossless!)
        for led in [[0x08, 0x00, 0x00, 0x01], [0x08, 0x02, 0x10, 0x04]] {
            let dec = decode_aula_keymap_entry(led);
            assert_eq!(dec, [12, led[1], led[2], led[3]]);
            assert_eq!(encode_aula_keymap_entry(dec), led);
        }

        // 0x0D: Fn & Fn2 layer shift
        assert_eq!(
            encode_aula_keymap_entry([10, 1, 0, 0]),
            [0x0D, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            decode_aula_keymap_entry([0x0D, 0x00, 0x00, 0x00]),
            [10, 1, 0, 0]
        );
        assert_eq!(
            encode_aula_keymap_entry([10, 2, 0, 0]),
            [0x0D, 0x01, 0x00, 0x00]
        );
        assert_eq!(
            decode_aula_keymap_entry([0x0D, 0x01, 0x00, 0x00]),
            [10, 2, 0, 0]
        );

        // Knob slot 84 Mute binding still encodes F75 factory dual-mode knob code 07 00 00 1D
        let w_knob_default =
            encode_aula_keymap_entry_for_slot(KNOB_MATRIX_SLOT, [3, 0, 0xE2, 0x00]);
        assert_eq!(w_knob_default, [0x07, 0x00, 0x00, 0x1D]);
        // Non-knob slot encoding Mute uses standard Consumer Mute
        assert_eq!(
            encode_aula_keymap_entry_for_slot(0, [3, 0, 0xE2, 0x00]),
            [0x02, 0x00, 0x00, 0xE2]
        );

        // Raw 512B RMW preserves opaque F87 advanced-key slots (0x20/0x21/0x22) verbatim!
        let mut raw_layer = [0u8; KEYMAP_WIRED_LEN];
        raw_layer[9 * 4..9 * 4 + 4].copy_from_slice(&[0x20, 0x00, 0x00, 0x01]); // F87 SOCD slot 0
        raw_layer[7 * 4..7 * 4 + 4].copy_from_slice(&[0x07, 0x00, 0x00, 0x05]); // BT1
        raw_layer[14 * 4..14 * 4 + 4].copy_from_slice(&encode_aula_keymap_entry([0, 0, 0x52, 0]));
        let decoded = decode_aula_keymap_layer(&raw_layer);
        assert_eq!(decoded[7], [11, 0x00, 0x00, 0x05]);
        assert_eq!(decoded[14], [0, 0, 0x52, 0]);
        assert_eq!(&raw_layer[9 * 4..9 * 4 + 4], &[0x20, 0x00, 0x00, 0x01]);
    }

    #[test]
    fn dongle_battery_flags_distinguish_charging_from_battery_bit0() {
        // flags = 0x01 -> discharging on battery (bit 4 is NOT set!)
        assert_eq!(parse_dongle_battery_bytes(85, 0x01), (85, false));
        // flags = 0x10 or 0x11 -> charging via USB cable (bit 4 IS set!)
        assert_eq!(parse_dongle_battery_bytes(85, 0x10), (85, true));
        assert_eq!(parse_dongle_battery_bytes(100, 0x11), (100, true));
        // Clamp out-of-range percentage
        assert_eq!(parse_dongle_battery_bytes(120, 0x01), (100, false));

        // Full 13 0A 01 00 04 05 <pct> <flags> event packet
        let mut pkt = [0u8; 20];
        pkt[0] = 0x13;
        pkt[1] = 0x0A;
        pkt[2] = 0x01;
        pkt[4] = 0x04;
        pkt[5] = 0x05;
        pkt[6] = 72;
        pkt[7] = 0x11;
        assert_eq!(
            parse_dongle_event(&pkt),
            Some(DongleEvent::Battery(72, true))
        );

        pkt[7] = 0x01;
        assert_eq!(
            parse_dongle_event(&pkt),
            Some(DongleEvent::Battery(72, false))
        );

        // Link event: 13 0A .. .. .. 02 <online>
        pkt[5] = 0x02;
        pkt[6] = 0;
        assert_eq!(parse_dongle_event(&pkt), Some(DongleEvent::Link(false)));
        pkt[6] = 1;
        assert_eq!(parse_dongle_event(&pkt), Some(DongleEvent::Link(true)));
    }

    #[test]
    fn bytech_rgb_mode_support_matches_hub_aulacn_catalog() {
        for m in [1u8, 2, 3, 4, 5, 7, 8, 10, 11, 12, 13, 15, 16, 17] {
            assert!(
                is_supported_bytech_rgb_mode(m),
                "mode {m} should be supported"
            );
            assert_eq!(normalize_bytech_rgb_mode(m), m);
        }
        // Modes 6 (Wave), 9 (Shadow Disappear), 14 (Retinue Scanning), 18 (Rotating Storm)
        // are absent from hub.aulacn.com VDj0r1Lm.js effectMode() for all BytechMechanical boards.
        for unsupported in [6u8, 9, 14, 18] {
            assert!(
                !is_supported_bytech_rgb_mode(unsupported),
                "mode {unsupported} must be flagged unsupported"
            );
            let normalized = normalize_bytech_rgb_mode(unsupported);
            assert!(is_supported_bytech_rgb_mode(normalized));

            // Protocol encoder normalizes unsupported modes before writing to block.
            let mut block = [0u8; LED_BLOCK_LEN];
            encode_rgb_into_led_block(
                &mut block,
                KeyboardRgbState {
                    mode: unsupported,
                    brightness: 6,
                    speed: 2,
                    color: (0xFF, 0xFF, 0xFF),
                    dazzle: true,
                    option: 0,
                },
            );
            assert_eq!(block[OFF_ACTIVE_MODE], normalized);

            // Protocol decoder also normalizes raw unsupported modes from hardware/saved blocks.
            let mut raw_block = [0u8; LED_BLOCK_LEN];
            raw_block[OFF_ACTIVE_MODE] = unsupported;
            let mut kb = default_aula_f75_state(false);
            apply_led_block_to_state(&raw_block, &[], &mut kb);
            assert_eq!(kb.rgb.mode, normalized);
        }
        assert_eq!(normalize_bytech_rgb_mode(0), 0);
    }
}
