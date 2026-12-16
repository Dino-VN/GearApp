//! Hardware-agnostic device models shared between HID drivers and the GPUI UI.
//!
//! Adding a new device category (keyboard, headset, etc.) or protocol driver
//! only requires implementing `drivers::DeviceDriver` and mapping into these types.

use crate::models::SensorKind;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MouseSettings {
    pub polling_rate_hz: u32,
    pub dpi_stages: Vec<DpiStage>,
    pub active_dpi_index: usize,
    pub max_dpi_stages: usize,
    pub profile_index: u8,
    /// Lift-off distance protocol value (ATK Hub v3 convention: 3 = 0.7mm, 1 = 1.0mm, 2 = 2.0mm).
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
    pub dpi_led_enabled: bool,
    pub dpi_led_mode: u8,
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
            dpi_led_enabled: true,
            dpi_led_mode: 1,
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
}

#[derive(Clone, Debug)]
pub enum DeviceCommand {
    SetActiveDpiStage { device_id: String, stage_index: usize },
    SetStageDpi { device_id: String, stage_index: usize, dpi: u32 },
    SetPollingRate { device_id: String, hz: u32 },
    SetProfile { device_id: String, profile: u8 },
    SetMotionSync { device_id: String, enabled: bool },
    SetRippleControl { device_id: String, enabled: bool },
    SetAngleSnapping { device_id: String, enabled: bool },
    SetDebounceMs { device_id: String, ms: u8 },
    SetLod { device_id: String, level: u8 },
    SetSleep { device_id: String, enabled: bool, secs: u16 },
    SetSensorMode { device_id: String, mode: u8 },
    SetDpiLed { device_id: String, enabled: bool, mode: u8 },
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
            is_demo: true,
            settings: MouseSettings {
                polling_rate_hz: 4000,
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
            is_demo: true,
            settings: MouseSettings {
                polling_rate_hz: 1000,
                active_dpi_index: 2,
                ..MouseSettings::default()
            },
            last_synced_label: "Demo mode".into(),
        },
    ]
}
