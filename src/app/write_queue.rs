//! Debounced coalescing HID write queue, optimistic local state projection,
//! and anti-snapback snapshot reconciliation.
//!
//! Pure GPUI-free module: depends only on `crate::device` and `crate::providers`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::device::keyboard::stale_socd_partners;
use crate::device::layout::default_slot_entry;
use crate::device::{ButtonSlot, DeviceCommand, DeviceState};
use crate::providers::akko::apply_yc3121_preset_to_keys;
use crate::providers::default_keyboard_state;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WriteKey {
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
    KbAulaExtras(String),
    KbAulaDebounce(String),
    KbLowLatency(String),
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
    pub fn device_id(&self) -> &str {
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
            | Self::KbAulaExtras(id)
            | Self::KbAulaDebounce(id)
            | Self::KbLowLatency(id)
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

    pub fn is_dpi_or_profile(&self) -> bool {
        matches!(
            self,
            Self::ActiveDpiStage(_) | Self::StageDpi(_, _) | Self::Profile(_)
        )
    }
}

pub fn write_key_for(cmd: &DeviceCommand) -> Option<WriteKey> {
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
        DeviceCommand::KbSetAulaExtras { device_id, .. } => {
            Some(WriteKey::KbAulaExtras(device_id.clone()))
        }
        DeviceCommand::KbSetAulaDebounce { device_id, .. } => {
            Some(WriteKey::KbAulaDebounce(device_id.clone()))
        }
        DeviceCommand::KbSetLowLatency { device_id, .. } => {
            Some(WriteKey::KbLowLatency(device_id.clone()))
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
        | DeviceCommand::KbSetMagnetismReport { .. }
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

pub fn apply_command_to_devices(devices: &mut [DeviceState], cmd: &DeviceCommand) {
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
                    k.release_um10 = v;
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
                if a != b {
                    for p in stale_socd_partners(kb, &[a, b]) {
                        kb.keys[p].mode = 0;
                        kb.keys[p].socd_partner = 0xFF;
                    }
                    kb.keys[a].mode = if *enabled { 7 } else { 0 };
                    kb.keys[a].socd_partner = if *enabled { *key_b } else { 0xFF };
                    kb.keys[b].mode = if *enabled { 7 } else { 0 };
                    kb.keys[b].socd_partner = if *enabled { *key_a } else { 0xFF };
                }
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
                kb.rgb.mode = kb.per_key_rgb_mode().unwrap_or(14);
                if kb.rgb.brightness == 0 {
                    kb.rgb.brightness = if kb.proto.is_sinowealth_bidir() {
                        kb.max_brightness
                    } else {
                        kb.max_brightness.clamp(1, 4)
                    };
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
        DeviceCommand::KbSetAulaExtras {
            device_id,
            knob_mode,
            side_bar_mode,
        } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                if kb.layout.has_knob() || kb.aula_knob_mode.is_some() {
                    kb.aula_knob_mode = Some((*knob_mode).min(1));
                }
                if kb.aula_side_bar_mode.is_some() {
                    kb.aula_side_bar_mode = Some((*side_bar_mode).min(3));
                }
            }
        }
        DeviceCommand::KbSetAulaDebounce { device_id, level } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                kb.aula_debounce_level = Some((*level).min(4));
            }
        }
        DeviceCommand::KbSetLowLatency { device_id, enabled } => {
            if let Some(d) = devices.iter_mut().find(|d| &d.id == device_id)
                && let Some(kb) = &mut d.keyboard
            {
                kb.mchose_low_latency = Some(*enabled);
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
                kb.win_key_lock = if kb.proto.is_mchose() && *mac_mode {
                    false
                } else {
                    *win_lock
                };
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
                apply_yc3121_preset_to_keys(kb, p);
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
                for p in stale_socd_partners(kb, &[idx]) {
                    kb.keys[p].mode = 0;
                    kb.keys[p].socd_partner = 0xFF;
                }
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
                for p in stale_socd_partners(kb, &[idx]) {
                    kb.keys[p].mode = 0;
                    kb.keys[p].socd_partner = 0xFF;
                }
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
                for p in stale_socd_partners(kb, &[idx]) {
                    kb.keys[p].mode = 0;
                    kb.keys[p].socd_partner = 0xFF;
                }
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
                let prev_mode = kb.keys[idx].mode;
                if prev_mode == 7 {
                    for p in stale_socd_partners(kb, &[idx]) {
                        kb.keys[p].mode = 0;
                        kb.keys[p].socd_partner = 0xFF;
                    }
                }
                kb.keys[idx].mode = 0;
                kb.keys[idx].socd_partner = 0xFF;
                if matches!(prev_mode, 2 | 3 | 4 | 5) {
                    let def = default_slot_entry(kb, idx as u8);
                    if def != [0; 4] {
                        kb.sub_keymaps[0][idx] = def;
                        kb.keymap[idx] = def;
                    }
                }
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
                && (d.is_demo || !kb.proto.is_sinowealth_bidir())
            {
                // For live Sinowealth boards (AULA / MCHOSE), wait for the backend's
                // post-reset hardware sync instead of overwriting model-specific Fn
                // bindings with a coarse `(layout, proto)` default.
                *kb = default_keyboard_state(
                    kb.layout,
                    kb.proto,
                    kb.firmware_device_id,
                    kb.is_dongle,
                );
            }
        }
        DeviceCommand::KbCalibrateStart { .. }
        | DeviceCommand::KbSetMagnetismReport { .. }
        | DeviceCommand::RefreshDevice { .. }
        | DeviceCommand::SyncDeviceOnOpen { .. }
        | DeviceCommand::RescanAll => {}
    }
}

pub fn command_matches_devices(devices: &[DeviceState], cmd: &DeviceCommand) -> bool {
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
        DeviceCommand::KbSetAulaExtras {
            device_id,
            knob_mode,
            side_bar_mode,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                let knob_ok = if kb.layout.has_knob() || kb.aula_knob_mode.is_some() {
                    kb.aula_knob_mode == Some((*knob_mode).min(1))
                } else {
                    true
                };
                let bar_ok = if kb.aula_side_bar_mode.is_some() {
                    kb.aula_side_bar_mode == Some((*side_bar_mode).min(3))
                } else {
                    true
                };
                knob_ok && bar_ok
            }),
        DeviceCommand::KbSetAulaDebounce { device_id, level } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.aula_debounce_level == Some((*level).min(4))),
        DeviceCommand::KbSetLowLatency { device_id, enabled } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| kb.mchose_low_latency == Some(*enabled)),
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
                let want_wl = if kb.proto.is_mchose() && *mac_mode {
                    false
                } else {
                    *win_lock
                };
                kb.win_key_lock == want_wl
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
            entry,
        } => devices
            .iter()
            .find(|d| &d.id == device_id)
            .and_then(|d| d.keyboard.as_ref())
            .is_some_and(|kb| {
                let idx = *matrix_index as usize;
                kb.keys
                    .get(idx)
                    .is_some_and(|k| k.mode == if *hold_mode { 4 } else { 5 })
                    && kb.sub_keymaps[0].get(idx) == Some(entry)
            }),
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
        | DeviceCommand::KbSetMagnetismReport { .. }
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
pub struct WriteQueue {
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
    pub fn enqueue(&mut self, cmd: DeviceCommand, now: Instant) -> Vec<DeviceCommand> {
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

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Pop all debounced writes whose timer has elapsed and arm their anti-snapback shield.
    pub fn flush_due(&mut self, now: Instant) -> Vec<DeviceCommand> {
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
    pub fn flush_all(&mut self, now: Instant) -> Vec<DeviceCommand> {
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
    pub fn protect_snapshot(&mut self, devices: &mut [DeviceState], now: Instant) {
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

    pub fn has_dpi_or_profile_activity(&self, device_id: &str) -> bool {
        self.pending
            .keys()
            .chain(self.in_flight.keys())
            .any(|k| k.device_id() == device_id && k.is_dpi_or_profile())
    }

    pub fn clear_in_flight(&mut self) {
        self.in_flight.clear();
    }

    /// Drop any queued or in-flight writes belonging to an unplugged device so
    /// stale commands cannot fire errors or outlive a hot-plug disconnect.
    pub fn purge_device(&mut self, device_id: &str) {
        self.pending.retain(|k, _| k.device_id() != device_id);
        self.in_flight.retain(|k, _| k.device_id() != device_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::demo_devices;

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
