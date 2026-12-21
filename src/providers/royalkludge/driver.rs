//! Native USB-C HID driver for **Royal Kludge RK84** keyboards (SinoWealth `0x258A`).
//!
//! Protocol summary (`CDevRKKB::WriteDevice`):
//! - USB-C wired only; Bluetooth & 2.4G dongle do not expose the config interface.
//! - HID interface: SinoWealth Interface 1 (`MI_01`) exposes multiple Top-Level Collections on
//!   Windows/macOS (`0xFF00:*`, `0x0001:0x0080`, `0x000C:0x0001`, etc.); Feature Report `0x0A`
//!   (65 bytes) is routed to the collection that accepts it (vendor `0xFF00+` / descriptor-matched
//!   first, with automatic fallback across openable collections on `ERROR_INVALID_FUNCTION`).
//! - Write-only: payload is split into 62-byte chunks wrapped in `[0x0A, total, index_1based, ..62B]`
//!   sent via `send_feature_report` with an 8 ms inter-packet delay.
//! - Because hardware has no `GetFeature` readback, GearApp persists the last applied state locally
//!   in `<config_dir>/rk84_state_<pid>.json`.

use std::collections::{HashMap, HashSet};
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
    RK_REPORT_ID, chunk_rk_payload, encode_rk_keymap_payload, encode_rk_lighting_payload,
    encode_rk_per_key_payload,
};
use super::{RK_VENDOR_ID, RkModelSpec, default_rk84_state, lookup_rk_model};

const RK_SYSCTL_USAGE_PAGE: u16 = 0x0001;
const RK_SYSCTL_USAGE: u16 = 0x0080;
const RK_PACKET_DELAY: Duration = Duration::from_millis(8);

/// Parse a USB HID Report Descriptor and return `true` if it declares a Feature
/// item (`0xB0`) under `Report ID == target_id`.
fn descriptor_has_feature_report_id(desc: &[u8], target_id: u8) -> bool {
    let mut i = 0usize;
    let mut cur_report_id: Option<u8> = None;
    while i < desc.len() {
        let prefix = desc[i];
        i += 1;
        // Long item: 0xFE <data_len> <long_tag> <data...>
        if prefix == 0xFE {
            if i + 1 >= desc.len() {
                break;
            }
            let len = desc[i] as usize;
            i = i.saturating_add(2 + len);
            continue;
        }
        let size_code = prefix & 0x03;
        let data_len = match size_code {
            0 => 0usize,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        if i + data_len > desc.len() {
            break;
        }
        let item_type = (prefix >> 2) & 0x03; // 0=Main, 1=Global, 2=Local
        let item_tag = (prefix >> 4) & 0x0F;
        match (item_type, item_tag) {
            // Global: Report ID (tag 8 -> 0x85)
            (1, 8) if data_len >= 1 => {
                cur_report_id = Some(desc[i]);
            }
            // Main: Feature (tag 11 -> 0xB0..0xB3)
            (0, 11) if cur_report_id == Some(target_id) => {
                return true;
            }
            _ => {}
        }
        i += data_len;
    }
    false
}

/// Return the known Windows `&ColXX` suffix that owns Feature Report `0x0A`
/// (verified from Rangoli `hid-col.json`: `258A:0057` -> `&Col06`, other RK84 -> `&Col05`).
fn expected_windows_col(pid: u16) -> &'static str {
    if pid == 0x0057 { "&col06" } else { "&col05" }
}

/// Rank candidate HID collections for sending SinoWealth `0x0A` Feature Reports.
/// Lower value = higher priority.
fn rk_candidate_priority(
    pid: u16,
    path: &str,
    interface_number: i32,
    usage_page: u16,
    usage: u16,
    has_feature_0a: bool,
) -> (u8, u8, u8) {
    let win_col_match = path
        .to_ascii_lowercase()
        .contains(expected_windows_col(pid));
    let win_rank = u8::from(!win_col_match);
    let desc_rank = u8::from(!has_feature_0a);
    let collection_rank = if usage_page >= 0xFF00 && interface_number != 0 {
        0
    } else if usage_page >= 0xFF00 {
        1
    } else if usage_page == RK_SYSCTL_USAGE_PAGE && usage == RK_SYSCTL_USAGE && interface_number != 0
    {
        2
    } else if usage_page == 0x000C && interface_number != 0 {
        3
    } else if interface_number == 1 || interface_number < 0 {
        4
    } else {
        5
    };
    (win_rank, desc_rank, collection_rank)
}

fn is_boot_keyboard_collection(interface_number: i32, usage_page: u16, usage: u16) -> bool {
    interface_number == 0 && usage_page == 0x0001 && usage == 0x0006
}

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

struct RkHidHandle {
    dev: HidDevice,
    interface_number: i32,
    usage_page: u16,
    usage: u16,
    priority: (u8, u8, u8),
}

pub struct RoyalKludgeKeyboardDriver {
    handles: Vec<RkHidHandle>,
    active_idx: usize,
    spec: RkModelSpec,
    state: DeviceState,
}

impl RoyalKludgeKeyboardDriver {
    fn send_payload(&mut self, payload: &[u8]) -> Result<(), String> {
        let packets = chunk_rk_payload(payload);
        let Some((first_pkt, rest_pkts)) = packets.split_first() else {
            return Ok(());
        };

        // Try active handle first; on failure (e.g. Windows ERROR_INVALID_FUNCTION on a
        // non-feature TLC like 0x0001:0x0080), fail over across remaining opened collections
        // and pin the first one that accepts Report ID 0x0A.
        let mut order: Vec<usize> = Vec::with_capacity(self.handles.len());
        if self.active_idx < self.handles.len() {
            order.push(self.active_idx);
        }
        for idx in 0..self.handles.len() {
            if idx != self.active_idx {
                order.push(idx);
            }
        }

        let mut errors: Vec<String> = Vec::new();
        let mut chosen_idx: Option<usize> = None;
        for idx in order {
            let h = &self.handles[idx];
            match h.dev.send_feature_report(first_pkt) {
                Ok(()) => {
                    chosen_idx = Some(idx);
                    thread::sleep(RK_PACKET_DELAY);
                    break;
                }
                Err(e) => {
                    errors.push(format!(
                        "[if={} {:04X}:{:04X}] {e}",
                        h.interface_number, h.usage_page, h.usage
                    ));
                }
            }
        }

        let Some(working_idx) = chosen_idx else {
            return Err(format!(
                "RK84 HID feature report failed: {}",
                errors.join("; ")
            ));
        };
        self.active_idx = working_idx;

        let h = &self.handles[working_idx];
        for pkt in rest_pkts {
            h.dev
                .send_feature_report(pkt)
                .map_err(|e| format!("RK84 HID feature report failed: {e}"))?;
            thread::sleep(RK_PACKET_DELAY);
        }
        Ok(())
    }

    fn push_lighting(&mut self, kb: &KeyboardState) -> Result<(), String> {
        let sleep_code = kb.rk_sleep_code.unwrap_or(1);
        let payload = encode_rk_lighting_payload(kb.rgb, sleep_code, self.spec.rgb);
        self.send_payload(&payload)
    }

    fn push_per_key(&mut self, kb: &KeyboardState) -> Result<(), String> {
        let payload = encode_rk_per_key_payload(&kb.per_key_rgb, self.spec.rgb);
        self.send_payload(&payload)
    }

    fn push_keymap(&mut self, is_fn: bool, table: &[[u8; 4]]) -> Result<(), String> {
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
    let mut opened_vid_pids: Vec<(u16, u16)> = Vec::new();

    struct PendingRkDevice {
        spec: RkModelSpec,
        product_name: Option<String>,
        serial: Option<String>,
        handles: Vec<RkHidHandle>,
    }

    let mut grouped: HashMap<u16, PendingRkDevice> = HashMap::new();
    let mut pid_order: Vec<u16> = Vec::new();

    // First pass: check whether each PID exposes non-boot collections (e.g. MI_01)
    // so we avoid opening the OS boot keyboard (MI_00 0x0001:0x0006) unnecessarily.
    let mut has_non_boot: HashMap<u16, bool> = HashMap::new();
    for info in api.device_list() {
        if info.vendor_id() != RK_VENDOR_ID {
            continue;
        }
        let pid = info.product_id();
        if lookup_rk_model(pid).is_none() {
            continue;
        }
        if !is_boot_keyboard_collection(info.interface_number(), info.usage_page(), info.usage()) {
            has_non_boot.insert(pid, true);
        }
    }

    for info in api.device_list() {
        if info.vendor_id() != RK_VENDOR_ID {
            continue;
        }
        let pid = info.product_id();
        let Some(spec) = lookup_rk_model(pid) else {
            continue;
        };
        if has_non_boot.get(&pid).copied().unwrap_or(false)
            && is_boot_keyboard_collection(info.interface_number(), info.usage_page(), info.usage())
        {
            continue;
        }
        let path_str = info.path().to_string_lossy().into_owned();
        if !seen_paths.insert(path_str.clone()) {
            continue;
        }

        match api.open_path(info.path()) {
            Ok(dev) => {
                let mut desc_buf = [0u8; 4096];
                let has_feature_0a = dev
                    .get_report_descriptor(&mut desc_buf)
                    .ok()
                    .is_some_and(|n| descriptor_has_feature_report_id(&desc_buf[..n], RK_REPORT_ID));
                let priority = rk_candidate_priority(
                    pid,
                    &path_str,
                    info.interface_number(),
                    info.usage_page(),
                    info.usage(),
                    has_feature_0a,
                );
                let entry = grouped.entry(pid).or_insert_with(|| {
                    pid_order.push(pid);
                    PendingRkDevice {
                        spec,
                        product_name: None,
                        serial: None,
                        handles: Vec::new(),
                    }
                });
                if entry.product_name.is_none() {
                    entry.product_name = info
                        .product_string()
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.to_string());
                }
                if entry.serial.is_none() {
                    entry.serial = info
                        .serial_number()
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.trim().to_string());
                }
                entry.handles.push(RkHidHandle {
                    dev,
                    interface_number: info.interface_number(),
                    usage_page: info.usage_page(),
                    usage: info.usage(),
                    priority,
                });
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

    for pid in pid_order {
        let Some(mut pending) = grouped.remove(&pid) else {
            continue;
        };
        if pending.handles.is_empty() {
            continue;
        }
        pending.handles.sort_by_key(|h| h.priority);
        opened_vid_pids.push((RK_VENDOR_ID, pid));

        let mut kb = default_rk84_state(pid);
        load_persisted_state(pid, &mut kb);
        let serial = pending.serial.unwrap_or_else(|| format!("RK84-{pid:04X}"));
        let product_name = pending
            .product_name
            .unwrap_or_else(|| pending.spec.product_label.to_string());
        let state = DeviceState {
            id: format!("rk-{:04x}-{:04x}", RK_VENDOR_ID, pid),
            name: pending.spec.name.to_string(),
            product_name,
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
        drivers.push(Box::new(RoyalKludgeKeyboardDriver {
            handles: pending.handles,
            active_idx: 0,
            spec: pending.spec,
            state,
        }));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_detects_feature_report_0a_and_ignores_input_only_collections() {
        // System Control collection (Report ID 0x02 Input only, no Feature 0x0A)
        let sys_ctl = [
            0x05, 0x01, // Usage Page (Generic Desktop)
            0x09, 0x80, // Usage (System Control)
            0xA1, 0x01, // Collection (Application)
            0x85, 0x02, // Report ID (2)
            0x75, 0x01, // Report Size (1)
            0x95, 0x03, // Report Count (3)
            0x81, 0x02, // Input (Data,Var,Abs)
            0xC0, // End Collection
        ];
        assert!(!descriptor_has_feature_report_id(&sys_ctl, RK_REPORT_ID));

        // Vendor config collection with Feature Report ID 0x0A (64 bytes)
        let vendor_cfg = [
            0x06, 0x00, 0xFF, // Usage Page (Vendor 0xFF00)
            0x09, 0x01, // Usage (0x01)
            0xA1, 0x01, // Collection (Application)
            0x85, 0x0A, // Report ID (0x0A)
            0x75, 0x08, // Report Size (8)
            0x95, 0x40, // Report Count (64)
            0xB1, 0x02, // Feature (Data,Var,Abs)
            0xC0, // End Collection
        ];
        assert!(descriptor_has_feature_report_id(&vendor_cfg, RK_REPORT_ID));
        assert!(!descriptor_has_feature_report_id(&vendor_cfg, 0x06));
    }

    #[test]
    fn rk_candidate_priority_prefers_windows_col_then_feature_0a_and_vendor_mi01() {
        let win_col06 = rk_candidate_priority(
            0x0057,
            r"\\?\hid#vid_258a&pid_0057&mi_01&col06#7&1234",
            1,
            0xFF00,
            0x0001,
            false,
        );
        let win_col05_other = rk_candidate_priority(
            0x00C8,
            r"\\?\hid#vid_258a&pid_00c8&mi_01&col05#7&1234",
            1,
            0xFF00,
            0x0001,
            false,
        );
        let vendor_matched = rk_candidate_priority(0x0057, "macos-path", 1, 0xFF00, 0x0001, true);
        let sysctl_matched = rk_candidate_priority(0x0057, "macos-path", 1, 0x0001, 0x0080, true);
        let vendor_unmatched =
            rk_candidate_priority(0x0057, "macos-path", 1, 0xFF00, 0x0001, false);
        let sysctl_unmatched =
            rk_candidate_priority(0x0057, "macos-path", 1, 0x0001, 0x0080, false);

        assert!(win_col06 < vendor_matched);
        assert!(win_col05_other < vendor_matched);
        assert!(vendor_matched < sysctl_matched);
        assert!(sysctl_matched < vendor_unmatched);
        assert!(vendor_unmatched < sysctl_unmatched);
        assert!(is_boot_keyboard_collection(0, 0x0001, 0x0006));
        assert!(!is_boot_keyboard_collection(1, 0x0001, 0x0006));
    }
}
