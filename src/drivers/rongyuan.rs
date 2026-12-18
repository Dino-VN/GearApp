//! Native RongYuan WebHID protocol driver for **Akko MOD 007 HE** and **MonsGeek FUN60 PRO**
//! (supporting both **RY5088** and **YC3121** Hall Effect MCU generations, USB wired and 2.4G dongle).
//!
//! Protocol verified directly against production `web.akkogear.com` and `app.monsgeek.com` bundles:
//! - Vendor IDs: `0x3151` (Akko/MonsGeek), `0x38EE` (TMR / PC HE), `0x39AB` (FUN60 Rev D / JP)
//! - Vendor HID Interface: `usage_page = 0xFFFF`, `usage = 0x02`, Feature Report ID `0x00` (64B payload)
//! - Checksum: `Bit7` (`buf[7] = 255 - sum(buf[0..7])`) for all commands except LED SET (`0x07`/`0x08`)
//!   which use `Bit8` (`buf[8] = 255 - sum(buf[0..8])`).
//! - 2.4G Dongle framing (`0x4011`, `0x5026`, `0x502B`, `0x503B`, `0x38EE:0x0000`):
//!   `0xF7` status/battery/online/ready poll, `[0xF6, 0x0A]` select keyboard target, `[0xFC]` read notice.

use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::device::{
    ButtonBinding, ButtonSlot, ConnectionKind, DeviceCategory, DeviceState, DksConfig,
    KeyboardLayoutKind, KeyboardMacro, KeyboardMacroEvent, KeyboardProtocol, KeyboardRgbState,
    KeyboardSleepConfig, KeyboardState, MagneticKeyConfig, ModTapConfig, MouseSettings,
};
use crate::drivers::{BlockedDevice, HardwareEvent, MouseDriver};
use crate::models::SensorKind;

pub const RONGYUAN_VIDS: &[u16] = &[0x3151, 0x38EE, 0x39AB];

const VENDOR_USAGE_PAGE: u16 = 0xFFFF;
const VENDOR_USAGE: u16 = 0x02;
const PAYLOAD_LEN: usize = 64;

// Checksum modes
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChecksumMode {
    Bit7,
    Bit8,
    None,
}

// Common opcodes
const CMD_GET_DEVICE_ID: u8 = 0x8F;
const CMD_GET_RF_VER: u8 = 0x80;
const CMD_YC_GET_USB_VER_8K: u8 = 0xF0;
const CMD_GET_FEATURE_LIST: u8 = 0xE6;
const CMD_RY_GET_BATTERY: u8 = 0x82;

const CMD_RY_SET_POLLING: u8 = 0x03;
const CMD_RY_GET_POLLING: u8 = 0x83;
const CMD_YC_SET_POLLING: u8 = 0x04;
const CMD_YC_GET_POLLING: u8 = 0x84;

const CMD_RY_SET_PROFILE: u8 = 0x04;
const CMD_RY_GET_PROFILE: u8 = 0x84;
const CMD_YC_SET_PROFILE: u8 = 0x05;
const CMD_YC_GET_PROFILE: u8 = 0x85;

const CMD_RY_SET_RESET: u8 = 0x01;
const CMD_YC_SET_RESET: u8 = 0x02;

const CMD_SET_LEDPARAM: u8 = 0x07;
const CMD_GET_LEDPARAM: u8 = 0x87;
const CMD_SET_SLEDPARAM: u8 = 0x08;
const CMD_GET_SLEDPARAM: u8 = 0x88;

const CMD_RY_SET_OPTIONS: u8 = 0x09;
const CMD_RY_GET_OPTIONS: u8 = 0x89;
const CMD_YC_SET_OPTIONS: u8 = 0x06;
const CMD_YC_GET_OPTIONS: u8 = 0x86;

const CMD_RY_SET_KEYMAP: u8 = 0x0A;
const CMD_RY_GET_KEYMAP: u8 = 0x8A;
const CMD_YC_SET_SINGLE_KEY: u8 = 0x13;
const CMD_YC_GET_KEYMAP: u8 = 0x89;

const CMD_RY_SET_FN: u8 = 0x10;
const CMD_YC_SET_FN_SIMPLE: u8 = 0x15;
const CMD_GET_FN: u8 = 0x90;

const CMD_RY_SET_SLEEPTIME: u8 = 0x11;
const CMD_RY_GET_SLEEPTIME: u8 = 0x91;
const CMD_YC_SET_SLEEPTIME: u8 = 0x12;
const CMD_YC_GET_SLEEPTIME: u8 = 0x92;

const CMD_RY_SET_MACRO: u8 = 0x0B;
const CMD_YC_SET_MACRO: u8 = 0x16;
const CMD_GET_MACRO: u8 = 0x8B;

const CMD_SET_MULTI_MAGNETISM: u8 = 0x65;
const CMD_GET_MULTI_MAGNETISM: u8 = 0xE5;
const CMD_YC_SET_MAG_MODE: u8 = 0x1D;
const CMD_YC_GET_MAG_MODE: u8 = 0x9D;
const CMD_CALIBRATE_MIN: u8 = 0x1C;

// Magnetism sub-commands
const MAG_ACTUATION: u8 = 0x00;
const MAG_RELEASE: u8 = 0x01;
const MAG_RT_PRESS: u8 = 0x02;
const MAG_RT_RELEASE: u8 = 0x03;
const MAG_DKS_TRAVEL: u8 = 0x04;
const MAG_MT_TIME: u8 = 0x05;
const MAG_BOTTOM_DZ: u8 = 0x06;
const MAG_MODE_AND_RT: u8 = 0x07;
const MAG_DKS_TRIGGERS_SET: u8 = 0x08;
const MAG_SOCD_PARTNER: u8 = 0x09;
const MAG_DKS_TRIGGERS_GET: u8 = 0x0A;
const MAG_TOP_DZ: u8 = 0xFB;

// Dongle control opcodes (raw, no checksum)
const DONGLE_SELECT: u8 = 0xF6;
const DONGLE_STATUS: u8 = 0xF7;
const DONGLE_READ_NOTICE: u8 = 0xFC;
const DONGLE_TARGET_KB: u8 = 0x0A;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeyboardModelSpec {
    display_name: &'static str,
    layout: KeyboardLayoutKind,
    proto: KeyboardProtocol,
    max_wired_hz: u32,
    max_dongle_hz: u32,
    max_travel_um10: u16,
    has_side_led: bool,
}

fn is_dongle_vid_pid(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x3151, 0x4011 | 0x5026 | 0x502B | 0x503B) | (0x38EE, 0x0000)
    )
}

fn is_8k_dongle_vid_pid(vid: u16, pid: u16) -> bool {
    matches!((vid, pid), (0x3151, 0x502B | 0x503B) | (0x38EE, 0x0000))
}

fn lookup_model_by_device_id(device_id: u32) -> Option<KeyboardModelSpec> {
    use KeyboardLayoutKind::{Layout60, Layout75};
    use KeyboardProtocol::{Ry5088, Yc3121};

    let spec = match device_id {
        // ── Akko MOD 007 HE (YC3121 generation) ───────────────────────────────
        1367 | 1584 => KeyboardModelSpec {
            display_name: "Akko MOD 007B HE",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 1000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },
        1696 | 3160 | 3161 => KeyboardModelSpec {
            display_name: "Akko MOD 007B HE 8K",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },
        1498 | 1500 => KeyboardModelSpec {
            display_name: "Akko MOD 007B ISO HE",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 1000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },
        1697 | 1778 => KeyboardModelSpec {
            display_name: "Akko MOD 007B ISO HE 8K",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },
        1637 | 847 => KeyboardModelSpec {
            display_name: "Akko MOD 007B V3 HE",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },
        1570 => KeyboardModelSpec {
            display_name: "Akko MOD 007S HE",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },
        1579 => KeyboardModelSpec {
            display_name: "Akko MOD 007 ISO HE",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },
        1304 | 1583 => KeyboardModelSpec {
            display_name: "Akko MOD 007 PC HE",
            layout: Layout75,
            proto: Yc3121,
            max_wired_hz: 1000,
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        },

        // ── Akko MOD 007 HE (RY5088 generation) ───────────────────────────────
        2683 | 2704 | 3321 | 3322 => KeyboardModelSpec {
            display_name: "Akko MOD 007S V3 HE",
            layout: Layout75,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        2871 | 2872 => KeyboardModelSpec {
            display_name: "Akko MOD 007B V3 HE",
            layout: Layout75,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 8000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        2453 | 2839 | 3113 | 3401 | 3402 => KeyboardModelSpec {
            display_name: "Akko MOD 007 V5 HE",
            layout: Layout75,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 8000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        3842 => KeyboardModelSpec {
            display_name: "Akko MOD 007 V5 HE TMR",
            layout: Layout75,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 8000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        4341 => KeyboardModelSpec {
            display_name: "Akko MOD 007 PC HE",
            layout: Layout75,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 330,
            has_side_led: false,
        },

        // ── MonsGeek FUN60 PRO / MAX / Ultra / TMR (ALL RY5088) ───────────────
        2304 | 2464 | 2505 | 4180 | 4294 | 4372 => KeyboardModelSpec {
            display_name: "MonsGeek FUN60 PRO",
            layout: Layout60,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        2305 => KeyboardModelSpec {
            display_name: "MonsGeek FUN60 PRO Tri-Mode",
            layout: Layout60,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 8000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        2463 | 2600 | 2785 | 3722 => KeyboardModelSpec {
            display_name: "MonsGeek FUN60 PRO",
            layout: Layout60,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 1000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        2298 | 2299 => KeyboardModelSpec {
            display_name: "MonsGeek FUN60",
            layout: Layout60,
            proto: Ry5088,
            max_wired_hz: 1000,
            max_dongle_hz: 1000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        2306 | 3299 | 3906 => KeyboardModelSpec {
            display_name: "MonsGeek FUN60 MAX",
            layout: Layout60,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 8000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        2307 | 2352 | 2381 | 2387 | 2506 | 2543 => KeyboardModelSpec {
            display_name: "MonsGeek FUN60 Ultra",
            layout: Layout60,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 8000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        3853 => KeyboardModelSpec {
            display_name: "MonsGeek FUN60 Ultra TMR",
            layout: Layout60,
            proto: Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: 8000,
            max_travel_um10: 340,
            has_side_led: false,
        },
        _ => return None,
    };
    Some(spec)
}

/// Fallback spec when an Akko/MonsGeek Hall Effect keyboard reports an unlisted
/// firmware revision ID on a known shared PID (e.g. `0x3151:0x5009`).
fn fallback_spec_for_vid_pid(
    vid: u16,
    pid: u16,
    product_name: &str,
    has_e6_feature_list: bool,
) -> KeyboardModelSpec {
    let lower = product_name.to_ascii_lowercase();
    let is_fun60 = lower.contains("fun60")
        || matches!((vid, pid), (0x3151, 0x502C..=0x502E) | (0x39AB, 0x9016));
    let is_ry5088 = has_e6_feature_list
        || is_fun60
        || matches!(vid, 0x38EE | 0x39AB)
        || (vid == 0x3151 && pid >= 0x5000);
    if is_fun60 {
        KeyboardModelSpec {
            display_name: "MonsGeek FUN60 PRO",
            layout: KeyboardLayoutKind::Layout60,
            proto: KeyboardProtocol::Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: if is_8k_dongle_vid_pid(vid, pid) {
                8000
            } else {
                1000
            },
            max_travel_um10: 340,
            has_side_led: false,
        }
    } else if is_ry5088 {
        KeyboardModelSpec {
            display_name: "Akko MOD 007 HE",
            layout: KeyboardLayoutKind::Layout75,
            proto: KeyboardProtocol::Ry5088,
            max_wired_hz: 8000,
            max_dongle_hz: if is_8k_dongle_vid_pid(vid, pid) {
                8000
            } else {
                1000
            },
            max_travel_um10: 340,
            has_side_led: false,
        }
    } else {
        KeyboardModelSpec {
            display_name: "Akko MOD 007 HE",
            layout: KeyboardLayoutKind::Layout75,
            proto: KeyboardProtocol::Yc3121,
            max_wired_hz: if pid == 0x4015 { 1000 } else { 8000 },
            max_dongle_hz: 1000,
            max_travel_um10: 400,
            has_side_led: false,
        }
    }
}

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
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => match hz {
            8000 => 0,
            4000 => 1,
            2000 => 2,
            1000 => 3,
            500 => 4,
            125 => 5,
            _ => 3,
        },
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
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => match code {
            0 => 8000,
            1 => 4000,
            2 => 2000,
            3 => 1000,
            4 => 500,
            5 => 125,
            _ => 1000,
        },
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

/// Convert `0.01 mm` UI travel units to YC3121 1-byte raw (`round(mm*10) - 1`).
pub(crate) fn um10_to_yc3121_raw(um10: u16) -> u8 {
    let tenths = ((um10 + 5) / 10).clamp(1, 40);
    (tenths - 1) as u8
}

/// Convert YC3121 1-byte raw back to `0.01 mm` UI units (`(raw + 1) * 10`).
pub(crate) fn yc3121_raw_to_um10(raw: u8) -> u16 {
    ((raw as u16) + 1).clamp(1, 40) * 10
}

/// YC3121 bottom deadzone is INVERTED: `raw = 40 - round(mm*10) - 1`.
pub(crate) fn um10_to_yc3121_dz_raw(um10: u16) -> u8 {
    let tenths = ((um10 + 5) / 10).min(39);
    (40u16.saturating_sub(tenths).saturating_sub(1)) as u8
}

/// Decode inverted YC3121 bottom deadzone back to `0.01 mm` UI units.
pub(crate) fn yc3121_dz_raw_to_um10(raw: u8) -> u16 {
    let tenths = 40u16.saturating_sub((raw as u16) + 1).min(39);
    tenths * 10
}

/// Detect when a keyboard echoes back our own `0xE5` request packet verbatim
/// (occurs on YC3121 firmware < v2.00 or while a hardware preset mode is active).
pub(crate) fn is_magnetism_echo(req: &[u8], resp: &[u8; PAYLOAD_LEN]) -> bool {
    let expected = encode_packet(req, ChecksumMode::Bit7);
    resp[..8] == expected[..8] && resp[8..].iter().all(|&b| b == 0)
}

/// Apply Akko's YC3121 hardware magnetic preset table (`0x9D`/`0x1D`) to all keys
/// (`0 = Comfort 2.0mm`, `1 = Sensitive 0.5mm`, `2 = Gaming 0.5mm + RT`, `3 = Custom`).
pub(crate) fn apply_yc3121_preset_to_keys(kb: &mut KeyboardState, preset: u8) {
    match preset {
        0 => {
            for k in &mut kb.keys {
                k.actuation_um10 = 200;
                k.rapid_trigger = false;
                k.rt_press_um10 = 50;
                k.rt_release_um10 = 50;
                k.bottom_deadzone_um10 = 30;
            }
        }
        1 => {
            for k in &mut kb.keys {
                k.actuation_um10 = 50;
                k.rapid_trigger = false;
                k.rt_press_um10 = 50;
                k.rt_release_um10 = 50;
                k.bottom_deadzone_um10 = 30;
            }
        }
        2 => {
            for k in &mut kb.keys {
                k.actuation_um10 = 50;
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
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => CMD_YC_SET_SLEEPTIME,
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
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => CMD_YC_GET_SLEEPTIME,
    };
    if resp[0] != expected {
        return None;
    }
    let off = match proto {
        KeyboardProtocol::Ry5088 => 8,
        KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => 1,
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
#[allow(dead_code)]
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

fn format_fw_u16(ver: u16) -> String {
    if ver == 0 {
        return "Unknown".into();
    }
    let major = ver >> 8;
    let minor = ver & 0xFF;
    format!("v{major}.{minor:02}")
}

#[derive(Clone, Copy, Debug)]
struct DongleStatus {
    can_read: bool,
    kb_battery: u8,
    kb_online: bool,
    can_send: bool,
}

struct RongYuanTransport {
    dev: HidDevice,
    is_dongle: bool,
    dongle_selected: bool,
}

impl RongYuanTransport {
    fn send_feature_raw(&self, payload: &[u8; PAYLOAD_LEN]) -> Result<(), String> {
        let mut buf = [0u8; PAYLOAD_LEN + 1];
        buf[0] = 0x00; // Report ID 0
        buf[1..].copy_from_slice(payload);
        self.dev
            .send_feature_report(&buf)
            .map_err(|e| format!("HID send_feature_report failed: {e}"))
    }

    fn get_feature_raw(&self) -> Result<[u8; PAYLOAD_LEN], String> {
        let mut buf = [0u8; PAYLOAD_LEN + 1];
        buf[0] = 0x00;
        let n = self
            .dev
            .get_feature_report(&mut buf)
            .map_err(|e| format!("HID get_feature_report failed: {e}"))?;
        if n == 0 {
            return Err("Empty HID feature report".into());
        }
        let mut out = [0u8; PAYLOAD_LEN];
        if n > PAYLOAD_LEN {
            out.copy_from_slice(&buf[1..=PAYLOAD_LEN]);
        } else {
            // Some macOS/Windows drivers omit leading report ID 0x00 when len == 64.
            let copy_len = n.min(PAYLOAD_LEN);
            out[..copy_len].copy_from_slice(&buf[..copy_len]);
        }
        Ok(out)
    }

    fn poll_dongle_status(&self) -> Result<DongleStatus, String> {
        let req = encode_packet(&[DONGLE_STATUS], ChecksumMode::None);
        self.send_feature_raw(&req)?;
        thread::sleep(Duration::from_millis(10));
        let r = self.get_feature_raw()?;
        Ok(DongleStatus {
            can_read: r[0] == 1,
            kb_battery: r[1].min(100),
            kb_online: r[3] == 0,
            can_send: r[5] == 1,
        })
    }

    fn wait_dongle_can_send(&mut self) -> Result<(), String> {
        for _ in 0..14 {
            let st = self.poll_dongle_status()?;
            if !st.kb_online {
                return Err("Keyboard is sleeping or out of 2.4G range".into());
            }
            if st.can_send {
                if !self.dongle_selected {
                    let sel = encode_packet(&[DONGLE_SELECT, DONGLE_TARGET_KB], ChecksumMode::None);
                    self.send_feature_raw(&sel)?;
                    thread::sleep(Duration::from_millis(10));
                    self.dongle_selected = true;
                }
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("2.4G dongle busy (canSend timeout)".into())
    }

    fn wait_dongle_read(&self) -> Result<[u8; PAYLOAD_LEN], String> {
        for _ in 0..14 {
            let st = self.poll_dongle_status()?;
            if st.can_read {
                let notice = encode_packet(&[DONGLE_READ_NOTICE], ChecksumMode::None);
                self.send_feature_raw(&notice)?;
                thread::sleep(Duration::from_millis(10));
                return self.get_feature_raw();
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("2.4G dongle read timeout".into())
    }

    fn send_cmd(&mut self, payload: &[u8], mode: ChecksumMode) -> Result<(), String> {
        let pkt = encode_packet(payload, mode);
        if self.is_dongle {
            self.wait_dongle_can_send()?;
            thread::sleep(Duration::from_millis(10));
            self.send_feature_raw(&pkt)?;
            thread::sleep(Duration::from_millis(15));
        } else {
            self.send_feature_raw(&pkt)?;
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    fn query_cmd(
        &mut self,
        payload: &[u8],
        mode: ChecksumMode,
    ) -> Result<[u8; PAYLOAD_LEN], String> {
        let pkt = encode_packet(payload, mode);
        if self.is_dongle {
            self.wait_dongle_can_send()?;
            thread::sleep(Duration::from_millis(10));
            self.send_feature_raw(&pkt)?;
            self.wait_dongle_read()
        } else {
            thread::sleep(Duration::from_millis(10));
            self.send_feature_raw(&pkt)?;
            thread::sleep(Duration::from_millis(15));
            self.get_feature_raw()
        }
    }
}

pub struct RongYuanDiscovery {
    pub drivers: Vec<RongYuanKeyboardDriver>,
    pub blocked: Vec<BlockedDevice>,
}

pub struct RongYuanKeyboardDriver {
    transport: RongYuanTransport,
    state: DeviceState,
    usb_fw_u16: u16,
    rf_fw_u16: u16,
    /// True when a wired USB-C cable for this same keyboard is also plugged in simultaneously.
    has_wired_sibling: bool,
    /// True only on physical models that actually have an edge/side LED strip.
    has_side_led: bool,
}

impl RongYuanKeyboardDriver {
    fn kb(&self) -> &KeyboardState {
        self.state
            .keyboard
            .as_ref()
            .expect("RongYuanKeyboardDriver always has keyboard state")
    }

    fn kb_mut(&mut self) -> &mut KeyboardState {
        self.state
            .keyboard
            .as_mut()
            .expect("RongYuanKeyboardDriver always has keyboard state")
    }

    fn probe_versions_and_precision(&mut self) -> Result<(), String> {
        let proto = self.kb().proto;
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_DEVICE_ID], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_DEVICE_ID
                {
                    let usb_v = u16::from_le_bytes([r[7], r[8]]);
                    if usb_v != 0 {
                        self.usb_fw_u16 = usb_v;
                    }
                }
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_RF_VER], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_RF_VER
                {
                    self.rf_fw_u16 = u16::from_le_bytes([r[1], r[2]]);
                }
                let mut scale = {
                    let ver = if self.rf_fw_u16 != 0 {
                        self.rf_fw_u16
                    } else {
                        self.usb_fw_u16
                    };
                    if ver >= 0x0500 {
                        200
                    } else if ver >= 0x0300 {
                        100
                    } else if ver > 0 {
                        10
                    } else {
                        100
                    }
                };
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_FEATURE_LIST], ChecksumMode::Bit7)
                    && r[1] == 0xAA
                {
                    scale = match r[2] {
                        0 => 100,
                        1 => 200,
                        2 => 1000,
                        _ => scale,
                    };
                }
                let ver_eff = if self.rf_fw_u16 != 0 {
                    self.rf_fw_u16
                } else {
                    self.usb_fw_u16
                };
                let kb = self.kb_mut();
                kb.travel_scale = scale;
                kb.travel_step_um10 = if scale >= 100 { 1 } else { 10 };
                kb.supports_top_deadzone = ver_eff >= 0x0400 || scale >= 100;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                if !self.transport.is_dongle && self.kb().supported_polling_rates.contains(&8000) {
                    if let Ok(r) = self
                        .transport
                        .query_cmd(&[CMD_YC_GET_USB_VER_8K], ChecksumMode::Bit7)
                        && r[0] == CMD_YC_GET_USB_VER_8K
                    {
                        let v = u16::from_le_bytes([r[1], r[2]]);
                        if v != 0 {
                            self.usb_fw_u16 = v;
                        }
                    }
                    if let Ok(r) = self
                        .transport
                        .query_cmd(&[CMD_GET_RF_VER], ChecksumMode::Bit7)
                        && r[0] == CMD_GET_RF_VER
                    {
                        let v = u16::from_le_bytes([r[1], r[2]]);
                        if v != 0 {
                            self.rf_fw_u16 = v;
                        }
                    }
                } else if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_RF_VER], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_RF_VER
                {
                    let v = u16::from_le_bytes([r[1], r[2]]);
                    if v != 0 {
                        self.usb_fw_u16 = v;
                    }
                }
                let kb = self.kb_mut();
                kb.travel_scale = 10;
                kb.travel_step_um10 = 10;
                kb.supports_top_deadzone = false;
            }
        }
        if self.usb_fw_u16 != 0 {
            self.state.firmware = format_fw_u16(self.usb_fw_u16);
        }
        if self.rf_fw_u16 != 0 {
            self.state.dongle_firmware = Some(format_fw_u16(self.rf_fw_u16));
        }
        Ok(())
    }

    fn read_battery_and_online(&mut self) -> Result<(), String> {
        if self.transport.is_dongle {
            let st = self.transport.poll_dongle_status()?;
            self.state.online = st.kb_online;
            if st.kb_online {
                self.state.battery = Some(st.kb_battery);
            }
        } else {
            self.state.online = true;
        }

        if self.state.online
            && self.kb().proto == KeyboardProtocol::Ry5088
            && let Ok(r) = self
                .transport
                .query_cmd(&[CMD_RY_GET_BATTERY], ChecksumMode::Bit7)
            && r[0] == CMD_RY_GET_BATTERY
            && r[1] <= 100
        {
            if r[1] > 0 || self.state.battery.is_none() {
                self.state.battery = Some(r[1]);
            }
            self.state.charging = r[2] == 1;
        }
        Ok(())
    }

    fn read_magnetism_pages(&mut self, sub_cmd: u8, pages: u8) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity((pages as usize) * PAYLOAD_LEN);
        for page in 0..pages {
            let req = [CMD_GET_MULTI_MAGNETISM, sub_cmd, 0x01, page];
            let r = self.transport.query_cmd(&req, ChecksumMode::Bit7)?;
            if is_magnetism_echo(&req, &r) {
                return Err("0xE5 echoed request packet".into());
            }
            out.extend_from_slice(&r);
        }
        Ok(out)
    }

    fn ensure_yc3121_custom_mode(&mut self) -> Result<(), String> {
        if self.kb().proto == KeyboardProtocol::Yc3121 && self.kb().mag_preset_mode != Some(3) {
            self.transport
                .send_cmd(&[CMD_YC_SET_MAG_MODE, 3], ChecksumMode::Bit7)?;
            thread::sleep(Duration::from_millis(20));
            self.kb_mut().mag_preset_mode = Some(3);
        }
        Ok(())
    }

    fn write_magnetism_bulk(
        &mut self,
        sub_cmd: u8,
        data: &[u8],
        commit: bool,
    ) -> Result<(), String> {
        let chunks: Vec<&[u8]> = data.chunks(56).collect();
        let total = chunks.len();
        for (idx, chunk) in chunks.into_iter().enumerate() {
            let is_last = commit && (idx + 1 == total);
            let mut payload = [0u8; PAYLOAD_LEN];
            payload[0] = CMD_SET_MULTI_MAGNETISM;
            payload[1] = sub_cmd;
            payload[2] = 0x01; // bulk
            payload[3] = idx as u8;
            payload[4] = if is_last { 1 } else { 0 };
            payload[8..8 + chunk.len()].copy_from_slice(chunk);
            self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        }
        Ok(())
    }

    fn write_magnetism_single(
        &mut self,
        sub_cmd: u8,
        matrix_index: u8,
        val_bytes: &[u8],
        commit: bool,
    ) -> Result<(), String> {
        let mut payload = [0u8; PAYLOAD_LEN];
        payload[0] = CMD_SET_MULTI_MAGNETISM;
        payload[1] = sub_cmd;
        payload[2] = 0x00; // single key
        payload[3] = matrix_index;
        payload[4] = if commit { 1 } else { 0 };
        let n = val_bytes.len().min(56);
        payload[8..8 + n].copy_from_slice(&val_bytes[..n]);
        self.transport.send_cmd(&payload, ChecksumMode::Bit7)
    }

    fn write_sub_key_binding(
        &mut self,
        son_profile: u8,
        matrix_index: u8,
        entry: [u8; 4],
        commit: bool,
    ) -> Result<(), String> {
        let idx = (matrix_index as usize).min(127);
        let son = son_profile.min(3);
        let proto = self.kb().proto;
        let profile = self.kb().profile_index;
        let mut payload = [0u8; PAYLOAD_LEN];
        match proto {
            KeyboardProtocol::Ry5088 => {
                payload[0] = CMD_RY_SET_KEYMAP;
                payload[1] = profile;
                payload[2] = idx as u8;
                payload[5] = if commit { 1 } else { 0 };
                payload[6] = son;
                payload[8..12].copy_from_slice(&entry);
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                payload[0] = CMD_YC_SET_SINGLE_KEY;
                payload[1] = profile.saturating_mul(4) + son;
                payload[2] = idx as u8;
                payload[8..12].copy_from_slice(&entry);
            }
        }
        self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        let kb = self.kb_mut();
        kb.sub_keymaps[son as usize][idx] = entry;
        if son == 0 {
            kb.keymap[idx] = entry;
        }
        Ok(())
    }

    fn refresh_fn_keymap(&mut self) -> Result<(), String> {
        let proto = self.kb().proto;
        let sys: u8 = if self.kb().mac_mode { 1 } else { 0 };
        let mut fn_raw = Vec::with_capacity(512);
        let mut ok = true;
        for page in 0u8..8 {
            let res = match proto {
                KeyboardProtocol::Ry5088 => self
                    .transport
                    .query_cmd(&[CMD_GET_FN, sys, 0, 0xFF, page], ChecksumMode::Bit7),
                KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => self
                    .transport
                    .query_cmd(&[CMD_GET_FN, 0, page], ChecksumMode::Bit7),
            };
            match res {
                Ok(r) => fn_raw.extend_from_slice(&r),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && fn_raw.len() >= 512 && fn_raw.iter().any(|&b| b != 0) {
            let kb = self.kb_mut();
            kb.fn_keymap[..128].copy_from_slice(&fn_raw.as_chunks::<4>().0[..128]);
        }
        Ok(())
    }

    fn refresh_referenced_macros(&mut self) -> Result<(), String> {
        let mut slots: Vec<u8> = self
            .kb()
            .keymap
            .iter()
            .chain(self.kb().fn_keymap.iter())
            .filter(|e| e[0] == 9)
            .map(|e| e[2].min(15))
            .collect();
        slots.sort_unstable();
        slots.dedup();
        if slots.is_empty() {
            return Ok(());
        }
        let mut loaded = Vec::with_capacity(slots.len());
        for slot in slots {
            let mut raw = Vec::with_capacity(256);
            let mut ok = true;
            for page in 0u8..4 {
                match self
                    .transport
                    .query_cmd(&[CMD_GET_MACRO, slot, page], ChecksumMode::Bit7)
                {
                    Ok(r) => {
                        let all_zero = r.iter().all(|&b| b == 0);
                        raw.extend_from_slice(&r);
                        if all_zero {
                            break;
                        }
                    }
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                loaded.push(decode_macro_buffer(slot, &raw));
            }
        }
        if !loaded.is_empty() {
            self.kb_mut().macros = loaded;
        }
        Ok(())
    }

    fn refresh_magnetism_and_keymap(&mut self) -> Result<(), String> {
        let proto = self.kb().proto;
        let scale = self.kb().travel_scale;
        let profile = self.kb().profile_index;
        let supports_top_dz = self.kb().supports_top_deadzone;

        // 1. Read Layer-0 keymap (8 pages × 64B = 512B = 128 × 4B)
        let mut keymap_raw = Vec::with_capacity(512);
        let mut km_ok = true;
        for page in 0u8..8 {
            let res = match proto {
                KeyboardProtocol::Ry5088 => self.transport.query_cmd(
                    &[CMD_RY_GET_KEYMAP, profile, 0xFF, page, 0],
                    ChecksumMode::Bit7,
                ),
                KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                    self.transport.query_cmd(
                        &[CMD_YC_GET_KEYMAP, profile.saturating_mul(4), page],
                        ChecksumMode::Bit7,
                    )
                }
            };
            match res {
                Ok(r) => keymap_raw.extend_from_slice(&r),
                Err(_) => {
                    km_ok = false;
                    break;
                }
            }
        }
        if km_ok && keymap_raw.len() >= 512 {
            let has_any = keymap_raw.iter().any(|&b| b != 0);
            if has_any {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let off = i * 4;
                    let entry = [
                        keymap_raw[off],
                        keymap_raw[off + 1],
                        keymap_raw[off + 2],
                        keymap_raw[off + 3],
                    ];
                    kb.keymap[i] = entry;
                    kb.sub_keymaps[0][i] = entry;
                }
            }
        }

        // 2. Read YC3121 hardware magnetic preset mode (0x9D)
        if proto == KeyboardProtocol::Yc3121
            && let Ok(r) = self
                .transport
                .query_cmd(&[CMD_YC_GET_MAG_MODE], ChecksumMode::Bit7)
            && r[0] == CMD_YC_GET_MAG_MODE
            && r[1] <= 3
        {
            self.kb_mut().mag_preset_mode = Some(r[1]);
        }

        // 3. Read Hall Effect parameters via 0xE5 (skip / fall back cleanly if echoed)
        let travel_pages = match proto {
            KeyboardProtocol::Ry5088 => 4,
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => 2,
        };
        let ap_res = self.read_magnetism_pages(MAG_ACTUATION, travel_pages);
        if let Ok(ap_bytes) = ap_res {
            self.kb_mut().per_key_magnetism_supported = true;
            let kb = self.kb_mut();
            for i in 0..128 {
                let um10 = match proto {
                    KeyboardProtocol::Ry5088 if i * 2 + 1 < ap_bytes.len() => {
                        let raw = u16::from_le_bytes([ap_bytes[i * 2], ap_bytes[i * 2 + 1]]);
                        if raw == 0 {
                            kb.keys[i].actuation_um10
                        } else {
                            ry5088_raw_to_um10(raw, scale)
                        }
                    }
                    KeyboardProtocol::Yc3121 if i < ap_bytes.len() => {
                        yc3121_raw_to_um10(ap_bytes[i])
                    }
                    _ => kb.keys[i].actuation_um10,
                };
                kb.keys[i].actuation_um10 = um10.clamp(kb.min_travel_um10, kb.max_travel_um10);
            }
            if let Ok(rt_p) = self.read_magnetism_pages(MAG_RT_PRESS, travel_pages) {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let um10 = match proto {
                        KeyboardProtocol::Ry5088 if i * 2 + 1 < rt_p.len() => {
                            let raw = u16::from_le_bytes([rt_p[i * 2], rt_p[i * 2 + 1]]);
                            if raw == 0 {
                                kb.keys[i].rt_press_um10
                            } else {
                                ry5088_raw_to_um10(raw, scale)
                            }
                        }
                        KeyboardProtocol::Yc3121 if i < rt_p.len() => yc3121_raw_to_um10(rt_p[i]),
                        _ => kb.keys[i].rt_press_um10,
                    };
                    kb.keys[i].rt_press_um10 = um10.clamp(kb.travel_step_um10, 250);
                }
            }
            if let Ok(rt_r) = self.read_magnetism_pages(MAG_RT_RELEASE, travel_pages) {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let um10 = match proto {
                        KeyboardProtocol::Ry5088 if i * 2 + 1 < rt_r.len() => {
                            let raw = u16::from_le_bytes([rt_r[i * 2], rt_r[i * 2 + 1]]);
                            if raw == 0 {
                                kb.keys[i].rt_release_um10
                            } else {
                                ry5088_raw_to_um10(raw, scale)
                            }
                        }
                        KeyboardProtocol::Yc3121 if i < rt_r.len() => yc3121_raw_to_um10(rt_r[i]),
                        _ => kb.keys[i].rt_release_um10,
                    };
                    kb.keys[i].rt_release_um10 = um10.clamp(kb.travel_step_um10, 250);
                }
            }
            if let Ok(dz_bytes) = self.read_magnetism_pages(MAG_BOTTOM_DZ, travel_pages) {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let um10 = match proto {
                        KeyboardProtocol::Ry5088 if i * 2 + 1 < dz_bytes.len() => {
                            let raw = u16::from_le_bytes([dz_bytes[i * 2], dz_bytes[i * 2 + 1]]);
                            ry5088_raw_to_um10(raw, scale)
                        }
                        KeyboardProtocol::Yc3121 if i < dz_bytes.len() => {
                            yc3121_dz_raw_to_um10(dz_bytes[i])
                        }
                        _ => kb.keys[i].bottom_deadzone_um10,
                    };
                    kb.keys[i].bottom_deadzone_um10 = um10.min(100);
                }
            }
            if let Ok(mode_bytes) = self.read_magnetism_pages(MAG_MODE_AND_RT, 2) {
                let mut has_dks = false;
                let mut has_mt = false;
                {
                    let kb = self.kb_mut();
                    for i in 0..128.min(mode_bytes.len()) {
                        kb.keys[i].rapid_trigger = (mode_bytes[i] & 0x80) != 0;
                        kb.keys[i].mode = mode_bytes[i] & 0x7F;
                        if kb.keys[i].mode == 2 {
                            has_dks = true;
                        } else if kb.keys[i].mode == 3 {
                            has_mt = true;
                        }
                    }
                }
                if has_dks {
                    if let Ok(dks_t) = self.read_magnetism_pages(MAG_DKS_TRAVEL, travel_pages) {
                        let kb = self.kb_mut();
                        for i in 0..128 {
                            let um10 = match proto {
                                KeyboardProtocol::Ry5088 if i * 2 + 1 < dks_t.len() => {
                                    let raw = u16::from_le_bytes([dks_t[i * 2], dks_t[i * 2 + 1]]);
                                    if raw == 0 {
                                        kb.keys[i].dks_travel_um10
                                    } else {
                                        ry5088_raw_to_um10(raw, scale)
                                    }
                                }
                                KeyboardProtocol::Yc3121 if i < dks_t.len() => {
                                    ((dks_t[i] as u16) + 2).clamp(2, 40) * 10
                                }
                                _ => kb.keys[i].dks_travel_um10,
                            };
                            kb.keys[i].dks_travel_um10 =
                                um10.clamp(kb.min_travel_um10, kb.max_travel_um10);
                        }
                    }
                    if let Ok(trig) = self.read_magnetism_pages(MAG_DKS_TRIGGERS_GET, 8)
                        && trig.len() >= 512
                    {
                        let kb = self.kb_mut();
                        for i in 0..128 {
                            kb.keys[i].dks_triggers =
                                [trig[i], trig[128 + i], trig[256 + i], trig[384 + i]];
                        }
                    }
                }
                if has_mt && let Ok(mt_b) = self.read_magnetism_pages(MAG_MT_TIME, travel_pages) {
                    let kb = self.kb_mut();
                    for i in 0..128 {
                        let ms = match proto {
                            KeyboardProtocol::Ry5088 if i * 2 + 1 < mt_b.len() => {
                                u16::from_le_bytes([mt_b[i * 2], mt_b[i * 2 + 1]]) * 10
                            }
                            KeyboardProtocol::Yc3121 if i < mt_b.len() => (mt_b[i] as u16) * 10,
                            _ => kb.keys[i].mt_time_ms,
                        };
                        if ms > 0 {
                            kb.keys[i].mt_time_ms = ms.clamp(10, 2000);
                        }
                    }
                }
            }
            if let Ok(socd_bytes) = self.read_magnetism_pages(MAG_SOCD_PARTNER, 2) {
                let kb = self.kb_mut();
                for i in 0..128.min(socd_bytes.len()) {
                    kb.keys[i].socd_partner = if kb.keys[i].mode == 7 {
                        socd_bytes[i]
                    } else {
                        0xFF
                    };
                }
            }
            if supports_top_dz
                && proto == KeyboardProtocol::Ry5088
                && let Ok(top_dz) = self.read_magnetism_pages(MAG_TOP_DZ, 2)
            {
                let kb = self.kb_mut();
                for i in 0..128.min(top_dz.len()) {
                    kb.keys[i].top_deadzone_um10 =
                        ry5088_raw_to_um10(top_dz[i] as u16, scale).min(100);
                }
            }
        } else if proto == KeyboardProtocol::Yc3121 {
            // YC3121 echoed 0xE5 (either hardware preset mode is active or firmware < v2.00).
            let fw_ver = if self.kb().supported_polling_rates.contains(&8000) {
                self.rf_fw_u16
            } else {
                self.usb_fw_u16
            };
            let preset = self.kb().mag_preset_mode.unwrap_or(0);
            let kb = self.kb_mut();
            kb.per_key_magnetism_supported = fw_ver >= 0x0200;
            apply_yc3121_preset_to_keys(kb, preset);
        }
        Ok(())
    }

    fn refresh_full_internal(&mut self) -> Result<(), String> {
        self.read_battery_and_online()?;
        if !self.state.online {
            self.state.last_synced_label = "Sleeping".into();
            return Ok(());
        }

        let _ = self.probe_versions_and_precision();
        let proto = self.kb().proto;

        // Profile
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_RY_GET_PROFILE], ChecksumMode::Bit7)
                {
                    self.kb_mut().profile_index = r[1].min(3);
                }
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_YC_GET_PROFILE], ChecksumMode::Bit7)
                {
                    self.kb_mut().profile_index = (r[1] / 4).min(3);
                }
            }
        }

        // Polling rate
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_RY_GET_POLLING], ChecksumMode::Bit7)
                {
                    self.kb_mut().polling_rate_hz = decode_polling_rate(proto, r[2]);
                }
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                if self.kb().supported_polling_rates.contains(&8000)
                    && let Ok(r) = self
                        .transport
                        .query_cmd(&[CMD_YC_GET_POLLING, 0], ChecksumMode::Bit7)
                    && r[0] == CMD_YC_GET_POLLING
                {
                    self.kb_mut().polling_rate_hz = decode_polling_rate(proto, r[2]);
                }
            }
        }

        // RGB backlight
        if let Ok(r) = self
            .transport
            .query_cmd(&[CMD_GET_LEDPARAM], ChecksumMode::Bit7)
            && r[0] == CMD_GET_LEDPARAM
            && let Some(rgb) = decode_rgb_get_response(&r)
        {
            self.kb_mut().rgb = rgb;
        }

        // Side-strip RGB (0x88) — only query on physical models that actually have side LEDs.
        // RongYuan firmware keeps a dummy 0x88 EEPROM slot even on keyboards without side strips
        // (such as Akko MOD 007 HE and MonsGeek FUN60).
        if self.has_side_led {
            if let Ok(r) = self
                .transport
                .query_cmd(&[CMD_GET_SLEDPARAM], ChecksumMode::Bit7)
                && r[0] == CMD_GET_SLEDPARAM
                && !is_magnetism_echo(&[CMD_GET_SLEDPARAM], &r)
                && let Some(srgb) = decode_rgb_get_response(&r)
            {
                self.kb_mut().side_rgb = Some(srgb);
            }
        } else {
            self.kb_mut().side_rgb = None;
        }

        // Wireless sleep timers (0x91 RY5088 / 0x92 YC3121)
        let sleep_cmd = match proto {
            KeyboardProtocol::Ry5088 => CMD_RY_GET_SLEEPTIME,
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => CMD_YC_GET_SLEEPTIME,
        };
        if let Ok(r) = self.transport.query_cmd(&[sleep_cmd], ChecksumMode::Bit7)
            && let Some(sl) = decode_sleep_time_response(proto, &r)
        {
            self.kb_mut().sleep = sl;
        }

        // Keyboard options
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_RY_GET_OPTIONS], ChecksumMode::Bit7)
                {
                    let kb = self.kb_mut();
                    kb.mac_mode = r[1] == 1;
                    kb.anti_mistouch = r[3] != 0;
                    kb.rt_stabilizer = r[4].min(5) * 25;
                    kb.wasd_arrow_swap = r[5] == 1;
                }
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                let p = self.kb().profile_index.saturating_mul(4);
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_YC_GET_OPTIONS, p], ChecksumMode::Bit7)
                {
                    let kb = self.kb_mut();
                    kb.win_key_lock = (r[2] & 0x01) != 0;
                    kb.mac_mode = (r[2] & 0x02) != 0;
                    kb.wasd_arrow_swap = (r[2] & 0x08) != 0;
                }
            }
        }

        // Hall Effect, Layer-0 Keymap, Fn Layer Keymap & bound Macros
        let _ = self.refresh_magnetism_and_keymap();
        let _ = self.refresh_fn_keymap();
        let _ = self.refresh_referenced_macros();
        self.state.last_synced_label = "Synced".into();
        Ok(())
    }
}

impl MouseDriver for RongYuanKeyboardDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn poll_status(&mut self) -> Result<(), String> {
        let was_online = self.state.online;
        self.read_battery_and_online()?;
        if !self.transport.is_dongle {
            // If the user flips the physical keyboard switch from USB-C to 2.4G/BT while the
            // cable remains plugged in for charging, 0x8F stops answering -> trigger rescan so
            // GearApp seamlessly switches to the active 2.4G dongle.
            let alive = self
                .transport
                .query_cmd(&[CMD_GET_DEVICE_ID], ChecksumMode::Bit7)
                .is_ok_and(|r| {
                    let raw = u32::from_le_bytes([r[1], r[2], r[3], r[4]]);
                    r[0] == CMD_GET_DEVICE_ID && raw != 0 && raw != u32::MAX
                });
            if !alive {
                return Err("Wired keyboard switched to wireless/charging-only mode".into());
            }
        } else if self.has_wired_sibling && was_online && !self.state.online {
            // Both USB-C cable & 2.4G dongle are plugged in and the 2.4G link just went
            // offline -> user likely flipped the physical switch to USB-C Wired. Rescan!
            return Err("2.4G keyboard switched to wired USB-C mode".into());
        }
        if !was_online && self.state.online {
            let _ = self.refresh_full_internal();
        }
        Ok(())
    }

    fn poll_events(&mut self, _timeout_ms: i32) -> Vec<HardwareEvent> {
        Vec::new()
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        self.refresh_full_internal()
    }

    fn set_polling_rate(&mut self, hz: u32) -> Result<(), String> {
        let proto = self.kb().proto;
        let code = encode_polling_rate(proto, hz);
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.transport
                    .send_cmd(&[CMD_RY_SET_POLLING, 0, code], ChecksumMode::Bit7)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                if !self.kb().supported_polling_rates.contains(&8000) {
                    return Ok(());
                }
                self.transport
                    .send_cmd(&[CMD_YC_SET_POLLING, 0, code], ChecksumMode::Bit7)?;
            }
        }
        self.kb_mut().polling_rate_hz = hz;
        Ok(())
    }

    fn set_profile(&mut self, profile: u8) -> Result<(), String> {
        let p = profile.min(3);
        let proto = self.kb().proto;
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.transport
                    .send_cmd(&[CMD_RY_SET_PROFILE, p], ChecksumMode::Bit7)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                self.transport
                    .send_cmd(&[CMD_YC_SET_PROFILE, p * 4], ChecksumMode::Bit7)?;
            }
        }
        self.kb_mut().profile_index = p;
        thread::sleep(Duration::from_millis(80));
        let _ = self.refresh_magnetism_and_keymap();
        Ok(())
    }

    // ── Mouse-only methods (not applicable to keyboards) ──────────────────────
    fn set_active_dpi_stage(&mut self, _stage_index: usize) -> Result<u32, String> {
        Ok(0)
    }
    fn set_stage_dpi(&mut self, _stage_index: usize, _dpi: u32) -> Result<u32, String> {
        Ok(0)
    }
    fn set_stage_color(&mut self, _stage_index: usize, _color: (u8, u8, u8)) -> Result<(), String> {
        Ok(())
    }
    fn set_motion_sync(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_ripple_control(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_angle_snapping(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_debounce_ms(&mut self, _ms: u8) -> Result<(), String> {
        Ok(())
    }
    fn set_lod(&mut self, _level: u8) -> Result<(), String> {
        Ok(())
    }
    fn set_sleep(&mut self, _enabled: bool, _secs: u16) -> Result<(), String> {
        Ok(())
    }
    fn set_sensor_mode(&mut self, _mode: u8) -> Result<(), String> {
        Ok(())
    }
    fn set_long_range(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_dpi_led(
        &mut self,
        _enabled: bool,
        _mode: u8,
        _brightness: u8,
        _speed: u8,
    ) -> Result<(), String> {
        Ok(())
    }
    fn set_button_binding(
        &mut self,
        _slot: ButtonSlot,
        _binding: ButtonBinding,
    ) -> Result<(), String> {
        Ok(())
    }

    // ── Keyboard Hall Effect, RGB, Options & Keymap methods ───────────────────
    fn kb_set_global_actuation(&mut self, actuation_um10: u16) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let clamped = actuation_um10.clamp(kb.min_travel_um10, kb.max_travel_um10);

        let mut buf = Vec::with_capacity(if proto == KeyboardProtocol::Ry5088 {
            256
        } else {
            128
        });
        for _ in 0..128 {
            match proto {
                KeyboardProtocol::Ry5088 => {
                    let raw = um10_to_ry5088_raw(clamped, scale);
                    buf.extend_from_slice(&raw.to_le_bytes());
                }
                KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                    buf.push(um10_to_yc3121_raw(clamped));
                }
            }
        }
        self.write_magnetism_bulk(MAG_ACTUATION, &buf, false)?;
        self.write_magnetism_bulk(MAG_RELEASE, &buf, true)?;
        for k in &mut self.kb_mut().keys {
            k.actuation_um10 = clamped;
        }
        Ok(())
    }

    fn kb_set_global_rapid_trigger(
        &mut self,
        enabled: bool,
        press_um10: u16,
        release_um10: u16,
    ) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let step = kb.travel_step_um10;
        let press_c = press_um10.clamp(step, 250);
        let release_c = release_um10.clamp(step, 250);

        let cap = if proto == KeyboardProtocol::Ry5088 {
            256
        } else {
            128
        };
        let mut p_buf = Vec::with_capacity(cap);
        let mut r_buf = Vec::with_capacity(cap);
        let mut m_buf = Vec::with_capacity(128);
        for k in &kb.keys {
            match proto {
                KeyboardProtocol::Ry5088 => {
                    p_buf.extend_from_slice(&um10_to_ry5088_raw(press_c, scale).to_le_bytes());
                    r_buf.extend_from_slice(&um10_to_ry5088_raw(release_c, scale).to_le_bytes());
                }
                KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                    p_buf.push(um10_to_yc3121_raw(press_c));
                    r_buf.push(um10_to_yc3121_raw(release_c));
                }
            }
            let rt_bit = if enabled { 0x80 } else { 0x00 };
            m_buf.push(rt_bit | (k.mode & 0x7F));
        }
        self.write_magnetism_bulk(MAG_RT_PRESS, &p_buf, false)?;
        self.write_magnetism_bulk(MAG_RT_RELEASE, &r_buf, false)?;
        self.write_magnetism_bulk(MAG_MODE_AND_RT, &m_buf, true)?;
        for k in &mut self.kb_mut().keys {
            k.rapid_trigger = enabled;
            k.rt_press_um10 = press_c;
            k.rt_release_um10 = release_c;
        }
        Ok(())
    }

    fn kb_set_global_deadzone(&mut self, bottom_um10: u16, top_um10: u16) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let supports_top = kb.supports_top_deadzone;
        let bot = bottom_um10.min(100);
        let top = top_um10.min(100);

        let mut b_buf = Vec::with_capacity(if proto == KeyboardProtocol::Ry5088 {
            256
        } else {
            128
        });
        for _ in 0..128 {
            match proto {
                KeyboardProtocol::Ry5088 => {
                    b_buf.extend_from_slice(&um10_to_ry5088_raw(bot, scale).to_le_bytes());
                }
                KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                    b_buf.push(um10_to_yc3121_dz_raw(bot));
                }
            }
        }
        let commit_bottom = !(supports_top && proto == KeyboardProtocol::Ry5088);
        self.write_magnetism_bulk(MAG_BOTTOM_DZ, &b_buf, commit_bottom)?;
        if !commit_bottom {
            let t_raw = um10_to_ry5088_raw(top, scale).min(255) as u8;
            let t_buf = vec![t_raw; 128];
            self.write_magnetism_bulk(MAG_TOP_DZ, &t_buf, true)?;
        }
        for k in &mut self.kb_mut().keys {
            k.bottom_deadzone_um10 = bot;
            if supports_top {
                k.top_deadzone_um10 = top;
            }
        }
        Ok(())
    }

    fn kb_set_key_magnetism(
        &mut self,
        matrix_index: u8,
        config: MagneticKeyConfig,
    ) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let step = kb.travel_step_um10;
        let supports_top = kb.supports_top_deadzone;

        let mut cfg = config;
        cfg.actuation_um10 = cfg
            .actuation_um10
            .clamp(kb.min_travel_um10, kb.max_travel_um10);
        cfg.rt_press_um10 = cfg.rt_press_um10.clamp(step, 250);
        cfg.rt_release_um10 = cfg.rt_release_um10.clamp(step, 250);
        cfg.bottom_deadzone_um10 = cfg.bottom_deadzone_um10.min(100);
        cfg.top_deadzone_um10 = cfg.top_deadzone_um10.min(100);

        match proto {
            KeyboardProtocol::Ry5088 => {
                let ap = um10_to_ry5088_raw(cfg.actuation_um10, scale).to_le_bytes();
                let rtp = um10_to_ry5088_raw(cfg.rt_press_um10, scale).to_le_bytes();
                let rtr = um10_to_ry5088_raw(cfg.rt_release_um10, scale).to_le_bytes();
                let bdz = um10_to_ry5088_raw(cfg.bottom_deadzone_um10, scale).to_le_bytes();
                let mode_byte = (if cfg.rapid_trigger { 0x80 } else { 0x00 }) | (cfg.mode & 0x7F);
                self.write_magnetism_single(MAG_ACTUATION, idx as u8, &ap, false)?;
                self.write_magnetism_single(MAG_RELEASE, idx as u8, &ap, false)?;
                self.write_magnetism_single(MAG_RT_PRESS, idx as u8, &rtp, false)?;
                self.write_magnetism_single(MAG_RT_RELEASE, idx as u8, &rtr, false)?;
                self.write_magnetism_single(MAG_BOTTOM_DZ, idx as u8, &bdz, false)?;
                if supports_top {
                    let tdz = [um10_to_ry5088_raw(cfg.top_deadzone_um10, scale).min(255) as u8];
                    self.write_magnetism_single(MAG_TOP_DZ, idx as u8, &tdz, false)?;
                }
                self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[mode_byte], true)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                let ap = [um10_to_yc3121_raw(cfg.actuation_um10)];
                let rtp = [um10_to_yc3121_raw(cfg.rt_press_um10)];
                let rtr = [um10_to_yc3121_raw(cfg.rt_release_um10)];
                let bdz = [um10_to_yc3121_dz_raw(cfg.bottom_deadzone_um10)];
                let mode_byte = (if cfg.rapid_trigger { 0x80 } else { 0x00 }) | (cfg.mode & 0x7F);
                self.write_magnetism_single(MAG_ACTUATION, idx as u8, &ap, false)?;
                self.write_magnetism_single(MAG_RELEASE, idx as u8, &ap, false)?;
                self.write_magnetism_single(MAG_RT_PRESS, idx as u8, &rtp, false)?;
                self.write_magnetism_single(MAG_RT_RELEASE, idx as u8, &rtr, false)?;
                self.write_magnetism_single(MAG_BOTTOM_DZ, idx as u8, &bdz, false)?;
                self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[mode_byte], true)?;
            }
        }
        self.kb_mut().keys[idx] = cfg;
        Ok(())
    }

    fn kb_set_socd_pair(&mut self, key_a: u8, key_b: u8, enabled: bool) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let a = (key_a as usize).min(127);
        let b = (key_b as usize).min(127);
        let rt_a = self.kb().keys[a].rapid_trigger;
        let rt_b = self.kb().keys[b].rapid_trigger;
        let mode_a = (if rt_a { 0x80 } else { 0x00 }) | if enabled { 7 } else { 0 };
        let mode_b = (if rt_b { 0x80 } else { 0x00 }) | if enabled { 7 } else { 0 };
        let partner_a = if enabled { key_b } else { 0 };
        let partner_b = if enabled { key_a } else { 0 };

        self.write_magnetism_single(MAG_MODE_AND_RT, key_a, &[mode_a], false)?;
        self.write_magnetism_single(MAG_SOCD_PARTNER, key_a, &[partner_a], false)?;
        self.write_magnetism_single(MAG_MODE_AND_RT, key_b, &[mode_b], false)?;
        self.write_magnetism_single(MAG_SOCD_PARTNER, key_b, &[partner_b], true)?;

        let kb = self.kb_mut();
        kb.keys[a].mode = if enabled { 7 } else { 0 };
        kb.keys[a].socd_partner = if enabled { key_b } else { 0xFF };
        kb.keys[b].mode = if enabled { 7 } else { 0 };
        kb.keys[b].socd_partner = if enabled { key_a } else { 0xFF };
        Ok(())
    }

    fn kb_set_rgb(&mut self, rgb: KeyboardRgbState) -> Result<(), String> {
        let pkt = encode_rgb_set_packet(rgb);
        // Packet already has Bit8 checksum embedded in pkt[8]
        self.transport.send_cmd(&pkt, ChecksumMode::None)?;
        self.kb_mut().rgb = rgb;
        Ok(())
    }

    fn kb_set_options(
        &mut self,
        win_lock: bool,
        mac_mode: bool,
        wasd_swap: bool,
        anti_mistouch: bool,
        rt_stabilizer: u8,
    ) -> Result<(), String> {
        let proto = self.kb().proto;
        let stab = (rt_stabilizer / 25).min(5);
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.transport.send_cmd(
                    &[
                        CMD_RY_SET_OPTIONS,
                        0,
                        0, // fnIndex
                        if anti_mistouch { 1 } else { 0 },
                        stab,
                        if wasd_swap { 1 } else { 0 },
                    ],
                    ChecksumMode::Bit7,
                )?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                let p = self.kb().profile_index.saturating_mul(4);
                let mut flags = 0u8;
                if win_lock {
                    flags |= 0x01;
                }
                if mac_mode {
                    flags |= 0x04;
                }
                if wasd_swap {
                    flags |= 0x08;
                }
                self.transport
                    .send_cmd(&[CMD_YC_SET_OPTIONS, p, flags, 0, 0], ChecksumMode::Bit7)?;
            }
        }
        let kb = self.kb_mut();
        kb.win_key_lock = win_lock;
        kb.mac_mode = mac_mode;
        kb.wasd_arrow_swap = wasd_swap;
        kb.anti_mistouch = anti_mistouch;
        kb.rt_stabilizer = stab * 25;
        Ok(())
    }

    fn kb_set_mag_preset(&mut self, preset: u8) -> Result<(), String> {
        if self.kb().proto != KeyboardProtocol::Yc3121 {
            return Ok(());
        }
        let p = preset.min(3);
        self.transport
            .send_cmd(&[CMD_YC_SET_MAG_MODE, p], ChecksumMode::Bit7)?;
        thread::sleep(Duration::from_millis(25));
        let kb = self.kb_mut();
        kb.mag_preset_mode = Some(p);
        apply_yc3121_preset_to_keys(kb, p);
        if p == 3 {
            let _ = self.refresh_magnetism_and_keymap();
        }
        Ok(())
    }

    fn kb_set_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        self.write_sub_key_binding(0, matrix_index, entry, true)
    }

    fn kb_set_fn_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let idx = (matrix_index as usize).min(127);
        let proto = self.kb().proto;
        let sys: u8 = if self.kb().mac_mode { 1 } else { 0 };
        let mut payload = [0u8; PAYLOAD_LEN];
        match proto {
            KeyboardProtocol::Ry5088 => {
                payload[0] = CMD_RY_SET_FN;
                payload[1] = sys;
                payload[2] = 0; // fn layer 0
                payload[3] = idx as u8;
                payload[8..12].copy_from_slice(&entry);
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                payload[0] = CMD_YC_SET_FN_SIMPLE;
                payload[1] = 0; // fn layer 0
                payload[2] = idx as u8;
                payload[8..12].copy_from_slice(&entry);
            }
        }
        self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        self.kb_mut().fn_keymap[idx] = entry;
        Ok(())
    }

    fn kb_set_sleep_time(&mut self, sleep: KeyboardSleepConfig) -> Result<(), String> {
        let proto = self.kb().proto;
        let pkt = encode_sleep_time_packet(proto, sleep);
        // Packet already includes Bit7 checksum
        self.transport.send_cmd(&pkt, ChecksumMode::None)?;
        self.kb_mut().sleep = sleep;
        Ok(())
    }

    fn kb_set_side_rgb(&mut self, rgb: KeyboardRgbState) -> Result<(), String> {
        let pkt = encode_rgb_set_packet_cmd(CMD_SET_SLEDPARAM, rgb);
        self.transport.send_cmd(&pkt, ChecksumMode::None)?;
        self.kb_mut().side_rgb = Some(rgb);
        Ok(())
    }

    fn kb_set_dks(&mut self, matrix_index: u8, config: DksConfig) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let proto = self.kb().proto;
        let scale = self.kb().travel_scale;
        let travel = config
            .dynamic_travel_um10
            .clamp(self.kb().min_travel_um10, self.kb().max_travel_um10);

        for son in 0u8..4 {
            self.write_sub_key_binding(son, idx as u8, config.keys[son as usize], son == 3)?;
        }
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        let mode_byte = rt_bit | 2;
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[mode_byte], false)?;
        match proto {
            KeyboardProtocol::Ry5088 => {
                let raw = um10_to_ry5088_raw(travel, scale).to_le_bytes();
                self.write_magnetism_single(MAG_DKS_TRAVEL, idx as u8, &raw, false)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                let raw = ((travel + 5) / 10).saturating_sub(2).min(38) as u8;
                self.write_magnetism_single(MAG_DKS_TRAVEL, idx as u8, &[raw], false)?;
            }
        }
        self.write_magnetism_single(MAG_DKS_TRIGGERS_SET, idx as u8, &config.triggers, true)?;

        let kb = self.kb_mut();
        kb.keys[idx].mode = 2;
        kb.keys[idx].socd_partner = 0xFF;
        kb.keys[idx].dks_travel_um10 = travel;
        kb.keys[idx].dks_triggers = config.triggers;
        Ok(())
    }

    fn kb_set_mod_tap(&mut self, matrix_index: u8, config: ModTapConfig) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let proto = self.kb().proto;
        let hold_ms = (config.hold_ms / 10).clamp(1, 200) * 10;

        self.write_sub_key_binding(0, idx as u8, config.hold_key, false)?;
        self.write_sub_key_binding(1, idx as u8, config.tap_key, true)?;
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[rt_bit | 3], false)?;
        let units = hold_ms / 10;
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.write_magnetism_single(MAG_MT_TIME, idx as u8, &units.to_le_bytes(), true)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => {
                self.write_magnetism_single(MAG_MT_TIME, idx as u8, &[units as u8], true)?;
            }
        }

        let kb = self.kb_mut();
        kb.keys[idx].mode = 3;
        kb.keys[idx].socd_partner = 0xFF;
        kb.keys[idx].mt_time_ms = hold_ms;
        Ok(())
    }

    fn kb_set_toggle_key(
        &mut self,
        matrix_index: u8,
        hold_mode: bool,
        entry: [u8; 4],
    ) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        self.write_sub_key_binding(0, idx as u8, entry, true)?;
        let mode_code = if hold_mode { 4 } else { 5 };
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[rt_bit | mode_code], true)?;
        let kb = self.kb_mut();
        kb.keys[idx].mode = mode_code;
        kb.keys[idx].socd_partner = 0xFF;
        Ok(())
    }

    fn kb_clear_advanced_key(&mut self, matrix_index: u8) -> Result<(), String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[rt_bit], true)?;
        let kb = self.kb_mut();
        kb.keys[idx].mode = 0;
        kb.keys[idx].socd_partner = 0xFF;
        Ok(())
    }

    fn kb_write_macro(
        &mut self,
        macro_slot: u8,
        mut macro_data: KeyboardMacro,
    ) -> Result<(), String> {
        let slot = macro_slot.min(15);
        macro_data.index = slot;
        let proto = self.kb().proto;
        let cmd = match proto {
            KeyboardProtocol::Ry5088 => CMD_RY_SET_MACRO,
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => CMD_YC_SET_MACRO,
        };
        let buf = encode_macro_buffer(&macro_data);
        let mut pages = 1usize;
        for p in 0..5 {
            let start = p * 56;
            let end = (start + 56).min(buf.len());
            if buf[start..end].iter().any(|&b| b != 0) {
                pages = p + 1;
            }
        }
        for p in 0..pages {
            let start = p * 56;
            let end = (start + 56).min(buf.len());
            let mut payload = [0u8; PAYLOAD_LEN];
            payload[0] = cmd;
            payload[1] = slot;
            payload[2] = p as u8;
            payload[3] = 56;
            payload[4] = if p + 1 == pages { 1 } else { 0 };
            payload[8..8 + (end - start)].copy_from_slice(&buf[start..end]);
            self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        }
        let kb = self.kb_mut();
        if let Some(existing) = kb.macros.iter_mut().find(|m| m.index == slot) {
            *existing = macro_data;
        } else {
            kb.macros.push(macro_data);
            kb.macros.sort_by_key(|m| m.index);
        }
        Ok(())
    }

    fn kb_factory_reset(&mut self) -> Result<(), String> {
        let proto = self.kb().proto;
        let (cmd, wait_ms) = match proto {
            KeyboardProtocol::Ry5088 => (CMD_RY_SET_RESET, 2000),
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge => (CMD_YC_SET_RESET, 3000),
        };
        self.transport.send_cmd(&[cmd], ChecksumMode::Bit7)?;
        thread::sleep(Duration::from_millis(wait_ms));
        let _ = self.refresh_full_internal();
        Ok(())
    }

    fn kb_calibrate_start(&mut self) -> Result<(), String> {
        // Resting zero-point magnetic calibration (0x1C): start -> settle 2000ms -> stop.
        self.transport
            .send_cmd(&[CMD_CALIBRATE_MIN, 1], ChecksumMode::Bit7)?;
        thread::sleep(Duration::from_millis(2000));
        self.transport
            .send_cmd(&[CMD_CALIBRATE_MIN, 0], ChecksumMode::Bit7)?;
        Ok(())
    }
}

/// Discover all connected Akko MOD 007 HE and MonsGeek FUN60 PRO (RongYuan HID) keyboards.
pub fn discover_rongyuan_devices(api: &HidApi) -> RongYuanDiscovery {
    let mut drivers: Vec<RongYuanKeyboardDriver> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();

    // Collect candidate vendor HID interfaces (`usage_page == 0xFFFF`, `usage == 0x02`),
    // sorting wired interfaces BEFORE 2.4G dongles so we can cleanly deduplicate a
    // paired dongle when the same keyboard is plugged in over USB-C.
    let mut candidates: Vec<_> = api
        .device_list()
        .filter(|info| {
            RONGYUAN_VIDS.contains(&info.vendor_id())
                && info.usage_page() == VENDOR_USAGE_PAGE
                && info.usage() == VENDOR_USAGE
        })
        .collect();
    candidates.sort_by_key(|info| is_dongle_vid_pid(info.vendor_id(), info.product_id()));

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut open_wired_device_ids: HashSet<u32> = HashSet::new();
    let mut charging_wired_vids: HashSet<u16> = HashSet::new();
    let mut has_wired_kb = false;

    for info in candidates {
        let path_str = info.path().to_string_lossy().into_owned();
        if !seen_paths.insert(path_str.clone()) {
            continue;
        }
        let vid = info.vendor_id();
        let pid = info.product_id();
        let is_dongle = is_dongle_vid_pid(vid, pid);
        let product_name = info
            .product_string()
            .filter(|s| !s.is_empty())
            .unwrap_or(if is_dongle {
                "Akko / MonsGeek 2.4G Keyboard"
            } else {
                "Akko / MonsGeek Keyboard"
            })
            .to_string();

        let dev = match info.open_device(api) {
            Ok(d) => d,
            Err(e) => {
                let err_str = e.to_string();
                let is_perm = err_str.to_ascii_lowercase().contains("permission")
                    || err_str.to_ascii_lowercase().contains("not permitted")
                    || err_str.to_ascii_lowercase().contains("access");
                blocked.push(BlockedDevice {
                    product_name,
                    vendor_id: vid,
                    product_id: pid,
                    protocol: "Akko / MonsGeek HID",
                    reason: err_str,
                    is_permission_error: is_perm,
                });
                continue;
            }
        };

        let mut transport = RongYuanTransport {
            dev,
            is_dongle,
            dongle_selected: false,
        };

        // If this is a 2.4G dongle, check online/battery status first.
        let mut dongle_battery: Option<u8> = None;
        let mut online = true;
        if is_dongle {
            if let Ok(st) = transport.poll_dongle_status() {
                online = st.kb_online;
                if st.kb_online {
                    dongle_battery = Some(st.kb_battery);
                } else if has_wired_kb {
                    // Keyboard is currently connected via USB-C cable while its 2.4G dongle
                    // stays plugged in sleeping -> mark merged & skip duplicate sleeping dongle card!
                    for drv in &mut drivers {
                        if drv.state.vendor_id == vid {
                            drv.kb_mut().dual_link_merged = true;
                        }
                    }
                    continue;
                }
            } else if has_wired_kb {
                continue;
            }
        }

        // Probe firmware device_id (0x8F) with 1 retry (matches Akko's ___whoAmI).
        let mut firmware_device_id = 0u32;
        let mut usb_fw_u16 = 0u16;
        let mut responded_8f = false;
        if online {
            for attempt in 0..2 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(35));
                }
                if let Ok(r) = transport.query_cmd(&[CMD_GET_DEVICE_ID], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_DEVICE_ID
                {
                    let raw_id = u32::from_le_bytes([r[1], r[2], r[3], r[4]]);
                    if raw_id != u32::MAX && raw_id != 0 {
                        firmware_device_id = raw_id;
                        responded_8f = true;
                        // Only RY5088 puts USB FW version at bytes 7..9; YC3121 puts Bit7 checksum at byte 7.
                        let is_yc = lookup_model_by_device_id(raw_id)
                            .is_some_and(|s| s.proto == KeyboardProtocol::Yc3121);
                        if !is_yc {
                            usb_fw_u16 = u16::from_le_bytes([r[7], r[8]]);
                        }
                        break;
                    }
                }
            }
        }

        // When a tri-mode keyboard is plugged into USB-C for charging while its physical mode
        // switch is set to 2.4G/Bluetooth, the USB-C interface still enumerates on macOS/Windows
        // but does NOT answer 0x8F (returns empty/zero). Record its VID so the paired 2.4G dongle
        // knows USB-C charging is attached, and skip creating a ghost "ID 0" wired card!
        if !is_dongle && !responded_8f {
            charging_wired_vids.insert(vid);
            continue;
        }

        // Deduplicate: if a wired keyboard with this exact firmware_device_id is already open,
        // mark the wired device as dual-link merged and skip the duplicate 2.4G dongle handle.
        if is_dongle
            && firmware_device_id != 0
            && open_wired_device_ids.contains(&firmware_device_id)
        {
            for drv in &mut drivers {
                if drv.kb().firmware_device_id == firmware_device_id {
                    drv.kb_mut().dual_link_merged = true;
                }
            }
            continue;
        }

        let has_e6 = online
            && transport
                .query_cmd(&[CMD_GET_FEATURE_LIST], ChecksumMode::Bit7)
                .is_ok_and(|r| r[1] == 0xAA);

        let spec = lookup_model_by_device_id(firmware_device_id)
            .unwrap_or_else(|| fallback_spec_for_vid_pid(vid, pid, &product_name, has_e6));

        let max_hz = if is_dongle {
            spec.max_dongle_hz
        } else {
            spec.max_wired_hz
        };
        let connection = match (is_dongle, max_hz) {
            (false, 8000) => ConnectionKind::Wired8K,
            (false, 4000) => ConnectionKind::Wired4K,
            (false, 2000) => ConnectionKind::Wired2K,
            (false, _) => ConnectionKind::Wired1K,
            (true, 8000) => ConnectionKind::Wireless8K,
            (true, 4000) => ConnectionKind::Wireless4K,
            (true, 2000) => ConnectionKind::Wireless2K,
            (true, _) => ConnectionKind::Wireless1K,
        };

        let mut kb =
            KeyboardState::default_for(spec.layout, spec.proto, firmware_device_id, is_dongle);
        kb.max_travel_um10 = spec.max_travel_um10;
        kb.supported_polling_rates = match (spec.proto, max_hz) {
            (KeyboardProtocol::Ry5088, 8000) => vec![125, 250, 500, 1000, 2000, 4000, 8000],
            (KeyboardProtocol::Ry5088, _) => vec![125, 250, 500, 1000],
            (KeyboardProtocol::Yc3121, 8000) => vec![125, 500, 1000, 2000, 4000, 8000],
            (KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge, _) => vec![1000],
        };
        kb.polling_rate_hz = max_hz;

        let serial = info
            .serial_number()
            .filter(|s| !s.is_empty())
            .unwrap_or("—")
            .to_string();
        let serial_key = if serial != "—" {
            serial.clone()
        } else if firmware_device_id != 0 {
            format!("id{firmware_device_id}")
        } else {
            path_str
        };
        let id = format!("rongyuan:{vid:04x}:{pid:04x}:{serial_key}");

        let has_wired_sibling = is_dongle && charging_wired_vids.contains(&vid);
        if has_wired_sibling {
            kb.dual_link_merged = true;
        }
        let charging_via_usb = has_wired_sibling && dongle_battery.is_some_and(|b| b < 100);

        let state = DeviceState {
            id,
            name: spec.display_name.to_string(),
            product_name,
            vendor_id: vid,
            product_id: pid,
            protocol: match spec.proto {
                KeyboardProtocol::Ry5088 => "RongYuan RY5088 HID",
                KeyboardProtocol::Yc3121 => "RongYuan YC3121 HID",
                KeyboardProtocol::RoyalKludge => "Royal Kludge HID",
            },
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection,
            online,
            battery: dongle_battery,
            charging: charging_via_usb,
            voltage_mv: None,
            firmware: format_fw_u16(usb_fw_u16),
            dongle_firmware: None,
            serial,
            has_dpi_led: false,
            has_long_range: false,
            is_demo: false,
            settings: MouseSettings::default(),
            keyboard: Some(kb),
            last_synced_label: if online {
                "Connecting...".into()
            } else {
                "Sleeping".into()
            },
        };

        let mut driver = RongYuanKeyboardDriver {
            transport,
            state,
            usb_fw_u16,
            rf_fw_u16: 0,
            has_wired_sibling,
            has_side_led: spec.has_side_led,
        };
        if online {
            let _ = driver.refresh_full_internal();
        }
        if !is_dongle {
            has_wired_kb = true;
            if firmware_device_id != 0 {
                open_wired_device_ids.insert(firmware_device_id);
            }
        }
        drivers.push(driver);
    }

    blocked.retain(|b| {
        !drivers
            .iter()
            .any(|d| d.state.vendor_id == b.vendor_id && d.state.product_id == b.product_id)
    });

    RongYuanDiscovery { drivers, blocked }
}

#[cfg(test)]
mod tests {
    use super::*;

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

        // YC3121 0.1mm (1-byte raw = tenths - 1)
        assert_eq!(um10_to_yc3121_raw(10), 0);
        assert_eq!(um10_to_yc3121_raw(200), 19);
        assert_eq!(um10_to_yc3121_raw(400), 39);
        assert_eq!(yc3121_raw_to_um10(0), 10);
        assert_eq!(yc3121_raw_to_um10(19), 200);
        assert_eq!(yc3121_raw_to_um10(39), 400);

        // YC3121 inverted bottom deadzone: 40 - tenths - 1
        assert_eq!(um10_to_yc3121_dz_raw(30), 36); // 0.3mm -> 40 - 3 - 1 = 36
        assert_eq!(yc3121_dz_raw_to_um10(36), 30);
        assert_eq!(um10_to_yc3121_dz_raw(0), 39);
        assert_eq!(yc3121_dz_raw_to_um10(39), 0);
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
        let mut kb = KeyboardState::default_for(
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
}
