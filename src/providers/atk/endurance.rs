//! ATK Hub v3 mouse battery endurance tables and runtime estimation.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::device::{BatteryLifeEstimate, DeviceState, RemainingBatteryEstimate};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[allow(dead_code)]
struct EnduranceRange {
    #[serde(rename = "min1k")]
    min_1k: Option<u16>,
    #[serde(rename = "max1k")]
    max_1k: u16,
    #[serde(rename = "min8k")]
    min_8k: u16,
    #[serde(rename = "max8k")]
    max_8k: Option<u16>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct EnduranceEntry {
    #[serde(rename = "lowPerformance")]
    low_performance: EnduranceRange,
    #[serde(rename = "highPerformance")]
    high_performance: EnduranceRange,
    corded: EnduranceRange,
    #[serde(rename = "longBatterylife")]
    long_battery_life: Option<EnduranceRange>,
}

const ENDURANCE_JSON: &str = include_str!("../../../assets/endurance.json");

type EnduranceTable = HashMap<String, HashMap<String, EnduranceEntry>>;

fn endurance_table() -> &'static EnduranceTable {
    static TABLE: OnceLock<EnduranceTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str(ENDURANCE_JSON).expect("embedded assets/endurance.json must be valid")
    })
}

/// Look up ATK Hub v3 battery life estimate for a device's protocol, `(cid, mid)`, firmware, and sensor mode.
pub fn lookup_battery_life(
    protocol: &str,
    cid: u8,
    mid: u8,
    firmware: &str,
    sensor_mode: u8,
) -> Option<BatteryLifeEstimate> {
    let provider = if protocol.contains("BitMouse") || protocol.contains("NearLink") {
        "11"
    } else {
        "3"
    };
    let key = format!("{cid},{mid}");
    let entry = endurance_table().get(provider)?.get(&key)?;

    if let Some(lb) = entry.long_battery_life
        && firmware.split('.').next() == Some("1")
    {
        return Some(BatteryLifeEstimate {
            headline_min_h: lb.min_8k,
            headline_max_h: lb.max_1k,
            rate_1k: None,
            rate_8k: None,
            bar_ratio: None,
            is_long_battery_firmware: true,
        });
    }

    let mode = match sensor_mode {
        0 => entry.low_performance,
        1 => entry.high_performance,
        _ => entry.corded,
    };
    let rate_1k = mode.min_1k.map(|min| (min, mode.max_1k));
    let rate_8k = if mode.min_1k.is_some() {
        mode.max_8k.map(|max| (mode.min_8k, max))
    } else {
        None
    };

    Some(BatteryLifeEstimate {
        headline_min_h: mode.min_8k,
        headline_max_h: mode.max_1k,
        rate_1k,
        rate_8k,
        bar_ratio: Some((3.0 - sensor_mode.min(2) as f32) / 3.0),
        is_long_battery_firmware: false,
    })
}

/// Look up full-charge battery life endurance estimate for an ATK mouse [`DeviceState`].
pub fn battery_life_estimate(dev: &DeviceState) -> Option<BatteryLifeEstimate> {
    let (cid, mid) = dev.cid_mid?;
    lookup_battery_life(
        dev.protocol,
        cid,
        mid,
        &dev.firmware,
        dev.settings.sensor_mode,
    )
}

/// Compute remaining battery runtime for an ATK mouse [`DeviceState`] at its current charge & polling rate.
#[allow(dead_code)]
pub fn remaining_battery_estimate(dev: &DeviceState) -> Option<RemainingBatteryEstimate> {
    let est = battery_life_estimate(dev)?;
    let pct = dev.battery?;
    Some(est.estimate_remaining(pct, dev.settings.polling_rate_hz))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endurance_lookup_matches_atk_hub_v3() {
        // COMPX 1,8 (ATK F1 Ultimate 2.0): firmware "1.27" activates longBatterylife
        let f1_v2_fw1 = lookup_battery_life("ATK COMPX HID", 1, 8, "1.27", 0).expect("1,8");
        assert!(f1_v2_fw1.is_long_battery_firmware);
        assert_eq!(f1_v2_fw1.headline_min_h, 260);
        assert_eq!(f1_v2_fw1.headline_max_h, 300);
        assert_eq!(f1_v2_fw1.rate_1k, None);
        assert_eq!(f1_v2_fw1.rate_8k, None);
        assert_eq!(f1_v2_fw1.bar_ratio, None);

        // COMPX 1,8 with firmware "2.00": standard mode uses lowPerformance
        let f1_v2_fw2 = lookup_battery_life("ATK COMPX HID", 1, 8, "2.00", 0).expect("1,8 fw2");
        assert!(!f1_v2_fw2.is_long_battery_firmware);
        assert_eq!(f1_v2_fw2.headline_min_h, 24);
        assert_eq!(f1_v2_fw2.headline_max_h, 250);
        assert_eq!(f1_v2_fw2.rate_1k, Some((200, 250)));
        assert_eq!(f1_v2_fw2.rate_8k, Some((24, 30)));
        assert_eq!(f1_v2_fw2.bar_ratio, Some(1.0));

        // Demo protocol maps to provider "3" as well.
        let demo_f1 = lookup_battery_life("Demo", 1, 8, "2.00", 1).expect("demo 1,8");
        assert_eq!(demo_f1.headline_min_h, 23);
        assert_eq!(demo_f1.headline_max_h, 238);
        assert_eq!(demo_f1.rate_1k, Some((190, 238)));
        assert_eq!(demo_f1.rate_8k, Some((23, 29)));
        assert!((demo_f1.bar_ratio.unwrap() - (2.0 / 3.0)).abs() < 1e-6);

        // COMPX 1,32 (ATK X1 Ultra Max 2.0): corded mode on fw 2.x
        let x1_max = lookup_battery_life("ATK COMPX HID", 1, 32, "2.10", 2).expect("1,32");
        assert!(!x1_max.is_long_battery_firmware);
        assert_eq!(x1_max.headline_min_h, 64);
        assert_eq!(x1_max.headline_max_h, 130);
        assert_eq!(x1_max.rate_1k, Some((103, 130)));
        assert_eq!(x1_max.rate_8k, Some((64, 80)));
        assert!((x1_max.bar_ratio.unwrap() - (1.0 / 3.0)).abs() < 1e-6);

        // COMPX 1,32 with firmware "1.05" activates longBatterylife
        let x1_fw1 = lookup_battery_life("ATK COMPX HID", 1, 32, "1.05", 0).expect("1,32 fw1");
        assert!(x1_fw1.is_long_battery_firmware);
        assert_eq!(x1_fw1.headline_min_h, 700);
        assert_eq!(x1_fw1.headline_max_h, 800);

        // COMPX 2,42 (ATK F1 Ultimate): no min1k/max8k fields
        let f1_v1 = lookup_battery_life("ATK COMPX HID", 2, 42, "1.12", 1).expect("2,42");
        assert!(!f1_v1.is_long_battery_firmware);
        assert_eq!(f1_v1.headline_min_h, 13);
        assert_eq!(f1_v1.headline_max_h, 50);
        assert_eq!(f1_v1.rate_1k, None);
        assert_eq!(f1_v1.rate_8k, None);

        // BITMOUSE 1,9 (provider "11")
        let bm = lookup_battery_life("ATK BitMouse HID", 1, 9, "1.0.4", 0).expect("bm 1,9");
        assert!(!bm.is_long_battery_firmware);
        assert_eq!(bm.headline_min_h, 65);
        assert_eq!(bm.headline_max_h, 800);
        assert_eq!(bm.rate_1k, Some((640, 800)));
        assert_eq!(bm.rate_8k, Some((65, 80)));
        assert_eq!(bm.bar_ratio, Some(1.0));

        // Unknown model returns None
        assert_eq!(
            lookup_battery_life("ATK COMPX HID", 99, 99, "1.00", 0),
            None
        );
    }

    #[test]
    fn remaining_battery_estimate_scales_with_polling_and_charge() {
        let est = lookup_battery_life("ATK COMPX HID", 1, 8, "2.00", 0).expect("1,8 fw2");
        let rem_1k_100 = est.estimate_remaining(100, 1000);
        let rem_4k_100 = est.estimate_remaining(100, 4000);
        let rem_8k_100 = est.estimate_remaining(100, 8000);
        let rem_4k_50 = est.estimate_remaining(50, 4000);

        // Higher polling rate draws more power -> shorter runtime.
        assert!(rem_1k_100.mid_hours() > rem_4k_100.mid_hours());
        assert!(rem_4k_100.mid_hours() > rem_8k_100.mid_hours());
        // 50% battery is exactly half the 100% remaining time at the same polling rate.
        assert!((rem_4k_50.mid_hours() - rem_4k_100.mid_hours() * 0.5).abs() < 1e-3);
        assert_eq!(est.estimate_remaining(0, 1000).mid_hours(), 0.0);
    }
}
