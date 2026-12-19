//! Pure wire-protocol codecs and safety validators for **MCHOSE G75 Pro** keyboards.
//!
//! Zero OS / HID / UI dependencies: covers exact 6-byte PSD verification (`03 00 00 00 01 15`),
//! 520-byte wired Feature Report `0x06`, 20-byte 2.4G dongle Report `0x13` (including last-chunk
//! trailing-zero `yy` trimming), 128-byte perf/LED block RMW, `RgbTab` palette slots, 3-plane
//! per-key RGB, Layer-0 / Fn keymap translation (with Mouse bindings and reserved-slot protection),
//! and wired/wireless battery flag decoding.

use crate::device::{KeyboardRgbState, KeyboardState};

// ── USB Identifiers & HID Interfaces ──────────────────────────────────────────

pub const MCHOSE_WIRED_VID: u16 = 0x258A;
pub const MCHOSE_WIRED_PID: u16 = 0x010C;
pub const MCHOSE_WIRED_USAGE_PAGE: u16 = 0xFF00;
pub const MCHOSE_WIRED_USAGE: u16 = 0x0001;

pub const MCHOSE_DONGLE_VID: u16 = 0x41E4;
pub const MCHOSE_DONGLE_PID: u16 = 0x2001;
pub const MCHOSE_LEGACY_DONGLE_VID: u16 = 0x3554;
pub const MCHOSE_LEGACY_DONGLE_PID: u16 = 0xFA09;
pub const MCHOSE_DONGLE_USAGE_PAGE: u16 = 0xFF02;
pub const MCHOSE_DONGLE_USAGE: u16 = 0x0002;

/// Exact 6-byte hardware PSD identifying **MCHOSE G75 Pro** (`03 00 00 00 01 15`).
pub const MCHOSE_G75_PRO_PSD: [u8; 6] = [0x03, 0x00, 0x00, 0x00, 0x01, 0x15];

/// Firmware-reserved matrix slots that must NEVER be overwritten by keymap writes.
pub const RESERVED_MATRIX_SLOTS: &[usize] =
    &[23, 29, 41, 47, 65, 70, 71, 75, 76, 77, 84, 85, 86, 87];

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
pub(super) const PER_KEY_PLANES_LEN: usize = 378; // 3 * 126 (wired read & wireless read/write)
pub(super) const PER_KEY_WIRED_WRITE_LEN: usize = 384; // 378 + 6 trailing zeros
pub(super) const KEYMAP_SLOTS: usize = 96; // 96 * 4 = 384 bytes
pub(super) const KEYMAP_SLOTS_BYTES: usize = KEYMAP_SLOTS * 4;
pub(super) const KEYMAP_WIRED_HEADER_LEN: u16 = 504; // 0x01F8
pub(super) const KEYMAP_WRITE_BUF_LEN: usize = 512; // 384B slots + 126*0x00 + 5A A5
pub(super) const RGB_TAB_WIRED_LEN: usize = 512; // 5A A5 at [506..508]
pub(super) const RGB_TAB_DONGLE_READ_LEN: usize = 490;
pub(super) const RGB_TAB_DONGLE_WRITE_LEN: usize = 518; // 490B + 16*00 + 5A A5 + 10*00
pub(super) const LED_COUNT: usize = 126;

// Verified 128B perf & LED block offsets (0-based)
pub(super) const OFF_RATE: usize = 1; // 1=250Hz, 2=500Hz, 3=1000Hz
pub(super) const OFF_LATENCY: usize = 3; // 0=Low-Latency ON, 2=Standard OFF
pub(super) const OFF_LIGHT_TYPE: usize = 9; // 0=Built-in, 1=Custom per-key (mode 21)
pub(super) const OFF_LIGHT_MODE: usize = 10; // 0=Off, 1..=17 built-in, 21=Custom
pub(super) const OFF_CUSTOM_GROUP: usize = 11; // preserved via RMW (factory 0x20)
pub(super) const OFF_WIN_LOCK: usize = 15; // 0=Off, 1=Locked
pub(super) const OFF_SLEEP_30S: usize = 24; // 30s units (0=Never, max 60=30 min)
pub(super) const OFF_MAC_SWITCH: usize = 27; // 0=Win, 2=Mac

pub(super) const MODE_PER_KEY: u8 = 21;
pub(super) const MODE_FACTORY_DEFAULT: u8 = 11; // Tidal Rhythm
const COLOR_NIBBLE_RAINBOW: u8 = 7;

/// Valid built-in RGB effect IDs on MCHOSE G75 Pro (unused IDs 6, 9, 14, 18 are excluded).
pub const VALID_BUILTIN_MODES: &[u8] = &[1, 2, 3, 4, 5, 7, 8, 10, 11, 12, 13, 15, 16, 17];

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

/// Strictly verify the 6-byte hardware PSD matches **MCHOSE G75 Pro** (`03 00 00 00 01 15`).
///
/// Rejects AULA F75 revisions (`00 CD`, `00 E1`, `01 91`, `03 C2`, `03 66`), MCHOSE G75 V2 1K
/// (`03 00 00 00 03 35`), AULA F99, and all other keyboards sharing `258A:010C` / `3554:FA09`.
pub fn is_mchose_g75_pro_psd(psd: &[u8]) -> bool {
    psd.len() >= 6 && psd[..6] == MCHOSE_G75_PRO_PSD
}

/// Returns `true` if `slot` is one of the 14 firmware-reserved matrix indices on G75 Pro.
pub fn is_reserved_matrix_slot(slot: usize) -> bool {
    RESERVED_MATRIX_SLOTS.contains(&slot)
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

/// Build a single 20-byte 2.4G Report `0x13` packet with an explicit `effective_len` low nibble.
pub fn build_dongle_packet_with_len(
    cmd: u8,
    total_packets: u8,
    packet_index: u8,
    sub: u8,
    payload: &[u8],
    effective_len: u8,
) -> [u8; DONGLE_PACKET_LEN] {
    let mut pkt = [0u8; DONGLE_PACKET_LEN];
    let copy_len = payload.len().min(DONGLE_MAX_CHUNK);
    pkt[0] = DONGLE_REPORT_ID;
    pkt[1] = cmd;
    pkt[2] = total_packets;
    pkt[3] = packet_index;
    pkt[4] = ((sub & 0x0F) << 4) | (effective_len.min(DONGLE_MAX_CHUNK as u8) & 0x0F);
    pkt[5..5 + copy_len].copy_from_slice(&payload[..copy_len]);
    pkt[19] = dongle_checksum(&pkt[..19]);
    pkt
}

/// Build a single 20-byte 2.4G Report `0x13` packet using `payload.len().min(14)` as `yy` len.
pub fn build_dongle_packet(
    cmd: u8,
    total_packets: u8,
    packet_index: u8,
    sub: u8,
    payload: &[u8],
) -> [u8; DONGLE_PACKET_LEN] {
    let len = payload.len().min(DONGLE_MAX_CHUNK) as u8;
    build_dongle_packet_with_len(cmd, total_packets, packet_index, sub, payload, len)
}

/// Chunk a payload into 20-byte 2.4G Report `0x13` packets.
///
/// When `trim_last_zeros` is `true` (required by G75 Pro for `0x09` RgbTab, `0x01` Keymap,
/// and `0x06` Factory Reset), trailing `0x00` bytes on the final chunk are excluded from the
/// low nibble of byte 4 (`yy = (sub << 4) | effective_len`).
pub fn chunk_dongle_payload(
    cmd: u8,
    sub: u8,
    data: &[u8],
    trim_last_zeros: bool,
) -> Vec<[u8; DONGLE_PACKET_LEN]> {
    if data.is_empty() {
        return vec![build_dongle_packet_with_len(cmd, 1, 0, sub, &[], 0)];
    }
    let total = data.len().div_ceil(DONGLE_MAX_CHUNK);
    let mut out = Vec::with_capacity(total);
    for (idx, chunk) in data.chunks(DONGLE_MAX_CHUNK).enumerate() {
        let is_last = idx + 1 == total;
        let effective_len = if is_last && trim_last_zeros {
            let trailing = chunk.iter().rev().take_while(|&&b| b == 0).count();
            (chunk.len() - trailing) as u8
        } else {
            chunk.len() as u8
        };
        out.push(build_dongle_packet_with_len(
            cmd,
            total as u8,
            idx as u8,
            sub,
            chunk,
            effective_len,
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

/// Parse battery `(pct, flags)` pair from wired `0x87`, 2.4G `0x4A`, or `13 0A .. 05` event.
///
/// `flags & 0x10 != 0` indicates USB charging; bit 0 (`0x01`) is full/battery state.
pub fn parse_battery_bytes(pct: u8, flags: u8) -> (u8, bool) {
    (pct.min(100), (flags & 0x10) != 0)
}

/// Parse an unsolicited `13 0A` 2.4G dongle notification packet.
pub fn parse_dongle_event(pkt: &[u8]) -> Option<DongleEvent> {
    if pkt.len() < 8 || pkt[0] != DONGLE_REPORT_ID || pkt[1] != DCMD_EVENT {
        return None;
    }
    match pkt[5] {
        0x05 => {
            let (pct, charging) = parse_battery_bytes(pkt[6], pkt[7]);
            Some(DongleEvent::Battery(pct, charging))
        }
        0x02 => Some(DongleEvent::Link(pkt[6] != 0)),
        _ => None,
    }
}

/// Validate the 128-byte perf & LED block trailer magic `[0x5A, 0xA5]` at bytes `126..128`.
pub fn is_valid_led_block(block: &[u8]) -> bool {
    block.len() >= LED_BLOCK_LEN
        && block[LED_MAGIC_OFFSET] == 0x5A
        && block[LED_MAGIC_OFFSET + 1] == 0xA5
}

/// Byte offset of per-effect `(brightness, speed|color)` slot inside the G75 Pro 128B block.
///
/// **CRITICAL:** Mode `15` (Light & Shadow) maps to offset **`84`** on MCHOSE G75 Pro
/// (NOT `86` as on AULA F75). Unused modes `6, 9, 14, 18` return `None`.
pub fn led_effect_slot_offset(hw_effect: u8) -> Option<usize> {
    match hw_effect {
        1 => Some(58),
        2 => Some(60),
        3 => Some(62),
        4 => Some(64),
        5 => Some(66),
        7 => Some(70),
        8 => Some(72),
        10 => Some(76),
        11 => Some(78),
        12 => Some(80),
        13 => Some(82),
        15 => Some(84),
        16 => Some(88),
        17 => Some(90),
        21 => Some(98),
        _ => None,
    }
}

/// Returns `true` if `hw_effect` is a rainbow-only built-in mode (forces `multiColor = 7`).
pub fn is_rainbow_only_mode(hw_effect: u8) -> bool {
    matches!(hw_effect, 3 | 16)
}

/// Returns `true` if `hw_effect` uses `RgbTab` slot 0 when custom color (`dazzle == false`) is selected.
pub fn mode_uses_rgb_tab(hw_effect: u8) -> bool {
    VALID_BUILTIN_MODES.contains(&hw_effect) && !matches!(hw_effect, 3 | 15 | 16 | 17)
}

/// Decode `rateVal` byte (`block[1]`) into polling rate in Hz.
pub fn polling_rate_from_code(code: u8) -> u32 {
    match code {
        1 => 250,
        2 => 500,
        3 => 1000,
        _ => 1000,
    }
}

/// Encode polling rate in Hz into G75 Pro `rateVal` byte (`block[1]`).
pub fn polling_rate_to_code(hz: u32) -> Option<u8> {
    match hz {
        250 => Some(1),
        500 => Some(2),
        1000 => Some(3),
        _ => None,
    }
}

/// Read RGB triplet for built-in effect `hw` and palette color index `c` (`0..=6`).
pub fn rgb_tab_color(rgb_tab: &[u8], hw_effect: u8, color_idx: u8) -> (u8, u8, u8) {
    let idx = (color_idx as usize).min(6);
    let off = (hw_effect as usize) * 21 + idx * 3;
    if off + 2 < rgb_tab.len() {
        (rgb_tab[off], rgb_tab[off + 1], rgb_tab[off + 2])
    } else {
        DEFAULT_PALETTE_7[idx]
    }
}

/// Write an arbitrary RGB color into slot 0 of `RgbTab` for built-in effect `hw`.
pub fn set_rgb_tab_slot0(rgb_tab: &mut Vec<u8>, hw_effect: u8, color: (u8, u8, u8), wired: bool) {
    let target_len = if wired {
        RGB_TAB_WIRED_LEN
    } else {
        RGB_TAB_DONGLE_READ_LEN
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
        RGB_TAB_DONGLE_READ_LEN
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

/// Build the 518-byte 2.4G `0x09` `RgbTab` write buffer:
/// `490B table + 16*0x00 + 5A A5 + 10*0x00` (37 packets of 14B; last chunk trims 10 trailing zeros).
pub fn build_dongle_rgb_tab_write_buf(tab: &[u8]) -> [u8; RGB_TAB_DONGLE_WRITE_LEN] {
    let mut buf = [0u8; RGB_TAB_DONGLE_WRITE_LEN];
    let n = tab.len().min(RGB_TAB_DONGLE_READ_LEN);
    buf[..n].copy_from_slice(&tab[..n]);
    buf[506] = 0x5A;
    buf[507] = 0xA5;
    buf
}

/// Decode the 128-byte perf & LED block (+ optional `RgbTab`) into `KeyboardState`.
pub fn apply_led_block_to_state(
    block: &[u8; LED_BLOCK_LEN],
    rgb_tab: &[u8],
    kb: &mut KeyboardState,
) {
    kb.polling_rate_hz = polling_rate_from_code(block[OFF_RATE]);
    kb.mchose_low_latency = Some(block[OFF_LATENCY] == 0);

    let raw_mode = block[OFF_LIGHT_MODE];
    let is_per_key = raw_mode == MODE_PER_KEY || (block[OFF_LIGHT_TYPE] == 1 && raw_mode != 0);

    if is_per_key {
        kb.rgb.mode = MODE_PER_KEY;
        let b = block[led_effect_slot_offset(MODE_PER_KEY).unwrap_or(98)];
        kb.rgb.brightness = if b == 0 { 9 } else { b.min(9) };
        kb.rgb.dazzle = false;
    } else if raw_mode == 0 {
        kb.rgb.mode = 0;
        kb.rgb.brightness = 0;
    } else {
        let hw = if VALID_BUILTIN_MODES.contains(&raw_mode) {
            raw_mode
        } else {
            MODE_FACTORY_DEFAULT
        };
        kb.rgb.mode = hw;
        if let Some(off) = led_effect_slot_offset(hw) {
            kb.rgb.brightness = block[off].min(9);
            let sc = block[off + 1];
            kb.rgb.speed = ((sc >> 4) & 0x0F).clamp(1, 4);
            let color_nibble = sc & 0x0F;
            kb.rgb.dazzle = is_rainbow_only_mode(hw) || color_nibble == COLOR_NIBBLE_RAINBOW;
            if !kb.rgb.dazzle && color_nibble <= 6 {
                kb.rgb.color = rgb_tab_color(rgb_tab, hw, color_nibble);
            }
        }
    }

    kb.mac_mode = block[OFF_MAC_SWITCH] == 2;
    kb.win_key_lock = !kb.mac_mode && block[OFF_WIN_LOCK] != 0;
    let sleep_secs = (block[OFF_SLEEP_30S].min(60) as u16) * 30;
    kb.sleep.rf24_idle_secs = sleep_secs;
    kb.sleep.bt_idle_secs = sleep_secs;
}

/// Apply `KeyboardRgbState` into a 128B perf/LED block in-place (preserving unknown bytes).
pub fn encode_rgb_into_led_block(block: &mut [u8; LED_BLOCK_LEN], rgb: KeyboardRgbState) {
    if rgb.mode == 0 || rgb.brightness == 0 {
        block[OFF_LIGHT_TYPE] = 0;
        block[OFF_LIGHT_MODE] = 0;
    } else if rgb.mode == MODE_PER_KEY {
        block[OFF_LIGHT_TYPE] = 1;
        block[OFF_LIGHT_MODE] = MODE_PER_KEY;
        if block[OFF_CUSTOM_GROUP] == 0 {
            block[OFF_CUSTOM_GROUP] = 0x20;
        }
        if let Some(off) = led_effect_slot_offset(MODE_PER_KEY) {
            block[off] = rgb.brightness.clamp(1, 9);
        }
    } else {
        let hw = if VALID_BUILTIN_MODES.contains(&rgb.mode) {
            rgb.mode
        } else {
            MODE_FACTORY_DEFAULT
        };
        block[OFF_LIGHT_TYPE] = 0;
        block[OFF_LIGHT_MODE] = hw;
        if let Some(off) = led_effect_slot_offset(hw) {
            block[off] = rgb.brightness.clamp(1, 9);
            let color_nibble = if rgb.dazzle || is_rainbow_only_mode(hw) {
                COLOR_NIBBLE_RAINBOW
            } else {
                0
            };
            block[off + 1] = (rgb.speed.clamp(1, 4) << 4) | color_nibble;
        }
    }
}

/// Apply polling rate (`250`, `500`, `1000` Hz) into a 128B perf/LED block in-place.
pub fn encode_polling_rate_into_led_block(
    block: &mut [u8; LED_BLOCK_LEN],
    hz: u32,
) -> Result<u32, String> {
    let code = polling_rate_to_code(hz)
        .ok_or_else(|| format!("Unsupported polling rate {hz} Hz on MCHOSE G75 Pro"))?;
    block[OFF_RATE] = code;
    Ok(hz)
}

/// Apply Low-Latency / Speed Mode (`true` -> `0`, `false` -> `2`) into a 128B perf/LED block.
pub fn encode_low_latency_into_led_block(block: &mut [u8; LED_BLOCK_LEN], enabled: bool) {
    block[OFF_LATENCY] = if enabled { 0 } else { 2 };
}

/// Apply Win-Lock and macOS mode into a 128B perf/LED block in-place.
///
/// Enabling Mac mode (`block[27] = 2`) forces `winKeySwitch = 0` per MCHOSE firmware behavior.
pub fn encode_options_into_led_block(
    block: &mut [u8; LED_BLOCK_LEN],
    win_lock: bool,
    mac_mode: bool,
) -> (bool, bool) {
    let effective_win_lock = if mac_mode { false } else { win_lock };
    block[OFF_MAC_SWITCH] = if mac_mode { 2 } else { 0 };
    block[OFF_WIN_LOCK] = u8::from(effective_win_lock);
    (effective_win_lock, mac_mode)
}

/// Apply wireless sleep timer (30s units, `0..=60` = 0..1800s = 0..30 min) into a 128B block.
pub fn encode_sleep_into_led_block(block: &mut [u8; LED_BLOCK_LEN], secs: u16) -> u16 {
    let units = (secs / 30).min(60) as u8;
    block[OFF_SLEEP_30S] = units;
    (units as u16) * 30
}

/// Reset known MCHOSE G75 Pro settings inside an existing valid 128B block while preserving
/// all unknown/firmware-private `space*` bytes and the `5A A5` trailer.
pub fn reset_led_block_to_factory_defaults(block: &mut [u8; LED_BLOCK_LEN]) {
    block[OFF_RATE] = 3; // 1000 Hz
    block[OFF_LATENCY] = 2; // Standard (Low-Latency OFF)
    block[OFF_LIGHT_TYPE] = 0; // Built-in
    block[OFF_LIGHT_MODE] = MODE_FACTORY_DEFAULT; // 11 = Tidal Rhythm
    block[OFF_WIN_LOCK] = 0;
    block[OFF_SLEEP_30S] = 2; // 1 min (60s)
    block[OFF_MAC_SWITCH] = 0; // Windows
    for &hw in VALID_BUILTIN_MODES {
        if let Some(off) = led_effect_slot_offset(hw) {
            block[off] = 9;
            block[off + 1] = (3 << 4) | COLOR_NIBBLE_RAINBOW;
        }
    }
    if let Some(off) = led_effect_slot_offset(MODE_PER_KEY) {
        block[off] = 9;
    }
    block[LED_MAGIC_OFFSET] = 0x5A;
    block[LED_MAGIC_OFFSET + 1] = 0xA5;
}

/// Encode per-key RGB into 3 planar 126-byte arrays (384B wired write with 6 trailing zeros, or 378B 2.4G).
pub fn encode_per_key_planes(per_key_rgb: &[(u8, u8, u8)], wired: bool) -> Vec<u8> {
    let len = if wired {
        PER_KEY_WIRED_WRITE_LEN
    } else {
        PER_KEY_PLANES_LEN
    };
    let mut buf = vec![0u8; len];
    for idx in 0..LED_COUNT {
        let (r, g, b) = per_key_rgb.get(idx).copied().unwrap_or((0, 0, 0));
        buf[idx] = r;
        buf[LED_COUNT + idx] = g;
        buf[LED_COUNT * 2 + idx] = b;
    }
    buf
}

/// Decode 3 planar 126-byte RGB arrays (`>= 378` bytes) into a 128-entry `per_key_rgb` vector.
pub fn decode_per_key_planes(buf: &[u8]) -> Vec<(u8, u8, u8)> {
    let mut out = vec![(0u8, 0u8, 0u8); 128];
    if buf.len() < PER_KEY_PLANES_LEN {
        return out;
    }
    for (idx, dst) in out.iter_mut().enumerate().take(LED_COUNT) {
        *dst = (buf[idx], buf[LED_COUNT + idx], buf[LED_COUNT * 2 + idx]);
    }
    out
}

/// Convert a GearApp internal 4-byte keymap entry into MCHOSE G75 Pro wire format.
pub fn encode_mchose_keymap_entry(entry: [u8; 4]) -> [u8; 4] {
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
        // Mouse button / wheel: GearApp [1, 0, 240..=245, dir] -> MCHOSE [0x01, btn, 0x01, 0x00].
        1 => {
            let btn = match (entry[2], entry[3]) {
                (240, _) => 1,   // Left click
                (241, _) => 2,   // Right click
                (242, _) => 3,   // Middle click
                (243, _) => 4,   // Back
                (244, _) => 5,   // Forward
                (245, 1) => 8,   // Scroll Up
                (245, 255) => 9, // Scroll Down
                _ => return [0x00, 0x00, 0x00, 0x00],
            };
            [0x01, btn, 0x01, 0x00]
        }
        // Consumer / Media: GearApp [3, 0, lo, hi] -> MCHOSE [0x02, 0x00, hi, lo].
        3 => [0x02, 0x00, entry[3], entry[2]],
        // Fn layer shift key: GearApp [10, 1, 0, 0] -> MCHOSE [0x0D, 0x00, 0x00, 0x00].
        10 => [0x0D, 0x00, 0x00, 0x00],
        // Disabled / unsupported.
        _ => [0x00, 0x00, 0x00, 0x00],
    }
}

/// Convert a MCHOSE G75 Pro 4-byte wire keymap entry into GearApp internal `[u8; 4]` format.
pub fn decode_mchose_keymap_entry(wire: [u8; 4]) -> [u8; 4] {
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
        // Mouse button / wheel: MCHOSE [0x01, btn, 0x01, 0x00] -> GearApp [1, 0, 240..245, dir].
        0x01 => match wire[1] {
            1 => [1, 0, 240, 0],
            2 => [1, 0, 241, 0],
            3 => [1, 0, 242, 0],
            4 => [1, 0, 243, 0],
            5 => [1, 0, 244, 0],
            8 => [1, 0, 245, 1],
            9 => [1, 0, 245, 255],
            _ => [0, 0, 0, 0],
        },
        // Consumer / Media: MCHOSE [0x02, 0x00, hi, lo] -> GearApp [3, 0, lo, hi].
        0x02 => [3, 0, wire[3], wire[2]],
        // Fn key: MCHOSE [0x0D, 0x00, 0x00, 0x00] -> GearApp [10, 1, 0, 0].
        0x0D => [10, 1, 0, 0],
        // Opaque firmware-special entries remain preserved in raw buffer during RMW.
        _ => [0, 0, 0, 0],
    }
}

/// Decode a raw MCHOSE keymap layer buffer (`>= 384` bytes, 96 slots) into a 128-entry GearApp keymap.
pub fn decode_mchose_keymap_layer(raw: &[u8]) -> Vec<[u8; 4]> {
    let mut out = vec![[0u8; 4]; 128];
    let slots = (raw.len() / 4).min(KEYMAP_SLOTS);
    for (slot, dst) in out.iter_mut().enumerate().take(slots) {
        let off = slot * 4;
        let wire = [raw[off], raw[off + 1], raw[off + 2], raw[off + 3]];
        *dst = decode_mchose_keymap_entry(wire);
    }
    out
}

/// Build a 512-byte keymap write buffer (`384B` 96×4 slots + `126*0x00` + `5A A5` at `[510..512]`).
pub fn prepare_keymap_write_buf(raw: &[u8]) -> [u8; KEYMAP_WRITE_BUF_LEN] {
    let mut buf = [0u8; KEYMAP_WRITE_BUF_LEN];
    let copy_len = raw.len().min(KEYMAP_SLOTS_BYTES);
    buf[..copy_len].copy_from_slice(&raw[..copy_len]);
    buf[510] = 0x5A;
    buf[511] = 0xA5;
    buf
}

// ── Unit Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::super::default_mchose_g75_pro_state;
    use super::*;

    #[test]
    fn psd_matching_accepts_only_exact_g75_pro_and_rejects_siblings() {
        assert!(is_mchose_g75_pro_psd(&[0x03, 0x00, 0x00, 0x00, 0x01, 0x15]));

        for other in [
            [0x03, 0x00, 0x00, 0x00, 0x03, 0x35], // MCHOSE G75 V2 (1K)
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xCD], // AULA F75
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xE1], // AULA F75 wired
            [0x03, 0x00, 0x00, 0x00, 0x01, 0x91], // AULA F75 KR
            [0xA4, 0x00, 0x00, 0x00, 0x00, 0x01], // AULA F99
            [0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        ] {
            assert!(!is_mchose_g75_pro_psd(&other), "must reject {other:02X?}");
        }
        assert!(!is_mchose_g75_pro_psd(&[0x03, 0x00, 0x00]));
    }

    #[test]
    fn dongle_chunking_trims_trailing_zeros_when_requested() {
        // 0x09 RgbTab write: 518B = 37*14; last chunk has 5A A5 at offsets 2..4 + 10 trailing zeros -> yy = 0x04
        let tab = default_rgb_tab(false);
        let write_buf = build_dongle_rgb_tab_write_buf(&tab);
        assert_eq!(write_buf.len(), 518);
        assert_eq!(&write_buf[506..508], &[0x5A, 0xA5]);

        let pkts = chunk_dongle_payload(DCMD_RGB_TAB, 0, &write_buf, true);
        assert_eq!(pkts.len(), 37);
        assert_eq!(pkts[0][4], 14);
        assert_eq!(pkts[35][4], 14);
        assert_eq!(pkts[36][4], 4);
        assert_eq!(pkts[36][7], 0x5A);
        assert_eq!(pkts[36][8], 0xA5);
        for p in &pkts {
            assert_eq!(p[19], dongle_checksum(&p[..19]));
        }

        // 0x01 Keymap write: 512B = 36*14 + 8; last chunk ends with 5A A5 -> yy = (layer << 4) | 8
        let km_buf = prepare_keymap_write_buf(&[0u8; KEYMAP_SLOTS_BYTES]);
        let km_pkts = chunk_dongle_payload(DCMD_KEYMAP, 1, &km_buf, true);
        assert_eq!(km_pkts.len(), 37);
        assert_eq!(km_pkts[0][4], (1 << 4) | 14);
        assert_eq!(km_pkts[36][4], (1 << 4) | 8);

        // 0x06 Wireless Factory Reset: 14 zeros -> trimmed yy = 0
        let rst_pkts = chunk_dongle_payload(DCMD_FACTORY_RESET, 0, &[0u8; 14], true);
        assert_eq!(rst_pkts.len(), 1);
        assert_eq!(rst_pkts[0][4], 0x00);

        // 0x02 Per-key 378B: trim_last_zeros = false -> all 27 packets have yy = 14 even if all zeros
        let pk_pkts = chunk_dongle_payload(DCMD_PER_KEY, 0, &[0u8; 378], false);
        assert_eq!(pk_pkts.len(), 27);
        assert_eq!(pk_pkts[26][4], 14);
    }

    #[test]
    fn led_effect_slot_offsets_use_g75_pro_table_with_mode_15_at_84() {
        assert_eq!(led_effect_slot_offset(1), Some(58));
        assert_eq!(led_effect_slot_offset(11), Some(78));
        assert_eq!(led_effect_slot_offset(13), Some(82));
        assert_eq!(led_effect_slot_offset(15), Some(84)); // Critical G75 Pro difference vs AULA F75 (86)
        assert_eq!(led_effect_slot_offset(16), Some(88));
        assert_eq!(led_effect_slot_offset(17), Some(90));
        assert_eq!(led_effect_slot_offset(21), Some(98));
        for unused in [0, 6, 9, 14, 18, 19, 20, 22] {
            assert_eq!(led_effect_slot_offset(unused), None);
        }
    }

    #[test]
    fn perf_and_led_block_rmw_handles_polling_latency_sleep_mac_and_rgb() {
        let mut block = [0u8; LED_BLOCK_LEN];
        block[0] = 0x11; // unknown factory byte
        block[2] = 0x22;
        block[11] = 0x20;
        block[126] = 0x5A;
        block[127] = 0xA5;
        assert!(is_valid_led_block(&block));

        assert_eq!(encode_polling_rate_into_led_block(&mut block, 500), Ok(500));
        assert_eq!(block[OFF_RATE], 2);
        assert!(encode_polling_rate_into_led_block(&mut block, 8000).is_err());

        encode_low_latency_into_led_block(&mut block, true);
        assert_eq!(block[OFF_LATENCY], 0);

        // Enabling Mac mode forces Win Lock OFF
        let (wl, mac) = encode_options_into_led_block(&mut block, true, true);
        assert!(!wl);
        assert!(mac);
        assert_eq!(block[OFF_MAC_SWITCH], 2);
        assert_eq!(block[OFF_WIN_LOCK], 0);

        // Sleep clamps to 30 min (60 * 30s = 1800s)
        assert_eq!(encode_sleep_into_led_block(&mut block, 600), 600);
        assert_eq!(block[OFF_SLEEP_30S], 20);
        assert_eq!(encode_sleep_into_led_block(&mut block, 9999), 1800);
        assert_eq!(block[OFF_SLEEP_30S], 60);

        // Mode 15 (Light & Shadow) writes to offset 84!
        let mut rgb_tab = default_rgb_tab(true);
        set_rgb_tab_slot0(&mut rgb_tab, 11, (0xAA, 0xBB, 0xCC), true);
        encode_rgb_into_led_block(
            &mut block,
            KeyboardRgbState {
                mode: 15,
                brightness: 7,
                speed: 4,
                color: (0xFF, 0x00, 0x00),
                dazzle: false,
                option: 0,
            },
        );
        assert_eq!(block[OFF_LIGHT_TYPE], 0);
        assert_eq!(block[OFF_LIGHT_MODE], 15);
        assert_eq!(block[84], 7);
        assert_eq!(block[85], 4 << 4);

        // Decode into KeyboardState
        let mut kb = default_mchose_g75_pro_state(true);
        apply_led_block_to_state(&block, &rgb_tab, &mut kb);
        assert_eq!(kb.polling_rate_hz, 500);
        assert_eq!(kb.mchose_low_latency, Some(true));
        assert!(kb.mac_mode);
        assert!(!kb.win_key_lock);
        assert_eq!(kb.sleep.rf24_idle_secs, 1800);
        assert_eq!(kb.rgb.mode, 15);
        assert_eq!(kb.rgb.brightness, 7);
        assert_eq!(kb.rgb.speed, 4);

        // Unknown bytes preserved
        assert_eq!(block[0], 0x11);
        assert_eq!(block[2], 0x22);
        assert_eq!(block[11], 0x20);
        assert_eq!(&block[126..128], &[0x5A, 0xA5]);
    }

    #[test]
    fn keymap_roundtrips_standard_media_fn_and_mouse_and_protects_reserved_slots() {
        // Mouse bindings
        for (gear, wire) in [
            ([1, 0, 240, 0], [0x01, 1, 0x01, 0x00]),
            ([1, 0, 241, 0], [0x01, 2, 0x01, 0x00]),
            ([1, 0, 242, 0], [0x01, 3, 0x01, 0x00]),
            ([1, 0, 243, 0], [0x01, 4, 0x01, 0x00]),
            ([1, 0, 244, 0], [0x01, 5, 0x01, 0x00]),
            ([1, 0, 245, 1], [0x01, 8, 0x01, 0x00]),
            ([1, 0, 245, 255], [0x01, 9, 0x01, 0x00]),
        ] {
            assert_eq!(encode_mchose_keymap_entry(gear), wire);
            assert_eq!(decode_mchose_keymap_entry(wire), gear);
        }

        // Standard, modifier, media, Fn
        assert_eq!(
            encode_mchose_keymap_entry([0, 0x01, 0x06, 0]),
            [0x00, 0x01, 0x00, 0x06]
        );
        assert_eq!(
            decode_mchose_keymap_entry([0x00, 0x02, 0x00, 0x00]),
            [0, 0, 0xE1, 0]
        );
        assert_eq!(
            encode_mchose_keymap_entry([3, 0, 0xE2, 0x00]),
            [0x02, 0x00, 0x00, 0xE2]
        );
        assert_eq!(
            encode_mchose_keymap_entry([10, 1, 0, 0]),
            [0x0D, 0x00, 0x00, 0x00]
        );

        // Reserved slots
        assert_eq!(RESERVED_MATRIX_SLOTS.len(), 14);
        assert!(is_reserved_matrix_slot(23));
        assert!(is_reserved_matrix_slot(84));
        assert!(!is_reserved_matrix_slot(0));
        assert!(!is_reserved_matrix_slot(82));
        assert!(!is_reserved_matrix_slot(95));
    }

    #[test]
    fn battery_flags_decode_wired_and_wireless() {
        assert_eq!(parse_battery_bytes(85, 0x00), (85, false));
        assert_eq!(parse_battery_bytes(85, 0x10), (85, true));
        assert_eq!(parse_battery_bytes(100, 0x11), (100, true));
        assert_eq!(parse_battery_bytes(150, 0x01), (100, false));
    }
}
