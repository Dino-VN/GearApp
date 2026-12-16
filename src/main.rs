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
mod keyboard_rk84;
mod keyboard_studio;
mod keyboard_ui;
mod models;
mod mouse_3d;
mod mouse_images;
mod settings;
mod single_instance;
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
    Animation, AnimationExt, AnyElement, App, Bounds, Context, Div, Entity, FocusHandle,
    FontWeight, Global, IntoElement, KeyBinding, KeyDownEvent, Menu, MenuItem, MouseButton,
    NavigationDirection, Pixels, Point, QuitMode, Render, Rgba, ScrollHandle, SharedString, Size,
    SystemNotification, Window, WindowBounds, WindowControlArea, WindowOptions, actions, div,
    point, prelude::*, pulsating_between, px, rgb, size,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Devices,
    Studio,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StudioTab {
    Overview,
    Performance,
    Buttons,
    /// Keyboard-only dedicated RGB studio.
    Lighting,
}

impl StudioTab {
    const ALL: [Self; 3] = [Self::Overview, Self::Performance, Self::Buttons];
    const KEYBOARD: [Self; 4] = [Self::Overview, Self::Performance, Self::Buttons, Self::Lighting];
    const KEYBOARD_MECH_RGB: [Self; 3] = [Self::Overview, Self::Buttons, Self::Lighting];
    const KEYBOARD_MECH_SINGLE: [Self; 2] = [Self::Overview, Self::Lighting];

    fn label(self, lang: &str) -> String {
        match self {
            Self::Overview => i18n::tr(lang, "nav.overview"),
            Self::Performance => i18n::tr(lang, "nav.performance"),
            Self::Buttons => i18n::tr(lang, "nav.buttons"),
            Self::Lighting => i18n::tr(lang, "kb.tab_lighting"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonsMode {
    Remap = 0,
    Tester = 1,
}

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
        "a" => 0x04, "b" => 0x05, "c" => 0x06, "d" => 0x07, "e" => 0x08, "f" => 0x09,
        "g" => 0x0A, "h" => 0x0B, "i" => 0x0C, "j" => 0x0D, "k" => 0x0E, "l" => 0x0F,
        "m" => 0x10, "n" => 0x11, "o" => 0x12, "p" => 0x13, "q" => 0x14, "r" => 0x15,
        "s" => 0x16, "t" => 0x17, "u" => 0x18, "v" => 0x19, "w" => 0x1A, "x" => 0x1B,
        "y" => 0x1C, "z" => 0x1D,
        "1" => 0x1E, "2" => 0x1F, "3" => 0x20, "4" => 0x21, "5" => 0x22,
        "6" => 0x23, "7" => 0x24, "8" => 0x25, "9" => 0x26, "0" => 0x27,
        "enter" | "numpadenter" => 0x28,
        "escape" => 0x29,
        "backspace" => 0x2A,
        "tab" => 0x2B,
        "space" => 0x2C,
        "-" => 0x2D, "=" => 0x2E, "[" => 0x2F, "]" => 0x30, "\\" => 0x31,
        ";" => 0x33, "'" => 0x34, "`" => 0x35, "," => 0x36, "." => 0x37, "/" => 0x38,
        "f1" => 0x3A, "f2" => 0x3B, "f3" => 0x3C, "f4" => 0x3D, "f5" => 0x3E, "f6" => 0x3F,
        "f7" => 0x40, "f8" => 0x41, "f9" => 0x42, "f10" => 0x43, "f11" => 0x44, "f12" => 0x45,
        "insert" => 0x49, "home" => 0x4A, "pageup" => 0x4B, "delete" => 0x4C,
        "end" => 0x4D, "pagedown" => 0x4E,
        "right" => 0x4F, "left" => 0x50, "down" => 0x51, "up" => 0x52,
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
                parts.push(if cfg!(target_os = "macos") { "Cmd" } else { "Win" }.into());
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

    fn from_mouse_button(b: MouseButton) -> Option<Self> {
        match b {
            MouseButton::Left => Some(Self::Left),
            MouseButton::Right => Some(Self::Right),
            MouseButton::Middle => Some(Self::Middle),
            MouseButton::Navigate(NavigationDirection::Back) => Some(Self::Back),
            MouseButton::Navigate(NavigationDirection::Forward) => Some(Self::Forward),
        }
    }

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
                kb.keys[idx].dks_travel_um10 =
                    config.dynamic_travel_um10.clamp(kb.min_travel_um10, kb.max_travel_um10);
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
            .is_some_and(|d| d.settings.sleep_enabled == *enabled && d.settings.sleep_secs == *secs),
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
        } => devices.iter().find(|d| &d.id == device_id).is_some_and(|d| {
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
                    a.mode == 7 && a.socd_partner == *key_b && b.mode == 7 && b.socd_partner == *key_a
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
    fn new(
        instance_guard: single_instance::SingleInstanceGuard,
        cx: &mut Context<Self>,
    ) -> Self {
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
                            let preferred = match std::env::var("GEARAPP_INITIAL_DEVICE").ok().as_deref() {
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
                            self.last_known_dpi
                                .insert(d.id.clone(), (stage_index, dpi));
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
        if let Some(id) = &self.selected_device_id {
            if let Some(found) = list.iter().find(|d| &d.id == id) {
                return Some(found);
            }
        }
        list.first()
    }

    fn selected_demo_mut(&mut self) -> Option<&mut DeviceState> {
        if !self.real_devices.is_empty() || !self.demo_mode {
            return None;
        }
        let target_id = self.selected_device_id.clone();
        if let Some(id) = target_id {
            if let Some(pos) = self.demo_devices.iter().position(|d| d.id == id) {
                return self.demo_devices.get_mut(pos);
            }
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
            if let Some(&(prev_charging, prev_bat)) = self.last_charging_state.get(&dev.id) {
                if self.settings.charging_alert {
                    if !prev_charging && dev.charging {
                        cx.show_system_notification(SystemNotification {
                            tag: format!("gearapp-charge-{}", dev.id).into(),
                            title: i18n::tr_fmt(
                                &lang,
                                "notify.charging_title",
                                &[("device", &dev_name)],
                            )
                            .into(),
                            body: i18n::tr_fmt(
                                &lang,
                                "notify.charging_body",
                                &[("battery", &bat_str)],
                            )
                            .into(),
                            actions: Vec::new(),
                        });
                    } else if dev.charging
                        && battery >= 100
                        && prev_bat.is_some_and(|b| b < 100)
                    {
                        cx.show_system_notification(SystemNotification {
                            tag: format!("gearapp-charge-{}", dev.id).into(),
                            title: i18n::tr_fmt(
                                &lang,
                                "notify.full_title",
                                &[("device", &dev_name)],
                            )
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
            }
            self.last_charging_state
                .insert(dev.id.clone(), (dev.charging, Some(battery)));

            if dev.charging || battery > 20 {
                self.last_battery_alert.remove(&dev.id);
                continue;
            }
            let threshold = match battery {
                0..=5 => 5,
                _ => 20,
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
                DeviceCommand::RefreshDevice { .. } | DeviceCommand::RescanAll | _ => {}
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
    if hz >= 1000 && hz % 1000 == 0 {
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

fn connection_label(conn: device::ConnectionKind, lang: &str) -> String {
    use device::ConnectionKind::*;
    let key = match conn {
        Wireless1K => "connection.wireless_1k",
        Wireless2K => "connection.wireless_2k",
        Wireless4K => "connection.wireless_4k",
        Wireless8K => "connection.wireless_8k",
        NearLink => "connection.nearlink",
        Wired1K => "connection.wired_1k",
        Wired2K => "connection.wired_2k",
        Wired4K => "connection.wired_4k",
        Wired8K => "connection.wired_8k",
        Bluetooth => "connection.bluetooth",
        Sleeping => "connection.sleeping",
        Disconnected => "connection.disconnected",
    };
    i18n::tr(lang, key)
}

fn link_icon_path(dev: &DeviceState) -> &'static str {
    if dev.connection.is_wired() {
        "icons/usb.svg"
    } else {
        "icons/wireless.svg"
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
        if tenths % 10 == 0 {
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

fn battery_warning(dev: &DeviceState, lang: &str) -> Option<(String, Rgba)> {
    if !dev.online {
        return Some((i18n::tr(lang, "devices.battery_sleeping_hint"), TEXT_2));
    }
    if dev.charging {
        return None;
    }
    match dev.battery? {
        0..=1 => Some((i18n::tr(lang, "devices.battery_critical"), CRITICAL)),
        2..=10 => Some((i18n::tr(lang, "devices.battery_very_low"), CRITICAL)),
        11..=15 => Some((i18n::tr(lang, "devices.battery_low_15"), WARNING)),
        16..=20 => Some((i18n::tr(lang, "devices.battery_low_20"), WARNING)),
        _ => None,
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
enum LayoutTier {
    /// Minimum / default window (`1000×701` up to `<1360px` wide or `<780px` tall).
    Compact,
    /// Medium widescreen (`>=1360px` wide).
    Wide,
    /// Fullscreen / 1080p+ Studio (`>=1600px` wide and `>=860px` tall).
    Stage,
}

impl LayoutTier {
    fn from_viewport(vp: Size<Pixels>) -> Self {
        let w = f32::from(vp.width);
        let h = f32::from(vp.height);
        if w >= 1600.0 && h >= 860.0 {
            Self::Stage
        } else if w >= 1360.0 {
            Self::Wide
        } else {
            Self::Compact
        }
    }
}

fn colorway_label(id: &str, fallback: &str, lang: &str) -> String {
    if !lang.eq_ignore_ascii_case("vi") {
        return fallback.to_string();
    }
    match id {
        "black" => "Đen",
        "white" => "Trắng",
        "red" => "Đỏ",
        "scarlet" => "Đỏ thẫm",
        "rose-red" => "Đỏ hồng",
        "metal-red" => "Đỏ kim loại",
        "orange" => "Cam",
        "pink" => "Hồng",
        "silver" => "Bạc",
        "purple" => "Tím",
        "metal-purple" => "Tím kim loại",
        "blue" => "Xanh dương",
        "green" => "Xanh lá",
        "yellow" => "Vàng",
        "white-gold" => "Trắng vàng",
        "gold" => "Vàng ánh kim",
        "cyan" => "Xanh ngọc",
        "gray" | "grey" => "Xám",
        _ => fallback,
    }
    .to_string()
}

/// Adaptive content container that scales smoothly with viewport width
/// (`960px` at `1000×701` up to `1560px` on `1920×991`) without abrupt resize snaps.
fn content_wrap_for(vp: Size<Pixels>) -> Div {
    let w = f32::from(vp.width);
    let max_w = if w <= 1040.0 {
        960.0
    } else {
        (w * 0.84).clamp(960.0, 1560.0)
    };
    div().w_full().max_w(px(max_w)).mx_auto().px(px(28.0))
}

/// Hero-probe key of the Overview showcase illustration slot.
const SHOWCASE_HERO_KEY: &str = "showcase";

/// Hero-probe key of a device card's illustration slot on the Devices screen.
fn card_hero_key(device_id: &str) -> String {
    format!("card:{device_id}")
}

/// A shared-element mouse flight queued for the screen being entered.
#[derive(Clone)]
struct PendingHero {
    flight: HeroFlight,
    device_id: String,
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
    screen: Screen,
    studio_tab: StudioTab,
    settings_return: Screen,
    active_studio_device_id: Option<String>,
    nav_epoch: usize,
    screen_epoch: usize,
    nav_dir: NavDir,
    last_nav_at: Option<Instant>,
    hero: Option<PendingHero>,
    hero_probe: HeroProbe,
    #[allow(dead_code)]
    last_titlebar_click: Option<(Instant, Point<Pixels>)>,
    dpi_edit_text: Option<String>,
    dpi_edit_fresh: bool,
    dpi_roll: NumberRollTracker,
    btn_test: ButtonTesterState,
    buttons_mode: ButtonsMode,
    selected_button_slot: ButtonSlot,
    remap_category: usize,
    recording_key_slot: Option<ButtonSlot>,
    pending_left_click_warn: Option<(String, ButtonSlot, ButtonBinding)>,
    pending_reset_buttons_confirm: Option<String>,
    dpi_bar_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    dpi_bar_dragging: bool,
    devices_scroll: ScrollHandle,
    studio_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    orbit_yaw: f32,
    orbit_pitch: f32,
    orbit_dragging: Option<(Point<Pixels>, f32, f32)>,
    orbit_drag_moved: bool,
    orbit_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    cached_3d: RefCell<Option<CachedRender3D>>,
    kb_selection: Vec<u8>,
    kb_remap_slot: u8,
    kb_remap_category: usize,
    kb_inspector_tab: usize,
    kb_light_dock: usize,
    kb_rt_linked: bool,
    kb_slider_drag: Option<keyboard_studio::KbDrag>,
    kb_slider_bounds: keyboard_studio::KbSliderBounds,
    kb_layer: u8,
    kb_keymap_dock: usize,
    kb_combo_mods: u8,
    kb_adv: Option<keyboard_studio::KbAdvDraft>,
    kb_reset_confirm: Option<String>,
    /// Odometer history of keyboard slider value pills.
    kb_rolls: keyboard_studio::KbRolls,
}

impl GearAppView {
    fn new(core: Entity<GearCore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        #[allow(unused_mut)]
        let (mut screen, mut studio_tab, mut settings_return) =
            (Screen::Devices, StudioTab::Overview, Screen::Devices);
        #[cfg(debug_assertions)]
        if let Ok(view) = std::env::var("GEARAPP_INITIAL_VIEW") {
            match view.as_str() {
                "overview" => {
                    screen = Screen::Studio;
                    studio_tab = StudioTab::Overview;
                }
                "performance" => {
                    screen = Screen::Studio;
                    studio_tab = StudioTab::Performance;
                }
                "buttons" => {
                    screen = Screen::Studio;
                    studio_tab = StudioTab::Buttons;
                }
                "lighting" => {
                    screen = Screen::Studio;
                    studio_tab = StudioTab::Lighting;
                }
                "settings" => {
                    screen = Screen::Settings;
                    settings_return = Screen::Studio;
                }
                _ => {}
            }
        }
        #[allow(unused_mut)]
        let mut view = Self {
            core,
            focus_handle,
            screen,
            studio_tab,
            settings_return,
            active_studio_device_id: None,
            nav_epoch: 0,
            screen_epoch: 0,
            nav_dir: NavDir::Up,
            last_nav_at: None,
            hero: None,
            hero_probe: HeroProbe::default(),
            last_titlebar_click: None,
            dpi_edit_text: None,
            dpi_edit_fresh: false,
            dpi_roll: NumberRollTracker::default(),
            btn_test: ButtonTesterState::default(),
            buttons_mode: ButtonsMode::Remap,
            selected_button_slot: ButtonSlot::Left,
            remap_category: 0,
            recording_key_slot: None,
            pending_left_click_warn: None,
            pending_reset_buttons_confirm: None,
            dpi_bar_bounds: Rc::new(RefCell::new(None)),
            dpi_bar_dragging: false,
            devices_scroll: ScrollHandle::new(),
            studio_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            orbit_yaw: -0.62,
            orbit_pitch: 0.76,
            orbit_dragging: None,
            orbit_drag_moved: false,
            orbit_bounds: Rc::new(RefCell::new(None)),
            cached_3d: RefCell::new(None),
            kb_selection: Vec::new(),
            kb_remap_slot: 14,
            kb_remap_category: 0,
            kb_inspector_tab: 0,
            kb_light_dock: 0,
            kb_rt_linked: true,
            kb_slider_drag: None,
            kb_slider_bounds: keyboard_studio::KbSliderBounds::default(),
            kb_layer: 0,
            kb_keymap_dock: 0,
            kb_combo_mods: 0x01,
            kb_adv: None,
            kb_reset_confirm: None,
            kb_rolls: keyboard_studio::KbRolls::default(),
        };
        // Snapshot helpers: preselect keyboard dock sub-tab / Fn layer.
        #[cfg(debug_assertions)]
        {
            if let Some(n) = std::env::var("GEARAPP_KB_DOCK").ok().and_then(|v| v.parse::<usize>().ok()) {
                view.kb_inspector_tab = n;
                view.kb_keymap_dock = n;
                view.kb_light_dock = n;
            }
            if std::env::var("GEARAPP_KB_LAYER").is_ok_and(|v| v == "fn") {
                view.kb_layer = 1;
            }
        }
        view
    }

    /// Starts a navigation: bumps the transition epochs that key every
    /// entrance animation, and drops any stale hero flight.
    fn begin_nav(&mut self, dir: NavDir, screen_changed: bool) {
        self.nav_dir = dir;
        self.nav_epoch = self.nav_epoch.wrapping_add(1);
        if screen_changed {
            self.screen_epoch = self.screen_epoch.wrapping_add(1);
        }
        self.last_nav_at = Some(Instant::now());
        self.hero = None;
        self.dpi_roll.settle();
        self.recording_key_slot = None;
        self.pending_left_click_warn = None;
        self.pending_reset_buttons_confirm = None;
        self.dpi_bar_dragging = false;
        self.kb_slider_drag = None;
        self.kb_reset_confirm = None;
    }

    /// Returns `true` only shortly after an actual screen/tab navigation so
    /// resizing or maximizing the window across `LayoutTier` breakpoints never
    /// replays entrance fade-ins mid-resize.
    fn should_animate_nav(&self) -> bool {
        self.last_nav_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(650))
    }

    /// Shared Studio tab entrance (mouse **and** keyboard): a directional
    /// glide that follows the tab-switch direction, instant on first open or
    /// on resize. `delay_ms` staggers cards (clamped to 60 ms by `Reveal::nav`).
    fn nav_reveal(&self, delay_ms: u64) -> Reveal {
        if !self.should_animate_nav() || self.nav_epoch == 0 {
            Reveal::instant()
        } else {
            Reveal::nav(self.nav_dir, delay_ms)
        }
    }

    /// Wraps a Studio card in the shared [`Self::nav_reveal`] entrance.
    fn nav_in<E>(&self, id: &'static str, delay_ms: u64, el: E) -> AnyElement
    where
        E: Styled + IntoElement + 'static,
    {
        reveal((id, self.nav_epoch), self.nav_reveal(delay_ms), el)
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

    fn open_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.dpi_edit_text = None;
        let from = self.hero_probe.get(&card_hero_key(&device_id));
        let hero_device = device_id.clone();
        let sync_device = device_id.clone();
        self.active_studio_device_id = Some(device_id.clone());
        self.core.update(cx, |core, cx| {
            core.selected_device_id = Some(device_id);
            core.refresh_tray_tooltip();
            if !core.demo_mode && !core.real_devices.is_empty() {
                core.worker.send(DeviceCommand::SyncDeviceOnOpen {
                    device_id: sync_device,
                });
            }
            cx.notify();
        });
        self.screen = Screen::Studio;
        self.studio_tab = StudioTab::Overview;
        // Keyboard UI state never leaks across devices.
        self.kb_selection.clear();
        self.kb_remap_slot = 14;
        self.kb_layer = 0;
        self.kb_adv = None;
        self.kb_rolls.reset();
        self.begin_nav(NavDir::Forward, true);
        // Shared-element flight: card illustration → Overview showcase.
        self.hero = from.map(|from| PendingHero {
            flight: HeroFlight {
                from,
                epoch: self.nav_epoch,
            },
            device_id: hero_device,
        });
        cx.notify();
    }

    fn show_devices(&mut self, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        if self.screen != Screen::Devices {
            let from_showcase =
                self.screen == Screen::Studio && self.studio_tab == StudioTab::Overview;
            let device_id = self.core.read(cx).selected_device().map(|d| d.id.clone());
            self.screen = Screen::Devices;
            self.active_studio_device_id = None;
            self.begin_nav(NavDir::Back, true);
            // Reverse shared-element flight: showcase → the device's card.
            if from_showcase
                && let (Some(device_id), Some(from)) =
                    (device_id, self.hero_probe.get(SHOWCASE_HERO_KEY))
            {
                self.hero = Some(PendingHero {
                    flight: HeroFlight {
                        from,
                        epoch: self.nav_epoch,
                    },
                    device_id,
                });
            }
            cx.notify();
        }
    }

    fn set_studio_tab(&mut self, tab: StudioTab, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        if self.studio_tab != tab {
            let dir = if (tab as usize) > (self.studio_tab as usize) {
                NavDir::Forward
            } else {
                NavDir::Back
            };
            self.studio_tab = tab;
            self.begin_nav(dir, false);
            cx.notify();
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        if self.screen != Screen::Settings {
            self.settings_return = self.screen;
            self.screen = Screen::Settings;
            self.begin_nav(NavDir::Forward, true);
            cx.notify();
        }
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        let mut target = self.settings_return;
        if target == Screen::Studio {
            let core = self.core.read(cx);
            let still_present = match &self.active_studio_device_id {
                Some(id) => core.active_devices().iter().any(|d| &d.id == id),
                None => core.selected_device().is_some(),
            };
            if !still_present {
                target = Screen::Devices;
                self.active_studio_device_id = None;
            }
        }
        self.screen = target;
        self.begin_nav(NavDir::Back, true);
        cx.notify();
    }

    fn send(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| core.dispatch_command(cmd, cx));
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
        self.screen = Screen::Devices;
        self.active_studio_device_id = None;
        cx.notify();
    }

    fn adjust_dpi(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        let Some(dev) = self.core.read(cx).selected_device().cloned() else {
            return;
        };
        let stage = dev.settings.active_dpi_index;
        let next = (dev.settings.active_dpi() as i32 + delta)
            .clamp(dev.sensor.min_dpi() as i32, dev.sensor.max_dpi() as i32) as u32;
        self.send(
            DeviceCommand::SetStageDpi {
                device_id: dev.id,
                stage_index: stage,
                dpi: next,
            },
            cx,
        );
    }

    fn set_dpi_from_bar_x(
        &mut self,
        x: Pixels,
        min_dpi: u32,
        max_dpi: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = *self.dpi_bar_bounds.borrow() else {
            return;
        };
        let w = f32::from(bounds.size.width).max(1.0);
        let ratio = (f32::from(x - bounds.origin.x) / w).clamp(0.0, 1.0);
        let next = dpi_ratio_to_value(ratio, min_dpi, max_dpi, 50);
        let Some(dev) = self.core.read(cx).selected_device().cloned() else {
            return;
        };
        if next == dev.settings.active_dpi() {
            return;
        }
        let stage = dev.settings.active_dpi_index;
        self.send(
            DeviceCommand::SetStageDpi {
                device_id: dev.id,
                stage_index: stage,
                dpi: next,
            },
            cx,
        );
    }

    fn start_dpi_edit(&mut self, active_dpi: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.dpi_edit_text = Some(active_dpi.to_string());
        self.dpi_edit_fresh = true;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn commit_dpi_edit(&mut self, cx: &mut Context<Self>) {
        let Some(raw) = self.dpi_edit_text.take() else {
            return;
        };
        self.dpi_edit_fresh = false;
        let trimmed = raw.trim();
        if let Ok(parsed) = trimmed.parse::<u32>() {
            if let Some(dev) = self.core.read(cx).selected_device().cloned() {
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
        }
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if (self.pending_left_click_warn.is_some()
            || self.pending_reset_buttons_confirm.is_some()
            || self.kb_reset_confirm.is_some())
            && ev.keystroke.key.as_str() == "escape"
        {
            self.pending_left_click_warn = None;
            self.pending_reset_buttons_confirm = None;
            self.kb_reset_confirm = None;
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
                let step = if ev.keystroke.modifiers.shift { 200 } else { 50 };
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
        {
            if ch.is_ascii_digit() {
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
            self.last_titlebar_click = if moved { None } else { Some((now, ev.position)) };
        }
    }

    fn unified_bar(
        &self,
        window: &Window,
        snap: &Snapshot,
        left: AnyElement,
        center: Option<(AnyElement, f32)>,
        right: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let run_in_bg = snap.settings.run_in_background;
        let is_fullscreen = window.is_fullscreen();
        let mac_left_pad = if cfg!(target_os = "macos") && !is_fullscreen {
            px(86.0)
        } else {
            px(20.0)
        };
        // Toolbar contents cross-fade cleanly on screen changes (instant on initial launch).
        let epoch = self.screen_epoch;
        let instant_bar = epoch == 0 || motion_disabled();
        let bar_fade = move |name: &'static str, delay_ms: u64, el: Div| -> AnyElement {
            if instant_bar {
                el.into_any_element()
            } else {
                el.with_animation((name, epoch), motion(delay_ms, 160), |d, t| d.opacity(t))
                    .into_any_element()
            }
        };
        let bar = div()
            .id("unified-titlebar")
            .w_full()
            .h(px(52.0))
            .flex_none()
            .bg(CHROME)
            .border_b_1()
            .border_color(HAIRLINE);
        #[cfg(target_os = "macos")]
        let bar = bar.on_mouse_down(
            MouseButton::Left,
            cx.listener(Self::handle_titlebar_mouse_down),
        );
        let has_center = center.is_some();
        let center_w = center.as_ref().map(|c| c.1).unwrap_or(312.0);
        let center_extra = (center_w - 312.0) * 0.5;
        bar
            .relative()
            .flex()
            .items_center()
            .pl(mac_left_pad)
            .pr(if cfg!(target_os = "macos") {
                px(20.0)
            } else {
                px(0.0)
            })
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .when(has_center, |d| {
                        // Compensate for macOS traffic lights shifting the flex midpoint rightward
                        // so long device names (e.g. "MonsGeek FUN60 PRO") truncate cleanly before
                        // the centered 312px Studio tab pill.
                        let pad_r = if cfg!(target_os = "macos") && !is_fullscreen {
                            198.0
                        } else {
                            168.0
                        } + center_extra;
                        d.pr(px(pad_r))
                    })
                    .child(bar_fade(
                        "bar-left",
                        0,
                        div()
                            .flex_initial()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .child(left),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(8.0))
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .when(has_center, |d| d.pl(px(164.0 + center_extra)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(8.0))
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .when(is_fullscreen, |d| {
                        d.child(
                            button(
                                "exit-fullscreen",
                                i18n::tr(&snap.settings.language, "nav.exit_fullscreen"),
                                ButtonKind::Ghost,
                            )
                                .h(px(28.0))
                                .px(px(10.0))
                                .mr(px(8.0))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(|_, window, _| window.toggle_fullscreen()),
                        )
                    })
                    .child(bar_fade(
                        "bar-right",
                        0,
                        div().flex_none().flex().items_center().child(right),
                    ))
                    .when(!cfg!(target_os = "macos"), |d| {
                        d.child(self.window_controls(window, run_in_bg))
                    }),
            )
            .when_some(center, |bar, (c, cw)| {
                // True mathematical window-center positioning (fixes macOS +33px traffic-light offset).
                bar.child(
                    div()
                        .absolute()
                        .left(gpui::relative(0.5))
                        .ml(px(-cw * 0.5))
                        .top(px(8.0))
                        .w(px(cw))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(bar_fade("bar-center", 0, div().w_full().child(c))),
                )
            })
            .into_any_element()
    }

    fn window_controls(&self, window: &Window, run_in_bg: bool) -> impl IntoElement {
        let maximized = window.is_maximized();
        let _ = run_in_bg;
        // On Windows, `WindowControlArea::{Min, Max, Close}` is handled natively by
        // `gpui_platform_windows` (`WM_NCHITTEST` + `WM_NCLBUTTONUP`), which properly
        // toggles `SW_MAXIMIZE` <-> `SW_NORMAL` (whereas `window.zoom_window()` only
        // calls `SW_MAXIMIZE`), enables Windows 11 Snap Layouts on hover, and posts
        // `WM_CLOSE` through `on_window_closed`. Do NOT intercept with `stop_propagation`
        // or `on_click` on Windows.
        let min_btn = div()
            .id("win-btn-min")
            .w(px(46.0))
            .h_full()
            .window_control_area(WindowControlArea::Min)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(TEXT_2)
            .hover(|s| s.bg(HOVER).text_color(TEXT))
            .child("—");
        let max_btn = div()
            .id("win-btn-max")
            .w(px(46.0))
            .h_full()
            .window_control_area(WindowControlArea::Max)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(TEXT_2)
            .hover(|s| s.bg(HOVER).text_color(TEXT))
            .child(if maximized { "❐" } else { "□" });
        let close_btn = div()
            .id("win-btn-close")
            .w(px(46.0))
            .h_full()
            .window_control_area(WindowControlArea::Close)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(TEXT_2)
            .hover(|s| s.bg(rgb(0xe81123)).text_color(ON_ACCENT))
            .child("✕");

        #[cfg(not(any(target_os = "macos", windows)))]
        let (min_btn, max_btn, close_btn) = (
            min_btn.on_click(|_, window, _| window.minimize_window()),
            max_btn.on_click(|_, window, _| window.zoom_window()),
            close_btn.on_click(move |_, window, cx| {
                window.remove_window();
                if !run_in_bg {
                    cx.quit();
                }
            }),
        );

        div()
            .h(px(52.0))
            .ml(px(8.0))
            .flex()
            .flex_none()
            .items_center()
            .child(min_btn)
            .child(max_btn)
            .child(close_btn)
    }

    fn update_banner(&self, snap: &Snapshot, cx: &mut Context<Self>) -> Option<AnyElement> {
        let UpdateStatus::Available(release) = &snap.update_status else {
            return None;
        };
        let lang = &snap.settings.language;
        let rel_install = release.clone();
        let rel_url = release.html_url.clone();

        Some(
            panel()
                .px(px(14.0))
                .py(px(10.0))
                .border_color(ACCENT.alpha(0.45))
                .bg(SURFACE)
                .shadow(elevation())
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().size(px(7.0)).rounded_full().bg(ACCENT))
                        .child(
                            label(
                                i18n::tr_fmt(
                                    lang,
                                    "settings.update_banner_available",
                                    &[("version", &release.version)],
                                ),
                                12.5,
                                TEXT,
                            )
                            .font_weight(FontWeight::MEDIUM),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            button(
                                "banner-install-update",
                                i18n::tr(lang, "settings.update_and_restart"),
                                ButtonKind::Primary,
                            )
                            .h(px(28.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let r = rel_install.clone();
                                this.core.update(cx, |core, cx| {
                                    core.trigger_update_install(r, false, cx);
                                });
                            })),
                        )
                        .child(
                            button(
                                "banner-release-notes",
                                i18n::tr(lang, "settings.update_notes"),
                                ButtonKind::Ghost,
                            )
                                .h(px(28.0))
                                .on_click(move |_, _, _| {
                                    updater::open_url_in_browser(&rel_url)
                                }),
                        ),
                )
                .into_any_element(),
        )
    }

    fn error_banner(&self, snap: &Snapshot, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (msg, is_err) = snap.status_banner.as_ref()?;
        if !*is_err {
            return None;
        }
        Some(
            panel()
                .pl(px(14.0))
                .pr(px(10.0))
                .py(px(9.0))
                .bg(SURFACE)
                .border_color(CRITICAL.alpha(0.48))
                .shadow(elevation())
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon("icons/alert.svg", 14.0, CRITICAL))
                .child(label(msg.clone(), 12.5, CRITICAL).font_weight(FontWeight::MEDIUM))
                .child(
                    div()
                        .id("error-banner-dismiss")
                        .size(px(22.0))
                        .flex_none()
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(CRITICAL.alpha(0.16)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| core.dismiss_status_banner(cx));
                        }))
                        .child(label("×", 15.0, CRITICAL).font_weight(FontWeight::SEMIBOLD)),
                )
                .into_any_element(),
        )
    }

    fn hotplug_toast(&self, snap: &Snapshot) -> Option<AnyElement> {
        let (msg, connected) = snap.hotplug_toast.as_ref()?;
        let accent = if *connected { POSITIVE } else { WARNING };
        Some(
            panel()
                .px(px(14.0))
                .py(px(9.0))
                .bg(SURFACE)
                .border_color(accent.alpha(0.42))
                .shadow(elevation())
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().size(px(7.0)).rounded_full().bg(accent))
                .child(label(msg.clone(), 12.5, TEXT).font_weight(FontWeight::MEDIUM))
                .into_any_element(),
        )
    }

    // ── Screen 1: Devices (Dedicated Square-Card Gallery) ───────────────────

    fn devices_screen(
        &self,
        window: &Window,
        snap: &Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = &snap.settings.language;
        let left = div()
            .min_w(px(0.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(label("GearApp", 15.0, TEXT).font_weight(FontWeight::SEMIBOLD))
            .when(snap.in_demo(), |d| {
                d.child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded_full()
                        .bg(WARNING.alpha(0.14))
                        .border_1()
                        .border_color(WARNING.alpha(0.35))
                        .child(
                            label(i18n::tr(lang, "common.demo"), 11.0, WARNING)
                                .font_weight(FontWeight::MEDIUM),
                        ),
                )
            })
            .into_any_element();

        let right = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .when(snap.in_demo(), |d| {
                d.child(
                    button("exit-demo", i18n::tr(lang, "common.exit_demo"), ButtonKind::Ghost)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| this.exit_demo(cx))),
                )
            })
            .child(
                svg_icon_button("devices-settings", "icons/gear.svg", snap.has_update())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
            )
            .into_any_element();

        let bar = self.unified_bar(window, snap, left, None, right, cx);

        let viewport = window.viewport_size();
        let tier = LayoutTier::from_viewport(viewport);

        let body: AnyElement = if !snap.devices.is_empty() {
            let single = snap.devices.len() == 1;
            let (base_w, base_h, base_art) = match (single, tier) {
                (true, LayoutTier::Stage) => (520.0, 480.0, 1.04),
                (true, LayoutTier::Wide) => (448.0, 424.0, 0.94),
                (true, LayoutTier::Compact) => (404.0, 388.0, 0.88),
                (false, LayoutTier::Stage) => (468.0, 456.0, 0.96),
                (false, LayoutTier::Wide) => (384.0, 384.0, 0.82),
                (false, LayoutTier::Compact) => (336.0, 342.0, 0.72),
            };
            // Balanced grid: choose a column count that divides the device
            // count evenly (4 → 4 columns, else 2×2) so no card is orphaned,
            // shrinking cards by at most 15% to make the row fit.
            let card_gap = if tier == LayoutTier::Stage { 28.0 } else { 22.0 };
            let n_dev = snap.devices.len();
            let avail_w = (f32::from(viewport.width) - 56.0).max(240.0);
            let candidates: Vec<usize> = match n_dev {
                1 => vec![1],
                2 => vec![2, 1],
                3 => vec![3, 1],
                4 => vec![4, 2, 1],
                n => (1..=n.min(5)).rev().collect(),
            };
            let (grid_cols, card_w) = candidates
                .iter()
                .find_map(|&c| {
                    let w = ((avail_w - card_gap * (c as f32 - 1.0)) / c as f32).min(base_w);
                    (w >= base_w * 0.85).then_some((c, w))
                })
                .unwrap_or((1, base_w.min(avail_w)));
            let card_k = card_w / base_w;
            let card_h = base_h * card_k;
            let art_scale = base_art * card_k;
            let show_stage_meta = true;
            let cards: Vec<AnyElement> = snap
                .devices
                .iter()
                .enumerate()
                .map(|(i, dev)| {
                    self.device_square_card(
                        dev,
                        snap.mouse_images.get(&dev.id).cloned(),
                        i,
                        card_w,
                        card_h,
                        art_scale,
                        show_stage_meta,
                        viewport,
                        lang,
                        cx,
                    )
                })
                .collect();

            let is_scanning = snap.scanning && !snap.in_demo();
            let scan_btn = div()
                .id("devices-rescan")
                .h(px(30.0))
                .min_w(px(136.0))
                .px(px(12.0))
                .rounded(px(7.5))
                .bg(RAISED)
                .border_1()
                .border_color(HAIRLINE_STRONG)
                .cursor_pointer()
                .hover(|s| s.bg(HOVER))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .on_click(cx.listener(|this, _, _, cx| this.rescan(cx)))
                .child(icon("icons/refresh.svg", 13.0, TEXT_2))
                .child(
                    label(
                        if is_scanning {
                            i18n::tr(lang, "devices.scanning")
                        } else {
                            i18n::tr(lang, "devices.scan")
                        },
                        12.5,
                        TEXT,
                    )
                    .font_weight(FontWeight::MEDIUM),
                );
            let header_w = card_w * grid_cols as f32 + card_gap * (grid_cols as f32 - 1.0);

            div()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("devices-scroll")
                        .track_scroll(&self.devices_scroll)
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w_full()
                                .my_auto()
                                .py(px(24.0))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(18.0))
                                .child(
                                    div()
                                        .w(px(header_w))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            label(
                                                i18n::tr_fmt(
                                                    lang,
                                                    "devices.connected_count",
                                                    &[("count", &snap.devices.len().to_string())],
                                                ),
                                                if tier == LayoutTier::Stage { 15.0 } else { 14.0 },
                                                TEXT,
                                            )
                                            .font_weight(FontWeight::SEMIBOLD),
                                        )
                                        .child(scan_btn),
                                )
                                .child(
                                    div()
                                        .w(px(header_w + 1.0))
                                        .flex()
                                        .flex_wrap()
                                        .justify_center()
                                        .gap(px(card_gap))
                                        .children(cards),
                                ),
                        ),
                )
                .child(vertical_scrollbar(self.devices_scroll.clone()))
                .into_any_element()
        } else if let Some(blocked) = snap.blocked.first() {
            self.blocked_state(blocked, lang, cx)
        } else {
            self.empty_state(snap.scanning && !snap.in_demo(), lang, cx)
        };

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(body)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn device_square_card(
        &self,
        dev: &DeviceState,
        image: Option<Arc<gpui::RenderImage>>,
        index: usize,
        card_w: f32,
        card_h: f32,
        art_scale: f32,
        show_stage_meta: bool,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dev_id = dev.id.clone();
        let led = stage_led(dev);
        let led_lit = dev.online && dev.has_dpi_led && dev.settings.dpi_led_enabled;
        let led_breathing = dev.settings.dpi_led_mode == 2;
        let bat_col = battery_color(dev.battery, dev.charging, dev.online);
        let epoch = self.nav_epoch;
        let anim_ix = epoch.wrapping_mul(64).wrapping_add(index);
        let hero = self
            .hero
            .as_ref()
            .filter(|h| h.device_id == dev.id)
            .map(|h| h.flight);
        let returning = self.hero.is_some();

        // The surface lives on its own absolute layer (hover via group) so it
        // can settle in independently while the hero illustration stays opaque.
        let group: SharedString = format!("device-card-{index}").into();
        let surface = div()
            .rounded(px(16.0))
            .bg(SURFACE)
            .border_1()
            .border_color(HAIRLINE)
            .shadow(elevation())
            .group_hover(group.clone(), |s| s.bg(RAISED).border_color(HAIRLINE_STRONG));

        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon(
                        link_icon_path(dev),
                        15.0,
                        if dev.online { TEXT_2 } else { TEXT_DISABLED },
                    ))
                    .child(
                        label(
                            link_label(dev, lang),
                            12.5,
                            if dev.online { TEXT_2 } else { TEXT_3 },
                        )
                            .font_weight(FontWeight::MEDIUM),
                    ),
            )
            .when(dev.online && (!dev.is_keyboard() || dev.battery.is_some()), |d| {
                let card_rem = (!dev.connection.is_wired() && !dev.charging)
                    .then(|| dev.remaining_battery_estimate())
                    .flatten()
                    .map(|rem| format!("· ~{}", format_duration_compact(rem.mid_hours(), lang)));
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .when(dev.charging, |d| d.child(icon("icons/bolt.svg", 12.0, POSITIVE)))
                        .child(
                            label(battery_text(dev), 13.0, bat_col).font_weight(FontWeight::SEMIBOLD),
                        )
                        .when_some(card_rem, |d, txt| d.child(label(txt, 11.5, TEXT_3))),
                )
            });

        let metrics_text = if let Some(kb) = &dev.keyboard {
            if kb.has_hall_effect {
                let ap = keyboard_ui::format_mm(kb.primary_key().actuation_um10);
                let hz = fmt_num(kb.polling_rate_hz);
                if kb.rapid_trigger_key_count() > 0 {
                    i18n::tr_fmt(lang, "kb.card_metrics_rt", &[("ap", &ap), ("hz", &hz)])
                } else {
                    i18n::tr_fmt(lang, "kb.card_metrics", &[("ap", &ap), ("hz", &hz)])
                }
            } else if kb.rgb.mode == 0 || kb.rgb.brightness == 0 {
                let keys = keyboard_ui::layout_slots(kb).len().to_string();
                i18n::tr_fmt(lang, "kb.card_metrics_mech_off", &[("keys", &keys)])
            } else {
                let mode = i18n::tr(lang, keyboard_ui::rgb_mode_i18n_key_for(kb, kb.rgb.mode));
                let pct = ((kb.rgb.brightness.min(kb.max_brightness) as u32 * 100)
                    / kb.max_brightness.max(1) as u32)
                    .to_string();
                i18n::tr_fmt(lang, "kb.card_metrics_mech", &[("mode", &mode), ("bright", &pct)])
            }
        } else {
            i18n::tr_fmt(
                lang,
                "devices.card_metrics",
                &[
                    ("dpi", &fmt_num(dev.settings.active_dpi())),
                    ("hz", &fmt_num(dev.settings.polling_rate_hz)),
                ],
            )
        };
        let subtitle_meta = if let Some(kb) = &dev.keyboard {
            format!("{} · {}", kb.layout.short_label(), kb.proto.label())
        } else {
            dev.sensor.label().to_string()
        };

        let footer = div()
            .w_full()
            .pt(px(6.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        label(display_name(dev), if show_stage_meta { 18.0 } else { 16.5 }, TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(label(metrics_text, 12.5, TEXT_2))
                    .when(show_stage_meta, |d| {
                        d.child(label(subtitle_meta, 11.5, TEXT_3))
                    }),
            )
            .child(
                div()
                    .id(("device-open", index))
                    .h(px(32.0))
                    .px(px(14.0))
                    .rounded(px(7.5))
                    .bg(RAISED)
                    .border_1()
                    .border_color(HAIRLINE_STRONG)
                    .hover(|s| s.bg(HOVER))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        label(i18n::tr(lang, "common.open"), 12.5, TEXT)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(icon("icons/chevron-right.svg", 13.5, TEXT_2)),
            );

        // Keep the mouse visual comfortably nested inside the MagSafe battery arc
        // (height = 240 * art_scale <= ring_d * 0.85) so it never clips the ring.
        let ring_d = (240.0 * art_scale / 0.78).clamp(206.0, 296.0);
        let art = if let Some(kb) = &dev.keyboard {
            // Fit the 2.5D chassis to the card's inner width (23px padding each side).
            let body_u = if matches!(
                kb.layout,
                device::KeyboardLayoutKind::Layout75 | device::KeyboardLayoutKind::Layout75Compact84
            ) {
                216.0
            } else {
                196.0
            };
            let kb_scale = ((card_w - 46.0 - 18.0) / body_u).clamp(0.9, 1.9);
            let (glow_tint, glow_i) = keyboard_ui::rgb_ambient_for(kb)
                .unwrap_or((Rgba { r: 0.55, g: 0.62, b: 0.75, a: 1.0 }, 0.35));
            div()
                .relative()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .pt(px(card_w * 0.18))
                        .child(keyboard_ui::floor_glow(
                            card_w * 0.62,
                            card_w * 0.07,
                            glow_tint,
                            0.10 + 0.16 * glow_i,
                        )),
                )
                .child(keyboard_ui::keyboard_chassis_preview(kb, kb_scale))
        } else {
            div()
                .relative()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mouse_stage_spotlight(ring_d * 0.90)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(magsafe_battery_ring(
                            ring_d,
                            5.5,
                            dev.battery,
                            dev.charging,
                            dev.online,
                        )),
                )
                .child(hero_mouse(
                    &self.hero_probe,
                    card_hero_key(&dev.id),
                    art_scale,
                    MouseLook {
                        led,
                        lit: led_lit,
                        breathing: led_breathing,
                        image,
                    },
                    hero,
                    viewport,
                ))
        };

        // Border width is folded into the padding (22 + 1) so the absolute
        // surface layer covers the exact original card footprint.
        let card = div()
            .id(("device-card", index))
            .group(group)
            .relative()
            .w(px(card_w))
            .h(px(card_h))
            .flex_none()
            .p(px(23.0))
            .cursor_pointer()
            .flex()
            .flex_col()
            .justify_between()
            .on_click(cx.listener(move |this, _, _, cx| this.open_device(dev_id.clone(), cx)));

        if hero.is_some() {
            // Reverse hero destination: the card stays put (so the flight lands
            // exactly), its surface settles in around the arriving mouse, and
            // the header/footer copy floats in just behind it.
            card.child(settle_surface(("card-surface", anim_ix), 0, 460, 10.0, surface))
                .child(reveal(
                    ("card-header-in", anim_ix),
                    Reveal::new(140, 380).offset(0.0, 6.0),
                    header,
                ))
                .child(art)
                .child(reveal(
                    ("card-footer-in", anim_ix),
                    Reveal::new(190, 380).offset(0.0, 6.0),
                    footer,
                ))
                .into_any_element()
        } else {
            let animate = self.should_animate_nav();
            let entrance = if !animate || (epoch == 0 && !returning) {
                Reveal::instant()
            } else if returning {
                Reveal::new(100 + 30 * index as u64, 240).offset(0.0, 8.0)
            } else {
                Reveal::nav(self.nav_dir, 25 * index as u64)
            };
            reveal(
                ("device-card-in", anim_ix),
                entrance,
                card.child(surface.absolute().inset_0())
                    .child(header)
                    .child(art)
                    .child(footer),
            )
        }
    }

    fn blocked_state(
        &self,
        blocked: &BlockedDevice,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(
                panel()
                    .w(px(480.0))
                    .p(px(28.0))
                    .shadow(elevation())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .size(px(46.0))
                            .rounded_full()
                            .bg(WARNING.alpha(0.14))
                            .border_1()
                            .border_color(WARNING.alpha(0.4))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(label("!", 19.0, WARNING).font_weight(FontWeight::BOLD)),
                    )
                    .child(
                        label(
                            i18n::tr_fmt(
                                lang,
                                "devices.permission_title",
                                &[("device", &blocked.product_name)],
                            ),
                            16.0,
                            TEXT,
                        )
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_center(),
                    )
                    .child(
                        label(
                            if blocked.is_permission_error {
                                i18n::tr(lang, "devices.permission_macos_hint")
                            } else {
                                i18n::tr(lang, "devices.permission_hid_blocked")
                            },
                            13.0,
                            TEXT_2,
                        )
                        .text_center(),
                    )
                    .child(
                        div()
                            .mt(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                button(
                                    "grant-input-monitoring",
                                    i18n::tr(lang, "devices.grant_input_monitoring"),
                                    ButtonKind::Primary,
                                )
                                .on_click(cx.listener(|_, _, _, _| {
                                    request_hid_permission_macos();
                                })),
                            )
                            .child(
                                button(
                                    "blocked-rescan",
                                    i18n::tr(lang, "devices.rescan"),
                                    ButtonKind::Secondary,
                                )
                                    .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                            )
                            .child(
                                button(
                                    "blocked-demo",
                                    i18n::tr(lang, "common.preview_demo"),
                                    ButtonKind::Ghost,
                                )
                                    .on_click(cx.listener(|this, _, _, cx| this.enter_demo(cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn empty_state(&self, scanning: bool, lang: &str, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(
                panel()
                    .w(px(440.0))
                    .p(px(30.0))
                    .shadow(elevation())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(mouse_art(0.55, TEXT_DISABLED, false, false))
                    .child(
                        label(
                            if scanning {
                                i18n::tr(lang, "devices.empty_scanning")
                            } else {
                                i18n::tr(lang, "devices.empty_title")
                            },
                            16.5,
                            TEXT,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        label(i18n::tr(lang, "devices.empty_hint"), 13.0, TEXT_2).text_center(),
                    )
                    .child(
                        div()
                            .mt(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                button(
                                    "empty-rescan",
                                    i18n::tr(lang, "devices.rescan"),
                                    ButtonKind::Primary,
                                )
                                    .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                            )
                            .child(
                                button(
                                    "empty-demo",
                                    i18n::tr(lang, "common.preview_demo"),
                                    ButtonKind::Secondary,
                                )
                                    .on_click(cx.listener(|this, _, _, cx| this.enter_demo(cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    // ── Screen 2: Device Studio (Overview | Performance) ────────────────────

    fn studio_screen(
        &self,
        window: &Window,
        snap: &Snapshot,
        dev: &DeviceState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = &snap.settings.language;
        let bat_col = battery_color(dev.battery, dev.charging, dev.online);

        let left = div()
            .min_w(px(0.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .id("back-devices")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.0))
                    .hover(|s| s.bg(HOVER))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.show_devices(cx)))
                    .child(icon("icons/chevron-left.svg", 15.0, TEXT_2))
                    .when(!(dev.is_keyboard() && f32::from(window.viewport_size().width) < 1200.0), |d| {
                        d.child(
                            label(i18n::tr(lang, "nav.devices"), 13.0, TEXT_2)
                                .font_weight(FontWeight::MEDIUM),
                        )
                    }),
            )
            .child(vdivider(16.0))
            .child(
                label(display_name(dev), 14.5, TEXT)
                    .min_w(px(0.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            )
            .into_any_element();

        let is_kb = dev.is_keyboard();
        let (studio_tabs, center_w): (&[StudioTab], f32) = if let Some(kb) = &dev.keyboard {
            if kb.has_hall_effect {
                (&StudioTab::KEYBOARD, 388.0)
            } else if kb.supports_keymap {
                (&StudioTab::KEYBOARD_MECH_RGB, 312.0)
            } else {
                (&StudioTab::KEYBOARD_MECH_SINGLE, 228.0)
            }
        } else {
            (&StudioTab::ALL, 312.0)
        };
        let kb_single_led = dev
            .keyboard
            .as_ref()
            .is_some_and(|kb| !kb.supports_rgb_color);
        let tab_items: Vec<AnyElement> = studio_tabs
            .iter()
            .copied()
            .map(|tab| {
                let active = self.studio_tab == tab;
                let tab_lbl = if is_kb {
                    match tab {
                        StudioTab::Overview => i18n::tr(lang, "nav.overview"),
                        StudioTab::Performance => i18n::tr(lang, "kb.tab_hall_effect"),
                        StudioTab::Buttons => i18n::tr(lang, "kb.tab_keymap"),
                        StudioTab::Lighting => i18n::tr(
                            lang,
                            if kb_single_led {
                                "kb.tab_backlight"
                            } else {
                                "kb.tab_lighting"
                            },
                        ),
                    }
                } else {
                    tab.label(lang)
                };
                segment(("studio-tab", tab as usize), tab_lbl, active, true)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_studio_tab(tab, cx)))
                    .into_any_element()
            })
            .collect();

        let active_ix = studio_tabs.iter().position(|t| *t == self.studio_tab);
        let center = Some((
            segmented_spring("spring-studio-tabs", active_ix, studio_tabs.len(), tab_items)
                .w(px(center_w))
                .into_any_element(),
            center_w,
        ));

        let right = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(icon(
                        link_icon_path(dev),
                        14.0,
                        if dev.online { TEXT_2 } else { TEXT_DISABLED },
                    ))
                    .child(label(link_label(dev, lang), 12.5, TEXT_2)),
            )
            .when(dev.online && (!is_kb || dev.battery.is_some()), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .when(dev.charging, |d| d.child(icon("icons/bolt.svg", 11.5, POSITIVE)))
                        .child(
                            label(battery_text(dev), 12.5, bat_col).font_weight(FontWeight::SEMIBOLD),
                        ),
                )
            })
            .child(vdivider(16.0))
            .child(
                svg_icon_button("studio-settings", "icons/gear.svg", snap.has_update())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
            )
            .into_any_element();

        let bar = self.unified_bar(window, snap, left, center, right, cx);

        let viewport = window.viewport_size();
        let tier = LayoutTier::from_viewport(viewport);
        let body = if let Some(kb) = &dev.keyboard {
            match self.studio_tab {
                StudioTab::Overview => self.keyboard_overview_tab(dev, kb, viewport, lang, cx),
                StudioTab::Performance if kb.has_hall_effect => {
                    self.keyboard_hall_effect_tab(dev, kb, viewport, lang, cx)
                }
                StudioTab::Buttons if kb.supports_keymap => {
                    self.keyboard_keymap_tab(dev, kb, viewport, lang, cx)
                }
                StudioTab::Lighting => self.keyboard_lighting_tab(dev, kb, viewport, lang, cx),
                _ => self.keyboard_overview_tab(dev, kb, viewport, lang, cx),
            }
        } else {
            match self.studio_tab {
                StudioTab::Overview | StudioTab::Lighting => self.overview_tab(
                    dev,
                    snap.mouse_images.get(&dev.id).cloned(),
                    snap.mouse_models.get(&dev.id).cloned(),
                    snap.settings.mouse_colors.get(&dev.id).map(String::as_str),
                    viewport,
                    lang,
                    cx,
                ),
                StudioTab::Performance => self.performance_tab(dev, viewport, lang, cx),
                StudioTab::Buttons => self.buttons_tab(
                    dev,
                    snap.mouse_images.get(&dev.id).cloned(),
                    snap.mouse_models.get(&dev.id).cloned(),
                    snap.settings.mouse_colors.get(&dev.id).map(String::as_str),
                    viewport,
                    lang,
                    cx,
                ),
            }
        };

        // Consistent top alignment across all Studio tabs prevents vertical jumps.
        let top_pad = match tier {
            LayoutTier::Stage => 30.0,
            LayoutTier::Wide => 22.0,
            LayoutTier::Compact => 16.0,
        };
        let bot_pad = if tier == LayoutTier::Compact { 20.0 } else { 32.0 };
        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("studio-scroll")
                            .track_scroll(&self.studio_scroll)
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .overflow_y_scroll()
                            .child(
                                content_wrap_for(viewport)
                                    .pt(px(top_pad))
                                    .pb(px(bot_pad))
                                    .child(body),
                            ),
                    )
                    .child(vertical_scrollbar(self.studio_scroll.clone())),
            )
            .into_any_element()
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
                        this.orbit_yaw = -0.62;
                        this.orbit_pitch = 0.76;
                        this.orbit_dragging = None;
                        this.orbit_drag_moved = false;
                    } else {
                        this.orbit_dragging =
                            Some((ev.position, this.orbit_yaw, this.orbit_pitch));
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
                        this.orbit_pitch = (start_pitch + dy * 0.012).clamp(-1.35, 1.45);
                        cx.notify();
                    }
                } else if enable_button_pick
                    && let Some(b) = *bounds_for_move.borrow()
                {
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

    /// Compact camera preset bar (`Góc 3/4 | Mặt trên | Cạnh hông`) for 3D mouse stages.
    fn camera_presets_bar(&self, id_prefix: &'static str, lang: &str, cx: &mut Context<Self>) -> Div {
        let presets: [(&'static str, f32, f32); 3] = [
            ("buttons.cam_34", -0.62, 0.76),
            ("buttons.cam_top", std::f32::consts::PI, 1.38),
            ("buttons.cam_side", -1.48, 0.14),
        ];
        div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .children(presets.into_iter().enumerate().map(|(ix, (k, yaw, pitch))| {
                let dyaw = ((self.orbit_yaw - yaw + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI)
                    .abs();
                let active = dyaw < 0.22 && (self.orbit_pitch - pitch).abs() < 0.22;
                div()
                    .id((id_prefix, ix))
                    .h(px(24.0))
                    .px(px(9.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(if active { SELECTED_PILL } else { WELL })
                    .border_1()
                    .border_color(if active { ACCENT.alpha(0.55) } else { HAIRLINE })
                    .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.orbit_yaw = yaw;
                        this.orbit_pitch = pitch;
                        this.orbit_dragging = None;
                        cx.notify();
                    }))
                    .child(
                        label(i18n::tr(lang, k), 11.0, if active { TEXT } else { TEXT_2 })
                            .font_weight(FontWeight::MEDIUM),
                    )
            }))
    }

    // ── Overview: Clean Equal-Height Cockpit (Zero Duplication, Real Hardware Info) ──

    #[allow(clippy::too_many_arguments)]
    fn overview_tab(
        &self,
        dev: &DeviceState,
        image: Option<Arc<gpui::RenderImage>>,
        mesh_3d: Option<Arc<MouseMesh3D>>,
        selected_color: Option<&str>,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let led = stage_led(dev);
        let led_lit = dev.online && dev.has_dpi_led && s.dpi_led_enabled;
        let led_breathing = s.dpi_led_mode == 2;
        let stage_count = s.active_stage_count();
        let epoch = self.nav_epoch;
        let dir = self.nav_dir;
        let hero = self
            .hero
            .as_ref()
            .filter(|h| h.device_id == dev.id)
            .map(|h| h.flight);
        let hero_mode = hero.is_some();

        // Showcase: an absolute surface layer + an opaque hero illustration.
        // Border width is folded into the padding (20 + 1) so geometry matches
        // the previous bordered panel exactly.
        let battery_chip = battery_warning(dev, lang).map(|(msg, col)| {
            div()
                .px(px(12.0))
                .py(px(6.0))
                .rounded_full()
                .bg(col.alpha(0.10))
                .child(label(msg, 12.0, col).font_weight(FontWeight::MEDIUM))
        });

        let disp_name = display_name(dev);
        let variants = mouse_images::color_variants(&disp_name);
        let active_color_id = selected_color
            .filter(|cid| variants.iter().any(|v| v.id == *cid))
            .or_else(|| variants.first().map(|v| v.id));
        let tier = LayoutTier::from_viewport(viewport);
        let (showcase_w, stage_box_w, stage_box_h, ring_d, model_3d_sz) = match tier {
            LayoutTier::Stage => (432.0, 384.0, 392.0, 366.0, 340.0),
            LayoutTier::Wide => (336.0, 290.0, 304.0, 278.0, 264.0),
            LayoutTier::Compact => (284.0, 244.0, 256.0, 234.0, 220.0),
        };
        let active_variant = active_color_id
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first());
        let active_color_label = active_variant
            .map(|v| colorway_label(v.id, v.label, lang))
            .unwrap_or_else(|| colorway_label("black", "Black", lang));

        let color_picker = (variants.len() > 1).then(|| {
            let dots: Vec<AnyElement> = variants
                .iter()
                .enumerate()
                .map(|(ix, v)| {
                    let is_active = active_color_id == Some(v.id);
                    let dev_id = dev.id.clone();
                    let model_name = disp_name.clone();
                    let cid = v.id.to_string();
                    div()
                        .id(("mouse-color", ix))
                        .size(px(26.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .border_2()
                        .border_color(if is_active { ACCENT } else { Rgba::default() })
                        .when(is_active, |d| d.bg(ACCENT.alpha(0.14)))
                        .hover(|s| {
                            s.border_color(if is_active { ACCENT } else { HAIRLINE_STRONG })
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.set_mouse_color(
                                    dev_id.clone(),
                                    model_name.clone(),
                                    cid.clone(),
                                    cx,
                                );
                            });
                        }))
                        .child(
                            div()
                                .size(px(15.0))
                                .rounded_full()
                                .bg(rgb(v.swatch))
                                .border_1()
                                .border_color(if v.id == "black" {
                                    HAIRLINE_STRONG
                                } else {
                                    rgb(0xffffff).alpha(0.22)
                                }),
                        )
                        .into_any_element()
                })
                .collect();

            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(5.0))
                .child(label(
                    i18n::tr_fmt(
                        lang,
                        "overview.colorway_active",
                        &[("color", &active_color_label)],
                    ),
                    11.5,
                    TEXT_2,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(5.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(WELL)
                        .border_1()
                        .border_color(HAIRLINE)
                        .children(dots),
                )
        });

        let ring_caption = div()
            .mt(px(if tier == LayoutTier::Stage { -28.0 } else { -20.0 }))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.0))
            .child(
                label(
                    disp_name.clone(),
                    if tier == LayoutTier::Stage { 15.5 } else { 13.5 },
                    TEXT,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
            );

        let active_swatch_hex = active_variant
            .map(|v| v.swatch)
            .unwrap_or(mouse_images::x1::BLACK);

        let has_3d = mesh_3d.is_some();
        let showcase_visual: AnyElement = if let Some(ref mesh) = mesh_3d {
            self.mouse_3d_viewport(
                "ov-mouse-3d",
                mesh,
                active_swatch_hex,
                model_3d_sz,
                false,
                None,
                cx,
            )
        } else {
            let scale_2d = match tier {
                LayoutTier::Stage => 1.32,
                LayoutTier::Wide => 1.16,
                LayoutTier::Compact => 1.02,
            };
            hero_mouse(
                &self.hero_probe,
                SHOWCASE_HERO_KEY,
                scale_2d,
                MouseLook {
                    led,
                    lit: led_lit,
                    breathing: led_breathing,
                    image,
                },
                hero,
                viewport,
            )
            .into_any_element()
        };

        let showcase = div()
            .relative()
            .w(px(showcase_w))
            .flex_none()
            .p(px(22.0))
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap(px(12.0))
            .child(if hero_mode {
                settle_surface(("ov-surface", epoch), 30, 320, 10.0, panel())
            } else {
                panel().absolute().inset_0().into_any_element()
            })
            .child(
                div()
                    .relative()
                    .w(px(stage_box_w))
                    .h(px(stage_box_h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(mouse_stage_spotlight(ring_d * 0.94)),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(magsafe_battery_ring(
                                ring_d,
                                6.0,
                                dev.battery,
                                dev.charging,
                                dev.online,
                            )),
                    )
                    .child(showcase_visual),
            )
            .child(if hero_mode {
                reveal(
                    ("ov-name-in", epoch),
                    Reveal::new(140, 220).offset(0.0, 6.0),
                    ring_caption,
                )
            } else {
                ring_caption.into_any_element()
            })
            .when(has_3d, |d| {
                d.child(self.camera_presets_bar("ov-cam", lang, cx))
            })
            .children(color_picker.map(|picker| {
                if hero_mode {
                    reveal(
                        ("ov-color-in", epoch),
                        Reveal::new(165, 220).offset(0.0, 6.0),
                        picker,
                    )
                } else {
                    picker.into_any_element()
                }
            }))
            .when(has_3d, |d| {
                d.child(label(i18n::tr(lang, "overview.drag_3d_hint"), 11.0, TEXT_3))
            })
            .children(battery_chip.map(|chip| {
                if hero_mode {
                    reveal(
                        ("ov-chip-in", epoch),
                        Reveal::new(190, 220).offset(0.0, 6.0),
                        chip,
                    )
                } else {
                    chip.into_any_element()
                }
            }));
        let animate = self.should_animate_nav();
        let showcase = if hero_mode || epoch == 0 || !animate {
            showcase.into_any_element()
        } else {
            reveal(("ov-showcase-in", epoch), Reveal::nav(dir, 0), showcase)
        };

        // Right-hand cards cascade in smoothly on tab navigation (instant on initial open or resize).
        let card_in = |i: u64| {
            if !animate || (epoch == 0 && !hero_mode) {
                Reveal::instant()
            } else if hero_mode {
                Reveal::new(80 + 25 * i, 240).offset(0.0, 8.0)
            } else {
                Reveal::nav(dir, 20 * (i + 1))
            }
        };

        // Onboard profile card.
        let profile_pills: Vec<AnyElement> = (0u8..4)
            .map(|p| {
                let id = dev.id.clone();
                let n_str = (p + 1).to_string();
                segment(
                    ("ov-profile", p as usize),
                    i18n::tr_fmt(lang, "overview.profile_n", &[("n", &n_str)]),
                    s.profile_index == p,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetProfile {
                            device_id: id.clone(),
                            profile: p,
                        },
                        cx,
                    );
                }))
                .into_any_element()
            })
            .collect();

        let card_pad = if tier == LayoutTier::Compact { 14.0 } else { 18.0 };
        let card_gap = if tier == LayoutTier::Compact { 9.0 } else { 12.0 };
        let profile_seg = segmented_spring(
            "spring-ov-profile",
            Some((s.profile_index as usize).min(3)),
            4,
            profile_pills,
        );
        let profile_card = if tier == LayoutTier::Stage {
            panel()
                .px(px(card_pad))
                .py(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(18.0))
                .child(section_heading(i18n::tr(lang, "overview.onboard_profile")))
                .child(profile_seg.w(px(520.0)).flex_none())
        } else {
            panel()
                .p(px(card_pad))
                .flex()
                .flex_col()
                .gap(px(card_gap))
                .child(section_heading(i18n::tr(lang, "overview.onboard_profile")))
                .child(profile_seg.w_full())
        };

        // DPI stages card (smooth per-tile spring fill, border & glow).
        let stage_cards: Vec<AnyElement> = s
            .dpi_stages
            .iter()
            .take(stage_count)
            .enumerate()
            .map(|(i, st)| {
                let id = dev.id.clone();
                let is_active = i == s.active_dpi_index;
                let c = stage_rgb(st.color);
                let tile = div()
                    .id(("ov-stage", i))
                    .flex_1()
                    .min_w(px(0.0))
                    .rounded(px(9.0))
                    .px(px(14.0))
                    .py(px(12.0))
                    .cursor_pointer()
                    .border_1()
                    .when(!is_active, |d| {
                        d.hover(|st| st.bg(RAISED).border_color(HAIRLINE_STRONG))
                    })
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_dpi_edit(cx);
                        this.send(
                            DeviceCommand::SetActiveDpiStage {
                                device_id: id.clone(),
                                stage_index: i,
                            },
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(stage_dot(c, 8.0, is_active))
                            .child(label(
                                i18n::tr_fmt(lang, "overview.stage_n", &[("n", &(i + 1).to_string())]),
                                11.5,
                                TEXT_2,
                            )),
                    )
                    .child(rolling_number(
                        "dpi-roll-ov",
                        i,
                        self.dpi_roll.stage_or(i, st.x),
                        21.0,
                        FontWeight::SEMIBOLD,
                        TEXT,
                    ));
                stage_card_spring(("spring-ov-stage", i), is_active, tile)
            })
            .collect();

        let dpi_card = panel()
            .p(px(card_pad))
            .flex()
            .flex_col()
            .gap(px(card_gap))
            .child(section_heading(i18n::tr(lang, "overview.dpi_stages")))
            .child(div().w_full().flex().gap(px(10.0)).children(stage_cards));

        // Hardware details (clean user-facing specs; no raw USB hex ID or "Unknown").
        let dev_id = dev.id.clone();
        let fw = firmware_label(dev, lang);
        let battery_est_ov = dev.battery_life_estimate().map(|est| {
            if dev.online && !dev.connection.is_wired()
                && let Some(rem) = dev.remaining_battery_estimate()
            {
                let t = format_duration_compact(rem.mid_hours(), lang);
                i18n::tr_fmt(lang, "perf.battery_life_remaining_single", &[("time", &t)])
            } else if dev.connection.is_wired() {
                let (lo, hi) = est.full_charge_hours_for_polling(s.polling_rate_hz);
                let mid = format_hours_number((lo + hi) * 0.5);
                i18n::tr_fmt(lang, "perf.battery_life_full", &[("hours", &mid)])
            } else {
                let min_s = est.headline_min_h.to_string();
                let max_s = est.headline_max_h.to_string();
                i18n::tr_fmt(
                    lang,
                    "perf.battery_life_range",
                    &[("min", &min_s), ("max", &max_s)],
                )
            }
        });
        let spec_cell = |k: String, v: String| {
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(label(k, 12.0, TEXT_2))
                .child(
                    label(v, 13.0, TEXT)
                        .font_weight(FontWeight::MEDIUM)
                        .truncate(),
                )
        };
        let hardware_card = panel()
            .p(px(card_pad))
            .flex()
            .flex_col()
            .gap(px(if tier == LayoutTier::Compact { 10.0 } else { 14.0 }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(i18n::tr(lang, "overview.hardware")))
                    .child(
                        div()
                            .id("ov-refresh-hw")
                            .h(px(26.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .bg(RAISED)
                            .border_1()
                            .border_color(HAIRLINE_STRONG)
                            .cursor_pointer()
                            .hover(|s| s.bg(HOVER))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(5.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::RefreshDevice {
                                        device_id: dev_id.clone(),
                                    },
                                    cx,
                                );
                            }))
                            .child(icon("icons/refresh.svg", 12.0, TEXT_2))
                            .child(
                                label(i18n::tr(lang, "common.refresh"), 12.0, TEXT)
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(16.0))
                    .child(spec_cell(
                        i18n::tr(lang, "overview.sensor"),
                        dev.sensor.label().to_string(),
                    ))
                    .child(spec_cell(i18n::tr(lang, "overview.firmware"), fw)),
            )
            .child(divider())
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(16.0))
                    .child(spec_cell(
                        i18n::tr(lang, "overview.connection"),
                        connection_label(dev.connection, lang),
                    ))
                    .child(spec_cell(
                        if battery_est_ov.is_some() {
                            i18n::tr(lang, "overview.battery_life")
                        } else {
                            i18n::tr(lang, "overview.serial")
                        },
                        battery_est_ov.unwrap_or_else(|| dev.serial.clone()),
                    )),
            );

        // Quick live performance summary KPIs (clicking any tile jumps directly to Performance).
        let lod_str = s
            .lod_tenths_mm(dev.sensor)
            .map(|t| format!("{}.{} mm", t / 10, t % 10))
            .unwrap_or_else(|| "—".into());
        let sampling_str = match s.sensor_mode {
            1 => i18n::tr(lang, "perf.sensor_sampling.competitive"),
            2 => match dev.sensor {
                crate::models::SensorKind::Paw3950
                | crate::models::SensorKind::Paw3950Dm
                | crate::models::SensorKind::Paw3950Ultra
                | crate::models::SensorKind::Paw3955Master => {
                    i18n::tr(lang, "perf.sensor_sampling.max_20k")
                }
                _ => i18n::tr(lang, "perf.sensor_sampling.max_13k"),
            },
            _ => i18n::tr(lang, "perf.sensor_sampling.standard"),
        };
        let kpi_tile = |id_ix: usize, k: String, v: String| {
            div()
                .id(("ov-kpi", id_ix))
                .flex_1()
                .min_w(px(0.0))
                .px(px(12.0))
                .py(px(if tier == LayoutTier::Compact { 8.0 } else { 10.0 }))
                .rounded(px(9.0))
                .bg(WELL)
                .border_1()
                .border_color(HAIRLINE)
                .cursor_pointer()
                .hover(|st| st.bg(RAISED).border_color(HAIRLINE_STRONG))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_studio_tab(StudioTab::Performance, cx);
                }))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .child(label(k, 11.0, TEXT_3).truncate())
                        .child(icon("icons/chevron-right.svg", 11.0, TEXT_DISABLED)),
                )
                .child(
                    label(v, 14.0, TEXT)
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                )
        };
        let quick_config_card = panel()
            .p(px(card_pad))
            .flex()
            .flex_col()
            .gap(px(card_gap))
            .child(section_heading(i18n::tr(lang, "overview.quick_config")))
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(10.0))
                    .child(kpi_tile(
                        0,
                        i18n::tr(lang, "overview.kpi_polling"),
                        format!("{} Hz", fmt_num(s.polling_rate_hz)),
                    ))
                    .child(kpi_tile(
                        1,
                        i18n::tr(lang, "overview.kpi_debounce"),
                        format!("{} ms", s.debounce_ms),
                    ))
                    .child(kpi_tile(2, i18n::tr(lang, "overview.kpi_lod"), lod_str))
                    .child(kpi_tile(
                        3,
                        i18n::tr(lang, "overview.kpi_sampling"),
                        sampling_str,
                    )),
            );

        div()
            .w_full()
            .flex()
            .items_stretch()
            .gap(px(if tier == LayoutTier::Stage { 22.0 } else { 16.0 }))
            .child(showcase)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(px(if tier == LayoutTier::Compact { 10.0 } else { 14.0 }))
                    .child(reveal(("ov-profile-in", epoch), card_in(0), profile_card))
                    .child(reveal(("ov-dpi-in", epoch), card_in(1), dpi_card))
                    .child(reveal(("ov-kpi-in", epoch), card_in(2), quick_config_card))
                    .child(reveal(("ov-hardware-in", epoch), card_in(3), hardware_card)),
            )
            .into_any_element()
    }

    // ── Performance: Balanced Grid, Aligned Log DPI Bar, All Real Controls ──

    fn performance_tab(
        &self,
        dev: &DeviceState,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let epoch = self.nav_epoch;
        let tier = LayoutTier::from_viewport(viewport);
        let active_dpi = s.active_dpi();
        let min_dpi = dev.sensor.min_dpi();
        let max_dpi = dev.sensor.max_dpi();
        let stage_count = s.active_stage_count();
        let stage_markers: Vec<(u32, Rgba)> = s
            .dpi_stages
            .iter()
            .take(stage_count)
            .map(|st| (st.x, stage_rgb(st.color)))
            .collect();

        // 4 DPI Stage tiles with smooth per-tile spring fill, border & glow.
        let stage_cards: Vec<AnyElement> = s
            .dpi_stages
            .iter()
            .take(stage_count)
            .enumerate()
            .map(|(i, st)| {
                let id = dev.id.clone();
                let is_active = i == s.active_dpi_index;
                let c = stage_rgb(st.color);
                let tile = div()
                    .id(("perf-stage", i))
                    .flex_1()
                    .min_w(px(0.0))
                    .rounded(px(9.0))
                    .px(px(14.0))
                    .py(px(10.0))
                    .cursor_pointer()
                    .border_1()
                    .when(!is_active, |d| {
                        d.hover(|st| st.bg(RAISED).border_color(HAIRLINE_STRONG))
                    })
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_dpi_edit(cx);
                        this.send(
                            DeviceCommand::SetActiveDpiStage {
                                device_id: id.clone(),
                                stage_index: i,
                            },
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(stage_dot(c, 8.0, is_active))
                            .child(label(
                                i18n::tr_fmt(lang, "overview.stage_n", &[("n", &(i + 1).to_string())]),
                                11.5,
                                TEXT_2,
                            )),
                    )
                    .child(rolling_number(
                        "dpi-roll-perf",
                        i,
                        self.dpi_roll.stage_or(i, st.x),
                        19.0,
                        FontWeight::SEMIBOLD,
                        TEXT,
                    ));
                stage_card_spring(("spring-perf-stage", i), is_active, tile)
            })
            .collect();

        // Single clean joined stepper: [ − | 800 DPI (click to type) | + ] (±50 click, ±200 Shift+click).
        let is_editing_dpi = self.dpi_edit_text.is_some();
        let edit_display = self.dpi_edit_text.clone().unwrap_or_default();
        let edit_fresh = self.dpi_edit_fresh;

        let dpi_field = div()
            .id("dpi-inline-input")
            .w(px(124.0))
            .flex_none()
            .h_full()
            .px(px(10.0))
            .cursor_text()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .when(is_editing_dpi, |d| d.bg(ACCENT.alpha(0.12)))
            .when(!is_editing_dpi, |d| d.hover(|st| st.bg(RAISED)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.start_dpi_edit(active_dpi, window, cx);
            }))
            .when(!is_editing_dpi, |d| {
                d.child(rolling_number(
                    "dpi-roll-stepper",
                    0,
                    self.dpi_roll.active_or(active_dpi),
                    12.5,
                    FontWeight::SEMIBOLD,
                    TEXT,
                ))
                .child(label("DPI", 11.5, TEXT_3).font_weight(FontWeight::MEDIUM))
            })
            .when(is_editing_dpi, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .px(px(4.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .when(edit_fresh && !edit_display.is_empty(), |s| {
                                    s.bg(ACCENT.alpha(0.32))
                                })
                                .child(
                                    label(
                                        if edit_display.is_empty() {
                                            " ".to_string()
                                        } else {
                                            edit_display.clone()
                                        },
                                        12.5,
                                        TEXT,
                                    )
                                    .font_weight(FontWeight::SEMIBOLD),
                                ),
                        )
                        .child(
                            div()
                                .w(px(1.5))
                                .h(px(14.0))
                                .rounded_full()
                                .bg(ACCENT)
                                .with_animation(
                                    "dpi-caret-blink",
                                    Animation::new(Duration::from_millis(900))
                                        .repeat()
                                        .with_easing(pulsating_between(0.15, 1.0)),
                                    |el, alpha| el.opacity(alpha),
                                ),
                        ),
                )
                .child(label("DPI", 11.5, TEXT_3).font_weight(FontWeight::MEDIUM))
            });

        let can_dec_dpi = active_dpi > min_dpi;
        let can_inc_dpi = active_dpi < max_dpi;

        // Joined stepper: concentric inner radii (7 = 8 − 1px border) on the end
        // caps so hover/press fills hug the rounded track; while typing, an
        // accent focus ring + glow (painted outside the clip mask, never cut).
        let dpi_stepper = div()
            .h(px(30.0))
            .rounded(px(8.0))
            .bg(WELL)
            .border_1()
            .border_color(if is_editing_dpi {
                ACCENT.alpha(0.8)
            } else {
                HAIRLINE_STRONG
            })
            .when(is_editing_dpi, |d| d.shadow(vec![glow(ACCENT, 0.22, 8.0, 0.0)]))
            .overflow_hidden()
            .flex()
            .items_center()
            .child(
                div()
                    .id("dpi-step-dec")
                    .w(px(32.0))
                    .h_full()
                    .rounded_l(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .when(can_dec_dpi, |d| {
                        d.cursor_pointer()
                            .text_color(TEXT_2)
                            .hover(|st| st.bg(HOVER).text_color(TEXT))
                            .active(|st| st.bg(SELECTED_PILL).text_color(TEXT))
                            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                                let step = if ev.modifiers().shift { -200 } else { -50 };
                                this.adjust_dpi(step, cx);
                            }))
                    })
                    .when(!can_dec_dpi, |d| {
                        d.text_color(TEXT_DISABLED).cursor_not_allowed()
                    })
                    .child("−"),
            )
            .child(vdivider(18.0))
            .child(dpi_field)
            .child(vdivider(18.0))
            .child(
                div()
                    .id("dpi-step-inc")
                    .w(px(32.0))
                    .h_full()
                    .rounded_r(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .when(can_inc_dpi, |d| {
                        d.cursor_pointer()
                            .text_color(TEXT_2)
                            .hover(|st| st.bg(HOVER).text_color(TEXT))
                            .active(|st| st.bg(SELECTED_PILL).text_color(TEXT))
                            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                                let step = if ev.modifiers().shift { 200 } else { 50 };
                                this.adjust_dpi(step, cx);
                            }))
                    })
                    .when(!can_inc_dpi, |d| {
                        d.text_color(TEXT_DISABLED).cursor_not_allowed()
                    })
                    .child("+"),
            );

        let (dpi_track_el, dpi_tick_row) = dpi_scale_bar_parts(
            active_dpi,
            min_dpi,
            max_dpi,
            &stage_markers,
            self.dpi_bar_bounds.clone(),
        );
        let dpi_slider = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                dpi_track_el
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            this.commit_dpi_edit(cx);
                            this.dpi_bar_dragging = true;
                            this.set_dpi_from_bar_x(ev.position.x, min_dpi, max_dpi, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                        if this.dpi_bar_dragging {
                            this.set_dpi_from_bar_x(ev.position.x, min_dpi, max_dpi, cx);
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| {
                            this.dpi_bar_dragging = false;
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| {
                            this.dpi_bar_dragging = false;
                        }),
                    ),
            )
            .child(dpi_tick_row);

        let dpi_panel = panel()
            .p(px(15.0))
            .flex()
            .flex_col()
            .gap(px(11.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(10.0))
                            .child(section_heading(i18n::tr(lang, "perf.sensitivity")))
                            .child(label(
                                i18n::tr_fmt(
                                    lang,
                                    "perf.stage_profile_meta",
                                    &[
                                        ("stage", &(s.active_dpi_index + 1).to_string()),
                                        ("profile", &(s.profile_index + 1).to_string()),
                                    ],
                                ),
                                12.0,
                                TEXT_3,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(label(i18n::tr(lang, "perf.dpi_edit_hint"), 11.0, TEXT_3))
                            .child(dpi_stepper),
                    ),
            )
            .child(div().w_full().flex().gap(px(10.0)).children(stage_cards))
            .child(dpi_slider);

        // Left column: Polling rate (Hz) + Click debounce (ms) + Lift-off distance (mm).
        // Units consistently placed in section headings across all three controls.
        let supported = dev.supported_polling_rates();
        let rates: [u32; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
        let rate_active = rates.iter().position(|&hz| hz == s.polling_rate_hz);
        let rate_pills: Vec<AnyElement> = rates
            .into_iter()
            .map(|hz| {
                let id = dev.id.clone();
                let ok = supported.contains(&hz);
                let rate_lbl = if hz >= 1000 && hz % 1000 == 0 {
                    format!("{}K", hz / 1000)
                } else {
                    hz.to_string()
                };
                segment(
                    ("perf-rate", hz as usize),
                    rate_lbl,
                    s.polling_rate_hz == hz,
                    ok,
                )
                .when(ok, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetPollingRate {
                                device_id: id.clone(),
                                hz,
                            },
                            cx,
                        );
                    }))
                })
                .into_any_element()
            })
            .collect();

        let polling_panel = panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(i18n::tr(lang, "perf.polling_rate")))
                    .when(s.polling_rate_hz >= 4000, |d| {
                        d.child(label(i18n::tr(lang, "perf.higher_battery_use"), 11.5, WARNING))
                    }),
            )
            .child(segmented_spring("spring-perf-rate", rate_active, rates.len(), rate_pills).w_full());

        let debounces: [u8; 7] = [0, 1, 2, 4, 8, 15, 20];
        let debounce_active = debounces.iter().position(|&ms| ms == s.debounce_ms);
        let debounce_pills: Vec<AnyElement> = debounces
            .into_iter()
            .map(|ms| {
                let id = dev.id.clone();
                segment(
                    ("perf-debounce", ms as usize),
                    format!("{ms}"),
                    s.debounce_ms == ms,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetDebounceMs {
                            device_id: id.clone(),
                            ms,
                        },
                        cx,
                    );
                }))
                .into_any_element()
            })
            .collect();

        let debounce_panel = panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(i18n::tr(lang, "perf.debounce")))
                    .when(debounce_active.is_none(), |d| {
                        d.child(label(format!("{} ms", s.debounce_ms), 11.5, TEXT_2))
                    }),
            )
            .child(
                segmented_spring(
                    "spring-perf-debounce",
                    debounce_active,
                    debounces.len(),
                    debounce_pills,
                )
                .w_full(),
            );

        // LOD Height Tolerance — matches ATK Hub v3 sensor capabilities:
        // - PAW3950 Ultra / PAW3955 Master: 11-step fine LOD (0.7 → 1.7 mm, step 0.1 mm)
        //   with a joined rolling [ − | 1.0 mm | + ] stepper + clickable 11-notch bar.
        // - PAW3950 / PAW3950 DM: 3-step (0.7 / 1.0 / 2.0 mm).
        // - PAW3395* / Core 26K: 2-step (1.0 / 2.0 mm).
        // - PAW3311 / 3315 / 3320: unsupported (hidden).
        let lod_mode = dev.sensor.lod_mode();
        let lod_panel: Option<Div> = match lod_mode {
            models::LodMode::None => None,
            models::LodMode::ElevenStep => {
                let levels = lod_mode.ordered_levels();
                let active_lvl = s.lod_level.clamp(1, 11);
                let active_idx = levels
                    .iter()
                    .position(|&(lvl, _)| lvl == active_lvl)
                    .unwrap_or(3);
                let active_tenths = levels[active_idx].1;
                let can_dec = active_idx > 0;
                let can_inc = active_idx + 1 < levels.len();
                let prev_lvl = if can_dec { levels[active_idx - 1].0 } else { active_lvl };
                let next_lvl = if can_inc { levels[active_idx + 1].0 } else { active_lvl };
                let id_dec = dev.id.clone();
                let id_inc = dev.id.clone();

                let lod_stepper = div()
                    .h(px(30.0))
                    .rounded(px(8.0))
                    .bg(WELL)
                    .border_1()
                    .border_color(HAIRLINE_STRONG)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("lod-step-dec")
                            .w(px(32.0))
                            .h_full()
                            .rounded_l(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .when(can_dec, |d| {
                                d.cursor_pointer()
                                    .text_color(TEXT_2)
                                    .hover(|st| st.bg(HOVER).text_color(TEXT))
                                    .active(|st| st.bg(SELECTED_PILL).text_color(TEXT))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(
                                            DeviceCommand::SetLod {
                                                device_id: id_dec.clone(),
                                                level: prev_lvl,
                                            },
                                            cx,
                                        );
                                    }))
                            })
                            .when(!can_dec, |d| {
                                d.text_color(TEXT_DISABLED).cursor_not_allowed()
                            })
                            .child("−"),
                    )
                    .child(vdivider(18.0))
                    .child(
                        div()
                            .min_w(px(74.0))
                            .h_full()
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(4.0))
                            .child(rolling_tenths(
                                "lod-roll-stepper",
                                0,
                                self.dpi_roll.lod_or(active_tenths),
                                12.5,
                                FontWeight::SEMIBOLD,
                                TEXT,
                            ))
                            .child(
                                label(i18n::tr(lang, "common.mm"), 11.5, TEXT_3)
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    )
                    .child(vdivider(18.0))
                    .child(
                        div()
                            .id("lod-step-inc")
                            .w(px(32.0))
                            .h_full()
                            .rounded_r(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .when(can_inc, |d| {
                                d.cursor_pointer()
                                    .text_color(TEXT_2)
                                    .hover(|st| st.bg(HOVER).text_color(TEXT))
                                    .active(|st| st.bg(SELECTED_PILL).text_color(TEXT))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(
                                            DeviceCommand::SetLod {
                                                device_id: id_inc.clone(),
                                                level: next_lvl,
                                            },
                                            cx,
                                        );
                                    }))
                            })
                            .when(!can_inc, |d| {
                                d.text_color(TEXT_DISABLED).cursor_not_allowed()
                            })
                            .child("+"),
                    );

                let notches: Vec<AnyElement> = levels
                    .iter()
                    .enumerate()
                    .map(|(i, &(lvl, _tenths))| {
                        let id = dev.id.clone();
                        let is_selected = lvl == active_lvl;
                        let is_filled = i <= active_idx;
                        div()
                            .id(("lod-notch", lvl as usize))
                            .flex_1()
                            .h(px(26.0))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::SetLod {
                                        device_id: id.clone(),
                                        level: lvl,
                                    },
                                    cx,
                                );
                            }))
                            .child(
                                div()
                                    .w_full()
                                    .h(px(if is_selected { 10.0 } else { 7.0 }))
                                    .rounded_full()
                                    .bg(if is_selected {
                                        ACCENT
                                    } else if is_filled {
                                        ACCENT.alpha(0.45)
                                    } else {
                                        RAISED
                                    })
                                    .when(!is_selected, |d| d.hover(|st| st.bg(ACCENT.alpha(0.75)))),
                            )
                            .into_any_element()
                    })
                    .collect();

                Some(
                    panel()
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(section_heading(i18n::tr(lang, "perf.lod")))
                                .child(lod_stepper),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .children(notches),
                                )
                                .child(
                                    // Position axis ticks along exact 11-notch fractions (0..=10)
                                    // so 1.0 (index 3) and 1.4 (index 7) sit directly under their notch.
                                    div()
                                        .relative()
                                        .w_full()
                                        .h(px(15.0))
                                        .child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .top_0()
                                                .child(label("0.7", 11.0, TEXT_3)),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .left(gpui::relative(3.5 / 11.0))
                                                .ml(px(-12.0))
                                                .top_0()
                                                .w(px(24.0))
                                                .flex()
                                                .justify_center()
                                                .child(label("1.0", 11.0, TEXT_3)),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .left(gpui::relative(7.5 / 11.0))
                                                .ml(px(-12.0))
                                                .top_0()
                                                .w(px(24.0))
                                                .flex()
                                                .justify_center()
                                                .child(label("1.4", 11.0, TEXT_3)),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .right_0()
                                                .top_0()
                                                .child(label("1.7 mm", 11.0, TEXT_3)),
                                        ),
                                ),
                        ),
                )
            }
            models::LodMode::TwoStep | models::LodMode::ThreeStep => {
                let levels = lod_mode.ordered_levels();
                let active_lod = if levels.iter().any(|&(lvl, _)| lvl == s.lod_level) {
                    s.lod_level
                } else {
                    1
                };
                let lod_active = levels.iter().position(|&(lvl, _)| lvl == active_lod);
                let lod_pills: Vec<AnyElement> = levels
                    .iter()
                    .map(|&(lvl, tenths)| {
                        let id = dev.id.clone();
                        let lbl = format!("{}.{}", tenths / 10, tenths % 10);
                        segment(("perf-lod", lvl as usize), lbl, active_lod == lvl, true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::SetLod {
                                        device_id: id.clone(),
                                        level: lvl,
                                    },
                                    cx,
                                );
                            }))
                            .into_any_element()
                    })
                    .collect();

                Some(
                    panel()
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(section_heading(i18n::tr(lang, "perf.lod")))
                        .child(
                            segmented_spring("spring-perf-lod", lod_active, levels.len(), lod_pills)
                                .w_full(),
                        ),
                )
            }
        };

        // Right column: Sensor sampling rate (3 modes) + optional Battery life + Sensor tuning + Power (& optional DPI LED).
        let supports_max_fps = !matches!(
            dev.sensor,
            crate::models::SensorKind::Paw3311
                | crate::models::SensorKind::Paw3315
                | crate::models::SensorKind::Paw3395Se
                | crate::models::SensorKind::Paw3320
        );
        let max_fps_label = match dev.sensor {
            crate::models::SensorKind::Paw3950
            | crate::models::SensorKind::Paw3950Dm
            | crate::models::SensorKind::Paw3950Ultra
            | crate::models::SensorKind::Paw3955Master => i18n::tr(lang, "perf.sensor_sampling.max_20k"),
            _ => i18n::tr(lang, "perf.sensor_sampling.max_13k"),
        };
        let active_sensor_mode = s.sensor_mode.min(if supports_max_fps { 2 } else { 1 });
        let sampling_modes: [(u8, String, bool); 3] = [
            (0, i18n::tr(lang, "perf.sensor_sampling.standard"), true),
            (1, i18n::tr(lang, "perf.sensor_sampling.competitive"), true),
            (2, max_fps_label, supports_max_fps),
        ];
        let sampling_active = sampling_modes
            .iter()
            .position(|(m, _, _)| *m == active_sensor_mode);
        let sampling_pills: Vec<AnyElement> = sampling_modes
            .into_iter()
            .map(|(mode, lbl, ok)| {
                let id = dev.id.clone();
                segment(
                    ("perf-sensor-mode", mode as usize),
                    lbl,
                    active_sensor_mode == mode,
                    ok,
                )
                .when(ok, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetSensorMode {
                                device_id: id.clone(),
                                mode,
                            },
                            cx,
                        );
                    }))
                })
                .into_any_element()
            })
            .collect();

        let sampling_panel = panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(i18n::tr(lang, "perf.sensor_sampling")))
                    .when(active_sensor_mode == 2, |d| {
                        d.child(label(i18n::tr(lang, "perf.higher_battery_use"), 11.5, WARNING))
                    }),
            )
            .child(
                segmented_spring(
                    "spring-perf-sensor-mode",
                    sampling_active,
                    3,
                    sampling_pills,
                )
                .w_full(),
            );

        // Battery life calculation panel (shown only on models in ATK Hub v3 endurance table).
        let battery_life_panel: Option<Div> = dev.battery_life_estimate().map(|est| {
            let headline = i18n::tr_fmt(
                lang,
                "perf.battery_life_range",
                &[
                    ("min", &est.headline_min_h.to_string()),
                    ("max", &est.headline_max_h.to_string()),
                ],
            );
            let bar_col = match active_sensor_mode {
                0 => POSITIVE,
                1 => ACCENT,
                _ => WARNING,
            };
            panel()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(section_heading(i18n::tr(lang, "perf.battery_life")))
                        .child(
                            label(headline, 13.5, TEXT).font_weight(FontWeight::SEMIBOLD),
                        ),
                )
                .when_some(est.bar_ratio, |p, ratio| {
                    p.child(
                        div()
                            .w_full()
                            .h(px(6.0))
                            .rounded_full()
                            .bg(WELL)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(ratio.clamp(0.08, 1.0)))
                                    .rounded_full()
                                    .bg(bar_col),
                            ),
                    )
                })
                .when(est.is_long_battery_firmware, |p| {
                    p.child(label(i18n::tr(lang, "perf.battery_life_long_fw"), 11.5, POSITIVE))
                })
                .when(est.rate_1k.is_some() || est.rate_8k.is_some(), |p| {
                    p.child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .when_some(est.rate_1k, |r, (lo, hi)| {
                                r.child(label(
                                    i18n::tr_fmt(
                                        lang,
                                        "perf.battery_life_1k",
                                        &[("min", &lo.to_string()), ("max", &hi.to_string())],
                                    ),
                                    11.5,
                                    TEXT_2,
                                ))
                            })
                            .when_some(est.rate_8k, |r, (lo, hi)| {
                                r.child(label(
                                    i18n::tr_fmt(
                                        lang,
                                        "perf.battery_life_8k",
                                        &[("min", &lo.to_string()), ("max", &hi.to_string())],
                                    ),
                                    11.5,
                                    TEXT_2,
                                ))
                            }),
                    )
                })
        });

        let id_ms = dev.id.clone();
        let id_rc = dev.id.clone();
        let id_as = dev.id.clone();
        let id_lr = dev.id.clone();
        let ms_on = s.motion_sync;
        let rc_on = s.ripple_control;
        let as_on = s.angle_snapping;
        let lr_on = s.long_range_mode;
        let has_lr = dev.has_long_range;

        let sensor_panel = panel()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                toggle_row(
                    "perf-motion-sync",
                    i18n::tr(lang, "perf.motion_sync"),
                    Some(i18n::tr(lang, "perf.motion_sync_desc").into()),
                    ms_on,
                    true,
                )
                .rounded_t(px(PANEL_INNER_RADIUS))
                .py(px(12.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetMotionSync {
                            device_id: id_ms.clone(),
                            enabled: !ms_on,
                        },
                        cx,
                    );
                })),
            )
            .child(divider())
            .child(
                toggle_row(
                    "perf-ripple",
                    i18n::tr(lang, "perf.ripple_control"),
                    Some(i18n::tr(lang, "perf.ripple_control_desc").into()),
                    rc_on,
                    true,
                )
                .py(px(12.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetRippleControl {
                            device_id: id_rc.clone(),
                            enabled: !rc_on,
                        },
                        cx,
                    );
                })),
            )
            .child(divider())
            .child(
                toggle_row(
                    "perf-angle",
                    i18n::tr(lang, "perf.angle_snapping"),
                    Some(i18n::tr(lang, "perf.angle_snapping_desc").into()),
                    as_on,
                    true,
                )
                .when(!has_lr, |d| d.rounded_b(px(PANEL_INNER_RADIUS)))
                .py(px(12.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetAngleSnapping {
                            device_id: id_as.clone(),
                            enabled: !as_on,
                        },
                        cx,
                    );
                })),
            )
            .when(has_lr, |p| {
                p.child(divider()).child(
                    toggle_row(
                        "perf-long-range",
                        i18n::tr(lang, "perf.ultra_long_range"),
                        Some(i18n::tr(lang, "perf.ultra_long_range_desc").into()),
                        lr_on,
                        true,
                    )
                    .rounded_b(px(PANEL_INNER_RADIUS))
                    .py(px(12.5))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetLongRange {
                                device_id: id_lr.clone(),
                                enabled: !lr_on,
                            },
                            cx,
                        );
                    })),
                )
            });

        let sleep_id = dev.id.clone();
        let sleep_on = s.sleep_enabled;
        let sleep_secs = s.sleep_secs;
        let sleeps: [(u16, String); 6] = [
            (30, i18n::tr_fmt(lang, "common.seconds_short", &[("seconds", "30")])),
            (60, i18n::tr_fmt(lang, "common.minutes_short", &[("minutes", "1")])),
            (120, i18n::tr_fmt(lang, "common.minutes_short", &[("minutes", "2")])),
            (180, i18n::tr_fmt(lang, "common.minutes_short", &[("minutes", "3")])),
            (300, i18n::tr_fmt(lang, "common.minutes_short", &[("minutes", "5")])),
            (1200, i18n::tr_fmt(lang, "common.minutes_short", &[("minutes", "20")])),
        ];
        let sleep_active = sleeps.iter().position(|(secs, _)| *secs == s.sleep_secs);
        let custom_sleep_label = if sleep_on && sleep_active.is_none() && sleep_secs > 0 {
            if sleep_secs % 60 == 0 {
                Some(i18n::tr_fmt(
                    lang,
                    "common.minutes_short",
                    &[("minutes", &(sleep_secs / 60).to_string())],
                ))
            } else {
                Some(i18n::tr_fmt(
                    lang,
                    "common.seconds_short",
                    &[("seconds", &sleep_secs.to_string())],
                ))
            }
        } else {
            None
        };
        let sleep_pills: Vec<AnyElement> = sleeps
            .iter()
            .map(|(secs, lbl)| {
                let secs = *secs;
                let id = dev.id.clone();
                segment(
                    ("perf-sleep", secs as usize),
                    lbl.clone(),
                    s.sleep_secs == secs,
                    sleep_on,
                )
                .when(sleep_on, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetSleep {
                                device_id: id.clone(),
                                enabled: true,
                                secs,
                            },
                            cx,
                        );
                    }))
                })
                .into_any_element()
            })
            .collect();

        let led_id = dev.id.clone();
        let led_on = s.dpi_led_enabled;
        let cur_mode = if s.dpi_led_mode == 2 { 2 } else { 1 };
        let cur_brightness = s.dpi_led_brightness.min(2);
        let cur_speed = s.dpi_led_speed.min(2);
        let led_modes: [(u8, String); 2] = [
            (1, i18n::tr(lang, "perf.dpi_led.mode_steady")),
            (2, i18n::tr(lang, "perf.dpi_led.mode_breathing")),
        ];
        let led_active = led_modes.iter().position(|(m, _)| *m == cur_mode);
        let led_mode_pills: Vec<AnyElement> = led_modes
            .into_iter()
            .map(|(m, lbl)| {
                let id = dev.id.clone();
                segment(("perf-led-mode", m as usize), lbl, cur_mode == m, led_on)
                    .when(led_on, |el| {
                        el.on_click(cx.listener(move |this, _, _, cx| {
                            this.send(
                                DeviceCommand::SetDpiLed {
                                    device_id: id.clone(),
                                    enabled: true,
                                    mode: m,
                                    brightness: cur_brightness,
                                    speed: cur_speed,
                                },
                                cx,
                            );
                        }))
                    })
                    .into_any_element()
            })
            .collect();

        let brightness_enabled = led_on && cur_mode == 1;
        let speed_enabled = led_on && cur_mode == 2;
        let bright_levels: [(u8, String); 3] = [
            (0, i18n::tr(lang, "perf.dpi_led.level_low")),
            (1, i18n::tr(lang, "perf.dpi_led.level_medium")),
            (2, i18n::tr(lang, "perf.dpi_led.level_high")),
        ];
        let bright_pills: Vec<AnyElement> = bright_levels
            .into_iter()
            .map(|(lvl, lbl)| {
                let id = dev.id.clone();
                segment(
                    ("perf-led-bright", lvl as usize),
                    lbl,
                    cur_brightness == lvl,
                    brightness_enabled,
                )
                .when(brightness_enabled, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetDpiLed {
                                device_id: id.clone(),
                                enabled: true,
                                mode: cur_mode,
                                brightness: lvl,
                                speed: cur_speed,
                            },
                            cx,
                        );
                    }))
                })
                .into_any_element()
            })
            .collect();

        let speed_levels: [(u8, String); 3] = [
            (0, i18n::tr(lang, "perf.dpi_led.speed_slow")),
            (1, i18n::tr(lang, "perf.dpi_led.speed_medium")),
            (2, i18n::tr(lang, "perf.dpi_led.speed_fast")),
        ];
        let speed_pills: Vec<AnyElement> = speed_levels
            .into_iter()
            .map(|(spd, lbl)| {
                let id = dev.id.clone();
                segment(
                    ("perf-led-speed", spd as usize),
                    lbl,
                    cur_speed == spd,
                    speed_enabled,
                )
                .when(speed_enabled, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetDpiLed {
                                device_id: id.clone(),
                                enabled: true,
                                mode: cur_mode,
                                brightness: cur_brightness,
                                speed: spd,
                            },
                            cx,
                        );
                    }))
                })
                .into_any_element()
            })
            .collect();

        let active_stage_idx = s.active_dpi_index;
        let active_stage_rgb = s
            .dpi_stages
            .get(active_stage_idx)
            .map(|st| st.color)
            .unwrap_or((82, 168, 255));
        let led_color_presets: [(u8, u8, u8); 8] = [
            (255, 59, 48),   // Red
            (255, 149, 0),   // Orange
            (255, 204, 0),   // Yellow
            (52, 199, 89),   // Green
            (50, 215, 230),  // Cyan
            (59, 139, 255),  // Blue
            (175, 82, 222),  // Purple
            (245, 247, 250), // White
        ];
        let stage_color_dots: Vec<AnyElement> = led_color_presets
            .into_iter()
            .enumerate()
            .map(|(ix, col)| {
                let id = dev.id.clone();
                let is_sel = active_stage_rgb == col;
                let hex = ((col.0 as u32) << 16) | ((col.1 as u32) << 8) | (col.2 as u32);
                div()
                    .id(("stage-led-swatch", ix))
                    .size(px(26.0))
                    .rounded_full()
                    .when(led_on, |d| {
                        d.cursor_pointer()
                            .hover(|st| st.border_color(if is_sel { ACCENT } else { HAIRLINE_STRONG }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::SetStageColor {
                                        device_id: id.clone(),
                                        stage_index: active_stage_idx,
                                        color: col,
                                    },
                                    cx,
                                );
                            }))
                    })
                    .when(!led_on, |d| d.cursor_not_allowed())
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_2()
                    .border_color(if is_sel && led_on { ACCENT } else { Rgba::default() })
                    .child(
                        div()
                            .size(px(15.0))
                            .rounded_full()
                            .bg(rgb(hex))
                            .border_1()
                            .border_color(rgb(0xffffff).alpha(0.24)),
                    )
                    .into_any_element()
            })
            .collect();

        // Keep Smart Sleep & DPI LED sub-controls permanently mounted (dimmed +
        // disabled when toggled OFF) so toggling never causes a 46px/210px layout jump.
        let power_led_panel = panel()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("perf-smart-sleep")
                            .w_full()
                            .px(px(16.0))
                            .pt(px(12.0))
                            .pb(px(10.0))
                            .rounded_t(px(PANEL_INNER_RADIUS))
                            .cursor_pointer()
                            .hover(|s| s.bg(RAISED))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::SetSleep {
                                        device_id: sleep_id.clone(),
                                        enabled: !sleep_on,
                                        secs: if sleep_secs >= 30 { sleep_secs } else { 180 },
                                    },
                                    cx,
                                );
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        label(i18n::tr(lang, "perf.smart_sleep"), 13.0, TEXT)
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .when_some(custom_sleep_label, |d, txt| {
                                        d.child(label(txt, 11.5, TEXT_2))
                                    }),
                            )
                            .child(switch("sw-smart-sleep", sleep_on, true)),
                    )
                    .child(
                        div()
                            .px(px(16.0))
                            .pb(px(13.0))
                            .when(!sleep_on, |d| d.opacity(0.45).cursor_not_allowed())
                            .child(
                                segmented_spring(
                                    "spring-perf-sleep",
                                    if sleep_on { sleep_active } else { None },
                                    sleeps.len(),
                                    sleep_pills,
                                )
                                .w_full(),
                            ),
                    ),
            )
            .when(dev.has_dpi_led, |p| {
                p.child(divider())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("perf-led-toggle")
                                    .w_full()
                                    .px(px(16.0))
                                    .pt(px(12.0))
                                    .pb(px(10.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(RAISED))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(
                                            DeviceCommand::SetDpiLed {
                                                device_id: led_id.clone(),
                                                enabled: !led_on,
                                                mode: cur_mode,
                                                brightness: cur_brightness,
                                                speed: cur_speed,
                                            },
                                            cx,
                                        );
                                    }))
                                    .child(
                                        label(i18n::tr(lang, "perf.dpi_led"), 13.0, TEXT)
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(switch("sw-dpi-led", led_on, true)),
                            )
                            .child(
                                div()
                                    .px(px(16.0))
                                    .pb(px(13.0))
                                    .when(!led_on, |d| d.opacity(0.45).cursor_not_allowed())
                                    .child(
                                        segmented_spring(
                                            "spring-perf-led",
                                            if led_on { led_active } else { None },
                                            2,
                                            led_mode_pills,
                                        )
                                        .w_full(),
                                    ),
                            ),
                    )
                    .child(divider())
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .when(!brightness_enabled, |d| d.opacity(0.48).cursor_not_allowed())
                            .child(
                                label(
                                    i18n::tr(lang, "perf.dpi_led.brightness"),
                                    12.5,
                                    if brightness_enabled { TEXT_2 } else { TEXT_DISABLED },
                                )
                                .font_weight(FontWeight::MEDIUM),
                            )
                            .child(
                                segmented_spring(
                                    "spring-perf-led-bright",
                                    if brightness_enabled {
                                        Some(cur_brightness as usize)
                                    } else {
                                        None
                                    },
                                    3,
                                    bright_pills,
                                )
                                .w(px(186.0)),
                            ),
                    )
                    .child(divider())
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .when(!speed_enabled, |d| d.opacity(0.48).cursor_not_allowed())
                            .child(
                                label(
                                    i18n::tr(lang, "perf.dpi_led.speed"),
                                    12.5,
                                    if speed_enabled { TEXT_2 } else { TEXT_DISABLED },
                                )
                                .font_weight(FontWeight::MEDIUM),
                            )
                            .child(
                                segmented_spring(
                                    "spring-perf-led-speed",
                                    if speed_enabled {
                                        Some(cur_speed as usize)
                                    } else {
                                        None
                                    },
                                    3,
                                    speed_pills,
                                )
                                .w(px(186.0)),
                            ),
                    )
                    .child(divider())
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .when(!led_on, |d| d.opacity(0.45).cursor_not_allowed())
                            .child(
                                label(
                                    i18n::tr_fmt(
                                        lang,
                                        "perf.dpi_led.stage_color_n",
                                        &[("n", &(active_stage_idx + 1).to_string())],
                                    ),
                                    12.5,
                                    if led_on { TEXT_2 } else { TEXT_DISABLED },
                                )
                                .font_weight(FontWeight::MEDIUM),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .children(stage_color_dots),
                            ),
                    )
            });

        let perf_reveal = |delay: u64| self.nav_reveal(delay);

        let columns = if tier == LayoutTier::Stage {
            // Balanced 3-column Fullscreen Workbench: Polling/Debounce/Battery | Sensor | LOD/Power/LED.
            div()
                .w_full()
                .flex()
                .items_stretch()
                .gap(px(16.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(reveal(("perf-poll-in", epoch), perf_reveal(20), polling_panel))
                        .child(reveal(
                            ("perf-debounce-in", epoch),
                            perf_reveal(35),
                            debounce_panel,
                        ))
                        .when_some(battery_life_panel, |col, p| {
                            col.child(reveal(("perf-batlife-in", epoch), perf_reveal(50), p))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(reveal(
                            ("perf-sampling-in", epoch),
                            perf_reveal(25),
                            sampling_panel,
                        ))
                        .child(reveal(
                            ("perf-sensor-in", epoch),
                            perf_reveal(40),
                            sensor_panel,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .when_some(lod_panel, |col, p| {
                            col.child(reveal(("perf-lod-in", epoch), perf_reveal(30), p))
                        })
                        .child(reveal(
                            ("perf-power-in", epoch),
                            perf_reveal(50),
                            power_led_panel,
                        )),
                )
        } else {
            div()
                .w_full()
                .flex()
                .items_start()
                .gap(px(14.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(reveal(("perf-poll-in", epoch), perf_reveal(20), polling_panel))
                        .child(reveal(
                            ("perf-debounce-in", epoch),
                            perf_reveal(35),
                            debounce_panel,
                        ))
                        .when_some(lod_panel, |col, p| {
                            col.child(reveal(("perf-lod-in", epoch), perf_reveal(50), p))
                        })
                        .when_some(battery_life_panel, |col, p| {
                            col.child(reveal(
                                ("perf-batlife-in", epoch),
                                perf_reveal(60),
                                p,
                            ))
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(reveal(
                            ("perf-sampling-in", epoch),
                            perf_reveal(25),
                            sampling_panel,
                        ))
                        .child(reveal(
                            ("perf-sensor-in", epoch),
                            perf_reveal(40),
                            sensor_panel,
                        ))
                        .child(reveal(
                            ("perf-power-in", epoch),
                            perf_reveal(55),
                            power_led_panel,
                        )),
                )
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(reveal(("perf-dpi-in", epoch), perf_reveal(0), dpi_panel))
            .child(columns)
            .into_any_element()
    }

    // ── Buttons Tab: Interactive Button Hotspot Map & Live Switch/Chatter Tester ──

    #[allow(clippy::too_many_arguments)]
    fn buttons_tab(
        &self,
        dev: &DeviceState,
        image: Option<Arc<gpui::RenderImage>>,
        mesh_3d: Option<Arc<MouseMesh3D>>,
        selected_color: Option<&str>,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let led = stage_led(dev);
        let led_lit = dev.online && dev.has_dpi_led && s.dpi_led_enabled;
        let led_breathing = s.dpi_led_mode == 2;
        let epoch = self.nav_epoch;
        let tier = LayoutTier::from_viewport(viewport);
        let split_three_pane = tier == LayoutTier::Stage;
        let (left_w, stage_h, model_3d_sz) = match tier {
            LayoutTier::Stage => (384.0, 356.0, 332.0),
            LayoutTier::Wide => (332.0, 296.0, 276.0),
            LayoutTier::Compact => (284.0, 268.0, 244.0),
        };
        let selected_slot = self.selected_button_slot;
        let selected_binding = s.button_bindings[selected_slot.index()];
        let selected_part = if split_three_pane || self.buttons_mode == ButtonsMode::Remap {
            match selected_slot {
                ButtonSlot::Left => Some(mouse_3d::PART_LEFT_CLICK),
                ButtonSlot::Right => Some(mouse_3d::PART_RIGHT_CLICK),
                ButtonSlot::Middle => Some(mouse_3d::PART_SCROLL_WHEEL),
                ButtonSlot::Back => Some(mouse_3d::PART_SIDE_BACK),
                ButtonSlot::Forward => Some(mouse_3d::PART_SIDE_FORWARD),
                ButtonSlot::Dpi => None,
            }
        } else {
            None
        };

        let disp_name = display_name(dev);
        let variants = mouse_images::color_variants(&disp_name);
        let active_swatch_hex = selected_color
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first())
            .map(|v| v.swatch)
            .unwrap_or(mouse_images::x1::BLACK);

        let scroll_dir = self.btn_test.recent_scroll_dir();
        let selected_caption = if selected_binding == selected_slot.default_binding() {
            i18n::tr_fmt(
                lang,
                "buttons.selected_slot_default",
                &[("slot", &button_slot_label(selected_slot, lang))],
            )
        } else {
            i18n::tr_fmt(
                lang,
                "buttons.selected_slot_caption",
                &[
                    ("slot", &button_slot_label(selected_slot, lang)),
                    ("binding", &button_binding_label(selected_binding, lang)),
                ],
            )
        };
        let active_caption = if !split_three_pane && self.buttons_mode == ButtonsMode::Remap {
            selected_caption
        } else {
            self.btn_test
                .pressed
                .iter()
                .enumerate()
                .find_map(|(i, &p)| p.then(|| TestButton::ALL[i].label(lang)))
                .or_else(|| self.btn_test.hovered.map(|b| b.label(lang)))
                .or_else(|| match scroll_dir {
                    1 => Some(i18n::tr(lang, "buttons.scroll_up")),
                    -1 => Some(i18n::tr(lang, "buttons.scroll_down")),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    if split_three_pane {
                        selected_caption
                    } else {
                        i18n::tr(lang, "buttons.hover_or_click")
                    }
                })
        };

        // Helper for interactive button hotspot zones overlaid cleanly on top of the 2D mouse render.
        let hotspot = |btn: TestButton,
                       slot: ButtonSlot,
                       left: f32,
                       top: f32,
                       w: f32,
                       h: f32,
                       radius: f32| {
            let pressed = self.btn_test.pressed[btn as usize];
            let hovered = self.btn_test.hovered == Some(btn);
            let is_sel = (split_three_pane || self.buttons_mode == ButtonsMode::Remap)
                && selected_slot == slot;
            let lit = pressed || hovered || is_sel;
            div()
                .id(("mouse-zone", btn as usize))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .cursor_pointer()
                .bg(if pressed {
                    ACCENT.alpha(0.36)
                } else if hovered || is_sel {
                    ACCENT.alpha(0.18)
                } else {
                    Rgba::default()
                })
                .border_1()
                .border_color(if pressed {
                    ACCENT
                } else if hovered || is_sel {
                    ACCENT.alpha(0.75)
                } else {
                    Rgba::default()
                })
                .when(lit, |d| {
                    d.shadow(vec![
                        gpui::BoxShadow::new(px(0.0), px(0.0), ACCENT.alpha(0.30).into())
                            .blur_radius(px(10.0)),
                    ])
                })
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.btn_test.hovered = Some(btn);
                    } else if this.btn_test.hovered == Some(btn) {
                        this.btn_test.hovered = None;
                    }
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected_button_slot = slot;
                    this.recording_key_slot = None;
                    this.pending_left_click_warn = None;
                    cx.notify();
                }))
        };

        let has_3d = mesh_3d.is_some();
        let left_visual: AnyElement = if let Some(ref mesh) = mesh_3d {
            div()
                .relative()
                .w_full()
                .h(px(stage_h))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mouse_stage_spotlight(model_3d_sz * 0.94)),
                )
                .child(self.mouse_3d_viewport(
                    "btn-mouse-3d",
                    mesh,
                    active_swatch_hex,
                    model_3d_sz,
                    true,
                    selected_part,
                    cx,
                ))
                .into_any_element()
        } else {
            div()
                .relative()
                .w(px(186.0))
                .h(px(stage_h))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mouse_stage_spotlight(244.0)),
                )
                .child(
                    // Pin the 2D mouse image and its 5 button hotspots to a fixed
                    // 186×268 coordinate box so hotspots never drift vertically on
                    // Wide or Stage viewports.
                    div()
                        .relative()
                        .w(px(186.0))
                        .h(px(268.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mouse_visual(
                            1.12,
                            &MouseLook {
                                led,
                                lit: led_lit,
                                breathing: led_breathing,
                                image,
                            },
                        ))
                        // Left click (LMB)
                        .child(hotspot(
                            TestButton::Left,
                            ButtonSlot::Left,
                            24.0,
                            10.0,
                            58.0,
                            94.0,
                            14.0,
                        ))
                        // Right click (RMB)
                        .child(hotspot(
                            TestButton::Right,
                            ButtonSlot::Right,
                            104.0,
                            10.0,
                            58.0,
                            94.0,
                            14.0,
                        ))
                        // Middle / Scroll wheel
                        .child(hotspot(
                            TestButton::Middle,
                            ButtonSlot::Middle,
                            84.0,
                            30.0,
                            18.0,
                            46.0,
                            9.0,
                        ))
                        // Side Forward (upper thumb button)
                        .child(hotspot(
                            TestButton::Forward,
                            ButtonSlot::Forward,
                            10.0,
                            90.0,
                            16.0,
                            34.0,
                            6.0,
                        ))
                        // Side Back (lower thumb button)
                        .child(hotspot(
                            TestButton::Back,
                            ButtonSlot::Back,
                            10.0,
                            130.0,
                            16.0,
                            34.0,
                            6.0,
                        )),
                )
                .into_any_element()
        };

        let left_showcase = panel()
            .w(px(left_w))
            .flex_none()
            .p(px(20.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(left_visual)
            .child(
                div()
                    .max_w_full()
                    .h(px(28.0))
                    .px(px(12.0))
                    .rounded_full()
                    .bg(WELL)
                    .border_1()
                    .border_color(HAIRLINE)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        label(active_caption, 12.0, TEXT_2)
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    ),
            )
            .when(has_3d, |d| {
                d.child(self.camera_presets_bar("btn-cam", lang, cx))
                    .child(label(i18n::tr(lang, "overview.drag_3d_hint"), 11.0, TEXT_3))
            });

        // Right side: Live click & scroll pad + switch telemetry & chatter detector.
        let total_clicks: u32 = self.btn_test.counts.iter().sum();
        let total_chatter: u32 = self.btn_test.chatter_hits.iter().sum();

        let test_pad = div()
            .id("button-test-pad")
            .w_full()
            .h(px(92.0))
            .px(px(16.0))
            .rounded(px(10.0))
            .bg(WELL)
            .border_1()
            .border_color(if self.btn_test.pressed.iter().any(|&p| p) || scroll_dir != 0 {
                ACCENT.alpha(0.85)
            } else {
                HAIRLINE_STRONG
            })
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(20.0));
                this.btn_test.on_scroll(f32::from(delta.y));
                cx.notify();
            }))
            .child(
                label(i18n::tr(lang, "buttons.pad_title"), 13.0, TEXT)
                    .font_weight(FontWeight::MEDIUM)
                    .text_center(),
            )
            .child(
                label(
                    if total_clicks == 0 {
                        i18n::tr(lang, "buttons.pad_hint")
                    } else if total_chatter > 0 {
                        i18n::tr_fmt(
                            lang,
                            "buttons.chatter_warning",
                            &[
                                ("clicks", &total_clicks.to_string()),
                                ("chatter", &total_chatter.to_string()),
                            ],
                        )
                    } else {
                        i18n::tr_fmt(
                            lang,
                            "buttons.switches_clean",
                            &[("clicks", &total_clicks.to_string())],
                        )
                    },
                    11.5,
                    if total_chatter > 0 { WARNING } else { TEXT_3 },
                )
                .text_center(),
            );

        let rows: Vec<AnyElement> = TestButton::ALL
            .into_iter()
            .map(|btn| {
                let i = btn as usize;
                let pressed = self.btn_test.pressed[i];
                let hovered = self.btn_test.hovered == Some(btn);
                let count = self.btn_test.counts[i];
                let min_ms = self.btn_test.min_interval_ms[i];
                let chatter = self.btn_test.chatter_hits[i];

                div()
                    .w_full()
                    .h(px(36.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(if pressed {
                        SELECTED_PILL
                    } else if hovered {
                        HOVER
                    } else {
                        WELL
                    })
                    .border_1()
                    .border_color(if pressed { ACCENT.alpha(0.75) } else { HAIRLINE })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded_full()
                                    .bg(if pressed {
                                        ACCENT
                                    } else if chatter > 0 {
                                        WARNING
                                    } else if count > 0 {
                                        POSITIVE
                                    } else {
                                        TEXT_DISABLED
                                    }),
                            )
                            .child(
                                label(btn.label(lang), 12.5, TEXT).font_weight(FontWeight::MEDIUM),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(label(
                                min_ms.map_or_else(
                                    || "—".into(),
                                    |ms| {
                                        i18n::tr_fmt(
                                            lang,
                                            "buttons.min_interval",
                                            &[("ms", &ms.to_string())],
                                        )
                                    },
                                ),
                                11.5,
                                if chatter > 0 { WARNING } else { TEXT_3 },
                            ))
                            .child(
                                div()
                                    .min_w(px(30.0))
                                    .flex()
                                    .justify_end()
                                    .child(
                                        label(
                                            format!("{count}"),
                                            12.5,
                                            if count > 0 { TEXT } else { TEXT_3 },
                                        )
                                        .font_weight(FontWeight::SEMIBOLD),
                                    ),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let scroll_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .h(px(34.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(if scroll_dir > 0 { SELECTED_PILL } else { WELL })
                    .border_1()
                    .border_color(if scroll_dir > 0 { ACCENT.alpha(0.75) } else { HAIRLINE })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        label(i18n::tr(lang, "buttons.scroll_up"), 12.0, TEXT_2)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        label(format!("{}", self.btn_test.scroll_up), 12.5, TEXT)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(34.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(if scroll_dir < 0 { SELECTED_PILL } else { WELL })
                    .border_1()
                    .border_color(if scroll_dir < 0 { ACCENT.alpha(0.75) } else { HAIRLINE })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        label(i18n::tr(lang, "buttons.scroll_down"), 12.0, TEXT_2)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        label(format!("{}", self.btn_test.scroll_down), 12.5, TEXT)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            );

        let mode_pills: Vec<AnyElement> = [
            (ButtonsMode::Remap, i18n::tr(lang, "buttons.mode_remap")),
            (ButtonsMode::Tester, i18n::tr(lang, "buttons.mode_tester")),
        ]
        .into_iter()
        .map(|(m, lbl)| {
            segment(("btn-mode", m as usize), lbl, self.buttons_mode == m, true)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.buttons_mode = m;
                    this.recording_key_slot = None;
                    this.pending_left_click_warn = None;
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect();

        let mode_switch = segmented_spring(
            "spring-buttons-mode",
            Some(self.buttons_mode as usize),
            2,
            mode_pills,
        )
        .w(px(210.0));

        // Build Live Switch Tester panel (used standalone in Tester mode, or as Column 3 on Stage).
        let build_tester_panel = |with_mode_switch: bool, mode_sw: Option<Div>| {
            let mut tp = panel()
                .when(split_three_pane, |d| d.w(px(412.0)).flex_none())
                .when(!split_three_pane, |d| d.flex_1().min_w(px(0.0)))
                .min_h(px(508.0))
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_any_mouse_down(cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    if let Some(btn) = TestButton::from_mouse_button(ev.button) {
                        this.btn_test.on_down(btn);
                        cx.notify();
                    }
                }));
            for (mb, tb) in [
                (MouseButton::Left, TestButton::Left),
                (MouseButton::Right, TestButton::Right),
                (MouseButton::Middle, TestButton::Middle),
                (MouseButton::Navigate(NavigationDirection::Back), TestButton::Back),
                (MouseButton::Navigate(NavigationDirection::Forward), TestButton::Forward),
            ] {
                tp = tp
                    .on_mouse_up(
                        mb,
                        cx.listener(move |this, _, _, cx| {
                            this.btn_test.on_up(tb);
                            cx.notify();
                        }),
                    )
                    .on_mouse_up_out(
                        mb,
                        cx.listener(move |this, _, _, cx| {
                            this.btn_test.on_up(tb);
                            cx.notify();
                        }),
                    );
            }
            tp.child(
                div()
                    .w_full()
                    .h(px(34.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(if with_mode_switch {
                        mode_sw.unwrap().into_any_element()
                    } else {
                        section_heading(i18n::tr(lang, "buttons.title")).into_any_element()
                    })
                    .child(
                        div()
                            .id("btn-test-reset")
                            .h(px(28.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(HAIRLINE)
                            .cursor_pointer()
                            .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(5.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.btn_test.reset();
                                cx.notify();
                            }))
                            .child(icon("icons/reset.svg", 12.5, TEXT_2))
                            .child(
                                label(i18n::tr(lang, "buttons.reset"), 12.0, TEXT_2)
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    ),
            )
            .child(test_pad)
            .child(div().w_full().flex().flex_col().gap(px(6.0)).children(rows))
            .child(scroll_row)
        };

        // Build 6-Button Remapper panel (used standalone in Remap mode, or as Column 2 on Stage).
        let build_remap_panel = |with_mode_switch: bool, mode_sw: Option<Div>| {
            let current_binding = s.button_bindings[selected_slot.index()];
            let dev_id_reset = dev.id.clone();

            let slot_rows: Vec<AnyElement> = ButtonSlot::ALL
                .into_iter()
                .map(|slot| {
                    let is_sel = slot == selected_slot;
                    let bound = s.button_bindings[slot.index()];
                    let is_default = bound == slot.default_binding();
                    let is_sole_left = bound == ButtonBinding::LeftClick
                        && s.button_bindings
                            .iter()
                            .filter(|&&b| b == ButtonBinding::LeftClick)
                            .count()
                            <= 1;
                    let badge_text = if is_default {
                        i18n::tr(lang, "buttons.default_badge")
                    } else {
                        button_binding_label(bound, lang)
                    };
                    div()
                        .id(("remap-slot", slot.index()))
                        .w_full()
                        .h(px(36.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .bg(if is_sel { SELECTED_PILL } else { WELL })
                        .border_1()
                        .border_color(if is_sel { ACCENT.alpha(0.8) } else { HAIRLINE })
                        .when(!is_sel, |d| d.hover(|st| st.bg(HOVER).border_color(HAIRLINE_STRONG)))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected_button_slot = slot;
                            this.recording_key_slot = None;
                            this.pending_left_click_warn = None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .size(px(7.0))
                                        .rounded_full()
                                        .bg(if is_sel {
                                            ACCENT
                                        } else if !is_default {
                                            POSITIVE
                                        } else {
                                            TEXT_DISABLED
                                        }),
                                )
                                .child(
                                    label(button_slot_label(slot, lang), 12.5, TEXT)
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .when(is_sole_left && slot != ButtonSlot::Left, |d| {
                                    d.child(
                                        label("LMB", 10.5, ACCENT).font_weight(FontWeight::SEMIBOLD),
                                    )
                                }),
                        )
                        .child(if !is_default {
                            div()
                                .px(px(8.0))
                                .py(px(2.5))
                                .rounded(px(5.0))
                                .bg(ACCENT.alpha(0.20))
                                .border_1()
                                .border_color(ACCENT.alpha(0.50))
                                .child(
                                    label(
                                        badge_text,
                                        11.5,
                                        if bound == ButtonBinding::Disabled { TEXT_3 } else { TEXT },
                                    )
                                    .font_weight(FontWeight::SEMIBOLD),
                                )
                                .into_any_element()
                        } else {
                            label(badge_text, 11.5, TEXT_3)
                                .font_weight(FontWeight::MEDIUM)
                                .into_any_element()
                        })
                        .into_any_element()
                })
                .collect();

            let cat_labels = [
                i18n::tr(lang, "buttons.remap_cat_mouse"),
                i18n::tr(lang, "buttons.remap_cat_perf"),
                i18n::tr(lang, "buttons.remap_cat_media"),
                i18n::tr(lang, "buttons.remap_cat_keys"),
            ];
            let active_cat = self.remap_category.min(3);
            let cat_pills: Vec<AnyElement> = cat_labels
                .into_iter()
                .enumerate()
                .map(|(ix, lbl)| {
                    segment(("remap-cat", ix), lbl, active_cat == ix, true)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remap_category = ix;
                            this.recording_key_slot = None;
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect();

            let supports_polling_bind = dev.supports_polling_rate_bind();
            let options: Vec<(ButtonBinding, bool)> = match active_cat {
                0 => vec![
                    (ButtonBinding::LeftClick, true),
                    (ButtonBinding::RightClick, true),
                    (ButtonBinding::MiddleClick, true),
                    (ButtonBinding::SideBack, true),
                    (ButtonBinding::SideForward, true),
                    (ButtonBinding::DoubleClick, true),
                    (ButtonBinding::ScrollUp, true),
                    (ButtonBinding::ScrollDown, true),
                    (ButtonBinding::Disabled, true),
                ],
                1 => vec![
                    (ButtonBinding::DpiCycle, true),
                    (ButtonBinding::DpiUp, true),
                    (ButtonBinding::DpiDown, true),
                    (ButtonBinding::PollingRateCycle, supports_polling_bind),
                    (ButtonBinding::ProfileCycle, true),
                ],
                2 => vec![
                    (ButtonBinding::PlayPause, true),
                    (ButtonBinding::NextTrack, true),
                    (ButtonBinding::PrevTrack, true),
                    (ButtonBinding::VolumeUp, true),
                    (ButtonBinding::VolumeDown, true),
                    (ButtonBinding::Mute, true),
                ],
                _ => vec![
                    (ButtonBinding::KeyCombo { modifiers: 0, keycode: 0x28 }, true),
                    (ButtonBinding::KeyCombo { modifiers: 0, keycode: 0x29 }, true),
                    (ButtonBinding::KeyCombo { modifiers: 0, keycode: 0x2C }, true),
                    (ButtonBinding::KeyCombo { modifiers: 0, keycode: 0x2A }, true),
                    (ButtonBinding::KeyCombo { modifiers: 0x01, keycode: 0x06 }, true),
                    (ButtonBinding::KeyCombo { modifiers: 0x01, keycode: 0x19 }, true),
                    (ButtonBinding::KeyCombo { modifiers: 0x04, keycode: 0x2B }, true),
                    (ButtonBinding::KeyCombo { modifiers: 0x08, keycode: 0x07 }, true),
                ],
            };

            // Crisp 3-column grid (zero orphan chips, zero horizontal wrapping jitter).
            let mut option_rows: Vec<AnyElement> = Vec::new();
            for (row_ix, chunk) in options.chunks(3).enumerate() {
                let mut row = div().w_full().flex().gap(px(6.0));
                for (col_ix, &(binding, enabled)) in chunk.iter().enumerate() {
                    let ix = row_ix * 3 + col_ix;
                    let id_dev = dev.id.clone();
                    let active = current_binding == binding;
                    row = row.child(
                        div()
                            .id(("remap-opt", active_cat * 32 + ix))
                            .flex_1()
                            .min_w(px(0.0))
                            .h(px(30.0))
                            .px(px(8.0))
                            .rounded(px(7.0))
                            .bg(if active { ACCENT.alpha(0.22) } else { WELL })
                            .border_1()
                            .border_color(if active { ACCENT } else { HAIRLINE })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(enabled, |d| {
                                d.cursor_pointer()
                                    .when(!active, |s| {
                                        s.hover(|st| st.bg(HOVER).border_color(HAIRLINE_STRONG))
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.request_button_binding(
                                            id_dev.clone(),
                                            selected_slot,
                                            binding,
                                            cx,
                                        );
                                    }))
                            })
                            .when(!enabled, |d| d.cursor_not_allowed())
                            .child(
                                label(
                                    button_binding_label(binding, lang),
                                    11.5,
                                    if !enabled {
                                        TEXT_DISABLED
                                    } else if active {
                                        TEXT
                                    } else {
                                        TEXT_2
                                    },
                                )
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .truncate(),
                            ),
                    );
                }
                for _ in chunk.len()..3 {
                    row = row.child(div().flex_1().min_w(px(0.0)));
                }
                option_rows.push(row.into_any_element());
            }

            let is_recording = self.recording_key_slot == Some(selected_slot);

            panel()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(508.0))
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .w_full()
                        .h(px(34.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(if with_mode_switch {
                            mode_sw.unwrap().into_any_element()
                        } else {
                            section_heading(i18n::tr(lang, "buttons.remap_title"))
                                .into_any_element()
                        })
                        .child(
                            div()
                                .id("btn-remap-reset-all")
                                .h(px(28.0))
                                .px(px(10.0))
                                .rounded(px(7.0))
                                .border_1()
                                .border_color(HAIRLINE)
                                .cursor_pointer()
                                .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(5.0))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.pending_left_click_warn = None;
                                    this.recording_key_slot = None;
                                    this.pending_reset_buttons_confirm = Some(dev_id_reset.clone());
                                    cx.notify();
                                }))
                                .child(icon("icons/reset.svg", 12.5, TEXT_2))
                                .child(
                                    label(i18n::tr(lang, "buttons.remap_reset_all"), 12.0, TEXT_2)
                                        .font_weight(FontWeight::MEDIUM),
                                ),
                        ),
                )
                .child(div().w_full().flex().flex_col().gap(px(6.0)).children(slot_rows))
                .child(divider())
                .child(
                    div()
                        .w_full()
                        .min_h(px(176.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            segmented_spring("spring-remap-cat", Some(active_cat), 4, cat_pills)
                                .w_full(),
                        )
                        .child(div().w_full().flex().flex_col().gap(px(6.0)).children(option_rows))
                        .when(active_cat == 3, |d| {
                            d.child(
                                div()
                                    .id("remap-record-key")
                                    .w_full()
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(if is_recording { ACCENT.alpha(0.18) } else { WELL })
                                    .border_1()
                                    .border_color(if is_recording {
                                        ACCENT
                                    } else {
                                        HAIRLINE_STRONG
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.bg(HOVER))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if this.recording_key_slot == Some(selected_slot) {
                                            this.recording_key_slot = None;
                                        } else {
                                            this.recording_key_slot = Some(selected_slot);
                                            window.focus(&this.focus_handle, cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(
                                        label(
                                            if is_recording {
                                                i18n::tr(lang, "buttons.remap_recording")
                                            } else {
                                                i18n::tr(lang, "buttons.remap_record_key")
                                            },
                                            12.0,
                                            if is_recording { ACCENT } else { TEXT_2 },
                                        )
                                        .font_weight(FontWeight::MEDIUM),
                                    ),
                            )
                        }),
                )
        };

        let btn_rev = |delay: u64| self.nav_reveal(delay);

        if split_three_pane {
            // Fullscreen 3-Pane Buttons Studio: 3D Mouse | 6-Button Remapper | Live Switch Tester.
            div()
                .w_full()
                .flex()
                .items_stretch()
                .gap(px(18.0))
                .child(reveal(("btn-left-in", epoch), btn_rev(0), left_showcase))
                .child(reveal(
                    ("btn-remap-in", epoch),
                    btn_rev(20),
                    build_remap_panel(false, None),
                ))
                .child(reveal(
                    ("btn-tester-in", epoch),
                    btn_rev(40),
                    build_tester_panel(false, None),
                ))
                .into_any_element()
        } else {
            let right_panel = if self.buttons_mode == ButtonsMode::Tester {
                build_tester_panel(true, Some(mode_switch))
            } else {
                build_remap_panel(true, Some(mode_switch))
            };
            div()
                .w_full()
                .flex()
                .items_stretch()
                .gap(px(16.0))
                .child(reveal(("btn-left-in", epoch), btn_rev(0), left_showcase))
                .child(reveal(("btn-right-in", epoch), btn_rev(25), right_panel))
                .into_any_element()
        }
    }

    // ── Screen 3: Settings (Clean App-Wide macOS Inset-Grouped Page, Zero Clipping) ──

    fn settings_screen(
        &self,
        window: &Window,
        snap: &Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lang = &snap.settings.language;
        let left = div()
            .min_w(px(0.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .id("settings-back")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .hover(|s| s.bg(HOVER))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)))
                    .child(icon("icons/chevron-left.svg", 15.0, TEXT_2))
                    .child(
                        label(i18n::tr(lang, "nav.back"), 13.0, TEXT_2)
                            .font_weight(FontWeight::MEDIUM),
                    ),
            )
            .child(vdivider(16.0))
            .child(
                label(i18n::tr(lang, "settings.title"), 14.5, TEXT)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .into_any_element();

        let bar = self.unified_bar(window, snap, left, None, div().into_any_element(), cx);

        let s = &snap.settings;
        let epoch = self.nav_epoch;
        let tray_noun = if cfg!(target_os = "macos") {
            i18n::tr(lang, "settings.tray_macos")
        } else {
            i18n::tr(lang, "settings.tray_other")
        };

        let locales = i18n::available_locales();
        let active_locale_idx = locales
            .iter()
            .position(|m| m.code.eq_ignore_ascii_case(&s.language))
            .or(Some(0));
        let locale_pills: Vec<AnyElement> = locales
            .iter()
            .enumerate()
            .map(|(ix, meta)| {
                let code = meta.code.clone();
                let is_active = active_locale_idx == Some(ix);
                segment(("set-lang", ix), meta.name.clone(), is_active, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let c = code.clone();
                        this.core.update(cx, |core, cx| core.set_language(c, cx));
                    }))
                    .into_any_element()
            })
            .collect();
        let locale_pill_w = ((locales.len().max(2) as f32) * 96.0).clamp(184.0, 340.0);

        // 1. General
        let general_group = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .child(section_heading(i18n::tr(lang, "settings.general"))),
            )
            .child(
                panel()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        label(i18n::tr(lang, "settings.language"), 13.0, TEXT)
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(label(
                                        i18n::tr(lang, "settings.language_desc"),
                                        12.0,
                                        TEXT_3,
                                    ))
                                    .child(
                                        div()
                                            .mt(px(6.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .id("set-open-locales")
                                                    .h(px(28.0))
                                                    .px(px(10.0))
                                                    .rounded(px(7.0))
                                                    .border_1()
                                                    .border_color(HAIRLINE)
                                                    .cursor_pointer()
                                                    .hover(|s| {
                                                        s.bg(HOVER).border_color(HAIRLINE_STRONG)
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.0))
                                                    .on_click(|_, _, _| open_locales_folder())
                                                    .child(icon("icons/folder.svg", 12.5, TEXT_2))
                                                    .child(
                                                        label(
                                                            i18n::tr(
                                                                lang,
                                                                "settings.open_locales_folder",
                                                            ),
                                                            12.0,
                                                            TEXT_2,
                                                        )
                                                        .font_weight(FontWeight::MEDIUM),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id("set-reload-locales")
                                                    .h(px(28.0))
                                                    .px(px(10.0))
                                                    .rounded(px(7.0))
                                                    .border_1()
                                                    .border_color(HAIRLINE)
                                                    .cursor_pointer()
                                                    .hover(|s| {
                                                        s.bg(HOVER).border_color(HAIRLINE_STRONG)
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.0))
                                                    .on_click(cx.listener(|_, _, _, cx| {
                                                        i18n::reload();
                                                        cx.notify();
                                                    }))
                                                    .child(icon("icons/refresh.svg", 12.5, TEXT_2))
                                                    .child(
                                                        label(
                                                            i18n::tr(
                                                                lang,
                                                                "settings.reload_locales",
                                                            ),
                                                            12.0,
                                                            TEXT_2,
                                                        )
                                                        .font_weight(FontWeight::MEDIUM),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(locale_pill_w))
                                    .flex_none()
                                    .child(segmented_spring(
                                        "set-lang-pill",
                                        active_locale_idx,
                                        locales.len().max(1),
                                        locale_pills,
                                    )),
                            ),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-launch-login",
                            i18n::tr(lang, "settings.launch_at_login"),
                            Some(i18n::tr(lang, "settings.launch_at_login_desc").into()),
                            s.launch_at_login,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core
                                .update(cx, |core, cx| core.toggle_launch_at_login(cx));
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-start-hidden",
                            i18n::tr(lang, "settings.start_hidden"),
                            Some(
                                if s.launch_at_login {
                                    i18n::tr_fmt(
                                        lang,
                                        "settings.start_hidden_desc",
                                        &[("tray", &tray_noun)],
                                    )
                                } else {
                                    i18n::tr(lang, "settings.start_hidden_requires")
                                }
                                .into(),
                            ),
                            s.start_minimized && s.launch_at_login,
                            s.launch_at_login,
                        )
                        .when(s.launch_at_login, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| {
                                this.core
                                    .update(cx, |core, cx| core.toggle_start_minimized(cx));
                            }))
                        }),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-run-bg",
                            i18n::tr(lang, "settings.keep_running"),
                            Some(
                                i18n::tr_fmt(
                                    lang,
                                    "settings.keep_running_desc",
                                    &[("tray", &tray_noun)],
                                )
                                .into(),
                            ),
                            s.run_in_background,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core
                                .update(cx, |core, cx| core.toggle_run_in_background(cx));
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-3d-models",
                            i18n::tr(lang, "settings.models_3d"),
                            Some(i18n::tr(lang, "settings.models_3d_desc").into()),
                            s.show_3d_models,
                            true,
                        )
                        .rounded_b(px(PANEL_INNER_RADIUS))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core
                                .update(cx, |core, cx| core.toggle_show_3d_models(cx));
                        })),
                    ),
            );

        // 2. Notifications
        let notifications_group = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(i18n::tr(lang, "settings.notifications")))
                    .child(
                        div()
                            .id("set-test-notify")
                            .h(px(28.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(HAIRLINE)
                            .cursor_pointer()
                            .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.send_test_dpi_notification(cx);
                                });
                            }))
                            .child(icon("icons/bell.svg", 12.5, TEXT_2))
                            .child(
                                label(i18n::tr(lang, "settings.notifications_test"), 12.0, TEXT_2)
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    ),
            )
            .child(
                panel()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        toggle_row(
                            "set-low-bat",
                            i18n::tr(lang, "settings.low_battery_alerts"),
                            Some(i18n::tr(lang, "settings.low_battery_alerts_desc").into()),
                            s.low_battery_alert,
                            true,
                        )
                        .rounded_t(px(PANEL_INNER_RADIUS))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.low_battery_alert = !core.settings.low_battery_alert;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-charging-alert",
                            i18n::tr(lang, "settings.charging_status"),
                            Some(i18n::tr(lang, "settings.charging_status_desc").into()),
                            s.charging_alert,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.charging_alert = !core.settings.charging_alert;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-dpi-alert",
                            i18n::tr(lang, "settings.dpi_changes"),
                            Some(i18n::tr(lang, "settings.dpi_changes_desc").into()),
                            s.dpi_change_alert,
                            true,
                        )
                        .rounded_b(px(PANEL_INNER_RADIUS))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.dpi_change_alert = !core.settings.dpi_change_alert;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    ),
            );

        // 3. Updates
        let (update_text, update_color) = match &snap.update_status {
            UpdateStatus::Idle => (i18n::tr(lang, "settings.update_status_ready"), TEXT_3),
            UpdateStatus::Checking => (i18n::tr(lang, "settings.update_status_checking"), TEXT_2),
            UpdateStatus::UpToDate { .. } => {
                (i18n::tr(lang, "settings.update_status_up_to_date"), TEXT_2)
            }
            UpdateStatus::Available(r) => (
                i18n::tr_fmt(
                    lang,
                    "settings.update_status_available",
                    &[("version", &r.version)],
                ),
                ACCENT,
            ),
            UpdateStatus::Downloading { version } => (
                i18n::tr_fmt(
                    lang,
                    "settings.update_status_downloading",
                    &[("version", version)],
                ),
                ACCENT,
            ),
            UpdateStatus::InstalledRestarting { version } => (
                i18n::tr_fmt(
                    lang,
                    "settings.update_status_restarting",
                    &[("version", version)],
                ),
                TEXT_2,
            ),
            UpdateStatus::Error(err) => (err.clone(), CRITICAL),
        };
        let available = match &snap.update_status {
            UpdateStatus::Available(r) => Some(r.clone()),
            _ => None,
        };

        let updates_group = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    .child(section_heading(i18n::tr(lang, "settings.updates"))),
            )
            .child(
                panel()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        label(
                                            i18n::tr_fmt(
                                                lang,
                                                "settings.app_version",
                                                &[("version", CURRENT_VERSION)],
                                            ),
                                            13.5,
                                            TEXT,
                                        )
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(label(update_text, 12.0, update_color)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when_some(available, |d, rel| {
                                        let ver = rel.version.clone();
                                        d.child(
                                            button(
                                                "set-install-update",
                                                i18n::tr_fmt(
                                                    lang,
                                                    "settings.update_install",
                                                    &[("version", &ver)],
                                                ),
                                                ButtonKind::Primary,
                                            )
                                            .on_click(cx.listener(
                                                move |this, _, _, cx| {
                                                    let r = rel.clone();
                                                    this.core.update(cx, |core, cx| {
                                                        core.trigger_update_install(r, false, cx);
                                                    });
                                                },
                                            )),
                                        )
                                    })
                                    .child(
                                        button(
                                            "set-check-updates",
                                            i18n::tr(lang, "settings.update_check_now"),
                                            ButtonKind::Secondary,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.core.update(cx, |core, cx| {
                                                core.trigger_update_check(true, cx)
                                            });
                                        })),
                                    ),
                            ),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-auto-check",
                            i18n::tr(lang, "settings.auto_check_updates"),
                            Some(i18n::tr(lang, "settings.auto_check_updates_desc").into()),
                            s.auto_check_updates,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.auto_check_updates =
                                    !core.settings.auto_check_updates;
                                core.last_update_check = Instant::now();
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(divider())
                    .child({
                        let intervals = [1u32, 6, 24];
                        let active_idx = intervals
                            .iter()
                            .position(|&h| h == s.update_check_interval_hours)
                            .or(Some(1));
                        let enabled = s.auto_check_updates;
                        let seg_items: Vec<AnyElement> = intervals
                            .into_iter()
                            .map(|hrs| {
                                let active = s.update_check_interval_hours == hrs;
                                segment(
                                    ("set-update-interval", hrs as usize),
                                    i18n::tr_fmt(
                                        lang,
                                        "common.hours_short",
                                        &[("hours", &hrs.to_string())],
                                    ),
                                    active,
                                    enabled,
                                )
                                .when(enabled, |d| {
                                    d.on_click(cx.listener(move |this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.settings.update_check_interval_hours = hrs;
                                            core.save_settings();
                                            cx.notify();
                                        });
                                    }))
                                })
                                .into_any_element()
                            })
                            .collect();
                        div()
                            .px(px(16.0))
                            .py(px(10.5))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(18.0))
                            .when(!enabled, |d| d.cursor_not_allowed())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        label(
                                            i18n::tr(lang, "settings.check_interval"),
                                            13.0,
                                            if enabled { TEXT } else { TEXT_DISABLED },
                                        )
                                        .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(label(
                                        if enabled {
                                            i18n::tr(lang, "settings.check_interval_desc")
                                        } else {
                                            i18n::tr(lang, "settings.check_interval_requires")
                                        },
                                        12.0,
                                        if enabled { TEXT_3 } else { TEXT_DISABLED },
                                    )),
                            )
                            .child(
                                div()
                                    .w(px(168.0))
                                    .flex_none()
                                    .child(segmented_spring(
                                        "set-update-interval-pill",
                                        if enabled { active_idx } else { None },
                                        intervals.len(),
                                        seg_items,
                                    )),
                            )
                    })
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-auto-install",
                            i18n::tr(lang, "settings.auto_install_updates"),
                            Some(
                                if s.auto_check_updates {
                                    i18n::tr(lang, "settings.auto_install_updates_desc")
                                } else {
                                    i18n::tr(lang, "settings.check_interval_requires")
                                }
                                .into(),
                            ),
                            s.auto_check_updates && s.auto_install_updates,
                            s.auto_check_updates,
                        )
                        .rounded_b(px(PANEL_INNER_RADIUS))
                        .when(s.auto_check_updates, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.auto_install_updates =
                                        !core.settings.auto_install_updates;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }))
                        }),
                    ),
            );

        let tier = LayoutTier::from_viewport(window.viewport_size());
        let wide_settings = tier != LayoutTier::Compact;
        let animate = self.should_animate_nav();
        let set_rev = |delay: u64| {
            if !animate || epoch == 0 {
                Reveal::instant()
            } else {
                Reveal::new(delay, 200).offset(0.0, 6.0)
            }
        };

        let settings_content = if wide_settings {
            let max_w = if tier == LayoutTier::Stage { 1320.0 } else { 1160.0 };
            div()
                .w_full()
                .max_w(px(max_w))
                .mx_auto()
                .px(px(28.0))
                .pt(px(if tier == LayoutTier::Stage { 32.0 } else { 24.0 }))
                .pb(px(36.0))
                .flex()
                .items_start()
                .gap(px(22.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(18.0))
                        .child(reveal(("settings-general-in", epoch), set_rev(0), general_group)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(18.0))
                        .child(reveal(
                            ("settings-notify-in", epoch),
                            set_rev(25),
                            notifications_group,
                        ))
                        .child(reveal(
                            ("settings-updates-in", epoch),
                            set_rev(45),
                            updates_group,
                        )),
                )
        } else {
            div()
                .w_full()
                .max_w(px(780.0))
                .mx_auto()
                .px(px(28.0))
                .pt(px(20.0))
                .pb(px(36.0))
                .flex()
                .flex_col()
                .gap(px(18.0))
                .child(reveal(("settings-general-in", epoch), set_rev(0), general_group))
                .child(reveal(
                    ("settings-notify-in", epoch),
                    set_rev(25),
                    notifications_group,
                ))
                .child(reveal(
                    ("settings-updates-in", epoch),
                    set_rev(45),
                    updates_group,
                ))
        };

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("settings-scroll")
                            .track_scroll(&self.settings_scroll)
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .overflow_y_scroll()
                            .child(settings_content),
                    )
                    .child(vertical_scrollbar(self.settings_scroll.clone())),
            )
            .into_any_element()
    }
}

impl Render for GearAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = Snapshot::capture(self.core.read(cx));

        // If the mouse currently open in Studio was unplugged, return cleanly to
        // Devices and clear any transient modals, DPI text input, or drag state.
        if self.screen == Screen::Studio {
            let still_present = match &self.active_studio_device_id {
                Some(active_id) => snap.devices.iter().any(|d| &d.id == active_id),
                None => snap.selected.is_some(),
            };
            if !still_present {
                self.screen = Screen::Devices;
                self.active_studio_device_id = None;
                self.dpi_edit_text = None;
                self.dpi_edit_fresh = false;
                self.orbit_dragging = None;
                self.btn_test.reset();
                self.begin_nav(NavDir::Back, true);
            }
        }

        if let Some(dev) = &snap.selected {
            let stage_dpis: Vec<u32> = dev.settings.dpi_stages.iter().map(|st| st.x).collect();
            self.dpi_roll.sync(
                &dev.id,
                dev.settings.active_dpi(),
                &stage_dpis,
                dev.settings.lod_tenths_mm(dev.sensor),
            );
        }

        let body: AnyElement = match self.screen {
            Screen::Devices => self.devices_screen(window, &snap, cx),
            Screen::Studio => match &snap.selected {
                Some(dev) => self.studio_screen(window, &snap, dev, cx),
                None => self.devices_screen(window, &snap, cx),
            },
            Screen::Settings => self.settings_screen(window, &snap, cx),
        };

        let left_click_modal: Option<AnyElement> =
            self.pending_left_click_warn
                .clone()
                .map(|(w_dev, w_slot, w_bind)| {
                    let lang = &snap.settings.language;
                    let dialog = panel()
                        .id("warn-left-modal-card")
                        .w(px(410.0))
                        .p(px(22.0))
                        .border_color(WARNING.alpha(0.45))
                        .shadow(elevation())
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .size(px(34.0))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(WARNING.alpha(0.14))
                                        .border_1()
                                        .border_color(WARNING.alpha(0.45))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon("icons/alert.svg", 17.0, WARNING)),
                                )
                                .child(
                                    label(
                                        i18n::tr(lang, "buttons.warn_last_left_title"),
                                        14.0,
                                        TEXT,
                                    )
                                    .font_weight(FontWeight::SEMIBOLD),
                                ),
                        )
                        .child(label(
                            i18n::tr(lang, "buttons.warn_last_left_body"),
                            12.5,
                            TEXT_2,
                        ))
                        .child(
                            div()
                                .mt(px(4.0))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    button(
                                        "warn-left-cancel",
                                        i18n::tr(lang, "buttons.warn_cancel"),
                                        ButtonKind::Secondary,
                                    )
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pending_left_click_warn = None;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    div()
                                        .id("warn-left-confirm")
                                        .h(px(30.0))
                                        .px(px(12.0))
                                        .rounded(px(7.5))
                                        .bg(CRITICAL.alpha(0.18))
                                        .border_1()
                                        .border_color(CRITICAL.alpha(0.55))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(CRITICAL.alpha(0.28)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.pending_left_click_warn = None;
                                            this.send(
                                                DeviceCommand::SetButtonBinding {
                                                    device_id: w_dev.clone(),
                                                    slot: w_slot,
                                                    binding: w_bind,
                                                },
                                                cx,
                                            );
                                        }))
                                        .child(
                                            label(
                                                i18n::tr(lang, "buttons.warn_confirm"),
                                                12.5,
                                                CRITICAL,
                                            )
                                            .font_weight(FontWeight::SEMIBOLD),
                                        ),
                                ),
                        );

                    div()
                        .id("warn-left-modal-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(rgb(0x000000).alpha(0.58))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(px(24.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.pending_left_click_warn = None;
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(reveal(
                            "warn-left-modal-in",
                            Reveal::new(0, 240).offset(0.0, 10.0),
                            dialog,
                        ))
                        .into_any_element()
                });

        let reset_buttons_modal: Option<AnyElement> =
            self.pending_reset_buttons_confirm
                .clone()
                .map(|r_dev| {
                    let lang = &snap.settings.language;
                    let dialog = panel()
                        .id("reset-buttons-modal-card")
                        .w(px(400.0))
                        .p(px(22.0))
                        .border_color(HAIRLINE_STRONG)
                        .shadow(elevation())
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            label(
                                i18n::tr(lang, "buttons.reset_confirm_title"),
                                14.5,
                                TEXT,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(label(
                            i18n::tr(lang, "buttons.reset_confirm_body"),
                            12.5,
                            TEXT_2,
                        ))
                        .child(
                            div()
                                .mt(px(4.0))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    button(
                                        "reset-buttons-cancel",
                                        i18n::tr(lang, "buttons.warn_cancel"),
                                        ButtonKind::Secondary,
                                    )
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pending_reset_buttons_confirm = None;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    button(
                                        "reset-buttons-confirm",
                                        i18n::tr(lang, "buttons.reset_confirm_yes"),
                                        ButtonKind::Primary,
                                    )
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.pending_reset_buttons_confirm = None;
                                        for slot in ButtonSlot::ALL {
                                            this.send(
                                                DeviceCommand::SetButtonBinding {
                                                    device_id: r_dev.clone(),
                                                    slot,
                                                    binding: slot.default_binding(),
                                                },
                                                cx,
                                            );
                                        }
                                    })),
                                ),
                        );

                    div()
                        .id("reset-buttons-modal-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(rgb(0x000000).alpha(0.58))
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(px(24.0))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.pending_reset_buttons_confirm = None;
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(reveal(
                            "reset-buttons-modal-in",
                            Reveal::new(0, 180).offset(0.0, 8.0),
                            dialog,
                        ))
                        .into_any_element()
                });

        let floating_toasts: Vec<AnyElement> = self
            .update_banner(&snap, cx)
            .into_iter()
            .chain(self.hotplug_toast(&snap))
            .chain(self.error_banner(&snap, cx))
            .collect();
        let toast_overlay = (!floating_toasts.is_empty()).then(|| {
            div()
                .absolute()
                .bottom(px(18.0))
                .right(px(20.0))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(8.0))
                .children(floating_toasts)
                .into_any_element()
        });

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
                this.open_settings(cx);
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
            .bg(CANVAS)
            .flex()
            .flex_col()
            .child(body)
            .children(toast_overlay)
            .children(left_click_modal)
            .children(reset_buttons_modal)
            .children(self.kb_factory_reset_modal(&snap.settings.language, cx))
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
            let _ = cx.update(|cx| {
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
        println!("Connection:  {} (online={})", s.connection.label(), s.online);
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
                    if kb.supports_rgb_color { "RGB" } else { "Single-LED" },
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
        request_macos_notification_permission();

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
