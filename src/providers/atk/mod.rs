//! ATK / VXE / MAD R mouse hardware provider (COMPX + BitMouse/NearLink HID protocols).
//!
//! Layer 1 module: depends only on `crate::device`, `crate::providers`, `hidapi`, and `serde`.
//! Zero `gpui` or UI imports.

pub mod bitmouse;
pub mod catalog;
pub mod compx;
pub mod endurance;

#[allow(unused_imports)]
pub use endurance::{battery_life_estimate, remaining_battery_estimate};

use hidapi::HidApi;

use crate::device::{ConnectionKind, DeviceCategory, DeviceState, MouseSettings, SensorKind};
use crate::providers::hid::retain_unopened_blocked;
use crate::providers::{DiscoveryResult, ProviderSpec};

/// USB Vendor IDs owned by ATK / VXE / COMPX / BitMouse mice.
pub const VIDS: &[u16] = &[0x373B, 0x3554];

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "atk",
    vids: VIDS,
    discover,
    demo_devices,
};

/// Decode the ATK COMPX / BitMouse `deviceType` byte into a domain [`ConnectionKind`].
pub(super) fn connection_from_compx_device_type(code: u8) -> ConnectionKind {
    match code {
        0 => ConnectionKind::Wireless1K,
        1 => ConnectionKind::Wireless4K,
        2 => ConnectionKind::Wired1K,
        3 => ConnectionKind::Wired8K,
        4 => ConnectionKind::Wireless2K,
        5 => ConnectionKind::Wireless8K,
        6 => ConnectionKind::Wired2K,
        7 => ConnectionKind::Wired4K,
        8 => ConnectionKind::NearLink,
        _ => ConnectionKind::Wireless1K,
    }
}

/// Discover all connected ATK / VXE / MAD R mice across both COMPX and BitMouse HID protocols.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let compx_res = compx::discover(api);
    let bitmouse_res = bitmouse::discover(api);

    let mut drivers = compx_res.drivers;
    drivers.extend(bitmouse_res.drivers);

    let mut blocked = compx_res.blocked;
    blocked.extend(bitmouse_res.blocked);

    let opened_vid_pids: Vec<(u16, u16)> = drivers
        .iter()
        .map(|d| {
            let st = d.state();
            (st.vendor_id, st.product_id)
        })
        .collect();
    retain_unopened_blocked(&mut blocked, &opened_vid_pids);

    DiscoveryResult { drivers, blocked }
}

/// Optional ATK mouse preview devices — ONLY shown when the user explicitly enters Demo Preview mode.
pub fn demo_devices() -> Vec<DeviceState> {
    vec![
        DeviceState {
            id: "demo-f1-ultimate".into(),
            name: "ATK F1 Ultimate 2.0 (Demo)".into(),
            product_name: "Demo Preview Mouse".into(),
            vendor_id: 0x373B,
            product_id: 0x11E4,
            protocol: "Demo",
            category: DeviceCategory::Mouse,
            sensor: SensorKind::Paw3950Ultra,
            cid_mid: Some((1, 8)),
            connection: ConnectionKind::Wireless8K,
            online: true,
            battery: Some(86),
            charging: false,
            voltage_mv: Some(4080),
            firmware: "1.27".into(),
            dongle_firmware: Some("1.08".into()),
            serial: "DEMO-01.08.00.01".into(),
            has_dpi_led: false,
            has_long_range: true,
            is_demo: true,
            settings: MouseSettings {
                polling_rate_hz: 4000,
                lod_level: 4,
                ..MouseSettings::default()
            },
            keyboard: None,
            last_synced_label: "Demo mode".into(),
        },
        DeviceState {
            id: "demo-z1-pro".into(),
            name: "ATK Z1 Pro (Demo)".into(),
            product_name: "Demo Preview Mouse".into(),
            vendor_id: 0x373B,
            product_id: 0x1055,
            protocol: "Demo",
            category: DeviceCategory::Mouse,
            sensor: SensorKind::Paw3950,
            cid_mid: Some((2, 40)),
            connection: ConnectionKind::Wired8K,
            online: true,
            battery: Some(100),
            charging: true,
            voltage_mv: Some(4200),
            firmware: "1.14".into(),
            dongle_firmware: None,
            serial: "DEMO-02.28.00.02".into(),
            has_dpi_led: true,
            has_long_range: true,
            is_demo: true,
            settings: MouseSettings {
                polling_rate_hz: 1000,
                active_dpi_index: 2,
                lod_level: 1,
                ..MouseSettings::default()
            },
            keyboard: None,
            last_synced_label: "Demo mode".into(),
        },
    ]
}
