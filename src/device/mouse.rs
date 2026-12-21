//! Pure mouse domain types: sensors, lift-off distance, DPI stages, button bindings,
//! mouse settings, and battery endurance estimates.
//!
//! Layer 0 module: zero `hidapi`, zero `gpui`, zero provider/protocol dependencies.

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
    Hero25K,
    Pmw3366,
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
            Self::Hero25K => "HERO 25K",
            Self::Pmw3366 => "PMW3366",
        }
    }

    pub fn max_dpi(self) -> u32 {
        match self {
            Self::Paw3955Master => 45_000,
            Self::Paw3950Ultra => 42_000,
            Self::Paw3950 | Self::Paw3950Dm => 30_000,
            Self::Paw3395Ultra | Self::Paw3395 | Self::Core26K => 26_000,
            Self::Hero25K => 25_600,
            Self::Paw3395Se | Self::Paw3311 => 18_000,
            Self::Paw3315 => 16_000,
            Self::Pmw3366 => 12_000,
            Self::Paw3320 => 10_000,
        }
    }

    pub fn min_dpi(self) -> u32 {
        match self {
            Self::Hero25K => 100,
            Self::Pmw3366 => 200,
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
            Self::Paw3311 | Self::Paw3315 | Self::Paw3320 | Self::Hero25K | Self::Pmw3366 => {
                LodMode::None
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub struct BatteryLifeEstimate {
    pub headline_min_h: u16,
    pub headline_max_h: u16,
    pub rate_1k: Option<(u16, u16)>,
    pub rate_8k: Option<(u16, u16)>,
    /// Progress ratio `0.0..=1.0` (e.g. `1.0` Standard, `0.67` Competitive, `0.33` Max),
    /// or `None` in long-battery-life-only mode.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DpiStage {
    pub x: u32,
    pub y: u32,
    pub color: (u8, u8, u8),
}

impl DpiStage {
    pub fn new(dpi: u32, color: (u8, u8, u8)) -> Self {
        Self {
            x: dpi,
            y: dpi,
            color,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ButtonSlot {
    Left = 0,
    Right = 1,
    Middle = 2,
    Back = 3,
    Forward = 4,
    /// On 6-button mice: DPI button. On Logitech G502: G6 Sniper / DPI Shift thumb button.
    Dpi = 5,
    /// Logitech G502 G7 (rear button on left edge of LMB).
    DpiDown = 6,
    /// Logitech G502 G8 (front button on left edge of LMB).
    DpiUp = 7,
    /// Logitech G502 G9 (profile cycle button behind scroll wheel).
    Profile = 8,
    /// Logitech G502 horizontal scroll wheel tilt left.
    ScrollLeft = 9,
    /// Logitech G502 horizontal scroll wheel tilt right.
    ScrollRight = 10,
}

impl ButtonSlot {
    pub const COUNT: usize = 11;

    /// Standard 6-button mouse layout (ATK / VXE / CompX / BitMouse).
    pub const ALL: [Self; 6] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
        Self::Dpi,
    ];

    /// Full 11-button Logitech G502 layout (G1–G9 + Scroll Tilt Left/Right).
    pub const LOGITECH_G502: [Self; 11] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
        Self::Dpi,
        Self::DpiDown,
        Self::DpiUp,
        Self::Profile,
        Self::ScrollLeft,
        Self::ScrollRight,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn default_binding(self) -> ButtonBinding {
        match self {
            Self::Left => ButtonBinding::LeftClick,
            Self::Right => ButtonBinding::RightClick,
            Self::Middle => ButtonBinding::MiddleClick,
            Self::Back => ButtonBinding::SideBack,
            Self::Forward => ButtonBinding::SideForward,
            Self::Dpi => ButtonBinding::DpiCycle,
            Self::DpiDown => ButtonBinding::DpiDown,
            Self::DpiUp => ButtonBinding::DpiUp,
            Self::Profile => ButtonBinding::ProfileCycle,
            Self::ScrollLeft => ButtonBinding::ScrollLeft,
            Self::ScrollRight => ButtonBinding::ScrollRight,
        }
    }

    pub const fn default_binding_for(self, is_logitech: bool) -> ButtonBinding {
        if is_logitech && matches!(self, Self::Dpi) {
            ButtonBinding::DpiShift
        } else {
            self.default_binding()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonBinding {
    LeftClick,
    RightClick,
    MiddleClick,
    SideBack,
    SideForward,
    DoubleClick,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    DpiCycle,
    DpiUp,
    DpiDown,
    DpiShift,
    GShift,
    PollingRateCycle,
    ProfileCycle,
    PlayPause,
    NextTrack,
    PrevTrack,
    VolumeUp,
    VolumeDown,
    Mute,
    /// Keyboard key + USB HID modifier bitmask (`LCtrl=0x01, LShift=0x02, LAlt=0x04, LWin=0x08`).
    KeyCombo {
        modifiers: u8,
        keycode: u8,
    },
    Disabled,
}

impl ButtonBinding {
    pub const fn default_all() -> [Self; ButtonSlot::COUNT] {
        [
            Self::LeftClick,
            Self::RightClick,
            Self::MiddleClick,
            Self::SideBack,
            Self::SideForward,
            Self::DpiCycle,
            Self::DpiDown,
            Self::DpiUp,
            Self::ProfileCycle,
            Self::ScrollLeft,
            Self::ScrollRight,
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseSettings {
    pub polling_rate_hz: u32,
    pub dpi_stages: Vec<DpiStage>,
    pub active_dpi_index: usize,
    pub max_dpi_stages: usize,
    pub profile_index: u8,
    pub profile_count: u8,
    /// Lift-off distance protocol value (sensor-dependent: e.g. `1..=11` for 11-step, `3/1/2` for 3-step, `1/2` for 2-step).
    pub lod_level: u8,
    pub debounce_ms: u8,
    pub motion_sync: bool,
    pub ripple_control: bool,
    pub angle_snapping: bool,
    pub sleep_enabled: bool,
    /// Idle sleep timeout in seconds (e.g. 30, 60, 120, 180, 300, 1200).
    pub sleep_secs: u16,
    /// Sensor sampling rate / performance mode (`0 = Standard`, `1 = Competitive`, `2 = Max 20K/13K FPS`).
    pub sensor_mode: u8,
    /// Ultra Long Range wireless mode (`FarDistanceMode`).
    pub long_range_mode: bool,
    pub dpi_led_enabled: bool,
    /// DPI indicator LED mode (`1 = Steady`, `2 = Breathing`).
    pub dpi_led_mode: u8,
    /// DPI indicator LED brightness (`0 = Low`, `1 = Medium`, `2 = High`).
    pub dpi_led_brightness: u8,
    /// DPI indicator LED breathing speed (`0 = Slow`, `1 = Medium`, `2 = Fast`).
    pub dpi_led_speed: u8,
    /// Configured action for each physical button (slots `0..6` standard, `0..11` on G502).
    pub button_bindings: [ButtonBinding; ButtonSlot::COUNT],
}

impl Default for MouseSettings {
    fn default() -> Self {
        Self {
            polling_rate_hz: 1000,
            dpi_stages: vec![
                DpiStage::new(400, (255, 72, 72)),
                DpiStage::new(800, (82, 168, 255)),
                DpiStage::new(1600, (139, 242, 46)),
                DpiStage::new(3200, (255, 200, 64)),
            ],
            active_dpi_index: 1,
            max_dpi_stages: 4,
            profile_index: 0,
            profile_count: 4,
            lod_level: 1,
            debounce_ms: 4,
            motion_sync: true,
            ripple_control: false,
            angle_snapping: false,
            sleep_enabled: true,
            sleep_secs: 180,
            sensor_mode: 0,
            long_range_mode: false,
            dpi_led_enabled: true,
            dpi_led_mode: 1,
            dpi_led_brightness: 1,
            dpi_led_speed: 1,
            button_bindings: ButtonBinding::default_all(),
        }
    }
}

impl MouseSettings {
    pub fn active_dpi(&self) -> u32 {
        self.dpi_stages
            .get(self.active_dpi_index)
            .map(|s| s.x)
            .unwrap_or(800)
    }

    pub fn active_stage_count(&self) -> usize {
        self.max_dpi_stages.clamp(1, self.dpi_stages.len().max(1))
    }

    pub fn active_profile_count(&self) -> u8 {
        self.profile_count.clamp(1, 5)
    }

    pub fn lod_label(&self) -> &'static str {
        match self.lod_level {
            3 => "0.7 mm",
            1 => "1.0 mm",
            2 => "2.0 mm",
            _ => "1.0 mm",
        }
    }

    #[allow(dead_code)]
    pub fn lod_tenths_mm(&self, sensor: SensorKind) -> Option<u16> {
        sensor.lod_mode().tenths_mm_for(self.lod_level)
    }

    #[allow(dead_code)]
    pub fn lod_label_for(&self, sensor: SensorKind) -> String {
        if sensor.lod_mode() == LodMode::None {
            return "—".to_string();
        }
        let tenths = self.lod_tenths_mm(sensor).unwrap_or(10);
        format!("{}.{} mm", tenths / 10, tenths % 10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            LodMode::ThreeStep.ordered_levels(),
            &[(3, 7), (1, 10), (2, 20)]
        );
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
    fn battery_estimate_harmonic_interpolation_scales_monotonically() {
        let est = BatteryLifeEstimate {
            headline_min_h: 24,
            headline_max_h: 250,
            rate_1k: Some((200, 250)),
            rate_8k: Some((24, 30)),
            bar_ratio: Some(1.0),
            is_long_battery_firmware: false,
        };
        let rem_1k = est.estimate_remaining(100, 1000);
        let rem_4k = est.estimate_remaining(100, 4000);
        let rem_8k = est.estimate_remaining(100, 8000);
        let rem_4k_half = est.estimate_remaining(50, 4000);

        assert!(rem_1k.mid_hours() > rem_4k.mid_hours());
        assert!(rem_4k.mid_hours() > rem_8k.mid_hours());
        assert!((rem_4k_half.mid_hours() - rem_4k.mid_hours() * 0.5).abs() < 1e-3);
        assert_eq!(est.estimate_remaining(0, 1000).mid_hours(), 0.0);
    }
}
