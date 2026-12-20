//! Native bidirectional HID driver adapter for **AULA `BytechMechanical`** keyboards
//! (`F75` / `F75 Pro`, `F87`, `F87 Pro`, `F99`, `F99 Pro`, `F68`).
//!
//! ### Hardware Safety Guarantees
//! - Shared VID/PIDs (`258A:010C` wired, `3554:FA09` 2.4G dongle) are used by unrelated
//!   keyboards (MCHOSE, Kreo Swarm, LEOBOG Hi75C Pro, etc.). Every shared-VID/PID device
//!   MUST match a verified AULA PSD allowlist entry before any write is allowed.
//! - AULA F68 uses dedicated VID/PIDs (`258A:019D` wired, `258A:0150` 2.4G, PSD `06 00 00 00 00 B6`).
//! - The 128-byte LED & settings block (`0x04`) is ALWAYS read-modify-written after validating
//!   the trailing `0x5A 0xA5` magic at bytes `[126..128]`; unknown/unused bytes are preserved.
//! - Base (`sub=0`) and Fn (`sub=1`) keymap layers keep their raw 512B hardware buffers so
//!   editing one key never corrupts opaque slots (`0x20/0x21/0x22` on F87 or built-in Fn codes).

use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use hidapi::HidApi;

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, KeyboardRgbState,
    KeyboardSleepConfig, KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};

use super::default_aula_model_state;
use super::protocol::{
    AULA_DONGLE_PID, AULA_DONGLE_USAGE, AULA_DONGLE_USAGE_PAGE, AULA_DONGLE_VID,
    AULA_F68_DONGLE_PID, AULA_F68_DONGLE_VID, AULA_F68_WIRED_PID, AULA_WIRED_PID, AULA_WIRED_USAGE,
    AULA_WIRED_USAGE_PAGE, AULA_WIRED_VID, AulaModel, KEYMAP_WIRED_LEN, KNOB_MATRIX_SLOT,
    LED_BLOCK_LEN, LED_COUNT, MODE_PER_KEY_ALT, MODE_PER_KEY_F68, MODE_PER_KEY_OEM,
    apply_led_block_to_state_for, decode_aula_keymap_layer, decode_per_key_planes_for,
    detect_aula_model, encode_aula_debounce_into_led_block, encode_aula_extras_into_led_block_for,
    encode_aula_keymap_entry, encode_aula_keymap_entry_for_slot_model,
    encode_options_into_led_block, encode_per_key_planes_for, encode_rgb_into_led_block_for,
    encode_sleep_into_led_block, is_aula_f68_vid_pid, is_valid_led_block,
    normalize_bytech_rgb_mode, rgb_tab_color, set_rgb_tab_slot0,
};
use super::transport::AulaTransport;

pub struct AulaKeyboardDriver {
    model: AulaModel,
    transport: AulaTransport,
    state: DeviceState,
    psd_verified: bool,
    led_block_valid: bool,
    raw_led_block: [u8; LED_BLOCK_LEN],
    rgb_tab_valid: bool,
    raw_rgb_tab: Vec<u8>,
    base_keymap_valid: bool,
    raw_base_keymap: [u8; KEYMAP_WIRED_LEN],
    fn_keymap_valid: bool,
    raw_fn_keymap: [u8; KEYMAP_WIRED_LEN],
}

impl AulaKeyboardDriver {
    fn kb(&self) -> &KeyboardState {
        self.state
            .keyboard
            .as_ref()
            .expect("AULA driver always owns KeyboardState")
    }

    fn kb_mut(&mut self) -> &mut KeyboardState {
        self.state
            .keyboard
            .as_mut()
            .expect("AULA driver always owns KeyboardState")
    }

    fn ensure_write_ready(&mut self) -> Result<(), String> {
        if !self.psd_verified {
            let is_dedicated_f68 = self.model == AulaModel::F68
                && is_aula_f68_vid_pid(self.state.vendor_id, self.state.product_id);
            match self.transport.probe_psd() {
                Ok(psd) => {
                    if detect_aula_model(&psd) != Some(self.model) && !is_dedicated_f68 {
                        return Err(format!(
                            "Refusing write: device PSD does not match {:?}",
                            self.model
                        ));
                    }
                    self.psd_verified = true;
                }
                Err(_) if is_dedicated_f68 => {
                    self.psd_verified = true;
                }
                Err(e) => return Err(e),
            }
        }
        if !self.led_block_valid {
            let block = self.transport.read_led_block()?;
            self.raw_led_block = block;
            self.led_block_valid = true;
        }
        if !is_valid_led_block(&self.raw_led_block) {
            return Err("Refusing write: cached AULA LED block lacks 5A A5 trailer".into());
        }
        Ok(())
    }

    fn apply_captured_dongle_events(&mut self) {
        if let Some((pct, charging)) = self.transport.take_captured_battery() {
            self.state.battery = Some(pct);
            self.state.charging = charging;
        }
        if let Some(online) = self.transport.take_captured_link() {
            self.state.online = online;
            self.state.connection = if online {
                ConnectionKind::Wireless1K
            } else {
                ConnectionKind::Sleeping
            };
        }
    }

    fn sync_from_hardware(&mut self) -> Result<(), String> {
        if !self.transport.is_wired() {
            let online = self.transport.check_dongle_link()?;
            if !online {
                self.state.online = false;
                self.state.connection = ConnectionKind::Sleeping;
                self.state.last_synced_label = "Sleeping · 2.4G".into();
                return Ok(());
            }
            self.state.online = true;
            self.state.connection = ConnectionKind::Wireless1K;
        }

        if !self.psd_verified {
            let is_dedicated_f68 = self.model == AulaModel::F68
                && is_aula_f68_vid_pid(self.state.vendor_id, self.state.product_id);
            match self.transport.probe_psd() {
                Ok(psd) => {
                    if detect_aula_model(&psd) != Some(self.model) && !is_dedicated_f68 {
                        return Err(format!("Unexpected PSD {:02X?}", psd));
                    }
                    self.psd_verified = true;
                }
                Err(_) if is_dedicated_f68 => {
                    self.psd_verified = true;
                }
                Err(e) => return Err(e),
            }
        }

        // 1. Read RgbTab (best-effort; needed to reconstruct custom effect colors).
        if let Ok(tab) = self.transport.read_rgb_tab() {
            self.raw_rgb_tab = tab;
            self.rgb_tab_valid = true;
        }

        // 2. Read 128B LED & settings block (mandatory for RMW safety).
        let block = self.transport.read_led_block()?;
        self.raw_led_block = block;
        self.led_block_valid = true;

        // 3. Read Per-Key RGB planes (best-effort).
        let model = self.model;
        let per_key = self
            .transport
            .read_per_key_rgb()
            .ok()
            .map(|buf| decode_per_key_planes_for(model, &buf));

        // 4. Read Base & Fn keymap layers (best-effort on open; required before keymap RMW).
        if let Ok(raw_base) = self.transport.read_keymap_layer(0) {
            self.raw_base_keymap = raw_base;
            self.base_keymap_valid = true;
            let decoded = decode_aula_keymap_layer(&raw_base);
            let kb = self.kb_mut();
            kb.keymap = decoded.clone();
            kb.sub_keymaps[0] = decoded;
        }
        if let Ok(raw_fn) = self.transport.read_keymap_layer(1) {
            self.raw_fn_keymap = raw_fn;
            self.fn_keymap_valid = true;
            self.kb_mut().fn_keymap = decode_aula_keymap_layer(&raw_fn);
        }

        // Apply LED block + per-key planes to KeyboardState.
        let tab_ref = self.raw_rgb_tab.clone();
        let led_ref = self.raw_led_block;
        {
            let kb = self.kb_mut();
            apply_led_block_to_state_for(model, &led_ref, &tab_ref, kb);
            if let Some(pk) = per_key {
                kb.per_key_rgb = pk;
            }
        }

        // 5. Read battery on both wired (`0x87`) and 2.4G dongle (`0x4A`).
        if let Ok(Some((pct, charging))) = self.transport.query_battery() {
            self.state.battery = Some(pct);
            self.state.charging = charging;
        }
        if !self.transport.is_wired() {
            self.apply_captured_dongle_events();
        }

        self.state.online = true;
        self.state.last_synced_label = if self.transport.is_wired() {
            "Live · USB-C".into()
        } else {
            "Live · 2.4G".into()
        };
        Ok(())
    }

    fn kb_set_rgb(&mut self, mut rgb: KeyboardRgbState) -> Result<(), String> {
        self.ensure_write_ready()?;
        let max_b = self.kb().max_brightness.clamp(1, 9);
        rgb.brightness = rgb.brightness.min(max_b);
        rgb.speed = rgb.speed.min(4);

        let model = self.model;
        let custom_mode = model.custom_rgb_mode();
        let is_custom = rgb.mode == custom_mode
            || rgb.mode == MODE_PER_KEY_OEM
            || rgb.mode == MODE_PER_KEY_F68
            || rgb.mode == MODE_PER_KEY_ALT;
        if !is_custom && rgb.mode != 0 {
            rgb.mode = normalize_bytech_rgb_mode(rgb.mode);
        }
        let is_builtin = (1..=17).contains(&rgb.mode);
        let wired = self.transport.is_wired();

        if is_builtin && !rgb.dazzle {
            if !self.rgb_tab_valid {
                self.raw_rgb_tab = self.transport.read_rgb_tab()?;
                self.rgb_tab_valid = true;
            }
            if rgb_tab_color(&self.raw_rgb_tab, rgb.mode, 0) != rgb.color {
                set_rgb_tab_slot0(&mut self.raw_rgb_tab, rgb.mode, rgb.color, wired);
                self.transport.write_rgb_tab(&self.raw_rgb_tab)?;
                thread::sleep(Duration::from_millis(60));
            }
        }

        let mut next_block = self.raw_led_block;
        encode_rgb_into_led_block_for(model, &mut next_block, rgb, max_b);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        if is_custom {
            rgb.mode = custom_mode;
            let planes = encode_per_key_planes_for(model, &self.kb().per_key_rgb, wired);
            thread::sleep(Duration::from_millis(20));
            self.transport.write_per_key_rgb(&planes)?;
        }

        self.kb_mut().rgb = rgb;
        Ok(())
    }

    fn kb_set_per_key_rgb(&mut self, colors: Vec<(u8, (u8, u8, u8))>) -> Result<(), String> {
        self.ensure_write_ready()?;
        let wired = self.transport.is_wired();
        let model = self.model;
        let custom_mode = model.custom_rgb_mode();
        let max_b = self.kb().max_brightness.clamp(1, 9);

        let mut next_per_key = self.kb().per_key_rgb.clone();
        if next_per_key.len() < 128 {
            next_per_key.resize(128, (0, 0, 0));
        }
        for (slot, col) in colors {
            let idx = slot as usize;
            if idx < LED_COUNT && (model != AulaModel::F75 || idx != KNOB_MATRIX_SLOT) {
                next_per_key[idx] = col;
            }
        }

        let target_brightness = if self.kb().rgb.brightness == 0 {
            max_b
        } else {
            self.kb().rgb.brightness.min(max_b)
        };

        let mut next_rgb = self.kb().rgb;
        next_rgb.mode = custom_mode;
        next_rgb.brightness = target_brightness;
        next_rgb.dazzle = false;

        let mut next_block = self.raw_led_block;
        encode_rgb_into_led_block_for(model, &mut next_block, next_rgb, max_b);

        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let planes = encode_per_key_planes_for(model, &next_per_key, wired);
        thread::sleep(Duration::from_millis(20));
        self.transport.write_per_key_rgb(&planes)?;

        let kb = self.kb_mut();
        kb.per_key_rgb = next_per_key;
        kb.rgb = next_rgb;
        Ok(())
    }

    fn kb_set_options(&mut self, win_lock: bool, mac_mode: bool) -> Result<(), String> {
        self.ensure_write_ready()?;
        let prev_mac = self.kb().mac_mode;
        let mut next_block = self.raw_led_block;
        encode_options_into_led_block(&mut next_block, win_lock, mac_mode, prev_mac);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let kb = self.kb_mut();
        kb.win_key_lock = win_lock;
        kb.mac_mode = mac_mode;
        Ok(())
    }

    fn kb_set_sleep_time(&mut self, sleep: KeyboardSleepConfig) -> Result<(), String> {
        self.ensure_write_ready()?;
        let mut next_block = self.raw_led_block;
        let applied_secs = encode_sleep_into_led_block(&mut next_block, sleep.rf24_idle_secs);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let kb = self.kb_mut();
        kb.sleep.rf24_idle_secs = applied_secs;
        kb.sleep.bt_idle_secs = applied_secs;
        Ok(())
    }

    fn kb_set_aula_extras(&mut self, knob_mode: u8, side_bar_mode: u8) -> Result<(), String> {
        self.ensure_write_ready()?;
        let model = self.model;
        let knob = knob_mode.min(1);
        let side = side_bar_mode.min(3);

        let mut next_block = self.raw_led_block;
        encode_aula_extras_into_led_block_for(model, &mut next_block, knob, side);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let kb = self.kb_mut();
        kb.aula_knob_mode = model.has_knob().then_some(knob);
        kb.aula_side_bar_mode = model.has_side_bar().then_some(side);
        Ok(())
    }

    fn kb_set_aula_debounce(&mut self, level: u8) -> Result<(), String> {
        self.ensure_write_ready()?;
        let mut next_block = self.raw_led_block;
        let applied = encode_aula_debounce_into_led_block(&mut next_block, level);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        self.kb_mut().aula_debounce_level = Some(applied);
        Ok(())
    }

    fn kb_set_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let slot = matrix_index as usize;
        if slot >= LED_COUNT {
            return Err(format!("Matrix slot {slot} out of range (max 125)"));
        }
        self.ensure_write_ready()?;
        if !self.base_keymap_valid {
            self.raw_base_keymap = self.transport.read_keymap_layer(0)?;
            self.base_keymap_valid = true;
        }
        let mut next_raw = self.raw_base_keymap;
        let wire = encode_aula_keymap_entry_for_slot_model(self.model, slot, entry);
        let off = slot * 4;
        next_raw[off..off + 4].copy_from_slice(&wire);
        self.transport.write_keymap_layer(0, &next_raw)?;
        self.raw_base_keymap = next_raw;

        let kb = self.kb_mut();
        kb.keymap[slot] = entry;
        kb.sub_keymaps[0][slot] = entry;
        Ok(())
    }

    fn kb_set_fn_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let slot = matrix_index as usize;
        if slot >= LED_COUNT {
            return Err(format!("Matrix slot {slot} out of range (max 125)"));
        }
        self.ensure_write_ready()?;
        if !self.fn_keymap_valid {
            self.raw_fn_keymap = self.transport.read_keymap_layer(1)?;
            self.fn_keymap_valid = true;
        }
        let mut next_raw = self.raw_fn_keymap;
        let wire = encode_aula_keymap_entry(entry);
        let off = slot * 4;
        next_raw[off..off + 4].copy_from_slice(&wire);
        self.transport.write_keymap_layer(1, &next_raw)?;
        self.raw_fn_keymap = next_raw;

        self.kb_mut().fn_keymap[slot] = entry;
        Ok(())
    }

    fn kb_factory_reset(&mut self) -> Result<(), String> {
        self.ensure_write_ready()?;
        self.transport.send_factory_reset()?;
        thread::sleep(Duration::from_millis(500));
        self.led_block_valid = false;
        self.rgb_tab_valid = false;
        self.base_keymap_valid = false;
        self.fn_keymap_valid = false;
        self.raw_rgb_tab.clear();
        self.sync_from_hardware()
    }
}

fn guess_sleeping_aula_model(name: &str, vid: u16, pid: u16) -> Option<AulaModel> {
    if is_aula_f68_vid_pid(vid, pid) {
        return Some(AulaModel::F68);
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("f99 pro") || lower.contains("f99pro") {
        Some(AulaModel::F99Pro)
    } else if lower.contains("f99") {
        Some(AulaModel::F99)
    } else if lower.contains("f87 pro") || lower.contains("f87pro") {
        Some(AulaModel::F87Pro)
    } else if lower.contains("f87") {
        Some(AulaModel::F87)
    } else if lower.contains("f68") {
        Some(AulaModel::F68)
    } else if lower.contains("f75") || lower.contains("aula") {
        Some(AulaModel::F75)
    } else {
        None
    }
}

/// Discover connected AULA `BytechMechanical` keyboards over USB-C (`258A:010C`, `258A:019D`)
/// and 2.4G (`3554:FA09`, `258A:0150`).
///
/// Wired interfaces are probed first; if both USB-C and 2.4G dongle belong to the same AULA model,
/// they are merged into a single active entry with `kb.dual_link_merged = true`.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<AulaKeyboardDriver> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    // Collect matching wired & dongle candidates, sorting wired before dongle.
    let mut candidates: Vec<(bool, &hidapi::DeviceInfo)> = Vec::new();
    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        let up = info.usage_page();
        let u = info.usage();

        let is_wired_candidate = vid == AULA_WIRED_VID
            && (pid == AULA_WIRED_PID || pid == AULA_F68_WIRED_PID)
            && up == AULA_WIRED_USAGE_PAGE
            && u == AULA_WIRED_USAGE;
        let is_dongle_candidate = ((vid == AULA_DONGLE_VID && pid == AULA_DONGLE_PID)
            || (vid == AULA_F68_DONGLE_VID && pid == AULA_F68_DONGLE_PID))
            && up == AULA_DONGLE_USAGE_PAGE
            && u == AULA_DONGLE_USAGE;

        if is_wired_candidate {
            candidates.push((true, info));
        } else if is_dongle_candidate {
            candidates.push((false, info));
        }
    }
    // Wired first (`true` before `false`).
    candidates.sort_by_key(|(is_wired, _)| !*is_wired);

    let mut wired_models: HashSet<AulaModel> = HashSet::new();

    for (is_wired, info) in candidates {
        let path_str = info.path().to_string_lossy().into_owned();
        if !seen_paths.insert(path_str) {
            continue;
        }
        let vid = info.vendor_id();
        let pid = info.product_id();
        let raw_product = info
            .product_string()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "AULA Keyboard".to_string());

        let hid_dev = match api.open_path(info.path()) {
            Ok(d) => d,
            Err(err) => {
                let reason = err.to_string();
                let is_perm = is_permission_error(&reason);
                if !blocked
                    .iter()
                    .any(|b| b.vendor_id == vid && b.product_id == pid)
                {
                    blocked.push(BlockedDevice {
                        product_name: raw_product,
                        vendor_id: vid,
                        product_id: pid,
                        protocol: "AULA HID",
                        reason,
                        is_permission_error: is_perm,
                    });
                }
                continue;
            }
        };

        let mut transport = if is_wired {
            AulaTransport::wired(hid_dev)
        } else {
            AulaTransport::dongle(hid_dev)
        };

        // ── CRITICAL PSD Identification Guard ──
        let is_dedicated_f68 = is_aula_f68_vid_pid(vid, pid);
        let mut psd_verified = false;
        let mut online = true;
        let mut psd_hex = String::new();
        let model: AulaModel;

        if is_wired {
            match transport.probe_psd() {
                Ok(psd) => match detect_aula_model(&psd) {
                    Some(m) => {
                        model = m;
                        psd_verified = true;
                        psd_hex = format!("{:02X}{:02X}", psd[4], psd[5]);
                    }
                    None if is_dedicated_f68 => {
                        model = AulaModel::F68;
                        psd_verified = true;
                        psd_hex = format!("{:02X}{:02X}", psd[4], psd[5]);
                    }
                    None => continue,
                },
                Err(_) if is_dedicated_f68 => {
                    model = AulaModel::F68;
                    psd_verified = true;
                }
                Err(_) => continue,
            }
        } else {
            // 2.4G dongle: check RF link status and probe PSD.
            if let Ok(link) = transport.check_dongle_link() {
                online = link;
            }
            match transport.probe_psd() {
                Ok(psd) => match detect_aula_model(&psd) {
                    Some(m) => {
                        model = m;
                        psd_verified = true;
                        psd_hex = format!("{:02X}{:02X}", psd[4], psd[5]);
                    }
                    None if is_dedicated_f68 => {
                        model = AulaModel::F68;
                        psd_verified = true;
                        psd_hex = format!("{:02X}{:02X}", psd[4], psd[5]);
                    }
                    None => {
                        // Dongle explicitly reported an unsupported/MCHOSE sibling PSD: reject!
                        continue;
                    }
                },
                Err(_) => {
                    if is_dedicated_f68 {
                        model = AulaModel::F68;
                        psd_verified = online;
                    } else {
                        // Only allow an offline/sleeping dongle fallback if OS product string names AULA.
                        // Writes remain gated on `psd_verified` until keyboard wakes and answers PSD!
                        if online {
                            continue;
                        }
                        let Some(m) = guess_sleeping_aula_model(&raw_product, vid, pid) else {
                            continue;
                        };
                        model = m;
                    }
                }
            }
        }

        // Dual-link deduplication: if the same AULA model is already open wired, merge and skip 2.4G card.
        if !is_wired && wired_models.contains(&model) {
            for drv in &mut drivers {
                if drv.model == model && drv.transport.is_wired() {
                    drv.kb_mut().dual_link_merged = true;
                }
            }
            continue;
        }

        let kb = default_aula_model_state(model, !is_wired);
        let (display_name, proto_label, serial_prefix, id_prefix) = match model {
            AulaModel::F75 => (
                if raw_product.to_ascii_lowercase().contains("f75 pro") {
                    "AULA F75 Pro".to_string()
                } else {
                    "AULA F75".to_string()
                },
                "AULA F75 HID",
                "AULA-F75",
                "aula",
            ),
            AulaModel::F87 => (
                "AULA F87".to_string(),
                "AULA F87 HID",
                "AULA-F87",
                "aula-f87",
            ),
            AulaModel::F87Pro => (
                "AULA F87 Pro".to_string(),
                "AULA F87 HID",
                "AULA-F87P",
                "aula-f87pro",
            ),
            AulaModel::F99 => (
                "AULA F99".to_string(),
                "AULA F99 HID",
                "AULA-F99",
                "aula-f99",
            ),
            AulaModel::F99Pro => (
                "AULA F99 Pro".to_string(),
                "AULA F99 Pro HID",
                "AULA-F99P",
                "aula-f99pro",
            ),
            AulaModel::F68 => (
                "AULA F68".to_string(),
                "AULA F68 HID",
                "AULA-F68",
                "aula-f68",
            ),
        };

        let serial = info
            .serial_number()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| {
                if psd_hex.is_empty() {
                    format!("{serial_prefix}-{pid:04X}")
                } else {
                    format!("{serial_prefix}-{psd_hex}")
                }
            });

        let id = format!(
            "{id_prefix}:{vid:04x}:{pid:04x}:{}",
            if is_wired { "usb" } else { "24g" }
        );

        let connection = if is_wired {
            ConnectionKind::Wired1K
        } else if online {
            ConnectionKind::Wireless1K
        } else {
            ConnectionKind::Sleeping
        };

        let state = DeviceState {
            id,
            name: display_name,
            product_name: raw_product,
            vendor_id: vid,
            product_id: pid,
            protocol: proto_label,
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection,
            online,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: if is_wired {
                "USB-C HID".into()
            } else {
                "2.4G HID".into()
            },
            dongle_firmware: None,
            serial,
            has_dpi_led: false,
            has_long_range: false,
            is_demo: false,
            settings: MouseSettings::default(),
            keyboard: Some(kb),
            last_synced_label: if online {
                "Connecting...".into()
            } else {
                "Sleeping · 2.4G".into()
            },
        };

        let mut driver = AulaKeyboardDriver {
            model,
            transport,
            state,
            psd_verified,
            led_block_valid: false,
            raw_led_block: [0u8; LED_BLOCK_LEN],
            rgb_tab_valid: false,
            raw_rgb_tab: Vec::new(),
            base_keymap_valid: false,
            raw_base_keymap: [0u8; KEYMAP_WIRED_LEN],
            fn_keymap_valid: false,
            raw_fn_keymap: [0u8; KEYMAP_WIRED_LEN],
        };

        driver.apply_captured_dongle_events();
        if online && driver.sync_from_hardware().is_err() {
            driver.state.last_synced_label = "Pending sync".into();
        }
        if is_wired {
            wired_models.insert(model);
        }
        drivers.push(driver);
    }

    let opened_vid_pids: Vec<(u16, u16)> = drivers
        .iter()
        .map(|d| (d.state.vendor_id, d.state.product_id))
        .collect();
    retain_unopened_blocked(&mut blocked, &opened_vid_pids);

    DiscoveryResult {
        drivers: drivers
            .into_iter()
            .map(|d| Box::new(d) as Box<dyn DeviceDriver>)
            .collect(),
        blocked,
    }
}

impl DeviceDriver for AulaKeyboardDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn poll_status(&mut self) -> Result<(), String> {
        if self.transport.is_wired() {
            self.state.online = true;
            self.state.connection = ConnectionKind::Wired1K;
            if !self.led_block_valid {
                return self.sync_from_hardware();
            }
            if let Ok(Some((pct, charging))) = self.transport.query_battery() {
                self.state.battery = Some(pct);
                self.state.charging = charging;
            }
            self.state.last_synced_label = "Live · USB-C".into();
            return Ok(());
        }

        let was_online = self.state.online;
        let online = self.transport.check_dongle_link()?;
        if !online {
            self.state.online = false;
            self.state.connection = ConnectionKind::Sleeping;
            self.state.last_synced_label = "Sleeping · 2.4G".into();
            return Ok(());
        }

        self.state.online = true;
        self.state.connection = ConnectionKind::Wireless1K;

        if !was_online || !self.psd_verified || !self.led_block_valid {
            return self.sync_from_hardware();
        }

        if let Ok(Some((pct, charging))) = self.transport.query_battery() {
            self.state.battery = Some(pct);
            self.state.charging = charging;
        }
        self.apply_captured_dongle_events();
        self.state.last_synced_label = "Live · 2.4G".into();
        Ok(())
    }

    fn poll_events(&mut self, timeout_ms: i32) -> Vec<HardwareEvent> {
        if !self.transport.is_wired() {
            self.transport.drain_dongle_events(timeout_ms);
            self.apply_captured_dongle_events();
        }
        Vec::new()
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        self.sync_from_hardware()
    }

    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String> {
        match cmd {
            DeviceCommand::KbSetRgb { rgb, .. } => {
                self.kb_set_rgb(rgb)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetPerKeyRgb { colors, .. } => {
                self.kb_set_per_key_rgb(colors)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetOptions {
                win_lock, mac_mode, ..
            } => {
                self.kb_set_options(win_lock, mac_mode)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetSleepTime { sleep, .. } => {
                self.kb_set_sleep_time(sleep)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetAulaExtras {
                knob_mode,
                side_bar_mode,
                ..
            } => {
                self.kb_set_aula_extras(knob_mode, side_bar_mode)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetAulaDebounce { level, .. } => {
                self.kb_set_aula_debounce(level)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.kb_set_key_binding(matrix_index, entry)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetFnKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.kb_set_fn_key_binding(matrix_index, entry)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbFactoryReset { .. } => {
                self.kb_factory_reset()?;
                Ok(CommandOutcome::dirty_with_notice("Factory reset complete"))
            }
            DeviceCommand::SetPollingRate { .. } => Err(format!(
                "Polling rate adjustment is not supported over HID on {}",
                self.state.name
            )),
            DeviceCommand::SetProfile { .. } => Err(format!(
                "Multi-profile switching is not supported on {}",
                self.state.name
            )),
            _ => Err(format!("Not supported on {} keyboard", self.state.name)),
        }
    }
}
