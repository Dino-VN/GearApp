//! Pure wire-protocol codecs and safety validators for **MCHOSE Sinowealth (`KEYBOARDTYPE.BY`)**
//! keyboards — all 18 verified models (12 Report-ID-6 + 6 Report-ID-9).
//!
//! Zero OS / HID / UI dependencies: covers exact 6-byte PSD identification, Apple-VID safety
//! guarding (`05AC:024F` for K87/K99), 520-byte wired Feature Reports (`0x06` / `0x09`), 20-byte
//! 2.4G dongle Reports (`0x13`) with exact `getWirelessYY` framing and out-of-order 14B packet
//! reassembly, RID-6 & RID-9 128-byte perf/LED block RMW, model-specific `RgbTab` footers &
//! trailers, 3-plane per-key RGB, and lossless Layer-0 / Fn / Fn2 keycode translation.

use crate::device::{KeyboardRgbState, KeyboardState};

use super::catalog::{MchoseModelSpec, lookup_mchose_by_psd};

// ── USB Identifiers & HID Interfaces ──────────────────────────────────────────

pub const VID_SINOWEALTH: u16 = 0x258A;
pub const VID_MCHOSE_41E4: u16 = 0x41E4;
pub const VID_TELINK_3554: u16 = 0x3554;
pub const VID_MCHOSE_3837: u16 = 0x3837;
pub const VID_APPLE_SPOOF: u16 = 0x05AC;

// Public aliases kept for demo metadata
pub const MCHOSE_DONGLE_VID: u16 = VID_MCHOSE_41E4;
pub const MCHOSE_DONGLE_PID: u16 = 0x2001;

pub const USAGE_PAGE_FF00: u16 = 0xFF00;
pub const USAGE_PAGE_FF02: u16 = 0xFF02;
pub const USAGE_PAGE_FF04: u16 = 0xFF04;

/// Exact 6-byte hardware PSD identifying **MCHOSE G75 Pro** (`03 00 00 00 01 15`).
#[cfg(test)]
pub const MCHOSE_G75_PRO_PSD: [u8; 6] = [0x03, 0x00, 0x00, 0x00, 0x01, 0x15];
/// Exact 6-byte PSDs permitted on the Apple-spoofed VID:PID (`05AC:024F`): K87 and K99 ONLY.
pub const MCHOSE_K87_PSD: [u8; 6] = [0x03, 0x00, 0x00, 0x00, 0x01, 0x35];
pub const MCHOSE_K99_PSD: [u8; 6] = [0x03, 0x00, 0x00, 0x00, 0x00, 0x77];

// ── Transport Framing Constants ───────────────────────────────────────────────

pub const WIRED_REPORT_ID: u8 = 0x06;
pub const WIRED_REPORT_ID_9: u8 = 0x09;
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
pub(super) const DCMD_RGB_TAB: u8 = 0x09;
pub(super) const DCMD_EVENT: u8 = 0x0A;
pub(super) const DCMD_READ_BATTERY: u8 = 0x4A;

// Payload sizes
pub(super) const LED_BLOCK_LEN: usize = 128;
const LED_MAGIC_OFFSET: usize = 126;
pub(super) const PER_KEY_PLANES_LEN: usize = 378; // 3 * 126 (wired read & wireless read/write)
pub(super) const PER_KEY_WIRED_WRITE_LEN: usize = 384; // 378 + 6 trailing zeros
pub(super) const KEYMAP_WIRED_HEADER_LEN: u16 = 504; // 0x01F8 (always 504 on wired header!)
pub(super) const RGB_TAB_WIRED_LEN: usize = 512; // 5A A5 at [506..508]
pub(super) const RGB_TAB_RID6_READ_LEN: usize = 490;
pub(super) const RGB_TAB_RID9_READ_LEN: usize = 483;
pub(super) const RGB_TAB_DONGLE_WRITE_LEN: usize = 518; // 37 * 14B
pub(super) const LED_COUNT: usize = 126;

// RID-6 128B perf & LED block offsets
pub(super) const RID6_OFF_RATE: usize = 1; // 1=250Hz, 2=500Hz, 3=1000Hz
pub(super) const RID6_OFF_LATENCY: usize = 3; // 0=Low-Latency ON, 2=Standard OFF
pub(super) const RID6_OFF_LIGHT_TYPE: usize = 9; // 0=Built-in, 1=Custom per-key (mode 21)
pub(super) const RID6_OFF_LIGHT_MODE: usize = 10; // 0=Off, built-in, 21=Custom
pub(super) const RID6_OFF_WIN_LOCK: usize = 15; // 0=Off, 1=Locked
pub(super) const RID6_OFF_SLEEP_30S: usize = 24; // 30s units (0=Never, max 60=30 min)

// RID-9 128B perf & LED block offsets
pub(super) const RID9_OFF_LATENCY: usize = 2; // 0=ON, 2=OFF (Z75: OFF={3,10}, ON={1,3}/{0,0})
pub(super) const RID9_OFF_Z75_MODE: usize = 3; // Z75 dual latency mode byte
pub(super) const RID9_OFF_SLEEP_30S: usize = 9; // 30s units (0=Never, max 60=30 min)
pub(super) const RID9_OFF_WIN_LOCK: usize = 11; // 0=Off, 1=Locked
pub(super) const RID9_OFF_LIGHT_TYPE: usize = 32; // 0=Built-in, 1=Custom per-key (mode 19)
pub(super) const RID9_OFF_LIGHT_MODE: usize = 33; // 0=Off, built-in, 19=Custom

pub(super) const MODE_FACTORY_DEFAULT: u8 = 11; // Tidal Rhythm
const COLOR_NIBBLE_RAINBOW: u8 = 7;

const DEFAULT_PALETTE_7: [(u8, u8, u8); 7] = [
    (0xFF, 0x00, 0x00), // 0: Red
    (0x00, 0xFF, 0x00), // 1: Green
    (0x00, 0x00, 0xFF), // 2: Blue
    (0xFF, 0xFF, 0x00), // 3: Yellow
    (0xFF, 0x00, 0xFF), // 4: Magenta
    (0x00, 0xFF, 0xFF), // 5: Cyan
    (0xFF, 0xFF, 0xFF), // 6: White
];

// ── Discovery Candidate Classification ────────────────────────────────────────

/// Classification of an enumerated HID interface candidate for MCHOSE Sinowealth probing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MchoseCandidateKind {
    /// Wired USB-C Feature Report endpoint (`wire_rid` = `0x06` or `0x09`).
    Wired {
        wire_rid: u8,
        /// True for `258A:01B9` (Z75 / Z75S / G98_Pro), which needs feature-report priority + retry.
        z75_retry: bool,
        /// True for `05AC:024F`, which strictly restricts accepted PSDs to K87 / K99.
        apple_vid_guarded: bool,
    },
    /// 2.4GHz Wireless Dongle Report `0x13` endpoint.
    Dongle {
        /// True for `05AC:024F`, which strictly restricts accepted PSDs to K87 / K99.
        apple_vid_guarded: bool,
    },
}

/// Safety guard for `05AC:024F` (K87/K99 spoof Apple's keyboard VID:PID).
///
/// Rejects empty product strings and any Apple/Magic Keyboard string, and allows probing ONLY
/// when the USB product descriptor matches a recognized MCHOSE / K87 / K99 descriptor pattern.
/// Even probed interfaces MUST return exact K87 or K99 6-byte PSD before opening.
pub fn is_safe_apple_vid_mchose_candidate(product_name: &str) -> bool {
    let lower = product_name.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.contains("apple") || lower.contains("magic keyboard") {
        return false;
    }
    lower.contains("mchose")
        || lower.contains("k87")
        || lower.contains("k99")
        || lower.contains("gaming keyboard")
        || lower.contains("wireless keyboard")
        || lower.contains("wireless receiver")
        || lower.contains("2.4g")
}

/// Returns `true` iff `psd` is strictly MCHOSE K87 (`03 00 00 00 01 35`) or K99 (`03 00 00 00 00 77`).
pub fn is_k87_or_k99_psd(psd: &[u8]) -> bool {
    psd.len() >= 6 && (psd[..6] == MCHOSE_K87_PSD || psd[..6] == MCHOSE_K99_PSD)
}

/// Classify a HID interface `(vid, pid, usage_page, product_name)` against all verified
/// MCHOSE Sinowealth wired and 2.4G dongle USB descriptors (`SPEC.md` §8).
pub fn classify_mchose_hid_candidate(
    vid: u16,
    pid: u16,
    usage_page: u16,
    product_name: &str,
) -> Option<MchoseCandidateKind> {
    match (vid, pid, usage_page) {
        // ── Wired RID-6 ──
        (VID_SINOWEALTH, 0x010C, USAGE_PAGE_FF00)
        | (VID_MCHOSE_3837, 0x3016, USAGE_PAGE_FF00)
        | (VID_MCHOSE_41E4, 0x2201, USAGE_PAGE_FF00) => Some(MchoseCandidateKind::Wired {
            wire_rid: WIRED_REPORT_ID,
            z75_retry: false,
            apple_vid_guarded: false,
        }),
        // Apple-spoofed Wired RID-6 (K87 / K99) — strictly guarded!
        (VID_APPLE_SPOOF, 0x024F, USAGE_PAGE_FF00)
            if is_safe_apple_vid_mchose_candidate(product_name) =>
        {
            Some(MchoseCandidateKind::Wired {
                wire_rid: WIRED_REPORT_ID,
                z75_retry: false,
                apple_vid_guarded: true,
            })
        }

        // ── Wired RID-9 ──
        (VID_MCHOSE_3837, 0x201A, USAGE_PAGE_FF02)
        | (VID_MCHOSE_41E4, 0x2203, USAGE_PAGE_FF00) => Some(MchoseCandidateKind::Wired {
            wire_rid: WIRED_REPORT_ID_9,
            z75_retry: false,
            apple_vid_guarded: false,
        }),
        // Z75 / Z75S / G98_Pro Wired RID-9: prioritize feature report 0x09 + 4s retry window.
        (VID_SINOWEALTH, 0x01B9, USAGE_PAGE_FF00) => Some(MchoseCandidateKind::Wired {
            wire_rid: WIRED_REPORT_ID_9,
            z75_retry: true,
            apple_vid_guarded: false,
        }),

        // ── 2.4G Dongles (RID-6 & RID-9 all use Report 0x13) ──
        (VID_TELINK_3554, 0xFA09, USAGE_PAGE_FF02 | USAGE_PAGE_FF04)
        | (VID_MCHOSE_41E4, 0x2001, USAGE_PAGE_FF02 | USAGE_PAGE_FF04)
        | (VID_MCHOSE_3837, 0x201B, USAGE_PAGE_FF02)
        | (VID_SINOWEALTH, 0x01BB, USAGE_PAGE_FF00 | USAGE_PAGE_FF02)
        | (VID_MCHOSE_41E4, 0x2004, USAGE_PAGE_FF00 | USAGE_PAGE_FF02) => {
            Some(MchoseCandidateKind::Dongle {
                apple_vid_guarded: false,
            })
        }
        // Apple-spoofed 2.4G Dongle (K87 / K99) — strictly guarded!
        (VID_APPLE_SPOOF, 0x024F, USAGE_PAGE_FF04)
            if is_safe_apple_vid_mchose_candidate(product_name) =>
        {
            Some(MchoseCandidateKind::Dongle {
                apple_vid_guarded: true,
            })
        }

        _ => None,
    }
}

/// Look up any of the 18 verified MCHOSE Sinowealth models by exact 6-byte PSD,
/// optionally restricting to K87/K99 when `apple_vid_guarded` is true.
pub fn resolve_mchose_psd(psd: &[u8], apple_vid_guarded: bool) -> Option<&'static MchoseModelSpec> {
    if apple_vid_guarded && !is_k87_or_k99_psd(psd) {
        return None;
    }
    lookup_mchose_by_psd(psd)
}

// ── Packet Builders & 2.4G Reassembly ─────────────────────────────────────────

/// Build a 520-byte Wired Feature Report packet using dynamic `wire_rid` (`0x06` or `0x09`).
pub fn build_wired_packet_with_rid(
    wire_rid: u8,
    cmd: u8,
    sub: u8,
    total_packets: u8,
    packet_index: u8,
    chunk_len: u16,
    payload: &[u8],
) -> [u8; WIRED_PACKET_LEN] {
    let mut pkt = [0u8; WIRED_PACKET_LEN];
    pkt[0] = wire_rid;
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

/// Exact `getWirelessYY` byte-4 encoding rule per MCHOSE Web Hub `configManagerMap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DongleYyMode {
    /// `setPerformance` (`0x04`): `14` on non-final chunks, `chunk.len()` on final chunk (`2` for 128B).
    ChunkLen,
    /// `setDiyLight` (`0x02`): always `14` (`0x0E`) on every chunk.
    AlwaysFull,
    /// `setLightColor` (`0x09`), `setReset` (`0x06`), `setKeySetting` (`0x01`):
    /// `base = (sub << 4) | 14`; on the final chunk, `0` if all zero else `base - trailing_zeros`.
    TrimTrailingZerosFromBase,
}

/// Build a single 20-byte 2.4G Report `0x13` packet with an explicit raw `yy` byte at `[4]`.
pub fn build_dongle_packet_raw_yy(
    cmd: u8,
    total_packets: u8,
    packet_index: u8,
    yy: u8,
    payload: &[u8],
) -> [u8; DONGLE_PACKET_LEN] {
    let mut pkt = [0u8; DONGLE_PACKET_LEN];
    let copy_len = payload.len().min(DONGLE_MAX_CHUNK);
    pkt[0] = DONGLE_REPORT_ID;
    pkt[1] = cmd;
    pkt[2] = total_packets;
    pkt[3] = packet_index;
    pkt[4] = yy;
    pkt[5..5 + copy_len].copy_from_slice(&payload[..copy_len]);
    pkt[19] = dongle_checksum(&pkt[..19]);
    pkt
}

/// Build a single 20-byte 2.4G Report `0x13` packet using `((sub & 0x0F) << 4) | payload.len().min(14)`.
pub fn build_dongle_packet(
    cmd: u8,
    total_packets: u8,
    packet_index: u8,
    sub: u8,
    payload: &[u8],
) -> [u8; DONGLE_PACKET_LEN] {
    let len = payload.len().min(DONGLE_MAX_CHUNK) as u8;
    let yy = ((sub & 0x0F) << 4) | (len & 0x0F);
    build_dongle_packet_raw_yy(cmd, total_packets, packet_index, yy, payload)
}

/// Chunk a payload into 20-byte 2.4G Report `0x13` packets using exact `main2.js` `getWirelessYY`.
pub fn chunk_dongle_payload_mode(
    cmd: u8,
    sub: u8,
    data: &[u8],
    mode: DongleYyMode,
) -> Vec<[u8; DONGLE_PACKET_LEN]> {
    if data.is_empty() {
        return vec![build_dongle_packet_raw_yy(
            cmd,
            1,
            0,
            (sub & 0x0F) << 4,
            &[],
        )];
    }
    let total = data.len().div_ceil(DONGLE_MAX_CHUNK);
    let base_full = ((sub & 0x0F) << 4) | (DONGLE_MAX_CHUNK as u8);
    let mut out = Vec::with_capacity(total);
    for (idx, chunk) in data.chunks(DONGLE_MAX_CHUNK).enumerate() {
        let is_last = idx + 1 == total;
        let yy = match mode {
            DongleYyMode::AlwaysFull => base_full,
            DongleYyMode::ChunkLen => {
                if is_last {
                    ((sub & 0x0F) << 4) | (chunk.len() as u8 & 0x0F)
                } else {
                    base_full
                }
            }
            DongleYyMode::TrimTrailingZerosFromBase => {
                if !is_last {
                    base_full
                } else {
                    let trailing = chunk.iter().rev().take_while(|&&b| b == 0).count();
                    if trailing == chunk.len() {
                        0
                    } else {
                        base_full.saturating_sub(trailing as u8)
                    }
                }
            }
        };
        out.push(build_dongle_packet_raw_yy(
            cmd,
            total as u8,
            idx as u8,
            yy,
            chunk,
        ));
    }
    out
}

/// Reassemble an indexed vector of 14-byte 2.4G reply chunks (always keeping all 14 bytes per slot,
/// regardless of `r[4] & 0x0F` zero-trimming, and supporting out-of-order delivery such as K99_V2).
pub fn assemble_dongle_slots(slots: &[Option<[u8; DONGLE_MAX_CHUNK]>]) -> Option<Vec<u8>> {
    if slots.is_empty() || slots.iter().any(|s| s.is_none()) {
        return None;
    }
    let mut out = Vec::with_capacity(slots.len() * DONGLE_MAX_CHUNK);
    for slot in slots {
        out.extend_from_slice(slot.as_ref()?);
    }
    Some(out)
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
/// High nibble (`flags & 0xF0 != 0`, typically `0x10`) indicates USB charging.
pub fn parse_battery_bytes(pct: u8, flags: u8) -> (u8, bool) {
    (pct.min(100), (flags & 0xF0) != 0)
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

// ── Performance & LED Block (128B) Helpers ────────────────────────────────────

/// Validate the 128-byte perf & LED block trailer magic `[0x5A, 0xA5]` at bytes `126..128`.
pub fn is_valid_led_block(block: &[u8]) -> bool {
    block.len() >= LED_BLOCK_LEN
        && block[LED_MAGIC_OFFSET] == 0x5A
        && block[LED_MAGIC_OFFSET + 1] == 0xA5
}

/// Byte offset of per-effect `(brightness, speed|color)` slot inside the 128B block for `spec`.
///
/// - **Bug 6 fix**: Custom modes (`21` on RID-6, `19` on RID-9) ALWAYS return `None` so `block[98]`
///   inside `space11` is NEVER overwritten.
/// - RID-6: slots start at `58`; Mode `6` at `68` ONLY on `G75_V2`; Mode `13` at `82`; Mode `15` at `84`.
/// - RID-9: slots start at `85`; Mode `14` (Sine Wave) at `111`; Modes `15/16/17` at `113/115/117`.
pub fn led_effect_slot_offset_for(spec: &MchoseModelSpec, hw_effect: u8) -> Option<usize> {
    if spec.is_rid9() {
        match hw_effect {
            1 => Some(85),
            2 => Some(87),
            3 => Some(89),
            4 => Some(91),
            5 => Some(93),
            7 => Some(97),
            8 => Some(99),
            10 => Some(103),
            11 => Some(105),
            12 => Some(107),
            14 => Some(111),
            15 => Some(113),
            16 => Some(115),
            17 => Some(117),
            _ => None,
        }
    } else {
        match hw_effect {
            1 => Some(58),
            2 => Some(60),
            3 => Some(62),
            4 => Some(64),
            5 => Some(66),
            6 if spec.has_mode6 => Some(68),
            7 => Some(70),
            8 => Some(72),
            10 => Some(76),
            11 => Some(78),
            12 => Some(80),
            13 => Some(82),
            15 => Some(84),
            16 => Some(88),
            17 => Some(90),
            _ => None,
        }
    }
}

/// Returns `true` if `hw_effect` is a rainbow-only built-in mode (`3 | 6 | 15 | 16 | 17`).
pub fn is_rainbow_only_mode(hw_effect: u8) -> bool {
    matches!(hw_effect, 3 | 6 | 15 | 16 | 17)
}

/// Modes `15` (Pinwheel) & `17` (Flower Dance) disable brightness/speed/color/multiColor in Web Hub;
/// preserve their existing 2-byte slot verbatim via RMW when switching.
pub fn preserves_slot_on_switch(hw_effect: u8) -> bool {
    matches!(hw_effect, 15 | 17)
}

/// Returns `true` if `hw_effect` uses `RgbTab` slot 0 when custom color (`dazzle == false`) is selected.
pub fn mode_uses_rgb_tab_for(spec: &MchoseModelSpec, hw_effect: u8) -> bool {
    spec.is_valid_builtin_mode(hw_effect) && !is_rainbow_only_mode(hw_effect)
}

/// Decode RID-9 wire brightness (`0..20`, step `5`) into UI brightness (`0..=4`).
pub fn decode_rid9_brightness(raw: u8) -> u8 {
    if raw == 4 {
        4
    } else {
        (raw.saturating_add(2) / 5).clamp(0, 4)
    }
}

/// Encode UI brightness (`0..=4`) into RID-9 wire brightness (`level * 5`, `0..=20`).
pub fn encode_rid9_brightness(level: u8) -> u8 {
    level.min(4) * 5
}

/// Decode `rateVal` byte (`block[1]`, RID-6) into polling rate in Hz.
pub fn polling_rate_from_code(code: u8) -> u32 {
    match code {
        1 => 250,
        2 => 500,
        3 => 1000,
        _ => 1000,
    }
}

/// Encode polling rate in Hz into RID-6 `rateVal` byte (`block[1]`).
pub fn polling_rate_to_code(hz: u32) -> Option<u8> {
    match hz {
        250 => Some(1),
        500 => Some(2),
        1000 => Some(3),
        _ => None,
    }
}

// ── RgbTab Palette Table Helpers (RID-6 & RID-9) ──────────────────────────────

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

/// Write an arbitrary RGB color into slot 0 of an already-valid `RgbTab` buffer for built-in effect `hw`.
pub fn set_rgb_tab_slot0_for(
    spec: &MchoseModelSpec,
    rgb_tab: &mut Vec<u8>,
    hw_effect: u8,
    color: (u8, u8, u8),
    wired: bool,
) {
    let min_len = if wired {
        RGB_TAB_WIRED_LEN
    } else {
        spec.rgb_tab_dongle_read_len()
    };
    if rgb_tab.len() < min_len {
        *rgb_tab = default_rgb_tab_for(spec, wired);
    }
    let off = (hw_effect as usize) * 21;
    if off + 2 < rgb_tab.len() {
        rgb_tab[off] = color.0;
        rgb_tab[off + 1] = color.1;
        rgb_tab[off + 2] = color.2;
    }
    if !spec.is_rid9() && rgb_tab.len() >= RGB_TAB_RID6_READ_LEN && rgb_tab[483..490] == [0u8; 7] {
        rgb_tab[483..490].copy_from_slice(&spec.rgb_tab_footer);
    }
    if wired && rgb_tab.len() >= RGB_TAB_WIRED_LEN {
        rgb_tab[506] = 0x5A;
        rgb_tab[507] = 0xA5;
    }
}

/// Build a factory-accurate default `RgbTab` buffer for `spec` (used ONLY for factory reset / tests;
/// NEVER used as a silent fallback when `read_rgb_tab()` fails during `kb_set_rgb`).
pub fn default_rgb_tab_for(spec: &MchoseModelSpec, wired: bool) -> Vec<u8> {
    let len = if wired {
        RGB_TAB_WIRED_LEN
    } else {
        spec.rgb_tab_dongle_read_len()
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
    if !spec.is_rid9() {
        tab[483..490].copy_from_slice(&spec.rgb_tab_footer);
    }
    if wired {
        tab[506] = 0x5A;
        tab[507] = 0xA5;
    }
    tab
}

/// Build the 512-byte Wired `0x0A` `RgbTab` write buffer for `spec` (`SPEC.md` §5.4).
pub fn build_wired_rgb_tab_write_buf_for(
    spec: &MchoseModelSpec,
    tab: &[u8],
) -> [u8; RGB_TAB_WIRED_LEN] {
    let mut buf = [0u8; RGB_TAB_WIRED_LEN];
    let body_len = spec.rgb_tab_dongle_read_len(); // 490 on RID-6, 483 on RID-9
    let n = tab.len().min(body_len);
    buf[..n].copy_from_slice(&tab[..n]);
    if !spec.is_rid9() && tab.len() < RGB_TAB_RID6_READ_LEN {
        buf[483..490].copy_from_slice(&spec.rgb_tab_footer);
    }
    buf[506] = 0x5A;
    buf[507] = 0xA5;
    buf
}

/// Build the 518-byte 2.4G `0x09` `RgbTab` write buffer for `spec` (`SPEC.md` §5.4):
/// - RID-6: `490B table + 14*0x00 + [0, 0, 5A, A5, 10*0x00]` (37 pkts, last `yy = 4`).
/// - RID-9: `483B table + [3,0,0,0,1,50,1, 7*0x00] + [9*0x00, 5A, A5, 0, 16, 8*0x00]` (37 pkts, last `yy = 6`).
pub fn build_dongle_rgb_tab_write_buf_for(
    spec: &MchoseModelSpec,
    tab: &[u8],
) -> [u8; RGB_TAB_DONGLE_WRITE_LEN] {
    let mut buf = [0u8; RGB_TAB_DONGLE_WRITE_LEN];
    if spec.is_rid9() {
        let n = tab.len().min(RGB_TAB_RID9_READ_LEN);
        buf[..n].copy_from_slice(&tab[..n]);
        // empty15 (14B at 483..497): [3, 0, 0, 0, 1, 50, 1, 0..0]
        buf[483..490].copy_from_slice(&spec.rgb_tab_footer);
        // empty16 (21B at 497..518): [9*0x00, 0x5A, 0xA5, 0x00, 16, 8*0x00]
        buf[506] = 0x5A;
        buf[507] = 0xA5;
        buf[508] = 0x00;
        buf[509] = 16;
    } else {
        let n = tab.len().min(RGB_TAB_RID6_READ_LEN);
        buf[..n].copy_from_slice(&tab[..n]);
        if tab.len() < RGB_TAB_RID6_READ_LEN {
            buf[483..490].copy_from_slice(&spec.rgb_tab_footer);
        }
        buf[506] = 0x5A;
        buf[507] = 0xA5;
    }
    buf
}

// ── 128-Byte Perf & LED Block Codecs (RID-6 & RID-9) ──────────────────────────

/// Return `(light_type_off, light_mode_off, win_lock_off, sleep_off, latency_off)`.
pub(super) const fn perf_offsets(spec: &MchoseModelSpec) -> (usize, usize, usize, usize, usize) {
    if spec.is_rid9() {
        (
            RID9_OFF_LIGHT_TYPE,
            RID9_OFF_LIGHT_MODE,
            RID9_OFF_WIN_LOCK,
            RID9_OFF_SLEEP_30S,
            RID9_OFF_LATENCY,
        )
    } else {
        (
            RID6_OFF_LIGHT_TYPE,
            RID6_OFF_LIGHT_MODE,
            RID6_OFF_WIN_LOCK,
            RID6_OFF_SLEEP_30S,
            RID6_OFF_LATENCY,
        )
    }
}

/// Decode the 128-byte perf & LED block (+ optional `RgbTab`) into `KeyboardState` for `spec`.
pub fn apply_led_block_to_state_for(
    spec: &MchoseModelSpec,
    block: &[u8; LED_BLOCK_LEN],
    rgb_tab: &[u8],
    kb: &mut KeyboardState,
) {
    let (lt_off, lm_off, win_off, sleep_off, lat_off) = perf_offsets(spec);

    kb.polling_rate_hz = if spec.is_rid9() {
        1000
    } else {
        polling_rate_from_code(block[RID6_OFF_RATE])
    };
    kb.mchose_low_latency = Some(if spec.is_z75_dual_latency {
        block[lat_off] != 3
    } else {
        block[lat_off] == 0
    });

    let raw_mode = block[lm_off];
    let custom_id = spec.custom_mode_id();
    let is_per_key = raw_mode == custom_id || (block[lt_off] == 1 && raw_mode != 0);

    if is_per_key {
        kb.rgb.mode = custom_id;
        kb.rgb.brightness = spec.max_brightness;
        kb.rgb.dazzle = false;
    } else if raw_mode == 0 {
        kb.rgb.mode = 0;
        kb.rgb.brightness = 0;
    } else {
        let hw = if spec.is_valid_builtin_mode(raw_mode) {
            raw_mode
        } else {
            MODE_FACTORY_DEFAULT
        };
        kb.rgb.mode = hw;
        if let Some(off) = led_effect_slot_offset_for(spec, hw) {
            kb.rgb.brightness = if spec.is_rid9() {
                decode_rid9_brightness(block[off])
            } else {
                block[off].min(spec.max_brightness)
            };
            let sc = block[off + 1];
            kb.rgb.speed = ((sc >> 4) & 0x0F).clamp(spec.min_speed(), spec.max_speed());
            let color_nibble = sc & 0x0F;
            kb.rgb.dazzle = is_rainbow_only_mode(hw) || color_nibble == COLOR_NIBBLE_RAINBOW;
            if !kb.rgb.dazzle && color_nibble <= 6 {
                kb.rgb.color = rgb_tab_color(rgb_tab, hw, color_nibble);
            }
        }
    }

    kb.mac_mode = block[spec.mac_offset] == spec.mac_on_val;
    kb.win_key_lock = !kb.mac_mode && block[win_off] != 0;
    let sleep_secs = (block[sleep_off].min(60) as u16) * 30;
    kb.sleep.rf24_idle_secs = sleep_secs;
    kb.sleep.bt_idle_secs = sleep_secs;
}

/// Apply `KeyboardRgbState` into a 128B perf/LED block in-place for `spec` (preserving unknown bytes).
///
/// - **Bug 6 fix**: Custom mode (`21` on RID-6, `19` on RID-9) ONLY writes `lightType = 1` and
///   `lightMode = custom_id`, leaving `block[98]` and all `space*` bytes untouched.
/// - **Bug 8 fix**: Modes `15` (Pinwheel) & `17` (Flower Dance) ONLY write `lightType = 0` and
///   `lightMode = hw`, preserving existing brightness/speed/multiColor nibble via RMW.
pub fn encode_rgb_into_led_block_for(
    spec: &MchoseModelSpec,
    block: &mut [u8; LED_BLOCK_LEN],
    rgb: KeyboardRgbState,
) {
    let (lt_off, lm_off, _, _, _) = perf_offsets(spec);
    let custom_id = spec.custom_mode_id();

    if rgb.mode == 0 || rgb.brightness == 0 {
        block[lt_off] = 0;
        block[lm_off] = 0;
    } else if rgb.mode == custom_id {
        block[lt_off] = 1;
        block[lm_off] = custom_id;
    } else {
        let hw = if spec.is_valid_builtin_mode(rgb.mode) {
            rgb.mode
        } else {
            MODE_FACTORY_DEFAULT
        };
        block[lt_off] = 0;
        block[lm_off] = hw;
        if preserves_slot_on_switch(hw) {
            // Preserve existing brightness/speed/multiColor nibble verbatim via RMW.
            return;
        }
        if let Some(off) = led_effect_slot_offset_for(spec, hw) {
            let clamped_bri = rgb.brightness.clamp(1, spec.max_brightness);
            block[off] = if spec.is_rid9() {
                encode_rid9_brightness(clamped_bri)
            } else {
                clamped_bri
            };
            let color_nibble = if rgb.dazzle || is_rainbow_only_mode(hw) {
                COLOR_NIBBLE_RAINBOW
            } else {
                0
            };
            let clamped_spd = rgb.speed.clamp(spec.min_speed(), spec.max_speed());
            block[off + 1] = ((clamped_spd & 0x0F) << 4) | color_nibble;
        }
    }
}

/// Apply polling rate into a 128B perf/LED block for `spec`.
///
/// RID-6 supports `250 / 500 / 1000 Hz`; RID-9 is fixed at `1000 Hz`.
pub fn encode_polling_rate_into_led_block_for(
    spec: &MchoseModelSpec,
    block: &mut [u8; LED_BLOCK_LEN],
    hz: u32,
) -> Result<u32, String> {
    if spec.is_rid9() {
        return if hz == 1000 {
            Ok(1000)
        } else {
            Err(format!(
                "Polling rate is fixed at 1000 Hz on {}",
                spec.display_name
            ))
        };
    }
    let code = polling_rate_to_code(hz)
        .ok_or_else(|| format!("Unsupported polling rate {hz} Hz on {}", spec.display_name))?;
    block[RID6_OFF_RATE] = code;
    Ok(hz)
}

/// Apply Low-Latency / Speed Mode into a 128B perf/LED block for `spec`.
///
/// On `Z75`, OFF writes `{lat: 3, mode: 10}` and ON writes `{lat: 1, mode: 3}` (standard ON;
/// firmware also recognizes `{lat: 0, mode: 0}` as ON on read).
/// On all other models, ON writes `0` and OFF writes `2`.
pub fn encode_low_latency_into_led_block_for(
    spec: &MchoseModelSpec,
    block: &mut [u8; LED_BLOCK_LEN],
    enabled: bool,
) {
    let (_, _, _, _, lat_off) = perf_offsets(spec);
    if spec.is_z75_dual_latency {
        if enabled {
            block[lat_off] = 1;
            block[RID9_OFF_Z75_MODE] = 3;
        } else {
            block[lat_off] = 3;
            block[RID9_OFF_Z75_MODE] = 10;
        }
    } else {
        block[lat_off] = if enabled { 0 } else { 2 };
    }
}

/// Apply Win-Lock and macOS mode into a 128B perf/LED block in-place for `spec`.
///
/// Enabling Mac mode forces `winKeySwitch = 0` per MCHOSE firmware behavior.
pub fn encode_options_into_led_block_for(
    spec: &MchoseModelSpec,
    block: &mut [u8; LED_BLOCK_LEN],
    win_lock: bool,
    mac_mode: bool,
) -> (bool, bool) {
    let (_, _, win_off, _, _) = perf_offsets(spec);
    let effective_win_lock = if mac_mode { false } else { win_lock };
    block[spec.mac_offset] = if mac_mode { spec.mac_on_val } else { 0 };
    block[win_off] = u8::from(effective_win_lock);
    (effective_win_lock, mac_mode)
}

/// Apply wireless sleep timer (30s units, `0..=60` = 0..1800s = 0..30 min) into a 128B block for `spec`.
pub fn encode_sleep_into_led_block_for(
    spec: &MchoseModelSpec,
    block: &mut [u8; LED_BLOCK_LEN],
    secs: u16,
) -> u16 {
    let (_, _, _, sleep_off, _) = perf_offsets(spec);
    let units = (secs / 30).min(60) as u8;
    block[sleep_off] = units;
    (units as u16) * 30
}

/// Reset known settings inside an existing valid 128B block for `spec` while preserving
/// all unknown/firmware-private `space*` bytes (including `block[98]`) and the `5A A5` trailer.
pub fn reset_led_block_to_factory_defaults_for(
    spec: &MchoseModelSpec,
    block: &mut [u8; LED_BLOCK_LEN],
) {
    let (lt_off, lm_off, win_off, sleep_off, lat_off) = perf_offsets(spec);
    if !spec.is_rid9() {
        block[RID6_OFF_RATE] = 3; // 1000 Hz
    }
    if spec.is_z75_dual_latency {
        block[lat_off] = 3;
        block[RID9_OFF_Z75_MODE] = 10;
    } else {
        block[lat_off] = 2; // Standard (Low-Latency OFF)
    }
    block[lt_off] = 0; // Built-in
    block[lm_off] = MODE_FACTORY_DEFAULT; // 11 = Tidal Rhythm
    block[win_off] = 0;
    block[sleep_off] = 2; // 1 min (60s)
    block[spec.mac_offset] = 0; // Windows

    let default_bri = if spec.is_rid9() {
        encode_rid9_brightness(spec.max_brightness)
    } else {
        spec.max_brightness
    };
    let default_spd = if spec.is_rid9() { 1 } else { 3 };
    for &hw in spec.valid_builtin_modes() {
        if let Some(off) = led_effect_slot_offset_for(spec, hw) {
            block[off] = default_bri;
            block[off + 1] = ((default_spd & 0x0F) << 4) | COLOR_NIBBLE_RAINBOW;
        }
    }
    block[LED_MAGIC_OFFSET] = 0x5A;
    block[LED_MAGIC_OFFSET + 1] = 0xA5;
}

// ── Per-Key RGB (3 Planar 126-Byte Channels) ──────────────────────────────────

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

// ── Lossless 4-Byte Sinowealth Keymap Codec ───────────────────────────────────

/// Convert a GearApp internal 4-byte keymap entry into MCHOSE Sinowealth wire format losslessly.
///
/// - `0`: Standard key, pure modifier (`0xE0..=0xE7`), or modifier+key combo -> `[0x00, mod, 0x00, hid]`
/// - `1`: Mouse button/wheel (`[1, 0, 240..=245, dir]` or raw `[1, btn, 0, 0]`) -> `[0x01, btn, 0x01, 0x00]`
/// - `3`: Consumer / Media `[3, 0, lo, hi]` -> `[0x02, 0x00, hi, lo]`
/// - `9`: Macro `[9, mode, idx, count]` -> `[0x03, mode, count, idx]`
/// - `10`: Fn / Fn2 layer shift (`[10, 1, 0, 0]` -> `[0x0D, 0x00, 0x00, 0x00]`, `[10, 2, 0, 0]` -> `[0x0D, 0x01, 0x00, 0x00]`)
/// - `11`: Built-in System/BT/OS/Battery/Reset `[11, b1, b2, b3]` -> `[0x07, b1, b2, b3]`
/// - `12`: Built-in Onboard Lighting / RID-9 Reset `[12, b1, b2, b3]` -> `[0x08, b1, b2, b3]`
pub fn encode_mchose_keymap_entry(entry: [u8; 4]) -> [u8; 4] {
    match entry[0] {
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
        1 => {
            let btn = match (entry[1], entry[2], entry[3]) {
                (_, 240, _) => 1,   // Left click
                (_, 241, _) => 2,   // Right click
                (_, 242, _) => 3,   // Middle click
                (_, 243, _) => 4,   // Back
                (_, 244, _) => 5,   // Forward
                (_, 245, 1) => 8,   // Scroll Up
                (_, 245, 255) => 9, // Scroll Down
                (raw_btn, 0, 0) if raw_btn != 0 => raw_btn,
                _ => return [0x00, 0x00, 0x00, 0x00],
            };
            [0x01, btn, 0x01, 0x00]
        }
        3 => [0x02, 0x00, entry[3], entry[2]],
        9 => [0x03, entry[1], entry[3], entry[2]],
        10 => {
            if entry[1] == 2 {
                [0x0D, 0x01, 0x00, 0x00]
            } else {
                [0x0D, 0x00, 0x00, 0x00]
            }
        }
        11 => [0x07, entry[1], entry[2], entry[3]],
        12 => [0x08, entry[1], entry[2], entry[3]],
        _ => [0x00, 0x00, 0x00, 0x00],
    }
}

/// Convert a MCHOSE Sinowealth 4-byte wire keymap entry into GearApp internal `[u8; 4]` format losslessly.
///
/// Handles BOTH `0x00` combo wire orders (`[00, mod, 00, hid]` from factory `fnVal` AND
/// `[00, mod, hid, 00]` from `extendedArr`), plus `0x01` Mouse, `0x02` Consumer, `0x03` Macro,
/// `0x07` System (`tag 11`), `0x08` Lighting/Reset (`tag 12`), and `0x0D` Fn/Fn2 (`tag 10`).
pub fn decode_mchose_keymap_entry(wire: [u8; 4]) -> [u8; 4] {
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
        0x01 => match wire[1] {
            1 => [1, 0, 240, 0],
            2 => [1, 0, 241, 0],
            3 => [1, 0, 242, 0],
            4 => [1, 0, 243, 0],
            5 => [1, 0, 244, 0],
            8 => [1, 0, 245, 1],
            9 => [1, 0, 245, 255],
            other => [1, other, 0, 0],
        },
        0x02 => [3, 0, wire[3], wire[2]],
        0x03 => [9, wire[1], wire[3], wire[2]],
        0x07 => [11, wire[1], wire[2], wire[3]],
        0x08 => [12, wire[1], wire[2], wire[3]],
        0x0D => {
            if wire[1] == 0x01 {
                [10, 2, 0, 0]
            } else {
                [10, 1, 0, 0]
            }
        }
        _ => [0, 0, 0, 0],
    }
}

/// Decode a raw MCHOSE keymap layer buffer for `spec` into a 128-entry GearApp keymap.
pub fn decode_mchose_keymap_layer_for(spec: &MchoseModelSpec, raw: &[u8]) -> Vec<[u8; 4]> {
    let mut out = vec![[0u8; 4]; 128];
    let slots = (raw.len() / 4).min(spec.keymap_slots).min(128);
    for (slot, dst) in out.iter_mut().enumerate().take(slots) {
        let off = slot * 4;
        let wire = [raw[off], raw[off + 1], raw[off + 2], raw[off + 3]];
        *dst = decode_mchose_keymap_entry(wire);
    }
    out
}

/// Build the model-sized keymap write buffer (`512B`, `504B` on `K87`, `510B` on `G87_V2`)
/// with `5A A5` placed at the final 2 bytes `[len - 2..len]`.
pub fn prepare_keymap_write_buf_for(spec: &MchoseModelSpec, raw: &[u8]) -> Vec<u8> {
    let total_len = spec.keymap_write_len;
    let mut buf = vec![0u8; total_len];
    let slot_bytes = (spec.keymap_slots * 4).min(total_len.saturating_sub(2));
    let copy_len = raw.len().min(slot_bytes);
    buf[..copy_len].copy_from_slice(&raw[..copy_len]);
    buf[total_len - 2] = 0x5A;
    buf[total_len - 1] = 0xA5;
    buf
}

// ── Unit Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::super::catalog::{ALL_MCHOSE_MODELS, lookup_mchose_by_id};
    use super::super::{default_mchose_g75_pro_state, default_mchose_state_for_spec};
    use super::*;

    #[test]
    fn all_18_psds_lookup_uniquely_and_reject_siblings() {
        assert_eq!(ALL_MCHOSE_MODELS.len(), 18);
        let mut seen = std::collections::HashSet::new();
        for spec in ALL_MCHOSE_MODELS {
            assert!(seen.insert(spec.psd), "duplicate PSD for {}", spec.id);
            let found = lookup_mchose_by_psd(&spec.psd).expect("must find model by PSD");
            assert_eq!(found.id, spec.id);
        }

        // Apple VID guard accepts ONLY K87 & K99 PSDs
        assert_eq!(
            resolve_mchose_psd(&MCHOSE_K87_PSD, true).map(|s| s.id),
            Some("K87")
        );
        assert_eq!(
            resolve_mchose_psd(&MCHOSE_K99_PSD, true).map(|s| s.id),
            Some("K99")
        );
        assert!(resolve_mchose_psd(&MCHOSE_G75_PRO_PSD, true).is_none());

        // Reject AULA / unknown PSDs
        for other in [
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xCD], // AULA F75
            [0x03, 0x00, 0x00, 0x00, 0x00, 0xE1], // AULA F75 wired
            [0xA4, 0x00, 0x00, 0x00, 0x00, 0x01], // AULA F99
            [0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        ] {
            assert!(lookup_mchose_by_psd(&other).is_none());
        }
    }

    #[test]
    fn apple_vid_safety_guard_blocks_real_apple_keyboards() {
        assert!(!is_safe_apple_vid_mchose_candidate(""));
        assert!(!is_safe_apple_vid_mchose_candidate("   "));
        assert!(!is_safe_apple_vid_mchose_candidate("Unknown USB HID Device"));
        assert!(!is_safe_apple_vid_mchose_candidate("Apple Internal Keyboard / Trackpad"));
        assert!(!is_safe_apple_vid_mchose_candidate("Magic Keyboard with Touch ID"));
        assert!(is_safe_apple_vid_mchose_candidate("MCHOSE K87"));
        assert!(is_safe_apple_vid_mchose_candidate("K99 Wireless Keyboard"));
        assert!(is_safe_apple_vid_mchose_candidate("Gaming Keyboard"));
        assert!(is_safe_apple_vid_mchose_candidate("2.4G Wireless Receiver"));

        assert!(
            classify_mchose_hid_candidate(0x05AC, 0x024F, 0xFF00, "Apple Internal Keyboard")
                .is_none()
        );
        assert!(
            classify_mchose_hid_candidate(0x05AC, 0x024F, 0x0001, "MCHOSE K87").is_none()
        );
        assert_eq!(
            classify_mchose_hid_candidate(0x05AC, 0x024F, 0xFF00, "MCHOSE K87"),
            Some(MchoseCandidateKind::Wired {
                wire_rid: 0x06,
                z75_retry: false,
                apple_vid_guarded: true,
            })
        );
        assert_eq!(
            classify_mchose_hid_candidate(0x05AC, 0x024F, 0xFF04, "MCHOSE K99"),
            Some(MchoseCandidateKind::Dongle {
                apple_vid_guarded: true,
            })
        );
        // 2.4G dongles accept both FF02 and FF04
        assert!(classify_mchose_hid_candidate(0x3554, 0xFA09, 0xFF02, "").is_some());
        assert!(classify_mchose_hid_candidate(0x3554, 0xFA09, 0xFF04, "").is_some());
        assert!(classify_mchose_hid_candidate(0x41E4, 0x2001, 0xFF02, "").is_some());
        assert!(classify_mchose_hid_candidate(0x41E4, 0x2001, 0xFF04, "").is_some());
        // RID-9 wired Z75 sets z75_retry = true
        assert_eq!(
            classify_mchose_hid_candidate(0x258A, 0x01B9, 0xFF00, "Z75"),
            Some(MchoseCandidateKind::Wired {
                wire_rid: 0x09,
                z75_retry: true,
                apple_vid_guarded: false,
            })
        );
    }

    #[test]
    fn dongle_yy_framing_matches_main2_for_rid6_and_rid9() {
        // RID-6 RgbTab (518B -> 37 pkts, last yy = 4, footer at [483..490])
        let g75 = lookup_mchose_by_id("G75_Pro").unwrap();
        let tab6 = default_rgb_tab_for(g75, false);
        assert_eq!(tab6.len(), 490);
        assert_eq!(&tab6[483..490], &[0x03, 0x00, 0x00, 0x00, 0x01, 0x15, 0x01]);
        let wbuf6 = build_dongle_rgb_tab_write_buf_for(g75, &tab6);
        assert_eq!(&wbuf6[483..490], &[0x03, 0x00, 0x00, 0x00, 0x01, 0x15, 0x01]);
        assert_eq!(&wbuf6[506..508], &[0x5A, 0xA5]);
        let pkts6 = chunk_dongle_payload_mode(
            DCMD_RGB_TAB,
            0,
            &wbuf6,
            DongleYyMode::TrimTrailingZerosFromBase,
        );
        assert_eq!(pkts6.len(), 37);
        assert_eq!(pkts6[0][4], 14);
        assert_eq!(pkts6[36][4], 4);

        // RID-9 RgbTab (483B + empty15[3,0,0,0,1,50,1,0*7] + empty16[9*0,5A,A5,0,16,8*0] -> last yy = 6)
        let z75 = lookup_mchose_by_id("Z75").unwrap();
        let tab9 = default_rgb_tab_for(z75, false);
        assert_eq!(tab9.len(), 483);
        let wbuf9 = build_dongle_rgb_tab_write_buf_for(z75, &tab9);
        assert_eq!(&wbuf9[483..490], &[3, 0, 0, 0, 1, 50, 1]);
        assert_eq!(&wbuf9[506..510], &[0x5A, 0xA5, 0x00, 16]);
        let pkts9 = chunk_dongle_payload_mode(
            DCMD_RGB_TAB,
            0,
            &wbuf9,
            DongleYyMode::TrimTrailingZerosFromBase,
        );
        assert_eq!(pkts9.len(), 37);
        assert_eq!(pkts9[0][4], 14);
        assert_eq!(pkts9[36][4], 6);

        // Keymap 0x01 (512B, sub=1 Fn -> last chunk ends in 5A A5 -> trailing=0 -> yy = 30 = 0x1E!)
        let km_buf = prepare_keymap_write_buf_for(g75, &[0u8; 384]);
        assert_eq!(km_buf.len(), 512);
        assert_eq!(&km_buf[510..512], &[0x5A, 0xA5]);
        let km_pkts = chunk_dongle_payload_mode(
            DCMD_KEYMAP,
            1,
            &km_buf,
            DongleYyMode::TrimTrailingZerosFromBase,
        );
        assert_eq!(km_pkts.len(), 37);
        assert_eq!(km_pkts[0][4], 30);
        assert_eq!(km_pkts[36][4], 30);

        // Perf 0x04 (128B -> ChunkLen: 0..8 yy=14, 9 yy=2)
        let perf_pkts = chunk_dongle_payload_mode(
            DCMD_LED_BLOCK,
            0,
            &[0u8; 128],
            DongleYyMode::ChunkLen,
        );
        assert_eq!(perf_pkts.len(), 10);
        assert_eq!(perf_pkts[0][4], 14);
        assert_eq!(perf_pkts[9][4], 2);

        // Reset 0x06 (14 zeros -> yy=0)
        let rst = chunk_dongle_payload_mode(
            DCMD_FACTORY_RESET,
            0,
            &[0u8; 14],
            DongleYyMode::TrimTrailingZerosFromBase,
        );
        assert_eq!(rst.len(), 1);
        assert_eq!(rst[0][4], 0);

        // Per-key 0x02 (378B -> AlwaysFull: all 27 pkts yy=14)
        let pk = chunk_dongle_payload_mode(
            DCMD_PER_KEY,
            0,
            &[0u8; 378],
            DongleYyMode::AlwaysFull,
        );
        assert_eq!(pk.len(), 27);
        assert_eq!(pk[26][4], 14);
    }

    #[test]
    fn out_of_order_dongle_reassembly_keeps_all_14_bytes_per_chunk() {
        let mut slots: Vec<Option<[u8; 14]>> = vec![None; 3];
        slots[2] = Some([2; 14]);
        slots[0] = Some([0; 14]); // e.g., zero-filled chunk whose r[4] was trimmed to 0
        assert!(assemble_dongle_slots(&slots).is_none());
        slots[1] = Some([1; 14]);
        let assembled = assemble_dongle_slots(&slots).expect("complete");
        assert_eq!(assembled.len(), 42);
        assert_eq!(&assembled[0..14], &[0; 14]);
        assert_eq!(&assembled[14..28], &[1; 14]);
        assert_eq!(&assembled[28..42], &[2; 14]);
    }

    #[test]
    fn rid6_perf_block_handles_polling_mac_mode6_and_preserves_block98() {
        let g75 = lookup_mchose_by_id("G75_Pro").unwrap();
        let g75v2 = lookup_mchose_by_id("G75_V2").unwrap();
        let k87 = lookup_mchose_by_id("K87").unwrap();
        let k99v2 = lookup_mchose_by_id("K99_V2").unwrap();

        // Bug 6: Custom mode 21 MUST return None and preserve block[98]
        assert_eq!(led_effect_slot_offset_for(g75, 21), None);
        assert_eq!(led_effect_slot_offset_for(g75, 6), None);
        assert_eq!(led_effect_slot_offset_for(g75v2, 6), Some(68));
        assert_eq!(led_effect_slot_offset_for(g75, 15), Some(84));

        let mut block = [0u8; 128];
        block[98] = 0x07;
        block[99] = 0x47;
        block[84] = 0x09;
        block[85] = 0x37; // mode 15 existing slot
        block[126] = 0x5A;
        block[127] = 0xA5;

        // Switching to Custom mode 21 must NOT touch block[98]
        encode_rgb_into_led_block_for(
            g75,
            &mut block,
            KeyboardRgbState {
                mode: 21,
                brightness: 5,
                speed: 2,
                color: (1, 2, 3),
                dazzle: false,
                option: 0,
            },
        );
        assert_eq!(block[9], 1);
        assert_eq!(block[10], 21);
        assert_eq!(block[98], 0x07);
        assert_eq!(block[99], 0x47);

        // Bug 8: Mode 15 (Pinwheel) preserves existing slot [84..86] verbatim via RMW
        encode_rgb_into_led_block_for(
            g75,
            &mut block,
            KeyboardRgbState {
                mode: 15,
                brightness: 2,
                speed: 1,
                color: (255, 0, 0),
                dazzle: false,
                option: 0,
            },
        );
        assert_eq!(block[9], 0);
        assert_eq!(block[10], 15);
        assert_eq!(block[84], 0x09);
        assert_eq!(block[85], 0x37);

        // Polling rates 250/500/1000
        assert_eq!(
            encode_polling_rate_into_led_block_for(g75, &mut block, 250),
            Ok(250)
        );
        assert_eq!(block[1], 1);
        assert_eq!(
            encode_polling_rate_into_led_block_for(g75, &mut block, 500),
            Ok(500)
        );
        assert_eq!(block[1], 2);
        assert_eq!(
            encode_polling_rate_into_led_block_for(g75, &mut block, 1000),
            Ok(1000)
        );
        assert_eq!(block[1], 3);

        // macSwitch @27 on=2 (G75_Pro), @0 on=1 (K87), @27 on=1 (K99_V2)
        encode_options_into_led_block_for(g75, &mut block, true, true);
        assert_eq!(block[27], 2);
        assert_eq!(block[15], 0);

        let mut b_k87 = [0u8; 128];
        b_k87[126] = 0x5A;
        b_k87[127] = 0xA5;
        encode_options_into_led_block_for(k87, &mut b_k87, false, true);
        assert_eq!(b_k87[0], 1);
        assert_eq!(b_k87[27], 0);

        let mut b_k99v2 = [0u8; 128];
        b_k99v2[126] = 0x5A;
        b_k99v2[127] = 0xA5;
        encode_options_into_led_block_for(k99v2, &mut b_k99v2, false, true);
        assert_eq!(b_k99v2[27], 1);

        // G75_V2 Mode 6 (Rainbow Wheel) writes offset 68 with rainbow nibble 7
        let mut b_v2 = [0u8; 128];
        b_v2[126] = 0x5A;
        b_v2[127] = 0xA5;
        encode_rgb_into_led_block_for(
            g75v2,
            &mut b_v2,
            KeyboardRgbState {
                mode: 6,
                brightness: 4,
                speed: 3,
                color: (0, 0, 0),
                dazzle: false,
                option: 0,
            },
        );
        assert_eq!(b_v2[10], 6);
        assert_eq!(b_v2[68], 4);
        assert_eq!(b_v2[69], (3 << 4) | 7);
    }

    #[test]
    fn rid9_perf_block_handles_mode14_bri_scale_z75_latency_and_custom19() {
        let z75 = lookup_mchose_by_id("Z75").unwrap();
        let g87v2 = lookup_mchose_by_id("G87_V2").unwrap();

        assert_eq!(led_effect_slot_offset_for(z75, 13), None);
        assert_eq!(led_effect_slot_offset_for(z75, 14), Some(111));
        assert_eq!(led_effect_slot_offset_for(z75, 19), None);

        let mut block = [0u8; 128];
        block[98] = 0xAB;
        block[126] = 0x5A;
        block[127] = 0xA5;

        // Fixed 1000 Hz
        assert_eq!(
            encode_polling_rate_into_led_block_for(z75, &mut block, 1000),
            Ok(1000)
        );
        assert!(encode_polling_rate_into_led_block_for(z75, &mut block, 500).is_err());

        // Z75 dual latency: OFF={3,10}, ON={1,3} (and decode accepts {0,0} as ON too)
        encode_low_latency_into_led_block_for(z75, &mut block, false);
        assert_eq!((block[2], block[3]), (3, 10));
        let mut kb = default_mchose_state_for_spec(z75, false);
        apply_led_block_to_state_for(z75, &block, &[], &mut kb);
        assert_eq!(kb.mchose_low_latency, Some(false));

        encode_low_latency_into_led_block_for(z75, &mut block, true);
        assert_eq!((block[2], block[3]), (1, 3));
        apply_led_block_to_state_for(z75, &block, &[], &mut kb);
        assert_eq!(kb.mchose_low_latency, Some(true));

        block[2] = 0;
        block[3] = 0;
        apply_led_block_to_state_for(z75, &block, &[], &mut kb);
        assert_eq!(kb.mchose_low_latency, Some(true));

        // Non-Z75 RID-9 latency: ON=0, OFF=2; mac@4 on=1; sleep@9; win@11
        let mut b2 = [0u8; 128];
        b2[126] = 0x5A;
        b2[127] = 0xA5;
        encode_low_latency_into_led_block_for(g87v2, &mut b2, true);
        assert_eq!(b2[2], 0);
        encode_options_into_led_block_for(g87v2, &mut b2, true, true);
        assert_eq!(b2[4], 1);
        assert_eq!(b2[11], 0);
        encode_sleep_into_led_block_for(g87v2, &mut b2, 300);
        assert_eq!(b2[9], 10);

        // Mode 14 (Sine Wave) brightness level * 5, speed 0..5
        encode_rgb_into_led_block_for(
            g87v2,
            &mut b2,
            KeyboardRgbState {
                mode: 14,
                brightness: 3,
                speed: 5,
                color: (0x10, 0x20, 0x30),
                dazzle: false,
                option: 0,
            },
        );
        assert_eq!(b2[32], 0);
        assert_eq!(b2[33], 14);
        assert_eq!(b2[111], 15); // 3 * 5
        assert_eq!(b2[112], 5 << 4);

        let mut kb2 = default_mchose_state_for_spec(g87v2, false);
        apply_led_block_to_state_for(g87v2, &b2, &[], &mut kb2);
        assert_eq!(kb2.rgb.mode, 14);
        assert_eq!(kb2.rgb.brightness, 3);
        assert_eq!(kb2.rgb.speed, 5);
        assert!(kb2.mac_mode);
        assert_eq!(kb2.sleep.rf24_idle_secs, 300);

        // RID-9 brightness decode special case raw==4 -> 4
        assert_eq!(decode_rid9_brightness(4), 4);
        assert_eq!(decode_rid9_brightness(0), 0);
        assert_eq!(decode_rid9_brightness(5), 1);
        assert_eq!(decode_rid9_brightness(20), 4);

        // Custom mode 19 preserves block[98]
        encode_rgb_into_led_block_for(
            z75,
            &mut block,
            KeyboardRgbState {
                mode: 19,
                brightness: 4,
                speed: 2,
                color: (0, 0, 0),
                dazzle: false,
                option: 0,
            },
        );
        assert_eq!(block[32], 1);
        assert_eq!(block[33], 19);
        assert_eq!(block[98], 0xAB);
    }

    #[test]
    fn lossless_keymap_roundtrips_all_sinowealth_opcodes_and_sizes() {
        // 0x00 BOTH combo wire orders ([00, mod, 00, hid] AND [00, mod, hid, 00])
        assert_eq!(
            decode_mchose_keymap_entry([0x00, 0x08, 0x00, 0x08]),
            [0, 0x08, 0x08, 0]
        ); // Win+E
        assert_eq!(
            decode_mchose_keymap_entry([0x00, 0x01, 0x06, 0x00]),
            [0, 0x01, 0x06, 0]
        ); // Ctrl+C (extendedArr order)
        assert_eq!(
            encode_mchose_keymap_entry([0, 0x01, 0x06, 0]),
            [0x00, 0x01, 0x00, 0x06]
        );

        // Pure modifier
        assert_eq!(
            decode_mchose_keymap_entry([0x00, 0x02, 0x00, 0x00]),
            [0, 0, 0xE1, 0]
        );
        assert_eq!(
            encode_mchose_keymap_entry([0, 0, 0xE1, 0]),
            [0x00, 0x02, 0x00, 0x00]
        );

        // 0x01 Mouse (GearApp format & raw fallback)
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

        // 0x02 Consumer / Media
        assert_eq!(
            decode_mchose_keymap_entry([0x02, 0x00, 0x01, 0x8A]),
            [3, 0, 0x8A, 0x01]
        );
        assert_eq!(
            encode_mchose_keymap_entry([3, 0, 0x8A, 0x01]),
            [0x02, 0x00, 0x01, 0x8A]
        );

        // 0x03 Macro
        assert_eq!(
            decode_mchose_keymap_entry([0x03, 4, 3, 2]),
            [9, 4, 2, 3]
        );
        assert_eq!(
            encode_mchose_keymap_entry([9, 4, 2, 3]),
            [0x03, 4, 3, 2]
        );

        // 0x07 System / BT / OS / Battery / Reset -> tag 11
        for wire in [
            [0x07, 0x00, 0x00, 0x04],
            [0x07, 0x00, 0x00, 0x08],
            [0x07, 0x00, 0x00, 0x11],
            [0x07, 0x00, 0x00, 0x18],
            [0x07, 0x00, 0x00, 0x20],
        ] {
            let dec = decode_mchose_keymap_entry(wire);
            assert_eq!(dec, [11, wire[1], wire[2], wire[3]]);
            assert_eq!(encode_mchose_keymap_entry(dec), wire);
        }

        // 0x08 Onboard Lighting & RID-9 Reset -> tag 12
        for wire in [
            [0x08, 0x00, 0x00, 0x00],
            [0x08, 0x03, 0x01, 0x00],
            [0x08, 0x04, 0x02, 0x01],
            [0x08, 0xFF, 0x00, 0x00],
        ] {
            let dec = decode_mchose_keymap_entry(wire);
            assert_eq!(dec, [12, wire[1], wire[2], wire[3]]);
            assert_eq!(encode_mchose_keymap_entry(dec), wire);
        }

        // 0x0D Fn & Fn2 -> tag 10
        assert_eq!(
            decode_mchose_keymap_entry([0x0D, 0x00, 0x00, 0x00]),
            [10, 1, 0, 0]
        );
        assert_eq!(
            encode_mchose_keymap_entry([10, 1, 0, 0]),
            [0x0D, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            decode_mchose_keymap_entry([0x0D, 0x01, 0x00, 0x00]),
            [10, 2, 0, 0]
        );
        assert_eq!(
            encode_mchose_keymap_entry([10, 2, 0, 0]),
            [0x0D, 0x01, 0x00, 0x00]
        );

        // K87 504B & G87_V2 510B keymap write buffers
        let k87 = lookup_mchose_by_id("K87").unwrap();
        let k87_buf = prepare_keymap_write_buf_for(k87, &[0xAA; 408]);
        assert_eq!(k87_buf.len(), 504);
        assert_eq!(k87_buf[407], 0xAA);
        assert_eq!(k87_buf[408], 0x00);
        assert_eq!(&k87_buf[502..504], &[0x5A, 0xA5]);

        let g87v2 = lookup_mchose_by_id("G87_V2").unwrap();
        let g87v2_buf = prepare_keymap_write_buf_for(g87v2, &[0xBB; 504]);
        assert_eq!(g87v2_buf.len(), 510);
        assert_eq!(g87v2_buf[503], 0xBB);
        assert_eq!(g87v2_buf[504], 0x00);
        assert_eq!(&g87v2_buf[508..510], &[0x5A, 0xA5]);
    }

    #[test]
    fn default_g75_pro_state_seeds_authentic_fn_shortcuts() {
        let kb = default_mchose_g75_pro_state(true);
        assert_eq!(kb.fn_keymap[0], [11, 0, 0, 0x04]); // Fn+Esc = Reset
        assert_eq!(kb.fn_keymap[1], [11, 0, 0, 0x08]); // Fn+` = 2.4G
        assert_eq!(kb.fn_keymap[7], [11, 0, 0, 0x05]); // Fn+1 = BT1
        assert_eq!(kb.fn_keymap[34], [11, 0, 0, 0x11]); // Fn+B = Battery
        assert_eq!(kb.fn_keymap[80], [12, 0x00, 0x00, 0x00]); // Fn+\ = LED Mode
        assert_eq!(kb.fn_keymap[88], [12, 0x03, 0x01, 0x00]); // Fn+Up = LED Bri+
    }

    #[test]
    fn battery_flags_decode_wired_and_wireless() {
        assert_eq!(parse_battery_bytes(85, 0x00), (85, false));
        assert_eq!(parse_battery_bytes(85, 0x10), (85, true));
        assert_eq!(parse_battery_bytes(100, 0x11), (100, true));
        assert_eq!(parse_battery_bytes(150, 0x01), (100, false));
    }

    #[test]
    fn all_18_models_seed_fn_shortcuts_and_exact_rgb_tab_footers() {
        for spec in ALL_MCHOSE_MODELS {
            let kb = default_mchose_state_for_spec(spec, true);
            assert_eq!(kb.layout, spec.layout);
            assert_eq!(kb.proto, spec.proto);
            assert_eq!(kb.max_brightness, spec.max_brightness);
            assert_eq!(kb.supports_mchose_mode6, spec.has_mode6);
            assert_eq!(
                kb.supported_polling_rates,
                if spec.is_rid9() {
                    vec![1000]
                } else {
                    vec![250, 500, 1000]
                }
            );
            assert!(
                kb.fn_keymap.iter().filter(|&&e| e != [0, 0, 0, 0]).count() >= 25,
                "{} should seed authentic built-in Fn shortcuts",
                spec.id
            );

            // Wired RgbTab always has 5A A5 at [506..508]; RID-6 carries exact 7B footer at [483..490]
            let wired_tab = default_rgb_tab_for(spec, true);
            assert_eq!(wired_tab.len(), RGB_TAB_WIRED_LEN);
            assert_eq!(&wired_tab[506..508], &[0x5A, 0xA5]);
            if !spec.is_rid9() {
                assert_eq!(&wired_tab[483..490], &spec.rgb_tab_footer);
            }

            // Factory reset preserves opaque space* bytes (block[98] in RID-6 space11, block[120] in RID-9 space10)
            let opaque_off = if spec.is_rid9() { 120 } else { 98 };
            let mut block = [0u8; 128];
            block[opaque_off] = 0x55;
            reset_led_block_to_factory_defaults_for(spec, &mut block);
            assert_eq!(block[opaque_off], 0x55);
            assert!(is_valid_led_block(&block));
        }
    }
}
