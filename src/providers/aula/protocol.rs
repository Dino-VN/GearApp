//! Pure wire-protocol codecs and safety validators for **AULA F75 / F75 Pro / F99** keyboards.
//!
//! Zero OS / HID / UI dependencies: covers PSD model verification (`AulaModel::F75` vs
//! `AulaModel::F99`), 520-byte wired Feature Report `0x06`, 20-byte 2.4G dongle Report `0x13`,
//! 128-byte LED & settings block RMW, `RgbTab` palette slots, 3-plane per-key RGB, and
//! Layer-0 / Fn keymap translation.

use crate::device::{KeyboardRgbState, KeyboardState};

/// Supported AULA keyboard models sharing the Sinowealth `258A:010C` / `3554:FA09` transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AulaModel {
    /// AULA F75 / F75 Pro (80-key 75% + rotary knob at slot 84).
    F75,
    /// AULA F99 (99-key 96% / 1800-compact with numpad, no knob, ambient strip at `0x1C..0x1F`).
    F99,
}

/// Verified 6-byte hardware PSDs for standard **AULA F99** (tri-mode, wired-only, Noctis).
pub const AULA_F99_PSDS: &[[u8; 6]] = &[
    [0x03, 0x00, 0x00, 0x00, 0x00, 0xA4], // AULA F99 Tri-Mode
    [0x03, 0x00, 0x00, 0x00, 0x00, 0x9A], // AULA F99 Wired / alt batch
    [0x03, 0x00, 0x00, 0x00, 0x03, 0xC3], // AULA F99 Noctis
];

// ── USB Identifiers & HID Interfaces ──────────────────────────────────────────

pub const AULA_WIRED_VID: u16 = 0x258A;
pub const AULA_WIRED_PID: u16 = 0x010C;
pub const AULA_WIRED_USAGE_PAGE: u16 = 0xFF00;
pub const AULA_WIRED_USAGE: u16 = 0x0001;

pub const AULA_DONGLE_VID: u16 = 0x3554;
pub const AULA_DONGLE_PID: u16 = 0xFA09;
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

pub(super) const MODE_PER_KEY_OEM: u8 = 21;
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

/// Verify the 6-byte hardware PSD belongs to a standard **AULA F99** (99-key, no knob).
///
/// Verified PSDs:
/// - `03 00 00 00 00 A4` (AULA F99 tri-mode)
/// - `03 00 00 00 00 9A` (AULA F99 wired-only / alt batch)
/// - `03 00 00 00 03 C3` (AULA F99 Noctis)
///
/// Explicitly rejects AULA F99 Pro (`03 00 00 00 01 58`, which has a rotary knob and 21 shifted slots).
pub fn is_aula_f99_psd(psd: &[u8]) -> bool {
    psd.len() >= 6 && AULA_F99_PSDS.iter().any(|known| psd[..6] == *known)
}

/// Verify the 6-byte hardware PSD belongs to an AULA F75 / F75 Pro revision.
///
/// Known verified F75 PSDs all start with `[0x03, 0x00, 0x00, 0x00]`:
/// - `03 00 00 00 00 CD` (F75 tri-mode, OpenRGB match)
/// - `03 00 00 00 00 E1` (F75 wired-only)
/// - `03 00 00 00 01 91` (F75 KR)
/// - `03 00 00 00 03 C2` / `03 00 00 00 03 66` (F75 / F75 Pro wild revs)
///
/// Rejects sibling boards sharing `258A:010C` / `3554:FA09` and the `03 00 00 00` prefix:
/// MCHOSE G75 Pro (`01 15`), MCHOSE G75 V2 (`03 35`), AULA F99 (`00 A4`/`00 9A`/`03 C3`),
/// AULA F99 Pro (`01 58`), AULA F87 Pro (`00 0B`), Kreo Swarm (`00 BE`), LEOBOG Hi75C Pro (`00 A3`).
pub fn is_aula_f75_psd(psd: &[u8]) -> bool {
    if psd.len() < 6 || psd[0] != 0x03 || psd[1] != 0x00 || psd[2] != 0x00 || psd[3] != 0x00 {
        return false;
    }
    !matches!(
        (psd[4], psd[5]),
        (0x01, 0x15) // MCHOSE G75 Pro
            | (0x03, 0x35) // MCHOSE G75 V2 (1K)
            | (0x00, 0xA4) // AULA F99 Tri-Mode
            | (0x00, 0x9A) // AULA F99 Wired
            | (0x03, 0xC3) // AULA F99 Noctis
            | (0x01, 0x58) // AULA F99 Pro (knob + shifted layout)
            | (0x00, 0x0B) // AULA F87 Pro
            | (0x00, 0xBE) // Kreo Swarm
            | (0x00, 0xA3) // LEOBOG Hi75C Pro
    )
}

/// Classify a 6-byte hardware PSD into a supported [`AulaModel`], or `None` for other boards.
pub fn detect_aula_model(psd: &[u8]) -> Option<AulaModel> {
    if is_aula_f99_psd(psd) {
        Some(AulaModel::F99)
    } else if is_aula_f75_psd(psd) {
        Some(AulaModel::F75)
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
        out.push(build_dongle_packet(
            cmd,
            total as u8,
            idx as u8,
            sub,
            chunk,
        ));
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

/// Byte offset of per-effect `(brightness, speed|color)` slot inside the 128B LED block.
pub fn led_effect_slot_offset(hw_effect: u8) -> Option<usize> {
    if (1..=34).contains(&hw_effect) {
        Some(OFF_SLOTS_BASE + 2 * (hw_effect as usize - 1))
    } else {
        None
    }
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
    let raw_mode = block[OFF_ACTIVE_MODE];
    let is_per_key = raw_mode == MODE_PER_KEY_OEM
        || raw_mode == MODE_PER_KEY_ALT
        || (block[OFF_SELF_DEFINE] == 1 && raw_mode != 0);

    if is_per_key {
        kb.rgb.mode = MODE_PER_KEY_OEM;
        let raw_b = match model {
            AulaModel::F99 => {
                let b75 = block[OFF_F99_CUSTOM_BRIGHT];
                if b75 != 0 {
                    b75
                } else {
                    block[led_effect_slot_offset(MODE_PER_KEY_OEM).unwrap_or(98)]
                }
            }
            AulaModel::F75 => block[led_effect_slot_offset(MODE_PER_KEY_OEM).unwrap_or(98)],
        };
        if model == AulaModel::F99 && raw_b > 4 {
            kb.max_brightness = 9;
        }
        kb.rgb.brightness = raw_b.min(kb.max_brightness.max(1));
        kb.rgb.dazzle = false;
    } else if raw_mode == 0 {
        kb.rgb.mode = 0;
        kb.rgb.brightness = 0;
    } else {
        let hw = raw_mode.clamp(1, 18);
        kb.rgb.mode = hw;
        if let Some(off) = led_effect_slot_offset(hw) {
            let raw_b = block[off];
            if model == AulaModel::F99 && raw_b > 4 {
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

    kb.win_key_lock = block[OFF_WIN_LOCK] != 0;
    let sleep_secs = (block[OFF_SLEEP_30S].min(40) as u16) * 30;
    kb.sleep.rf24_idle_secs = sleep_secs;
    kb.sleep.bt_idle_secs = sleep_secs;
    kb.mac_mode = block[OFF_OS_MODE] == 2;

    match model {
        AulaModel::F75 => {
            kb.aula_side_bar_mode = Some(block[OFF_SIDE_BAR].min(3));
            kb.aula_knob_mode = Some(if block[OFF_KNOB_MODE] == 1 { 1 } else { 0 });
        }
        AulaModel::F99 => {
            kb.aula_knob_mode = None;
            kb.aula_side_bar_mode = Some(block[OFF_F99_AMBIENT_MODE].min(3));
        }
    }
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

/// Apply `KeyboardRgbState` into a 128B LED block in-place for `model` (preserving unknown bytes).
pub fn encode_rgb_into_led_block_for(
    model: AulaModel,
    block: &mut [u8; LED_BLOCK_LEN],
    rgb: KeyboardRgbState,
    max_brightness: u8,
) {
    let max_b = max_brightness.clamp(1, 9);
    if rgb.mode == 0 {
        block[OFF_SELF_DEFINE] = 0;
        block[OFF_ACTIVE_MODE] = 0;
    } else if rgb.mode == MODE_PER_KEY_OEM || rgb.mode == MODE_PER_KEY_ALT {
        block[OFF_SELF_DEFINE] = 1;
        block[OFF_ACTIVE_MODE] = MODE_PER_KEY_OEM;
        block[OFF_CUSTOM_GROUP] = 0x20;
        let bri = rgb.brightness.min(max_b);
        match model {
            AulaModel::F99 => block[OFF_F99_CUSTOM_BRIGHT] = bri,
            AulaModel::F75 => {
                if let Some(off) = led_effect_slot_offset(MODE_PER_KEY_OEM) {
                    block[off] = bri;
                }
            }
        }
    } else {
        let hw = rgb.mode.clamp(1, 18);
        block[OFF_SELF_DEFINE] = 0;
        block[OFF_ACTIVE_MODE] = hw;
        if let Some(off) = led_effect_slot_offset(hw) {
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

/// Apply Knob mode (F75 only) and Side/Ambient Light Strip mode into a 128B LED block.
pub fn encode_aula_extras_into_led_block_for(
    model: AulaModel,
    block: &mut [u8; LED_BLOCK_LEN],
    knob_mode: u8,
    side_bar_mode: u8,
) {
    let side = side_bar_mode.min(3);
    match model {
        AulaModel::F75 => {
            block[OFF_KNOB_MODE] = knob_mode.min(1);
            block[OFF_SIDE_BAR] = side;
        }
        AulaModel::F99 => {
            block[OFF_F99_AMBIENT_MODE] = side;
            if side > 0 && block[OFF_F99_AMBIENT_BRIGHT] == 0 {
                block[OFF_F99_AMBIENT_BRIGHT] = 4;
            }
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

/// Convert a GearApp internal 4-byte keymap entry into AULA F75 wire format.
pub fn encode_aula_keymap_entry(entry: [u8; 4]) -> [u8; 4] {
    match entry[0] {
        // Standard key, pure modifier (0xE0..=0xE7), or modifier+key combo.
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
        // Consumer / Media: GearApp stores [3, 0, lo, hi] -> AULA wire [0x02, 0x00, hi, lo].
        3 => [0x02, 0x00, entry[3], entry[2]],
        // Fn layer shift key: GearApp [10, 1, 0, 0] -> AULA wire [0x0D, 0x00, 0x00, 0x00].
        10 => [0x0D, 0x00, 0x00, 0x00],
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

/// Convert an AULA F75 4-byte wire keymap entry into GearApp internal `[u8; 4]` format.
///
/// Opaque firmware-special entries (`0x07`, `0x08`, `0x03`, etc.) map cleanly without error
/// while the raw layer buffer preserves their exact wire bytes during RMW writes.
pub fn decode_aula_keymap_entry(wire: [u8; 4]) -> [u8; 4] {
    match wire[0] {
        0x00 => {
            let mod_mask = wire[1];
            let hid = wire[3];
            if hid == 0 && mod_mask != 0 && mod_mask.is_power_of_two() {
                let key = 0xE0 + mod_mask.trailing_zeros() as u8;
                [0, 0, key, 0]
            } else {
                [0, mod_mask, hid, 0]
            }
        }
        // Consumer / Media: AULA [0x02, 0x00, hi, lo] -> GearApp [3, 0, lo, hi].
        0x02 => [3, 0, wire[3], wire[2]],
        // Fn key: AULA [0x0D, 0x00, 0x00, 0x00] -> GearApp [10, 1, 0, 0].
        0x0D => [10, 1, 0, 0],
        // Factory default knob press (07 00 00 1D = Mute / Next Effect) displays as Mute.
        0x07 if wire[3] == 0x1D => [3, 0, 0xE2, 0],
        // Other opaque special / lighting / macro entries remain preserved in raw buffer.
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
    use super::super::{default_aula_f75_state, default_aula_f99_state};
    use super::*;

    #[test]
    fn psd_matching_accepts_all_f75_revs_and_rejects_sibling_boards() {
        // Verified AULA F75 / F75 Pro revisions
        for psd in [
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xCD], // Tri-mode (OpenRGB)
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xE1], // Wired-only
            [0x03, 0x00, 0x00, 0x00, 0x01, 0x91], // F75 KR
            [0x03, 0x00, 0x00, 0x00, 0x03, 0xC2], // Battray rev
            [0x03, 0x00, 0x00, 0x00, 0x03, 0x66], // Aula-Manager rev
        ] {
            assert!(is_aula_f75_psd(&psd), "expected F75 match for {psd:02X?}");
            assert_eq!(detect_aula_model(&psd), Some(AulaModel::F75));
        }

        // Verified standard AULA F99 revisions (99-key, no knob)
        for psd in [
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xA4], // AULA F99 Tri-Mode
            [0x03, 0x00, 0x00, 0x00, 0x00, 0x9A], // AULA F99 Wired / alt batch
            [0x03, 0x00, 0x00, 0x00, 0x03, 0xC3], // AULA F99 Noctis
        ] {
            assert!(is_aula_f99_psd(&psd), "expected F99 match for {psd:02X?}");
            assert!(!is_aula_f75_psd(&psd), "F99 must NOT match F75: {psd:02X?}");
            assert_eq!(detect_aula_model(&psd), Some(AulaModel::F99));
        }

        // Sibling boards sharing 258A:010C / 3554:FA09 MUST be rejected by both F75 and F99
        for other in [
            [0x03, 0x00, 0x00, 0x00, 0x01, 0x15], // MCHOSE G75 Pro
            [0x03, 0x00, 0x00, 0x00, 0x03, 0x35], // MCHOSE G75 V2 (1K)
            [0x03, 0x00, 0x00, 0x00, 0x01, 0x58], // AULA F99 Pro (knob + shifted slots)
            [0x03, 0x00, 0x00, 0x00, 0x00, 0x0B], // AULA F87 Pro
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xBE], // Kreo Swarm
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xA3], // LEOBOG Hi75C Pro
            [0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // Uninitialized / empty
            [0x03, 0x01, 0x00, 0x00, 0x00, 0xCD], // Non-zero byte 1
        ] {
            assert!(!is_aula_f75_psd(&other), "F75 must reject {other:02X?}");
            assert!(!is_aula_f99_psd(&other), "F99 must reject {other:02X?}");
            assert_eq!(detect_aula_model(&other), None);
        }
        assert!(!is_aula_f75_psd(&[0x03, 0x00, 0x00]));
        assert!(!is_aula_f99_psd(&[0x03, 0x00, 0x00]));
    }

    #[test]
    fn f99_led_block_uses_ambient_strip_28_and_custom_brightness_117() {
        let mut block = [0u8; LED_BLOCK_LEN];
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
        assert_eq!(kb.aula_knob_mode, None);
        assert_eq!(kb.aula_side_bar_mode, Some(3));

        // If hardware already reports brightness > 4 on F99, max_brightness scales up to 9
        block[OFF_F99_CUSTOM_BRIGHT] = 8;
        apply_led_block_to_state_for(AulaModel::F99, &block, &tab, &mut kb);
        assert_eq!(kb.max_brightness, 9);
        assert_eq!(kb.rgb.brightness, 8);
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

        // Per-key 384B (0x0180 LE)
        let payload = [0xAA; 16];
        let pk = build_wired_packet(WCMD_PER_KEY, 0x00, 1, 0, 384, &payload);
        assert_eq!(&pk[..8], &[0x06, 0x06, 0x00, 0x00, 0x01, 0x00, 0x80, 0x01]);
        assert_eq!(&pk[8..24], &payload);
    }

    #[test]
    fn dongle_20b_chunking_checksum_and_nak_detection() {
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

        // Built-in RGB effect 6 (Rainbow Wheel), custom color via RgbTab
        let mut rgb_tab = default_rgb_tab(true);
        set_rgb_tab_slot0(&mut rgb_tab, 6, (0x12, 0x34, 0x56), true);
        assert_eq!(rgb_tab[506], 0x5A);
        assert_eq!(rgb_tab[507], 0xA5);

        let rgb_in = KeyboardRgbState {
            mode: 6,
            brightness: 8,
            speed: 4,
            color: (0x12, 0x34, 0x56),
            dazzle: false,
            option: 0,
        };
        encode_rgb_into_led_block(&mut block, rgb_in);
        let slot6 = led_effect_slot_offset(6).unwrap();
        assert_eq!(slot6, 68); // 58 + 2*(6-1)
        assert_eq!(block[OFF_SELF_DEFINE], 0);
        assert_eq!(block[OFF_ACTIVE_MODE], 6);
        assert_eq!(block[slot6], 8);
        assert_eq!(block[slot6 + 1], 4 << 4);

        // Decode back into KeyboardState
        let mut kb = default_aula_f75_state(false);
        apply_led_block_to_state(&block, &rgb_tab, &mut kb);
        assert_eq!(kb.rgb.mode, 6);
        assert_eq!(kb.rgb.brightness, 8);
        assert_eq!(kb.rgb.speed, 4);
        assert!(!kb.rgb.dazzle);
        assert_eq!(kb.rgb.color, (0x12, 0x34, 0x56));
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
    fn keymap_entry_roundtrips_and_raw_slots_preserve_opaque_fn_entries() {
        // Normal key: A (HID 0x04)
        let w_a = encode_aula_keymap_entry([0, 0, 0x04, 0]);
        assert_eq!(w_a, [0x00, 0x00, 0x00, 0x04]);
        assert_eq!(decode_aula_keymap_entry(w_a), [0, 0, 0x04, 0]);

        // Pure modifier: LShift (HID 0xE1 -> mod bit 0x02) & RCtrl (0xE4 -> 0x10)
        let w_lshift = encode_aula_keymap_entry([0, 0, 0xE1, 0]);
        assert_eq!(w_lshift, [0x00, 0x02, 0x00, 0x00]);
        assert_eq!(decode_aula_keymap_entry(w_lshift), [0, 0, 0xE1, 0]);

        let w_rctrl = encode_aula_keymap_entry([0, 0, 0xE4, 0]);
        assert_eq!(w_rctrl, [0x00, 0x10, 0x00, 0x00]);
        assert_eq!(decode_aula_keymap_entry(w_rctrl), [0, 0, 0xE4, 0]);

        // Modifier + key combo: Ctrl+C (mod 0x01, key 0x06)
        let w_copy = encode_aula_keymap_entry([0, 0x01, 0x06, 0]);
        assert_eq!(w_copy, [0x00, 0x01, 0x00, 0x06]);
        assert_eq!(decode_aula_keymap_entry(w_copy), [0, 0x01, 0x06, 0]);

        // Consumer / Media: Calc (0x0192 -> GearApp [3, 0, 0x92, 0x01]) & Mute (0x00E2)
        let w_calc = encode_aula_keymap_entry([3, 0, 0x92, 0x01]);
        assert_eq!(w_calc, [0x02, 0x00, 0x01, 0x92]);
        assert_eq!(decode_aula_keymap_entry(w_calc), [3, 0, 0x92, 0x01]);

        let w_mute = encode_aula_keymap_entry([3, 0, 0xE2, 0x00]);
        assert_eq!(w_mute, [0x02, 0x00, 0x00, 0xE2]);
        assert_eq!(decode_aula_keymap_entry(w_mute), [3, 0, 0xE2, 0x00]);

        // Knob slot 84 default Mute restores factory dual-mode knob code 07 00 00 1D
        let w_knob_default =
            encode_aula_keymap_entry_for_slot(KNOB_MATRIX_SLOT, [3, 0, 0xE2, 0x00]);
        assert_eq!(w_knob_default, [0x07, 0x00, 0x00, 0x1D]);
        assert_eq!(decode_aula_keymap_entry(w_knob_default), [3, 0, 0xE2, 0x00]);
        // Non-knob slot encoding Mute still uses standard Consumer Mute
        assert_eq!(
            encode_aula_keymap_entry_for_slot(0, [3, 0, 0xE2, 0x00]),
            [0x02, 0x00, 0x00, 0xE2]
        );

        // Fn key
        let w_fn = encode_aula_keymap_entry([10, 1, 0, 0]);
        assert_eq!(w_fn, [0x0D, 0x00, 0x00, 0x00]);
        assert_eq!(decode_aula_keymap_entry(w_fn), [10, 1, 0, 0]);

        // Disabled key
        assert_eq!(encode_aula_keymap_entry([0, 0, 0, 0]), [0, 0, 0, 0]);
        assert_eq!(decode_aula_keymap_entry([0, 0, 0, 0]), [0, 0, 0, 0]);

        // Raw RMW preserves opaque special entries (e.g. BT1 = 07 00 00 05 at slot 7)
        let mut raw_fn = [0u8; KEYMAP_WIRED_LEN];
        raw_fn[7 * 4..7 * 4 + 4].copy_from_slice(&[0x07, 0x00, 0x00, 0x05]);
        raw_fn[14 * 4..14 * 4 + 4].copy_from_slice(&encode_aula_keymap_entry([0, 0, 0x52, 0]));
        assert_eq!(&raw_fn[7 * 4..7 * 4 + 4], &[0x07, 0x00, 0x00, 0x05]);
        assert_eq!(decode_aula_keymap_layer(&raw_fn)[14], [0, 0, 0x52, 0]);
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
}
