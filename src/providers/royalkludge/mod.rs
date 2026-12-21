//! Royal Kludge hardware provider (SinoWealth `0x258A` USB-C HID).
//!
//! Supported models (verified against `keylume` PROTOCOL.md & `rangoli` configs):
//! - `258A:0057` — Royal Kludge RK84 (Single-color backlight, 84 keys, lighting + per-key on/off + sleep)
//! - `258A:00C8` — Royal Kludge RK84 RGB (`RK84N RGB`, 84 keys, full RGB + per-key + keymap + Fn)
//! - `258A:00F3` — Royal Kludge RK84 Pro RGB (`RK84Pro N RGB`, full RGB + per-key + keymap + Fn)
//! - `258A:010D` — Royal Kludge RK84 RGB Wired (`RK84RGB N Wired`, full RGB + per-key + keymap + Fn)
//! - `258A:00F4` — Royal Kludge RK84 RGB ISO (full RGB + per-key + keymap + Fn)

pub mod driver;
pub mod protocol;

use hidapi::HidApi;

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceState, KeyboardLayoutKind, KeyboardProtocol,
    KeyboardRgbState, KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::{DiscoveryResult, ProviderSpec};

pub const RK_VENDOR_ID: u16 = 0x258A;

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "royalkludge",
    vids: &[RK_VENDOR_ID],
    discover,
    demo_devices,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RkModelSpec {
    pub pid: u16,
    pub name: &'static str,
    pub product_label: &'static str,
    pub rgb: bool,
    pub keymap: bool,
    pub single_matrix: bool,
}

pub const RK_MODELS: &[RkModelSpec] = &[
    RkModelSpec {
        pid: 0x0057,
        name: "Royal Kludge RK84",
        product_label: "RK857 Single Backlight",
        rgb: false,
        keymap: false,
        single_matrix: true,
    },
    RkModelSpec {
        pid: 0x0059,
        name: "Royal Kludge RK84 RGB",
        product_label: "RK84RGB",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
    RkModelSpec {
        pid: 0x00C8,
        name: "Royal Kludge RK84 RGB",
        product_label: "RK84N RGB",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
    RkModelSpec {
        pid: 0x00F3,
        name: "Royal Kludge RK84 Pro RGB",
        product_label: "RK84Pro N RGB",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
    RkModelSpec {
        pid: 0x010D,
        name: "Royal Kludge RK84 RGB Wired",
        product_label: "RK84RGB N Wired",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
    RkModelSpec {
        pid: 0x00F4,
        name: "Royal Kludge RK84 RGB ISO",
        product_label: "RK84 RGB ISO",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
];

pub fn lookup_rk_model(pid: u16) -> Option<RkModelSpec> {
    RK_MODELS.iter().copied().find(|m| m.pid == pid)
}

/// Discover all connected Royal Kludge keyboards over USB-C HID.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    driver::discover(api)
}

/// Build default 84-key state for Royal Kludge RK84 Single (`0x0057`) or
/// RK84 RGB (`0x00C8`/`0x00F3`/`0x010D`/`0x00F4`).
pub fn default_rk84_state(product_id: u16) -> KeyboardState {
    let is_single = lookup_rk_model(product_id).map_or(product_id == 0x0057, |m| m.single_matrix);
    let mut kb = KeyboardState::blank(
        KeyboardLayoutKind::Layout75Compact84,
        KeyboardProtocol::RoyalKludge,
        product_id as u32,
        false,
        is_single,
    );

    let default_led = if is_single {
        (0xFF, 0xFF, 0xFF)
    } else {
        (0x38, 0x98, 0xFF)
    };
    for (i, entry) in kb.keymap.iter().enumerate() {
        if *entry != [0, 0, 0, 0] {
            kb.per_key_rgb[i] = default_led;
        }
    }

    kb.rgb = KeyboardRgbState {
        mode: if is_single { 17 } else { 1 }, // 17 = Steady, 1 = Neon Stream
        brightness: 4,
        speed: 3,
        color: if is_single {
            (0xE2, 0xF0, 0xFF)
        } else {
            (0x38, 0x98, 0xFF)
        },
        dazzle: !is_single,
        option: 0,
    };
    kb.supports_sleep_time = true;
    kb.supports_fn_layer = !is_single;
    kb.supports_advanced_he = false;
    kb.supports_macros = false;
    kb.has_hall_effect = false;
    kb.supports_rgb_color = !is_single;
    kb.supports_keymap = !is_single;
    kb.supports_per_key_rgb = true;
    kb.max_brightness = 5;
    kb.min_speed = 1;
    kb.max_speed = 5;
    kb.rk_sleep_code = Some(1); // 5 min
    kb
}

/// Preview devices shown only when the user explicitly enters Demo Preview mode.
pub fn demo_devices() -> Vec<DeviceState> {
    vec![
        DeviceState {
            id: "demo-rk84-single".into(),
            name: "Royal Kludge RK84 (Demo)".into(),
            product_name: "RK857 Single Backlight".into(),
            vendor_id: RK_VENDOR_ID,
            product_id: 0x0057,
            protocol: "Demo",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: ConnectionKind::Wired1K,
            online: true,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: "USB-C HID".into(),
            dongle_firmware: None,
            serial: "DEMO-RK84-SINGLE".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings::default(),
            keyboard: Some(default_rk84_state(0x0057)),
            last_synced_label: "Demo mode".into(),
        },
        DeviceState {
            id: "demo-rk84-rgb".into(),
            name: "Royal Kludge RK84 RGB (Demo)".into(),
            product_name: "RK84N RGB".into(),
            vendor_id: RK_VENDOR_ID,
            product_id: 0x00C8,
            protocol: "Demo",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: ConnectionKind::Wired1K,
            online: true,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: "USB-C HID".into(),
            dongle_firmware: None,
            serial: "DEMO-RK84-RGB".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings::default(),
            keyboard: Some(default_rk84_state(0x00C8)),
            last_synced_label: "Demo mode".into(),
        },
    ]
}
