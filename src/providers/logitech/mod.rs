//! Logitech gaming mouse hardware provider (HID++ 2.0 direct USB & Lightspeed receivers).
//!
//! Supports Logitech G502 HERO, G502 Lightspeed, G502 X, G502 X Lightspeed, G502 X Plus,
//! G502 Proteus Spectrum, and G502 Proteus Core.
//!
//! Layer 1 module: zero `gpui` imports.

pub mod catalog;
pub mod driver;
pub mod protocol;
pub mod transport;

pub use catalog::{battery_life_estimate, remaining_battery_estimate};

use std::collections::HashMap;
use std::ffi::CString;

use hidapi::HidApi;

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceState, DpiStage, MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{BlockedDevice, DeviceDriver, DiscoveryResult, ProviderSpec};

use catalog::{
    LOGITECH_VID, LogitechMouseSpec, is_lightspeed_receiver_pid, spec_by_name, spec_by_wired_pid,
    spec_by_wpid,
};
use driver::LogitechMouseDriver;
use protocol::{DIRECT_USB_INDEX, LOGITECH_STAGE_COLORS};
use transport::{HIDPP_USAGE_LONG, hidpp_interface_priority, open_transport};

/// USB Vendor ID owned by Logitech (`0x046D`).
pub const VIDS: &[u16] = &[LOGITECH_VID];

pub const PROVIDER: ProviderSpec = ProviderSpec {
    id: "logitech",
    vids: VIDS,
    discover,
    demo_devices,
};

struct CandidateInterface {
    path: CString,
    pid: u16,
    product_name: String,
    serial: String,
    priority: u8,
    prefer_long: bool,
}

/// Discover all connected supported Logitech G502 wired mice and Lightspeed receiver mice.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<Box<dyn DeviceDriver>> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();

    // Group HID++ interfaces by (pid, serial-or-interface-group) and pick the highest-priority
    // HID++ collection (preferring usage_page=0xFF00, usage=0x0002 long reports).
    let mut best_by_key: HashMap<(u16, String), CandidateInterface> = HashMap::new();

    for info in api.device_list() {
        if info.vendor_id() != LOGITECH_VID {
            continue;
        }
        let pid = info.product_id();
        let is_wired_g502 = spec_by_wired_pid(pid).is_some();
        let is_receiver = is_lightspeed_receiver_pid(pid);
        if !is_wired_g502 && !is_receiver {
            continue;
        }
        let Some(priority) = hidpp_interface_priority(info) else {
            continue;
        };

        let serial = info.serial_number().unwrap_or("").trim().to_string();
        let group_key = if serial.is_empty() {
            // Multiple receivers without serial numbers still have distinct interface paths;
            // group short/long collections on the same interface_number together.
            format!("if{}", info.interface_number())
        } else {
            serial.clone()
        };
        let key = (pid, group_key);
        let cand = CandidateInterface {
            path: info.path().to_owned(),
            pid,
            product_name: info
                .product_string()
                .unwrap_or("Logitech Gaming Mouse")
                .trim()
                .to_string(),
            serial,
            priority,
            prefer_long: info.usage() == HIDPP_USAGE_LONG,
        };

        match best_by_key.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                if cand.priority > e.get().priority {
                    e.insert(cand);
                }
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(cand);
            }
        }
    }

    for cand in best_by_key.into_values() {
        if let Some(spec) = spec_by_wired_pid(cand.pid) {
            discover_wired_mouse(api, &cand, spec, &mut drivers, &mut blocked);
        } else if is_lightspeed_receiver_pid(cand.pid) {
            discover_receiver_mice(api, &cand, &mut drivers, &mut blocked);
        }
    }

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

fn discover_wired_mouse(
    api: &HidApi,
    cand: &CandidateInterface,
    spec: &'static LogitechMouseSpec,
    drivers: &mut Vec<Box<dyn DeviceDriver>>,
    blocked: &mut Vec<BlockedDevice>,
) {
    let transport = match open_transport(api, &cand.path, DIRECT_USB_INDEX, cand.prefer_long) {
        Ok(t) => t,
        Err(reason) => {
            blocked.push(BlockedDevice {
                product_name: spec.display_name.to_string(),
                vendor_id: LOGITECH_VID,
                product_id: cand.pid,
                protocol: "Logitech HID++ 2.0",
                is_permission_error: is_permission_error(&reason),
                reason,
            });
            return;
        }
    };

    match LogitechMouseDriver::new(
        transport,
        spec,
        cand.product_name.clone(),
        LOGITECH_VID,
        cand.pid,
        cand.serial.clone(),
        ConnectionKind::Wired1K,
    ) {
        Ok(drv) => drivers.push(Box::new(drv)),
        Err(reason) => {
            blocked.push(BlockedDevice {
                product_name: spec.display_name.to_string(),
                vendor_id: LOGITECH_VID,
                product_id: cand.pid,
                protocol: "Logitech HID++ 2.0",
                is_permission_error: is_permission_error(&reason),
                reason,
            });
        }
    }
}

fn discover_receiver_mice(
    api: &HidApi,
    cand: &CandidateInterface,
    drivers: &mut Vec<Box<dyn DeviceDriver>>,
    blocked: &mut Vec<BlockedDevice>,
) {
    // Probe paired receiver slots 1..=6 on a temporary handle first so we only claim supported
    // G502 wireless mice and never touch unrelated paired Logitech keyboards/headsets.
    let mut matched_slots: Vec<(u8, &'static LogitechMouseSpec, u16, String, String)> = Vec::new();
    let mut probe = match open_transport(api, &cand.path, 1, cand.prefer_long) {
        Ok(t) => t,
        Err(reason) => {
            if is_permission_error(&reason) {
                blocked.push(BlockedDevice {
                    product_name: format!("{} (Lightspeed Receiver)", cand.product_name),
                    vendor_id: LOGITECH_VID,
                    product_id: cand.pid,
                    protocol: "Logitech HID++ 2.0",
                    is_permission_error: true,
                    reason,
                });
            }
            return;
        }
    };

    for slot in 1u8..=6 {
        probe.set_device_index(slot);
        let Ok((major, _minor)) = probe.ping_protocol_version(140) else {
            continue;
        };
        if major < 2 {
            continue;
        }
        let ids = probe.read_device_ids().ok();
        let dev_name = probe.read_device_name().unwrap_or_default();

        let spec = ids
            .as_ref()
            .and_then(|i| {
                i.wpid
                    .and_then(spec_by_wpid)
                    .or_else(|| i.usb_id.and_then(spec_by_wired_pid))
            })
            .or_else(|| spec_by_name(&dev_name));

        if let Some(spec) = spec {
            let effective_pid = ids
                .as_ref()
                .and_then(|i| i.wpid)
                .or(spec.wireless_wpid)
                .unwrap_or(cand.pid);
            let serial = ids
                .as_ref()
                .map(|i| i.serial_hex())
                .filter(|s| s != "00000000")
                .unwrap_or_else(|| cand.serial.clone());
            let product_name = if dev_name.is_empty() {
                cand.product_name.clone()
            } else {
                dev_name
            };
            matched_slots.push((slot, spec, effective_pid, product_name, serial));
        }
    }
    drop(probe);

    for (slot, spec, effective_pid, product_name, serial) in matched_slots {
        let Ok(transport) = open_transport(api, &cand.path, slot, cand.prefer_long) else {
            continue;
        };
        if let Ok(drv) = LogitechMouseDriver::new(
            transport,
            spec,
            product_name,
            LOGITECH_VID,
            effective_pid,
            serial,
            ConnectionKind::Wireless1K,
        ) {
            drivers.push(Box::new(drv));
        }
    }
}

/// Optional Logitech preview mice — ONLY shown when the user explicitly enters Demo Preview mode.
pub fn demo_devices() -> Vec<DeviceState> {
    let default_g502_stages = vec![
        DpiStage::new(400, LOGITECH_STAGE_COLORS[0]),
        DpiStage::new(800, LOGITECH_STAGE_COLORS[1]),
        DpiStage::new(1600, LOGITECH_STAGE_COLORS[2]),
        DpiStage::new(3200, LOGITECH_STAGE_COLORS[3]),
        DpiStage::new(6400, LOGITECH_STAGE_COLORS[4]),
    ];

    vec![
        DeviceState {
            id: "demo-g502-x-lightspeed".into(),
            name: "Logitech G502 X Lightspeed (Demo)".into(),
            product_name: "Demo Preview Mouse".into(),
            vendor_id: LOGITECH_VID,
            product_id: 0x409F,
            protocol: "Logitech HID++ 2.0",
            category: DeviceCategory::Mouse,
            sensor: SensorKind::Hero25K,
            cid_mid: None,
            connection: ConnectionKind::Wireless1K,
            online: true,
            battery: Some(84),
            charging: false,
            voltage_mv: None,
            firmware: "24.01.B0015".into(),
            dongle_firmware: Some("42.02.B0008".into()),
            serial: "DEMO-G502X-LS".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings {
                polling_rate_hz: 1000,
                dpi_stages: default_g502_stages.clone(),
                active_dpi_index: 1,
                max_dpi_stages: 5,
                profile_index: 0,
                profile_count: 5,
                angle_snapping: false,
                sleep_enabled: true,
                sleep_secs: 300,
                ..MouseSettings::default()
            },
            keyboard: None,
            last_synced_label: "Demo mode".into(),
        },
        DeviceState {
            id: "demo-g502-hero".into(),
            name: "Logitech G502 HERO (Demo)".into(),
            product_name: "Demo Preview Mouse".into(),
            vendor_id: LOGITECH_VID,
            product_id: 0xC08B,
            protocol: "Logitech HID++ 2.0",
            category: DeviceCategory::Mouse,
            sensor: SensorKind::Hero25K,
            cid_mid: None,
            connection: ConnectionKind::Wired1K,
            online: true,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: "127.03.B0010".into(),
            dongle_firmware: None,
            serial: "DEMO-G502-HERO".into(),
            has_dpi_led: false,
            has_long_range: false,
            is_demo: true,
            settings: MouseSettings {
                polling_rate_hz: 1000,
                dpi_stages: default_g502_stages,
                active_dpi_index: 2,
                max_dpi_stages: 5,
                profile_index: 0,
                profile_count: 5,
                angle_snapping: false,
                sleep_enabled: false,
                sleep_secs: 300,
                ..MouseSettings::default()
            },
            keyboard: None,
            last_synced_label: "Demo mode".into(),
        },
    ]
}
