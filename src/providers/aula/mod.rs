//! AULA hardware provider (Layer 1).
//!
//! Supports:
//! - All 6 `BytechMechanical` (Sinowealth) models (`F75` / `F75 Pro`, `F87`, `F87 Pro`, `F99`,
//!   `F99 Pro`, `F68`) over USB-C and 2.4G wireless ([`protocol`], `transport`, [`driver`]).
//! - **AULA S75 Pro** (`aula04` / Sonix protocol) over USB-C (`0C45:800A`) and 2.4G wireless
//!   (`05AC:024F`) ([`s75pro`]).

pub mod driver;
pub mod protocol;
pub mod s75pro;
mod transport;

use hidapi::HidApi;

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceState, KeyboardLayoutKind, KeyboardProtocol,
    KeyboardRgbState, KeyboardSleepConfig, KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::{DiscoveryResult, ProviderSpec};

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "aula",
    vids: &[
        protocol::AULA_WIRED_VID,
        protocol::AULA_DONGLE_VID,
        s75pro::S75PRO_USB_VID,
        s75pro::S75PRO_DONGLE_VID,
    ],
    discover,
    demo_devices,
};

/// Discover connected AULA keyboards across both `BytechMechanical` (`258A:010C`, `258A:019D`,
/// `3554:FA09`, `258A:0150`) and **AULA S75 Pro** (`0C45:800A`, `05AC:024F`).
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut res = driver::discover(api);
    let s75 = s75pro::discover(api);
    res.drivers.extend(s75.drivers);
    res.blocked.extend(s75.blocked);
    res
}

/// Build default state for any AULA `BytechMechanical` model.
pub fn default_aula_state(
    layout: KeyboardLayoutKind,
    proto: KeyboardProtocol,
    is_dongle: bool,
) -> KeyboardState {
    match proto {
        KeyboardProtocol::AulaF75 => default_aula_f75_state(is_dongle),
        KeyboardProtocol::AulaF99 => default_aula_f99_state(is_dongle),
        KeyboardProtocol::AulaS75Pro => s75pro::default_aula_s75_pro_state(is_dongle),
        _ => {
            let mut kb = KeyboardState::blank(layout, proto, 0, is_dongle, false);
            for (slot, entry) in kb.keymap.iter().enumerate() {
                if *entry != [0, 0, 0, 0] {
                    kb.per_key_rgb[slot] = (0x38, 0x98, 0xFF);
                }
            }
            let has_knob = proto == KeyboardProtocol::AulaF99Pro || layout.has_knob();
            let has_side_bar = matches!(
                proto,
                KeyboardProtocol::AulaF75
                    | KeyboardProtocol::AulaF99
                    | KeyboardProtocol::AulaF99Pro
            );
            kb.rgb = KeyboardRgbState {
                mode: 11, // Neon Stream / Drifting (supported on all BytechMechanical firmware)
                brightness: 4,
                speed: 2,
                color: (0x38, 0x98, 0xFF),
                dazzle: true,
                option: 0,
            };
            kb.sleep = KeyboardSleepConfig {
                bt_idle_secs: 180,
                rf24_idle_secs: 180,
                bt_deep_secs: 0,
                rf24_deep_secs: 0,
            };
            kb.polling_rate_hz = 1000;
            kb.supported_polling_rates = vec![1000];
            kb.supports_sleep_time = true;
            kb.supports_fn_layer = true;
            kb.supports_per_key_rgb = true;
            kb.max_brightness = 4;
            kb.aula_debounce_level = Some(2);
            kb.aula_knob_mode = has_knob.then_some(0);
            kb.aula_side_bar_mode = has_side_bar.then_some(1);
            kb
        }
    }
}

/// Build default state for a specific [`protocol::AulaModel`].
pub fn default_aula_model_state(model: protocol::AulaModel, is_dongle: bool) -> KeyboardState {
    default_aula_state(model.layout(), model.protocol(), is_dongle)
}

/// Build default 80-key + rotary knob state for AULA F75 / F75 Pro (Wired USB-C or 2.4G Dongle).
pub fn default_aula_f75_state(is_dongle: bool) -> KeyboardState {
    let mut kb = KeyboardState::blank(
        KeyboardLayoutKind::Layout75Knob80,
        KeyboardProtocol::AulaF75,
        0,
        is_dongle,
        false,
    );

    // Every physical key in AULA_F75_ROWS starts lit in accent blue; knob slot 84 has no LED.
    for (slot, entry) in kb.keymap.iter().enumerate() {
        if *entry != [0, 0, 0, 0] {
            kb.per_key_rgb[slot] = (0x38, 0x98, 0xFF);
        }
    }

    // Rotary knob press lives at matrix slot 84 (Mute default; has no physical LED).
    kb.keymap[protocol::KNOB_MATRIX_SLOT] = [3, 0, 226, 0];
    kb.sub_keymaps[0][protocol::KNOB_MATRIX_SLOT] = [3, 0, 226, 0];

    kb.rgb = KeyboardRgbState {
        mode: 11, // Neon Stream / Drifting
        brightness: 9,
        speed: 2,
        color: (0x38, 0x98, 0xFF),
        dazzle: true,
        option: 0,
    };
    kb.sleep = KeyboardSleepConfig {
        bt_idle_secs: 180,
        rf24_idle_secs: 180,
        bt_deep_secs: 0,
        rf24_deep_secs: 0,
    };
    kb.polling_rate_hz = 1000;
    kb.supported_polling_rates = vec![1000];
    kb.supports_sleep_time = true;
    kb.supports_fn_layer = true;
    kb.supports_per_key_rgb = true;
    kb.max_brightness = 9;
    kb.aula_debounce_level = Some(2);
    kb.aula_knob_mode = Some(0);
    kb.aula_side_bar_mode = Some(1);
    kb
}

/// Build default 99-key (96% / 1800-compact, no knob) state for AULA F99 (Wired USB-C or 2.4G Dongle).
pub fn default_aula_f99_state(is_dongle: bool) -> KeyboardState {
    let mut kb = KeyboardState::blank(
        KeyboardLayoutKind::Layout96F99,
        KeyboardProtocol::AulaF99,
        0,
        is_dongle,
        false,
    );

    // Every physical key in AULA_F99_ROWS starts lit in accent blue.
    for (slot, entry) in kb.keymap.iter().enumerate() {
        if *entry != [0, 0, 0, 0] {
            kb.per_key_rgb[slot] = (0x38, 0x98, 0xFF);
        }
    }

    kb.rgb = KeyboardRgbState {
        mode: 11, // Neon Stream / Drifting
        brightness: 4,
        speed: 2,
        color: (0x38, 0x98, 0xFF),
        dazzle: true,
        option: 0,
    };
    kb.sleep = KeyboardSleepConfig {
        bt_idle_secs: 180,
        rf24_idle_secs: 180,
        bt_deep_secs: 0,
        rf24_deep_secs: 0,
    };
    kb.polling_rate_hz = 1000;
    kb.supported_polling_rates = vec![1000];
    kb.supports_sleep_time = true;
    kb.supports_fn_layer = true;
    kb.supports_per_key_rgb = true;
    kb.max_brightness = 4;
    kb.aula_debounce_level = Some(2);
    kb.aula_knob_mode = None;
    kb.aula_side_bar_mode = Some(1);
    kb
}

/// Demo preview devices for AULA F75, F99, and S75 Pro (shown only when the user explicitly enters Demo mode).
pub fn demo_devices() -> Vec<DeviceState> {
    let kb_f75 = default_aula_f75_state(true);
    let kb_f99 = default_aula_f99_state(true);
    let kb_s75 = s75pro::default_aula_s75_pro_state(true);
    vec![
        DeviceState {
            id: "demo-aula-f75".into(),
            name: "AULA F75 (Demo)".into(),
            product_name: "AULA F75 75% Mechanical".into(),
            vendor_id: protocol::AULA_WIRED_VID,
            product_id: protocol::AULA_WIRED_PID,
            protocol: "Demo",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: ConnectionKind::Wireless1K,
            online: true,
            battery: Some(84),
            charging: false,
            voltage_mv: None,
            firmware: "USB-C / 2.4G".into(),
            dongle_firmware: None,
            serial: "DEMO-AULA-F75".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings::default(),
            keyboard: Some(kb_f75),
            last_synced_label: "Demo mode".into(),
        },
        DeviceState {
            id: "demo-aula-f99".into(),
            name: "AULA F99 (Demo)".into(),
            product_name: "AULA F99 96% Mechanical".into(),
            vendor_id: protocol::AULA_WIRED_VID,
            product_id: protocol::AULA_WIRED_PID,
            protocol: "Demo",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: ConnectionKind::Wireless1K,
            online: true,
            battery: Some(91),
            charging: false,
            voltage_mv: None,
            firmware: "USB-C / 2.4G".into(),
            dongle_firmware: None,
            serial: "DEMO-AULA-F99".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings::default(),
            keyboard: Some(kb_f99),
            last_synced_label: "Demo mode".into(),
        },
        DeviceState {
            id: "demo-aula-s75pro".into(),
            name: "AULA S75 Pro (Demo)".into(),
            product_name: "AULA S75 Pro 75% Mechanical".into(),
            vendor_id: s75pro::S75PRO_USB_VID,
            product_id: s75pro::S75PRO_USB_PID,
            protocol: "Demo",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: ConnectionKind::Wireless1K,
            online: true,
            battery: Some(88),
            charging: false,
            voltage_mv: None,
            firmware: "USB-C / 2.4G".into(),
            dongle_firmware: None,
            serial: "DEMO-AULA-S75PRO".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings::default(),
            keyboard: Some(kb_s75),
            last_synced_label: "Demo mode".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_aula_f75_state_seeds_80_keys_and_knob_without_led() {
        let kb = default_aula_f75_state(true);
        assert_eq!(kb.layout, KeyboardLayoutKind::Layout75Knob80);
        assert_eq!(kb.proto, KeyboardProtocol::AulaF75);
        assert!(kb.is_dongle);
        assert_eq!(kb.polling_rate_hz, 1000);
        assert_eq!(kb.supported_polling_rates, vec![1000]);
        assert_eq!(kb.rgb.mode, 11);
        assert_eq!(kb.rgb.brightness, 9);
        assert_eq!(kb.max_brightness, 9);
        assert_eq!(kb.aula_debounce_level, Some(2));
        assert_eq!(kb.aula_knob_mode, Some(0));
        assert_eq!(kb.aula_side_bar_mode, Some(1));
        assert_eq!(kb.sleep.rf24_idle_secs, 180);
        assert_eq!(kb.keymap[protocol::KNOB_MATRIX_SLOT], [3, 0, 226, 0]);
        assert_eq!(
            kb.sub_keymaps[0][protocol::KNOB_MATRIX_SLOT],
            [3, 0, 226, 0]
        );
        assert_eq!(kb.per_key_rgb[protocol::KNOB_MATRIX_SLOT], (0, 0, 0));
        assert_eq!(
            kb.per_key_rgb.iter().filter(|&&c| c != (0, 0, 0)).count(),
            80
        );
    }

    #[test]
    fn default_aula_f99_state_seeds_99_keys_without_knob() {
        let kb = default_aula_f99_state(true);
        assert_eq!(kb.layout, KeyboardLayoutKind::Layout96F99);
        assert_eq!(kb.proto, KeyboardProtocol::AulaF99);
        assert!(kb.is_dongle);
        assert_eq!(kb.polling_rate_hz, 1000);
        assert_eq!(kb.supported_polling_rates, vec![1000]);
        assert_eq!(kb.rgb.mode, 11);
        assert_eq!(kb.rgb.brightness, 4);
        assert_eq!(kb.max_brightness, 4);
        assert_eq!(kb.aula_debounce_level, Some(2));
        assert_eq!(kb.aula_knob_mode, None);
        assert_eq!(kb.aula_side_bar_mode, Some(1));
        assert_eq!(kb.sleep.rf24_idle_secs, 180);
        assert_eq!(
            kb.per_key_rgb.iter().filter(|&&c| c != (0, 0, 0)).count(),
            99
        );
    }

    #[test]
    fn default_aula_state_covers_all_six_models() {
        for (model, exp_max_b, exp_knob, exp_side, exp_custom) in [
            (protocol::AulaModel::F75, 9, Some(0), Some(1), Some(21)),
            (protocol::AulaModel::F87, 4, None, None, Some(21)),
            (protocol::AulaModel::F87Pro, 4, None, None, Some(21)),
            (protocol::AulaModel::F99, 4, None, Some(1), Some(21)),
            (protocol::AulaModel::F99Pro, 4, Some(0), Some(1), Some(21)),
            (protocol::AulaModel::F68, 4, None, None, Some(19)),
        ] {
            let kb = default_aula_model_state(model, true);
            assert_eq!(kb.layout, model.layout());
            assert_eq!(kb.proto, model.protocol());
            assert_eq!(kb.max_brightness, exp_max_b);
            assert_eq!(kb.aula_knob_mode, exp_knob);
            assert_eq!(kb.aula_side_bar_mode, exp_side);
            assert_eq!(kb.aula_debounce_level, Some(2));
            assert_eq!(kb.polling_rate_hz, 1000);
            assert_eq!(kb.supported_polling_rates, vec![1000]);
            assert_eq!(kb.per_key_rgb_mode(), exp_custom);
        }

        let s75 = default_aula_state(
            KeyboardLayoutKind::Layout75AulaS75Pro,
            KeyboardProtocol::AulaS75Pro,
            true,
        );
        assert_eq!(s75.layout, KeyboardLayoutKind::Layout75AulaS75Pro);
        assert_eq!(s75.proto, KeyboardProtocol::AulaS75Pro);
        assert_eq!(s75.max_brightness, 5);
        assert_eq!(s75.max_speed, 5);
        assert_eq!(s75.per_key_rgb_mode(), Some(0x80));
        assert_eq!(
            s75.per_key_rgb.iter().filter(|&&c| c != (0, 0, 0)).count(),
            80
        );
    }
}
