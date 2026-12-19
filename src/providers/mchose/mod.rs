//! MCHOSE Sinowealth (`KEYBOARDTYPE.BY`) hardware provider (Layer 1).
//!
//! Supports all 18 verified MCHOSE Sinowealth models (12 Report-ID-6 + 6 Report-ID-9)
//! via a compact provider seam ([`PROVIDER`], [`discover`], [`demo_devices`],
//! [`default_mchose_state`], [`default_mchose_g75_pro_state`]) backed by the 18-model table
//! ([`catalog`]), pure protocol codecs ([`protocol`]), dual wired/2.4G HID transport (`transport`),
//! and [`driver::MchoseKeyboardDriver`].

pub mod catalog;
pub mod driver;
pub mod protocol;
mod transport;

use hidapi::HidApi;

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceState, KeyboardLayoutKind, KeyboardProtocol,
    KeyboardRgbState, KeyboardSleepConfig, KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::{DiscoveryResult, ProviderSpec};

use catalog::{MchoseModelSpec, g75_pro_spec, lookup_mchose_by_layout_proto};

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "mchose",
    vids: &[
        protocol::VID_SINOWEALTH,
        protocol::VID_MCHOSE_41E4,
        protocol::VID_TELINK_3554,
        protocol::VID_MCHOSE_3837,
        protocol::VID_APPLE_SPOOF,
    ],
    discover,
    demo_devices,
};

/// Discover connected MCHOSE Sinowealth keyboards (all 18 verified RID-6 & RID-9 models)
/// across USB-C and 2.4G dongles, strictly gated by exact 6-byte hardware PSD.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    driver::discover(api)
}

/// Build default state for an exact catalog [`MchoseModelSpec`], seeding authentic built-in
/// Fn-layer (`sub = 1`) shortcuts from the official MCHOSE Web Hub catalog.
pub fn default_mchose_state_for_spec(
    spec: &'static MchoseModelSpec,
    is_dongle: bool,
) -> KeyboardState {
    let is_rid9 = spec.is_rid9();
    let mut kb = KeyboardState::blank(spec.layout, spec.proto, 0, is_dongle, false);

    // Seed per-key RGB on all physical key slots in crisp cyan-blue.
    for (slot, entry) in kb.keymap.iter().enumerate() {
        if *entry != [0, 0, 0, 0] {
            kb.per_key_rgb[slot] = (0x38, 0xC8, 0xFF);
        }
    }

    // Seed authentic factory default Fn-layer (`sub = 1`) shortcuts (Fn+Esc Reset, Fn+1/2/3 BT,
    // Fn+~ 2.4G, Fn+B Battery, Fn+Arrows LED Bri/Spd, Fn+\ Mode, etc.).
    for &(slot_u8, wire) in spec.default_fn_entries {
        let slot = slot_u8 as usize;
        if slot < kb.fn_keymap.len() {
            kb.fn_keymap[slot] = protocol::decode_mchose_keymap_entry(wire);
        }
    }

    kb.polling_rate_hz = 1000;
    kb.supported_polling_rates = if is_rid9 {
        vec![1000]
    } else {
        vec![250, 500, 1000]
    };
    kb.rgb = KeyboardRgbState {
        mode: 11, // Tidal Rhythm (factory default)
        brightness: spec.max_brightness,
        speed: if is_rid9 { 1 } else { 3 },
        color: (0x38, 0xC8, 0xFF),
        dazzle: true,
        option: 0,
    };
    kb.sleep = KeyboardSleepConfig {
        bt_idle_secs: 60,
        rf24_idle_secs: 60,
        bt_deep_secs: 0,
        rf24_deep_secs: 0,
    };
    kb.supports_sleep_time = true;
    kb.supports_fn_layer = true;
    kb.supports_per_key_rgb = true;
    kb.max_brightness = spec.max_brightness;
    kb.min_speed = spec.min_speed();
    kb.max_speed = spec.max_speed();
    kb.mchose_low_latency = Some(false);
    kb.supports_mchose_mode6 = spec.has_mode6;
    kb
}

/// Build default state for any MCHOSE Sinowealth model (RID-6 or RID-9).
pub fn default_mchose_state(
    layout: KeyboardLayoutKind,
    proto: KeyboardProtocol,
    is_dongle: bool,
) -> KeyboardState {
    let spec = lookup_mchose_by_layout_proto(layout, proto);
    default_mchose_state_for_spec(spec, is_dongle)
}

/// Build default 82-key (75%, no knob) state for MCHOSE G75 Pro (Wired USB-C or 2.4G Dongle).
pub fn default_mchose_g75_pro_state(is_dongle: bool) -> KeyboardState {
    default_mchose_state_for_spec(g75_pro_spec(), is_dongle)
}

/// Demo preview device for MCHOSE G75 Pro (shown only when the user explicitly enters Demo mode).
pub fn demo_devices() -> Vec<DeviceState> {
    let kb = default_mchose_g75_pro_state(true);
    vec![DeviceState {
        id: "demo-mchose-g75-pro".into(),
        name: "MCHOSE G75 Pro (Demo)".into(),
        product_name: "MCHOSE G75 Pro 75% Mechanical".into(),
        vendor_id: protocol::MCHOSE_DONGLE_VID,
        product_id: protocol::MCHOSE_DONGLE_PID,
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
        serial: "DEMO-MCHOSE-G75-PRO".into(),
        has_dpi_led: false,
        has_long_range: false,
        is_demo: true,
        settings: MouseSettings::default(),
        keyboard: Some(kb),
        last_synced_label: "Demo mode".into(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mchose_g75_pro_state_seeds_82_keys_fn_shortcuts_and_defaults() {
        let kb = default_mchose_g75_pro_state(true);
        assert_eq!(kb.layout, KeyboardLayoutKind::Layout75NoKnob82);
        assert_eq!(kb.proto, KeyboardProtocol::MchoseG75Pro);
        assert!(kb.is_dongle);
        assert_eq!(kb.polling_rate_hz, 1000);
        assert_eq!(kb.supported_polling_rates, vec![250, 500, 1000]);
        assert_eq!(kb.rgb.mode, 11);
        assert_eq!(kb.rgb.brightness, 9);
        assert_eq!(kb.rgb.speed, 3);
        assert_eq!(kb.max_brightness, 9);
        assert_eq!(kb.min_speed, 1);
        assert_eq!(kb.max_speed, 4);
        assert_eq!(kb.mchose_low_latency, Some(false));
        assert_eq!(kb.sleep.rf24_idle_secs, 60);
        assert_eq!(
            kb.per_key_rgb.iter().filter(|&&c| c != (0, 0, 0)).count(),
            82
        );
        assert!(
            kb.fn_keymap.iter().filter(|&&e| e != [0, 0, 0, 0]).count() >= 30
        );
    }

    #[test]
    fn provider_vids_include_all_five_mchose_sinowealth_vids() {
        for vid in [0x258A, 0x41E4, 0x3554, 0x3837, 0x05AC] {
            assert!(
                PROVIDER.vids.contains(&vid),
                "PROVIDER.vids missing 0x{vid:04X}"
            );
        }
    }
}
