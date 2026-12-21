//! **AULA S75 Pro** hardware provider (`aula04` / Sonix HID protocol).
//!
//! Supports both **USB-C** (`0C45:800A`, usage page `0xFF13`, usage `0x0001`, 64-byte
//! Feature Reports) and **2.4G wireless dongle** (`05AC:024F`, usage page `0xFF60`,
//! usage `0x0061`, 32-byte Output/Input Reports with mod-256 checksum).
//!
//! ### Hardware Safety Guarantees
//! - `05AC:024F` is shared with Apple keyboards and other wireless receivers; discovery
//!   strictly requires the vendor HID collection `(usage_page = 0xFF60, usage = 0x0061)`
//!   which real Apple keyboards do not expose.
//! - `0C45:800A` strictly requires `(usage_page = 0xFF13, usage = 0x0001)` and rejects
//!   product strings explicitly naming incompatible `0C45:800A` boards (`F108`, `L99`).
//! - Fn slot `96` is never overwritten in keymap blocks.
//! - USB sessions follow `BEGIN (0x18) -> <op> -> data... -> END (0x02) [-> APPLY (0xF0)]`
//!   with 35 ms pacing and `r[3] == 0x01` acknowledgement checks (retrying once on `0xFF`).

use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::device::layout::default_slot_entry;
use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, KeyboardLayoutKind,
    KeyboardProtocol, KeyboardRgbState, KeyboardSleepConfig, KeyboardState, MouseSettings,
    SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};

// ── USB & 2.4G Hardware Identifiers ──────────────────────────────────────────

pub const S75PRO_USB_VID: u16 = 0x0C45;
pub const S75PRO_USB_PID: u16 = 0x800A;
pub const S75PRO_USB_USAGE_PAGE: u16 = 0xFF13;
pub const S75PRO_USB_USAGE: u16 = 0x0001;

pub const S75PRO_DONGLE_VID: u16 = 0x05AC;
pub const S75PRO_DONGLE_PID: u16 = 0x024F;
pub const S75PRO_DONGLE_USAGE_PAGE: u16 = 0xFF60;
pub const S75PRO_DONGLE_USAGE: u16 = 0x0061;

// ── Protocol Constants ───────────────────────────────────────────────────────

pub const S75PRO_BLOCK_LEN: usize = 576; // 9 x 64 bytes
pub const S75PRO_FN_SLOT: u8 = 96;
pub const S75PRO_PER_KEY_MODE: u8 = 0x80;
pub const S75PRO_LIGHT_MAX: u8 = 5;

const USB_CMD_HEADER: u8 = 0x04;
const USB_OP_BEGIN: u8 = 0x18;
const USB_OP_END: u8 = 0x02;
const USB_OP_APPLY: u8 = 0xF0;
const USB_OP_LIGHT: u8 = 0x13;
const USB_OP_SETTINGS: u8 = 0x17;
const USB_OP_KEYMAP: u8 = 0x11;
const USB_OP_KEYMAP_FN: u8 = 0x27;
const USB_OP_USER_LIGHT: u8 = 0x23;
const USB_OP_USER_LIGHT_READ: u8 = 0xF5;

const DONGLE_CMD_LIGHT: u8 = 0x05;
const DONGLE_CMD_SETTINGS: u8 = 0x07;
const DONGLE_CMD_KEYMAP: u8 = 0x10;
const DONGLE_CMD_KEYMAP_FN: u8 = 0x12;
const DONGLE_CMD_USER_LIGHT: u8 = 0x14;
const DONGLE_CMD_BATTERY: u8 = 0x20;

const USB_CMD_DELAY_MS: u64 = 35;

/// All 79 remappable firmware key slots on AULA S75 Pro (80 keys minus Fn slot 96).
pub const S75PRO_REMAPPABLE_SLOTS: &[u8] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 119, // Row 0: Esc, F1..F12, Del
    19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 103, 117, // Row 1: `..=, Bksp, Home
    37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 67, 120, // Row 2: Tab..], \, End
    55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 85, // Row 3: Caps..', Enter
    73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 101, // Row 4: LShift../, RShift, Up
    91, 92, 93, 94, 95, 98, 99, 100,
    102, // Row 5: LCtrl..RAlt, RCtrl, Left, Down, Right (Fn=96 excluded)
];

/// All 80 physical LED/key slots on AULA S75 Pro (including Fn slot 96 which has an LED).
pub const S75PRO_LED_SLOTS: &[u8] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 119, // Row 0
    19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 103, 117, // Row 1
    37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 67, 120, // Row 2
    55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 85, // Row 3
    73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 101, // Row 4
    91, 92, 93, 94, 95, 96, 98, 99, 100, 102, // Row 5
];

/// S75 Pro settings block state (`0x17` USB / `0x07` 2.4G).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct S75ProSettings {
    pub win_lock: bool,
    pub alt_f4: bool,
    pub alt_tab: bool,
    pub fn_toggle: bool,
    /// `0` = Never, `1` = 1 min, `2` = 5 min, `3` = 30 min.
    pub sleep_idx: u8,
    /// Key response / debounce level `1..=5`.
    pub response: u8,
}

impl Default for S75ProSettings {
    fn default() -> Self {
        Self {
            win_lock: false,
            alt_f4: false,
            alt_tab: false,
            fn_toggle: false,
            sleep_idx: 2, // 5 min
            response: 2,
        }
    }
}

// ── Pure Protocol Codecs ─────────────────────────────────────────────────────

/// Build a 64-byte USB Feature Report control command:
/// `[0x04, op, b2, 0, 0, 0, 0, 0, count_lo, count_hi, 0...]`.
pub fn usb_cmd(op: u8, count: u16, b2: u8) -> [u8; 64] {
    let mut pkt = [0u8; 64];
    pkt[0] = USB_CMD_HEADER;
    pkt[1] = op;
    pkt[2] = b2;
    pkt[8] = (count & 0xFF) as u8;
    pkt[9] = ((count >> 8) & 0xFF) as u8;
    pkt
}

/// Build a 64-byte USB Feature Report data packet with trailing `0xAA 0x55` at bytes `[62..64]`.
pub fn usb_data(payload: &[u8]) -> [u8; 64] {
    let mut pkt = [0u8; 64];
    let n = payload.len().min(62);
    pkt[..n].copy_from_slice(&payload[..n]);
    pkt[62] = 0xAA;
    pkt[63] = 0x55;
    pkt
}

/// Build a 32-byte 2.4G dongle report body: `[cmd, len, seq, data[28], checksum]`.
/// `checksum = sum(bytes[0..31]) mod 256`.
pub fn dongle_frame(cmd: u8, len: u8, seq: u8, data: &[u8]) -> [u8; 32] {
    let mut frame = [0u8; 32];
    frame[0] = cmd;
    frame[1] = len;
    frame[2] = seq;
    let n = data.len().min(28);
    frame[3..3 + n].copy_from_slice(&data[..n]);
    let sum: u32 = frame[..31].iter().map(|&b| b as u32).sum();
    frame[31] = (sum & 0xFF) as u8;
    frame
}

/// Build a single-frame 2.4G short command (`len = 0x10`, 14B payload + `0xAA 0x55`).
pub fn dongle_short(cmd: u8, payload14: &[u8; 14]) -> [u8; 32] {
    let mut d = [0u8; 16];
    d[..14].copy_from_slice(payload14);
    d[14] = 0xAA;
    d[15] = 0x55;
    dongle_frame(cmd, 0x10, 0, &d)
}

/// Split a 576-byte block into 21 dongle frames (`seq = 0..21`; last frame has `len = 0x10`).
pub fn dongle_block(cmd: u8, block: &[u8; S75PRO_BLOCK_LEN]) -> Vec<[u8; 32]> {
    (0..21usize)
        .map(|i| {
            let start = i * 28;
            let end = (start + 28).min(S75PRO_BLOCK_LEN);
            let chunk = &block[start..end];
            dongle_frame(cmd, chunk.len() as u8, i as u8, chunk)
        })
        .collect()
}

/// 14-byte S75 Pro lighting payload shared by USB (`0x13`) and 2.4G (`0x05`).
pub fn lighting_payload(rgb: KeyboardRgbState) -> [u8; 14] {
    let mode = if rgb.mode == S75PRO_PER_KEY_MODE {
        S75PRO_PER_KEY_MODE
    } else {
        rgb.mode.min(19)
    };
    let (r, g, b) = rgb.color;
    let colorful = u8::from(rgb.dazzle && mode != S75PRO_PER_KEY_MODE);
    let brightness = rgb.brightness.min(S75PRO_LIGHT_MAX);
    let speed = if mode == S75PRO_PER_KEY_MODE {
        0
    } else {
        rgb.speed.min(S75PRO_LIGHT_MAX)
    };
    let direction = rgb.option.min(3);
    [
        mode, r, g, b, 0, 0, 0, 0, colorful, brightness, speed, direction, 0, 0,
    ]
}

/// 14-byte per-key mode activation payload (`mode = 0x80`).
pub fn per_key_mode_payload(brightness: u8) -> [u8; 14] {
    [
        S75PRO_PER_KEY_MODE,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        brightness.min(S75PRO_LIGHT_MAX),
        0,
        0,
        0,
        0,
    ]
}

/// Map GearApp `side_bar_mode` (`0` = Off, `1` = On/Flowing, `2..=4` = color/mode) to S75 Pro
/// side/bottom light wire code (`0x24` = Off, `0x20` = On/Flowing, `0x21..=0x23`).
pub const fn side_light_wire_code(side_bar_mode: u8) -> u8 {
    match side_bar_mode {
        0 => 0x24,
        1 => 0x20,
        2 => 0x21,
        3 => 0x22,
        _ => 0x23,
    }
}

/// Build a 2.4G side-light frame (`cmd = 0x05`, `len = 0x01`, `data[0] = code`, `data[14..16] = AA 55`).
pub fn dongle_side_light_frame(side_bar_mode: u8) -> [u8; 32] {
    let mut d = [0u8; 16];
    d[0] = side_light_wire_code(side_bar_mode);
    d[14] = 0xAA;
    d[15] = 0x55;
    dongle_frame(DONGLE_CMD_LIGHT, 0x01, 0, &d)
}

/// 14-byte settings payload shared by USB (`0x17`, `b2 = 1`) and 2.4G (`0x07`).
pub fn settings_payload(s: &S75ProSettings) -> [u8; 14] {
    [
        0x00,
        0x01,
        u8::from(s.win_lock),
        u8::from(s.alt_f4),
        u8::from(s.alt_tab),
        u8::from(s.fn_toggle),
        s.sleep_idx.min(3),
        0x00,
        s.response.clamp(1, 5),
        0,
        0,
        0,
        0,
        0,
    ]
}

/// Quantize GearApp idle sleep seconds into S75 Pro's 4 hardware options:
/// `0 = Never`, `1 = 1 min (60s)`, `2 = 5 min (300s)`, `3 = 30 min (1800s)`.
pub const fn sleep_secs_to_s75pro(secs: u16) -> (u8, u16) {
    match secs {
        0 => (0, 0),
        1..=180 => (1, 60),
        181..=900 => (2, 300),
        _ => (3, 1800),
    }
}

/// Build the 576-byte per-key RGB block (`[idx, R, G, B]` at `idx * 4`, trailer `AA 55`).
pub fn encode_per_key_block(per_key_rgb: &[(u8, u8, u8)]) -> [u8; S75PRO_BLOCK_LEN] {
    let mut block = [0u8; S75PRO_BLOCK_LEN];
    for &slot in S75PRO_LED_SLOTS {
        let idx = slot as usize;
        let (r, g, b) = per_key_rgb.get(idx).copied().unwrap_or((0, 0, 0));
        let off = idx * 4;
        block[off] = slot;
        block[off + 1] = r;
        block[off + 2] = g;
        block[off + 3] = b;
    }
    block[574] = 0xAA;
    block[575] = 0x55;
    block
}

/// Decode a 576-byte USB `0xF5` per-key RGB readback into a 128-entry RGB table.
pub fn decode_per_key_block(buf: &[u8]) -> Vec<(u8, u8, u8)> {
    let mut out = vec![(0u8, 0u8, 0u8); 128];
    for i in 1..=127usize {
        let off = i * 4;
        if off + 3 < buf.len() && buf[off] == i as u8 {
            out[i] = (buf[off + 1], buf[off + 2], buf[off + 3]);
        }
    }
    out
}

/// Encode a single GearApp internal `[u8; 4]` keymap entry into S75 Pro 4-byte wire format.
///
/// If `is_default` is true (entry matches the slot's factory default on base layer, or is
/// `[0,0,0,0]` on Fn layer), returns `[0, 0, 0, 0]` (firmware default).
pub fn encode_s75pro_keymap_entry(entry: [u8; 4], is_default: bool) -> [u8; 4] {
    if is_default {
        return [0, 0, 0, 0];
    }
    match entry[0] {
        // Disabled (`[0, 0, 0, 0]` on base layer) or Standard key / modifier / combo.
        0 => {
            let mods = entry[1];
            let hid = entry[2];
            if mods == 0 && hid == 0 {
                [0x05, 0x03, 0x00, 0x00] // Disabled
            } else if (0xE0..=0xE7).contains(&hid) {
                let bit = 1u8 << (hid - 0xE0);
                [0x02, mods | bit, 0x00, 0x00]
            } else {
                [0x02, mods, hid, 0x00]
            }
        }
        // Mouse button / wheel: GearApp [1, btn, 0, 0] or UI KB_REMAP_MOUSE
        // [1, 0, 240..=244, 0] (buttons) / [1, 0, 245, 1|255] (scroll up/down).
        1 => {
            if entry[1] == 0 && entry[2] == 245 {
                return match entry[3] {
                    1 => [0x01, 0x03, 0x01, 0x00],    // Wheel up
                    0xFF => [0x01, 0x03, 0xFF, 0x00], // Wheel down
                    _ => [0x00, 0x00, 0x00, 0x00],
                };
            }
            let btn = if entry[1] != 0 {
                entry[1]
            } else if (240..=244).contains(&entry[2]) {
                entry[2] - 239
            } else {
                0
            };
            match btn {
                1 => [0x01, 0x01, 0x01, 0x00], // Left click
                2 => [0x01, 0x01, 0x02, 0x00], // Right click
                3 => [0x01, 0x01, 0x04, 0x00], // Middle click
                4 => [0x01, 0x01, 0x08, 0x00], // Back (M4)
                5 => [0x01, 0x01, 0x10, 0x00], // Forward (M5)
                6 => [0x01, 0x01, 0x03, 0x00], // Double click
                8 => [0x01, 0x03, 0x01, 0x00], // Wheel up
                9 => [0x01, 0x03, 0xFF, 0x00], // Wheel down
                _ => [0x00, 0x00, 0x00, 0x00],
            }
        }
        // Consumer / Media: GearApp [3, 0, lo, hi] -> S75 Pro [03, lo, hi, 00].
        3 => [0x03, entry[2], entry[3], 0x00],
        // Macro: GearApp [9, mode, idx, count] -> S75 Pro [06, idx, mode, loops].
        9 => [0x06, entry[2], entry[1].min(4), entry[3].max(1)],
        _ => [0x00, 0x00, 0x00, 0x00],
    }
}

/// Build the full 576-byte S75 Pro keymap layer block (base or Fn).
///
/// In Sonix `aula04` firmware, `[0, 0, 0, 0]` means "keep firmware default / pass-through"
/// (whereas a disabled key is explicitly `[0x05, 0x03, 0x00, 0x00]`). Initializing the
/// block to zeros and skipping `S75PRO_FN_SLOT` (96) therefore preserves the hardware Fn key.
pub fn build_keymap_block(kb: &KeyboardState, fn_layer: bool) -> [u8; S75PRO_BLOCK_LEN] {
    let mut block = [0u8; S75PRO_BLOCK_LEN];
    let layer = if fn_layer { &kb.fn_keymap } else { &kb.keymap };
    for &slot in S75PRO_REMAPPABLE_SLOTS {
        let idx = slot as usize;
        let entry = layer.get(idx).copied().unwrap_or([0; 4]);
        let is_default = if fn_layer {
            entry == [0; 4]
        } else {
            entry == default_slot_entry(kb, slot)
        };
        let wire = encode_s75pro_keymap_entry(entry, is_default);
        let off = idx * 4;
        block[off..off + 4].copy_from_slice(&wire);
    }
    block[574] = 0xAA;
    block[575] = 0x55;
    block
}

/// Check whether a USB `0C45:800A` or 2.4G `05AC:024F` product string is safe to claim as S75 Pro.
pub fn is_compatible_s75pro_product(product: &str, is_wired: bool) -> bool {
    let lower = product.to_ascii_lowercase();
    if is_wired {
        // Reject explicit incompatible 0C45:800A models (different physical layouts).
        if lower.contains("f108") || lower.contains("l99") {
            return false;
        }
        true
    } else {
        // 05AC:024F is also used by Apple keyboards (which never expose FF60:0061,
        // but reject explicit Apple product names as a belt-and-suspenders guard).
        !lower.contains("apple")
    }
}

/// Default state for **AULA S75 Pro** (80 keys + rotary knob + 135x240 TFT screen).
pub fn default_aula_s75_pro_state(is_dongle: bool) -> KeyboardState {
    let mut kb = KeyboardState::blank(
        KeyboardLayoutKind::Layout75AulaS75Pro,
        KeyboardProtocol::AulaS75Pro,
        0,
        is_dongle,
        false,
    );
    for &slot in S75PRO_LED_SLOTS {
        kb.per_key_rgb[slot as usize] = (0x38, 0x98, 0xFF);
    }
    kb.rgb = KeyboardRgbState {
        mode: 10, // Scrolling
        brightness: S75PRO_LIGHT_MAX,
        speed: 3,
        color: (0x38, 0x98, 0xFF),
        dazzle: true,
        option: 0,
    };
    kb.sleep = KeyboardSleepConfig {
        bt_idle_secs: 300,
        rf24_idle_secs: 300,
        bt_deep_secs: 0,
        rf24_deep_secs: 0,
    };
    kb.polling_rate_hz = 1000;
    kb.supported_polling_rates = vec![1000];
    kb.supports_sleep_time = true;
    kb.supports_fn_layer = true;
    kb.supports_per_key_rgb = true;
    kb.max_brightness = S75PRO_LIGHT_MAX;
    kb.min_speed = 0;
    kb.max_speed = S75PRO_LIGHT_MAX;
    kb.aula_debounce_level = Some(1); // response 2 -> level 1 (~2 ms)
    kb.aula_knob_mode = None;
    kb.aula_side_bar_mode = Some(1); // Side light On
    kb
}

// ── Transport ────────────────────────────────────────────────────────────────

enum S75ProTransport {
    Usb(HidDevice),
    Dongle(HidDevice),
}

impl S75ProTransport {
    fn is_wired(&self) -> bool {
        matches!(self, Self::Usb(_))
    }

    fn usb_send_feature(dev: &HidDevice, data64: &[u8; 64]) -> Result<(), String> {
        let mut buf = [0u8; 65];
        buf[0] = 0x00; // Report ID 0
        buf[1..65].copy_from_slice(data64);
        dev.send_feature_report(&buf)
            .map_err(|e| format!("S75 Pro USB send_feature_report failed: {e}"))
    }

    fn usb_recv_feature(dev: &HidDevice) -> Result<[u8; 64], String> {
        let mut buf = [0u8; 65];
        buf[0] = 0x00;
        let n = dev
            .get_feature_report(&mut buf)
            .map_err(|e| format!("S75 Pro USB get_feature_report failed: {e}"))?;
        let mut out = [0u8; 64];
        if n >= 65 {
            out.copy_from_slice(&buf[1..65]);
        } else if n > 0 {
            let copy_len = n.min(64);
            out[..copy_len].copy_from_slice(&buf[..copy_len]);
        }
        Ok(out)
    }

    fn usb_cmd_exchange(
        dev: &HidDevice,
        op: u8,
        count: u16,
        b2: u8,
        readback: bool,
    ) -> Result<[u8; 64], String> {
        let pkt = usb_cmd(op, count, b2);
        thread::sleep(Duration::from_millis(USB_CMD_DELAY_MS));
        Self::usb_send_feature(dev, &pkt)?;
        if !readback {
            return Ok([0u8; 64]);
        }
        thread::sleep(Duration::from_millis(USB_CMD_DELAY_MS));
        let mut res = Self::usb_recv_feature(dev)?;
        if res[1] == op && res[3] == 0xFF {
            thread::sleep(Duration::from_millis(USB_CMD_DELAY_MS));
            Self::usb_send_feature(dev, &pkt)?;
            thread::sleep(Duration::from_millis(USB_CMD_DELAY_MS));
            res = Self::usb_recv_feature(dev)?;
        }
        if op != USB_OP_END && op != USB_OP_APPLY && res[3] != 0x01 {
            return Err(format!(
                "S75 Pro did not acknowledge USB op 0x{op:02X} (ack=0x{:02X})",
                res[3]
            ));
        }
        Ok(res)
    }

    fn usb_write_session(
        dev: &HidDevice,
        op: u8,
        b2: u8,
        chunks: &[[u8; 64]],
        apply: bool,
    ) -> Result<(), String> {
        Self::usb_cmd_exchange(dev, USB_OP_BEGIN, 0, 0, true)?;
        Self::usb_cmd_exchange(dev, op, chunks.len() as u16, b2, true)?;
        for chunk in chunks {
            thread::sleep(Duration::from_millis(USB_CMD_DELAY_MS));
            let mut last_err = None;
            for _ in 0..3 {
                match Self::usb_send_feature(dev, chunk) {
                    Ok(()) => {
                        last_err = None;
                        break;
                    }
                    Err(e) => {
                        last_err = Some(e);
                        thread::sleep(Duration::from_millis(USB_CMD_DELAY_MS));
                    }
                }
            }
            if let Some(e) = last_err {
                return Err(e);
            }
        }
        Self::usb_cmd_exchange(dev, USB_OP_END, 0, 0, true)?;
        if apply {
            Self::usb_cmd_exchange(dev, USB_OP_APPLY, 0, 0, false)?;
        }
        Ok(())
    }

    fn dongle_exchange(
        dev: &HidDevice,
        frame: &[u8; 32],
        timeout_ms: i32,
        reply_optional: bool,
    ) -> Result<Option<[u8; 32]>, String> {
        // Drain stale input reports before sending.
        let mut trash = [0u8; 64];
        while dev.read_timeout(&mut trash, 0).unwrap_or(0) > 0 {}

        let mut out = [0u8; 33];
        out[0] = 0x00; // Report ID 0
        out[1..33].copy_from_slice(frame);
        if dev.write(&out).is_err() {
            thread::sleep(Duration::from_millis(10));
            dev.write(&out)
                .map_err(|e| format!("S75 Pro 2.4G write failed: {e}"))?;
        }
        thread::sleep(Duration::from_millis(5));

        let mut buf = [0u8; 64];
        let mut remaining = timeout_ms.max(20);
        while remaining > 0 {
            let step = remaining.min(50);
            let n = dev.read_timeout(&mut buf, step).unwrap_or(0);
            remaining -= step;
            if n >= 32 {
                let slice = if n >= 33 && buf[0] == 0x00 && buf[1] == frame[0] {
                    &buf[1..33]
                } else {
                    &buf[..32]
                };
                if slice[0] == frame[0] && slice[1] == frame[1] && slice[2] == frame[2] {
                    let mut reply = [0u8; 32];
                    reply.copy_from_slice(slice);
                    return Ok(Some(reply));
                }
            }
        }
        if reply_optional {
            Ok(None)
        } else {
            Err("S75 Pro 2.4G receiver did not reply (keyboard may be asleep)".into())
        }
    }

    fn set_lighting(&self, rgb: KeyboardRgbState) -> Result<(), String> {
        let payload = lighting_payload(rgb);
        match self {
            Self::Usb(dev) => {
                Self::usb_write_session(dev, USB_OP_LIGHT, 0, &[usb_data(&payload)], true)
            }
            Self::Dongle(dev) => {
                let frame = dongle_short(DONGLE_CMD_LIGHT, &payload);
                Self::dongle_exchange(dev, &frame, 400, false)?;
                Ok(())
            }
        }
    }

    fn set_side_light(&self, side_bar_mode: u8) -> Result<(), String> {
        match self {
            Self::Usb(dev) => {
                let pkt = usb_data(&[side_light_wire_code(side_bar_mode)]);
                Self::usb_write_session(dev, USB_OP_LIGHT, 0, &[pkt], true)
            }
            Self::Dongle(dev) => {
                let frame = dongle_side_light_frame(side_bar_mode);
                Self::dongle_exchange(dev, &frame, 400, false)?;
                Ok(())
            }
        }
    }

    fn set_per_key_rgb(&self, colors: &[(u8, u8, u8)], brightness: u8) -> Result<(), String> {
        let mode_payload = per_key_mode_payload(brightness);
        let block = encode_per_key_block(colors);
        match self {
            Self::Usb(dev) => {
                Self::usb_write_session(dev, USB_OP_LIGHT, 0, &[usb_data(&mode_payload)], true)?;
                let mut chunks = [[0u8; 64]; 9];
                for (i, dst) in chunks.iter_mut().enumerate() {
                    dst.copy_from_slice(&block[i * 64..(i + 1) * 64]);
                }
                Self::usb_write_session(dev, USB_OP_USER_LIGHT, 0, &chunks, true)
            }
            Self::Dongle(dev) => {
                let mode_frame = dongle_short(DONGLE_CMD_LIGHT, &mode_payload);
                Self::dongle_exchange(dev, &mode_frame, 400, false)?;
                for f in dongle_block(DONGLE_CMD_USER_LIGHT, &block) {
                    Self::dongle_exchange(dev, &f, 300, true)?;
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            }
        }
    }

    fn read_per_key_rgb_usb(&self) -> Result<Vec<(u8, u8, u8)>, String> {
        let Self::Usb(dev) = self else {
            return Err("Per-key RGB readback is only supported over USB".into());
        };
        Self::usb_cmd_exchange(dev, USB_OP_USER_LIGHT_READ, 9, 0, true)?;
        let mut block = [0u8; S75PRO_BLOCK_LEN];
        for i in 0..9usize {
            thread::sleep(Duration::from_millis(5));
            let r = Self::usb_recv_feature(dev)?;
            block[i * 64..(i + 1) * 64].copy_from_slice(&r);
        }
        let _ = Self::usb_cmd_exchange(dev, USB_OP_END, 0, 0, true);
        Ok(decode_per_key_block(&block))
    }

    fn set_settings(&self, s: &S75ProSettings) -> Result<(), String> {
        let payload = settings_payload(s);
        match self {
            Self::Usb(dev) => {
                Self::usb_write_session(dev, USB_OP_SETTINGS, 1, &[usb_data(&payload)], false)
            }
            Self::Dongle(dev) => {
                let frame = dongle_short(DONGLE_CMD_SETTINGS, &payload);
                Self::dongle_exchange(dev, &frame, 400, false)?;
                Ok(())
            }
        }
    }

    fn set_keymap(&self, fn_layer: bool, block: &[u8; S75PRO_BLOCK_LEN]) -> Result<(), String> {
        match self {
            Self::Usb(dev) => {
                let op = if fn_layer {
                    USB_OP_KEYMAP_FN
                } else {
                    USB_OP_KEYMAP
                };
                let mut chunks = [[0u8; 64]; 9];
                for (i, dst) in chunks.iter_mut().enumerate() {
                    dst.copy_from_slice(&block[i * 64..(i + 1) * 64]);
                }
                Self::usb_write_session(dev, op, 0, &chunks, true)
            }
            Self::Dongle(dev) => {
                let cmd = if fn_layer {
                    DONGLE_CMD_KEYMAP_FN
                } else {
                    DONGLE_CMD_KEYMAP
                };
                for f in dongle_block(cmd, block) {
                    Self::dongle_exchange(dev, &f, 300, true)?;
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            }
        }
    }

    fn query_battery_dongle(&self) -> Result<Option<u8>, String> {
        let Self::Dongle(dev) = self else {
            return Ok(None);
        };
        let frame = dongle_frame(DONGLE_CMD_BATTERY, 0x01, 0, &[0]);
        if let Some(reply) = Self::dongle_exchange(dev, &frame, 250, true)?
            && reply[0] == DONGLE_CMD_BATTERY
            && reply[3] > 0
        {
            return Ok(Some(reply[3].min(100)));
        }
        Ok(None)
    }
}

// ── Driver Implementation ────────────────────────────────────────────────────

pub struct AulaS75ProDriver {
    transport: S75ProTransport,
    state: DeviceState,
    settings: S75ProSettings,
}

impl AulaS75ProDriver {
    fn kb(&self) -> &KeyboardState {
        self.state
            .keyboard
            .as_ref()
            .expect("AulaS75ProDriver always owns KeyboardState")
    }

    fn kb_mut(&mut self) -> &mut KeyboardState {
        self.state
            .keyboard
            .as_mut()
            .expect("AulaS75ProDriver always owns KeyboardState")
    }

    /// Synchronize readable hardware state.
    ///
    /// Note: Sonix `aula04` firmware is write-only for lighting mode, side light, settings,
    /// and keymaps (no readback opcodes exist in the firmware); only USB `0xF5` per-key RGB
    /// readback and 2.4G `0x20` battery query are supported. Tracked local lighting/settings/
    /// keymap state is intentionally preserved across refreshes.
    fn sync_from_hardware(&mut self) -> Result<(), String> {
        if self.transport.is_wired() {
            if let Ok(pk) = self.transport.read_per_key_rgb_usb() {
                self.kb_mut().per_key_rgb = pk;
            }
            self.state.online = true;
            self.state.connection = ConnectionKind::Wired1K;
            self.state.last_synced_label = "Live · USB-C".into();
        } else {
            match self.transport.query_battery_dongle()? {
                Some(pct) => {
                    self.state.battery = Some(pct);
                    self.state.online = true;
                    self.state.connection = ConnectionKind::Wireless1K;
                    self.state.last_synced_label = "Live · 2.4G".into();
                }
                None => {
                    self.state.online = false;
                    self.state.connection = ConnectionKind::Sleeping;
                    self.state.last_synced_label = "Sleeping · 2.4G".into();
                }
            }
        }
        Ok(())
    }

    fn kb_set_rgb(&mut self, mut rgb: KeyboardRgbState) -> Result<(), String> {
        rgb.brightness = rgb.brightness.min(S75PRO_LIGHT_MAX);
        rgb.speed = rgb.speed.min(S75PRO_LIGHT_MAX);
        rgb.option = rgb.option.min(3);

        if rgb.mode == S75PRO_PER_KEY_MODE {
            let colors = self.kb().per_key_rgb.clone();
            self.transport.set_per_key_rgb(&colors, rgb.brightness)?;
            rgb.dazzle = false;
        } else {
            rgb.mode = rgb.mode.min(19);
            self.transport.set_lighting(rgb)?;
        }

        self.kb_mut().rgb = rgb;
        self.state.online = true;
        Ok(())
    }

    fn kb_set_per_key_rgb(&mut self, colors: Vec<(u8, (u8, u8, u8))>) -> Result<(), String> {
        let mut next_per_key = self.kb().per_key_rgb.clone();
        if next_per_key.len() < 128 {
            next_per_key.resize(128, (0, 0, 0));
        }
        for (slot, col) in colors {
            if S75PRO_LED_SLOTS.contains(&slot) {
                next_per_key[slot as usize] = col;
            }
        }
        let target_bri = if self.kb().rgb.brightness == 0 {
            S75PRO_LIGHT_MAX
        } else {
            self.kb().rgb.brightness.min(S75PRO_LIGHT_MAX)
        };
        self.transport.set_per_key_rgb(&next_per_key, target_bri)?;

        let kb = self.kb_mut();
        kb.per_key_rgb = next_per_key;
        kb.rgb.mode = S75PRO_PER_KEY_MODE;
        kb.rgb.brightness = target_bri;
        kb.rgb.dazzle = false;
        self.state.online = true;
        Ok(())
    }

    fn kb_set_options(&mut self, win_lock: bool, mac_mode: bool) -> Result<(), String> {
        let prev_mac = self.kb().mac_mode;
        let mut next_settings = self.settings;
        next_settings.win_lock = win_lock;
        self.transport.set_settings(&next_settings)?;
        self.settings = next_settings;

        // S75 Pro has no dedicated hardware Win/Mac byte; emulate Mac modifier layout
        // on Win(92), LAlt(93), RAlt(95) when the user toggles macOS mode.
        if mac_mode != prev_mac {
            let mut next_kb = self.kb().clone();
            if mac_mode {
                next_kb.keymap[92] = [0, 0, 0xE2, 0]; // Win -> Option (LAlt)
                next_kb.keymap[93] = [0, 0, 0xE3, 0]; // LAlt -> Cmd (LGui)
                next_kb.keymap[95] = [0, 0, 0xE7, 0]; // RAlt -> RCmd (RGui)
            } else {
                next_kb.keymap[92] = default_slot_entry(&next_kb, 92);
                next_kb.keymap[93] = default_slot_entry(&next_kb, 93);
                next_kb.keymap[95] = default_slot_entry(&next_kb, 95);
            }
            let block = build_keymap_block(&next_kb, false);
            self.transport.set_keymap(false, &block)?;
            let kb = self.kb_mut();
            kb.keymap[92] = next_kb.keymap[92];
            kb.keymap[93] = next_kb.keymap[93];
            kb.keymap[95] = next_kb.keymap[95];
            kb.sub_keymaps[0][92] = next_kb.keymap[92];
            kb.sub_keymaps[0][93] = next_kb.keymap[93];
            kb.sub_keymaps[0][95] = next_kb.keymap[95];
        }

        let kb = self.kb_mut();
        kb.win_key_lock = win_lock;
        kb.mac_mode = mac_mode;
        self.state.online = true;
        Ok(())
    }

    fn kb_set_sleep_time(&mut self, sleep: KeyboardSleepConfig) -> Result<(), String> {
        let (idx, applied_secs) = sleep_secs_to_s75pro(sleep.rf24_idle_secs);
        let mut next_settings = self.settings;
        next_settings.sleep_idx = idx;
        self.transport.set_settings(&next_settings)?;
        self.settings = next_settings;

        let kb = self.kb_mut();
        kb.sleep.rf24_idle_secs = applied_secs;
        kb.sleep.bt_idle_secs = applied_secs;
        self.state.online = true;
        Ok(())
    }

    fn kb_set_aula_debounce(&mut self, level: u8) -> Result<(), String> {
        let clamped = level.min(4);
        let mut next_settings = self.settings;
        next_settings.response = clamped + 1; // 1..=5
        self.transport.set_settings(&next_settings)?;
        self.settings = next_settings;

        self.kb_mut().aula_debounce_level = Some(clamped);
        self.state.online = true;
        Ok(())
    }

    fn kb_set_aula_extras(&mut self, side_bar_mode: u8) -> Result<(), String> {
        let mode = side_bar_mode.min(4);
        self.transport.set_side_light(mode)?;
        self.kb_mut().aula_side_bar_mode = Some(mode);
        self.state.online = true;
        Ok(())
    }

    fn kb_set_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        if matrix_index == S75PRO_FN_SLOT {
            return Err("Fn key (slot 96) cannot be remapped on AULA S75 Pro".into());
        }
        if !S75PRO_REMAPPABLE_SLOTS.contains(&matrix_index) {
            return Err(format!(
                "Matrix slot {matrix_index} is not a remappable key on AULA S75 Pro"
            ));
        }
        let mut next_kb = self.kb().clone();
        next_kb.keymap[matrix_index as usize] = entry;
        let block = build_keymap_block(&next_kb, false);
        self.transport.set_keymap(false, &block)?;

        let kb = self.kb_mut();
        kb.keymap[matrix_index as usize] = entry;
        kb.sub_keymaps[0][matrix_index as usize] = entry;
        self.state.online = true;
        Ok(())
    }

    fn kb_set_fn_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        if matrix_index == S75PRO_FN_SLOT {
            return Err("Fn key (slot 96) cannot be remapped on AULA S75 Pro".into());
        }
        if !S75PRO_REMAPPABLE_SLOTS.contains(&matrix_index) {
            return Err(format!(
                "Matrix slot {matrix_index} is not a remappable key on AULA S75 Pro"
            ));
        }
        let mut next_kb = self.kb().clone();
        next_kb.fn_keymap[matrix_index as usize] = entry;
        let block = build_keymap_block(&next_kb, true);
        self.transport.set_keymap(true, &block)?;

        self.kb_mut().fn_keymap[matrix_index as usize] = entry;
        self.state.online = true;
        Ok(())
    }

    fn kb_factory_reset(&mut self) -> Result<(), String> {
        let is_dongle = !self.transport.is_wired();
        let def_kb = default_aula_s75_pro_state(is_dongle);
        let def_settings = S75ProSettings::default();
        let base_block = build_keymap_block(&def_kb, false);
        let fn_block = build_keymap_block(&def_kb, true);

        self.transport.set_keymap(false, &base_block)?;
        self.transport.set_keymap(true, &fn_block)?;
        self.transport.set_settings(&def_settings)?;
        self.transport.set_lighting(def_kb.rgb)?;
        self.transport.set_side_light(1)?;

        self.settings = def_settings;
        let dual_link = self.kb().dual_link_merged;
        let mut next_kb = def_kb;
        next_kb.dual_link_merged = dual_link;
        *self.kb_mut() = next_kb;
        self.state.online = true;
        Ok(())
    }
}

impl DeviceDriver for AulaS75ProDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn poll_status(&mut self) -> Result<(), String> {
        if self.transport.is_wired() {
            self.state.online = true;
            self.state.connection = ConnectionKind::Wired1K;
            self.state.last_synced_label = "Live · USB-C".into();
            return Ok(());
        }
        match self.transport.query_battery_dongle()? {
            Some(pct) => {
                self.state.battery = Some(pct);
                self.state.online = true;
                self.state.connection = ConnectionKind::Wireless1K;
                self.state.last_synced_label = "Live · 2.4G".into();
            }
            None => {
                self.state.online = false;
                self.state.connection = ConnectionKind::Sleeping;
                self.state.last_synced_label = "Sleeping · 2.4G".into();
            }
        }
        Ok(())
    }

    fn poll_events(&mut self, _timeout_ms: i32) -> Vec<HardwareEvent> {
        Vec::new()
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        self.sync_from_hardware()
    }

    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String> {
        match cmd {
            DeviceCommand::KbSetRgb { rgb, .. } => {
                self.kb_set_rgb(rgb)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetPerKeyRgb { colors, .. } => {
                self.kb_set_per_key_rgb(colors)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetOptions {
                win_lock, mac_mode, ..
            } => {
                self.kb_set_options(win_lock, mac_mode)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetSleepTime { sleep, .. } => {
                self.kb_set_sleep_time(sleep)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetAulaDebounce { level, .. } => {
                self.kb_set_aula_debounce(level)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetAulaExtras { side_bar_mode, .. } => {
                self.kb_set_aula_extras(side_bar_mode)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.kb_set_key_binding(matrix_index, entry)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetFnKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.kb_set_fn_key_binding(matrix_index, entry)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbFactoryReset { .. } => {
                self.kb_factory_reset()?;
                Ok(CommandOutcome::dirty_with_notice("Factory reset complete"))
            }
            DeviceCommand::SetPollingRate { .. } => {
                Err("Polling rate adjustment is not supported over HID on AULA S75 Pro".into())
            }
            DeviceCommand::SetProfile { .. } => {
                Err("Multi-profile switching is not supported on AULA S75 Pro".into())
            }
            _ => Err("Not supported on AULA S75 Pro keyboard".into()),
        }
    }
}

// ── Discovery ────────────────────────────────────────────────────────────────

/// Discover connected **AULA S75 Pro** keyboards over USB-C (`0C45:800A`, `FF13:0001`)
/// and 2.4G wireless dongle (`05AC:024F`, `FF60:0061`).
///
/// Wired USB is preferred over 2.4G dongle when both are connected (`dual_link_merged = true`).
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<AulaS75ProDriver> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    let mut candidates: Vec<(bool, &hidapi::DeviceInfo)> = Vec::new();
    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        let up = info.usage_page();
        let u = info.usage();

        let is_usb = vid == S75PRO_USB_VID
            && pid == S75PRO_USB_PID
            && up == S75PRO_USB_USAGE_PAGE
            && u == S75PRO_USB_USAGE;
        let is_dongle = vid == S75PRO_DONGLE_VID
            && pid == S75PRO_DONGLE_PID
            && up == S75PRO_DONGLE_USAGE_PAGE
            && u == S75PRO_DONGLE_USAGE;

        if is_usb {
            candidates.push((true, info));
        } else if is_dongle {
            candidates.push((false, info));
        }
    }
    candidates.sort_by_key(|(is_usb, _)| !*is_usb);

    let mut has_usb = false;

    for (is_usb, info) in candidates {
        let path_str = info.path().to_string_lossy().into_owned();
        if !seen_paths.insert(path_str) {
            continue;
        }
        let vid = info.vendor_id();
        let pid = info.product_id();
        let raw_product = info
            .product_string()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "AULA S75 Pro".to_string());

        if !is_compatible_s75pro_product(&raw_product, is_usb) {
            continue;
        }

        if !is_usb && has_usb {
            for drv in &mut drivers {
                if drv.transport.is_wired() {
                    drv.kb_mut().dual_link_merged = true;
                }
            }
            continue;
        }

        let hid_dev = match api.open_path(info.path()) {
            Ok(d) => d,
            Err(err) => {
                let reason = err.to_string();
                let is_perm = is_permission_error(&reason);
                if !blocked
                    .iter()
                    .any(|b| b.vendor_id == vid && b.product_id == pid)
                {
                    blocked.push(BlockedDevice {
                        product_name: raw_product,
                        vendor_id: vid,
                        product_id: pid,
                        protocol: "AULA S75 Pro HID",
                        reason,
                        is_permission_error: is_perm,
                    });
                }
                continue;
            }
        };

        let transport = if is_usb {
            S75ProTransport::Usb(hid_dev)
        } else {
            S75ProTransport::Dongle(hid_dev)
        };

        let serial = info
            .serial_number()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| format!("AULA-S75PRO-{pid:04X}"));

        let id = format!(
            "aula-s75pro:{vid:04x}:{pid:04x}:{}",
            if is_usb { "usb" } else { "24g" }
        );

        let state = DeviceState {
            id,
            name: "AULA S75 Pro".into(),
            product_name: raw_product,
            vendor_id: vid,
            product_id: pid,
            protocol: "AULA S75 Pro HID",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: if is_usb {
                ConnectionKind::Wired1K
            } else {
                ConnectionKind::Wireless1K
            },
            online: is_usb,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: if is_usb {
                "USB-C HID".into()
            } else {
                "2.4G HID".into()
            },
            dongle_firmware: None,
            serial,
            has_dpi_led: false,
            has_long_range: false,
            is_demo: false,
            settings: MouseSettings::default(),
            keyboard: Some(default_aula_s75_pro_state(!is_usb)),
            last_synced_label: if is_usb {
                "Live · USB-C".into()
            } else {
                "Connecting...".into()
            },
        };

        let mut driver = AulaS75ProDriver {
            transport,
            state,
            settings: S75ProSettings::default(),
        };
        let _ = driver.sync_from_hardware();
        if is_usb {
            has_usb = true;
        }
        drivers.push(driver);
    }

    let opened_vid_pids: Vec<(u16, u16)> = drivers
        .iter()
        .map(|d| (d.state.vendor_id, d.state.product_id))
        .collect();
    retain_unopened_blocked(&mut blocked, &opened_vid_pids);

    DiscoveryResult {
        drivers: drivers
            .into_iter()
            .map(|d| Box::new(d) as Box<dyn DeviceDriver>)
            .collect(),
        blocked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_cmd_and_data_framing_match_aula04_spec() {
        let cmd = usb_cmd(USB_OP_KEYMAP, 9, 0);
        assert_eq!(cmd[0], 0x04);
        assert_eq!(cmd[1], 0x11);
        assert_eq!(cmd[2], 0x00);
        assert_eq!(cmd[8], 9);
        assert_eq!(cmd[9], 0);

        let settings_cmd = usb_cmd(USB_OP_SETTINGS, 1, 1);
        assert_eq!(settings_cmd[1], 0x17);
        assert_eq!(settings_cmd[2], 0x01);
        assert_eq!(settings_cmd[8], 1);

        let data = usb_data(&[10, 0x38, 0x98, 0xFF]);
        assert_eq!(&data[..4], &[10, 0x38, 0x98, 0xFF]);
        assert_eq!(&data[62..64], &[0xAA, 0x55]);
    }

    #[test]
    fn dongle_frame_checksum_and_short_and_block_framing() {
        let bat = dongle_frame(DONGLE_CMD_BATTERY, 0x01, 0, &[0]);
        assert_eq!(bat[0], 0x20);
        assert_eq!(bat[1], 0x01);
        assert_eq!(bat[2], 0x00);
        assert_eq!(bat[31], 0x21); // (0x20 + 0x01) mod 256

        let lp = lighting_payload(KeyboardRgbState {
            mode: 10,
            brightness: 5,
            speed: 3,
            color: (0xFF, 0x80, 0x00),
            dazzle: true,
            option: 1,
        });
        assert_eq!(lp, [10, 0xFF, 0x80, 0x00, 0, 0, 0, 0, 1, 5, 3, 1, 0, 0]);
        let short = dongle_short(DONGLE_CMD_LIGHT, &lp);
        assert_eq!(short[0], 0x05);
        assert_eq!(short[1], 0x10);
        assert_eq!(short[2], 0x00);
        assert_eq!(&short[3..17], &lp);
        assert_eq!(&short[17..19], &[0xAA, 0x55]);
        let expected_chk: u8 = (short[..31].iter().map(|&b| b as u32).sum::<u32>() & 0xFF) as u8;
        assert_eq!(short[31], expected_chk);

        let block = [0x42u8; S75PRO_BLOCK_LEN];
        let frames = dongle_block(DONGLE_CMD_KEYMAP, &block);
        assert_eq!(frames.len(), 21);
        assert_eq!(frames[0][1], 28);
        assert_eq!(frames[0][2], 0);
        assert_eq!(frames[20][1], 16); // 576 - 20 * 28 = 16
        assert_eq!(frames[20][2], 20);
    }

    #[test]
    fn side_light_and_settings_and_clock_payloads() {
        assert_eq!(side_light_wire_code(0), 0x24);
        assert_eq!(side_light_wire_code(1), 0x20);
        let sf = dongle_side_light_frame(0);
        assert_eq!(sf[0], 0x05);
        assert_eq!(sf[1], 0x01);
        assert_eq!(sf[3], 0x24);
        assert_eq!(&sf[17..19], &[0xAA, 0x55]);

        let sp = settings_payload(&S75ProSettings {
            win_lock: true,
            alt_f4: false,
            alt_tab: true,
            fn_toggle: false,
            sleep_idx: 2,
            response: 4,
        });
        assert_eq!(sp, [0x00, 0x01, 1, 0, 1, 0, 2, 0, 4, 0, 0, 0, 0, 0]);

        assert_eq!(sleep_secs_to_s75pro(0), (0, 0));
        assert_eq!(sleep_secs_to_s75pro(60), (1, 60));
        assert_eq!(sleep_secs_to_s75pro(300), (2, 300));
        assert_eq!(sleep_secs_to_s75pro(1800), (3, 1800));
    }

    #[test]
    fn keymap_entry_and_per_key_block_roundtrip() {
        // Default -> [0, 0, 0, 0]
        assert_eq!(encode_s75pro_keymap_entry([0, 0, 4, 0], true), [0, 0, 0, 0]);
        // Disabled -> [0x05, 0x03, 0, 0]
        assert_eq!(
            encode_s75pro_keymap_entry([0, 0, 0, 0], false),
            [0x05, 0x03, 0, 0]
        );
        // Key A -> [0x02, 0, 4, 0]
        assert_eq!(
            encode_s75pro_keymap_entry([0, 0, 4, 0], false),
            [0x02, 0, 4, 0]
        );
        // Ctrl+C -> [0x02, 0x01, 6, 0]
        assert_eq!(
            encode_s75pro_keymap_entry([0, 0x01, 6, 0], false),
            [0x02, 0x01, 6, 0]
        );
        // Lone modifier LGui (0xE3) -> [0x02, 0x08, 0, 0]
        assert_eq!(
            encode_s75pro_keymap_entry([0, 0, 0xE3, 0], false),
            [0x02, 0x08, 0, 0]
        );
        // Media Volume Up (0x00E9) -> [0x03, 0xE9, 0x00, 0]
        assert_eq!(
            encode_s75pro_keymap_entry([3, 0, 0xE9, 0x00], false),
            [0x03, 0xE9, 0x00, 0]
        );
        // Mouse Left / Wheel Up & Down (both direct and KB_REMAP_MOUSE UI encodings)
        assert_eq!(
            encode_s75pro_keymap_entry([1, 1, 0, 0], false),
            [0x01, 0x01, 0x01, 0]
        );
        assert_eq!(
            encode_s75pro_keymap_entry([1, 0, 240, 0], false),
            [0x01, 0x01, 0x01, 0]
        );
        assert_eq!(
            encode_s75pro_keymap_entry([1, 8, 0, 0], false),
            [0x01, 0x03, 0x01, 0]
        );
        assert_eq!(
            encode_s75pro_keymap_entry([1, 9, 0, 0], false),
            [0x01, 0x03, 0xFF, 0]
        );
        assert_eq!(
            encode_s75pro_keymap_entry([1, 0, 245, 1], false),
            [0x01, 0x03, 0x01, 0]
        );
        assert_eq!(
            encode_s75pro_keymap_entry([1, 0, 245, 255], false),
            [0x01, 0x03, 0xFF, 0]
        );

        // Per-key RGB encode + decode roundtrip
        let mut colors = vec![(0u8, 0u8, 0u8); 128];
        colors[1] = (255, 0, 0); // Esc
        colors[94] = (0, 255, 128); // Space
        let block = encode_per_key_block(&colors);
        assert_eq!(&block[574..576], &[0xAA, 0x55]);
        assert_eq!(&block[4..8], &[1, 255, 0, 0]);
        assert_eq!(&block[94 * 4..94 * 4 + 4], &[94, 0, 255, 128]);
        let decoded = decode_per_key_block(&block);
        assert_eq!(decoded[1], (255, 0, 0));
        assert_eq!(decoded[94], (0, 255, 128));
    }

    #[test]
    fn slot_tables_and_product_guards() {
        assert_eq!(S75PRO_LED_SLOTS.len(), 80);
        assert_eq!(S75PRO_REMAPPABLE_SLOTS.len(), 79);
        assert!(S75PRO_LED_SLOTS.contains(&S75PRO_FN_SLOT));
        assert!(!S75PRO_REMAPPABLE_SLOTS.contains(&S75PRO_FN_SLOT));

        assert!(is_compatible_s75pro_product("AULA S75 Pro", true));
        assert!(is_compatible_s75pro_product("SONiX USB DEVICE", true));
        assert!(!is_compatible_s75pro_product("AULA F108 Pro", true));
        assert!(!is_compatible_s75pro_product("AULA L99", true));
        assert!(is_compatible_s75pro_product(
            "2.4G Wireless Receiver",
            false
        ));
        assert!(!is_compatible_s75pro_product(
            "Apple Internal Keyboard",
            false
        ));
    }

    #[test]
    fn build_keymap_block_matches_layout_and_protects_fn_slot() {
        let mut kb = default_aula_s75_pro_state(false);
        let slots = crate::device::layout::layout_slots(&kb);
        assert_eq!(slots.len(), 80);
        for &s in S75PRO_LED_SLOTS {
            assert!(slots.contains(&s), "layout missing S75 Pro slot {s}");
        }

        // Factory default base layer encodes all zeros + AA 55 trailer
        let def_block = build_keymap_block(&kb, false);
        assert_eq!(&def_block[574..576], &[0xAA, 0x55]);
        assert!(def_block[..574].iter().all(|&b| b == 0));

        // Remap Esc(1) -> Space, disable Caps(55), attempt to touch Fn(96)
        kb.keymap[1] = [0, 0, 44, 0];
        kb.keymap[55] = [0, 0, 0, 0];
        kb.keymap[S75PRO_FN_SLOT as usize] = [0, 0, 4, 0];
        let block = build_keymap_block(&kb, false);
        assert_eq!(&block[1 * 4..1 * 4 + 4], &[0x02, 0x00, 44, 0x00]);
        assert_eq!(&block[55 * 4..55 * 4 + 4], &[0x05, 0x03, 0x00, 0x00]);
        // Fn slot 96 MUST remain untouched!
        assert_eq!(
            &block[S75PRO_FN_SLOT as usize * 4..S75PRO_FN_SLOT as usize * 4 + 4],
            &[0, 0, 0, 0]
        );

        // Fn layer remap on Q(38) -> Media Mute (0x00E2)
        kb.fn_keymap[38] = [3, 0, 0xE2, 0];
        let fn_block = build_keymap_block(&kb, true);
        assert_eq!(&fn_block[38 * 4..38 * 4 + 4], &[0x03, 0xE2, 0x00, 0x00]);
        assert_eq!(&fn_block[574..576], &[0xAA, 0x55]);
    }
}
