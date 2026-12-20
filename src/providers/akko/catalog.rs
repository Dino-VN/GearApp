//! Akko & MonsGeek Hall Effect keyboard catalog, USB VID/PID rules,
//! factory default states, and demo preview devices.

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceState, KeyboardLayoutKind, KeyboardProtocol,
    KeyboardRgbState, KeyboardState, MouseSettings, SensorKind,
};

use super::protocol::decode_akko_keymap_entry;

pub const RONGYUAN_VIDS: &[u16] = &[0x3151, 0x38EE, 0x39AB];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyboardModelSpec {
    pub display_name: &'static str,
    pub layout: KeyboardLayoutKind,
    pub proto: KeyboardProtocol,
    pub max_wired_hz: u32,
    pub max_dongle_hz: u32,
    pub max_travel_um10: u16,
    pub has_side_led: bool,
}

pub(crate) fn is_dongle_vid_pid(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x3151, 0x4011 | 0x5026 | 0x502B | 0x503B) | (0x38EE, 0x0000)
    )
}

pub(crate) fn is_8k_dongle_vid_pid(vid: u16, pid: u16) -> bool {
    matches!((vid, pid), (0x3151, 0x502B | 0x503B) | (0x38EE, 0x0000))
}

pub(crate) fn lookup_model_by_device_id(device_id: u32) -> Option<KeyboardModelSpec> {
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
pub(crate) fn fallback_spec_for_vid_pid(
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

/// Build the default 128-slot keymap and Hall Effect capability state for an
/// Akko / MonsGeek keyboard (`RY5088` or `YC3121`).
pub fn default_keyboard_state(
    layout: KeyboardLayoutKind,
    proto: KeyboardProtocol,
    firmware_device_id: u32,
    is_dongle: bool,
) -> KeyboardState {
    let is_ry = proto == KeyboardProtocol::Ry5088;
    let mut kb = KeyboardState::blank(layout, proto, firmware_device_id, is_dongle, false);
    kb.polling_rate_hz = if is_dongle { 1000 } else { 8000 };
    kb.supported_polling_rates = if is_ry {
        vec![125, 250, 500, 1000, 2000, 4000, 8000]
    } else {
        vec![125, 500, 1000, 2000, 4000, 8000]
    };
    kb.travel_step_um10 = if is_ry { 1 } else { 10 };
    kb.travel_scale = if is_ry { 100 } else { 10 };
    kb.min_travel_um10 = 10;
    kb.max_travel_um10 = if is_ry { 340 } else { 400 };
    kb.supports_top_deadzone = is_ry;
    kb.supports_rt_stabilizer = is_ry;
    kb.mag_preset_mode = if is_ry { None } else { Some(0) };
    kb.per_key_magnetism_supported = true;
    kb.supports_sleep_time = true;
    kb.supports_fn_layer = true;
    kb.supports_advanced_he = true;
    kb.supports_macros = true;
    kb.has_hall_effect = true;
    kb.supports_rgb_color = true;
    kb.supports_keymap = true;
    kb.supports_per_key_rgb = false;
    kb.max_brightness = 4;
    kb.min_speed = 0;
    kb.max_speed = 4;
    kb
}

/// Demo preview devices for Akko MOD 007 HE (75% YC3121) & MonsGeek FUN60 PRO (60% RY5088).
pub fn demo_devices() -> Vec<DeviceState> {
    let mut akko_kb = default_keyboard_state(
        KeyboardLayoutKind::Layout75,
        KeyboardProtocol::Yc3121,
        1637,
        false,
    );
    for slot in [9usize, 14, 15, 21] {
        akko_kb.keys[slot].actuation_um10 = 40;
        akko_kb.keys[slot].rapid_trigger = true;
        akko_kb.keys[slot].rt_press_um10 = 20;
        akko_kb.keys[slot].rt_release_um10 = 20;
    }
    akko_kb.mag_preset_mode = Some(3); // Custom (matches WASD 0.40mm + RT)
    for &(slot, wire) in &[
        (17usize, [10u8, 3, 0, 0]), // Win Lock
        (20, [14, 0, 0, 0]),        // BT 1
        (26, [14, 0, 1, 0]),        // BT 2
        (32, [14, 0, 2, 0]),        // BT 3
        (35, [10, 8, 0, 0]),        // Battery
        (38, [14, 0, 5, 0]),        // 2.4G
        (44, [14, 0, 6, 0]),        // USB
        (48, [3, 0, 182, 0]),       // Prev
        (50, [0, 0, 73, 0]),        // Ins
        (52, [3, 0, 226, 0]),       // Mute
        (53, [10, 11, 0, 0]),       // Fn Layer
        (54, [3, 0, 181, 0]),       // Next
        (57, [10, 9, 0, 0]),        // LED On/Off
        (58, [3, 0, 234, 0]),       // Vol -
        (60, [8, 0, 4, 0]),         // Profile 1
        (62, [0, 0, 70, 0]),        // PrtSc
        (64, [3, 0, 233, 0]),       // Vol +
        (65, [10, 23, 0, 0]),       // Fn Mode
        (66, [8, 0, 4, 4]),         // Profile 5
        (67, [13, 3, 1, 0]),        // Spd +
        (73, [13, 3, 2, 0]),        // Spd -
        (77, [13, 5, 0, 2]),        // LED Dir <-
        (80, [13, 5, 1, 0]),        // LED Color
        (82, [13, 2, 1, 0]),        // LED +
        (83, [13, 2, 2, 0]),        // LED -
        (85, [13, 1, 4, 0]),        // LED Mode
        (86, [13, 1, 5, 0]),        // LED Mode
        (87, [13, 1, 6, 0]),        // LED Mode
        (88, [13, 1, 7, 0]),        // LED Mode
        (89, [13, 5, 0, 1]),        // LED Dir ->
    ] {
        akko_kb.fn_keymap[slot] = decode_akko_keymap_entry(wire);
    }
    akko_kb.rgb = KeyboardRgbState {
        mode: 4,
        brightness: 4,
        speed: 3,
        color: (0x38, 0x98, 0xFF),
        dazzle: true,
        option: 0,
    };

    let mut fun60_kb = default_keyboard_state(
        KeyboardLayoutKind::Layout60,
        KeyboardProtocol::Ry5088,
        2304,
        false,
    );
    for slot in [9usize, 14, 15, 21] {
        fun60_kb.keys[slot].actuation_um10 = 20;
        fun60_kb.keys[slot].rapid_trigger = true;
        fun60_kb.keys[slot].rt_press_um10 = 10;
        fun60_kb.keys[slot].rt_release_um10 = 10;
    }
    fun60_kb.keys[9].mode = 7;
    fun60_kb.keys[9].socd_partner = 21;
    fun60_kb.keys[21].mode = 7;
    fun60_kb.keys[21].socd_partner = 9;
    for &(slot, wire) in &[
        (1usize, [0u8, 0, 53, 0]), // `
        (7, [0, 0, 58, 0]),        // F1
        (13, [0, 0, 59, 0]),       // F2
        (17, [10, 3, 0, 0]),       // Win Lock
        (19, [0, 0, 60, 0]),       // F3
        (25, [0, 0, 61, 0]),       // F4
        (28, [3, 0, 146, 1]),      // Calc
        (31, [0, 0, 62, 0]),       // F5
        (33, [8, 0, 4, 0]),        // Profile 1
        (37, [0, 0, 63, 0]),       // F6
        (39, [8, 0, 4, 1]),        // Profile 2
        (43, [0, 0, 64, 0]),       // F7
        (45, [8, 0, 4, 2]),        // Profile 3
        (49, [0, 0, 65, 0]),       // F8
        (50, [0, 0, 73, 0]),       // Ins
        (51, [8, 0, 4, 3]),        // Profile 4
        (52, [3, 0, 226, 0]),      // Mute
        (55, [0, 0, 66, 0]),       // F9
        (56, [10, 5, 3, 0]),       // OS Switch
        (57, [10, 12, 0, 0]),      // LED On/Off
        (58, [3, 0, 234, 0]),      // Vol -
        (61, [0, 0, 67, 0]),       // F10
        (62, [0, 0, 70, 0]),       // PrtSc
        (63, [13, 3, 1, 0]),       // Spd +
        (64, [3, 0, 233, 0]),      // Vol +
        (65, [10, 11, 0, 0]),      // Fn Layer
        (67, [0, 0, 68, 0]),       // F11
        (68, [13, 2, 2, 0]),       // LED -
        (69, [13, 3, 2, 0]),       // Spd -
        (70, [13, 5, 0, 0]),       // LED Dir
        (73, [0, 0, 69, 0]),       // F12
        (74, [13, 2, 1, 0]),       // LED +
        (79, [0, 0, 76, 0]),       // Del
        (80, [13, 5, 1, 0]),       // LED Color
        (81, [13, 1, 0, 0]),       // LED Mode
    ] {
        fun60_kb.fn_keymap[slot] = decode_akko_keymap_entry(wire);
    }
    fun60_kb.rgb = KeyboardRgbState {
        mode: 1,
        brightness: 4,
        speed: 3,
        color: (0x58, 0xC4, 0xFF),
        dazzle: false,
        option: 0,
    };

    vec![
        DeviceState {
            id: "demo-akko-mod007-he".into(),
            name: "Akko MOD 007 HE (Demo)".into(),
            product_name: "Akko Keyboard".into(),
            vendor_id: 0x3151,
            product_id: 0x5009,
            protocol: "Demo",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: ConnectionKind::Wired8K,
            online: true,
            battery: Some(92),
            charging: false,
            voltage_mv: None,
            firmware: "v2.05".into(),
            dongle_firmware: Some("v1.04".into()),
            serial: "DEMO-MOD007HE".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings::default(),
            keyboard: Some(akko_kb),
            last_synced_label: "Demo mode".into(),
        },
        DeviceState {
            id: "demo-monsgeek-fun60-pro".into(),
            name: "MonsGeek FUN60 PRO (Demo)".into(),
            product_name: "MonsGeek Keyboard".into(),
            vendor_id: 0x3151,
            product_id: 0x502D,
            protocol: "Demo",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: ConnectionKind::Wired8K,
            online: true,
            battery: Some(88),
            charging: false,
            voltage_mv: None,
            firmware: "v3.12".into(),
            dongle_firmware: None,
            serial: "DEMO-FUN60PRO".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings::default(),
            keyboard: Some(fun60_kb),
            last_synced_label: "Demo mode".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keyboard_state_populates_all_akko_and_monsgeek_slots() {
        let fun60 = default_keyboard_state(
            KeyboardLayoutKind::Layout60,
            KeyboardProtocol::Ry5088,
            2304,
            false,
        );
        assert_eq!(fun60.keymap.iter().filter(|e| **e != [0; 4]).count(), 61);
        assert_eq!(fun60.keymap[71], [10, 1, 0, 0]);
        assert!(fun60.has_hall_effect);

        let mod007_ry = default_keyboard_state(
            KeyboardLayoutKind::Layout75,
            KeyboardProtocol::Ry5088,
            2871,
            false,
        );
        assert_eq!(
            mod007_ry.keymap.iter().filter(|e| **e != [0; 4]).count(),
            82
        );
        assert_eq!(mod007_ry.keymap[65], [10, 1, 0, 0]);

        let mod007_yc = default_keyboard_state(
            KeyboardLayoutKind::Layout75,
            KeyboardProtocol::Yc3121,
            1637,
            false,
        );
        assert_eq!(
            mod007_yc.keymap.iter().filter(|e| **e != [0; 4]).count(),
            82
        );
        assert_eq!(mod007_yc.keymap[59], [10, 1, 0, 0]);
        assert_eq!(mod007_yc.mag_preset_mode, Some(0));
    }
}
