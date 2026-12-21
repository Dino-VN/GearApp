//! Hardware-agnostic device domain model shared between hardware providers and the UI.
//!
//! Layer 0 module: zero `hidapi`, zero `gpui`, zero provider/protocol imports.
//! Adding a new hardware vendor or protocol only requires implementing
//! `providers::DeviceDriver` and mapping into these types.

pub mod keyboard;
pub mod layout;
pub mod layout_gmk87;
pub mod layout_sinowealth;
pub mod mouse;

#[allow(unused_imports)]
pub use keyboard::stale_socd_partners;
pub use keyboard::{
    DksConfig, KeyboardLayoutKind, KeyboardMacro, KeyboardMacroEvent, KeyboardProtocol,
    KeyboardRgbState, KeyboardSleepConfig, KeyboardState, MagneticKeyConfig, ModTapConfig,
};
#[allow(unused_imports)]
pub use layout::{
    AULA_F75_ROWS, AULA_F99_ROWS, FUN60_ROWS, KeyCapDef, MCHOSE_G75_PRO_ROWS, MOD007_RY_ROWS,
    MOD007_YC_ROWS, RK84_RGB_ROWS, RK84_SINGLE_ROWS, cap_for_slot, default_entry,
    default_keymap_for_rows, default_slot_entry, is_modifier, layout_rows, layout_slots,
    slot_for_hid, slots_for_hid,
};
#[allow(unused_imports)]
pub use layout_gmk87::{
    GMK87_ROWS, GMK87_SLOT_KNOB_CCW, GMK87_SLOT_KNOB_CW, GMK87_SLOT_KNOB_PRESS,
};
#[allow(unused_imports)]
pub use layout_sinowealth::{
    AULA_F68_ROWS, AULA_F87_ROWS, AULA_F99_PRO_ROWS, MCHOSE_G75_V2_ROWS, MCHOSE_G87_ROWS,
    MCHOSE_G87_V2_ROWS, MCHOSE_G98_PRO_ROWS, MCHOSE_G98_ROWS, MCHOSE_G98_V2_ROWS, MCHOSE_GX87_ROWS,
    MCHOSE_K87_ROWS, MCHOSE_KX75_ROWS, MCHOSE_X75_ROWS, MCHOSE_X75_V2_ROWS, MCHOSE_Z75_ROWS,
};
pub use mouse::{
    BatteryLifeEstimate, ButtonBinding, ButtonSlot, DpiStage, LodMode, MouseSettings,
    RemainingBatteryEstimate, SensorKind,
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

#[derive(Clone, Debug, PartialEq, Eq)]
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

    pub fn is_logitech(&self) -> bool {
        self.vendor_id == 0x046D || self.protocol.contains("HID++")
    }

    pub fn supports_polling_rate_bind(&self) -> bool {
        !(self.protocol.contains("BitMouse")
            || self.protocol.contains("NearLink")
            || self.is_logitech())
    }

    pub fn supports_double_click_bind(&self) -> bool {
        !self.is_logitech()
    }

    pub fn supports_tilt_scroll_bind(&self) -> bool {
        self.is_logitech()
    }

    pub fn supports_dpi_shift_bind(&self) -> bool {
        self.is_logitech()
    }

    pub fn button_slots(&self) -> &'static [ButtonSlot] {
        if self.is_logitech() {
            &ButtonSlot::LOGITECH_G502
        } else {
            &ButtonSlot::ALL
        }
    }

    pub fn supports_mouse_debounce(&self) -> bool {
        !self.is_logitech()
    }

    pub fn supports_mouse_sensor_mode(&self) -> bool {
        !self.is_logitech()
    }

    pub fn supports_mouse_motion_sync(&self) -> bool {
        !self.is_logitech()
    }

    pub fn supports_mouse_ripple_control(&self) -> bool {
        !self.is_logitech()
    }

    pub fn supports_mouse_stage_colors(&self) -> bool {
        !self.is_logitech()
    }

    pub fn supports_mouse_sleep(&self) -> bool {
        !self.is_logitech() || !self.connection.is_wired()
    }

    pub fn mouse_profile_count(&self) -> u8 {
        self.settings.active_profile_count()
    }
}

#[derive(Clone, Debug)]
pub enum DeviceCommand {
    SetActiveDpiStage {
        device_id: String,
        stage_index: usize,
    },
    SetStageDpi {
        device_id: String,
        stage_index: usize,
        dpi: u32,
    },
    #[allow(dead_code)]
    SetStageColor {
        device_id: String,
        stage_index: usize,
        color: (u8, u8, u8),
    },
    SetPollingRate {
        device_id: String,
        hz: u32,
    },
    SetProfile {
        device_id: String,
        profile: u8,
    },
    SetMotionSync {
        device_id: String,
        enabled: bool,
    },
    SetRippleControl {
        device_id: String,
        enabled: bool,
    },
    SetAngleSnapping {
        device_id: String,
        enabled: bool,
    },
    SetDebounceMs {
        device_id: String,
        ms: u8,
    },
    SetLod {
        device_id: String,
        level: u8,
    },
    SetSleep {
        device_id: String,
        enabled: bool,
        secs: u16,
    },
    SetSensorMode {
        device_id: String,
        mode: u8,
    },
    #[allow(dead_code)]
    SetLongRange {
        device_id: String,
        enabled: bool,
    },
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
    KbSetAulaExtras {
        device_id: String,
        knob_mode: u8,
        side_bar_mode: u8,
    },
    KbSetAulaDebounce {
        device_id: String,
        level: u8,
    },
    KbSetLowLatency {
        device_id: String,
        enabled: bool,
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
    KbSetMagnetismReport {
        device_id: String,
        enabled: bool,
    },
    RefreshDevice {
        device_id: String,
    },
    /// Silent background check + full state fetch triggered when opening a device card.
    SyncDeviceOnOpen {
        device_id: String,
    },
    RescanAll,
}

impl DeviceCommand {
    /// Target device identifier, or `None` for global commands like [`DeviceCommand::RescanAll`].
    pub fn device_id(&self) -> Option<&str> {
        match self {
            Self::SetActiveDpiStage { device_id, .. }
            | Self::SetStageDpi { device_id, .. }
            | Self::SetStageColor { device_id, .. }
            | Self::SetPollingRate { device_id, .. }
            | Self::SetProfile { device_id, .. }
            | Self::SetMotionSync { device_id, .. }
            | Self::SetRippleControl { device_id, .. }
            | Self::SetAngleSnapping { device_id, .. }
            | Self::SetDebounceMs { device_id, .. }
            | Self::SetLod { device_id, .. }
            | Self::SetSleep { device_id, .. }
            | Self::SetSensorMode { device_id, .. }
            | Self::SetLongRange { device_id, .. }
            | Self::SetDpiLed { device_id, .. }
            | Self::SetButtonBinding { device_id, .. }
            | Self::KbSetGlobalActuation { device_id, .. }
            | Self::KbSetGlobalRapidTrigger { device_id, .. }
            | Self::KbSetGlobalDeadzone { device_id, .. }
            | Self::KbSetKeyMagnetism { device_id, .. }
            | Self::KbSetSocdPair { device_id, .. }
            | Self::KbSetRgb { device_id, .. }
            | Self::KbSetPerKeyRgb { device_id, .. }
            | Self::KbSetRkSleep { device_id, .. }
            | Self::KbSetAulaExtras { device_id, .. }
            | Self::KbSetAulaDebounce { device_id, .. }
            | Self::KbSetLowLatency { device_id, .. }
            | Self::KbSetOptions { device_id, .. }
            | Self::KbSetKeyBinding { device_id, .. }
            | Self::KbSetFnKeyBinding { device_id, .. }
            | Self::KbSetMagPreset { device_id, .. }
            | Self::KbSetSleepTime { device_id, .. }
            | Self::KbSetSideRgb { device_id, .. }
            | Self::KbSetDks { device_id, .. }
            | Self::KbSetModTap { device_id, .. }
            | Self::KbSetToggleKey { device_id, .. }
            | Self::KbClearAdvancedKey { device_id, .. }
            | Self::KbWriteMacro { device_id, .. }
            | Self::KbFactoryReset { device_id }
            | Self::KbCalibrateStart { device_id }
            | Self::KbSetMagnetismReport { device_id, .. }
            | Self::RefreshDevice { device_id }
            | Self::SyncDeviceOnOpen { device_id } => Some(device_id.as_str()),
            Self::RescanAll => None,
        }
    }
}
