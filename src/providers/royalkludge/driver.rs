//! Native USB-C HID driver for **Royal Kludge RK84** keyboards (SinoWealth `0x258A`).
//!
//! Protocol summary (`CDevRKKB::WriteDevice`):
//! - USB-C wired only; Bluetooth & 2.4G dongle do not expose the config interface.
//! - HID interface: `usage_page == 0x0001`, `usage == 0x0080` (65-byte Feature Report).
//! - Write-only: payload is split into 62-byte chunks wrapped in `[0x0A, total, index_1based, ..62B]`
//!   sent via `send_feature_report` with an 8 ms inter-packet delay.
//! - Because hardware has no `GetFeature` readback, GearApp persists the last applied state locally
//!   in `<config_dir>/rk84_state_<pid>.json`.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, KeyboardRgbState, KeyboardState,
    MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};
use crate::settings;

use super::protocol::{
    chunk_rk_payload, encode_rk_keymap_payload, encode_rk_lighting_payload,
    encode_rk_per_key_payload,
};
use super::{RK_VENDOR_ID, RkModelSpec, default_rk84_state, lookup_rk_model};

const RK_USAGE_PAGE: u16 = 0x0001;
const RK_USAGE: u16 = 0x0080;
const RK_PACKET_DELAY: Duration = Duration::from_millis(8);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedRkState {
    mode: u8,
    brightness: u8,
    speed: u8,
    color: (u8, u8, u8),
    dazzle: bool,
    sleep_code: u8,
    per_key_rgb: Vec<(u8, u8, u8)>,
    keymap: Vec<[u8; 4]>,
    fn_keymap: Vec<[u8; 4]>,
}

fn rk_state_path(pid: u16) -> Option<PathBuf> {
    let settings_file = settings::settings_path()?;
    let dir = settings_file.parent()?;
    Some(dir.join(format!("rk84_state_{pid:04x}.json")))
}

fn load_persisted_state(pid: u16, kb: &mut KeyboardState) {
    let Some(path) = rk_state_path(pid) else {
        return;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(saved) = serde_json::from_str::<PersistedRkState>(&raw) else {
        return;
    };
    kb.rgb.mode = saved.mode;
    kb.rgb.brightness = saved.brightness.min(5);
    kb.rgb.speed = saved.speed.clamp(1, 5);
    if kb.supports_rgb_color {
        kb.rgb.color = saved.color;
        kb.rgb.dazzle = saved.dazzle;
    }
    kb.rk_sleep_code = Some(saved.sleep_code.clamp(1, 5));
    if saved.per_key_rgb.len() == 128 {
        kb.per_key_rgb = saved.per_key_rgb;
    }
    if kb.supports_keymap && saved.keymap.len() == 128 {
        kb.keymap = saved.keymap;
    }
    if kb.supports_keymap && saved.fn_keymap.len() == 128 {
        kb.fn_keymap = saved.fn_keymap;
    }
}

fn save_persisted_state(pid: u16, kb: &KeyboardState) {
    let Some(path) = rk_state_path(pid) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let data = PersistedRkState {
        mode: kb.rgb.mode,
        brightness: kb.rgb.brightness,
        speed: kb.rgb.speed,
        color: kb.rgb.color,
        dazzle: kb.rgb.dazzle,
        sleep_code: kb.rk_sleep_code.unwrap_or(1),
        per_key_rgb: kb.per_key_rgb.clone(),
        keymap: kb.keymap.clone(),
        fn_keymap: kb.fn_keymap.clone(),
    };
    if let Ok(json) = serde_json::to_string_pretty(&data) {
        let _ = fs::write(path, json);
    }
}

pub struct RoyalKludgeKeyboardDriver {
    dev: HidDevice,
    spec: RkModelSpec,
    state: DeviceState,
}

impl RoyalKludgeKeyboardDriver {
    fn send_payload(&self, payload: &[u8]) -> Result<(), String> {
        let packets = chunk_rk_payload(payload);
        for pkt in &packets {
            self.dev
                .send_feature_report(pkt)
                .map_err(|e| format!("RK84 HID feature report failed: {e}"))?;
            thread::sleep(RK_PACKET_DELAY);
        }
        Ok(())
    }

    fn push_lighting(&self, kb: &KeyboardState) -> Result<(), String> {
        let sleep_code = kb.rk_sleep_code.unwrap_or(1);
        let payload = encode_rk_lighting_payload(kb.rgb, sleep_code, self.spec.rgb);
        self.send_payload(&payload)
    }

    fn push_per_key(&self, kb: &KeyboardState) -> Result<(), String> {
        let payload = encode_rk_per_key_payload(&kb.per_key_rgb, self.spec.rgb);
        self.send_payload(&payload)
    }

    fn push_keymap(&self, is_fn: bool, table: &[[u8; 4]]) -> Result<(), String> {
        if !self.spec.keymap {
            return Err("Keymap remapping is not supported on RK84 Single-LED firmware".into());
        }
        let payload = encode_rk_keymap_payload(is_fn, table);
        self.send_payload(&payload)
    }

    fn persist(&self) {
        if let Some(kb) = &self.state.keyboard {
            save_persisted_state(self.spec.pid, kb);
        }
    }

    fn set_rgb(&mut self, mut rgb: KeyboardRgbState) -> Result<(), String> {
        rgb.brightness = rgb.brightness.min(5);
        rgb.speed = rgb.speed.clamp(1, 5);
        if !self.spec.rgb {
            rgb.dazzle = false;
            rgb.color = (0xE2, 0xF0, 0xFF);
        }
        let mut next_kb = self
            .state
            .keyboard
            .clone()
            .ok_or_else(|| "Missing keyboard state".to_string())?;
        next_kb.rgb = rgb;
        self.push_lighting(&next_kb)?;
        if rgb.mode == 14 && rgb.brightness > 0 {
            self.push_per_key(&next_kb)?;
        }
        self.state.keyboard = Some(next_kb);
        self.persist();
        Ok(())
    }

    fn set_per_key_rgb(&mut self, colors: Vec<(u8, (u8, u8, u8))>) -> Result<(), String> {
        let mut next_kb = self
            .state
            .keyboard
            .clone()
            .ok_or_else(|| "Missing keyboard state".to_string())?;
        for (slot, col) in colors {
            if let Some(dst) = next_kb.per_key_rgb.get_mut(slot as usize) {
                *dst = if self.spec.rgb {
                    col
                } else if (col.0 | col.1 | col.2) != 0 {
                    (0xFF, 0xFF, 0xFF)
                } else {
                    (0, 0, 0)
                };
            }
        }
        if next_kb.rgb.mode != 14 || next_kb.rgb.brightness == 0 {
            next_kb.rgb.mode = 14;
            if next_kb.rgb.brightness == 0 {
                next_kb.rgb.brightness = 4;
            }
            self.push_lighting(&next_kb)?;
        }
        self.push_per_key(&next_kb)?;
        self.state.keyboard = Some(next_kb);
        self.persist();
        Ok(())
    }

    fn set_rk_sleep(&mut self, sleep_code: u8) -> Result<(), String> {
        let mut next_kb = self
            .state
            .keyboard
            .clone()
            .ok_or_else(|| "Missing keyboard state".to_string())?;
        next_kb.rk_sleep_code = Some(sleep_code.clamp(1, 5));
        self.push_lighting(&next_kb)?;
        self.state.keyboard = Some(next_kb);
        self.persist();
        Ok(())
    }

    fn set_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let mut next_kb = self
            .state
            .keyboard
            .clone()
            .ok_or_else(|| "Missing keyboard state".to_string())?;
        if let Some(slot) = next_kb.keymap.get_mut(matrix_index as usize) {
            *slot = entry;
        }
        self.push_keymap(false, &next_kb.keymap)?;
        self.state.keyboard = Some(next_kb);
        self.persist();
        Ok(())
    }

    fn set_fn_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let mut next_kb = self
            .state
            .keyboard
            .clone()
            .ok_or_else(|| "Missing keyboard state".to_string())?;
        if let Some(slot) = next_kb.fn_keymap.get_mut(matrix_index as usize) {
            *slot = entry;
        }
        self.push_keymap(true, &next_kb.fn_keymap)?;
        self.state.keyboard = Some(next_kb);
        self.persist();
        Ok(())
    }

    fn factory_reset(&mut self) -> Result<(), String> {
        let fresh = default_rk84_state(self.spec.pid);
        self.push_lighting(&fresh)?;
        if self.spec.keymap {
            self.push_keymap(false, &fresh.keymap)?;
            self.push_keymap(true, &fresh.fn_keymap)?;
        }
        self.state.keyboard = Some(fresh);
        self.persist();
        Ok(())
    }
}

pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<Box<dyn DeviceDriver>> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut seen_pids: HashSet<u16> = HashSet::new();
    let mut opened_vid_pids: Vec<(u16, u16)> = Vec::new();

    for info in api.device_list() {
        if info.vendor_id() != RK_VENDOR_ID {
            continue;
        }
        let pid = info.product_id();
        let Some(spec) = lookup_rk_model(pid) else {
            continue;
        };
        if info.usage_page() != RK_USAGE_PAGE || info.usage() != RK_USAGE {
            continue;
        }
        let path_str = info.path().to_string_lossy().into_owned();
        if !seen_paths.insert(path_str) || seen_pids.contains(&pid) {
            continue;
        }

        match api.open_path(info.path()) {
            Ok(dev) => {
                seen_pids.insert(pid);
                opened_vid_pids.push((RK_VENDOR_ID, pid));
                let mut kb = default_rk84_state(pid);
                load_persisted_state(pid, &mut kb);
                let serial = info
                    .serial_number()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|| format!("RK84-{pid:04X}"));
                let state = DeviceState {
                    id: format!("rk-{:04x}-{:04x}", RK_VENDOR_ID, pid),
                    name: spec.name.to_string(),
                    product_name: info
                        .product_string()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(spec.product_label)
                        .to_string(),
                    vendor_id: RK_VENDOR_ID,
                    product_id: pid,
                    protocol: "Royal Kludge HID",
                    category: DeviceCategory::Keyboard,
                    sensor: SensorKind::Paw3950,
                    cid_mid: None,
                    connection: ConnectionKind::Wired1K,
                    online: true,
                    battery: None,
                    charging: false,
                    voltage_mv: None,
                    firmware: "USB-C HID".to_string(),
                    dongle_firmware: None,
                    serial,
                    has_dpi_led: false,
                    has_long_range: false,
                    is_demo: false,
                    settings: MouseSettings::default(),
                    keyboard: Some(kb),
                    last_synced_label: "USB-C Ready".to_string(),
                };
                drivers.push(Box::new(RoyalKludgeKeyboardDriver { dev, spec, state }));
            }
            Err(err) => {
                let reason = err.to_string();
                let is_perm = is_permission_error(&reason);
                if !blocked
                    .iter()
                    .any(|b| b.vendor_id == RK_VENDOR_ID && b.product_id == pid)
                {
                    blocked.push(BlockedDevice {
                        product_name: spec.name.to_string(),
                        vendor_id: RK_VENDOR_ID,
                        product_id: pid,
                        protocol: "Royal Kludge HID",
                        reason,
                        is_permission_error: is_perm,
                    });
                }
            }
        }
    }

    retain_unopened_blocked(&mut blocked, &opened_vid_pids);

    DiscoveryResult { drivers, blocked }
}

impl DeviceDriver for RoyalKludgeKeyboardDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn supports_passive_open_sync(&self) -> bool {
        false
    }

    fn poll_status(&mut self) -> Result<(), String> {
        // SinoWealth RK84 protocol is write-only; keep connection alive without unsolicited writes.
        Ok(())
    }

    fn poll_events(&mut self, _timeout_ms: i32) -> Vec<HardwareEvent> {
        Vec::new()
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        // Write-only protocol: re-apply cached local lighting state so hardware matches UI.
        if let Some(kb) = self.state.keyboard.clone() {
            self.push_lighting(&kb)?;
            if kb.rgb.mode == 14 && kb.rgb.brightness > 0 {
                self.push_per_key(&kb)?;
            }
        }
        Ok(())
    }

    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String> {
        match cmd {
            DeviceCommand::KbSetRgb { rgb, .. } => {
                self.set_rgb(rgb)
                    .map_err(|e| format!("RGB update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetPerKeyRgb { colors, .. } => {
                self.set_per_key_rgb(colors)
                    .map_err(|e| format!("Per-key LED update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetRkSleep { sleep_code, .. } => {
                self.set_rk_sleep(sleep_code)
                    .map_err(|e| format!("Sleep timer update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.set_key_binding(matrix_index, entry)
                    .map_err(|e| format!("Key remap failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetFnKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.set_fn_key_binding(matrix_index, entry)
                    .map_err(|e| format!("Fn key remap failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbFactoryReset { .. } => {
                self.factory_reset()
                    .map_err(|e| format!("Factory reset failed: {e}"))?;
                Ok(CommandOutcome::dirty_with_notice("Factory reset complete"))
            }
            _ => Ok(CommandOutcome::unchanged()),
        }
    }
}
