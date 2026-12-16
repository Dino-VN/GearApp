//! Native USB-C HID driver for **Royal Kludge RK84** keyboards (SinoWealth `0x258A`).
//!
//! Supported models (verified against `keylume` PROTOCOL.md & `rangoli` configs):
//! - `258A:0057` — Royal Kludge RK84 (Single-color backlight, 84 keys, lighting + per-key on/off + sleep)
//! - `258A:00C8` — Royal Kludge RK84 RGB (`RK84N RGB`, 84 keys, full RGB + per-key + keymap + Fn)
//! - `258A:00F3` — Royal Kludge RK84 Pro RGB (`RK84Pro N RGB`, full RGB + per-key + keymap + Fn)
//! - `258A:010D` — Royal Kludge RK84 RGB Wired (`RK84RGB N Wired`, full RGB + per-key + keymap + Fn)
//! - `258A:00F4` — Royal Kludge RK84 RGB ISO (full RGB + per-key + keymap + Fn)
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
    ButtonBinding, ButtonSlot, ConnectionKind, DeviceCategory, DeviceState, KeyboardRgbState,
    KeyboardState, MouseSettings,
};
use crate::drivers::{BlockedDevice, HardwareEvent, MouseDriver};
use crate::models::SensorKind;
use crate::settings;

pub const RK_VENDOR_ID: u16 = 0x258A;
const RK_USAGE_PAGE: u16 = 0x0001;
const RK_USAGE: u16 = 0x0080;
const RK_REPORT_ID: u8 = 0x0A;
const RK_CHUNK_SIZE: usize = 62;
const RK_REPORT_LEN: usize = 65;
const RK_PACKET_DELAY: Duration = Duration::from_millis(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RkModelSpec {
    pub pid: u16,
    pub name: &'static str,
    pub product_label: &'static str,
    pub rgb: bool,
    pub keymap: bool,
    pub single_matrix: bool,
}

pub const RK_MODELS: &[RkModelSpec] = &[
    RkModelSpec {
        pid: 0x0057,
        name: "Royal Kludge RK84",
        product_label: "RK857 Single Backlight",
        rgb: false,
        keymap: false,
        single_matrix: true,
    },
    RkModelSpec {
        pid: 0x00C8,
        name: "Royal Kludge RK84 RGB",
        product_label: "RK84N RGB",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
    RkModelSpec {
        pid: 0x00F3,
        name: "Royal Kludge RK84 Pro RGB",
        product_label: "RK84Pro N RGB",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
    RkModelSpec {
        pid: 0x010D,
        name: "Royal Kludge RK84 RGB Wired",
        product_label: "RK84RGB N Wired",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
    RkModelSpec {
        pid: 0x00F4,
        name: "Royal Kludge RK84 RGB ISO",
        product_label: "RK84 RGB ISO",
        rgb: true,
        keymap: true,
        single_matrix: false,
    },
];

pub fn lookup_rk_model(pid: u16) -> Option<RkModelSpec> {
    RK_MODELS.iter().copied().find(|m| m.pid == pid)
}

/// Split a logical Royal Kludge payload into 65-byte `0x0A` Feature Reports.
pub fn chunk_rk_payload(payload: &[u8]) -> Vec<[u8; RK_REPORT_LEN]> {
    let total = payload.len().div_ceil(RK_CHUNK_SIZE).max(1);
    let mut out = Vec::with_capacity(total);
    for idx in 0..total {
        let mut pkt = [0u8; RK_REPORT_LEN];
        pkt[0] = RK_REPORT_ID;
        pkt[1] = total as u8;
        pkt[2] = (idx + 1) as u8;
        let start = idx * RK_CHUNK_SIZE;
        if start < payload.len() {
            let end = (start + RK_CHUNK_SIZE).min(payload.len());
            let chunk = &payload[start..end];
            pkt[3..3 + chunk.len()].copy_from_slice(chunk);
        }
        out.push(pkt);
    }
    out
}

/// Encode `0x02 0x29` lighting & sleep payload (60 bytes -> 1 Feature Report).
pub fn encode_rk_lighting_payload(
    rgb: KeyboardRgbState,
    sleep_code: u8,
    rgb_capable: bool,
) -> [u8; 60] {
    let mut buf = [0u8; 60];
    buf[0] = 0x02;
    buf[1] = 0x29;
    let off = rgb.mode == 0 || rgb.brightness == 0;
    buf[2] = if off { 17 } else { rgb.mode.clamp(1, 21) };
    buf[3] = 0x01;
    buf[4] = rgb.speed.clamp(1, 5);
    buf[5] = if off { 0 } else { rgb.brightness.min(5) };
    if rgb_capable {
        buf[6] = rgb.color.0;
        buf[7] = rgb.color.1;
        buf[8] = rgb.color.2;
        buf[9] = u8::from(rgb.dazzle);
    } else {
        // Single-color LED boards (258A:0057) ignore RGB tint; send white + rainbow=0.
        buf[6] = 0xFF;
        buf[7] = 0xFF;
        buf[8] = 0xFF;
        buf[9] = 0x00;
    }
    buf[10] = sleep_code.clamp(1, 5);
    buf
}

/// Encode `0x03 0x7E 0x01` per-key custom lighting payload (381 bytes -> 7 Feature Reports).
pub fn encode_rk_per_key_payload(per_key_rgb: &[(u8, u8, u8)], rgb_capable: bool) -> [u8; 381] {
    let mut buf = [0u8; 381];
    buf[0] = 0x03;
    buf[1] = 0x7E;
    buf[2] = 0x01;
    for idx in 0..126 {
        let (r, g, b) = per_key_rgb.get(idx).copied().unwrap_or((0, 0, 0));
        let off = 3 + idx * 3;
        if rgb_capable {
            buf[off] = r;
            buf[off + 1] = g;
            buf[off + 2] = b;
        } else if (r | g | b) != 0 {
            buf[off] = 0xFF;
            buf[off + 1] = 0xFF;
            buf[off + 2] = 0xFF;
        }
    }
    buf
}

/// Convert a GearApp internal 4-byte keymap entry into Royal Kludge wire format.
pub fn encode_rk_keymap_entry(entry: [u8; 4]) -> [u8; 4] {
    match entry[0] {
        // Standard HID key or modifier+key combo (including modifiers 0xE0..=0xE7 in entry[2]).
        0 => [0x00, entry[1], entry[2], 0x00],
        // Fn layer shift key (verified from keylume PROTOCOL.md).
        10 => [0x00, 0x00, 0xB0, 0x00],
        // Consumer/Media control: GearApp stores LE [3, 0, lo, hi]; RK84 expects [0x01, 0x00, hi, lo].
        3 => [0x01, 0x00, entry[3], entry[2]],
        // System power/sleep control.
        2 => [0x02, 0x00, 0x00, entry[2]],
        // Mouse/macro/unknown entries are cleared to disabled rather than sending garbage.
        _ => [0x00, 0x00, 0x00, 0x00],
    }
}

/// Encode `0x01 0xF8` (base layer) or `0x10 0xF8` (Fn layer) 505-byte keymap payload (9 reports).
pub fn encode_rk_keymap_payload(is_fn: bool, table: &[[u8; 4]]) -> [u8; 505] {
    let mut buf = [0u8; 505];
    buf[0] = if is_fn { 0x10 } else { 0x01 };
    buf[1] = 0xF8;
    for slot in 0..126 {
        let entry = table.get(slot).copied().unwrap_or([0; 4]);
        let wire = encode_rk_keymap_entry(entry);
        let off = 2 + slot * 4;
        let len = (505 - off).min(4);
        buf[off..off + len].copy_from_slice(&wire[..len]);
    }
    buf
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

pub struct RoyalKludgeDiscovery {
    pub drivers: Vec<RoyalKludgeKeyboardDriver>,
    pub blocked: Vec<BlockedDevice>,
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
}

fn is_permission_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("not permitted")
        || lower.contains("privilege")
        || lower.contains("denied")
        || lower.contains("0xe00002c1")
        || lower.contains("0xe00002c5")
}

pub fn discover_royalkludge_devices(api: &HidApi) -> RoyalKludgeDiscovery {
    let mut drivers = Vec::new();
    let mut blocked = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut seen_pids: HashSet<u16> = HashSet::new();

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
        if !seen_paths.insert(path_str.clone()) || seen_pids.contains(&pid) {
            continue;
        }

        match api.open_path(info.path()) {
            Ok(dev) => {
                seen_pids.insert(pid);
                let mut kb = KeyboardState::default_rk84(pid);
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
                drivers.push(RoyalKludgeKeyboardDriver { dev, spec, state });
            }
            Err(err) => {
                let reason = err.to_string();
                let is_perm = is_permission_error(&reason);
                if !blocked
                    .iter()
                    .any(|b: &BlockedDevice| b.vendor_id == RK_VENDOR_ID && b.product_id == pid)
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

    RoyalKludgeDiscovery { drivers, blocked }
}

impl MouseDriver for RoyalKludgeKeyboardDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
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

    fn set_active_dpi_stage(&mut self, _stage_index: usize) -> Result<u32, String> {
        Ok(0)
    }
    fn set_stage_dpi(&mut self, _stage_index: usize, _dpi: u32) -> Result<u32, String> {
        Ok(0)
    }
    fn set_stage_color(&mut self, _stage_index: usize, _color: (u8, u8, u8)) -> Result<(), String> {
        Ok(())
    }
    fn set_polling_rate(&mut self, _hz: u32) -> Result<(), String> {
        Ok(())
    }
    fn set_profile(&mut self, _profile: u8) -> Result<(), String> {
        Ok(())
    }
    fn set_motion_sync(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_ripple_control(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_angle_snapping(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_debounce_ms(&mut self, _ms: u8) -> Result<(), String> {
        Ok(())
    }
    fn set_lod(&mut self, _level: u8) -> Result<(), String> {
        Ok(())
    }
    fn set_sleep(&mut self, _enabled: bool, _secs: u16) -> Result<(), String> {
        Ok(())
    }
    fn set_sensor_mode(&mut self, _mode: u8) -> Result<(), String> {
        Ok(())
    }
    fn set_long_range(&mut self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_dpi_led(
        &mut self,
        _enabled: bool,
        _mode: u8,
        _brightness: u8,
        _speed: u8,
    ) -> Result<(), String> {
        Ok(())
    }
    fn set_button_binding(
        &mut self,
        _slot: ButtonSlot,
        _binding: ButtonBinding,
    ) -> Result<(), String> {
        Ok(())
    }

    fn kb_set_rgb(&mut self, mut rgb: KeyboardRgbState) -> Result<(), String> {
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

    fn kb_set_per_key_rgb(&mut self, colors: Vec<(u8, (u8, u8, u8))>) -> Result<(), String> {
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

    fn kb_set_rk_sleep(&mut self, sleep_code: u8) -> Result<(), String> {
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

    fn kb_set_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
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

    fn kb_set_fn_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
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

    fn kb_factory_reset(&mut self) -> Result<(), String> {
        let fresh = KeyboardState::default_rk84(self.spec.pid);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rk_packet_chunking_matches_vendor_framing() {
        let light = [0xAAu8; 60];
        let pkts = chunk_rk_payload(&light);
        assert_eq!(pkts.len(), 1);
        assert_eq!(pkts[0][0], 0x0A);
        assert_eq!(pkts[0][1], 1);
        assert_eq!(pkts[0][2], 1);
        assert_eq!(&pkts[0][3..63], &light);
        assert_eq!(&pkts[0][63..65], &[0, 0]);

        let per_key = [0x11u8; 381];
        let pkts7 = chunk_rk_payload(&per_key);
        assert_eq!(pkts7.len(), 7);
        for (i, p) in pkts7.iter().enumerate() {
            assert_eq!(p[0], 0x0A);
            assert_eq!(p[1], 7);
            assert_eq!(p[2], (i + 1) as u8);
        }

        let keymap = [0x22u8; 505];
        let pkts9 = chunk_rk_payload(&keymap);
        assert_eq!(pkts9.len(), 9);
        assert_eq!(pkts9[8][2], 9);
    }

    #[test]
    fn rk_lighting_payload_encodes_rgb_single_and_off() {
        let rgb = KeyboardRgbState {
            mode: 17,
            brightness: 5,
            speed: 3,
            color: (0xFF, 0x40, 0x10),
            dazzle: true,
            option: 0,
        };
        let p_rgb = encode_rk_lighting_payload(rgb, 2, true);
        assert_eq!(&p_rgb[0..11], &[0x02, 0x29, 17, 0x01, 3, 5, 0xFF, 0x40, 0x10, 1, 2]);

        let p_single = encode_rk_lighting_payload(rgb, 4, false);
        assert_eq!(&p_single[0..11], &[0x02, 0x29, 17, 0x01, 3, 5, 0xFF, 0xFF, 0xFF, 0, 4]);

        let mut off_rgb = rgb;
        off_rgb.mode = 0;
        let p_off = encode_rk_lighting_payload(off_rgb, 5, false);
        assert_eq!(p_off[2], 17);
        assert_eq!(p_off[5], 0);
        assert_eq!(p_off[10], 5);
    }

    #[test]
    fn rk_per_key_payload_enforces_binary_on_single_led() {
        let mut table = vec![(0, 0, 0); 128];
        table[0] = (12, 34, 56);
        table[14] = (0, 0, 0);
        let p_rgb = encode_rk_per_key_payload(&table, true);
        assert_eq!(&p_rgb[0..6], &[0x03, 0x7E, 0x01, 12, 34, 56]);

        let p_single = encode_rk_per_key_payload(&table, false);
        assert_eq!(&p_single[0..6], &[0x03, 0x7E, 0x01, 0xFF, 0xFF, 0xFF]);
        assert_eq!(&p_single[3 + 14 * 3..3 + 14 * 3 + 3], &[0, 0, 0]);
    }

    #[test]
    fn rk_keymap_payload_preserves_fn_and_media_codes() {
        let kb = KeyboardState::default_rk84(0x00C8);
        assert!(kb.supports_rgb_color);
        assert!(kb.supports_keymap);
        assert!(!kb.has_hall_effect);
        assert_eq!(kb.keymap[59], [10, 1, 0, 0]); // Fn key

        let mut table = kb.keymap.clone();
        table[0] = [3, 0, 0xE9, 0x00]; // Vol+ (Consumer 0x00E9)
        let payload = encode_rk_keymap_payload(false, &table);
        assert_eq!(&payload[0..2], &[0x01, 0xF8]);
        // Slot 0 = Vol+ -> [0x01, 0x00, 0x00, 0xE9]
        assert_eq!(&payload[2..6], &[0x01, 0x00, 0x00, 0xE9]);
        // Slot 59 = Fn -> [0x00, 0x00, 0xB0, 0x00]
        assert_eq!(&payload[2 + 59 * 4..2 + 59 * 4 + 4], &[0x00, 0x00, 0xB0, 0x00]);
        // Slot 4 = LShift (0xE1) -> [0x00, 0x00, 0xE1, 0x00]
        assert_eq!(&payload[2 + 4 * 4..2 + 4 * 4 + 4], &[0x00, 0x00, 0xE1, 0x00]);

        let fn_payload = encode_rk_keymap_payload(true, &kb.fn_keymap);
        assert_eq!(&fn_payload[0..2], &[0x10, 0xF8]);
    }

    #[test]
    fn rk84_single_gates_rgb_and_keymap_and_uses_57_arrow_indices() {
        let kb = KeyboardState::default_rk84(0x0057);
        assert!(!kb.has_hall_effect);
        assert!(!kb.supports_rgb_color);
        assert!(!kb.supports_keymap);
        assert!(kb.rk_single_matrix);
        assert_eq!(kb.keymap[82], [0, 0, 82, 0]); // Up
        assert_eq!(kb.keymap[71], [0, 0, 80, 0]); // Left
        assert_eq!(kb.keymap[83], [0, 0, 81, 0]); // Down
        assert_eq!(kb.keymap[95], [0, 0, 79, 0]); // Right
        assert_eq!(crate::keyboard_ui::layout_slots(&kb).len(), 84);
    }
}
