//! Hardware-agnostic device models shared between HID drivers and the GPUI UI.
//!
//! Adding a new device category (keyboard, headset, etc.) or protocol driver
//! only requires implementing `drivers::DeviceDriver` and mapping into these types.

use crate::models::{
    BatteryLifeEstimate, LodMode, RemainingBatteryEstimate, SensorKind, lookup_battery_life,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceCategory {
    Mouse,
    #[allow(dead_code)]
    Keyboard,
    #[allow(dead_code)]
    Headset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionKind {
    Wireless1K,
    Wireless2K,
    Wireless4K,
    Wireless8K,
    NearLink,
    Wired1K,
    Wired2K,
    Wired4K,
    Wired8K,
    #[allow(dead_code)]
    Bluetooth,
    Sleeping,
    #[allow(dead_code)]
    Disconnected,
}

impl ConnectionKind {
    pub fn from_compx_device_type(code: u8) -> Self {
        match code {
            0 => Self::Wireless1K,
            1 => Self::Wireless4K,
            2 => Self::Wired1K,
            3 => Self::Wired8K,
            4 => Self::Wireless2K,
            5 => Self::Wireless8K,
            6 => Self::Wired2K,
            7 => Self::Wired4K,
            8 => Self::NearLink,
            _ => Self::Wireless1K,
        }
    }

    pub fn is_wired(self) -> bool {
        matches!(
            self,
            Self::Wired1K | Self::Wired2K | Self::Wired4K | Self::Wired8K
        )
    }

    pub fn max_polling_rate(self) -> u32 {
        match self {
            Self::Wireless8K | Self::Wired8K | Self::NearLink => 8000,
            Self::Wireless4K | Self::Wired4K => 4000,
            Self::Wireless2K | Self::Wired2K => 2000,
            Self::Wireless1K | Self::Wired1K => 1000,
            Self::Bluetooth => 125,
            Self::Sleeping | Self::Disconnected => 1000,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wireless1K => "2.4 GHz Wireless · 1K",
            Self::Wireless2K => "2.4 GHz Wireless · 2K",
            Self::Wireless4K => "2.4 GHz Wireless · 4K",
            Self::Wireless8K => "2.4 GHz Wireless · 8K",
            Self::NearLink => "NearLink Wireless",
            Self::Wired1K => "USB-C Wired · 1K",
            Self::Wired2K => "USB-C Wired · 2K",
            Self::Wired4K => "USB-C Wired · 4K",
            Self::Wired8K => "USB-C Wired · 8K",
            Self::Bluetooth => "Bluetooth",
            Self::Sleeping => "Wireless · Sleeping",
            Self::Disconnected => "Disconnected",
        }
    }

    #[allow(dead_code)]
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Wireless1K => "2.4G 1K",
            Self::Wireless2K => "2.4G 2K",
            Self::Wireless4K => "2.4G 4K",
            Self::Wireless8K => "2.4G 8K",
            Self::NearLink => "NearLink",
            Self::Wired1K | Self::Wired2K | Self::Wired4K | Self::Wired8K => "USB-C Wired",
            Self::Bluetooth => "Bluetooth",
            Self::Sleeping => "Sleeping",
            Self::Disconnected => "Offline",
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
    Dpi = 5,
}

impl ButtonSlot {
    pub const ALL: [Self; 6] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
        Self::Dpi,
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
    DpiCycle,
    DpiUp,
    DpiDown,
    PollingRateCycle,
    ProfileCycle,
    PlayPause,
    NextTrack,
    PrevTrack,
    VolumeUp,
    VolumeDown,
    Mute,
    /// Keyboard key + USB HID modifier bitmask (`LCtrl=0x01, LShift=0x02, LAlt=0x04, LWin=0x08`).
    KeyCombo { modifiers: u8, keycode: u8 },
    Disabled,
}

impl ButtonBinding {
    pub const fn default_six() -> [Self; 6] {
        [
            Self::LeftClick,
            Self::RightClick,
            Self::MiddleClick,
            Self::SideBack,
            Self::SideForward,
            Self::DpiCycle,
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
    /// Lift-off distance protocol value (sensor-dependent: e.g. 1..=11 for 11-step, 3/1/2 for 3-step, 1/2 for 2-step).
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
    /// Configured action for each of the 6 physical buttons (Left, Right, Middle, Back, Forward, DPI).
    pub button_bindings: [ButtonBinding; 6],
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
            button_bindings: ButtonBinding::default_six(),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardLayoutKind {
    /// 75% compact layout (82 keys + volume/brightness knob) — Akko MOD 007 HE family.
    Layout75,
    /// 60% compact layout (61 keys) — MonsGeek FUN60 PRO / MAX / Ultra family.
    Layout60,
    /// 75% compact 84-key layout (no cluster gaps, no knob) — Royal Kludge RK84 family.
    Layout75Compact84,
}

impl KeyboardLayoutKind {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Layout75 => "75% Hall Effect",
            Self::Layout60 => "60% Hall Effect",
            Self::Layout75Compact84 => "75% Compact (84)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardProtocol {
    /// Newer RongYuan RY5088 MCU (0.01/0.005mm 2-byte LE travel, 8K Hz, `0xE6` feature list).
    /// Used by ALL MonsGeek FUN60 variants & newer Akko MOD007 V3/V5/PC HE.
    Ry5088,
    /// Legacy RongYuan YC3121 MCU (0.1mm 1-byte travel, inverted deadzone, profile×4).
    /// Used by Akko MOD007B HE / MOD007B V3 HE / MOD007S HE / MOD007PC-CX.
    Yc3121,
    /// SinoWealth / Royal Kludge USB-C HID Feature Report (`0x0A` chunked 65B, write-only).
    /// Used by Royal Kludge RK84 Single (`258A:0057`) & RK84 RGB (`00C8`/`00F3`/`010D`/`00F4`).
    RoyalKludge,
}

impl KeyboardProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ry5088 => "RY5088 HE",
            Self::Yc3121 => "YC3121 HE",
            Self::RoyalKludge => "Royal Kludge HID",
        }
    }
}

/// Per-key Hall Effect magnetic switch parameters (all travel values in `0.01 mm` units,
/// e.g. `200` = `2.00 mm`, `10` = `0.10 mm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MagneticKeyConfig {
    pub actuation_um10: u16,
    pub rapid_trigger: bool,
    pub rt_press_um10: u16,
    pub rt_release_um10: u16,
    pub bottom_deadzone_um10: u16,
    pub top_deadzone_um10: u16,
    /// `0` = Normal, `2` = DKS, `3` = Mod-Tap, `4` = Toggle Hold, `5` = Toggle Tap, `7` = SOCD / Snap Key.
    pub mode: u8,
    /// Partner matrix index (`0..127`) when `mode == 7` (SOCD / Snap Key), or `0xFF` if unpaired.
    pub socd_partner: u8,
    /// DKS deep-press actuation point (`0.01 mm` units, e.g. `320` = `3.20 mm`).
    #[allow(dead_code)]
    pub dks_travel_um10: u16,
    /// DKS 4-action trigger bitmasks (one byte per sub-key slot `0..4`).
    #[allow(dead_code)]
    pub dks_triggers: [u8; 4],
    /// Mod-Tap hold threshold in milliseconds (e.g. `200` ms, step `10` ms).
    #[allow(dead_code)]
    pub mt_time_ms: u16,
}

impl Default for MagneticKeyConfig {
    fn default() -> Self {
        Self {
            actuation_um10: 200,
            rapid_trigger: false,
            rt_press_um10: 30,
            rt_release_um10: 30,
            bottom_deadzone_um10: 30,
            top_deadzone_um10: 0,
            mode: 0,
            socd_partner: 0xFF,
            dks_travel_um10: 320,
            dks_triggers: [0; 4],
            mt_time_ms: 200,
        }
    }
}

/// Wireless keyboard idle & deep sleep timers in seconds (`0x11`/`0x91` RY5088, `0x12`/`0x92` YC3121).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardSleepConfig {
    pub bt_idle_secs: u16,
    pub rf24_idle_secs: u16,
    pub bt_deep_secs: u16,
    pub rf24_deep_secs: u16,
}

impl Default for KeyboardSleepConfig {
    fn default() -> Self {
        Self {
            bt_idle_secs: 120,
            rf24_idle_secs: 120,
            bt_deep_secs: 28 * 60,
            rf24_deep_secs: 28 * 60,
        }
    }
}

/// Dynamic Keystroke (DKS, `mode = 2`): 4 sub-key actions bound across shallow/deep press & release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DksConfig {
    pub dynamic_travel_um10: u16,
    /// 4 sub-key 4-byte matrix entries written to `son_profile = 0..=3`.
    pub keys: [[u8; 4]; 4],
    /// 4 trigger bitmasks (`MAG_DKS_TRIGGERS = 8`).
    pub triggers: [u8; 4],
}

/// Mod-Tap (MT, `mode = 3`): Hold emits `hold_key` (`son_profile = 0`), Tap emits `tap_key` (`son_profile = 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModTapConfig {
    pub hold_key: [u8; 4],
    pub tap_key: [u8; 4],
    pub hold_ms: u16,
}

/// Single step in an Akko / MonsGeek onboard keyboard macro (`0x0B`/`0x16`/`0x8B`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardMacroEvent {
    Key { hid_code: u8, is_down: bool, delay_ms: u16 },
    /// Mouse button code: `240=Left, 241=Right, 242=Middle, 243=Back, 244=Forward`.
    MouseButton { code: u8, is_down: bool, delay_ms: u16 },
    MouseMove { dx: i8, dy: i8, delay_ms: u16 },
}

/// Onboard keyboard macro slot (`0..16`, encoded into up to 256 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardMacro {
    pub index: u8,
    pub name: String,
    pub repeat_count: u16,
    pub events: Vec<KeyboardMacroEvent>,
}

impl KeyboardMacro {
    #[allow(dead_code)]
    pub fn empty(index: u8) -> Self {
        Self {
            index,
            name: format!("Macro {}", index + 1),
            repeat_count: 1,
            events: Vec::new(),
        }
    }
}

/// Keyboard RGB backlight configuration (`0x07` SET / `0x87` GET).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardRgbState {
    pub mode: u8,
    pub brightness: u8, // 0..=4
    pub speed: u8,      // 0..=4 (4 = fastest)
    pub color: (u8, u8, u8),
    pub dazzle: bool,   // Multi-color / Rainbow (Akko/MonsGeek DAZZLE=7, NORMAL=8)
    pub option: u8,     // Direction / style option (0..=3)
}

impl Default for KeyboardRgbState {
    fn default() -> Self {
        Self {
            mode: 4, // Wave
            brightness: 4,
            speed: 2,
            color: (0x38, 0x98, 0xFF),
            dazzle: true,
            option: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct KeyboardState {
    pub layout: KeyboardLayoutKind,
    pub proto: KeyboardProtocol,
    pub firmware_device_id: u32,
    #[allow(dead_code)]
    pub is_dongle: bool,
    pub profile_index: u8,
    pub polling_rate_hz: u32,
    pub supported_polling_rates: Vec<u32>,
    /// Minimum adjustment step in `0.01 mm` units (`10` = 0.10mm on YC3121, `1` = 0.01mm on RY5088).
    pub travel_step_um10: u16,
    /// Raw firmware scale units per mm (`10`, `100`, `200`, or `1000`).
    pub travel_scale: u16,
    pub min_travel_um10: u16,
    pub max_travel_um10: u16,
    pub supports_top_deadzone: bool,
    #[allow(dead_code)]
    pub supports_rt_stabilizer: bool,
    /// YC3121 hardware magnetic preset mode (`0x9D`/`0x1D`): `0=Comfort (2.0mm)`, `1=Sensitive (0.5mm)`,
    /// `2=Gaming (0.5mm + RT)`, `3=Custom`. `None` on RY5088 boards.
    pub mag_preset_mode: Option<u8>,
    /// True when the firmware answers per-key `0xE5` Hall Effect queries (RY5088 or YC3121 >= v2.00).
    pub per_key_magnetism_supported: bool,
    pub anti_mistouch: bool,
    pub rt_stabilizer: u8, // 0, 25, 50, 75, 100, 125
    pub wasd_arrow_swap: bool,
    pub win_key_lock: bool,
    pub mac_mode: bool,
    pub rgb: KeyboardRgbState,
    /// Optional side-strip / underglow RGB (`0x08`/`0x88`).
    #[allow(dead_code)]
    pub side_rgb: Option<KeyboardRgbState>,
    /// Wireless 2.4G & Bluetooth idle/deep sleep timers (`0x11`/`0x91`, `0x12`/`0x92`).
    #[allow(dead_code)]
    pub sleep: KeyboardSleepConfig,
    /// Per-matrix-slot Hall Effect config (`len == 128`).
    pub keys: Vec<MagneticKeyConfig>,
    /// Raw 4-byte Layer-0 keymap entries (`len == 128`).
    pub keymap: Vec<[u8; 4]>,
    /// Raw 4-byte Fn-layer keymap entries (`len == 128`).
    #[allow(dead_code)]
    pub fn_keymap: Vec<[u8; 4]>,
    /// 4 sub-profile keymaps (`son_profile 0..=3`, each `len == 128`) used by DKS & Mod-Tap.
    #[allow(dead_code)]
    pub sub_keymaps: [Vec<[u8; 4]>; 4],
    /// Loaded onboard macros (`0..16`).
    #[allow(dead_code)]
    pub macros: Vec<KeyboardMacro>,
    /// True when both wired USB-C and 2.4G dongle are physically plugged in and merged.
    #[allow(dead_code)]
    pub dual_link_merged: bool,
    #[allow(dead_code)]
    pub supports_sleep_time: bool,
    #[allow(dead_code)]
    pub supports_fn_layer: bool,
    #[allow(dead_code)]
    pub supports_advanced_he: bool,
    #[allow(dead_code)]
    pub supports_macros: bool,
    /// True for magnetic Hall Effect boards (Akko/MonsGeek); false for standard mechanical boards (RK84).
    pub has_hall_effect: bool,
    /// True for full RGB keyboards; false for single-color backlight keyboards (e.g. RK84 `258A:0057`).
    pub supports_rgb_color: bool,
    /// True when firmware accepts keymap remapping; false on RK84 Single (`258A:0057`).
    pub supports_keymap: bool,
    /// True when per-key custom lighting (`mode == 14` on RK84) is supported.
    pub supports_per_key_rgb: bool,
    /// Maximum hardware brightness level (`4` on RongYuan, `5` on Royal Kludge).
    pub max_brightness: u8,
    /// Minimum & maximum hardware effect speed (`0..=4` on RongYuan, `1..=5` on Royal Kludge).
    pub min_speed: u8,
    pub max_speed: u8,
    /// Per-key LED color/on-off table (`len == 128`) indexed by matrix `bIndex`.
    pub per_key_rgb: Vec<(u8, u8, u8)>,
    /// Royal Kludge backlight sleep code (`Some(1..=5)`: 1=5m, 2=10m, 3=20m, 4=30m, 5=Off).
    pub rk_sleep_code: Option<u8>,
    /// True for RK84 Single (`0057`) whose arrow `bIndex` values differ slightly from RK84 RGB (`c8/f3/10d`).
    pub rk_single_matrix: bool,
}

impl KeyboardState {
    /// Representative global actuation point (from `W` key slot 14, falling back to first active key).
    pub fn primary_key(&self) -> MagneticKeyConfig {
        self.keys
            .get(14)
            .copied()
            .or_else(|| self.keys.first().copied())
            .unwrap_or_default()
    }

    /// True if `A` (slot 9) and `D` (slot 21) are paired in SOCD / Snap Key mode (`mode == 7`).
    pub fn is_ad_socd_enabled(&self) -> bool {
        let a = self.keys.get(9).copied().unwrap_or_default();
        let d = self.keys.get(21).copied().unwrap_or_default();
        a.mode == 7 && a.socd_partner == 21 && d.mode == 7 && d.socd_partner == 9
    }

    /// True if `W` (slot 14) and `S` (slot 15) are paired in SOCD / Snap Key mode (`mode == 7`).
    pub fn is_ws_socd_enabled(&self) -> bool {
        let w = self.keys.get(14).copied().unwrap_or_default();
        let s = self.keys.get(15).copied().unwrap_or_default();
        w.mode == 7 && w.socd_partner == 15 && s.mode == 7 && s.socd_partner == 14
    }

    /// Count how many active keys have Rapid Trigger enabled.
    pub fn rapid_trigger_key_count(&self) -> usize {
        self.keys
            .iter()
            .enumerate()
            .filter(|&(i, k)| {
                self.keymap.get(i).is_some_and(|e| *e != [0, 0, 0, 0]) && k.rapid_trigger
            })
            .count()
    }

    /// Build default 128-slot keymap & magnetic state for a given layout/protocol (used in Demo & fallback).
    pub fn default_for(
        layout: KeyboardLayoutKind,
        proto: KeyboardProtocol,
        firmware_device_id: u32,
        is_dongle: bool,
    ) -> Self {
        let mut keymap = vec![[0u8; 4]; 128];
        let pairs: &[(usize, [u8; 4])] = match (layout, proto) {
            (KeyboardLayoutKind::Layout60, _) => &[
                (1, [0, 0, 41, 0]),  (2, [0, 0, 43, 0]),  (3, [0, 0, 57, 0]),  (4, [0, 0, 225, 0]), (5, [0, 0, 224, 0]),
                (7, [0, 0, 30, 0]),  (8, [0, 0, 20, 0]),  (9, [0, 0, 4, 0]),
                (13, [0, 0, 31, 0]), (14, [0, 0, 26, 0]), (15, [0, 0, 22, 0]), (16, [0, 0, 29, 0]), (17, [0, 0, 227, 0]),
                (19, [0, 0, 32, 0]), (20, [0, 0, 8, 0]),  (21, [0, 0, 7, 0]),  (22, [0, 0, 27, 0]), (23, [0, 0, 226, 0]),
                (25, [0, 0, 33, 0]), (26, [0, 0, 21, 0]), (27, [0, 0, 9, 0]),  (28, [0, 0, 6, 0]),
                (31, [0, 0, 34, 0]), (32, [0, 0, 23, 0]), (33, [0, 0, 10, 0]), (34, [0, 0, 25, 0]),
                (37, [0, 0, 35, 0]), (38, [0, 0, 28, 0]), (39, [0, 0, 11, 0]), (40, [0, 0, 5, 0]),  (41, [0, 0, 44, 0]),
                (43, [0, 0, 36, 0]), (44, [0, 0, 24, 0]), (45, [0, 0, 13, 0]), (46, [0, 0, 17, 0]),
                (49, [0, 0, 37, 0]), (50, [0, 0, 12, 0]), (51, [0, 0, 14, 0]), (52, [0, 0, 16, 0]),
                (55, [0, 0, 38, 0]), (56, [0, 0, 18, 0]), (57, [0, 0, 15, 0]), (58, [0, 0, 54, 0]),
                (61, [0, 0, 39, 0]), (62, [0, 0, 19, 0]), (63, [0, 0, 51, 0]), (64, [0, 0, 55, 0]), (65, [0, 0, 230, 0]),
                (67, [0, 0, 45, 0]), (68, [0, 0, 47, 0]), (69, [0, 0, 52, 0]), (70, [0, 0, 56, 0]), (71, [10, 1, 0, 0]),
                (73, [0, 0, 46, 0]), (74, [0, 0, 48, 0]), (76, [0, 0, 229, 0]), (77, [0, 0, 101, 0]),
                (79, [0, 0, 42, 0]), (80, [0, 0, 49, 0]), (81, [0, 0, 40, 0]), (83, [0, 0, 228, 0]),
            ],
            (KeyboardLayoutKind::Layout75, KeyboardProtocol::Ry5088) => &[
                (0, [0, 0, 41, 0]),  (1, [0, 0, 53, 0]),  (2, [0, 0, 43, 0]),  (3, [0, 0, 57, 0]),  (4, [0, 0, 225, 0]), (5, [0, 0, 224, 0]),
                (6, [0, 0, 58, 0]),  (7, [0, 0, 30, 0]),  (8, [0, 0, 20, 0]),  (9, [0, 0, 4, 0]),
                (12, [0, 0, 59, 0]), (13, [0, 0, 31, 0]), (14, [0, 0, 26, 0]), (15, [0, 0, 22, 0]), (16, [0, 0, 29, 0]), (17, [0, 0, 227, 0]),
                (18, [0, 0, 60, 0]), (19, [0, 0, 32, 0]), (20, [0, 0, 8, 0]),  (21, [0, 0, 7, 0]),  (22, [0, 0, 27, 0]), (23, [0, 0, 226, 0]),
                (24, [0, 0, 61, 0]), (25, [0, 0, 33, 0]), (26, [0, 0, 21, 0]), (27, [0, 0, 9, 0]),  (28, [0, 0, 6, 0]),
                (30, [0, 0, 62, 0]), (31, [0, 0, 34, 0]), (32, [0, 0, 23, 0]), (33, [0, 0, 10, 0]), (34, [0, 0, 25, 0]),
                (36, [0, 0, 63, 0]), (37, [0, 0, 35, 0]), (38, [0, 0, 28, 0]), (39, [0, 0, 11, 0]), (40, [0, 0, 5, 0]),  (41, [0, 0, 44, 0]),
                (42, [0, 0, 64, 0]), (43, [0, 0, 36, 0]), (44, [0, 0, 24, 0]), (45, [0, 0, 13, 0]), (46, [0, 0, 17, 0]),
                (48, [0, 0, 65, 0]), (49, [0, 0, 37, 0]), (50, [0, 0, 12, 0]), (51, [0, 0, 14, 0]), (52, [0, 0, 16, 0]),
                (54, [0, 0, 66, 0]), (55, [0, 0, 38, 0]), (56, [0, 0, 18, 0]), (57, [0, 0, 15, 0]), (58, [0, 0, 54, 0]), (59, [0, 0, 230, 0]),
                (60, [0, 0, 67, 0]), (61, [0, 0, 39, 0]), (62, [0, 0, 19, 0]), (63, [0, 0, 51, 0]), (64, [0, 0, 55, 0]), (65, [10, 1, 0, 0]),
                (66, [0, 0, 68, 0]), (67, [0, 0, 45, 0]), (68, [0, 0, 47, 0]), (69, [0, 0, 52, 0]), (70, [0, 0, 56, 0]), (71, [0, 0, 228, 0]),
                (72, [0, 0, 69, 0]), (73, [0, 0, 46, 0]), (74, [0, 0, 48, 0]), (76, [0, 0, 229, 0]), (77, [0, 0, 80, 0]),
                (78, [0, 0, 76, 0]), (79, [0, 0, 42, 0]), (80, [0, 0, 49, 0]), (81, [0, 0, 40, 0]), (82, [0, 0, 82, 0]), (83, [0, 0, 81, 0]),
                (85, [0, 0, 74, 0]), (86, [0, 0, 75, 0]), (87, [0, 0, 78, 0]), (88, [0, 0, 77, 0]), (89, [0, 0, 79, 0]),
            ],
            (KeyboardLayoutKind::Layout75, KeyboardProtocol::Yc3121) => &[
                (0, [0, 0, 41, 0]),  (1, [0, 0, 53, 0]),  (2, [0, 0, 43, 0]),  (3, [0, 0, 57, 0]),  (4, [0, 0, 225, 0]), (5, [0, 0, 224, 0]),
                (7, [0, 0, 30, 0]),  (8, [0, 0, 20, 0]),  (9, [0, 0, 4, 0]),
                (12, [0, 0, 58, 0]), (13, [0, 0, 31, 0]), (14, [0, 0, 26, 0]), (15, [0, 0, 22, 0]), (16, [0, 0, 29, 0]), (17, [0, 0, 227, 0]),
                (18, [0, 0, 59, 0]), (19, [0, 0, 32, 0]), (20, [0, 0, 8, 0]),  (21, [0, 0, 7, 0]),  (22, [0, 0, 27, 0]), (23, [0, 0, 226, 0]),
                (24, [0, 0, 60, 0]), (25, [0, 0, 33, 0]), (26, [0, 0, 21, 0]), (27, [0, 0, 9, 0]),  (28, [0, 0, 6, 0]),
                (30, [0, 0, 61, 0]), (31, [0, 0, 34, 0]), (32, [0, 0, 23, 0]), (33, [0, 0, 10, 0]), (34, [0, 0, 25, 0]), (35, [0, 0, 44, 0]),
                (36, [0, 0, 62, 0]), (37, [0, 0, 35, 0]), (38, [0, 0, 28, 0]), (39, [0, 0, 11, 0]), (40, [0, 0, 5, 0]),
                (42, [0, 0, 63, 0]), (43, [0, 0, 36, 0]), (44, [0, 0, 24, 0]), (45, [0, 0, 13, 0]), (46, [0, 0, 17, 0]),
                (48, [0, 0, 64, 0]), (49, [0, 0, 37, 0]), (50, [0, 0, 12, 0]), (51, [0, 0, 14, 0]), (52, [0, 0, 16, 0]), (53, [0, 0, 230, 0]),
                (54, [0, 0, 65, 0]), (55, [0, 0, 38, 0]), (56, [0, 0, 18, 0]), (57, [0, 0, 15, 0]), (58, [0, 0, 54, 0]), (59, [10, 1, 0, 0]),
                (60, [0, 0, 66, 0]), (61, [0, 0, 39, 0]), (62, [0, 0, 19, 0]), (63, [0, 0, 51, 0]), (64, [0, 0, 55, 0]), (65, [0, 0, 228, 0]),
                (66, [0, 0, 67, 0]), (67, [0, 0, 45, 0]), (68, [0, 0, 47, 0]), (69, [0, 0, 52, 0]), (70, [0, 0, 56, 0]),
                (72, [0, 0, 68, 0]), (73, [0, 0, 46, 0]), (74, [0, 0, 48, 0]), (76, [0, 0, 229, 0]), (77, [0, 0, 80, 0]),
                (78, [0, 0, 69, 0]), (79, [0, 0, 42, 0]), (80, [0, 0, 49, 0]), (81, [0, 0, 40, 0]), (82, [0, 0, 82, 0]), (83, [0, 0, 81, 0]),
                (84, [0, 0, 76, 0]), (85, [0, 0, 74, 0]), (86, [0, 0, 75, 0]), (87, [0, 0, 78, 0]), (88, [0, 0, 77, 0]), (89, [0, 0, 79, 0]),
            ],
            (KeyboardLayoutKind::Layout75Compact84, _) | (_, KeyboardProtocol::RoyalKludge) => {
                return Self::default_rk84(firmware_device_id as u16);
            }
        };
        for &(slot, entry) in pairs {
            if slot < keymap.len() {
                keymap[slot] = entry;
            }
        }
        let is_ry = proto == KeyboardProtocol::Ry5088;
        Self {
            layout,
            proto,
            firmware_device_id,
            is_dongle,
            profile_index: 0,
            polling_rate_hz: if is_dongle { 1000 } else { 8000 },
            supported_polling_rates: if is_ry {
                vec![125, 250, 500, 1000, 2000, 4000, 8000]
            } else {
                vec![125, 500, 1000, 2000, 4000, 8000]
            },
            travel_step_um10: if is_ry { 1 } else { 10 },
            travel_scale: if is_ry { 100 } else { 10 },
            min_travel_um10: 10,
            max_travel_um10: if is_ry { 340 } else { 400 },
            supports_top_deadzone: is_ry,
            supports_rt_stabilizer: is_ry,
            mag_preset_mode: if is_ry { None } else { Some(0) },
            per_key_magnetism_supported: true,
            anti_mistouch: false,
            rt_stabilizer: 0,
            wasd_arrow_swap: false,
            win_key_lock: false,
            mac_mode: false,
            rgb: KeyboardRgbState::default(),
            side_rgb: None,
            sleep: KeyboardSleepConfig::default(),
            keys: vec![MagneticKeyConfig::default(); 128],
            sub_keymaps: [
                keymap.clone(),
                vec![[0u8; 4]; 128],
                vec![[0u8; 4]; 128],
                vec![[0u8; 4]; 128],
            ],
            keymap,
            fn_keymap: vec![[0u8; 4]; 128],
            macros: Vec::new(),
            dual_link_merged: false,
            supports_sleep_time: true,
            supports_fn_layer: true,
            supports_advanced_he: true,
            supports_macros: true,
            has_hall_effect: true,
            supports_rgb_color: true,
            supports_keymap: true,
            supports_per_key_rgb: false,
            max_brightness: 4,
            min_speed: 0,
            max_speed: 4,
            per_key_rgb: vec![(0, 0, 0); 128],
            rk_sleep_code: None,
            rk_single_matrix: false,
        }
    }

    /// Build default 84-key state for Royal Kludge RK84 Single (`0x0057`) or RK84 RGB (`0x00C8`/`0x00F3`/`0x010D`/`0x00F4`).
    pub fn default_rk84(product_id: u16) -> Self {
        let is_single = product_id == 0x0057;
        let mut keymap = vec![[0u8; 4]; 128];
        let common: &[(usize, [u8; 4])] = &[
            // Row 0
            (0, [0, 0, 41, 0]),  (6, [0, 0, 58, 0]),  (12, [0, 0, 59, 0]), (18, [0, 0, 60, 0]),
            (24, [0, 0, 61, 0]), (30, [0, 0, 62, 0]), (36, [0, 0, 63, 0]), (42, [0, 0, 64, 0]),
            (48, [0, 0, 65, 0]), (54, [0, 0, 66, 0]), (60, [0, 0, 67, 0]), (66, [0, 0, 68, 0]),
            (72, [0, 0, 69, 0]), (78, [0, 0, 70, 0]), (84, [0, 0, 72, 0]), (90, [0, 0, 76, 0]),
            // Row 1
            (1, [0, 0, 53, 0]),  (7, [0, 0, 30, 0]),  (13, [0, 0, 31, 0]), (19, [0, 0, 32, 0]),
            (25, [0, 0, 33, 0]), (31, [0, 0, 34, 0]), (37, [0, 0, 35, 0]), (43, [0, 0, 36, 0]),
            (49, [0, 0, 37, 0]), (55, [0, 0, 38, 0]), (61, [0, 0, 39, 0]), (67, [0, 0, 45, 0]),
            (73, [0, 0, 46, 0]), (79, [0, 0, 42, 0]), (91, [0, 0, 74, 0]),
            // Row 2
            (2, [0, 0, 43, 0]),  (8, [0, 0, 20, 0]),  (14, [0, 0, 26, 0]), (20, [0, 0, 8, 0]),
            (26, [0, 0, 21, 0]), (32, [0, 0, 23, 0]), (38, [0, 0, 28, 0]), (44, [0, 0, 24, 0]),
            (50, [0, 0, 12, 0]), (56, [0, 0, 18, 0]), (62, [0, 0, 19, 0]), (68, [0, 0, 47, 0]),
            (74, [0, 0, 48, 0]), (80, [0, 0, 49, 0]), (92, [0, 0, 77, 0]),
            // Row 3
            (3, [0, 0, 57, 0]),  (9, [0, 0, 4, 0]),   (15, [0, 0, 22, 0]), (21, [0, 0, 7, 0]),
            (27, [0, 0, 9, 0]),  (33, [0, 0, 10, 0]), (39, [0, 0, 11, 0]), (45, [0, 0, 13, 0]),
            (51, [0, 0, 14, 0]), (57, [0, 0, 15, 0]), (63, [0, 0, 51, 0]), (69, [0, 0, 52, 0]),
            (81, [0, 0, 40, 0]), (93, [0, 0, 75, 0]),
            // Row 4 (except Up)
            (4, [0, 0, 225, 0]), (10, [0, 0, 29, 0]), (16, [0, 0, 27, 0]), (22, [0, 0, 6, 0]),
            (28, [0, 0, 25, 0]), (34, [0, 0, 5, 0]),  (40, [0, 0, 17, 0]), (46, [0, 0, 16, 0]),
            (52, [0, 0, 54, 0]), (58, [0, 0, 55, 0]), (64, [0, 0, 56, 0]), (70, [0, 0, 229, 0]),
            (94, [0, 0, 78, 0]),
            // Row 5 (except Left/Down)
            (5, [0, 0, 224, 0]), (11, [0, 0, 227, 0]), (17, [0, 0, 226, 0]), (35, [0, 0, 44, 0]),
            (53, [0, 0, 230, 0]), (59, [10, 1, 0, 0]), (65, [0, 0, 228, 0]), (95, [0, 0, 79, 0]),
        ];
        for &(slot, entry) in common {
            keymap[slot] = entry;
        }
        if is_single {
            keymap[82] = [0, 0, 82, 0]; // Up
            keymap[71] = [0, 0, 80, 0]; // Left
            keymap[83] = [0, 0, 81, 0]; // Down
        } else {
            keymap[88] = [0, 0, 82, 0]; // Up
            keymap[83] = [0, 0, 80, 0]; // Left
            keymap[89] = [0, 0, 81, 0]; // Down
        }

        let default_led = if is_single { (0xFF, 0xFF, 0xFF) } else { (0x38, 0x98, 0xFF) };
        let mut per_key_rgb = vec![(0u8, 0u8, 0u8); 128];
        for (i, entry) in keymap.iter().enumerate() {
            if *entry != [0, 0, 0, 0] {
                per_key_rgb[i] = default_led;
            }
        }

        Self {
            layout: KeyboardLayoutKind::Layout75Compact84,
            proto: KeyboardProtocol::RoyalKludge,
            firmware_device_id: product_id as u32,
            is_dongle: false,
            profile_index: 0,
            polling_rate_hz: 1000,
            supported_polling_rates: vec![1000],
            travel_step_um10: 10,
            travel_scale: 10,
            min_travel_um10: 10,
            max_travel_um10: 400,
            supports_top_deadzone: false,
            supports_rt_stabilizer: false,
            mag_preset_mode: None,
            per_key_magnetism_supported: false,
            anti_mistouch: false,
            rt_stabilizer: 0,
            wasd_arrow_swap: false,
            win_key_lock: false,
            mac_mode: false,
            rgb: KeyboardRgbState {
                mode: if is_single { 17 } else { 1 }, // 17 = Steady, 1 = Neon Stream
                brightness: 4,
                speed: 3,
                color: if is_single { (0xE2, 0xF0, 0xFF) } else { (0x38, 0x98, 0xFF) },
                dazzle: !is_single,
                option: 0,
            },
            side_rgb: None,
            sleep: KeyboardSleepConfig::default(),
            keys: vec![MagneticKeyConfig::default(); 128],
            sub_keymaps: [
                keymap.clone(),
                vec![[0u8; 4]; 128],
                vec![[0u8; 4]; 128],
                vec![[0u8; 4]; 128],
            ],
            keymap,
            fn_keymap: vec![[0u8; 4]; 128],
            macros: Vec::new(),
            dual_link_merged: false,
            supports_sleep_time: true,
            supports_fn_layer: !is_single,
            supports_advanced_he: false,
            supports_macros: false,
            has_hall_effect: false,
            supports_rgb_color: !is_single,
            supports_keymap: !is_single,
            supports_per_key_rgb: true,
            max_brightness: 5,
            min_speed: 1,
            max_speed: 5,
            per_key_rgb,
            rk_sleep_code: Some(1), // 5 min
            rk_single_matrix: is_single,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeviceState {
    pub id: String,
    pub name: String,
    pub product_name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    #[allow(dead_code)]
    pub protocol: &'static str,
    pub category: DeviceCategory,
    pub sensor: SensorKind,
    pub cid_mid: Option<(u8, u8)>,
    pub connection: ConnectionKind,
    pub online: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub voltage_mv: Option<u16>,
    pub firmware: String,
    pub dongle_firmware: Option<String>,
    pub serial: String,
    pub has_dpi_led: bool,
    #[allow(dead_code)]
    pub has_long_range: bool,
    #[allow(dead_code)]
    pub is_demo: bool,
    pub settings: MouseSettings,
    pub keyboard: Option<KeyboardState>,
    pub last_synced_label: String,
}

impl DeviceState {
    pub fn is_keyboard(&self) -> bool {
        self.category == DeviceCategory::Keyboard && self.keyboard.is_some()
    }
    pub fn supported_polling_rates(&self) -> &'static [u32] {
        match self.connection.max_polling_rate() {
            8000 => &[125, 250, 500, 1000, 2000, 4000, 8000],
            4000 => &[125, 250, 500, 1000, 2000, 4000],
            2000 => &[125, 250, 500, 1000, 2000],
            _ => &[125, 250, 500, 1000],
        }
    }

    #[allow(dead_code)]
    pub fn model_subtitle(&self) -> String {
        format!(
            "{} · VID {:04X} PID {:04X}",
            self.sensor.label(),
            self.vendor_id,
            self.product_id
        )
    }

    pub fn battery_life_estimate(&self) -> Option<BatteryLifeEstimate> {
        let (cid, mid) = self.cid_mid?;
        lookup_battery_life(
            self.protocol,
            cid,
            mid,
            &self.firmware,
            self.settings.sensor_mode,
        )
    }

    pub fn remaining_battery_estimate(&self) -> Option<RemainingBatteryEstimate> {
        let est = self.battery_life_estimate()?;
        let pct = self.battery?;
        Some(est.estimate_remaining(pct, self.settings.polling_rate_hz))
    }

    pub fn supports_polling_rate_bind(&self) -> bool {
        !(self.protocol.contains("BitMouse") || self.protocol.contains("NearLink"))
    }
}

#[derive(Clone, Debug)]
pub enum DeviceCommand {
    SetActiveDpiStage { device_id: String, stage_index: usize },
    SetStageDpi { device_id: String, stage_index: usize, dpi: u32 },
    #[allow(dead_code)]
    SetStageColor { device_id: String, stage_index: usize, color: (u8, u8, u8) },
    SetPollingRate { device_id: String, hz: u32 },
    SetProfile { device_id: String, profile: u8 },
    SetMotionSync { device_id: String, enabled: bool },
    SetRippleControl { device_id: String, enabled: bool },
    SetAngleSnapping { device_id: String, enabled: bool },
    SetDebounceMs { device_id: String, ms: u8 },
    SetLod { device_id: String, level: u8 },
    SetSleep { device_id: String, enabled: bool, secs: u16 },
    SetSensorMode { device_id: String, mode: u8 },
    #[allow(dead_code)]
    SetLongRange { device_id: String, enabled: bool },
    SetDpiLed {
        device_id: String,
        enabled: bool,
        mode: u8,
        brightness: u8,
        speed: u8,
    },
    SetButtonBinding {
        device_id: String,
        slot: ButtonSlot,
        binding: ButtonBinding,
    },
    KbSetGlobalActuation {
        device_id: String,
        actuation_um10: u16,
    },
    KbSetGlobalRapidTrigger {
        device_id: String,
        enabled: bool,
        press_um10: u16,
        release_um10: u16,
    },
    KbSetGlobalDeadzone {
        device_id: String,
        bottom_um10: u16,
        top_um10: u16,
    },
    KbSetKeyMagnetism {
        device_id: String,
        matrix_index: u8,
        config: MagneticKeyConfig,
    },
    KbSetSocdPair {
        device_id: String,
        key_a: u8,
        key_b: u8,
        enabled: bool,
    },
    KbSetRgb {
        device_id: String,
        rgb: KeyboardRgbState,
    },
    KbSetPerKeyRgb {
        device_id: String,
        colors: Vec<(u8, (u8, u8, u8))>,
    },
    KbSetRkSleep {
        device_id: String,
        sleep_code: u8,
    },
    KbSetOptions {
        device_id: String,
        win_lock: bool,
        mac_mode: bool,
        wasd_swap: bool,
        anti_mistouch: bool,
        rt_stabilizer: u8,
    },
    KbSetKeyBinding {
        device_id: String,
        matrix_index: u8,
        entry: [u8; 4],
    },
    #[allow(dead_code)]
    KbSetFnKeyBinding {
        device_id: String,
        matrix_index: u8,
        entry: [u8; 4],
    },
    KbSetMagPreset {
        device_id: String,
        preset: u8,
    },
    #[allow(dead_code)]
    KbSetSleepTime {
        device_id: String,
        sleep: KeyboardSleepConfig,
    },
    #[allow(dead_code)]
    KbSetSideRgb {
        device_id: String,
        rgb: KeyboardRgbState,
    },
    #[allow(dead_code)]
    KbSetDks {
        device_id: String,
        matrix_index: u8,
        config: DksConfig,
    },
    #[allow(dead_code)]
    KbSetModTap {
        device_id: String,
        matrix_index: u8,
        config: ModTapConfig,
    },
    #[allow(dead_code)]
    KbSetToggleKey {
        device_id: String,
        matrix_index: u8,
        hold_mode: bool,
        entry: [u8; 4],
    },
    #[allow(dead_code)]
    KbClearAdvancedKey {
        device_id: String,
        matrix_index: u8,
    },
    #[allow(dead_code)]
    KbWriteMacro {
        device_id: String,
        macro_slot: u8,
        macro_data: KeyboardMacro,
    },
    #[allow(dead_code)]
    KbFactoryReset {
        device_id: String,
    },
    KbCalibrateStart {
        device_id: String,
    },
    RefreshDevice { device_id: String },
    /// Silent background check + full state fetch triggered when opening a device card.
    SyncDeviceOnOpen { device_id: String },
    RescanAll,
}

/// Optional preview devices — ONLY shown when the user explicitly enters Demo Preview mode
/// while no physical mouse is connected. Never presented as real hardware.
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
        {
            let mut kb = KeyboardState::default_for(
                KeyboardLayoutKind::Layout75,
                KeyboardProtocol::Yc3121,
                1637,
                false,
            );
            for slot in [9usize, 14, 15, 21] {
                kb.keys[slot].actuation_um10 = 40;
                kb.keys[slot].rapid_trigger = true;
                kb.keys[slot].rt_press_um10 = 20;
                kb.keys[slot].rt_release_um10 = 20;
            }
            kb.mag_preset_mode = Some(3); // Custom (matches WASD 0.40mm + RT)
            kb.rgb = KeyboardRgbState {
                mode: 4,
                brightness: 4,
                speed: 3,
                color: (0x38, 0x98, 0xFF),
                dazzle: true,
                option: 0,
            };
            DeviceState {
                id: "demo-akko-mod007-he".into(),
                name: "Akko MOD 007 HE (Demo)".into(),
                product_name: "Akko Keyboard".into(),
                vendor_id: 0x3151,
                product_id: 0x5009,
                protocol: "Demo",
                category: DeviceCategory::Keyboard,
                sensor: SensorKind::Paw3950,
                cid_mid: None,
                connection: ConnectionKind::Wired8K,
                online: true,
                battery: Some(92),
                charging: false,
                voltage_mv: None,
                firmware: "v2.05".into(),
                dongle_firmware: Some("v1.04".into()),
                serial: "DEMO-MOD007HE".into(),
                has_dpi_led: false,
                has_long_range: false,
                is_demo: true,
                settings: MouseSettings::default(),
                keyboard: Some(kb),
                last_synced_label: "Demo mode".into(),
            }
        },
        {
            let mut kb = KeyboardState::default_for(
                KeyboardLayoutKind::Layout60,
                KeyboardProtocol::Ry5088,
                2304,
                false,
            );
            for slot in [9usize, 14, 15, 21] {
                kb.keys[slot].actuation_um10 = 20;
                kb.keys[slot].rapid_trigger = true;
                kb.keys[slot].rt_press_um10 = 10;
                kb.keys[slot].rt_release_um10 = 10;
            }
            kb.keys[9].mode = 7;
            kb.keys[9].socd_partner = 21;
            kb.keys[21].mode = 7;
            kb.keys[21].socd_partner = 9;
            kb.rgb = KeyboardRgbState {
                mode: 1,
                brightness: 4,
                speed: 3,
                color: (0x58, 0xC4, 0xFF),
                dazzle: false,
                option: 0,
            };
            DeviceState {
                id: "demo-monsgeek-fun60-pro".into(),
                name: "MonsGeek FUN60 PRO (Demo)".into(),
                product_name: "MonsGeek Keyboard".into(),
                vendor_id: 0x3151,
                product_id: 0x502D,
                protocol: "Demo",
                category: DeviceCategory::Keyboard,
                sensor: SensorKind::Paw3950,
                cid_mid: None,
                connection: ConnectionKind::Wired8K,
                online: true,
                battery: Some(88),
                charging: false,
                voltage_mv: None,
                firmware: "v3.12".into(),
                dongle_firmware: None,
                serial: "DEMO-FUN60PRO".into(),
                has_dpi_led: false,
                has_long_range: false,
                is_demo: true,
                settings: MouseSettings::default(),
                keyboard: Some(kb),
                last_synced_label: "Demo mode".into(),
            }
        },
        {
            let kb = KeyboardState::default_rk84(0x0057);
            DeviceState {
                id: "demo-rk84-single".into(),
                name: "Royal Kludge RK84 (Demo)".into(),
                product_name: "RK857 Single Backlight".into(),
                vendor_id: 0x258A,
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
                keyboard: Some(kb),
                last_synced_label: "Demo mode".into(),
            }
        },
        {
            let kb = KeyboardState::default_rk84(0x00C8);
            DeviceState {
                id: "demo-rk84-rgb".into(),
                name: "Royal Kludge RK84 RGB (Demo)".into(),
                product_name: "RK84N RGB".into(),
                vendor_id: 0x258A,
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
                keyboard: Some(kb),
                last_synced_label: "Demo mode".into(),
            }
        },
    ]
}
