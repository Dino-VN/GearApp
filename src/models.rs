//! ATK / VXE / MAD R mouse model catalog and per-sensor DPI encoding.
//!
//! Extracted from the ATK Hub v3 COMPX device definitions so connected dongles
//! and wired mice resolve to their exact model name, sensor, and DPI math.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LodMode {
    None,
    TwoStep,
    ThreeStep,
    ElevenStep,
}

impl LodMode {
    /// Returns `(proto_value, tenths_mm)` pairs ordered in ascending height.
    #[allow(dead_code)]
    pub fn ordered_levels(self) -> &'static [(u8, u16)] {
        match self {
            Self::ElevenStep => &[
                (1, 7),
                (2, 8),
                (3, 9),
                (4, 10),
                (5, 11),
                (6, 12),
                (7, 13),
                (8, 14),
                (9, 15),
                (10, 16),
                (11, 17),
            ],
            Self::ThreeStep => &[(3, 7), (1, 10), (2, 20)],
            Self::TwoStep => &[(1, 10), (2, 20)],
            Self::None => &[],
        }
    }

    pub fn max_level(self) -> u8 {
        match self {
            Self::ElevenStep => 11,
            Self::ThreeStep => 3,
            Self::TwoStep => 2,
            Self::None => 0,
        }
    }

    #[allow(dead_code)]
    pub fn tenths_mm_for(self, proto_level: u8) -> Option<u16> {
        self.ordered_levels()
            .iter()
            .find(|&&(p, _)| p == proto_level)
            .map(|&(_, tenths)| tenths)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorKind {
    Paw3955Master,
    Paw3950Ultra,
    Paw3950,
    Paw3950Dm,
    Paw3395Ultra,
    Paw3395,
    Paw3395Se,
    Paw3315,
    Paw3311,
    #[allow(dead_code)]
    Paw3320,
    Core26K,
}

impl SensorKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Paw3955Master => "PAW3955 Master",
            Self::Paw3950Ultra => "PAW3950 Ultra",
            Self::Paw3950 => "PAW3950",
            Self::Paw3950Dm => "PAW3950 DM",
            Self::Paw3395Ultra => "PAW3395 Ultra",
            Self::Paw3395 => "PAW3395",
            Self::Paw3395Se => "PAW3395 SE",
            Self::Paw3315 => "PAW3315",
            Self::Paw3311 => "PAW3311",
            Self::Paw3320 => "PAW3320",
            Self::Core26K => "Core 26K",
        }
    }

    pub fn max_dpi(self) -> u32 {
        match self {
            Self::Paw3955Master => 45_000,
            Self::Paw3950Ultra => 42_000,
            Self::Paw3950 | Self::Paw3950Dm => 30_000,
            Self::Paw3395Ultra | Self::Paw3395 | Self::Core26K => 26_000,
            Self::Paw3395Se | Self::Paw3311 => 18_000,
            Self::Paw3315 => 16_000,
            Self::Paw3320 => 10_000,
        }
    }

    pub fn min_dpi(self) -> u32 {
        match self {
            Self::Paw3950Ultra | Self::Paw3955Master => 50,
            _ => 50,
        }
    }

    pub fn is_paw3955_master(self) -> bool {
        matches!(self, Self::Paw3955Master)
    }

    pub fn lod_mode(self) -> LodMode {
        match self {
            Self::Paw3950Ultra | Self::Paw3955Master => LodMode::ElevenStep,
            Self::Paw3950 | Self::Paw3950Dm => LodMode::ThreeStep,
            Self::Paw3395Se | Self::Core26K | Self::Paw3395 | Self::Paw3395Ultra => {
                LodMode::TwoStep
            }
            Self::Paw3311 | Self::Paw3315 | Self::Paw3320 => LodMode::None,
        }
    }

    /// Decode a classic 3-byte EEPROM DPI triplet `(x_raw, y_raw, dpi_ex)` into logical `(x, y)` DPI.
    pub fn decode_classic_dpi(self, x_raw: u8, y_raw: u8, dpi_ex: u8) -> (u32, u32) {
        match self {
            Self::Paw3950Ultra => {
                let x_hi = ((dpi_ex & 12) >> 2) as u32;
                let y_hi = ((dpi_ex & 192) >> 6) as u32;
                let x_val = (x_raw as u32) | (x_hi << 8);
                let y_val = (y_raw as u32) | (y_hi << 8);
                let mut x = if (dpi_ex & 2) != 0 { x_val * 50 + 10_050 } else { (x_val + 1) * 10 };
                let mut y = if (dpi_ex & 32) != 0 { y_val * 50 + 10_050 } else { (y_val + 1) * 10 };
                if (dpi_ex & 1) != 0 { x *= 2; }
                if (dpi_ex & 16) != 0 { y *= 2; }
                (x, y)
            }
            Self::Core26K => {
                let x_hi = ((dpi_ex & 12) >> 2) as u32;
                let y_hi = ((dpi_ex & 192) >> 6) as u32;
                let x_step = if (dpi_ex & 2) != 0 { 100 } else { 50 };
                let y_step = if (dpi_ex & 32) != 0 { 100 } else { 50 };
                let x = (((x_raw as u32) | (x_hi << 8)) + 1) * x_step * if (dpi_ex & 1) != 0 { 2 } else { 1 };
                let y = (((y_raw as u32) | (y_hi << 8)) + 1) * y_step * if (dpi_ex & 16) != 0 { 2 } else { 1 };
                (x, y)
            }
            Self::Paw3950 | Self::Paw3950Dm | Self::Paw3395Ultra | Self::Paw3395 => {
                let x_hi = ((dpi_ex & 12) >> 2) as u32;
                let y_hi = ((dpi_ex & 192) >> 6) as u32;
                let mut x = (((x_raw as u32) | (x_hi << 8)) + 1) * 50;
                let mut y = (((y_raw as u32) | (y_hi << 8)) + 1) * 50;
                if (dpi_ex & 1) != 0 { x *= 2; }
                if (dpi_ex & 16) != 0 { y *= 2; }
                (x, y)
            }
            Self::Paw3315 => decode_table_dpi(PAW3315_TABLE, x_raw, y_raw, dpi_ex, 16_000),
            Self::Paw3395Se | Self::Paw3311 => decode_table_dpi(PAW3395SE_TABLE, x_raw, y_raw, dpi_ex, 18_000),
            Self::Paw3320 => {
                let x = (((39 * x_raw as u32) + 100) / 200) * 200;
                let y = (((38 * y_raw as u32) + 100) / 200) * 200;
                (x.max(200), y.max(200))
            }
            Self::Paw3955Master => (x_raw as u32, y_raw as u32),
        }
    }

    /// Encode logical `(x, y)` DPI into a classic 3-byte EEPROM DPI triplet `(x_raw, y_raw, dpi_ex)`.
    pub fn encode_classic_dpi(self, x_dpi: u32, y_dpi: u32) -> (u8, u8, u8) {
        let x = x_dpi.clamp(self.min_dpi(), self.max_dpi());
        let y = y_dpi.clamp(self.min_dpi(), self.max_dpi());
        match self {
            Self::Paw3950Ultra => {
                let x_over = x > 10_000;
                let y_over = y > 10_000;
                let calc = |v: u32, over: bool| -> u32 {
                    if over {
                        if v <= 30_000 { (v.saturating_sub(10_050)) / 50 } else { ((v / 2).saturating_sub(10_050)) / 50 }
                    } else {
                        (v / 10).saturating_sub(1)
                    }
                };
                let xs = calc(x, x_over);
                let ys = calc(y, y_over);
                let mut ex = (((ys >> 8) & 3) << 6) as u8 | (((xs >> 8) & 3) << 2) as u8;
                if x_over {
                    ex |= 2;
                    if x > 30_000 { ex |= 1; }
                }
                if y_over {
                    ex |= 32;
                    if y > 30_000 { ex |= 16; }
                }
                ((xs & 0xFF) as u8, (ys & 0xFF) as u8, ex)
            }
            Self::Core26K => {
                let xs = (x / 50).saturating_sub(1);
                let ys = (y / 50).saturating_sub(1);
                let ex = (((xs >> 8) & 3) << 2) as u8 | (((ys >> 8) & 3) << 6) as u8;
                ((xs & 0xFF) as u8, (ys & 0xFF) as u8, ex)
            }
            Self::Paw3950 | Self::Paw3950Dm | Self::Paw3395Ultra | Self::Paw3395 => {
                let x_step = if x <= 30_000 { 50 } else { 100 };
                let y_step = if y <= 30_000 { 50 } else { 100 };
                let mut flags = 0u8;
                if x > 30_000 { flags |= 1; }
                if y > 30_000 { flags |= 16; }
                let xs = (x / x_step).saturating_sub(1);
                let ys = (y / y_step).saturating_sub(1);
                let ex = (((ys >> 8) & 3) << 6) as u8 | (((xs >> 8) & 3) << 2) as u8 | flags;
                ((xs & 0xFF) as u8, (ys & 0xFF) as u8, ex)
            }
            Self::Paw3315 => encode_table_dpi(PAW3315_TABLE, x, y),
            Self::Paw3395Se | Self::Paw3311 => encode_table_dpi(PAW3395SE_TABLE, x, y),
            Self::Paw3320 => (((x + 19) / 39).min(255) as u8, ((y + 19) / 38).min(255) as u8, 0),
            Self::Paw3955Master => ((x & 0xFF) as u8, (y & 0xFF) as u8, 0),
        }
    }
}

fn decode_table_dpi(table: &[(u8, u16, bool)], x_raw: u8, y_raw: u8, dpi_ex: u8, fallback: u32) -> (u32, u32) {
    let x_double = (dpi_ex & 0x02) != 0;
    let y_double = (dpi_ex & 0x20) != 0;
    let lookup = |raw: u8, dbl: bool| -> u32 {
        table.iter().find(|(h, _, _)| *h == raw).map(|(_, t, can_dbl)| {
            if dbl && *can_dbl { (*t as u32) * 2 } else { *t as u32 }
        }).unwrap_or(fallback)
    };
    (lookup(x_raw, x_double), lookup(y_raw, y_double))
}

fn encode_table_dpi(table: &[(u8, u16, bool)], x_dpi: u32, y_dpi: u32) -> (u8, u8, u8) {
    let mut x = ((x_dpi + 25) / 50) * 50;
    let mut y = ((y_dpi + 25) / 50) * 50;
    if x > 10_000 && !x.is_multiple_of(100) {
        x += 50;
    }
    if y > 10_000 && !y.is_multiple_of(100) {
        y += 50;
    }
    let find_hex = |val: u32| -> u8 {
        table.iter().find(|(_, t, d)| *t as u32 == val || (*d && (*t as u32) * 2 == val))
            .or_else(|| table.iter().min_by_key(|(_, t, d)| {
                let v = if val > 10_000 && *d { (*t as u32) * 2 } else { *t as u32 };
                v.abs_diff(val)
            }))
            .map(|(h, _, _)| *h)
            .unwrap_or(19)
    };
    let mut ex = 0u8;
    if x > 10_000 { ex |= 0x02; }
    if y > 10_000 { ex |= 0x20; }
    (find_hex(x), find_hex(y), ex)
}

#[derive(Clone, Copy, Debug)]
pub struct ModelSpec {
    pub cid: u8,
    pub mid: u8,
    pub name: &'static str,
    pub sensor: SensorKind,
}

pub fn lookup_compx_model(cid: u8, mid: u8) -> Option<&'static ModelSpec> {
    COMPX_MODELS.iter().find(|m| m.cid == cid && m.mid == mid)
}

/// Whether a COMPX mouse model has a configurable DPI indicator LED (`DpiRgb` in ATK Hub v3).
pub fn compx_has_dpi_led(cid: u8, mid: u8) -> bool {
    !matches!(
        (cid, mid),
        (1, 3 | 4 | 5 | 6 | 7 | 8 | 12 | 13 | 15 | 21 | 27 | 28 | 31 | 33 | 37 | 38 | 39 | 40
            | 47 | 52 | 53 | 54 | 55 | 58 | 59 | 60 | 62 | 63 | 64 | 66 | 71 | 75 | 80 | 84 | 85
            | 88 | 90 | 91 | 92 | 94)
            | (2, 42 | 45 | 50 | 83 | 84 | 85 | 87 | 88 | 99 | 108 | 115 | 120 | 129 | 134 | 135)
    )
}

/// Whether a BITMOUSE (NearLink / NK) mouse model has a configurable DPI indicator LED (`DpiRgb` in ATK Hub v3).
pub fn bitmouse_has_dpi_led(cid: u8, mid: u32) -> bool {
    matches!(
        (cid, mid),
        (2, 8 | 9 | 16 | 17 | 18 | 19 | 20 | 22 | 23 | 25 | 28 | 31 | 44 | 47 | 50)
    )
}

/// Whether a COMPX mouse model supports Ultra Long Range Mode (`FarDistanceMode` in ATK Hub v3).
pub fn compx_has_long_range(cid: u8, mid: u8) -> bool {
    !matches!(
        (cid, mid),
        (
            2,
            57 | 67
                | 72
                | 73
                | 76
                | 77
                | 78
                | 79
                | 83
                | 84
                | 88
                | 89
                | 92
                | 93
                | 94
                | 95
                | 96
                | 97
                | 98
                | 117
                | 124
                | 130
                | 132
        )
    )
}

/// Whether a BITMOUSE (NearLink / NK) mouse model supports Ultra Long Range Mode (`FarDistance` in ATK Hub v3).
pub fn bitmouse_has_long_range(cid: u8, mid: u32) -> bool {
    matches!((cid, mid), (1, m) if m != 27 && m != 28)
        || matches!((cid, mid), (2, 36 | 37) | (5, 3) | (8, 1))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[allow(dead_code)]
pub struct EnduranceRange {
    #[serde(rename = "min1k")]
    pub min_1k: Option<u16>,
    #[serde(rename = "max1k")]
    pub max_1k: u16,
    #[serde(rename = "min8k")]
    pub min_8k: u16,
    #[serde(rename = "max8k")]
    pub max_8k: Option<u16>,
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

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub struct BatteryLifeEstimate {
    pub headline_min_h: u16,
    pub headline_max_h: u16,
    pub rate_1k: Option<(u16, u16)>,
    pub rate_8k: Option<(u16, u16)>,
    /// Progress ratio 0.0..=1.0 (e.g. 1.0 Standard, 0.67 Competitive, 0.33 Max), or None in long-battery-life-only mode.
    pub bar_ratio: Option<f32>,
    pub is_long_battery_firmware: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub struct RemainingBatteryEstimate {
    /// Estimated remaining hours `(min, max)` at the current battery % & polling rate.
    pub min_hours: f32,
    pub max_hours: f32,
    /// Full-charge (100%) estimated hours `(min, max)` at the current polling rate.
    pub full_min_hours: f32,
    pub full_max_hours: f32,
}

impl RemainingBatteryEstimate {
    /// Midpoint remaining hours for compact readouts.
    pub fn mid_hours(&self) -> f32 {
        (self.min_hours + self.max_hours) * 0.5
    }
}

impl BatteryLifeEstimate {
    /// Full-charge runtime `(min_h, max_h)` at `polling_rate_hz`, using
    /// inverse-power (harmonic) interpolation between 1K Hz and 8K Hz so
    /// intermediate rates (2K / 4K) reflect linear wireless RF power draw `P(f)`.
    pub fn full_charge_hours_for_polling(&self, polling_rate_hz: u32) -> (f32, f32) {
        let hz = polling_rate_hz.clamp(1000, 8000) as f32;
        let t = (hz - 1000.0) / 7000.0;
        let interp_harmonic = |h_1k: u16, h_8k: u16| -> f32 {
            let a = h_1k.max(1) as f32;
            let b = h_8k.max(1) as f32;
            if (a - b).abs() < 1e-3 || t <= 0.0 {
                return a;
            }
            if t >= 1.0 {
                return b;
            }
            let inv = (1.0 / a) + t * ((1.0 / b) - (1.0 / a));
            (1.0 / inv).max(0.5)
        };

        if let (Some((min_1k, max_1k)), Some((min_8k, max_8k))) = (self.rate_1k, self.rate_8k) {
            let lo = interp_harmonic(min_1k, min_8k);
            let hi = interp_harmonic(max_1k, max_8k);
            (lo.min(hi), lo.max(hi))
        } else {
            let lo = self.headline_min_h.max(1) as f32;
            let hi = self.headline_max_h.max(self.headline_min_h.max(1)) as f32;
            if t <= 0.0 || (hi - lo).abs() < 1e-3 {
                (lo, hi)
            } else {
                let mid = interp_harmonic(self.headline_max_h, self.headline_min_h);
                let half_band = ((hi - lo) * 0.12).min(mid * 0.15);
                ((mid - half_band).max(lo), (mid + half_band).min(hi))
            }
        }
    }

    /// Estimate remaining runtime at the current `battery_pct` (`0..=100`) and `polling_rate_hz`.
    pub fn estimate_remaining(
        &self,
        battery_pct: u8,
        polling_rate_hz: u32,
    ) -> RemainingBatteryEstimate {
        let frac = (battery_pct.min(100) as f32) / 100.0;
        let (full_min, full_max) = self.full_charge_hours_for_polling(polling_rate_hz);
        RemainingBatteryEstimate {
            min_hours: full_min * frac,
            max_hours: full_max * frac,
            full_min_hours: full_min,
            full_max_hours: full_max,
        }
    }
}

const ENDURANCE_JSON: &str = include_str!("../assets/endurance.json");

type EnduranceTable = HashMap<String, HashMap<String, EnduranceEntry>>;

fn endurance_table() -> &'static EnduranceTable {
    static TABLE: OnceLock<EnduranceTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str(ENDURANCE_JSON).expect("embedded assets/endurance.json must be valid")
    })
}

/// Look up ATK Hub v3 battery life estimate for a device's protocol, `(cid, mid)`, firmware, and sensor mode.
#[allow(dead_code)]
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

pub fn lookup_bitmouse_model(cid: u8, mid: u32) -> Option<&'static ModelSpec> {
    let mid_u8 = u8::try_from(mid).ok()?;
    BITMOUSE_MODELS
        .iter()
        .find(|m| m.cid == cid && m.mid == mid_u8)
}

pub fn lookup_bitmouse_pid(pid: u16) -> Option<(&'static str, SensorKind)> {
    match pid {
        0x11DB | 0x1264 | 0x1301 => Some(("ATK A9 Pro Max 2.0 NK", SensorKind::Paw3395Ultra)),
        0x1338 | 0x1350 => Some(("ATK A9 Pro Max 3.0 NK", SensorKind::Paw3950Ultra)),
        0x1222 => Some(("ATK A9 SE NK", SensorKind::Paw3311)),
        0x130F | 0x134D => Some(("ATK A9 SE 3.0 NK", SensorKind::Paw3315)),
        0x1223 => Some(("ATK A9 2.0 NK", SensorKind::Paw3395Se)),
        0x1305 | 0x134E => Some(("ATK A9 3.0 NK", SensorKind::Core26K)),
        0x1224 | 0x1263 | 0x1300 => Some(("ATK A9 Plus NK", SensorKind::Paw3395Ultra)),
        0x1337 | 0x134F => Some(("ATK A9 Plus 3.0 NK", SensorKind::Paw3950Ultra)),
        0x1211 => Some(("ATK A9 Ultimate 3.0", SensorKind::Paw3950Ultra)),
        0x1287 | 0x12F1 => Some(("ATK A9 Ultimate +", SensorKind::Paw3955Master)),
        0x128F => Some(("ATK A9 ULTRA MAX 2.0 +", SensorKind::Paw3950Ultra)),
        0x1268 => Some(("ATK A9 Mini", SensorKind::Paw3950Ultra)),
        0x1251 => Some(("ATK A9 Mini +", SensorKind::Paw3955Master)),
        0x1343 => Some(("ATK A9 Air", SensorKind::Paw3950Ultra)),
        0x1288 => Some(("ATK A9 Air +", SensorKind::Paw3955Master)),
        0x12D0 => Some(("ATK A9 NB ULTRA", SensorKind::Paw3950Ultra)),
        0x1314 => Some(("ATK A9 Ultimate", SensorKind::Paw3950Ultra)),
        _ => None,
    }
}

const BITMOUSE_MODELS: &[ModelSpec] = &[
    ModelSpec { cid: 1, mid: 1, name: "ATK ZERO", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 2, name: "ATK A9 Ultimate 3.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 3, name: "ATK Ghost Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 4, name: "ATK A9 Mini +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 6, name: "ATK A9 Air +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 7, name: "ATK A9 ULTRA MAX 2.0 +", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 8, name: "ATK ZERO +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 9, name: "ATK A9 Ultimate +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 10, name: "ATK PHANTOM ULTIMATE", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 12, name: "ATK X1 ULTIMATE 2.0+", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 13, name: "ATK X1 Ultra Max 2.0 + Tri-Mode", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 14, name: "ATK X1 Air+", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 15, name: "ATK A9 Ultimate +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 16, name: "ATK A9 Mini", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 17, name: "ATK F1 V3 ULTIMATE+", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 18, name: "ATK F1 V3 ULTIMATE+", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 19, name: "ATK F1 V3 ULTRA MAX", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 21, name: "ATK PHANTOM ULTIMATE", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 22, name: "ATK A9 Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 24, name: "ATK ZERO + GENGAR EDITION", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 26, name: "ATK A9 Air", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 27, name: "ATK F1 V3 ULTIMATE", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 28, name: "ATK F1 V3 ULTIMATE+", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 35, name: "ATK Flux 9", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 36, name: "ATK PHANTOM ULTIMATE", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 2, mid: 1, name: "ATK A9 Pro Max 2.0 NK", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 2, mid: 2, name: "ATK A9 SE NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 3, name: "ATK A9 2.0 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 4, name: "ATK A9 Plus NK", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 2, mid: 5, name: "VXE V3 NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 6, name: "VXE V3 PRO NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 7, name: "VXE V3 Plus", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 2, mid: 8, name: "VXE R1 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 9, name: "VXE R1 S NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 13, name: "ATK A9 Plus NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 14, name: "ATK A9 Pro Max 2.0 NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 15, name: "VXE V3 PRO Max", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 16, name: "ATK X1 SE Nearlink", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 17, name: "VXE R1 PRO MAX 2.0 NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 19, name: "VXE R2 SE NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 20, name: "ATK A9 NB ULTRA", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 21, name: "VXE V3 NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 22, name: "VXE R1 SE+", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 25, name: "ATK U2 Plus NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 26, name: "ATK A9 Plus NK", sensor: SensorKind::Paw3950Dm },
    ModelSpec { cid: 2, mid: 27, name: "ATK A9 Pro Max 2.0 NK", sensor: SensorKind::Paw3950Dm },
    ModelSpec { cid: 2, mid: 28, name: "VXE R1 NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 29, name: "ATK A9 3.0 NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 30, name: "VXE V3 PRO NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 31, name: "VXE R1 S NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 32, name: "ATK A9 SE 3.0 NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 33, name: "ATK X1 SE NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 34, name: "ATK A9 Plus 3.0 NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 35, name: "ATK A9 Pro Max 3.0 NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 38, name: "ATK A9 3.0 NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 39, name: "ATK A9 SE 3.0 NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 40, name: "ATK A9 Plus 3.0 NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 41, name: "ATK A9 Pro Max 3.0 NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 42, name: "VXE R1 SE+", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 43, name: "VXE R1 NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 44, name: "VXE R1 S NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 45, name: "VXE V3 NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 48, name: "VXE V3 Silent NK", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 49, name: "VXE V3 Pro Silent NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 50, name: "ATK X1 V3 SE NK", sensor: SensorKind::Core26K },
    ModelSpec { cid: 8, mid: 1, name: "ATK ZERO +", sensor: SensorKind::Paw3955Master },
];

const COMPX_MODELS: &[ModelSpec] = &[
    ModelSpec { cid: 1, mid: 2, name: "ATK Duckbill Ultra", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 3, name: "ATK A9 Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 4, name: "ATK ZERO EX", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 5, name: "ATK Y9 Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 6, name: "ATK A9 ULTRA MAX 2.0", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 1, mid: 7, name: "ATK F1 EXTREME 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 8, name: "ATK F1 Ultimate 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 9, name: "ATK X1 EXTREME 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 10, name: "ATK X1 Ultimate 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 11, name: "ATK X1 Ultra Max 2.0", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 1, mid: 12, name: "ATK F1 Ultra Max 2.0", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 1, mid: 13, name: "ATK F1 LEVIATAN 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 15, name: "ATK A9 Ultra Max 2.0 Tri-Mode", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 1, mid: 16, name: "ATK U2 Ultimate 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 17, name: "ATK U2 Mini 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 18, name: "ATK U2 Ultra Max 2.0", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 1, mid: 19, name: "ATK Z1 Ultimate 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 20, name: "VXE R1 Ultra", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 1, mid: 21, name: "ATK A9 Air", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 22, name: "ATK X1 EXTREME GT", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 23, name: "ATK Ghost EXTREME", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 24, name: "ATK Ghost Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 25, name: "ATK Duckbill EXTREME", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 26, name: "ATK ZERO", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 27, name: "ATK A9 Mini", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 28, name: "ATK A9 Mini", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 30, name: "ATK PHANTOM EXTREME", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 31, name: "ATK A9 Mini +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 32, name: "ATK X1 Ultra Max 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 33, name: "ATK F1 Ultra Max 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 37, name: "ATK A9 Ultra Max 2.0 Tri-Mode", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 38, name: "ATK A9 ULTRA MAX 2.0", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 39, name: "ATK A9 Ultimate +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 40, name: "ATK A9 Air +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 42, name: "ATK X1 Air +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 45, name: "ATK X1 EXTREME 2.0 +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 46, name: "ATK X1 Ultimate 2.0 +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 47, name: "ATK ZERO EX +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 48, name: "ATK Ghost EXTREME +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 49, name: "ATK Ghost Ultimate +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 50, name: "ATK U2 Ultimate 2.0 +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 51, name: "ATK U2 Mini 2.0 +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 52, name: "ATK A9 Mini +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 53, name: "ATK A9 Ultimate +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 54, name: "ATK A9 Air +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 55, name: "ATK PHANTOM ULTIMATE", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 58, name: "ATK F1 V3 EXTREME +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 59, name: "ATK F1 Ultimate 2.0 +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 60, name: "ATK F1 V3 LEVIATAN +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 61, name: "ATK X1 Air +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 62, name: "ATK F1 V3 ULTIMATE +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 63, name: "ATK F1 V3 ULTIMATE +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 64, name: "ATK F1 V3 ULTIMATE +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 66, name: "ATK Y9 Ultimate +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 67, name: "ATK Z1 Ultimate 2.0 +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 71, name: "ATK A9 Wireless Charging", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 75, name: "ATK A9 Ultimate Silent", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 76, name: "ATK X1 Ultimate 2.0 Silent", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 80, name: "ATK ARC 01 ULTIMATE+", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 84, name: "Mouse", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 85, name: "ATK F1 V3 ULTIMATE", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 1, mid: 86, name: "Mouse", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 87, name: "ATK X1 Ultra Max 2.0", sensor: SensorKind::Paw3950Dm },
    ModelSpec { cid: 1, mid: 88, name: "Mouse", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 90, name: "ATK F1 V3 PIKACHU Edition", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 91, name: "ATK A9 Mini SPRIGATITO Edition", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 92, name: "Mouse", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 1, mid: 94, name: "Mouse", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 2, mid: 1, name: "ATK Dragonfly F1 PRO", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 2, name: "ATK Dragonfly F1 PRO", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 3, name: "ATK Dragonfly F1 PRO MAX", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 4, name: "ATK Dragonfly F1 PRO MAX", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 5, name: "ATK Dragonfly F1 MOBA", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 6, name: "ATK Dragonfly F1 MOBA", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 7, name: "VXE R1 PRO", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 8, name: "VXE R1 PRO", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 11, name: "VXE R1", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 12, name: "VXE R1", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 19, name: "ATK Dragonfly F1S", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 20, name: "ATK Dragonfly Dragonfly F1S", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 27, name: "VXE R1 PRO MAX", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 28, name: "VXE R1 PRO MAX", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 29, name: "VXE R1SE", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 30, name: "VXE R1SE", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 31, name: "VXE R1SE+", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 32, name: "VXE R1SE+", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 33, name: "ATK Dragonfly F1 MOBA", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 34, name: "VXE R1 PRO MAX", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 36, name: "ATK F1 PRO", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 37, name: "ATK F1 PRO MAX", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 38, name: "ATK X1 PRO", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 39, name: "ATK X1 PRO MAX", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 40, name: "ATK Z1 PRO", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 41, name: "ATK Z1 PRO MAX", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 42, name: "ATK F1 Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 43, name: "ATK X1 Ultra", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 44, name: "ATK FIERCE X", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 45, name: "ATK F1 Ultra", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 46, name: "ATK X1 Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 47, name: "MAD R MAJOR", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 48, name: "ATK Dragonfly F1 PRO MAX Elden", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 49, name: "MAD R", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 50, name: "ATK F1 EXTREME", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 52, name: "ATK Dragonfly F1 PRO MAX JOJO", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 53, name: "ATK Z1 Ultra", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 54, name: "MAD R +", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 55, name: "MAD R MAJOR+", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 56, name: "ATK F1 LEVIATAN", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 57, name: "VXE R1 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 63, name: "VXE R1S+", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 64, name: "ATK U2 MINI", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 65, name: "ATK U2 Ultimate", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 66, name: "ATK U2 Ultra", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 67, name: "VXE R1 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 70, name: "ATK X1 EXTREME", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 72, name: "VXE V3 NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 73, name: "VXE V3 PRO NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 76, name: "ATK X1 S NK", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 77, name: "ATK X1 SE NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 78, name: "ATK U2 Plus NK", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 79, name: "ATK U2 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 83, name: "ATK A9 Plus NK", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 84, name: "ATK A9 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 85, name: "ATK A9 Pro Max", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 2, mid: 87, name: "ATK A9 Ultra", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 88, name: "ATK A9 SE NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 89, name: "ATK X1 Lite", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 90, name: "ATK X1E", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 92, name: "ATK U2 SE NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 93, name: "DRAGONFLY F1 V2 Plus NK", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 94, name: "DRAGONFLY F1 V2 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 95, name: "DRAGONFLY F1 V2 SE NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 96, name: "ATK Y9 Plus NK", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 97, name: "ATK Y9 NK", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 98, name: "ATK Y9 SE NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 99, name: "ATK A9", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 100, name: "ATK U2 Pro Max", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 2, mid: 104, name: "ATK Dragonfly F1 PRO", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 105, name: "ATK Dragonfly F1 PRO MAX", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 106, name: "ATK Dragonfly F1 MOBA", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 107, name: "ATK A9 X", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 108, name: "ATK Y9 PRO MAX", sensor: SensorKind::Paw3950 },
    ModelSpec { cid: 2, mid: 109, name: "ATK U2", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 110, name: "DRAGONFLY F1 V2 PRO MAX", sensor: SensorKind::Paw3395Ultra },
    ModelSpec { cid: 2, mid: 114, name: "VXE R1 UlTRA", sensor: SensorKind::Paw3395 },
    ModelSpec { cid: 2, mid: 115, name: "ATK A9 NB ULTRA", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 116, name: "VXE R1SE+", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 117, name: "VXE R1 S NK", sensor: SensorKind::Paw3311 },
    ModelSpec { cid: 2, mid: 120, name: "ATK A9 NB", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 121, name: "VXE X3", sensor: SensorKind::Paw3315 },
    ModelSpec { cid: 2, mid: 122, name: "VXE X3 Pro", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 123, name: "VXE X3 Turbo", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 124, name: "ATK U2 Plus NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 125, name: "VXE R1 PRO", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 126, name: "VXE R1 PRO MAX", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 127, name: "VXE R1", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 128, name: "ATK U2 Pro Max", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 129, name: "ATK A9 NB ULTRA +", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 2, mid: 130, name: "VXE R1SE+ Silent", sensor: SensorKind::Paw3395Se },
    ModelSpec { cid: 2, mid: 131, name: "Flow 7", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 132, name: "ATK X1 S NK", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 133, name: "MAD R+", sensor: SensorKind::Paw3950Ultra },
    ModelSpec { cid: 2, mid: 134, name: "ATK A9 MAG", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 2, mid: 135, name: "ATK X1 MAG", sensor: SensorKind::Paw3955Master },
    ModelSpec { cid: 2, mid: 136, name: "VXE R1SE+", sensor: SensorKind::Core26K },
    ModelSpec { cid: 2, mid: 137, name: "VXE R1SE+ Silent", sensor: SensorKind::Core26K },
];

const PAW3315_TABLE: &[(u8, u16, bool)] = &[
    (1, 50, false),
    (2, 100, false),
    (3, 150, false),
    (4, 200, false),
    (5, 250, false),
    (6, 300, false),
    (8, 350, false),
    (9, 400, false),
    (10, 450, false),
    (11, 500, false),
    (12, 550, false),
    (14, 600, false),
    (15, 650, false),
    (16, 700, false),
    (17, 750, false),
    (19, 800, false),
    (20, 850, false),
    (21, 900, false),
    (22, 950, false),
    (25, 1050, false),
    (26, 1100, false),
    (27, 1150, false),
    (28, 1200, false),
    (29, 1250, false),
    (30, 1300, false),
    (32, 1350, false),
    (33, 1400, false),
    (34, 1450, false),
    (35, 1500, false),
    (36, 1550, false),
    (38, 1600, false),
    (39, 1650, false),
    (40, 1700, false),
    (41, 1750, false),
    (42, 1800, false),
    (44, 1850, false),
    (45, 1900, false),
    (46, 1950, false),
    (48, 2050, false),
    (50, 2100, false),
    (51, 2150, false),
    (52, 2200, false),
    (53, 2250, false),
    (54, 2300, false),
    (55, 2350, false),
    (57, 2400, false),
    (58, 2450, false),
    (59, 2500, false),
    (60, 2550, false),
    (61, 2600, false),
    (63, 2650, false),
    (64, 2700, false),
    (65, 2750, false),
    (66, 2800, false),
    (67, 2850, false),
    (69, 2900, false),
    (70, 2950, false),
    (72, 3050, false),
    (73, 3100, false),
    (75, 3150, false),
    (76, 3200, false),
    (77, 3250, false),
    (78, 3300, false),
    (79, 3350, false),
    (80, 3400, false),
    (82, 3450, false),
    (83, 3500, false),
    (84, 3550, false),
    (85, 3600, false),
    (86, 3650, false),
    (88, 3700, false),
    (89, 3750, false),
    (90, 3800, false),
    (91, 3850, false),
    (92, 3900, false),
    (94, 3950, false),
    (96, 4050, false),
    (97, 4100, false),
    (98, 4150, false),
    (100, 4200, false),
    (101, 4250, false),
    (102, 4300, false),
    (103, 4350, false),
    (104, 4400, false),
    (105, 4450, false),
    (107, 4500, false),
    (108, 4550, false),
    (109, 4600, false),
    (110, 4650, false),
    (111, 4700, false),
    (113, 4750, false),
    (114, 4800, false),
    (115, 4850, false),
    (116, 4900, false),
    (117, 4950, false),
    (120, 5050, true),
    (121, 5100, true),
    (122, 5150, true),
    (123, 5200, true),
    (125, 5250, true),
    (126, 5300, true),
    (127, 5350, true),
    (128, 5400, true),
    (129, 5450, true),
    (131, 5500, true),
    (132, 5550, true),
    (133, 5600, true),
    (134, 5650, true),
    (135, 5700, true),
    (136, 5750, true),
    (138, 5800, true),
    (139, 5850, true),
    (140, 5900, true),
    (141, 5950, true),
    (144, 6050, true),
    (145, 6100, true),
    (146, 6150, true),
    (147, 6200, true),
    (148, 6250, true),
    (150, 6300, true),
    (151, 6350, true),
    (152, 6400, true),
    (153, 6450, true),
    (154, 6500, true),
    (156, 6550, true),
    (157, 6600, true),
    (158, 6650, true),
    (159, 6700, true),
    (160, 6750, true),
    (161, 6800, true),
    (163, 6850, true),
    (164, 6900, true),
    (165, 6950, true),
    (167, 7050, true),
    (169, 7100, true),
    (170, 7150, true),
    (171, 7200, true),
    (172, 7250, true),
    (173, 7300, true),
    (175, 7350, true),
    (176, 7400, true),
    (177, 7450, true),
    (178, 7500, true),
    (179, 7550, true),
    (181, 7600, true),
    (182, 7650, true),
    (183, 7700, true),
    (184, 7750, true),
    (185, 7800, true),
    (186, 7850, true),
    (188, 7900, true),
    (189, 7950, true),
    (191, 8050, true),
    (192, 8100, true),
    (194, 8150, true),
    (195, 8200, true),
    (196, 8250, true),
    (197, 8300, true),
    (198, 8350, true),
    (200, 8400, true),
    (201, 8450, true),
    (202, 8500, true),
    (203, 8550, true),
    (204, 8600, true),
    (206, 8650, true),
    (207, 8700, true),
    (208, 8750, true),
    (209, 8800, true),
    (210, 8850, true),
    (211, 8900, true),
    (213, 8950, true),
    (215, 9050, false),
    (216, 9100, false),
    (217, 9150, false),
    (219, 9200, false),
    (220, 9250, false),
    (221, 9300, false),
    (222, 9350, false),
    (223, 9400, false),
    (225, 9450, false),
    (226, 9500, false),
    (227, 9550, false),
    (228, 9600, false),
    (229, 9650, false),
    (231, 9700, false),
    (232, 9750, false),
    (233, 9800, false),
    (234, 9850, false),
    (235, 9900, false),
    (237, 9950, false),
];

const PAW3395SE_TABLE: &[(u8, u16, bool)] = &[
    (1, 50, false),
    (2, 100, false),
    (3, 150, false),
    (4, 200, false),
    (5, 250, false),
    (6, 300, false),
    (8, 350, false),
    (9, 400, false),
    (10, 450, false),
    (11, 500, false),
    (12, 550, false),
    (14, 600, false),
    (15, 650, false),
    (16, 700, false),
    (17, 750, false),
    (18, 800, false),
    (19, 850, false),
    (21, 900, false),
    (22, 950, false),
    (24, 1050, false),
    (25, 1100, false),
    (27, 1150, false),
    (28, 1200, false),
    (29, 1250, false),
    (30, 1300, false),
    (31, 1350, false),
    (32, 1400, false),
    (34, 1450, false),
    (35, 1500, false),
    (36, 1550, false),
    (37, 1600, false),
    (38, 1650, false),
    (39, 1700, false),
    (41, 1750, false),
    (42, 1800, false),
    (43, 1850, false),
    (44, 1900, false),
    (45, 1950, false),
    (48, 2050, false),
    (49, 2100, false),
    (50, 2150, false),
    (51, 2200, false),
    (52, 2250, false),
    (54, 2300, false),
    (55, 2350, false),
    (56, 2400, false),
    (57, 2450, false),
    (58, 2500, false),
    (59, 2550, false),
    (61, 2600, false),
    (62, 2650, false),
    (63, 2700, false),
    (64, 2750, false),
    (65, 2800, false),
    (67, 2850, false),
    (68, 2900, false),
    (69, 2950, false),
    (71, 3050, false),
    (72, 3100, false),
    (74, 3150, false),
    (75, 3200, false),
    (76, 3250, false),
    (77, 3300, false),
    (78, 3350, false),
    (79, 3400, false),
    (81, 3450, false),
    (82, 3500, false),
    (83, 3550, false),
    (84, 3600, false),
    (85, 3650, false),
    (87, 3700, false),
    (88, 3750, false),
    (89, 3800, false),
    (90, 3850, false),
    (91, 3900, false),
    (92, 3950, false),
    (95, 4050, false),
    (96, 4100, false),
    (97, 4150, false),
    (98, 4200, false),
    (99, 4250, false),
    (101, 4300, false),
    (102, 4350, false),
    (103, 4400, false),
    (104, 4450, false),
    (105, 4500, false),
    (107, 4550, false),
    (108, 4600, false),
    (109, 4650, false),
    (110, 4700, false),
    (111, 4750, false),
    (112, 4800, false),
    (114, 4850, false),
    (115, 4900, false),
    (116, 4950, false),
    (118, 5050, true),
    (119, 5100, true),
    (121, 5150, true),
    (122, 5200, true),
    (123, 5250, true),
    (124, 5300, true),
    (125, 5350, true),
    (127, 5400, true),
    (128, 5450, true),
    (129, 5500, true),
    (130, 5550, true),
    (131, 5600, true),
    (132, 5650, true),
    (134, 5700, true),
    (135, 5750, true),
    (136, 5800, true),
    (137, 5850, true),
    (138, 5900, true),
    (139, 5950, true),
    (142, 6050, true),
    (143, 6100, true),
    (144, 6150, true),
    (145, 6200, true),
    (147, 6250, true),
    (148, 6300, true),
    (149, 6350, true),
    (150, 6400, true),
    (151, 6450, true),
    (152, 6500, true),
    (154, 6550, true),
    (155, 6600, true),
    (156, 6650, true),
    (157, 6700, true),
    (158, 6750, true),
    (159, 6800, true),
    (161, 6850, true),
    (162, 6900, true),
    (163, 6950, true),
    (165, 7050, true),
    (167, 7100, true),
    (168, 7150, true),
    (169, 7200, true),
    (170, 7250, true),
    (171, 7300, true),
    (172, 7350, true),
    (174, 7400, true),
    (175, 7450, true),
    (176, 7500, true),
    (177, 7550, true),
    (178, 7600, true),
    (179, 7650, true),
    (181, 7700, true),
    (182, 7750, true),
    (183, 7800, true),
    (184, 7850, true),
    (185, 7900, true),
    (187, 7950, true),
    (189, 8050, true),
    (190, 8100, true),
    (191, 8150, true),
    (192, 8200, true),
    (194, 8250, true),
    (195, 8300, true),
    (196, 8350, true),
    (197, 8400, true),
    (198, 8450, true),
    (199, 8500, true),
    (201, 8550, true),
    (202, 8600, true),
    (203, 8650, true),
    (204, 8700, true),
    (205, 8750, true),
    (207, 8800, true),
    (208, 8850, true),
    (209, 8900, true),
    (210, 8950, true),
    (212, 9050, false),
    (214, 9100, false),
    (215, 9150, false),
    (216, 9200, false),
    (217, 9250, false),
    (218, 9300, false),
    (219, 9350, false),
    (221, 9400, false),
    (222, 9450, false),
    (223, 9500, false),
    (224, 9550, false),
    (225, 9600, false),
    (227, 9650, false),
    (228, 9700, false),
    (229, 9750, false),
    (230, 9800, false),
    (231, 9850, false),
    (232, 9900, false),
    (234, 9950, false),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::MouseSettings;

    #[test]
    fn sensor_lod_modes_and_labels_match_atk_hub_v3() {
        assert_eq!(SensorKind::Paw3950Ultra.lod_mode(), LodMode::ElevenStep);
        assert_eq!(SensorKind::Paw3955Master.lod_mode(), LodMode::ElevenStep);
        assert_eq!(SensorKind::Paw3950.lod_mode(), LodMode::ThreeStep);
        assert_eq!(SensorKind::Paw3950Dm.lod_mode(), LodMode::ThreeStep);
        assert_eq!(SensorKind::Paw3395Se.lod_mode(), LodMode::TwoStep);
        assert_eq!(SensorKind::Core26K.lod_mode(), LodMode::TwoStep);
        assert_eq!(SensorKind::Paw3395.lod_mode(), LodMode::TwoStep);
        assert_eq!(SensorKind::Paw3395Ultra.lod_mode(), LodMode::TwoStep);
        assert_eq!(SensorKind::Paw3311.lod_mode(), LodMode::None);
        assert_eq!(SensorKind::Paw3315.lod_mode(), LodMode::None);
        assert_eq!(SensorKind::Paw3320.lod_mode(), LodMode::None);

        assert_eq!(LodMode::ElevenStep.ordered_levels().len(), 11);
        assert_eq!(LodMode::ElevenStep.ordered_levels()[0], (1, 7));
        assert_eq!(LodMode::ElevenStep.ordered_levels()[3], (4, 10));
        assert_eq!(LodMode::ElevenStep.ordered_levels()[10], (11, 17));
        assert_eq!(LodMode::ThreeStep.ordered_levels(), &[(3, 7), (1, 10), (2, 20)]);
        assert_eq!(LodMode::TwoStep.ordered_levels(), &[(1, 10), (2, 20)]);
        assert!(LodMode::None.ordered_levels().is_empty());

        let mut s = MouseSettings {
            lod_level: 1,
            ..MouseSettings::default()
        };
        assert_eq!(s.lod_tenths_mm(SensorKind::Paw3950Ultra), Some(7));
        assert_eq!(s.lod_label_for(SensorKind::Paw3950Ultra), "0.7 mm");
        s.lod_level = 8;
        assert_eq!(s.lod_tenths_mm(SensorKind::Paw3950Ultra), Some(14));
        assert_eq!(s.lod_label_for(SensorKind::Paw3950Ultra), "1.4 mm");
        s.lod_level = 3;
        assert_eq!(s.lod_tenths_mm(SensorKind::Paw3950), Some(7));
        assert_eq!(s.lod_label_for(SensorKind::Paw3950), "0.7 mm");
        s.lod_level = 2;
        assert_eq!(s.lod_tenths_mm(SensorKind::Paw3395), Some(20));
        assert_eq!(s.lod_label_for(SensorKind::Paw3395), "2.0 mm");
        assert_eq!(s.lod_tenths_mm(SensorKind::Paw3311), None);
    }

    #[test]
    fn long_range_capability_tables_match_atk_hub_v3() {
        // COMPX defaults to true except the 23 excluded (2, mid) entries.
        assert!(compx_has_long_range(1, 8));
        assert!(compx_has_long_range(2, 40));
        assert!(compx_has_long_range(2, 42));
        for excluded_mid in [
            57, 67, 72, 73, 76, 77, 78, 79, 83, 84, 88, 89, 92, 93, 94, 95, 96, 97, 98, 117, 124,
            130, 132,
        ] {
            assert!(
                !compx_has_long_range(2, excluded_mid),
                "expected compx (2, {excluded_mid}) to lack long range"
            );
        }
        assert!(compx_has_long_range(2, 85));
        assert!(compx_has_long_range(2, 131));

        // BITMOUSE: (1, m != 27 && m != 28), (2, 36|37), (5, 3), (8, 1)
        assert!(bitmouse_has_long_range(1, 1));
        assert!(bitmouse_has_long_range(1, 9));
        assert!(!bitmouse_has_long_range(1, 27));
        assert!(!bitmouse_has_long_range(1, 28));
        assert!(bitmouse_has_long_range(2, 36));
        assert!(bitmouse_has_long_range(2, 37));
        assert!(!bitmouse_has_long_range(2, 1));
        assert!(!bitmouse_has_long_range(2, 35));
        assert!(bitmouse_has_long_range(5, 3));
        assert!(!bitmouse_has_long_range(5, 2));
        assert!(bitmouse_has_long_range(8, 1));
        assert!(!bitmouse_has_long_range(8, 2));
    }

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
        assert_eq!(lookup_battery_life("ATK COMPX HID", 99, 99, "1.00", 0), None);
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
