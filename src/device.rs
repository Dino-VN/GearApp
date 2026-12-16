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

#[derive(Clone, Debug)]
pub struct DeviceState {
    pub id: String,
    pub name: String,
    pub product_name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    #[allow(dead_code)]
    pub protocol: &'static str,
    #[allow(dead_code)]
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
    pub last_synced_label: String,
}

impl DeviceState {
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
    RefreshDevice { device_id: String },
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
            last_synced_label: "Demo mode".into(),
        },
    ]
}
