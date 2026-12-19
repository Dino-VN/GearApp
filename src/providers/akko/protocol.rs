//! Pure RongYuan packet codecs, checksums, Hall Effect travel/deadzone math,
//! RGB/sleep/macro serializers, and real-time travel report decoders.
//!
//! Zero `hidapi` imports — all wire encoding/decoding is unit-testable in isolation.

use crate::device::{
    KeyboardMacro, KeyboardMacroEvent, KeyboardProtocol, KeyboardRgbState, KeyboardSleepConfig,
    KeyboardState,
};

pub(crate) const VENDOR_USAGE_PAGE: u16 = 0xFFFF;
pub(crate) const VENDOR_USAGE: u16 = 0x02;
pub(crate) const VENDOR_INPUT_USAGE: u16 = 0x01;
pub(crate) const VENDOR_INPUT_ALT_USAGE_PAGE: u16 = 0xFFFE;
pub(crate) const VENDOR_INPUT_REPORT_ID: u8 = 0x05;
pub(crate) const PAYLOAD_LEN: usize = 64;

// Checksum modes
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChecksumMode {
    Bit7,
    Bit8,
    None,
}

// Common opcodes
pub(crate) const CMD_GET_DEVICE_ID: u8 = 0x8F;
pub(crate) const CMD_GET_RF_VER: u8 = 0x80;
pub(crate) const CMD_YC_GET_USB_VER_8K: u8 = 0xF0;
pub(crate) const CMD_GET_FEATURE_LIST: u8 = 0xE6;
pub(crate) const CMD_RY_GET_BATTERY: u8 = 0x82;

pub(crate) const CMD_RY_SET_POLLING: u8 = 0x03;
pub(crate) const CMD_RY_GET_POLLING: u8 = 0x83;
pub(crate) const CMD_YC_SET_POLLING: u8 = 0x04;
pub(crate) const CMD_YC_GET_POLLING: u8 = 0x84;

pub(crate) const CMD_RY_SET_PROFILE: u8 = 0x04;
pub(crate) const CMD_RY_GET_PROFILE: u8 = 0x84;
pub(crate) const CMD_YC_SET_PROFILE: u8 = 0x05;
pub(crate) const CMD_YC_GET_PROFILE: u8 = 0x85;

pub(crate) const CMD_RY_SET_RESET: u8 = 0x01;
pub(crate) const CMD_YC_SET_RESET: u8 = 0x02;

pub(crate) const CMD_SET_LEDPARAM: u8 = 0x07;
pub(crate) const CMD_GET_LEDPARAM: u8 = 0x87;
pub(crate) const CMD_SET_SLEDPARAM: u8 = 0x08;
pub(crate) const CMD_GET_SLEDPARAM: u8 = 0x88;

pub(crate) const CMD_RY_SET_OPTIONS: u8 = 0x09;
pub(crate) const CMD_RY_GET_OPTIONS: u8 = 0x89;
pub(crate) const CMD_YC_SET_OPTIONS: u8 = 0x06;
pub(crate) const CMD_YC_GET_OPTIONS: u8 = 0x86;

pub(crate) const CMD_RY_SET_KEYMAP: u8 = 0x0A;
pub(crate) const CMD_RY_GET_KEYMAP: u8 = 0x8A;
pub(crate) const CMD_YC_SET_SINGLE_KEY: u8 = 0x13;
pub(crate) const CMD_YC_GET_KEYMAP: u8 = 0x89;

pub(crate) const CMD_RY_SET_FN: u8 = 0x10;
pub(crate) const CMD_YC_SET_FN_SIMPLE: u8 = 0x15;
pub(crate) const CMD_GET_FN: u8 = 0x90;

pub(crate) const CMD_RY_SET_SLEEPTIME: u8 = 0x11;
pub(crate) const CMD_RY_GET_SLEEPTIME: u8 = 0x91;
pub(crate) const CMD_YC_SET_SLEEPTIME: u8 = 0x12;
pub(crate) const CMD_YC_GET_SLEEPTIME: u8 = 0x92;

pub(crate) const CMD_RY_SET_MACRO: u8 = 0x0B;
pub(crate) const CMD_YC_SET_MACRO: u8 = 0x16;
pub(crate) const CMD_GET_MACRO: u8 = 0x8B;

pub(crate) const CMD_SET_MULTI_MAGNETISM: u8 = 0x65;
pub(crate) const CMD_GET_MULTI_MAGNETISM: u8 = 0xE5;
pub(crate) const CMD_YC_SET_MAG_MODE: u8 = 0x1D;
pub(crate) const CMD_YC_GET_MAG_MODE: u8 = 0x9D;
pub(crate) const CMD_SET_MAGNETISM_REPORT: u8 = 0x1B;
pub(crate) const CMD_CALIBRATE_MIN: u8 = 0x1C;

// Magnetism sub-commands
pub(crate) const MAG_ACTUATION: u8 = 0x00;
pub(crate) const MAG_RELEASE: u8 = 0x01;
pub(crate) const MAG_RT_PRESS: u8 = 0x02;
pub(crate) const MAG_RT_RELEASE: u8 = 0x03;
pub(crate) const MAG_DKS_TRAVEL: u8 = 0x04;
pub(crate) const MAG_MT_TIME: u8 = 0x05;
pub(crate) const MAG_BOTTOM_DZ: u8 = 0x06;
pub(crate) const MAG_MODE_AND_RT: u8 = 0x07;
pub(crate) const MAG_DKS_TRIGGERS_SET: u8 = 0x08;
pub(crate) const MAG_SOCD_PARTNER: u8 = 0x09;
pub(crate) const MAG_DKS_TRIGGERS_GET: u8 = 0x0A;
pub(crate) const MAG_TOP_DZ: u8 = 0xFB;

// Dongle control opcodes (raw, no checksum)
pub(crate) const DONGLE_SELECT: u8 = 0xF6;
pub(crate) const DONGLE_STATUS: u8 = 0xF7;
pub(crate) const DONGLE_READ_NOTICE: u8 = 0xFC;
pub(crate) const DONGLE_TARGET_KB: u8 = 0x0A;

// Akko & MonsGeek reversed RGB flag convention
const RGB_FLAG_DAZZLE: u8 = 7;
const RGB_FLAG_NORMAL: u8 = 8;

const COMMON_RGB_COLORS: [(u8, u8, u8); 7] = [
    (0xFF, 0x00, 0x00),
    (0x00, 0xFF, 0x00),
    (0x00, 0x00, 0xFF),
    (0xFF, 0x55, 0x00),
    (0x77, 0x00, 0xFF),
    (0xFF, 0xFF, 0x00),
    (0xFF, 0xFF, 0xFF),
];

pub(crate) fn encode_packet(payload: &[u8], mode: ChecksumMode) -> [u8; PAYLOAD_LEN] {
    let mut buf = [0u8; PAYLOAD_LEN];
    let n = payload.len().min(PAYLOAD_LEN);
    buf[..n].copy_from_slice(&payload[..n]);
    match mode {
        ChecksumMode::Bit7 => {
            let sum = buf[0..7].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
            buf[7] = 255u8.wrapping_sub(sum);
        }
        ChecksumMode::Bit8 => {
            let sum = buf[0..8].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
            buf[8] = 255u8.wrapping_sub(sum);
        }
        ChecksumMode::None => {}
    }
    buf
}

pub(crate) fn encode_polling_rate(proto: KeyboardProtocol, hz: u32) -> u8 {
    match proto {
        KeyboardProtocol::Ry5088 => match hz {
            8000 => 0,
            4000 => 1,
            2000 => 2,
            1000 => 3,
            500 => 4,
            250 => 5,
            125 => 6,
            _ => 3,
        },
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
            match hz {
                8000 => 0,
                4000 => 1,
                2000 => 2,
                1000 => 3,
                500 => 4,
                125 => 5,
                _ => 3,
            }
        }
    }
}

pub(crate) fn decode_polling_rate(proto: KeyboardProtocol, code: u8) -> u32 {
    match proto {
        KeyboardProtocol::Ry5088 => match code {
            0 => 8000,
            1 => 4000,
            2 => 2000,
            3 => 1000,
            4 => 500,
            5 => 250,
            6 => 125,
            _ => 1000,
        },
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
            match code {
                0 => 8000,
                1 => 4000,
                2 => 2000,
                3 => 1000,
                4 => 500,
                5 => 125,
                _ => 1000,
            }
        }
    }
}

/// Convert `0.01 mm` UI travel units to raw firmware value for RY5088 (u16 LE)
/// using `scale` units/mm (`10`, `100`, `200`, or `1000`).
pub(crate) fn um10_to_ry5088_raw(um10: u16, scale: u16) -> u16 {
    let val = ((um10 as u32) * (scale as u32) + 50) / 100;
    val.min(u16::MAX as u32) as u16
}

/// Convert raw RY5088 firmware value back to `0.01 mm` UI units.
pub(crate) fn ry5088_raw_to_um10(raw: u16, scale: u16) -> u16 {
    let s = scale.max(1) as u32;
    (((raw as u32) * 100 + s / 2) / s).min(450) as u16
}

/// Convert `0.01 mm` UI travel units to the YC3121 raw travel value.
///
/// Akko's YC3121 firmware uses the same precision selected by its firmware
/// version as the official driver. Travel fields are always serialized as a
/// little-endian `u16`, even when the precision is 10 units/mm.
pub(crate) fn um10_to_yc3121_raw(um10: u16, precision: u16) -> u16 {
    let precision = precision.max(10) as u32;
    (((um10 as u32) * precision + 50) / 100).min(u16::MAX as u32) as u16
}

/// Convert a YC3121 raw travel value back to `0.01 mm` UI units.
pub(crate) fn yc3121_raw_to_um10(raw: u16, precision: u16) -> u16 {
    let precision = precision.max(10) as u32;
    (((raw as u32) * 100 + precision / 2) / precision).min(400) as u16
}

/// YC3121 bottom deadzone uses the same direct `u16` travel encoding as the
/// other magnetic travel fields. The earlier one-byte/inverted implementation
/// was a protocol mismatch and made Akko firmware restore the previous value.
pub(crate) fn um10_to_yc3121_dz_raw(um10: u16, precision: u16) -> u16 {
    um10_to_yc3121_raw(um10, precision)
}

pub(crate) fn yc3121_dz_raw_to_um10(raw: u16, precision: u16) -> u16 {
    yc3121_raw_to_um10(raw, precision)
}

// YC3121 has two magnetic-table wire formats.  Firmware before the newer
// 0.01/0.005/0.001 mm precision table stores one byte per key.  The byte is
// offset by one for travel fields, and the dead-zone field is inverted.  The
// newer table stores a little-endian u16 directly in precision units.  Keep
// the legacy conversion at this protocol seam so callers cannot accidentally
// send the modern two-byte representation to an older Akko board.
pub(crate) fn yc3121_legacy_raw(um10: u16) -> u8 {
    (((um10 as u32 + 5) / 10)
        .saturating_sub(1)
        .min(u8::MAX as u32)) as u8
}

pub(crate) fn yc3121_legacy_um10(raw: u8) -> u16 {
    ((raw as u32 + 1) * 10).min(u16::MAX as u32) as u16
}

pub(crate) fn yc3121_legacy_deadzone_raw(um10: u16) -> u8 {
    let units = ((um10 as u32 + 5) / 10).min(39);
    (39 - units) as u8
}

pub(crate) fn yc3121_legacy_deadzone_um10(raw: u8) -> u16 {
    (39u16.saturating_sub(raw.min(39) as u16)) * 10
}

pub(crate) fn yc3121_uses_legacy_magnetism(precision: u16) -> bool {
    precision <= 10
}

pub(crate) fn yc3121_precision_from_version(version: u16) -> u16 {
    if (0x0300..0x0500).contains(&version) {
        100
    } else if version >= 0x0500 {
        200
    } else {
        10
    }
}

pub(crate) fn yc3121_travel_at(bytes: &[u8], index: usize) -> Option<u16> {
    let off = index.checked_mul(2)?;
    (off + 1 < bytes.len()).then(|| u16::from_le_bytes([bytes[off], bytes[off + 1]]))
}

/// Detect when a keyboard echoes back our own `0xE5` request packet verbatim
/// (occurs on YC3121 firmware < v2.00 or while a hardware preset mode is active).
pub(crate) fn is_magnetism_echo(req: &[u8], resp: &[u8; PAYLOAD_LEN]) -> bool {
    let expected = encode_packet(req, ChecksumMode::Bit7);
    resp[..8] == expected[..8] && resp[8..].iter().all(|&b| b == 0)
}

/// Apply Akko's YC3121 hardware magnetic preset table (`0x9D`/`0x1D`) to all keys
/// (`0 = Comfort 2.0mm`, `1 = Sensitive 0.5mm`, `2 = Gaming 0.5mm + RT`, `3 = Custom`).
pub fn apply_yc3121_preset_to_keys(kb: &mut KeyboardState, preset: u8) {
    match preset {
        0 => {
            for k in &mut kb.keys {
                k.actuation_um10 = 200;
                k.release_um10 = 200;
                k.rapid_trigger = false;
                k.rt_press_um10 = 50;
                k.rt_release_um10 = 50;
                k.bottom_deadzone_um10 = 30;
            }
        }
        1 => {
            for k in &mut kb.keys {
                k.actuation_um10 = 50;
                k.release_um10 = 50;
                k.rapid_trigger = false;
                k.rt_press_um10 = 50;
                k.rt_release_um10 = 50;
                k.bottom_deadzone_um10 = 30;
            }
        }
        2 => {
            for k in &mut kb.keys {
                k.actuation_um10 = 50;
                k.release_um10 = 50;
                k.rapid_trigger = true;
                k.rt_press_um10 = 50;
                k.rt_release_um10 = 50;
                k.bottom_deadzone_um10 = 30;
            }
        }
        _ => {}
    }
}

/// Encode RGB SET packet (`0x07` main LED or `0x08` side LED) with `Bit8` checksum,
/// Akko/MonsGeek `DAZZLE=7 / NORMAL=8`, and `0xFFFFFF -> 0xFAFEFA` pure-white clamp.
pub(crate) fn encode_rgb_set_packet_cmd(cmd: u8, rgb: KeyboardRgbState) -> [u8; PAYLOAD_LEN] {
    let speed_raw = 4u8.saturating_sub(rgb.speed.min(4));
    let bright_raw = rgb.brightness.min(4);
    let color_flag = if rgb.dazzle {
        RGB_FLAG_DAZZLE
    } else {
        RGB_FLAG_NORMAL
    };
    let (r, g, b) = if rgb.color == (0xFF, 0xFF, 0xFF) {
        (0xFA, 0xFE, 0xFA)
    } else {
        rgb.color
    };
    let b4 = match rgb.mode {
        13 => rgb.option << 4,
        21 => 0,
        20 | 22 => (rgb.option << 4) | if rgb.dazzle { 0 } else { 4 },
        _ => (rgb.option << 4) | (color_flag & 0x0F),
    };
    let (pr, pg, pb) = if rgb.mode == 13 {
        (0, 200, 200)
    } else {
        (r, g, b)
    };
    encode_packet(
        &[cmd, rgb.mode, speed_raw, bright_raw, b4, pr, pg, pb],
        ChecksumMode::Bit8,
    )
}

pub(crate) fn encode_rgb_set_packet(rgb: KeyboardRgbState) -> [u8; PAYLOAD_LEN] {
    encode_rgb_set_packet_cmd(CMD_SET_LEDPARAM, rgb)
}

/// Encode wireless sleep timer SET packet (`0x11` RY5088 / `0x12` YC3121, LE u16 seconds at bytes 8..16).
pub(crate) fn encode_sleep_time_packet(
    proto: KeyboardProtocol,
    sleep: KeyboardSleepConfig,
) -> [u8; PAYLOAD_LEN] {
    let mut payload = [0u8; PAYLOAD_LEN];
    payload[0] = match proto {
        KeyboardProtocol::Ry5088 => CMD_RY_SET_SLEEPTIME,
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
            CMD_YC_SET_SLEEPTIME
        }
    };
    payload[8..10].copy_from_slice(&sleep.bt_idle_secs.to_le_bytes());
    payload[10..12].copy_from_slice(&sleep.rf24_idle_secs.to_le_bytes());
    payload[12..14].copy_from_slice(&sleep.bt_deep_secs.to_le_bytes());
    payload[14..16].copy_from_slice(&sleep.rf24_deep_secs.to_le_bytes());
    encode_packet(&payload, ChecksumMode::Bit7)
}

/// Decode wireless sleep timer GET response (`0x91` RY5088 bytes 8..16, `0x92` YC3121 bytes 1..9).
pub(crate) fn decode_sleep_time_response(
    proto: KeyboardProtocol,
    resp: &[u8; PAYLOAD_LEN],
) -> Option<KeyboardSleepConfig> {
    let expected = match proto {
        KeyboardProtocol::Ry5088 => CMD_RY_GET_SLEEPTIME,
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
            CMD_YC_GET_SLEEPTIME
        }
    };
    if resp[0] != expected {
        return None;
    }
    let off = match proto {
        KeyboardProtocol::Ry5088 => 8,
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => 1,
    };
    let bt_idle = u16::from_le_bytes([resp[off], resp[off + 1]]);
    let rf24_idle = u16::from_le_bytes([resp[off + 2], resp[off + 3]]);
    let bt_deep = u16::from_le_bytes([resp[off + 4], resp[off + 5]]);
    let rf24_deep = u16::from_le_bytes([resp[off + 6], resp[off + 7]]);
    if bt_idle == 0 && rf24_idle == 0 && bt_deep == 0 && rf24_deep == 0 {
        return None;
    }
    Some(KeyboardSleepConfig {
        bt_idle_secs: bt_idle,
        rf24_idle_secs: rf24_idle,
        bt_deep_secs: bt_deep,
        rf24_deep_secs: rf24_deep,
    })
}

/// Encode a [`KeyboardMacro`] into Akko/MonsGeek's 256-byte onboard macro buffer
/// (`[repeat_lo, repeat_hi, event_bytes...]`).
pub(crate) fn encode_macro_buffer(m: &KeyboardMacro) -> [u8; 256] {
    let mut buf = [0u8; 256];
    let rep = m.repeat_count.max(1);
    buf[0..2].copy_from_slice(&rep.to_le_bytes());
    let mut pos = 2usize;
    for ev in &m.events {
        match *ev {
            KeyboardMacroEvent::Key {
                hid_code,
                is_down,
                delay_ms,
            } => {
                let needed = if delay_ms <= 127 { 2 } else { 4 };
                if pos + needed > 252 {
                    break;
                }
                buf[pos] = hid_code;
                if delay_ms <= 127 {
                    buf[pos + 1] = if is_down { 0x80 } else { 0x00 } | (delay_ms as u8);
                    pos += 2;
                } else {
                    buf[pos + 1] = if is_down { 0x80 } else { 0x00 };
                    buf[pos + 2..pos + 4].copy_from_slice(&delay_ms.to_le_bytes());
                    pos += 4;
                }
            }
            KeyboardMacroEvent::MouseButton {
                code,
                is_down,
                delay_ms,
            } => {
                let needed = if delay_ms <= 127 { 2 } else { 4 };
                if pos + needed > 252 {
                    break;
                }
                buf[pos] = code.clamp(240, 244);
                if delay_ms <= 127 {
                    buf[pos + 1] = if is_down { 0x80 } else { 0x00 } | (delay_ms as u8);
                    pos += 2;
                } else {
                    buf[pos + 1] = if is_down { 0x80 } else { 0x00 };
                    buf[pos + 2..pos + 4].copy_from_slice(&delay_ms.to_le_bytes());
                    pos += 4;
                }
            }
            KeyboardMacroEvent::MouseMove { dx, dy, delay_ms } => {
                let needed = if delay_ms <= 127 { 4 } else { 6 };
                if pos + needed > 252 {
                    break;
                }
                buf[pos] = 249;
                if delay_ms <= 127 {
                    buf[pos + 1] = (delay_ms as u8) << 1;
                    buf[pos + 2] = dx as u8;
                    buf[pos + 3] = dy as u8;
                    pos += 4;
                } else {
                    buf[pos + 1] = 0;
                    buf[pos + 2] = dx as u8;
                    buf[pos + 3] = dy as u8;
                    buf[pos + 4..pos + 6].copy_from_slice(&delay_ms.to_le_bytes());
                    pos += 6;
                }
            }
        }
    }
    buf
}

/// Decode an onboard 256-byte macro buffer returned by `0x8B` back into a [`KeyboardMacro`].
pub(crate) fn decode_macro_buffer(index: u8, buf: &[u8]) -> KeyboardMacro {
    if buf.len() < 6 {
        return KeyboardMacro::empty(index);
    }
    let repeat_count = u16::from_le_bytes([buf[0], buf[1]]).max(1);
    let mut events = Vec::new();
    let mut i = 2usize;
    while i + 2 <= buf.len() {
        let code = buf[i];
        if code == 0 && (i + 3 >= buf.len() || buf[i..i + 4] == [0, 0, 0, 0]) {
            break;
        }
        if code == 249 {
            if i + 4 > buf.len() {
                break;
            }
            let dbyte = buf[i + 1];
            let dx = buf[i + 2] as i8;
            let dy = buf[i + 3] as i8;
            let delay_ms = if dbyte != 0 {
                i += 4;
                (dbyte >> 1) as u16
            } else {
                if i + 6 > buf.len() {
                    break;
                }
                let d = u16::from_le_bytes([buf[i + 4], buf[i + 5]]);
                i += 6;
                d
            };
            events.push(KeyboardMacroEvent::MouseMove { dx, dy, delay_ms });
        } else {
            let flags = buf[i + 1];
            let is_down = (flags & 0x80) != 0;
            let short_delay = flags & 0x7F;
            let delay_ms = if short_delay != 0 {
                i += 2;
                short_delay as u16
            } else {
                if i + 4 > buf.len() {
                    break;
                }
                let d = u16::from_le_bytes([buf[i + 2], buf[i + 3]]);
                i += 4;
                d
            };
            if (4..=239).contains(&code) {
                events.push(KeyboardMacroEvent::Key {
                    hid_code: code,
                    is_down,
                    delay_ms,
                });
            } else if (240..=244).contains(&code) {
                events.push(KeyboardMacroEvent::MouseButton {
                    code,
                    is_down,
                    delay_ms,
                });
            }
        }
    }
    KeyboardMacro {
        index,
        name: format!("Macro {}", index + 1),
        repeat_count,
        events,
    }
}

pub(crate) fn decode_rgb_get_response(resp: &[u8]) -> Option<KeyboardRgbState> {
    if resp.len() < 8 {
        return None;
    }
    let mode = resp[1];
    let speed = 4u8.saturating_sub(resp[2].min(4));
    let brightness = resp[3].min(4);
    let option = resp[4] >> 4;
    let flag = resp[4] & 0x0F;
    let dazzle = flag == RGB_FLAG_DAZZLE;
    let color = if (flag as usize) < COMMON_RGB_COLORS.len() {
        COMMON_RGB_COLORS[flag as usize]
    } else if (resp[5], resp[6], resp[7]) == (0xFA, 0xFE, 0xFA) {
        (0xFF, 0xFF, 0xFF)
    } else {
        (resp[5], resp[6], resp[7])
    };
    Some(KeyboardRgbState {
        mode,
        brightness,
        speed,
        color,
        dazzle,
        option,
    })
}

pub(crate) fn format_fw_u16(ver: u16) -> String {
    if ver == 0 {
        return "Unknown".into();
    }
    let major = ver >> 8;
    let minor = ver & 0xFF;
    format!("v{major}.{minor:02}")
}

/// Payload for `[0x1B, enabled]` feature command that starts/stops real-time analog travel reporting.
pub(crate) const fn magnetism_report_payload(enabled: bool) -> [u8; 2] {
    [CMD_SET_MAGNETISM_REPORT, enabled as u8]
}

/// Decode a vendor input HID report carrying real-time Hall Effect travel depth (`0x1B`).
///
/// Accepts both numbered Report ID `0x05` (`[0x05, 0x1B, lo, hi, ...]`, standard on macOS and
/// Windows for RongYuan Interface 1) and unnumbered `[0x1B, lo, hi, ...]` payloads.
/// Returns `None` for unrelated reports on the same composite interface (NKRO, media, mouse).
pub(crate) fn decode_magnetism_travel_report(
    buf: &[u8],
    travel_scale: u16,
    max_travel_um10: u16,
) -> Option<f32> {
    let (lo, hi) =
        if buf.len() >= 4 && buf[0] == VENDOR_INPUT_REPORT_ID && buf[1] == CMD_SET_MAGNETISM_REPORT
        {
            (buf[2], buf[3])
        } else if buf.len() >= 3 && buf[0] == CMD_SET_MAGNETISM_REPORT {
            (buf[1], buf[2])
        } else {
            return None;
        };

    let scale = travel_scale.max(10) as f32;
    let raw = if travel_scale <= 10 {
        lo as u16
    } else {
        u16::from_le_bytes([lo, hi])
    };
    let max_mm = (max_travel_um10 as f32 / 100.0).clamp(3.0, 4.5);
    Some((raw as f32 / scale).clamp(0.0, max_mm))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::KeyboardLayoutKind;
    use crate::device::keyboard::stale_socd_partners;
    use crate::device::layout::default_slot_entry;
    use crate::providers::akko::catalog::{default_keyboard_state, lookup_model_by_device_id};

    #[test]
    fn checksum_bit7_and_bit8_match_rongyuan_spec() {
        // 0x8F Get Device ID -> Bit7 checksum = 255 - 0x8F = 0x70
        let p = encode_packet(&[CMD_GET_DEVICE_ID], ChecksumMode::Bit7);
        assert_eq!(p[0], 0x8F);
        assert_eq!(p[7], 0x70);

        // 0xE6 Feature List -> Bit7 checksum = 255 - 0xE6 = 0x19
        let e6 = encode_packet(&[CMD_GET_FEATURE_LIST], ChecksumMode::Bit7);
        assert_eq!(e6[7], 0x19);

        // 0x07 SET_LEDPARAM -> Bit8 checksum at byte 8
        let rgb = KeyboardRgbState {
            mode: 1,
            brightness: 4,
            speed: 4,
            color: (0xFF, 0xFF, 0xFF),
            dazzle: false,
            option: 0,
        };
        let led = encode_rgb_set_packet(rgb);
        assert_eq!(led[0], 0x07);
        assert_eq!(led[1], 1); // Static
        assert_eq!(led[2], 0); // 4 - 4 = 0 (fastest)
        assert_eq!(led[3], 4);
        assert_eq!(led[4], RGB_FLAG_NORMAL); // 8 on Akko/MonsGeek!
        assert_eq!((led[5], led[6], led[7]), (0xFA, 0xFE, 0xFA)); // pure white clamp
        let expected_sum = led[0..8].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(led[8], 255u8.wrapping_sub(expected_sum));

        // Round-trip decode maps 0xFAFEFA back to 0xFFFFFF
        let decoded = decode_rgb_get_response(&led).unwrap();
        assert_eq!(decoded.mode, 1);
        assert_eq!(decoded.speed, 4);
        assert_eq!(decoded.brightness, 4);
        assert!(!decoded.dazzle);
        assert_eq!(decoded.color, (0xFF, 0xFF, 0xFF));
    }

    #[test]
    fn yc3121_and_ry5088_travel_and_deadzone_roundtrip() {
        // RY5088 0.01mm (scale=100) & 0.005mm (scale=200)
        for um10 in [10u16, 25, 40, 125, 200, 340] {
            let r100 = um10_to_ry5088_raw(um10, 100);
            assert_eq!(r100, um10);
            assert_eq!(ry5088_raw_to_um10(r100, 100), um10);

            let r200 = um10_to_ry5088_raw(um10, 200);
            assert_eq!(r200, um10 * 2);
            assert_eq!(ry5088_raw_to_um10(r200, 200), um10);
        }

        // YC3121 v1.04 uses Akko precision 100 and two-byte LE travel values.
        assert_eq!(um10_to_yc3121_raw(10, 100), 10);
        assert_eq!(um10_to_yc3121_raw(200, 100), 200);
        assert_eq!(um10_to_yc3121_raw(400, 100), 400);
        assert_eq!(yc3121_raw_to_um10(10, 100), 10);
        assert_eq!(yc3121_raw_to_um10(200, 100), 200);
        assert_eq!(yc3121_raw_to_um10(400, 100), 400);
        assert_eq!(um10_to_yc3121_raw(200, 200), 400);
        assert_eq!(yc3121_raw_to_um10(400, 200), 200);

        // YC3121 bottom deadzone is direct, not inverted.
        assert_eq!(um10_to_yc3121_dz_raw(30, 100), 30);
        assert_eq!(yc3121_dz_raw_to_um10(30, 100), 30);
        assert_eq!(yc3121_precision_from_version(0x0400), 100);
        assert_eq!(yc3121_precision_from_version(0x0200), 10);

        // YC3121 v2.x uses the legacy one-byte table. Akko's simple writer
        // stores (distance in 0.1 mm units) - 1 and inverts dead-zone bytes.
        assert_eq!(yc3121_legacy_raw(200), 19); // 2.00 mm
        assert_eq!(yc3121_legacy_um10(19), 200);
        assert_eq!(yc3121_legacy_deadzone_raw(30), 36); // 0.30 mm
        assert_eq!(yc3121_legacy_deadzone_um10(36), 30);
        assert!(yc3121_uses_legacy_magnetism(10));
        assert!(!yc3121_uses_legacy_magnetism(100));
    }

    #[test]
    fn polling_rate_tables_and_catalog_match_akko_monsgeek_specs() {
        // RY5088 has 250Hz at code 5 and 125Hz at code 6
        assert_eq!(encode_polling_rate(KeyboardProtocol::Ry5088, 8000), 0);
        assert_eq!(encode_polling_rate(KeyboardProtocol::Ry5088, 250), 5);
        assert_eq!(encode_polling_rate(KeyboardProtocol::Ry5088, 125), 6);
        assert_eq!(decode_polling_rate(KeyboardProtocol::Ry5088, 5), 250);
        assert_eq!(decode_polling_rate(KeyboardProtocol::Ry5088, 6), 125);

        // YC3121 8K has 125Hz at code 5 (no 250Hz)
        assert_eq!(encode_polling_rate(KeyboardProtocol::Yc3121, 8000), 0);
        assert_eq!(encode_polling_rate(KeyboardProtocol::Yc3121, 125), 5);
        assert_eq!(decode_polling_rate(KeyboardProtocol::Yc3121, 5), 125);

        // Catalog checks
        let mod007_yc = lookup_model_by_device_id(1637).expect("MOD007B V3 HE YC3121");
        assert_eq!(mod007_yc.layout, KeyboardLayoutKind::Layout75);
        assert_eq!(mod007_yc.proto, KeyboardProtocol::Yc3121);

        let mod007_ry = lookup_model_by_device_id(2871).expect("MOD007B V3 HE RY5088");
        assert_eq!(mod007_ry.layout, KeyboardLayoutKind::Layout75);
        assert_eq!(mod007_ry.proto, KeyboardProtocol::Ry5088);

        let fun60 = lookup_model_by_device_id(2304).expect("FUN60 PRO Wired");
        assert_eq!(fun60.layout, KeyboardLayoutKind::Layout60);
        assert_eq!(fun60.proto, KeyboardProtocol::Ry5088);
        assert_eq!(fun60.max_wired_hz, 8000);
    }

    #[test]
    fn magnetism_echo_detection_and_yc3121_presets() {
        let req = [CMD_GET_MULTI_MAGNETISM, MAG_ACTUATION, 0x01, 0x00];
        let echoed = encode_packet(&req, ChecksumMode::Bit7);
        assert!(is_magnetism_echo(&req, &echoed));

        // Real 64B travel data is not an echo
        let mut real = [19u8; PAYLOAD_LEN];
        real[0] = 19;
        assert!(!is_magnetism_echo(&req, &real));

        // Preset mapping matches Akko YC3121 table (Comfort/Sensitive/Gaming)
        let mut kb = default_keyboard_state(
            KeyboardLayoutKind::Layout75,
            KeyboardProtocol::Yc3121,
            1637,
            false,
        );
        apply_yc3121_preset_to_keys(&mut kb, 0);
        assert_eq!(kb.primary_key().actuation_um10, 200);
        assert!(!kb.primary_key().rapid_trigger);

        apply_yc3121_preset_to_keys(&mut kb, 1);
        assert_eq!(kb.primary_key().actuation_um10, 50);
        assert!(!kb.primary_key().rapid_trigger);

        apply_yc3121_preset_to_keys(&mut kb, 2);
        assert_eq!(kb.primary_key().actuation_um10, 50);
        assert!(kb.primary_key().rapid_trigger);
        assert_eq!(kb.primary_key().rt_press_um10, 50);
    }

    #[test]
    fn sleep_timer_and_macro_buffer_roundtrip() {
        let sleep = KeyboardSleepConfig {
            bt_idle_secs: 180,
            rf24_idle_secs: 300,
            bt_deep_secs: 1800,
            rf24_deep_secs: 2400,
        };
        let ry_pkt = encode_sleep_time_packet(KeyboardProtocol::Ry5088, sleep);
        assert_eq!(ry_pkt[0], CMD_RY_SET_SLEEPTIME);
        let mut ry_get = ry_pkt;
        ry_get[0] = CMD_RY_GET_SLEEPTIME;
        assert_eq!(
            decode_sleep_time_response(KeyboardProtocol::Ry5088, &ry_get),
            Some(sleep)
        );

        let mut yc_get = [0u8; PAYLOAD_LEN];
        yc_get[0] = CMD_YC_GET_SLEEPTIME;
        yc_get[1..3].copy_from_slice(&sleep.bt_idle_secs.to_le_bytes());
        yc_get[3..5].copy_from_slice(&sleep.rf24_idle_secs.to_le_bytes());
        yc_get[5..7].copy_from_slice(&sleep.bt_deep_secs.to_le_bytes());
        yc_get[7..9].copy_from_slice(&sleep.rf24_deep_secs.to_le_bytes());
        assert_eq!(
            decode_sleep_time_response(KeyboardProtocol::Yc3121, &yc_get),
            Some(sleep)
        );

        let m = KeyboardMacro {
            index: 2,
            name: "Macro 3".into(),
            repeat_count: 3,
            events: vec![
                KeyboardMacroEvent::Key {
                    hid_code: 4, // A
                    is_down: true,
                    delay_ms: 25,
                },
                KeyboardMacroEvent::Key {
                    hid_code: 4,
                    is_down: false,
                    delay_ms: 250, // > 127ms long delay
                },
                KeyboardMacroEvent::MouseButton {
                    code: 240, // Left click
                    is_down: true,
                    delay_ms: 15,
                },
                KeyboardMacroEvent::MouseMove {
                    dx: -12,
                    dy: 8,
                    delay_ms: 30,
                },
            ],
        };
        let encoded = encode_macro_buffer(&m);
        let decoded = decode_macro_buffer(2, &encoded);
        assert_eq!(decoded, m);
    }

    #[test]
    fn magnetism_travel_report_encode_and_decode() {
        let on = encode_packet(&magnetism_report_payload(true), ChecksumMode::Bit7);
        assert_eq!(on[0], CMD_SET_MAGNETISM_REPORT);
        assert_eq!(on[1], 1);
        assert_eq!(on[7], 255u8.wrapping_sub(CMD_SET_MAGNETISM_REPORT + 1));

        let off = encode_packet(&magnetism_report_payload(false), ChecksumMode::Bit7);
        assert_eq!(off[0], CMD_SET_MAGNETISM_REPORT);
        assert_eq!(off[1], 0);
        assert_eq!(off[7], 255u8.wrapping_sub(CMD_SET_MAGNETISM_REPORT));

        // Report ID 0x05 + 0x1B with 0.01mm precision (scale=100): 1.45 mm -> 145 (0x0091)
        let d100 = decode_magnetism_travel_report(&[0x05, 0x1B, 0x91, 0x00], 100, 340).unwrap();
        assert!((d100 - 1.45).abs() < 1e-4);

        // 0.005mm precision (scale=200): 2.50 mm -> 500 (0x01F4)
        let d200 = decode_magnetism_travel_report(&[0x05, 0x1B, 0xF4, 0x01], 200, 340).unwrap();
        assert!((d200 - 2.50).abs() < 1e-4);

        // 0.001mm precision (scale=1000): 3.255 mm -> 3255 (0x0CB7)
        let d1000 = decode_magnetism_travel_report(&[0x05, 0x1B, 0xB7, 0x0C], 1000, 340).unwrap();
        assert!((d1000 - 3.255).abs() < 1e-4);

        // 0.1mm precision (YC3121 / legacy RY5088, scale=10): uses single low byte only
        let d10 = decode_magnetism_travel_report(&[0x05, 0x1B, 23, 0xFF], 10, 400).unwrap();
        assert!((d10 - 2.3).abs() < 1e-4);

        // Unnumbered report fallback ([0x1B, lo, hi])
        let unnumbered = decode_magnetism_travel_report(&[0x1B, 0xC8, 0x00], 100, 400).unwrap();
        assert!((unnumbered - 2.0).abs() < 1e-4);

        // Clamps above max_travel_um10
        let clamped = decode_magnetism_travel_report(&[0x05, 0x1B, 0xE8, 0x03], 100, 340).unwrap();
        assert!((clamped - 3.4).abs() < 1e-4);

        // Ignores unrelated reports on shared composite Interface 1 (e.g. Report ID 1 NKRO)
        assert_eq!(
            decode_magnetism_travel_report(&[0x01, 0x1B, 0x04, 0x00], 100, 340),
            None
        );
        assert_eq!(
            decode_magnetism_travel_report(&[0x05, 0x0C, 0x01, 0x00], 100, 340),
            None
        );
        assert_eq!(
            decode_magnetism_travel_report(&[0x05, 0x1B], 100, 340),
            None
        );
    }

    #[test]
    fn stale_socd_partners_detects_orphaned_keys() {
        let mut kb = default_keyboard_state(
            KeyboardLayoutKind::Layout75,
            KeyboardProtocol::Yc3121,
            1637,
            false,
        );
        // Factory default binding for key A (matrix index 9) on Akko 75% HE
        assert_eq!(default_slot_entry(&kb, 9), [0, 0, 4, 0]);
        kb.keys[9].mode = 7;
        kb.keys[9].socd_partner = 21;
        kb.keys[21].mode = 7;
        kb.keys[21].socd_partner = 9;
        kb.keys[15].mode = 7;
        kb.keys[15].socd_partner = 27;
        kb.keys[27].mode = 7;
        kb.keys[27].socd_partner = 15;

        // Re-pairing A(9) with S(15) leaves D(21) and F(27) orphaned.
        assert_eq!(stale_socd_partners(&kb, &[9, 15]), vec![21, 27]);
        // Clearing A(9) alone leaves D(21) orphaned.
        assert_eq!(stale_socd_partners(&kb, &[9]), vec![21]);
        // Operating on the existing pair A(9)+D(21) leaves no stale partners.
        assert!(stale_socd_partners(&kb, &[9, 21]).is_empty());
    }
}
