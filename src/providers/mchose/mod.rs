//! MCHOSE G75 Pro hardware provider (Layer 1).
//!
//! Exposes a compact provider seam ([`PROVIDER`], [`discover`], [`demo_devices`],
//! [`default_mchose_g75_pro_state`]) backed by pure protocol codecs ([`protocol`]),
//! dual wired/2.4G HID transport (`transport`), and [`driver::MchoseKeyboardDriver`].

pub mod driver;
pub mod protocol;
mod transport;

use hidapi::HidApi;

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceState, KeyboardLayoutKind, KeyboardProtocol,
    KeyboardRgbState, KeyboardSleepConfig, KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::{DiscoveryResult, ProviderSpec};

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "mchose",
    vids: &[
        protocol::MCHOSE_WIRED_VID,
        protocol::MCHOSE_DONGLE_VID,
        protocol::MCHOSE_LEGACY_DONGLE_VID,
    ],
    discover,
    demo_devices,
};

/// Discover connected MCHOSE G75 Pro keyboards over USB-C (`258A:010C`) and 2.4G
/// (`41E4:2001` primary / `3554:FA09` legacy), strictly gated by exact 6-byte PSD
/// `03 00 00 00 01 15`.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    driver::discover(api)
}

/// Build default 82-key (75%, no knob) state for MCHOSE G75 Pro (Wired USB-C or 2.4G Dongle).
pub fn default_mchose_g75_pro_state(is_dongle: bool) -> KeyboardState {
    let mut kb = KeyboardState::blank(
        KeyboardLayoutKind::Layout75NoKnob82,
        KeyboardProtocol::MchoseG75Pro,
        0,
        is_dongle,
        false,
    );

    // Every physical key in MCHOSE_G75_PRO_ROWS starts lit in crisp cyan-blue.
    for (slot, entry) in kb.keymap.iter().enumerate() {
        if *entry != [0, 0, 0, 0] {
            kb.per_key_rgb[slot] = (0x38, 0xC8, 0xFF);
        }
    }

    kb.polling_rate_hz = 1000;
    kb.supported_polling_rates = vec![250, 500, 1000];
    kb.rgb = KeyboardRgbState {
        mode: 11, // Tidal Rhythm (factory default)
        brightness: 9,
        speed: 3,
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
    kb.max_brightness = 9;
    kb.min_speed = 1;
    kb.max_speed = 4;
    kb.mchose_low_latency = Some(false);
    kb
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
    fn default_mchose_g75_pro_state_seeds_82_keys_and_defaults() {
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
    }
}
