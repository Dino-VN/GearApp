//! Logitech G502 mouse model catalog, Lightspeed receiver PID table, and battery
//! endurance lookup.
//!
//! Layer 1 module: zero `hidapi` or `gpui` imports.

use crate::device::{BatteryLifeEstimate, DeviceState, RemainingBatteryEstimate, SensorKind};

/// Logitech USB Vendor ID (`0x046D`).
pub const LOGITECH_VID: u16 = 0x046D;

/// Logitech Lightspeed USB receiver PIDs used by G502 Lightspeed / G502 X wireless mice.
pub const LIGHTSPEED_RECEIVER_PIDS: &[u16] = &[
    0xC539, // Lightspeed Receiver (G502 Lightspeed, G Pro, G903, ...)
    0xC53A, // Powerplay Receiver
    0xC53D, // Lightspeed Receiver 1.1
    0xC53F, // Lightspeed Receiver (G305 / variants)
    0xC541, // Lightspeed Receiver
    0xC545, // Lightspeed Receiver
    0xC547, // Lightspeed Receiver 1.2 (G502 X Lightspeed / G502 X Plus / Pro X)
    0xC54D, // Lightspeed Receiver (newer revision)
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogitechMouseSpec {
    pub display_name: &'static str,
    pub wired_pid: u16,
    pub wireless_wpid: Option<u16>,
    pub sensor: SensorKind,
    pub is_wireless_capable: bool,
    /// `0x8100` `getCurrentProfile` returns 1-indexed profile on most G502 models.
    pub index_offset_quirk: bool,
    /// G502 X Plus custom animation flag in onboard profile byte `252`.
    pub is_g502x_plus: bool,
    pub default_profiles: u8,
    /// Full-charge wireless endurance `(min_h, max_h)` at 1000 Hz.
    pub battery_hours_1k: Option<(u16, u16)>,
}

pub const LOGITECH_MICE: &[LogitechMouseSpec] = &[
    LogitechMouseSpec {
        display_name: "Logitech G502 X",
        wired_pid: 0xC099,
        wireless_wpid: None,
        sensor: SensorKind::Hero25K,
        is_wireless_capable: false,
        index_offset_quirk: true,
        is_g502x_plus: false,
        default_profiles: 5,
        battery_hours_1k: None,
    },
    LogitechMouseSpec {
        display_name: "Logitech G502 X Lightspeed",
        wired_pid: 0xC098,
        wireless_wpid: Some(0x409F),
        sensor: SensorKind::Hero25K,
        is_wireless_capable: true,
        index_offset_quirk: true,
        is_g502x_plus: false,
        default_profiles: 5,
        battery_hours_1k: Some((130, 140)),
    },
    LogitechMouseSpec {
        display_name: "Logitech G502 X Plus",
        wired_pid: 0xC095,
        wireless_wpid: Some(0x4099),
        sensor: SensorKind::Hero25K,
        is_wireless_capable: true,
        index_offset_quirk: true,
        is_g502x_plus: true,
        default_profiles: 5,
        battery_hours_1k: Some((37, 130)),
    },
    LogitechMouseSpec {
        display_name: "Logitech G502 HERO",
        wired_pid: 0xC08B,
        wireless_wpid: None,
        sensor: SensorKind::Hero25K,
        is_wireless_capable: false,
        index_offset_quirk: true,
        is_g502x_plus: false,
        default_profiles: 5,
        battery_hours_1k: None,
    },
    LogitechMouseSpec {
        display_name: "Logitech G502 Lightspeed",
        wired_pid: 0xC08D,
        wireless_wpid: Some(0x407F),
        sensor: SensorKind::Hero25K,
        is_wireless_capable: true,
        index_offset_quirk: true,
        is_g502x_plus: false,
        default_profiles: 5,
        battery_hours_1k: Some((48, 60)),
    },
    LogitechMouseSpec {
        display_name: "Logitech G502 Proteus Spectrum",
        wired_pid: 0xC332,
        wireless_wpid: None,
        sensor: SensorKind::Pmw3366,
        is_wireless_capable: false,
        index_offset_quirk: true,
        is_g502x_plus: false,
        default_profiles: 3,
        battery_hours_1k: None,
    },
    LogitechMouseSpec {
        display_name: "Logitech G502 Proteus Core",
        wired_pid: 0xC07D,
        wireless_wpid: None,
        sensor: SensorKind::Pmw3366,
        is_wireless_capable: false,
        index_offset_quirk: false,
        is_g502x_plus: false,
        default_profiles: 3,
        battery_hours_1k: None,
    },
];

pub fn is_lightspeed_receiver_pid(pid: u16) -> bool {
    LIGHTSPEED_RECEIVER_PIDS.contains(&pid)
}

pub fn spec_by_wired_pid(pid: u16) -> Option<&'static LogitechMouseSpec> {
    LOGITECH_MICE.iter().find(|spec| spec.wired_pid == pid)
}

pub fn spec_by_wpid(wpid: u16) -> Option<&'static LogitechMouseSpec> {
    LOGITECH_MICE
        .iter()
        .find(|spec| spec.wireless_wpid == Some(wpid))
}

pub fn spec_by_name(raw_name: &str) -> Option<&'static LogitechMouseSpec> {
    let lower = raw_name.to_ascii_lowercase();
    let compact: String = lower
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if !compact.contains("g502") {
        return None;
    }
    if compact.contains("g502xplus")
        || lower.contains("g502 x+")
        || lower.contains("g502x+")
    {
        return spec_by_wired_pid(0xC095);
    }
    if compact.contains("g502xlightspeed") {
        return spec_by_wired_pid(0xC098);
    }
    if compact.contains("g502x") {
        return spec_by_wired_pid(0xC099);
    }
    if lower.contains("lightspeed") {
        return spec_by_wired_pid(0xC08D);
    }
    if lower.contains("proteus spectrum") {
        return spec_by_wired_pid(0xC332);
    }
    if lower.contains("proteus core") {
        return spec_by_wired_pid(0xC07D);
    }
    if lower.contains("hero") {
        return spec_by_wired_pid(0xC08B);
    }
    // Some HID++ firmwares expose only the family name. Prefer the current
    // HERO profile as the safe name-only fallback; an explicit USB/WPID match
    // above always wins for older Proteus hardware.
    spec_by_wired_pid(0xC08B)
}

/// Look up full-charge battery life endurance estimate for a Logitech wireless mouse.
pub fn battery_life_estimate(dev: &DeviceState) -> Option<BatteryLifeEstimate> {
    if !dev.is_logitech() {
        return None;
    }
    let spec = spec_by_wired_pid(dev.product_id)
        .or_else(|| spec_by_wpid(dev.product_id))
        .or_else(|| spec_by_name(&dev.name))?;
    let (min_h, max_h) = spec.battery_hours_1k?;
    Some(BatteryLifeEstimate {
        headline_min_h: min_h,
        headline_max_h: max_h,
        rate_1k: Some((min_h, max_h)),
        rate_8k: None,
        bar_ratio: Some(1.0),
        is_long_battery_firmware: false,
    })
}

/// Compute remaining wireless battery runtime for a Logitech mouse at its current charge %.
pub fn remaining_battery_estimate(dev: &DeviceState) -> Option<RemainingBatteryEstimate> {
    let est = battery_life_estimate(dev)?;
    let pct = dev.battery?;
    Some(est.estimate_remaining(pct, dev.settings.polling_rate_hz))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_all_g502_models_by_pid_wpid_and_name() {
        assert_eq!(
            spec_by_wired_pid(0xC08B).unwrap().display_name,
            "Logitech G502 HERO"
        );
        assert_eq!(
            spec_by_wired_pid(0xC08D).unwrap().display_name,
            "Logitech G502 Lightspeed"
        );
        assert_eq!(
            spec_by_wpid(0x407F).unwrap().display_name,
            "Logitech G502 Lightspeed"
        );
        assert_eq!(
            spec_by_wired_pid(0xC099).unwrap().display_name,
            "Logitech G502 X"
        );
        assert_eq!(
            spec_by_wired_pid(0xC098).unwrap().display_name,
            "Logitech G502 X Lightspeed"
        );
        assert_eq!(
            spec_by_wpid(0x409F).unwrap().display_name,
            "Logitech G502 X Lightspeed"
        );
        assert_eq!(
            spec_by_wired_pid(0xC095).unwrap().display_name,
            "Logitech G502 X Plus"
        );
        assert_eq!(
            spec_by_wpid(0x4099).unwrap().display_name,
            "Logitech G502 X Plus"
        );
        assert_eq!(
            spec_by_name("G502 X LIGHTSPEED Wireless Gaming Mouse")
                .unwrap()
                .wired_pid,
            0xC098
        );
        assert_eq!(spec_by_name("Logitech G502-X").unwrap().wired_pid, 0xC099);
        assert_eq!(
            spec_by_name("G502_X PLUS LIGHTSPEED").unwrap().wired_pid,
            0xC095
        );
        assert_eq!(spec_by_name("G502 X+").unwrap().wired_pid, 0xC095);
        assert_eq!(
            spec_by_name("G502 HERO Gaming Mouse").unwrap().wired_pid,
            0xC08B
        );
        assert_eq!(spec_by_name("Logitech G502").unwrap().wired_pid, 0xC08B);
        assert!(spec_by_name("MX Master 3S").is_none());
    }

    #[test]
    fn recognizes_lightspeed_receiver_pids() {
        assert!(is_lightspeed_receiver_pid(0xC539));
        assert!(is_lightspeed_receiver_pid(0xC547));
        assert!(!is_lightspeed_receiver_pid(0xC08B));
    }
}
