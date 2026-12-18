#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod assets;
mod autostart;
mod device;
mod drivers;
mod hid_worker;
mod hotplug;
mod i18n;
mod keyboard_studio;
mod keyboard_ui;
mod models;
mod mouse_3d;
mod mouse_images;
mod settings;
mod single_instance;
mod studio_keyboard;
mod studio_modals;
mod studio_mouse;
mod studio_shell;
mod studio_state;
mod studio_theme;
mod theme;
mod tray;
mod updater;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use device::{
    ButtonBinding, ButtonSlot, DeviceCommand, DeviceState, KeyboardProtocol, KeyboardState,
    demo_devices,
};
use drivers::{BlockedDevice, request_hid_permission_macos};
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, FontWeight, Global, IntoElement,
    KeyBinding, KeyDownEvent, Menu, MenuItem, MouseButton, Pixels, Point, QuitMode, Render, Rgba,
    SharedString, Size, SystemNotification, Window, WindowBounds, WindowControlArea, WindowOptions,
    actions, div, point, prelude::*, px, rgb, size,
};

actions!(
    gearapp,
    [
        Quit,
        CloseWindow,
        MinimizeWindow,
        ToggleFullScreen,
        ExitFullScreen,
        OpenSettings,
    ]
);
use gpui_platform::application;
use hid_worker::{HidEvent, HidWorker};
use mouse_3d::{MouseMesh3D, MouseModelCache, RenderedMouse3D};
use mouse_images::MouseImageCache;
use settings::AppSettings;
use theme::*;
use tray::{GearTray, TrayAction};
use updater::{CURRENT_VERSION, ReleaseInfo, UpdateStatus};

fn button_slot_label(slot: ButtonSlot, lang: &str) -> String {
    match slot {
        ButtonSlot::Left => i18n::tr(lang, "buttons.slot_left"),
        ButtonSlot::Right => i18n::tr(lang, "buttons.slot_right"),
        ButtonSlot::Middle => i18n::tr(lang, "buttons.slot_middle"),
        ButtonSlot::Back => i18n::tr(lang, "buttons.slot_back"),
        ButtonSlot::Forward => i18n::tr(lang, "buttons.slot_forward"),
        ButtonSlot::Dpi => i18n::tr(lang, "buttons.slot_dpi"),
    }
}

fn hid_keycode_name(code: u8) -> String {
    match code {
        0x04..=0x1D => ((b'A' + (code - 0x04)) as char).to_string(),
        0x1E..=0x26 => ((b'1' + (code - 0x1E)) as char).to_string(),
        0x27 => "0".into(),
        0x28 => "Enter".into(),
        0x29 => "Esc".into(),
        0x2A => "Backspace".into(),
        0x2B => "Tab".into(),
        0x2C => "Space".into(),
        0x2D => "-".into(),
        0x2E => "=".into(),
        0x2F => "[".into(),
        0x30 => "]".into(),
        0x31 => "\\".into(),
        0x33 => ";".into(),
        0x34 => "'".into(),
        0x35 => "`".into(),
        0x36 => ",".into(),
        0x37 => ".".into(),
        0x38 => "/".into(),
        0x3A..=0x45 => format!("F{}", code - 0x3A + 1),
        0x49 => "Insert".into(),
        0x4A => "Home".into(),
        0x4B => "PageUp".into(),
        0x4C => "Delete".into(),
        0x4D => "End".into(),
        0x4E => "PageDown".into(),
        0x4F => "→".into(),
        0x50 => "←".into(),
        0x51 => "↓".into(),
        0x52 => "↑".into(),
        other => format!("Key 0x{other:02X}"),
    }
}

fn keystroke_to_hid_binding(ks: &gpui::Keystroke) -> Option<ButtonBinding> {
    let mut modifiers = 0u8;
    if ks.modifiers.control {
        modifiers |= 0x01;
    }
    if ks.modifiers.shift {
        modifiers |= 0x02;
    }
    if ks.modifiers.alt {
        modifiers |= 0x04;
    }
    if ks.modifiers.platform {
        modifiers |= 0x08;
    }
    let key = ks.key.to_ascii_lowercase();
    let keycode = match key.as_str() {
        "a" => 0x04,
        "b" => 0x05,
        "c" => 0x06,
        "d" => 0x07,
        "e" => 0x08,
        "f" => 0x09,
        "g" => 0x0A,
        "h" => 0x0B,
        "i" => 0x0C,
        "j" => 0x0D,
        "k" => 0x0E,
        "l" => 0x0F,
        "m" => 0x10,
        "n" => 0x11,
        "o" => 0x12,
        "p" => 0x13,
        "q" => 0x14,
        "r" => 0x15,
        "s" => 0x16,
        "t" => 0x17,
        "u" => 0x18,
        "v" => 0x19,
        "w" => 0x1A,
        "x" => 0x1B,
        "y" => 0x1C,
        "z" => 0x1D,
        "1" => 0x1E,
        "2" => 0x1F,
        "3" => 0x20,
        "4" => 0x21,
        "5" => 0x22,
        "6" => 0x23,
        "7" => 0x24,
        "8" => 0x25,
        "9" => 0x26,
        "0" => 0x27,
        "enter" | "numpadenter" => 0x28,
        "escape" => 0x29,
        "backspace" => 0x2A,
        "tab" => 0x2B,
        "space" => 0x2C,
        "-" => 0x2D,
        "=" => 0x2E,
        "[" => 0x2F,
        "]" => 0x30,
        "\\" => 0x31,
        ";" => 0x33,
        "'" => 0x34,
        "`" => 0x35,
        "," => 0x36,
        "." => 0x37,
        "/" => 0x38,
        "f1" => 0x3A,
        "f2" => 0x3B,
        "f3" => 0x3C,
        "f4" => 0x3D,
        "f5" => 0x3E,
        "f6" => 0x3F,
        "f7" => 0x40,
        "f8" => 0x41,
        "f9" => 0x42,
        "f10" => 0x43,
        "f11" => 0x44,
        "f12" => 0x45,
        "insert" => 0x49,
        "home" => 0x4A,
        "pageup" => 0x4B,
        "delete" => 0x4C,
        "end" => 0x4D,
        "pagedown" => 0x4E,
        "right" => 0x4F,
        "left" => 0x50,
        "down" => 0x51,
        "up" => 0x52,
        _ => return None,
    };
    Some(ButtonBinding::KeyCombo { modifiers, keycode })
}

fn button_binding_label(binding: ButtonBinding, lang: &str) -> String {
    match binding {
        ButtonBinding::LeftClick => i18n::tr(lang, "buttons.bind_left"),
        ButtonBinding::RightClick => i18n::tr(lang, "buttons.bind_right"),
        ButtonBinding::MiddleClick => i18n::tr(lang, "buttons.bind_middle"),
        ButtonBinding::SideBack => i18n::tr(lang, "buttons.bind_back"),
        ButtonBinding::SideForward => i18n::tr(lang, "buttons.bind_forward"),
        ButtonBinding::DoubleClick => i18n::tr(lang, "buttons.bind_double_click"),
        ButtonBinding::ScrollUp => i18n::tr(lang, "buttons.bind_scroll_up"),
        ButtonBinding::ScrollDown => i18n::tr(lang, "buttons.bind_scroll_down"),
        ButtonBinding::DpiCycle => i18n::tr(lang, "buttons.bind_dpi_cycle"),
        ButtonBinding::DpiUp => i18n::tr(lang, "buttons.bind_dpi_up"),
        ButtonBinding::DpiDown => i18n::tr(lang, "buttons.bind_dpi_down"),
        ButtonBinding::PollingRateCycle => i18n::tr(lang, "buttons.bind_polling_cycle"),
        ButtonBinding::ProfileCycle => i18n::tr(lang, "buttons.bind_profile_cycle"),
        ButtonBinding::PlayPause => i18n::tr(lang, "buttons.bind_play_pause"),
        ButtonBinding::NextTrack => i18n::tr(lang, "buttons.bind_next_track"),
        ButtonBinding::PrevTrack => i18n::tr(lang, "buttons.bind_prev_track"),
        ButtonBinding::VolumeUp => i18n::tr(lang, "buttons.bind_vol_up"),
        ButtonBinding::VolumeDown => i18n::tr(lang, "buttons.bind_vol_down"),
        ButtonBinding::Mute => i18n::tr(lang, "buttons.bind_mute"),
        ButtonBinding::Disabled => i18n::tr(lang, "buttons.bind_disabled"),
        ButtonBinding::KeyCombo { modifiers, keycode } => {
            let mut parts: Vec<String> = Vec::new();
            if (modifiers & 0x11) != 0 {
                parts.push("Ctrl".into());
            }
            if (modifiers & 0x22) != 0 {
                parts.push("Shift".into());
            }
            if (modifiers & 0x44) != 0 {
                parts.push("Alt".into());
            }
            if (modifiers & 0x88) != 0 {
                parts.push(
                    if cfg!(target_os = "macos") {
                        "Cmd"
                    } else {
                        "Win"
                    }
                    .into(),
                );
            }
            if keycode != 0 {
                parts.push(hid_keycode_name(keycode));
            }
            if parts.is_empty() {
                i18n::tr(lang, "buttons.bind_disabled")
            } else {
                parts.join(" + ")
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TestButton {
    Left = 0,
    Right = 1,
    Middle = 2,
    Back = 3,
    Forward = 4,
}

impl TestButton {
    const ALL: [Self; 5] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
    ];

    fn label(self, lang: &str) -> String {
        match self {
            Self::Left => i18n::tr(lang, "buttons.left"),
            Self::Right => i18n::tr(lang, "buttons.right"),
            Self::Middle => i18n::tr(lang, "buttons.middle"),
            Self::Back => i18n::tr(lang, "buttons.back"),
            Self::Forward => i18n::tr(lang, "buttons.forward"),
        }
    }
}

#[derive(Default)]
struct ButtonTesterState {
    pressed: [bool; 5],
    counts: [u32; 5],
    last_down: [Option<Instant>; 5],
    min_interval_ms: [Option<u32>; 5],
    chatter_hits: [u32; 5],
    scroll_up: u32,
    scroll_down: u32,
    last_scroll: Option<(i8, Instant)>,
    hovered: Option<TestButton>,
}

impl ButtonTesterState {
    fn on_down(&mut self, btn: TestButton) {
        let i = btn as usize;
        let now = Instant::now();
        if let Some(prev) = self.last_down[i] {
            let ms = now.saturating_duration_since(prev).as_millis().min(9999) as u32;
            self.min_interval_ms[i] = Some(self.min_interval_ms[i].map_or(ms, |m| m.min(ms)));
            if ms < 80 {
                self.chatter_hits[i] = self.chatter_hits[i].saturating_add(1);
            }
        }
        self.last_down[i] = Some(now);
        self.pressed[i] = true;
        self.counts[i] = self.counts[i].saturating_add(1);
    }

    fn on_up(&mut self, btn: TestButton) {
        self.pressed[btn as usize] = false;
    }

    fn on_scroll(&mut self, dy: f32) {
        if dy > 0.0 {
            self.scroll_up = self.scroll_up.saturating_add(1);
            self.last_scroll = Some((1, Instant::now()));
        } else if dy < 0.0 {
            self.scroll_down = self.scroll_down.saturating_add(1);
            self.last_scroll = Some((-1, Instant::now()));
        }
    }

    fn reset(&mut self) {
        let hovered = self.hovered;
        *self = Self::default();
        self.hovered = hovered;
    }

    fn recent_scroll_dir(&self) -> i8 {
        self.last_scroll
            .filter(|(_, at)| at.elapsed() < Duration::from_millis(320))
            .map(|(d, _)| d)
            .unwrap_or(0)
    }
}

enum UpdaterMsg {
    CheckFinished {
        result: Result<Option<ReleaseInfo>, String>,
        manual: bool,
    },
    InstallFinished(Result<String, String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum WriteKey {
    ActiveDpiStage(String),
    StageDpi(String, usize),
    StageColor(String, usize),
    PollingRate(String),
    Profile(String),
    MotionSync(String),
    RippleControl(String),
    AngleSnapping(String),
    DebounceMs(String),
    Lod(String),
    Sleep(String),
    SensorMode(String),
    LongRange(String),
    DpiLed(String),
    ButtonBinding(String, ButtonSlot),
    KbGlobalActuation(String),
    KbGlobalRapidTrigger(String),
    KbGlobalDeadzone(String),
    KbKeyMagnetism(String, u8),
    KbSocdPair(String, u8, u8),
    KbRgb(String),
    KbPerKeyRgb(String),
    KbRkSleep(String),
    KbOptions(String),
    KbKeyBinding(String, u8),
    KbFnKeyBinding(String, u8),
    KbMagPreset(String),
    KbSleepTime(String),
    KbSideRgb(String),
    KbAdvancedKey(String, u8),
    KbMacro(String, u8),
}

impl WriteKey {
    fn device_id(&self) -> &str {
        match self {
            Self::ActiveDpiStage(id)
            | Self::StageDpi(id, _)
            | Self::StageColor(id, _)
            | Self::PollingRate(id)
            | Self::Profile(id)
            | Self::MotionSync(id)
            | Self::RippleControl(id)
            | Self::AngleSnapping(id)
            | Self::DebounceMs(id)
            | Self::Lod(id)
            | Self::Sleep(id)
            | Self::SensorMode(id)
            | Self::LongRange(id)
            | Self::DpiLed(id)
            | Self::ButtonBinding(id, _)
            | Self::KbGlobalActuation(id)
            | Self::KbGlobalRapidTrigger(id)
            | Self::KbGlobalDeadzone(id)
            | Self::KbKeyMagnetism(id, _)
            | Self::KbSocdPair(id, _, _)
            | Self::KbRgb(id)
            | Self::KbPerKeyRgb(id)
            | Self::KbRkSleep(id)
            | Self::KbOptions(id)
            | Self::KbKeyBinding(id, _)
            | Self::KbFnKeyBinding(id, _)
            | Self::KbMagPreset(id)
            | Self::KbSleepTime(id)
            | Self::KbSideRgb(id)
            | Self::KbAdvancedKey(id, _)
            | Self::KbMacro(id, _) => id.as_str(),
        }
    }

    fn is_dpi_or_profile(&self) -> bool {
        matches!(
            self,
            Self::ActiveDpiStage(_) | Self::StageDpi(_, _) | Self::Profile(_)
        )
    }
}

fn write_key_for(cmd: &DeviceCommand) -> Option<WriteKey> {
    match cmd {
        DeviceCommand::SetActiveDpiStage { device_id, .. } => {
            Some(WriteKey::ActiveDpiStage(device_id.clone()))
        }
        DeviceCommand::SetStageDpi {
            device_id,
            stage_index,
            ..
        } => Some(WriteKey::StageDpi(device_id.clone(), *stage_index)),
        DeviceCommand::SetStageColor {
            device_id,
            stage_index,
            ..
        } => Some(WriteKey::StageColor(device_id.clone(), *stage_index)),
        DeviceCommand::SetPollingRate { device_id, .. } => {
            Some(WriteKey::PollingRate(device_id.clone()))
        }
        DeviceCommand::SetProfile { device_id, .. } => Some(WriteKey::Profile(device_id.clone())),
        DeviceCommand::SetMotionSync { device_id, .. } => {
            Some(WriteKey::MotionSync(device_id.clone()))
        }
        DeviceCommand::SetRippleControl { device_id, .. } => {
            Some(WriteKey::RippleControl(device_id.clone()))
        }
        DeviceCommand::SetAngleSnapping { device_id, .. } => {
            Some(WriteKey::AngleSnapping(device_id.clone()))
        }
        DeviceCommand::SetDebounceMs { device_id, .. } => {
            Some(WriteKey::DebounceMs(device_id.clone()))
        }
        DeviceCommand::SetLod { device_id, .. } => Some(WriteKey::Lod(device_id.clone())),
        DeviceCommand::SetSleep { device_id, .. } => Some(WriteKey::Sleep(device_id.clone())),
        DeviceCommand::SetSensorMode { device_id, .. } => {
            Some(WriteKey::SensorMode(device_id.clone()))
        }
        DeviceCommand::SetLongRange { device_id, .. } => {
            Some(WriteKey::LongRange(device_id.clone()))
        }
        DeviceCommand::SetDpiLed { device_id, .. } => Some(WriteKey::DpiLed(device_id.clone())),
        DeviceCommand::SetButtonBinding {
            device_id, slot, ..
        } => Some(WriteKey::ButtonBinding(device_id.clone(), *slot)),
        DeviceCommand::KbSetGlobalActuation { device_id, .. } => {
            Some(WriteKey::KbGlobalActuation(device_id.clone()))
        }
        DeviceCommand::KbSetGlobalRapidTrigger { device_id, .. } => {
            Some(WriteKey::KbGlobalRapidTrigger(device_id.clone()))
        }
        DeviceCommand::KbSetGlobalDeadzone { device_id, .. } => {
            Some(WriteKey::KbGlobalDeadzone(device_id.clone()))
        }
        DeviceCommand::KbSetKeyMagnetism {
            device_id,
            matrix_index,
            ..
        } => Some(WriteKey::KbKeyMagnetism(device_id.clone(), *matrix_index)),
        DeviceCommand::KbSetSocdPair {
            device_id,
            key_a,
            key_b,
            ..
        } => Some(WriteKey::KbSocdPair(
            device_id.clone(),
            (*key_a).min(*key_b),
            (*key_a).max(*key_b),
        )),
        DeviceCommand::KbSetRgb { device_id, .. } => Some(WriteKey::KbRgb(device_id.clone())),
        DeviceCommand::KbSetPerKeyRgb { device_id, .. } => {
            Some(WriteKey::KbPerKeyRgb(device_id.clone()))
        }
        DeviceCommand::KbSetRkSleep { device_id, .. } => {
            Some(WriteKey::KbRkSleep(device_id.clone()))
        }
        DeviceCommand::KbSetOptions { device_id, .. } => {
            Some(WriteKey::KbOptions(device_id.clone()))
        }
        DeviceCommand::KbSetKeyBinding {
            device_id,
            matrix_index,
            ..
        } => Some(WriteKey::KbKeyBinding(device_id.clone(), *matrix_index)),
        DeviceCommand::KbSetFnKeyBinding {
            device_id,
            matrix_index,
            ..
        } => Some(WriteKey::KbFnKeyBinding(device_id.clone(), *matrix_index)),
        DeviceCommand::KbSetMagPreset { device_id, .. } => {
            Some(WriteKey::KbMagPreset(device_id.clone()))
        }
        DeviceCommand::KbSetSleepTime { device_id, .. } => {
            Some(WriteKey::KbSleepTime(device_id.clone()))
        }
        DeviceCommand::KbSetSideRgb { device_id, .. } => {
            Some(WriteKey::KbSideRgb(device_id.clone()))
        }
        DeviceCommand::KbSetDks {
            device_id,
            matrix_index,
            ..
        }
        | DeviceCommand::KbSetModTap {
            device_id,
            matrix_index,
            ..
        }
        | DeviceCommand::KbSetToggleKey {
            device_id,
            matrix_index,
            ..
        }
        | DeviceCommand::KbClearAdvancedKey {
            device_id,
            matrix_index,
        } => Some(WriteKey::KbAdvancedKey(device_id.clone(), *matrix_index)),
        DeviceCommand::KbWriteMacro {
            device_id,
            macro_slot,
            ..
        } => Some(WriteKey::KbMacro(device_id.clone(), *macro_slot)),
        DeviceCommand::KbFactoryReset { .. }
        | DeviceCommand::KbCalibrateStart { .. }
        | DeviceCommand::RefreshDevice { .. }
        | DeviceCommand::SyncDeviceOnOpen { .. }
        | DeviceCommand::RescanAll => None,
    }
}

fn write_debounce_delay(cmd: &DeviceCommand) -> Duration {
    match cmd {
        // Rapid stepper / slider / multi-click controls wait slightly longer so
        // fast bursts commit as one single HID write when the user pauses.
        DeviceCommand::SetStageDpi { .. }
        | DeviceCommand::SetLod { .. }
        | DeviceCommand::SetStageColor { .. }
        | DeviceCommand::SetDebounceMs { .. }
        | DeviceCommand::SetSleep { .. }
        | DeviceCommand::SetDpiLed { .. }
        | DeviceCommand::KbSetGlobalActuation { .. }
        | DeviceCommand::KbSetGlobalRapidTrigger { .. }
        | DeviceCommand::KbSetGlobalDeadzone { .. }
        | DeviceCommand::KbSetKeyMagnetism { .. }
        | DeviceCommand::KbSetRgb { .. }
        | DeviceCommand::KbSetPerKeyRgb { .. } => Duration::from_millis(220),
        DeviceCommand::SetProfile { .. } => Duration::from_millis(160),
        _ => Duration::from_millis(140),
    }
}

const IN_FLIGHT_SHIELD: Duration = Duration::from_millis(1400);

fn apply_command_to_devices(devices: &mut [DeviceState], cmd: &DeviceCommand) {
    match cmd {
        DeviceCommand::SetActiveDpiStage {
            device_id,
            stage_index,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                let max = d.settings.active_stage_count().max(1);
                d.settings.active_dpi_index = (*stage_index).min(max - 1);
            }
        }
        DeviceCommand::SetStageDpi {
            device_id,
            stage_index,
            dpi,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(s) = d.settings.dpi_stages.get_mut(*stage_index)
            {
                s.x = *dpi;
                s.y = *dpi;
            }
        }
        DeviceCommand::SetStageColor {
            device_id,
            stage_index,
            color,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(s) = d.settings.dpi_stages.get_mut(*stage_index)
            {
                s.color = *color;
            }
        }
        DeviceCommand::SetPollingRate { device_id, hz } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.polling_rate_hz = *hz;
                if let Some(kb) = &mut d.keyboard {
                    kb.polling_rate_hz = *hz;
                }
            }
        }
        DeviceCommand::SetProfile { device_id, profile } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.profile_index = *profile;
                if let Some(kb) = &mut d.keyboard {
                    kb.profile_index = (*profile).min(3);
                }
            }
        }
        DeviceCommand::SetMotionSync { device_id, enabled } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.motion_sync = *enabled;
            }
        }
        DeviceCommand::SetRippleControl { device_id, enabled } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.ripple_control = *enabled;
            }
        }
        DeviceCommand::SetAngleSnapping { device_id, enabled } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.angle_snapping = *enabled;
            }
        }
        DeviceCommand::SetDebounceMs { device_id, ms } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.debounce_ms = *ms;
            }
        }
        DeviceCommand::SetLod { device_id, level } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.lod_level = *level;
            }
        }
        DeviceCommand::SetSleep {
            device_id,
            enabled,
            secs,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.sleep_enabled = *enabled;
                d.settings.sleep_secs = *secs;
            }
        }
        DeviceCommand::SetSensorMode { device_id, mode } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.sensor_mode = (*mode).min(2);
            }
        }
        DeviceCommand::SetLongRange { device_id, enabled } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.long_range_mode = *enabled;
            }
        }
        DeviceCommand::SetDpiLed {
            device_id,
            enabled,
            mode,
            brightness,
            speed,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.dpi_led_enabled = *enabled;
                d.settings.dpi_led_mode = *mode;
                d.settings.dpi_led_brightness = (*brightness).min(2);
                d.settings.dpi_led_speed = (*speed).min(2);
            }
        }
        DeviceCommand::SetButtonBinding {
            device_id,
            slot,
            binding,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id) {
                d.settings.button_bindings[slot.index()] = *binding;
            }
        }
        DeviceCommand::KbSetGlobalActuation {
            device_id,
            actuation_um10,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let v = (*actuation_um10).clamp(kb.min_travel_um10, kb.max_travel_um10);
                for k in &mut kb.keys {
                    k.actuation_um10 = v;
                }
            }
        }
        DeviceCommand::KbSetGlobalRapidTrigger {
            device_id,
            enabled,
            press_um10,
            release_um10,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let step = kb.travel_step_um10;
                let p = (*press_um10).clamp(step, 250);
                let r = (*release_um10).clamp(step, 250);
                for k in &mut kb.keys {
                    k.rapid_trigger = *enabled;
                    k.rt_press_um10 = p;
                    k.rt_release_um10 = r;
                }
            }
        }
        DeviceCommand::KbSetGlobalDeadzone {
            device_id,
            bottom_um10,
            top_um10,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let bot = (*bottom_um10).min(100);
                let top = (*top_um10).min(100);
                let supports_top = kb.supports_top_deadzone;
                for k in &mut kb.keys {
                    k.bottom_deadzone_um10 = bot;
                    if supports_top {
                        k.top_deadzone_um10 = top;
                    }
                }
            }
        }
        DeviceCommand::KbSetKeyMagnetism {
            device_id,
            matrix_index,
            config,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
                && let Some(slot) = kb.keys.get_mut(*matrix_index as usize)
            {
                *slot = *config;
            }
        }
        DeviceCommand::KbSetSocdPair {
            device_id,
            key_a,
            key_b,
            enabled,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let (a, b) = ((*key_a as usize).min(127), (*key_b as usize).min(127));
                kb.keys[a].mode = if *enabled { 7 } else { 0 };
                kb.keys[a].socd_partner = if *enabled { *key_b } else { 0xFF };
                kb.keys[b].mode = if *enabled { 7 } else { 0 };
                kb.keys[b].socd_partner = if *enabled { *key_a } else { 0xFF };
            }
        }
        DeviceCommand::KbSetRgb { device_id, rgb } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                kb.rgb = *rgb;
            }
        }
        DeviceCommand::KbSetPerKeyRgb { device_id, colors } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                for &(slot, col) in colors {
                    if let Some(dst) = kb.per_key_rgb.get_mut(slot as usize) {
                        *dst = if kb.supports_rgb_color {
                            col
                        } else if (col.0 | col.1 | col.2) != 0 {
                            (0xFF, 0xFF, 0xFF)
                        } else {
                            (0, 0, 0)
                        };
                    }
                }
                kb.rgb.mode = 14;
                if kb.rgb.brightness == 0 {
                    kb.rgb.brightness = 4;
                }
            }
        }
        DeviceCommand::KbSetRkSleep {
            device_id,
            sleep_code,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                kb.rk_sleep_code = Some((*sleep_code).clamp(1, 5));
            }
        }
        DeviceCommand::KbSetOptions {
            device_id,
            win_lock,
            mac_mode,
            wasd_swap,
            anti_mistouch,
            rt_stabilizer,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                kb.win_key_lock = *win_lock;
                kb.mac_mode = *mac_mode;
                kb.wasd_arrow_swap = *wasd_swap;
                kb.anti_mistouch = *anti_mistouch;
                kb.rt_stabilizer = (*rt_stabilizer / 25).min(5) * 25;
            }
        }
        DeviceCommand::KbSetKeyBinding {
            device_id,
            matrix_index,
            entry,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
                && let Some(slot) = kb.keymap.get_mut(*matrix_index as usize)
            {
                *slot = *entry;
                kb.sub_keymaps[0][*matrix_index as usize] = *entry;
            }
        }
        DeviceCommand::KbSetFnKeyBinding {
            device_id,
            matrix_index,
            entry,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
                && let Some(slot) = kb.fn_keymap.get_mut(*matrix_index as usize)
            {
                *slot = *entry;
            }
        }
        DeviceCommand::KbSetMagPreset { device_id, preset } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let p = (*preset).min(3);
                kb.mag_preset_mode = Some(p);
                drivers::rongyuan::apply_yc3121_preset_to_keys(kb, p);
            }
        }
        DeviceCommand::KbSetSleepTime { device_id, sleep } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                kb.sleep = *sleep;
            }
        }
        DeviceCommand::KbSetSideRgb { device_id, rgb } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                kb.side_rgb = Some(*rgb);
            }
        }
        DeviceCommand::KbSetDks {
            device_id,
            matrix_index,
            config,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let idx = (*matrix_index as usize).min(127);
                for son in 0..4 {
                    kb.sub_keymaps[son][idx] = config.keys[son];
                }
                kb.keymap[idx] = config.keys[0];
                kb.keys[idx].mode = 2;
                kb.keys[idx].socd_partner = 0xFF;
                kb.keys[idx].dks_travel_um10 = config
                    .dynamic_travel_um10
                    .clamp(kb.min_travel_um10, kb.max_travel_um10);
                kb.keys[idx].dks_triggers = config.triggers;
            }
        }
        DeviceCommand::KbSetModTap {
            device_id,
            matrix_index,
            config,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let idx = (*matrix_index as usize).min(127);
                kb.sub_keymaps[0][idx] = config.hold_key;
                kb.sub_keymaps[1][idx] = config.tap_key;
                kb.keymap[idx] = config.hold_key;
                kb.keys[idx].mode = 3;
                kb.keys[idx].socd_partner = 0xFF;
                kb.keys[idx].mt_time_ms = (config.hold_ms / 10).clamp(1, 200) * 10;
            }
        }
        DeviceCommand::KbSetToggleKey {
            device_id,
            matrix_index,
            hold_mode,
            entry,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let idx = (*matrix_index as usize).min(127);
                kb.sub_keymaps[0][idx] = *entry;
                kb.keymap[idx] = *entry;
                kb.keys[idx].mode = if *hold_mode { 4 } else { 5 };
                kb.keys[idx].socd_partner = 0xFF;
            }
        }
        DeviceCommand::KbClearAdvancedKey {
            device_id,
            matrix_index,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let idx = (*matrix_index as usize).min(127);
                kb.keys[idx].mode = 0;
                kb.keys[idx].socd_partner = 0xFF;
            }
        }
        DeviceCommand::KbWriteMacro {
            device_id,
            macro_slot,
            macro_data,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                let slot = (*macro_slot).min(15);
                let mut m = macro_data.clone();
                m.index = slot;
                if let Some(existing) = kb.macros.iter_mut().find(|x| x.index == slot) {
                    *existing = m;
                } else {
                    kb.macros.push(m);
                    kb.macros.sort_by_key(|x| x.index);
                }
            }
        }
        DeviceCommand::KbFactoryReset { device_id } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                *kb = KeyboardState::default_for(
                    kb.layout,
                    kb.proto,
                    kb.firmware_device_id,
                    kb.is_dongle,
                );
            }
        }
        DeviceCommand::KbCalibrateStart { .. }
        | DeviceCommand::RefreshDevice { .. }
        | DeviceCommand::SyncDeviceOnOpen { .. }
        | DeviceCommand::RescanAll => {}
    }
}

fn command_matches_devices(devices: &[DeviceState], cmd: &DeviceCommand) -> bool {
    match cmd {
        DeviceCommand::SetActiveDpiStage {
            device_id,
            stage_index,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.active_dpi_index == *stage_index),
        DeviceCommand::SetStageDpi {
            device_id,
            stage_index,
            dpi,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.settings.dpi_stages.get(*stage_index))
            .is_some_and(|s| s.x == *dpi),
        DeviceCommand::SetStageColor {
            device_id,
            stage_index,
            color,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.settings.dpi_stages.get(*stage_index))
            .is_some_and(|s| s.color == *color),
        DeviceCommand::SetPollingRate { device_id, hz } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| {
                if let Some(kb) = &d.keyboard {
                    kb.polling_rate_hz == *hz
                } else {
                    d.settings.polling_rate_hz == *hz
                }
            }),
        DeviceCommand::SetProfile { device_id, profile } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| {
                if let Some(kb) = &d.keyboard {
                    kb.profile_index == *profile
                } else {
                    d.settings.profile_index == *profile
                }
            }),
        DeviceCommand::SetMotionSync { device_id, enabled } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.motion_sync == *enabled),
        DeviceCommand::SetRippleControl { device_id, enabled } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.ripple_control == *enabled),
        DeviceCommand::SetAngleSnapping { device_id, enabled } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.angle_snapping == *enabled),
        DeviceCommand::SetDebounceMs { device_id, ms } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.debounce_ms == *ms),
        DeviceCommand::SetLod { device_id, level } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.lod_level == *level),
        DeviceCommand::SetSleep {
            device_id,
            enabled,
            secs,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| {
                d.settings.sleep_enabled == *enabled && d.settings.sleep_secs == *secs
            }),
        DeviceCommand::SetSensorMode { device_id, mode } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.sensor_mode == (*mode).min(2)),
        DeviceCommand::SetLongRange { device_id, enabled } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.long_range_mode == *enabled),
        DeviceCommand::SetDpiLed {
            device_id,
            enabled,
            mode,
            brightness,
            speed,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| {
                d.settings.dpi_led_enabled == *enabled
                    && d.settings.dpi_led_mode == *mode
                    && d.settings.dpi_led_brightness == (*brightness).min(2)
                    && d.settings.dpi_led_speed == (*speed).min(2)
            }),
        DeviceCommand::SetButtonBinding {
            device_id,
            slot,
            binding,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .is_some_and(|d| d.settings.button_bindings[slot.index()] == *binding),
        DeviceCommand::KbSetGlobalActuation {
            device_id,
            actuation_um10,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.primary_key().actuation_um10 == *actuation_um10),
        DeviceCommand::KbSetGlobalRapidTrigger {
            device_id,
            enabled,
            press_um10,
            release_um10,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                let k = kb.primary_key();
                k.rapid_trigger == *enabled
                    && k.rt_press_um10 == *press_um10
                    && k.rt_release_um10 == *release_um10
            }),
        DeviceCommand::KbSetGlobalDeadzone {
            device_id,
            bottom_um10,
            top_um10,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                let k = kb.primary_key();
                k.bottom_deadzone_um10 == *bottom_um10
                    && (!kb.supports_top_deadzone || k.top_deadzone_um10 == *top_um10)
            }),
        DeviceCommand::KbSetKeyMagnetism {
            device_id,
            matrix_index,
            config,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .and_then(|kb| kb.keys.get(*matrix_index as usize))
            .is_some_and(|k| *k == *config),
        DeviceCommand::KbSetSocdPair {
            device_id,
            key_a,
            key_b,
            enabled,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                let a = kb.keys.get(*key_a as usize).copied().unwrap_or_default();
                let b = kb.keys.get(*key_b as usize).copied().unwrap_or_default();
                if *enabled {
                    a.mode == 7
                        && a.socd_partner == *key_b
                        && b.mode == 7
                        && b.socd_partner == *key_a
                } else {
                    a.mode != 7 && b.mode != 7
                }
            }),
        DeviceCommand::KbSetRgb { device_id, rgb } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.rgb == *rgb),
        DeviceCommand::KbSetPerKeyRgb { device_id, colors } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                colors.iter().all(|&(slot, col)| {
                    let expected = if kb.supports_rgb_color {
                        col
                    } else if (col.0 | col.1 | col.2) != 0 {
                        (0xFF, 0xFF, 0xFF)
                    } else {
                        (0, 0, 0)
                    };
                    kb.per_key_rgb.get(slot as usize) == Some(&expected)
                })
            }),
        DeviceCommand::KbSetRkSleep {
            device_id,
            sleep_code,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.rk_sleep_code == Some((*sleep_code).clamp(1, 5))),
        DeviceCommand::KbSetOptions {
            device_id,
            win_lock,
            mac_mode,
            wasd_swap,
            anti_mistouch,
            rt_stabilizer,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                kb.win_key_lock == *win_lock
                    && kb.mac_mode == *mac_mode
                    && kb.wasd_arrow_swap == *wasd_swap
                    && kb.anti_mistouch == *anti_mistouch
                    && kb.rt_stabilizer == (*rt_stabilizer / 25).min(5) * 25
            }),
        DeviceCommand::KbSetKeyBinding {
            device_id,
            matrix_index,
            entry,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .and_then(|kb| kb.keymap.get(*matrix_index as usize))
            .is_some_and(|k| *k == *entry),
        DeviceCommand::KbSetFnKeyBinding {
            device_id,
            matrix_index,
            entry,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .and_then(|kb| kb.fn_keymap.get(*matrix_index as usize))
            .is_some_and(|k| *k == *entry),
        DeviceCommand::KbSetMagPreset { device_id, preset } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.mag_preset_mode == Some((*preset).min(3))),
        DeviceCommand::KbSetSleepTime { device_id, sleep } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.sleep == *sleep),
        DeviceCommand::KbSetSideRgb { device_id, rgb } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.side_rgb == Some(*rgb)),
        DeviceCommand::KbSetDks {
            device_id,
            matrix_index,
            config,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                let idx = *matrix_index as usize;
                let Some(k) = kb.keys.get(idx) else {
                    return false;
                };
                let want_travel = config
                    .dynamic_travel_um10
                    .clamp(kb.min_travel_um10, kb.max_travel_um10);
                k.mode == 2
                    && k.dks_travel_um10 == want_travel
                    && k.dks_triggers == config.triggers
                    && (0..4).all(|s| kb.sub_keymaps[s].get(idx) == Some(&config.keys[s]))
            }),
        DeviceCommand::KbSetModTap {
            device_id,
            matrix_index,
            config,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                let idx = *matrix_index as usize;
                let Some(k) = kb.keys.get(idx) else {
                    return false;
                };
                let want_ms = (config.hold_ms / 10).clamp(1, 200) * 10;
                k.mode == 3
                    && k.mt_time_ms == want_ms
                    && kb.sub_keymaps[0].get(idx) == Some(&config.hold_key)
                    && kb.sub_keymaps[1].get(idx) == Some(&config.tap_key)
            }),
        DeviceCommand::KbSetToggleKey {
            device_id,
            matrix_index,
            hold_mode,
            ..
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .and_then(|kb| kb.keys.get(*matrix_index as usize))
            .is_some_and(|k| k.mode == if *hold_mode { 4 } else { 5 }),
        DeviceCommand::KbClearAdvancedKey {
            device_id,
            matrix_index,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .and_then(|kb| kb.keys.get(*matrix_index as usize))
            .is_some_and(|k| k.mode == 0),
        DeviceCommand::KbWriteMacro {
            device_id,
            macro_slot,
            macro_data,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                kb.macros
                    .iter()
                    .any(|m| m.index == (*macro_slot).min(15) && m.events == macro_data.events)
            }),
        DeviceCommand::KbFactoryReset { .. }
        | DeviceCommand::KbCalibrateStart { .. }
        | DeviceCommand::RefreshDevice { .. }
        | DeviceCommand::SyncDeviceOnOpen { .. }
        | DeviceCommand::RescanAll => true,
    }
}

struct PendingWrite {
    cmd: DeviceCommand,
    flush_at: Instant,
    seq: u64,
}

struct InFlightWrite {
    cmd: DeviceCommand,
    until: Instant,
    seq: u64,
}

/// Debounced coalescing HID write queue with an anti-snapback shield.
///
/// Rapid UI edits overwrite the pending entry for the same `(device, setting)`
/// and reset its debounce timer, sending a single USB HID write once the user
/// pauses. While writes are pending or in-flight, stale `DevicesUpdated`
/// snapshots cannot snap the UI backwards.
#[derive(Default)]
struct WriteQueue {
    pending: HashMap<WriteKey, PendingWrite>,
    in_flight: HashMap<WriteKey, InFlightWrite>,
    next_seq: u64,
}

impl WriteQueue {
    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    /// Flush all pending writes for `device_id` (optionally excluding Profile).
    fn flush_device_matching(
        &mut self,
        device_id: &str,
        include_profile: bool,
        now: Instant,
    ) -> Vec<DeviceCommand> {
        let mut keys: Vec<(u64, WriteKey)> = self
            .pending
            .iter()
            .filter(|(k, _)| {
                k.device_id() == device_id
                    && (include_profile || !matches!(k, WriteKey::Profile(_)))
            })
            .map(|(k, v)| (v.seq, k.clone()))
            .collect();
        keys.sort_by_key(|(seq, _)| *seq);

        let mut out = Vec::with_capacity(keys.len());
        for (_, key) in keys {
            if let Some(entry) = self.pending.remove(&key) {
                self.in_flight.insert(
                    key,
                    InFlightWrite {
                        cmd: entry.cmd.clone(),
                        until: now + IN_FLIGHT_SHIELD,
                        seq: entry.seq,
                    },
                );
                out.push(entry.cmd);
            }
        }
        out
    }

    /// Enqueue a UI command. Returns any commands that must be sent immediately.
    fn enqueue(&mut self, cmd: DeviceCommand, now: Instant) -> Vec<DeviceCommand> {
        match &cmd {
            DeviceCommand::RescanAll => vec![cmd],
            DeviceCommand::RefreshDevice { device_id } => {
                let mut immediate = self.flush_device_matching(device_id, true, now);
                // Manual refresh explicitly asks for fresh hardware truth.
                self.in_flight.retain(|k, _| k.device_id() != device_id);
                immediate.push(cmd);
                immediate
            }
            DeviceCommand::SetProfile { device_id, .. } => {
                let dev_id = device_id.clone();
                // Commit any pending edits to the previous profile before switching.
                let immediate = self.flush_device_matching(&dev_id, false, now);
                // Drop old-profile shields so the new profile's hardware values apply cleanly.
                self.in_flight
                    .retain(|k, _| k.device_id() != dev_id || matches!(k, WriteKey::Profile(_)));
                let seq = self.bump_seq();
                let flush_at = now + write_debounce_delay(&cmd);
                self.pending.insert(
                    WriteKey::Profile(dev_id),
                    PendingWrite { cmd, flush_at, seq },
                );
                immediate
            }
            _ => {
                if let Some(key) = write_key_for(&cmd) {
                    let seq = self.bump_seq();
                    let flush_at = now + write_debounce_delay(&cmd);
                    self.pending
                        .insert(key, PendingWrite { cmd, flush_at, seq });
                    Vec::new()
                } else {
                    vec![cmd]
                }
            }
        }
    }

    /// Pop all debounced writes whose timer has elapsed and arm their anti-snapback shield.
    fn flush_due(&mut self, now: Instant) -> Vec<DeviceCommand> {
        let mut due: Vec<(u64, WriteKey)> = self
            .pending
            .iter()
            .filter(|(_, v)| now >= v.flush_at)
            .map(|(k, v)| (v.seq, k.clone()))
            .collect();
        if due.is_empty() {
            return Vec::new();
        }
        due.sort_by_key(|(seq, _)| *seq);

        let mut out = Vec::with_capacity(due.len());
        for (_, key) in due {
            if let Some(entry) = self.pending.remove(&key) {
                self.in_flight.insert(
                    key,
                    InFlightWrite {
                        cmd: entry.cmd.clone(),
                        until: now + IN_FLIGHT_SHIELD,
                        seq: entry.seq,
                    },
                );
                out.push(entry.cmd);
            }
        }
        out
    }

    /// Flush every queued write immediately (e.g. before application quit).
    fn flush_all(&mut self, now: Instant) -> Vec<DeviceCommand> {
        let mut all: Vec<(u64, WriteKey)> = self
            .pending
            .iter()
            .map(|(k, v)| (v.seq, k.clone()))
            .collect();
        all.sort_by_key(|(seq, _)| *seq);

        let mut out = Vec::with_capacity(all.len());
        for (_, key) in all {
            if let Some(entry) = self.pending.remove(&key) {
                self.in_flight.insert(
                    key,
                    InFlightWrite {
                        cmd: entry.cmd.clone(),
                        until: now + IN_FLIGHT_SHIELD,
                        seq: entry.seq,
                    },
                );
                out.push(entry.cmd);
            }
        }
        out
    }

    /// Prune settled/expired in-flight writes, then re-apply all still-active
    /// in-flight and pending writes onto an incoming hardware snapshot so the UI
    /// never snaps backwards during rapid edits.
    fn protect_snapshot(&mut self, devices: &mut [DeviceState], now: Instant) {
        self.in_flight
            .retain(|_, entry| now < entry.until && !command_matches_devices(devices, &entry.cmd));

        let mut overlays: Vec<(u64, &DeviceCommand)> =
            Vec::with_capacity(self.in_flight.len() + self.pending.len());
        for entry in self.in_flight.values() {
            overlays.push((entry.seq, &entry.cmd));
        }
        for entry in self.pending.values() {
            overlays.push((entry.seq, &entry.cmd));
        }
        overlays.sort_by_key(|(seq, _)| *seq);
        for (_, cmd) in overlays {
            apply_command_to_devices(devices, cmd);
        }
    }

    fn has_dpi_or_profile_activity(&self, device_id: &str) -> bool {
        self.pending
            .keys()
            .chain(self.in_flight.keys())
            .any(|k| k.device_id() == device_id && k.is_dpi_or_profile())
    }

    fn clear_in_flight(&mut self) {
        self.in_flight.clear();
    }

    /// Drop any queued or in-flight writes belonging to an unplugged device so
    /// stale commands cannot fire errors or outlive a hot-plug disconnect.
    fn purge_device(&mut self, device_id: &str) {
        self.pending.retain(|k, _| k.device_id() != device_id);
        self.in_flight.retain(|k, _| k.device_id() != device_id);
    }
}

struct CoreGlobal(Entity<GearCore>);
impl Global for CoreGlobal {}

pub struct GearCore {
    worker: HidWorker,
    write_queue: WriteQueue,
    tray: Option<GearTray>,
    settings: AppSettings,
    image_cache: MouseImageCache,
    model_cache: MouseModelCache,
    real_devices: Vec<DeviceState>,
    blocked_devices: Vec<BlockedDevice>,
    demo_devices: Vec<DeviceState>,
    demo_mode: bool,
    scanning: bool,
    has_initial_scan: bool,
    selected_device_id: Option<String>,
    status_banner: Option<(String, bool, Instant)>,
    hotplug_toast: Option<(String, bool, Instant)>,
    update_status: UpdateStatus,
    updater_tx: Sender<UpdaterMsg>,
    updater_rx: Receiver<UpdaterMsg>,
    last_update_check: Instant,
    notified_update_version: Option<String>,
    auto_install_attempted_version: Option<String>,
    last_battery_alert: HashMap<String, u8>,
    last_charging_state: HashMap<String, (bool, Option<u8>)>,
    last_known_dpi: HashMap<String, (usize, u32)>,
    suppress_dpi_notify_until: HashMap<String, Instant>,
    last_dpi_notify_tag: Option<String>,
    notify_seq: u64,
    instance_guard: Option<single_instance::SingleInstanceGuard>,
    force_quit: bool,
}

impl GearCore {
    fn new(instance_guard: single_instance::SingleInstanceGuard, cx: &mut Context<Self>) -> Self {
        let mut settings = AppSettings::load();
        settings.launch_at_login = autostart::is_autostart_enabled();

        let worker = HidWorker::start();
        let lang = settings.language.clone();
        let tray = GearTray::create(
            &i18n::tr(&lang, "tray.status_scanning"),
            &i18n::tr(&lang, "tray.open"),
            &i18n::tr(&lang, "tray.refresh"),
            &i18n::tr(&lang, "tray.quit"),
            &i18n::tr(&lang, "app.tooltip"),
        )
        .ok();
        let (updater_tx, updater_rx) = mpsc::channel();
        let auto_check = settings.auto_check_updates;

        let force_demo = {
            #[cfg(debug_assertions)]
            {
                std::env::var("GEARAPP_FORCE_DEMO").is_ok()
            }
            #[cfg(not(debug_assertions))]
            {
                false
            }
        };

        let mut core = Self {
            worker,
            write_queue: WriteQueue::default(),
            tray,
            settings,
            image_cache: MouseImageCache::new(),
            model_cache: MouseModelCache::new(),
            real_devices: Vec::new(),
            blocked_devices: Vec::new(),
            demo_devices: demo_devices(),
            demo_mode: force_demo,
            scanning: !force_demo,
            has_initial_scan: force_demo,
            selected_device_id: None,
            status_banner: None,
            hotplug_toast: None,
            update_status: UpdateStatus::Idle,
            updater_tx,
            updater_rx,
            last_update_check: Instant::now(),
            notified_update_version: None,
            auto_install_attempted_version: None,
            last_battery_alert: HashMap::new(),
            last_charging_state: HashMap::new(),
            last_known_dpi: HashMap::new(),
            suppress_dpi_notify_until: HashMap::new(),
            last_dpi_notify_tag: None,
            notify_seq: 0,
            instance_guard: Some(instance_guard),
            force_quit: false,
        };
        if core.demo_mode {
            #[cfg(debug_assertions)]
            let initial_dev = std::env::var("GEARAPP_INITIAL_DEVICE").ok();
            #[cfg(not(debug_assertions))]
            let initial_dev: Option<String> = None;
            core.selected_device_id = initial_dev
                .filter(|id| core.demo_devices.iter().any(|d| &d.id == id))
                .or_else(|| core.demo_devices.first().map(|d| d.id.clone()));
            for dev in &core.demo_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                }
            }
        }

        if auto_check {
            core.trigger_update_check(false, cx);
        }

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let keep_going = this.update(cx, |core, cx| {
                    core.tick(cx);
                });
                if keep_going.is_err() {
                    break;
                }
            }
        })
        .detach();

        core
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        let now = Instant::now();

        if self
            .hotplug_toast
            .as_ref()
            .is_some_and(|(_, _, expires)| now >= *expires)
        {
            self.hotplug_toast = None;
            changed = true;
        }

        if self
            .status_banner
            .as_ref()
            .is_some_and(|(_, _, expires)| now >= *expires)
        {
            self.status_banner = None;
            changed = true;
        }

        for cmd in self.write_queue.flush_due(now) {
            if let Some(key) = write_key_for(&cmd)
                && key.is_dpi_or_profile()
            {
                self.suppress_dpi_notify_until
                    .insert(key.device_id().to_string(), now + Duration::from_secs(2));
            }
            self.worker.send(cmd);
        }

        for ev in self.worker.drain_events() {
            changed = true;
            match ev {
                HidEvent::DevicesUpdated {
                    mut devices,
                    blocked,
                    scanning,
                } => {
                    self.scanning = scanning;
                    let had_real = !self.real_devices.is_empty();
                    let now = Instant::now();

                    // Diff previous vs incoming real devices for hot-plug cleanup and toasts.
                    let disconnected: Vec<(String, String)> = if !scanning {
                        self.real_devices
                            .iter()
                            .filter(|old| !devices.iter().any(|cur| cur.id == old.id))
                            .map(|old| (old.id.clone(), display_name(old)))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let connected: Vec<String> = if !scanning {
                        devices
                            .iter()
                            .filter(|cur| !self.real_devices.iter().any(|old| old.id == cur.id))
                            .map(display_name)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    for (gone_id, _) in &disconnected {
                        self.write_queue.purge_device(gone_id);
                        self.last_known_dpi.remove(gone_id);
                        self.last_battery_alert.remove(gone_id);
                        self.last_charging_state.remove(gone_id);
                        self.suppress_dpi_notify_until.remove(gone_id);
                    }

                    self.write_queue.protect_snapshot(&mut devices, now);
                    let mut hardware_dpi_events: Vec<(String, usize, u32)> = Vec::new();
                    for dev in &devices {
                        let col = self.settings.mouse_colors.get(&dev.id).map(String::as_str);
                        self.image_cache.ensure(&display_name(dev), col);
                        self.image_cache.ensure(&dev.name, col);
                        if self.settings.show_3d_models {
                            self.model_cache.ensure(&display_name(dev));
                            self.model_cache.ensure(&dev.name);
                        }
                        let cur = (dev.settings.active_dpi_index, dev.settings.active_dpi());
                        if let Some(&prev) = self.last_known_dpi.get(&dev.id) {
                            let suppressed = self
                                .suppress_dpi_notify_until
                                .get(&dev.id)
                                .is_some_and(|&until| now < until)
                                || self.write_queue.has_dpi_or_profile_activity(&dev.id);
                            if dev.online && !suppressed && cur != prev {
                                hardware_dpi_events.push((display_name(dev), cur.0, cur.1));
                            }
                        }
                        if dev.online {
                            self.last_known_dpi.insert(dev.id.clone(), cur);
                        }
                    }

                    #[cfg(debug_assertions)]
                    if std::env::var("GEARAPP_FORCE_DEMO").is_ok() {
                        self.scanning = false;
                        self.has_initial_scan = true;
                        break;
                    }
                    self.real_devices = devices;
                    self.blocked_devices = blocked;
                    if !self.real_devices.is_empty() {
                        self.demo_mode = false;
                        if !had_real
                            || self
                                .selected_device_id
                                .as_ref()
                                .is_none_or(|id| !self.real_devices.iter().any(|d| &d.id == id))
                        {
                            #[cfg(debug_assertions)]
                            let preferred =
                                match std::env::var("GEARAPP_INITIAL_DEVICE").ok().as_deref() {
                                    Some("keyboard") => self
                                        .real_devices
                                        .iter()
                                        .find(|d| d.is_keyboard())
                                        .map(|d| d.id.clone()),
                                    Some(id) => self
                                        .real_devices
                                        .iter()
                                        .find(|d| d.id == id)
                                        .map(|d| d.id.clone()),
                                    None => None,
                                };
                            #[cfg(not(debug_assertions))]
                            let preferred: Option<String> = None;
                            self.selected_device_id = preferred
                                .or_else(|| self.real_devices.first().map(|d| d.id.clone()));
                        }
                    } else if !self.demo_mode {
                        self.selected_device_id = None;
                        if self.status_banner.as_ref().is_some_and(|(_, err, _)| *err) {
                            self.status_banner = None;
                        }
                    }

                    if !scanning {
                        if self.has_initial_scan {
                            let lang = &self.settings.language;
                            if let Some((_, gone_name)) = disconnected.first() {
                                self.hotplug_toast = Some((
                                    i18n::tr_fmt(
                                        lang,
                                        "notify.device_disconnected",
                                        &[("device", gone_name)],
                                    ),
                                    false,
                                    now + Duration::from_millis(3500),
                                ));
                            } else if let Some(new_name) = connected.first() {
                                self.hotplug_toast = Some((
                                    i18n::tr_fmt(
                                        lang,
                                        "notify.device_connected",
                                        &[("device", new_name)],
                                    ),
                                    true,
                                    now + Duration::from_millis(3500),
                                ));
                            }
                        }
                        self.has_initial_scan = true;
                    }
                    for (name, stage_index, dpi) in hardware_dpi_events {
                        self.notify_hardware_dpi(&name, stage_index, dpi, cx);
                    }
                    self.check_all_device_notifications(cx);
                    self.refresh_tray_tooltip();
                }
                HidEvent::DpiChanged {
                    device_name,
                    stage_index,
                    dpi,
                    from_mouse_button,
                } => {
                    let lang = self.settings.language.clone();
                    let source = if from_mouse_button {
                        i18n::tr(&lang, "notify.mouse_dpi_button")
                    } else {
                        i18n::tr(&lang, "notify.dpi_updated")
                    };
                    let stage_str = (stage_index + 1).to_string();
                    let dpi_str = fmt_num(dpi);
                    self.set_status_banner(
                        i18n::tr_fmt(
                            &lang,
                            "notify.dpi_banner",
                            &[
                                ("source", &source),
                                ("stage", &stage_str),
                                ("dpi", &dpi_str),
                            ],
                        ),
                        false,
                    );
                    if from_mouse_button {
                        if let Some(d) = self.real_devices.iter().find(|d| d.name == device_name) {
                            self.last_known_dpi.insert(d.id.clone(), (stage_index, dpi));
                        }
                        let clean_name = if device_name.starts_with("ATK ") {
                            device_name
                        } else {
                            format!("ATK {device_name}")
                        };
                        self.notify_hardware_dpi(&clean_name, stage_index, dpi, cx);
                    }
                    self.refresh_tray_tooltip();
                }
                HidEvent::StatusNotice { text, is_error } => {
                    if is_error {
                        self.write_queue.clear_in_flight();
                    }
                    self.set_status_banner(text, is_error);
                }
            }
        }

        while let Ok(msg) = self.updater_rx.try_recv() {
            changed = true;
            match msg {
                UpdaterMsg::CheckFinished {
                    result: Ok(Some(release)),
                    manual,
                } => {
                    let ver = release.version.clone();
                    let can_auto_install = self.settings.auto_check_updates
                        && self.settings.auto_install_updates
                        && release.asset_download_url.is_some()
                        && self.auto_install_attempted_version.as_deref() != Some(ver.as_str());

                    let lang = self.settings.language.clone();
                    if can_auto_install {
                        self.auto_install_attempted_version = Some(ver.clone());
                        let relaunch_in_background = cx.windows().is_empty();
                        cx.show_system_notification(SystemNotification {
                            tag: "gearapp-update".into(),
                            title: i18n::tr_fmt(
                                &lang,
                                "notify.update_installing_title",
                                &[("version", &ver)],
                            )
                            .into(),
                            body: i18n::tr(&lang, "notify.update_installing_body").into(),
                            actions: Vec::new(),
                        });
                        self.trigger_update_install(release, relaunch_in_background, cx);
                    } else {
                        self.update_status = UpdateStatus::Available(release);
                        if manual || self.notified_update_version.as_deref() != Some(ver.as_str()) {
                            self.notified_update_version = Some(ver.clone());
                            cx.show_system_notification(SystemNotification {
                                tag: "gearapp-update".into(),
                                title: i18n::tr_fmt(
                                    &lang,
                                    "notify.update_available_title",
                                    &[("version", &ver)],
                                )
                                .into(),
                                body: i18n::tr(&lang, "notify.update_available_body").into(),
                                actions: Vec::new(),
                            });
                        }
                    }
                }
                UpdaterMsg::CheckFinished {
                    result: Ok(None), ..
                } => {
                    self.update_status = UpdateStatus::UpToDate {
                        checked_version: CURRENT_VERSION.to_string(),
                    };
                }
                UpdaterMsg::CheckFinished {
                    result: Err(err),
                    manual,
                } => {
                    if manual {
                        self.update_status = UpdateStatus::Error(err);
                    } else if matches!(self.update_status, UpdateStatus::Checking) {
                        self.update_status = UpdateStatus::Idle;
                    }
                }
                UpdaterMsg::InstallFinished(Ok(version)) => {
                    let lang = self.settings.language.clone();
                    self.update_status = UpdateStatus::InstalledRestarting {
                        version: version.clone(),
                    };
                    self.set_status_banner(
                        i18n::tr_fmt(
                            &lang,
                            "notify.update_installed_banner",
                            &[("version", &version)],
                        ),
                        false,
                    );
                    self.force_quit = true;
                    self.instance_guard.take();
                    cx.quit();
                }
                UpdaterMsg::InstallFinished(Err(err)) => {
                    self.set_status_banner(err.clone(), true);
                    self.update_status = UpdateStatus::Error(err);
                }
            }
        }

        if self.settings.auto_check_updates
            && !matches!(
                self.update_status,
                UpdateStatus::Checking
                    | UpdateStatus::Downloading { .. }
                    | UpdateStatus::InstalledRestarting { .. }
            )
        {
            let interval_hours = u64::from(self.settings.update_check_interval_hours.clamp(1, 168));
            if self.last_update_check.elapsed() >= Duration::from_secs(interval_hours * 3600) {
                self.trigger_update_check(false, cx);
            }
        }

        if self.image_cache.has_due_retry() {
            let pairs: Vec<(String, String, Option<String>)> = self
                .active_devices()
                .iter()
                .map(|d| {
                    (
                        display_name(d),
                        d.name.clone(),
                        self.settings.mouse_colors.get(&d.id).cloned(),
                    )
                })
                .collect();
            for (disp, raw, col) in pairs {
                self.image_cache.ensure(&disp, col.as_deref());
                self.image_cache.ensure(&raw, col.as_deref());
            }
        }
        if self.image_cache.drain_completed() {
            changed = true;
        }
        if self.settings.show_3d_models && self.model_cache.has_due_retry() {
            let names: Vec<(String, String)> = self
                .active_devices()
                .iter()
                .map(|d| (display_name(d), d.name.clone()))
                .collect();
            for (disp, raw) in names {
                self.model_cache.ensure(&disp);
                self.model_cache.ensure(&raw);
            }
        }
        if self.model_cache.drain_completed() {
            changed = true;
        }

        if let Some(tray) = &self.tray {
            for action in tray.drain_actions() {
                match action {
                    TrayAction::OpenWindow => open_or_focus_main_window(cx),
                    TrayAction::RescanDevices => {
                        self.scanning = true;
                        self.worker.send(DeviceCommand::RescanAll);
                        changed = true;
                    }
                    TrayAction::Quit => {
                        self.force_quit = true;
                        self.instance_guard.take();
                        cx.quit();
                    }
                }
            }
        }

        if self
            .instance_guard
            .as_ref()
            .is_some_and(|g| g.drain_activate_requests())
        {
            open_or_focus_main_window(cx);
        }

        if changed {
            cx.notify();
        }
    }

    fn refresh_tray_tooltip(&mut self) {
        let lang = self.settings.language.clone();
        let summary = if let Some(dev) = self.selected_device() {
            let name = display_name(dev);
            if let Some(kb) = &dev.keyboard {
                let rate = format_num_hz(kb.polling_rate_hz);
                if !dev.online {
                    i18n::tr_fmt(&lang, "tray.status_sleeping", &[("device", &name)])
                } else if let Some(b) = dev.battery {
                    format!("GearApp · {name} · {b}% · {rate}")
                } else {
                    format!("GearApp · {name} · {rate}")
                }
            } else {
                let dpi = fmt_num(dev.settings.active_dpi());
                if !dev.online {
                    i18n::tr_fmt(&lang, "tray.status_sleeping", &[("device", &name)])
                } else if dev.charging {
                    match dev.battery {
                        Some(b) => {
                            let bs = b.to_string();
                            i18n::tr_fmt(
                                &lang,
                                "tray.status_charging_pct",
                                &[("device", &name), ("battery", &bs), ("dpi", &dpi)],
                            )
                        }
                        None => i18n::tr_fmt(&lang, "tray.status_charging", &[("device", &name)]),
                    }
                } else {
                    match dev.battery {
                        Some(b) => {
                            let bs = b.to_string();
                            i18n::tr_fmt(
                                &lang,
                                "tray.status_online_pct",
                                &[("device", &name), ("battery", &bs), ("dpi", &dpi)],
                            )
                        }
                        None => i18n::tr_fmt(
                            &lang,
                            "tray.status_online_dpi",
                            &[("device", &name), ("dpi", &dpi)],
                        ),
                    }
                }
            }
        } else if !self.blocked_devices.is_empty() {
            i18n::tr(&lang, "tray.status_permission")
        } else {
            i18n::tr(&lang, "tray.status_waiting")
        };

        if let Some(tray) = &mut self.tray {
            tray.update_status(&summary);
        }
    }

    fn set_language(&mut self, code: String, cx: &mut Context<Self>) {
        if self.settings.language == code {
            return;
        }
        self.settings.language = code.clone();
        self.save_settings();
        if let Some(tray) = &mut self.tray {
            tray.set_labels(
                &i18n::tr(&code, "tray.open"),
                &i18n::tr(&code, "tray.refresh"),
                &i18n::tr(&code, "tray.quit"),
            );
        }
        self.refresh_tray_tooltip();
        cx.notify();
    }

    fn active_devices(&self) -> &[DeviceState] {
        if !self.real_devices.is_empty() {
            &self.real_devices
        } else if self.demo_mode {
            &self.demo_devices
        } else {
            &[]
        }
    }

    fn selected_device(&self) -> Option<&DeviceState> {
        let list = self.active_devices();
        if list.is_empty() {
            return None;
        }
        if let Some(id) = &self.selected_device_id
            && let Some(found) = list.iter().find(|d| &d.id == id)
        {
            return Some(found);
        }
        list.first()
    }

    fn selected_demo_mut(&mut self) -> Option<&mut DeviceState> {
        if !self.real_devices.is_empty() || !self.demo_mode {
            return None;
        }
        let target_id = self.selected_device_id.clone();
        if let Some(id) = target_id
            && let Some(pos) = self.demo_devices.iter().position(|d| d.id == id)
        {
            return self.demo_devices.get_mut(pos);
        }
        self.demo_devices.first_mut()
    }

    fn check_all_device_notifications(&mut self, cx: &mut Context<Self>) {
        let snapshot: Vec<DeviceState> = self.active_devices().to_vec();
        for dev in snapshot {
            if !dev.online {
                continue;
            }
            let Some(battery) = dev.battery else {
                continue;
            };

            let lang = self.settings.language.clone();
            let bat_str = battery.to_string();
            let dev_name = display_name(&dev);
            if let Some(&(prev_charging, prev_bat)) = self.last_charging_state.get(&dev.id)
                && self.settings.charging_alert
            {
                if !prev_charging && dev.charging {
                    cx.show_system_notification(SystemNotification {
                        tag: format!("gearapp-charge-{}", dev.id).into(),
                        title: i18n::tr_fmt(
                            &lang,
                            "notify.charging_title",
                            &[("device", &dev_name)],
                        )
                        .into(),
                        body: i18n::tr_fmt(&lang, "notify.charging_body", &[("battery", &bat_str)])
                            .into(),
                        actions: Vec::new(),
                    });
                } else if dev.charging && battery >= 100 && prev_bat.is_some_and(|b| b < 100) {
                    cx.show_system_notification(SystemNotification {
                        tag: format!("gearapp-charge-{}", dev.id).into(),
                        title: i18n::tr_fmt(&lang, "notify.full_title", &[("device", &dev_name)])
                            .into(),
                        body: i18n::tr(&lang, "notify.full_body").into(),
                        actions: Vec::new(),
                    });
                } else if prev_charging && !dev.charging {
                    cx.show_system_notification(SystemNotification {
                        tag: format!("gearapp-charge-{}", dev.id).into(),
                        title: i18n::tr_fmt(
                            &lang,
                            "notify.unplugged_title",
                            &[("device", &dev_name)],
                        )
                        .into(),
                        body: i18n::tr_fmt(
                            &lang,
                            "notify.unplugged_body",
                            &[("battery", &bat_str)],
                        )
                        .into(),
                        actions: Vec::new(),
                    });
                }
            }
            self.last_charging_state
                .insert(dev.id.clone(), (dev.charging, Some(battery)));

            let user_thresh = self.settings.low_battery_threshold.clamp(1, 20);
            if dev.charging || battery > user_thresh {
                self.last_battery_alert.remove(&dev.id);
                continue;
            }
            let threshold = if battery <= 5 && user_thresh > 5 {
                5
            } else {
                user_thresh
            };
            if self.settings.low_battery_alert
                && self.last_battery_alert.get(&dev.id).copied() != Some(threshold)
            {
                let body = match threshold {
                    5 => i18n::tr(&lang, "notify.low_battery_critical"),
                    _ => i18n::tr(&lang, "notify.low_battery_20"),
                };
                cx.show_system_notification(SystemNotification {
                    tag: format!("gearapp-battery-{}", dev.id).into(),
                    title: i18n::tr_fmt(
                        &lang,
                        "notify.low_battery_title",
                        &[("device", &dev_name), ("battery", &bat_str)],
                    )
                    .into(),
                    body: body.into(),
                    actions: Vec::new(),
                });
                self.last_battery_alert.insert(dev.id.clone(), threshold);
            }
        }
    }

    fn set_status_banner(&mut self, text: String, is_error: bool) {
        let ttl = if is_error {
            Duration::from_secs(7)
        } else {
            Duration::from_secs(4)
        };
        self.status_banner = Some((text, is_error, Instant::now() + ttl));
    }

    fn dismiss_status_banner(&mut self, cx: &mut Context<Self>) {
        self.status_banner = None;
        cx.notify();
    }

    fn save_settings(&mut self) {
        if let Err(err) = self.settings.save() {
            self.set_status_banner(err, true);
        }
    }

    fn toggle_launch_at_login(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.launch_at_login;
        match autostart::apply_autostart(next, self.settings.start_minimized) {
            Ok(()) => {
                self.settings.launch_at_login = next;
                self.save_settings();
            }
            Err(err) => {
                self.set_status_banner(err, true);
            }
        }
        cx.notify();
    }

    fn toggle_start_minimized(&mut self, cx: &mut Context<Self>) {
        if !self.settings.launch_at_login {
            return;
        }
        self.settings.start_minimized = !self.settings.start_minimized;
        if let Err(err) = autostart::apply_autostart(true, self.settings.start_minimized) {
            self.set_status_banner(err, true);
        }
        self.save_settings();
        cx.notify();
    }

    fn toggle_run_in_background(&mut self, cx: &mut Context<Self>) {
        self.settings.run_in_background = !self.settings.run_in_background;
        self.save_settings();
        cx.notify();
    }

    fn toggle_show_3d_models(&mut self, cx: &mut Context<Self>) {
        self.settings.show_3d_models = !self.settings.show_3d_models;
        if self.settings.show_3d_models {
            let names: Vec<(String, String)> = self
                .active_devices()
                .iter()
                .map(|d| (display_name(d), d.name.clone()))
                .collect();
            for (disp, raw) in names {
                self.model_cache.ensure(&disp);
                self.model_cache.ensure(&raw);
            }
        }
        self.save_settings();
        cx.notify();
    }

    fn set_mouse_color(
        &mut self,
        device_id: String,
        model_name: String,
        color_id: String,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .mouse_colors
            .insert(device_id, color_id.clone());
        self.save_settings();
        self.image_cache.ensure(&model_name, Some(&color_id));
        cx.notify();
    }

    fn trigger_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        self.last_update_check = Instant::now();
        if manual {
            self.auto_install_attempted_version = None;
        }
        self.update_status = UpdateStatus::Checking;
        let tx = self.updater_tx.clone();
        std::thread::Builder::new()
            .name("gearapp-updater-check".into())
            .spawn(move || {
                let res = updater::check_latest_release();
                let _ = tx.send(UpdaterMsg::CheckFinished {
                    result: res,
                    manual,
                });
            })
            .ok();
        cx.notify();
    }

    fn trigger_update_install(
        &mut self,
        release: ReleaseInfo,
        relaunch_in_background: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.update_status, UpdateStatus::Downloading { .. }) {
            return;
        }
        let ver = release.version.clone();
        self.update_status = UpdateStatus::Downloading {
            version: ver.clone(),
        };
        let tx = self.updater_tx.clone();
        std::thread::Builder::new()
            .name("gearapp-updater-install".into())
            .spawn(move || {
                let res =
                    updater::download_and_install(&release, relaunch_in_background).map(|()| ver);
                let _ = tx.send(UpdaterMsg::InstallFinished(res));
            })
            .ok();
        cx.notify();
    }

    fn dispatch_command(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        if !self.real_devices.is_empty() {
            self.apply_optimistic(&cmd);
            for immediate in self.write_queue.enqueue(cmd, Instant::now()) {
                self.worker.send(immediate);
            }
        } else if self.demo_mode {
            self.apply_demo_command(cmd, cx);
        } else {
            self.worker.send(cmd);
        }
        self.refresh_tray_tooltip();
        cx.notify();
    }

    fn flush_all_pending_writes(&mut self) {
        for cmd in self.write_queue.flush_all(Instant::now()) {
            self.worker.send(cmd);
        }
    }

    fn notify_hardware_dpi(
        &mut self,
        device_name: &str,
        stage_index: usize,
        dpi: u32,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.dpi_change_alert {
            return;
        }
        if let Some(prev_tag) = self.last_dpi_notify_tag.take() {
            cx.dismiss_system_notification(&prev_tag).detach();
        }
        self.notify_seq = self.notify_seq.wrapping_add(1);
        let tag = format!("gearapp-dpi-{}", self.notify_seq);
        self.last_dpi_notify_tag = Some(tag.clone());
        let lang = self.settings.language.clone();
        let dpi_str = fmt_num(dpi);
        let stage_str = (stage_index + 1).to_string();
        cx.show_system_notification(SystemNotification {
            tag: tag.into(),
            title: i18n::tr_fmt(
                &lang,
                "notify.dpi_title",
                &[("device", device_name), ("dpi", &dpi_str)],
            )
            .into(),
            body: i18n::tr_fmt(&lang, "notify.dpi_body", &[("stage", &stage_str)]).into(),
            actions: Vec::new(),
        });
    }

    fn send_test_dpi_notification(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if let Some(issue) = macos_notification_issue() {
            self.set_status_banner(issue, true);
            cx.notify();
            return;
        }
        let (name, stage_idx, dpi) = self
            .selected_device()
            .map(|d| {
                (
                    display_name(d),
                    d.settings.active_dpi_index,
                    d.settings.active_dpi(),
                )
            })
            .unwrap_or_else(|| ("ATK X1 Ultra Max 2.0".to_string(), 1, 800));
        let prev = self.settings.dpi_change_alert;
        self.settings.dpi_change_alert = true;
        self.notify_hardware_dpi(&name, stage_idx, dpi, cx);
        self.settings.dpi_change_alert = prev;
    }

    fn apply_optimistic(&mut self, cmd: &DeviceCommand) {
        let now = Instant::now();
        apply_command_to_devices(&mut self.real_devices, cmd);
        match cmd {
            DeviceCommand::SetActiveDpiStage { device_id, .. }
            | DeviceCommand::SetStageDpi { device_id, .. } => {
                self.suppress_dpi_notify_until
                    .insert(device_id.clone(), now + Duration::from_secs(2));
                if let Some(d) = self.real_devices.iter().find(|d| &d.id == device_id) {
                    self.last_known_dpi.insert(
                        d.id.clone(),
                        (d.settings.active_dpi_index, d.settings.active_dpi()),
                    );
                }
            }
            DeviceCommand::SetProfile { device_id, .. } => {
                self.suppress_dpi_notify_until
                    .insert(device_id.clone(), now + Duration::from_secs(2));
            }
            _ => {}
        }
    }

    fn apply_demo_command(&mut self, cmd: DeviceCommand, _cx: &mut Context<Self>) {
        if matches!(cmd, DeviceCommand::RescanAll) {
            self.scanning = true;
            self.worker.send(DeviceCommand::RescanAll);
            return;
        }
        // Handle keyboard & shared commands directly via apply_command_to_devices.
        if matches!(
            cmd,
            DeviceCommand::KbSetGlobalActuation { .. }
                | DeviceCommand::KbSetGlobalRapidTrigger { .. }
                | DeviceCommand::KbSetGlobalDeadzone { .. }
                | DeviceCommand::KbSetKeyMagnetism { .. }
                | DeviceCommand::KbSetSocdPair { .. }
                | DeviceCommand::KbSetRgb { .. }
                | DeviceCommand::KbSetPerKeyRgb { .. }
                | DeviceCommand::KbSetRkSleep { .. }
                | DeviceCommand::KbSetOptions { .. }
                | DeviceCommand::KbSetKeyBinding { .. }
                | DeviceCommand::KbSetFnKeyBinding { .. }
                | DeviceCommand::KbSetMagPreset { .. }
                | DeviceCommand::KbSetSleepTime { .. }
                | DeviceCommand::KbSetSideRgb { .. }
                | DeviceCommand::KbSetDks { .. }
                | DeviceCommand::KbSetModTap { .. }
                | DeviceCommand::KbSetToggleKey { .. }
                | DeviceCommand::KbClearAdvancedKey { .. }
                | DeviceCommand::KbWriteMacro { .. }
                | DeviceCommand::KbFactoryReset { .. }
                | DeviceCommand::KbCalibrateStart { .. }
        ) {
            apply_command_to_devices(&mut self.demo_devices, &cmd);
            return;
        }

        if let Some(d) = self.selected_demo_mut() {
            if d.keyboard.is_some()
                && matches!(
                    cmd,
                    DeviceCommand::SetPollingRate { .. } | DeviceCommand::SetProfile { .. }
                )
            {
                apply_command_to_devices(&mut self.demo_devices, &cmd);
                return;
            }
            match cmd {
                DeviceCommand::SetActiveDpiStage { stage_index, .. } => {
                    let max = d.settings.active_stage_count();
                    d.settings.active_dpi_index = stage_index.min(max - 1);
                }
                DeviceCommand::SetStageDpi {
                    stage_index, dpi, ..
                } => {
                    let clamped = dpi.clamp(d.sensor.min_dpi(), d.sensor.max_dpi());
                    if let Some(s) = d.settings.dpi_stages.get_mut(stage_index) {
                        s.x = clamped;
                        s.y = clamped;
                    }
                }
                DeviceCommand::SetStageColor {
                    stage_index, color, ..
                } => {
                    if let Some(s) = d.settings.dpi_stages.get_mut(stage_index) {
                        s.color = color;
                    }
                }
                DeviceCommand::SetPollingRate { hz, .. } => d.settings.polling_rate_hz = hz,
                DeviceCommand::SetProfile { profile, .. } => {
                    d.settings.profile_index = profile.min(3)
                }
                DeviceCommand::SetMotionSync { enabled, .. } => d.settings.motion_sync = enabled,
                DeviceCommand::SetRippleControl { enabled, .. } => {
                    d.settings.ripple_control = enabled
                }
                DeviceCommand::SetAngleSnapping { enabled, .. } => {
                    d.settings.angle_snapping = enabled
                }
                DeviceCommand::SetDebounceMs { ms, .. } => d.settings.debounce_ms = ms,
                DeviceCommand::SetLod { level, .. } => d.settings.lod_level = level,
                DeviceCommand::SetSleep { enabled, secs, .. } => {
                    d.settings.sleep_enabled = enabled;
                    d.settings.sleep_secs = secs;
                }
                DeviceCommand::SetSensorMode { mode, .. } => {
                    d.settings.sensor_mode = mode.min(2);
                }
                DeviceCommand::SetLongRange { enabled, .. } => {
                    d.settings.long_range_mode = enabled;
                }
                DeviceCommand::SetDpiLed {
                    enabled,
                    mode,
                    brightness,
                    speed,
                    ..
                } => {
                    d.settings.dpi_led_enabled = enabled;
                    d.settings.dpi_led_mode = mode;
                    d.settings.dpi_led_brightness = brightness.min(2);
                    d.settings.dpi_led_speed = speed.min(2);
                }
                DeviceCommand::SetButtonBinding { slot, binding, .. } => {
                    d.settings.button_bindings[slot.index()] = binding;
                }
                _ => {}
            }
        }
    }
}

struct Snapshot {
    devices: Vec<DeviceState>,
    blocked: Vec<BlockedDevice>,
    selected: Option<DeviceState>,
    mouse_images: HashMap<String, Arc<gpui::RenderImage>>,
    mouse_models: HashMap<String, Arc<MouseMesh3D>>,
    has_real: bool,
    demo_mode: bool,
    scanning: bool,
    settings: AppSettings,
    status_banner: Option<(String, bool)>,
    hotplug_toast: Option<(String, bool)>,
    update_status: UpdateStatus,
}

impl Snapshot {
    fn capture(core: &GearCore) -> Self {
        let active = core.active_devices();
        let mut mouse_images = HashMap::with_capacity(active.len());
        let mut mouse_models = HashMap::with_capacity(active.len());
        for dev in active {
            let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
            if let Some(img) = core
                .image_cache
                .get(&display_name(dev), col)
                .or_else(|| core.image_cache.get(&dev.name, col))
            {
                mouse_images.insert(dev.id.clone(), img);
            }
            if core.settings.show_3d_models
                && let Some(mesh) = core
                    .model_cache
                    .get(&display_name(dev))
                    .or_else(|| core.model_cache.get(&dev.name))
            {
                mouse_models.insert(dev.id.clone(), mesh);
            }
        }
        Self {
            devices: active.to_vec(),
            blocked: core.blocked_devices.clone(),
            selected: core.selected_device().cloned(),
            mouse_images,
            mouse_models,
            has_real: !core.real_devices.is_empty(),
            demo_mode: core.demo_mode,
            scanning: core.scanning,
            settings: core.settings.clone(),
            status_banner: core
                .status_banner
                .as_ref()
                .map(|(text, err, _)| (text.clone(), *err)),
            hotplug_toast: core
                .hotplug_toast
                .as_ref()
                .map(|(msg, connected, _)| (msg.clone(), *connected)),
            update_status: core.update_status.clone(),
        }
    }

    fn has_update(&self) -> bool {
        matches!(self.update_status, UpdateStatus::Available(_))
    }

    fn in_demo(&self) -> bool {
        !self.has_real && self.demo_mode
    }
}

fn format_num_hz(hz: u32) -> String {
    if hz >= 1000 && hz.is_multiple_of(1000) {
        format!("{}K Hz", hz / 1000)
    } else {
        format!("{hz} Hz")
    }
}

fn display_name(dev: &DeviceState) -> String {
    let clean = dev.name.strip_suffix(" (Demo)").unwrap_or(&dev.name);
    if dev.is_keyboard()
        || clean.starts_with("ATK ")
        || clean.starts_with("VXE ")
        || clean.starts_with("Akko ")
        || clean.starts_with("MonsGeek ")
    {
        clean.to_string()
    } else {
        format!("ATK {clean}")
    }
}

fn stage_led(dev: &DeviceState) -> Rgba {
    dev.settings
        .dpi_stages
        .get(dev.settings.active_dpi_index)
        .map(|s| stage_rgb(s.color))
        .unwrap_or(ACCENT)
}

fn link_label(dev: &DeviceState, lang: &str) -> String {
    if !dev.online {
        i18n::tr(lang, "connection.short_sleeping")
    } else if dev.connection.is_wired() {
        i18n::tr(lang, "connection.short_usb")
    } else {
        i18n::tr(lang, "connection.short_wireless")
    }
}

fn battery_text(dev: &DeviceState) -> String {
    match dev.battery {
        Some(b) => format!("{b}%"),
        None => "—".into(),
    }
}

fn format_hours_number(hours: f32) -> String {
    if hours >= 10.0 {
        (hours.round() as u32).to_string()
    } else {
        let tenths = (hours * 10.0).round() as u32;
        if tenths.is_multiple_of(10) {
            (tenths / 10).to_string()
        } else {
            format!("{}.{}", tenths / 10, tenths % 10)
        }
    }
}

fn format_duration_compact(hours: f32, lang: &str) -> String {
    if hours < 1.0 {
        let mins = if hours <= 0.01 {
            0u32
        } else {
            (hours * 60.0).round().max(1.0) as u32
        };
        i18n::tr_fmt(
            lang,
            "perf.battery_life_mins_unit",
            &[("mins", &mins.to_string())],
        )
    } else {
        let h_str = format_hours_number(hours);
        i18n::tr_fmt(lang, "perf.battery_life_hours_unit", &[("hours", &h_str)])
    }
}

fn firmware_label(dev: &DeviceState, lang: &str) -> String {
    let mouse_known = !dev.firmware.is_empty() && !dev.firmware.eq_ignore_ascii_case("unknown");
    match (mouse_known, &dev.dongle_firmware) {
        (true, Some(dfw)) => i18n::tr_fmt(
            lang,
            "overview.firmware_with_dongle",
            &[("fw", &dev.firmware), ("dongle", dfw)],
        ),
        (true, None) => dev.firmware.clone(),
        (false, Some(dfw)) => {
            i18n::tr_fmt(lang, "overview.firmware_dongle_only", &[("dongle", dfw)])
        }
        (false, None) => "—".into(),
    }
}

fn open_locales_folder() {
    let Some(dir) = i18n::locales_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Render3DKey {
    mesh_ptr: usize,
    yaw_bits: u32,
    pitch_bits: u32,
    top_hex: u32,
    hovered: Option<u8>,
    pressed_mask: u8,
    size: u32,
}

struct CachedRender3D {
    key: Render3DKey,
    frame: RenderedMouse3D,
}

pub struct GearAppView {
    core: Entity<GearCore>,
    focus_handle: FocusHandle,
    #[cfg(target_os = "macos")]
    last_titlebar_click: Option<(Instant, Point<Pixels>)>,
    dpi_edit_text: Option<String>,
    dpi_edit_fresh: bool,
    dpi_roll: NumberRollTracker,
    btn_test: ButtonTesterState,
    selected_button_slot: ButtonSlot,
    remap_category: usize,
    recording_key_slot: Option<ButtonSlot>,
    pending_left_click_warn: Option<(String, ButtonSlot, ButtonBinding)>,
    orbit_yaw: f32,
    orbit_pitch: f32,
    orbit_dragging: Option<(Point<Pixels>, f32, f32)>,
    orbit_drag_moved: bool,
    orbit_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    cached_3d: RefCell<Option<CachedRender3D>>,
    kb_selection: Vec<u8>,
    kb_remap_slot: u8,
    kb_remap_category: usize,
    kb_rt_linked: bool,
    kb_slider_bounds: keyboard_studio::KbSliderBounds,
    kb_layer: u8,
    kb_combo_mods: u8,
    /// Odometer history of keyboard slider value pills.
    kb_rolls: keyboard_studio::KbRolls,
    /// Unified Adaptive Pro-App Studio V2 UI state.
    studio: studio_state::StudioUiState,
    started: Instant,
}

impl GearAppView {
    fn new(core: Entity<GearCore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        #[allow(unused_mut)]
        let mut view = Self {
            core,
            focus_handle,
            #[cfg(target_os = "macos")]
            last_titlebar_click: None,
            dpi_edit_text: None,
            dpi_edit_fresh: false,
            dpi_roll: NumberRollTracker::default(),
            btn_test: ButtonTesterState::default(),
            selected_button_slot: ButtonSlot::Left,
            remap_category: 0,
            recording_key_slot: None,
            pending_left_click_warn: None,
            orbit_yaw: mouse_3d::THREE_QUARTER.0,
            orbit_pitch: mouse_3d::THREE_QUARTER.1,
            orbit_dragging: None,
            orbit_drag_moved: false,
            orbit_bounds: Rc::new(RefCell::new(None)),
            cached_3d: RefCell::new(None),
            kb_selection: Vec::new(),
            kb_remap_slot: 14,
            kb_remap_category: 0,
            kb_rt_linked: true,
            kb_slider_bounds: keyboard_studio::KbSliderBounds::default(),
            kb_layer: 0,
            kb_combo_mods: 0x01,
            kb_rolls: keyboard_studio::KbRolls::default(),
            studio: studio_state::StudioUiState::default(),
            started: Instant::now(),
        };
        // Snapshot helpers: preselect view, dark mode, or keyboard sub-states in debug builds.
        #[cfg(debug_assertions)]
        {
            if let Ok(view_name) = std::env::var("GEARAPP_INITIAL_VIEW") {
                // Keep the requested demo tool through the initial device sync.
                view.studio.tool_synced_device =
                    view.core.read(cx).selected_device().map(|d| d.id.clone());
                match view_name.as_str() {
                    "dpi" | "overview" => view.studio.tool = studio_state::StudioTool::Dpi,
                    "performance" | "perf" => view.studio.tool = studio_state::StudioTool::Perf,
                    "buttons" | "map" => view.studio.tool = studio_state::StudioTool::Map,
                    "test" => view.studio.tool = studio_state::StudioTool::Test,
                    "key" | "actuation" => view.studio.tool = studio_state::StudioTool::Key,
                    "extra" | "advanced" => view.studio.tool = studio_state::StudioTool::Extra,
                    "lighting" | "light" => view.studio.tool = studio_state::StudioTool::Light,
                    "settings" => {
                        view.studio.dialog = studio_state::StudioDialog::Settings { tab: 0 };
                    }
                    "settings:notifications" => {
                        view.studio.dialog = studio_state::StudioDialog::Settings { tab: 1 };
                    }
                    "settings:updates" => {
                        view.studio.dialog = studio_state::StudioDialog::Settings { tab: 2 };
                    }
                    "help" => view.studio.dialog = studio_state::StudioDialog::HelpMenu,
                    "tour" | "tour:2" | "tour:3" | "tour:4" => {
                        if let Some(dev) = view.core.read(cx).selected_device() {
                            view.studio.tool = studio_state::StudioTool::default_for(dev);
                        }
                        let step = view_name
                            .strip_prefix("tour:")
                            .and_then(|n| n.parse::<usize>().ok())
                            .unwrap_or(1)
                            - 1;
                        view.studio.dialog = studio_state::StudioDialog::Walkthrough { step };
                    }
                    "explainer:rt" => {
                        view.studio.dialog =
                            studio_state::StudioDialog::Explainer(studio_state::HelpTopic::Rt);
                    }
                    "explainer:dks" => {
                        view.studio.dialog =
                            studio_state::StudioDialog::Explainer(studio_state::HelpTopic::Dks);
                    }
                    "explainer:motion" => {
                        view.studio.dialog =
                            studio_state::StudioDialog::Explainer(studio_state::HelpTopic::Motion);
                    }
                    _ => {}
                }
            }
            if std::env::var("GEARAPP_DARK_MODE").is_ok_and(|v| v == "1" || v == "true") {
                view.core.update(cx, |core, _| {
                    core.settings.dark_mode = true;
                });
            }
            if std::env::var("GEARAPP_DARK_MODE").is_ok_and(|v| v == "0" || v == "false") {
                view.core.update(cx, |core, _| {
                    core.settings.dark_mode = false;
                });
            }
            if std::env::var("GEARAPP_KB_LAYER").is_ok_and(|v| v == "fn") {
                view.kb_layer = 1;
            }
        }
        view
    }

    fn request_button_binding(
        &mut self,
        device_id: String,
        slot: ButtonSlot,
        binding: ButtonBinding,
        cx: &mut Context<Self>,
    ) {
        self.recording_key_slot = None;
        let bindings = self
            .core
            .read(cx)
            .selected_device()
            .map(|d| d.settings.button_bindings)
            .unwrap_or_else(ButtonBinding::default_six);
        let current = bindings[slot.index()];
        if current == binding {
            self.pending_left_click_warn = None;
            cx.notify();
            return;
        }
        let left_count = bindings
            .iter()
            .filter(|&&b| b == ButtonBinding::LeftClick)
            .count();
        if current == ButtonBinding::LeftClick
            && binding != ButtonBinding::LeftClick
            && left_count <= 1
        {
            self.pending_left_click_warn = Some((device_id, slot, binding));
            cx.notify();
            return;
        }
        self.pending_left_click_warn = None;
        self.send(
            DeviceCommand::SetButtonBinding {
                device_id,
                slot,
                binding,
            },
            cx,
        );
    }

    fn send(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        self.core
            .update(cx, |core, cx| core.dispatch_command(cmd, cx));
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.scanning = true;
            core.image_cache.reset_failures();
            core.model_cache.reset_failures();
            for dev in &core.real_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                core.image_cache.ensure(&dev.name, col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                    core.model_cache.ensure(&dev.name);
                }
            }
            core.worker.send(DeviceCommand::RescanAll);
            cx.notify();
        });
    }

    fn enter_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = true;
            core.selected_device_id = core.demo_devices.first().map(|d| d.id.clone());
            for dev in &core.demo_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                }
            }
            core.refresh_tray_tooltip();
            cx.notify();
        });
    }

    fn exit_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = false;
            core.selected_device_id = core.real_devices.first().map(|d| d.id.clone());
            core.refresh_tray_tooltip();
            cx.notify();
        });
        cx.notify();
    }

    fn commit_dpi_edit(&mut self, cx: &mut Context<Self>) {
        let Some(raw) = self.dpi_edit_text.take() else {
            return;
        };
        self.dpi_edit_fresh = false;
        let trimmed = raw.trim();
        if let Ok(parsed) = trimmed.parse::<u32>()
            && let Some(dev) = self.core.read(cx).selected_device().cloned()
        {
            let clamped = parsed.clamp(dev.sensor.min_dpi(), dev.sensor.max_dpi());
            let stage = dev.settings.active_dpi_index;
            if clamped != dev.settings.active_dpi() {
                self.send(
                    DeviceCommand::SetStageDpi {
                        device_id: dev.id,
                        stage_index: stage,
                        dpi: clamped,
                    },
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // Handle ActionPicker search & live key capture first.
        if let studio_state::StudioDialog::ActionPicker(ref mut ap) = self.studio.dialog {
            let key = ev.keystroke.key.as_str();
            if key == "escape" {
                if ap.capture {
                    ap.capture = false;
                } else {
                    self.studio.dialog = studio_state::StudioDialog::None;
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if ap.capture {
                if let Some(ButtonBinding::KeyCombo { keycode: hid, .. }) =
                    keystroke_to_hid_binding(&ev.keystroke)
                {
                    self.v2_apply_action_picker([0, 0, hid, 0], cx);
                    cx.stop_propagation();
                }
                return;
            }
            if key == "backspace" {
                ap.query.pop();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if let Some(ch) = ev.keystroke.key_char.as_deref()
                && !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.platform
                && !ev.keystroke.modifiers.alt
                && ch.chars().all(|c| !c.is_control())
            {
                ap.query.push_str(ch);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            return;
        }
        if !matches!(self.studio.dialog, studio_state::StudioDialog::None)
            && ev.keystroke.key.as_str() == "escape"
        {
            self.studio.dialog = studio_state::StudioDialog::None;
            self.pending_left_click_warn = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if matches!(
            self.studio.dialog,
            studio_state::StudioDialog::HelpMenu
                | studio_state::StudioDialog::Walkthrough { .. }
                | studio_state::StudioDialog::Explainer(_)
        ) {
            cx.stop_propagation();
            return;
        }
        if self.pending_left_click_warn.is_some() && ev.keystroke.key.as_str() == "escape" {
            self.pending_left_click_warn = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Some(slot) = self.recording_key_slot {
            let key = ev.keystroke.key.as_str();
            if key == "escape"
                && !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.shift
                && !ev.keystroke.modifiers.alt
                && !ev.keystroke.modifiers.platform
            {
                self.recording_key_slot = None;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if let Some(binding) = keystroke_to_hid_binding(&ev.keystroke) {
                if let Some(dev_id) = self.core.read(cx).selected_device().map(|d| d.id.clone()) {
                    self.request_button_binding(dev_id, slot, binding, cx);
                } else {
                    self.recording_key_slot = None;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            return;
        }
        if self.dpi_edit_text.is_none() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        match key {
            "enter" | "numpadenter" => {
                self.commit_dpi_edit(cx);
                cx.stop_propagation();
                return;
            }
            "escape" => {
                self.dpi_edit_text = None;
                self.dpi_edit_fresh = false;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "backspace" => {
                if let Some(buf) = &mut self.dpi_edit_text {
                    if self.dpi_edit_fresh {
                        buf.clear();
                        self.dpi_edit_fresh = false;
                    } else {
                        buf.pop();
                    }
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "up" | "down" => {
                let step = if ev.keystroke.modifiers.shift {
                    200
                } else {
                    50
                };
                let delta = if key == "up" { step } else { -step };
                if let Some(dev) = self.core.read(cx).selected_device().cloned() {
                    let cur = self
                        .dpi_edit_text
                        .as_deref()
                        .and_then(|s| s.parse::<i32>().ok())
                        .unwrap_or(dev.settings.active_dpi() as i32);
                    let next = (cur + delta)
                        .clamp(dev.sensor.min_dpi() as i32, dev.sensor.max_dpi() as i32)
                        as u32;
                    self.dpi_edit_text = Some(next.to_string());
                    self.dpi_edit_fresh = false;
                    self.send(
                        DeviceCommand::SetStageDpi {
                            device_id: dev.id,
                            stage_index: dev.settings.active_dpi_index,
                            dpi: next,
                        },
                        cx,
                    );
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            _ => {}
        }

        if let Some(ch) = ev
            .keystroke
            .key_char
            .as_deref()
            .and_then(|s| s.chars().next())
            .or_else(|| (key.len() == 1).then(|| key.chars().next()).flatten())
            && ch.is_ascii_digit()
        {
            if let Some(buf) = &mut self.dpi_edit_text {
                if self.dpi_edit_fresh {
                    buf.clear();
                    self.dpi_edit_fresh = false;
                }
                if buf.len() < 5 {
                    buf.push(ch);
                }
            }
            cx.stop_propagation();
            cx.notify();
        }
    }

    // ── Unified 52px Native Titlebar + Toolbar (Full Drag + Double-Click Zoom) ──

    #[cfg(target_os = "macos")]
    fn handle_titlebar_mouse_down(
        &mut self,
        ev: &gpui::MouseDownEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let is_double = ev.click_count >= 2
            || self.last_titlebar_click.is_some_and(|(t, pos)| {
                now.duration_since(t) <= Duration::from_millis(450)
                    && (f32::from(ev.position.x) - f32::from(pos.x)).abs() <= 6.0
                    && (f32::from(ev.position.y) - f32::from(pos.y)).abs() <= 6.0
            });

        if is_double {
            self.last_titlebar_click = None;
            window.titlebar_double_click();
        } else {
            let origin_before = window.bounds().origin;
            window.start_window_move();
            let moved = window.bounds().origin != origin_before;
            self.last_titlebar_click = if moved {
                None
            } else {
                Some((now, ev.position))
            };
        }
    }

    /// Memoized 3D raster frame + interactive 360° orbit & per-pixel button pick viewport.
    /// In `Buttons` Remap mode, highlights the active `selected_part` directly on the 3D shell
    /// and allows clicking any part on the mesh to select its [`ButtonSlot`].
    #[allow(clippy::too_many_arguments)]
    fn mouse_3d_viewport(
        &self,
        id: &'static str,
        mesh: &Arc<MouseMesh3D>,
        top_swatch_hex: u32,
        display_size: f32,
        enable_button_pick: bool,
        selected_part: Option<u8>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered_part = if enable_button_pick {
            self.btn_test
                .hovered
                .map(|b| match b {
                    TestButton::Left => mouse_3d::PART_LEFT_CLICK,
                    TestButton::Right => mouse_3d::PART_RIGHT_CLICK,
                    TestButton::Middle => mouse_3d::PART_SCROLL_WHEEL,
                    TestButton::Back => mouse_3d::PART_SIDE_BACK,
                    TestButton::Forward => mouse_3d::PART_SIDE_FORWARD,
                })
                .or(selected_part)
        } else {
            None
        };
        let mut pressed_mask = 0u8;
        if enable_button_pick {
            for (i, &p) in self.btn_test.pressed.iter().enumerate() {
                if p {
                    pressed_mask |= 1 << i;
                }
            }
            if self.btn_test.recent_scroll_dir() != 0 {
                pressed_mask |= 1 << 2;
            }
        }

        // Keep a single crisp 480×480 raster target across all window sizes so
        // resizing or maximizing the window never triggers a mid-frame CPU
        // re-rasterization or Metal texture upload spike.
        let render_px: u32 = 480;
        let key = Render3DKey {
            mesh_ptr: Arc::as_ptr(mesh) as usize,
            yaw_bits: self.orbit_yaw.to_bits(),
            pitch_bits: self.orbit_pitch.to_bits(),
            top_hex: top_swatch_hex,
            hovered: hovered_part,
            pressed_mask,
            size: render_px,
        };

        let frame = {
            let mut slot = self.cached_3d.borrow_mut();
            if slot.as_ref().is_none_or(|c| c.key != key) {
                let rendered = mouse_3d::render_mouse_3d(
                    mesh,
                    self.orbit_yaw,
                    self.orbit_pitch,
                    top_swatch_hex,
                    hovered_part,
                    pressed_mask,
                    render_px,
                );
                *slot = Some(CachedRender3D {
                    key,
                    frame: rendered,
                });
            }
            slot.as_ref().unwrap().frame.clone()
        };

        let bounds_ref = self.orbit_bounds.clone();
        let bounds_for_move = self.orbit_bounds.clone();
        let bounds_for_up = self.orbit_bounds.clone();
        let pick_frame_move = frame.clone();
        let pick_frame_up = frame.clone();
        let is_dragging = self.orbit_dragging.is_some();

        div()
            .id(id)
            .relative()
            .w(px(display_size))
            .h(px(display_size))
            .flex_none()
            .cursor(if is_dragging {
                gpui::CursorStyle::ClosedHand
            } else if enable_button_pick {
                gpui::CursorStyle::PointingHand
            } else {
                gpui::CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        (this.orbit_yaw, this.orbit_pitch) = mouse_3d::THREE_QUARTER;
                        this.orbit_dragging = None;
                        this.orbit_drag_moved = false;
                    } else {
                        this.orbit_dragging = Some((ev.position, this.orbit_yaw, this.orbit_pitch));
                        this.orbit_drag_moved = false;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                if let Some((start_pos, start_yaw, start_pitch)) = this.orbit_dragging {
                    let dx = f32::from(ev.position.x - start_pos.x);
                    let dy = f32::from(ev.position.y - start_pos.y);
                    if dx.abs() > 3.5 || dy.abs() > 3.5 {
                        this.orbit_drag_moved = true;
                    }
                    if this.orbit_drag_moved {
                        this.orbit_yaw = start_yaw + dx * 0.013;
                        this.orbit_pitch =
                            (start_pitch + dy * 0.012).clamp(-1.35, std::f32::consts::FRAC_PI_2);
                        cx.notify();
                    }
                } else if enable_button_pick && let Some(b) = *bounds_for_move.borrow() {
                    let bw = f32::from(b.size.width).max(1.0);
                    let bh = f32::from(b.size.height).max(1.0);
                    let u = f32::from(ev.position.x - b.origin.x) / bw;
                    let v = f32::from(ev.position.y - b.origin.y) / bh;
                    let picked = pick_frame_move.pick_uv(u, v).and_then(|p| match p {
                        mouse_3d::PART_LEFT_CLICK => Some(TestButton::Left),
                        mouse_3d::PART_RIGHT_CLICK => Some(TestButton::Right),
                        mouse_3d::PART_SCROLL_WHEEL => Some(TestButton::Middle),
                        mouse_3d::PART_SIDE_BACK => Some(TestButton::Back),
                        mouse_3d::PART_SIDE_FORWARD => Some(TestButton::Forward),
                        _ => None,
                    });
                    if this.btn_test.hovered != picked {
                        this.btn_test.hovered = picked;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseUpEvent, _, cx| {
                    let was_click = this.orbit_dragging.take().is_some() && !this.orbit_drag_moved;
                    this.orbit_drag_moved = false;
                    if was_click
                        && enable_button_pick
                        && let Some(b) = *bounds_for_up.borrow()
                    {
                        let bw = f32::from(b.size.width).max(1.0);
                        let bh = f32::from(b.size.height).max(1.0);
                        let u = f32::from(ev.position.x - b.origin.x) / bw;
                        let v = f32::from(ev.position.y - b.origin.y) / bh;
                        if let Some(slot) = pick_frame_up.pick_uv(u, v).and_then(|p| match p {
                            mouse_3d::PART_LEFT_CLICK => Some(ButtonSlot::Left),
                            mouse_3d::PART_RIGHT_CLICK => Some(ButtonSlot::Right),
                            mouse_3d::PART_SCROLL_WHEEL => Some(ButtonSlot::Middle),
                            mouse_3d::PART_SIDE_BACK => Some(ButtonSlot::Back),
                            mouse_3d::PART_SIDE_FORWARD => Some(ButtonSlot::Forward),
                            _ => None,
                        }) {
                            this.selected_button_slot = slot;
                            this.recording_key_slot = None;
                            this.pending_left_click_warn = None;
                            this.studio.tool = studio_state::StudioTool::Map;
                        }
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.orbit_dragging.take().is_some() {
                        this.orbit_drag_moved = false;
                        cx.notify();
                    }
                }),
            )
            .child(
                gpui::img(frame.image)
                    .w(px(display_size))
                    .h(px(display_size))
                    .object_fit(gpui::ObjectFit::Contain),
            )
            .child(
                gpui::canvas(
                    move |bounds, _, _| {
                        *bounds_ref.borrow_mut() = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}

impl Render for GearAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = Snapshot::capture(self.core.read(cx));
        #[cfg(feature = "visual-snap")]
        let snap = if std::env::var("GEARAPP_INITIAL_VIEW").as_deref() == Ok("scanning") {
            Snapshot {
                selected: None,
                devices: Vec::new(),
                blocked: Vec::new(),
                scanning: true,
                demo_mode: false,
                has_real: false,
                ..snap
            }
        } else {
            snap
        };
        let p = studio_theme::palette(snap.settings.dark_mode);
        let v2_body = self.render_studio_v2(window, &snap, cx);

        div()
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.commit_dpi_edit(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.studio.dialog = studio_state::StudioDialog::Settings { tab: 0 };
                cx.notify();
            }))
            .on_action(|_: &CloseWindow, window, cx| {
                let core_entity = cx.global::<CoreGlobal>().0.clone();
                let run_in_bg = core_entity.read(cx).settings.run_in_background;
                window.remove_window();
                if !run_in_bg {
                    core_entity.update(cx, |core, _| {
                        core.instance_guard.take();
                    });
                    cx.quit();
                }
            })
            .on_action(|_: &MinimizeWindow, window, _| {
                window.minimize_window();
            })
            .on_action(|_: &ToggleFullScreen, window, _| {
                window.toggle_fullscreen();
            })
            .on_action(|_: &ExitFullScreen, window, _| {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            })
            .size_full()
            .bg(p.paper)
            .flex()
            .flex_col()
            .child(v2_body)
    }
}

#[cfg(target_os = "macos")]
static MACOS_NOTIFY_ISSUE: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
fn set_macos_notification_issue(issue: Option<String>) {
    let lock = MACOS_NOTIFY_ISSUE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = issue;
    }
}

#[cfg(target_os = "macos")]
fn macos_notification_issue() -> Option<String> {
    let lock = MACOS_NOTIFY_ISSUE.get_or_init(|| std::sync::Mutex::new(None));
    lock.lock().ok().and_then(|g| g.clone())
}

#[cfg(target_os = "macos")]
fn request_macos_notification_permission() {
    use block2::RcBlock;
    use objc2_foundation::{NSBundle, NSError};
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

    // Only touch UNUserNotificationCenter inside a real .app bundle (it aborts when unbundled).
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        set_macos_notification_issue(Some(
            "Launch GearApp.app from Applications to enable macOS notifications.".into(),
        ));
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let completion = RcBlock::new(|granted: objc2::runtime::Bool, err: *mut NSError| {
        if let Some(error) = unsafe { err.as_ref() } {
            set_macos_notification_issue(Some(format!(
                "macOS notifications error: {}",
                error.localizedDescription()
            )));
        } else if !granted.as_bool() {
            set_macos_notification_issue(Some(
                "Notifications disabled — enable GearApp in System Settings → Notifications."
                    .into(),
            ));
        } else {
            set_macos_notification_issue(None);
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &completion,
    );
}

fn open_or_focus_main_window(cx: &mut App) {
    if let Some(handle) = cx.windows().into_iter().next() {
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        });
        return;
    }

    let core = cx.global::<CoreGlobal>().0.clone();
    let (win_w, win_h) = {
        #[cfg(debug_assertions)]
        {
            std::env::var("GEARAPP_WINDOW_SIZE")
                .ok()
                .and_then(|s| {
                    let (w, h) = s.split_once('x')?;
                    Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
                })
                .unwrap_or((1000.0, 701.0))
        }
        #[cfg(not(debug_assertions))]
        {
            (1000.0, 701.0)
        }
    };
    let bounds = Bounds::centered(None, size(px(win_w), px(win_h)), cx);
    let window_bounds = {
        #[cfg(debug_assertions)]
        {
            if std::env::var("GEARAPP_WINDOW_SIZE").ok().as_deref() == Some("max") {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            }
        }
        #[cfg(not(debug_assertions))]
        {
            WindowBounds::Windowed(bounds)
        }
    };
    let win_res = cx.open_window(
        WindowOptions {
            window_bounds: Some(window_bounds),
            window_min_size: Some(size(px(1000.0), px(701.0))),
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            app_owns_titlebar_drag: true,
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("GearApp".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(19.0))),
            }),
            ..Default::default()
        },
        move |window, cx| cx.new(|cx| GearAppView::new(core.clone(), window, cx)),
    );
    #[cfg(feature = "visual-snap")]
    if let Ok(snap_path) = std::env::var("GEARAPP_SNAPSHOT_PATH") {
        cx.spawn(async move |cx| {
            if let Ok(handle) = win_res.await {
                if std::env::var("GEARAPP_FORCE_DEMO").is_ok() {
                    cx.background_executor()
                        .timer(Duration::from_millis(750))
                        .await;
                } else {
                    for _ in 0..40 {
                        let done = cx.update(|cx| {
                            let core = cx.global::<CoreGlobal>().0.clone();
                            !core.read(cx).scanning
                        });
                        if done {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                }
                let _ = handle.update(cx, |_, window, _| {
                    window.refresh();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let res = handle.update(cx, |_, window, _| window.render_to_image());
                match res {
                    Ok(Ok(img)) => {
                        if let Err(err) = img.save(&snap_path) {
                            eprintln!("visual-snap save failed ({snap_path}): {err}");
                        }
                    }
                    Ok(Err(err)) => eprintln!("visual-snap render_to_image failed: {err}"),
                    Err(err) => eprintln!("visual-snap window update failed: {err}"),
                }
            }
            cx.update(|cx| {
                let core = cx.global::<CoreGlobal>().0.clone();
                core.update(cx, |core, _| {
                    core.force_quit = true;
                    core.instance_guard.take();
                });
            });
            std::process::exit(0);
        })
        .detach();
        return;
    }
    win_res.detach_and_log_err(cx);
    cx.activate(true);
}

fn run_cli_probe() {
    println!("GearApp v{CURRENT_VERSION} — Real HID Hardware Probe");
    let api = match hidapi::HidApi::new() {
        Ok(api) => api,
        Err(err) => {
            eprintln!("Failed to initialize HID API: {err}");
            std::process::exit(1);
        }
    };

    let res = drivers::discover_all_devices(&api);
    println!("\nConnected devices: {}", res.drivers.len());
    for drv in &res.drivers {
        let s = drv.state();
        println!("----------------------------------------");
        println!("Name:        {}", s.name);
        println!("USB Product: {}", s.product_name);
        println!("VID:PID:     {:04X}:{:04X}", s.vendor_id, s.product_id);
        println!(
            "Connection:  {} (online={})",
            s.connection.label(),
            s.online
        );
        println!(
            "Battery:     {:?}% (charging={}, voltage={:?} mV)",
            s.battery, s.charging, s.voltage_mv
        );
        if let Some(kb) = &s.keyboard {
            let pk = kb.primary_key();
            println!(
                "Firmware:    usb={}, rf={:?}, serial={}",
                s.firmware, s.dongle_firmware, s.serial
            );
            let preset_str = match kb.mag_preset_mode {
                Some(0) => " · Preset: Comfort (2.0mm)",
                Some(1) => " · Preset: Sensitive (0.5mm)",
                Some(2) => " · Preset: Gaming (0.5mm + RT)",
                Some(3) => " · Preset: Custom",
                _ => "",
            };
            println!(
                "Keyboard:    {} · {} · FW device_id={} · Profile {}{}",
                kb.layout.short_label(),
                kb.proto.label(),
                kb.firmware_device_id,
                kb.profile_index + 1,
                preset_str,
            );
            if kb.has_hall_effect {
                println!(
                    "Polling:     {} Hz | Actuation: {} | RT: {} ({} / {}) | DZ: {} | SOCD A↔D: {}",
                    kb.polling_rate_hz,
                    keyboard_ui::format_mm(pk.actuation_um10),
                    if pk.rapid_trigger { "ON" } else { "OFF" },
                    keyboard_ui::format_mm(pk.rt_press_um10),
                    keyboard_ui::format_mm(pk.rt_release_um10),
                    keyboard_ui::format_mm(pk.bottom_deadzone_um10),
                    if kb.is_ad_socd_enabled() { "ON" } else { "OFF" },
                );
                println!(
                    "RGB:         mode={} bright={}/{} speed={}/{} dazzle={} color=#{:02X}{:02X}{:02X} | Sleep: 2.4G={}s/{}m BT={}s/{}m{}",
                    kb.rgb.mode,
                    kb.rgb.brightness,
                    kb.max_brightness,
                    kb.rgb.speed,
                    kb.max_speed,
                    kb.rgb.dazzle,
                    kb.rgb.color.0,
                    kb.rgb.color.1,
                    kb.rgb.color.2,
                    kb.sleep.rf24_idle_secs,
                    kb.sleep.rf24_deep_secs / 60,
                    kb.sleep.bt_idle_secs,
                    kb.sleep.bt_deep_secs / 60,
                    if kb.dual_link_merged {
                        " · Dual USB-C+2.4G merged"
                    } else {
                        ""
                    },
                );
            } else {
                println!(
                    "Backlight:   {} | mode={} bright={}/{} speed={}/{} color=#{:02X}{:02X}{:02X} | Sleep code: {:?} | Keymap: {}",
                    if kb.supports_rgb_color {
                        "RGB"
                    } else {
                        "Single-LED"
                    },
                    kb.rgb.mode,
                    kb.rgb.brightness,
                    kb.max_brightness,
                    kb.rgb.speed,
                    kb.max_speed,
                    kb.rgb.color.0,
                    kb.rgb.color.1,
                    kb.rgb.color.2,
                    kb.rk_sleep_code,
                    kb.supports_keymap,
                );
            }
        } else {
            println!("CID/MID:     {:?}", s.cid_mid);
            println!("Sensor:      {}", s.sensor.label());
            println!(
                "Firmware:    mouse={}, dongle={:?}, serial={}",
                s.firmware, s.dongle_firmware, s.serial
            );
            println!(
                "Polling:     {} Hz | Profile: {} | LOD: {} | Debounce: {}ms",
                s.settings.polling_rate_hz,
                s.settings.profile_index + 1,
                s.settings.lod_label(),
                s.settings.debounce_ms
            );
            println!(
                "Tuning:      motion_sync={} ripple={} angle_snap={} sleep={} ({}s)",
                s.settings.motion_sync,
                s.settings.ripple_control,
                s.settings.angle_snapping,
                s.settings.sleep_enabled,
                s.settings.sleep_secs
            );
            println!(
                "DPI active:  Stage {}/{} = {} DPI",
                s.settings.active_dpi_index + 1,
                s.settings.active_stage_count(),
                s.settings.active_dpi()
            );
            for (i, st) in s
                .settings
                .dpi_stages
                .iter()
                .take(s.settings.active_stage_count())
                .enumerate()
            {
                println!(
                    "  Stage {}: {}x{} DPI (RGB #{:02X}{:02X}{:02X})",
                    i + 1,
                    st.x,
                    st.y,
                    st.color.0,
                    st.color.1,
                    st.color.2
                );
            }
        }
    }

    if res.drivers.is_empty() {
        let raw_atk: Vec<_> = api
            .device_list()
            .filter(|i| drivers::SUPPORTED_VIDS.contains(&i.vendor_id()))
            .collect();
        if !raw_atk.is_empty() {
            println!(
                "\nRaw supported HID interfaces seen by OS ({}):",
                raw_atk.len()
            );
            for info in raw_atk {
                println!(
                    "  - {:04X}:{:04X} if={} usage_page=0x{:04X} usage=0x{:04X} product={:?}",
                    info.vendor_id(),
                    info.product_id(),
                    info.interface_number(),
                    info.usage_page(),
                    info.usage(),
                    info.product_string().unwrap_or("")
                );
            }
        }
    }

    if !res.blocked.is_empty() {
        println!(
            "\nDetected ATK hardware blocked by OS permissions ({}):",
            res.blocked.len()
        );
        for b in &res.blocked {
            println!(
                "  - {} ({:04X}:{:04X}, {}): {}",
                b.product_name, b.vendor_id, b.product_id, b.protocol, b.reason
            );
            if b.is_permission_error {
                println!(
                    "    Fix on macOS: System Settings -> Privacy & Security -> Input Monitoring -> allow your terminal / GearApp, then re-run."
                );
            }
        }
    }
}

// Finder uses the icon catalog in the packaged app. A bare cargo run has no bundle.
#[cfg(target_os = "macos")]
fn set_unbundled_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{NSBundle, NSData};

    if NSBundle::mainBundle().bundleIdentifier().is_some() {
        return;
    }
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../assets/icons/GearApp.icns"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        // SAFETY: AppKit receives a non-null NSImage on the main thread.
        unsafe {
            NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&image))
        };
    }
}

fn main() {
    updater::cleanup_old_binary();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--probe") {
        run_cli_probe();
        return;
    }

    let start_in_background = args.iter().any(|a| a == "--background");
    let relaunch = args.iter().any(|a| a == "--relaunch");

    let instance_guard = match single_instance::acquire(!start_in_background, relaunch) {
        single_instance::AcquireResult::Primary(guard) => guard,
        single_instance::AcquireResult::AlreadyRunning => return,
    };
    let mut instance_guard = Some(instance_guard);

    let app = application()
        .with_assets(assets::EmbeddedAssets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_reopen(|cx| {
        open_or_focus_main_window(cx);
    });

    app.run(move |cx: &mut App| {
        cx.set_app_identity("com.dino.gearapp", "GearApp");
        cx.on_system_notification_response(|_, _| {});
        #[cfg(target_os = "macos")]
        {
            set_unbundled_dock_icon();
            request_macos_notification_permission();
        }

        let guard = instance_guard
            .take()
            .expect("single-instance guard should be available at startup");
        let core = cx.new(|cx| GearCore::new(guard, cx));
        cx.set_global(CoreGlobal(core));

        cx.on_action(|_: &Quit, cx| {
            let core = cx.global::<CoreGlobal>().0.clone();
            core.update(cx, |core, _| {
                core.flush_all_pending_writes();
                core.force_quit = true;
                core.instance_guard.take();
            });
            cx.quit();
        });

        #[cfg(target_os = "macos")]
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
            KeyBinding::new("cmd-m", MinimizeWindow, None),
            KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
            KeyBinding::new("escape", ExitFullScreen, None),
        ]);

        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("ctrl-w", CloseWindow, None),
            KeyBinding::new("f11", ToggleFullScreen, None),
            KeyBinding::new("ctrl-,", OpenSettings, None),
            KeyBinding::new("escape", ExitFullScreen, None),
        ]);

        cx.set_menus(vec![
            Menu::new("GearApp").items(vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::action("Quit GearApp", Quit),
            ]),
            Menu::new("Window").items(vec![
                MenuItem::action("Minimize", MinimizeWindow),
                MenuItem::action("Toggle Full Screen", ToggleFullScreen),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
            ]),
        ]);

        cx.on_window_closed(|cx, _| {
            let core_entity = cx.global::<CoreGlobal>().0.clone();
            let should_quit = {
                let core = core_entity.read(cx);
                core.force_quit || !core.settings.run_in_background
            };
            if should_quit && cx.windows().is_empty() {
                core_entity.update(cx, |core, _| {
                    core.flush_all_pending_writes();
                    core.instance_guard.take();
                });
                cx.quit();
            }
        })
        .detach();

        if !start_in_background {
            open_or_focus_main_window(cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_queue_debounces_rapid_clicks_into_single_write() {
        let mut q = WriteQueue::default();
        let t0 = Instant::now();
        let dev = "mouse-1".to_string();

        for (step, dpi) in [850u32, 900, 950, 1000, 1050].into_iter().enumerate() {
            let t = t0 + Duration::from_millis(step as u64 * 40);
            let immediate = q.enqueue(
                DeviceCommand::SetStageDpi {
                    device_id: dev.clone(),
                    stage_index: 1,
                    dpi,
                },
                t,
            );
            assert!(immediate.is_empty());
            assert!(q.flush_due(t).is_empty());
        }

        // Still inside 220ms debounce window after the last click at t0 + 160ms.
        assert!(q.flush_due(t0 + Duration::from_millis(340)).is_empty());

        // Once the user pauses past 220ms, only ONE final write (1050 DPI) is emitted.
        let flushed = q.flush_due(t0 + Duration::from_millis(400));
        assert_eq!(flushed.len(), 1);
        assert!(matches!(
            &flushed[0],
            DeviceCommand::SetStageDpi {
                stage_index: 1,
                dpi: 1050,
                ..
            }
        ));
    }

    #[test]
    fn write_queue_prevents_snapback_until_hardware_catches_up() {
        let mut q = WriteQueue::default();
        let t0 = Instant::now();
        let devices = demo_devices();
        let dev_id = devices[0].id.clone();

        // User rapidly raises stage 1 DPI from 800 -> 1200 and changes polling 4000 -> 8000.
        q.enqueue(
            DeviceCommand::SetStageDpi {
                device_id: dev_id.clone(),
                stage_index: 1,
                dpi: 1200,
            },
            t0,
        );
        q.enqueue(
            DeviceCommand::SetPollingRate {
                device_id: dev_id.clone(),
                hz: 8000,
            },
            t0 + Duration::from_millis(20),
        );

        // Stale snapshot arrives while writes are still pending -> UI MUST NOT snap back.
        let mut stale = demo_devices();
        stale[0].settings.dpi_stages[1].x = 800;
        stale[0].settings.polling_rate_hz = 4000;
        q.protect_snapshot(&mut stale, t0 + Duration::from_millis(80));
        assert_eq!(stale[0].settings.dpi_stages[1].x, 1200);
        assert_eq!(stale[0].settings.polling_rate_hz, 8000);

        // Flush writes to hardware -> they move into in_flight shield.
        let sent = q.flush_due(t0 + Duration::from_millis(300));
        assert_eq!(sent.len(), 2);

        // Another stale snapshot arrives while USB HID write is in-flight -> still protected!
        let mut stale2 = demo_devices();
        stale2[0].settings.dpi_stages[1].x = 800;
        stale2[0].settings.polling_rate_hz = 4000;
        q.protect_snapshot(&mut stale2, t0 + Duration::from_millis(450));
        assert_eq!(stale2[0].settings.dpi_stages[1].x, 1200);
        assert_eq!(stale2[0].settings.polling_rate_hz, 8000);

        // Hardware catches up -> shield clears cleanly.
        let mut fresh = demo_devices();
        fresh[0].settings.dpi_stages[1].x = 1200;
        fresh[0].settings.polling_rate_hz = 8000;
        q.protect_snapshot(&mut fresh, t0 + Duration::from_millis(550));
        assert!(q.in_flight.is_empty());
    }

    #[test]
    fn write_queue_flushes_old_profile_edits_before_profile_switch() {
        let mut q = WriteQueue::default();
        let t0 = Instant::now();
        let dev_id = "m1".to_string();

        q.enqueue(
            DeviceCommand::SetMotionSync {
                device_id: dev_id.clone(),
                enabled: false,
            },
            t0,
        );
        let immediate = q.enqueue(
            DeviceCommand::SetProfile {
                device_id: dev_id.clone(),
                profile: 2,
            },
            t0 + Duration::from_millis(50),
        );
        assert_eq!(immediate.len(), 1);
        assert!(matches!(
            &immediate[0],
            DeviceCommand::SetMotionSync { enabled: false, .. }
        ));
        // Old-profile in-flight shield is dropped so new profile's hardware state loads cleanly.
        assert!(q.in_flight.is_empty());

        let switched = q.flush_due(t0 + Duration::from_millis(250));
        assert_eq!(switched.len(), 1);
        assert!(matches!(
            &switched[0],
            DeviceCommand::SetProfile { profile: 2, .. }
        ));
    }

    #[test]
    fn write_queue_purge_device_clears_only_unplugged_device() {
        let mut q = WriteQueue::default();
        let t0 = Instant::now();

        q.enqueue(
            DeviceCommand::SetPollingRate {
                device_id: "m1".into(),
                hz: 4000,
            },
            t0,
        );
        q.enqueue(
            DeviceCommand::SetPollingRate {
                device_id: "m2".into(),
                hz: 2000,
            },
            t0,
        );
        // Move both into in_flight, then add a fresh pending edit on m1 and m2.
        assert_eq!(q.flush_due(t0 + Duration::from_millis(200)).len(), 2);
        q.enqueue(
            DeviceCommand::SetStageDpi {
                device_id: "m1".into(),
                stage_index: 0,
                dpi: 1600,
            },
            t0 + Duration::from_millis(250),
        );
        q.enqueue(
            DeviceCommand::SetStageDpi {
                device_id: "m2".into(),
                stage_index: 0,
                dpi: 800,
            },
            t0 + Duration::from_millis(250),
        );

        // Unplugging m1 drops both its pending & in-flight entries without touching m2.
        q.purge_device("m1");
        assert!(!q.pending.keys().any(|k| k.device_id() == "m1"));
        assert!(!q.in_flight.keys().any(|k| k.device_id() == "m1"));
        assert!(q.pending.keys().any(|k| k.device_id() == "m2"));
        assert!(q.in_flight.keys().any(|k| k.device_id() == "m2"));
    }
}
