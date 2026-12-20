//! **Zuoya** mechanical keyboard hardware provider (Layer 1).
//!
//! Currently supports the **Zuoya GMK87** TKL mechanical keyboard (85 switches + rotary encoder
//! + TFT LCD) over both USB-C Wired (`320F:5055`) and 2.4 GHz Wireless Dongle (`320F:5088`),
//! combining VIA Raw HID (`0xFF60`/`0x61`) for keymaps/Fn layers/VIA V3 lighting and the Zuoya
//! Vendor Config interface (`0xFF1C`, Report ID `0x04`) for full 18-effect RGB, Logo LED, and
//! Win Lock. Additional Zuoya models (e.g. GMK67, GMK67-S, GMK104) can be added cleanly via
//! [`catalog::ZUOYA_MODELS`].

pub mod catalog;
pub mod driver;
pub mod protocol;
mod transport;

use hidapi::HidApi;

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceState, KeyboardLayoutKind, KeyboardRgbState,
    KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::{DiscoveryResult, ProviderSpec};

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "zuoya",
    vids: catalog::ZUOYA_SUPPORTED_VIDS,
    discover,
    demo_devices,
};

/// Discover connected Zuoya keyboards over USB-C and 2.4G wireless dongle.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    driver::discover(api)
}

/// Build factory default [`KeyboardState`] for a Zuoya keyboard layout (Wired or 2.4G).
pub fn default_zuoya_state(layout: KeyboardLayoutKind, is_dongle: bool) -> KeyboardState {
    let spec = catalog::find_model_by_layout(layout);
    let mut kb = KeyboardState::blank(spec.layout, spec.proto, 0, is_dongle, false);

    // Seed rotary encoder defaults into Layer 0.
    for &(slot, entry) in spec.default_encoder_entries {
        let idx = slot as usize;
        if idx < kb.keymap.len() {
            kb.keymap[idx] = entry;
            kb.sub_keymaps[0][idx] = entry;
        }
    }

    // Seed authentic factory default Fn-layer shortcuts.
    for &(slot, entry) in spec.default_fn_entries {
        let idx = slot as usize;
        if idx < kb.fn_keymap.len() {
            kb.fn_keymap[idx] = entry;
        }
    }

    kb.polling_rate_hz = 1000;
    kb.supported_polling_rates = vec![1000];
    kb.rgb = KeyboardRgbState {
        mode: 1, // Wave (factory default)
        brightness: spec.max_brightness,
        speed: 2,
        color: (0x38, 0x98, 0xFF),
        dazzle: true,
        option: 0,
    };
    kb.side_rgb = (spec.has_logo_led && !is_dongle).then_some(KeyboardRgbState {
        mode: 3, // Pulse rainbow / Neon
        brightness: 4,
        speed: 2,
        color: (0x4B, 0x85, 0xF5),
        dazzle: true,
        option: 0,
    });
    kb.supports_fn_layer = true;
    kb.supports_keymap = true;
    kb.supports_rgb_color = true;
    kb.supports_per_key_rgb = false;
    kb.supports_sleep_time = false;
    kb.has_hall_effect = false;
    kb.max_brightness = spec.max_brightness;
    kb.min_speed = 0;
    kb.max_speed = spec.max_speed;
    kb
}

/// Demo preview device for Zuoya GMK87 (shown only when the user enters Demo Preview mode).
pub fn demo_devices() -> Vec<DeviceState> {
    let spec = &catalog::GMK87_SPEC;
    vec![DeviceState {
        id: format!("demo-zuoya-{}", spec.id),
        name: format!("{} (Demo)", spec.display_name),
        product_name: spec.demo_product_label.into(),
        vendor_id: spec.vid,
        product_id: spec.wired_pid,
        protocol: "Demo",
        category: DeviceCategory::Keyboard,
        sensor: SensorKind::Paw3950,
        cid_mid: None,
        connection: ConnectionKind::Wired1K,
        online: true,
        battery: None,
        charging: false,
        voltage_mv: None,
        firmware: "VIA v3 (proto 11)".into(),
        dongle_firmware: None,
        serial: "DEMO-ZUOYA-GMK87".into(),
        has_dpi_led: false,
        has_long_range: false,
        is_demo: true,
        settings: MouseSettings::default(),
        keyboard: Some(default_zuoya_state(spec.layout, false)),
        last_synced_label: "Demo mode".into(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::KeyboardProtocol;
    use crate::device::layout_gmk87::{
        GMK87_SLOT_KNOB_CCW, GMK87_SLOT_KNOB_CW, GMK87_SLOT_KNOB_PRESS,
    };

    #[test]
    fn default_zuoya_state_seeds_gmk87_encoder_and_fn_shortcuts() {
        let kb = default_zuoya_state(KeyboardLayoutKind::LayoutTklGmk87, false);
        assert_eq!(kb.layout, KeyboardLayoutKind::LayoutTklGmk87);
        assert_eq!(kb.proto, KeyboardProtocol::Zuoya);
        assert_eq!(kb.static_rgb_mode(), 6);
        assert_eq!(kb.max_brightness, 9);
        assert_eq!(kb.min_speed, 0);
        assert_eq!(kb.max_speed, 4);
        assert!(kb.supports_keymap);
        assert!(kb.supports_fn_layer);
        assert!(kb.side_rgb.is_some());
        assert_eq!(kb.keymap[GMK87_SLOT_KNOB_CCW as usize], [3, 0, 234, 0]);
        assert_eq!(kb.keymap[GMK87_SLOT_KNOB_PRESS as usize], [3, 0, 226, 0]);
        assert_eq!(kb.keymap[GMK87_SLOT_KNOB_CW as usize], [3, 0, 233, 0]);
        assert!(kb.fn_keymap.iter().filter(|&&e| e != [0; 4]).count() >= 20);
    }

    #[test]
    fn provider_claims_zuoya_brand_id_and_vid_320f() {
        assert_eq!(PROVIDER.id, "zuoya");
        assert_eq!(PROVIDER.vids, &[0x320F]);
    }
}
