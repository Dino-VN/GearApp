//! Native bidirectional HID driver adapter for **MCHOSE G75 Pro** keyboards.
//!
//! ### Hardware Safety Guarantees
//! - Wired `258A:010C` and legacy 2.4G `3554:FA09` are shared across unrelated keyboards (AULA F75,
//!   AULA F99, MCHOSE G75 V2, etc.). Every device MUST pass the exact 6-byte PSD check
//!   `03 00 00 00 01 15` before any write is permitted.
//! - The 128-byte perf & LED block (`0x04`) is ALWAYS read-modify-written after verifying the
//!   trailing `0x5A 0xA5` magic at `[126..128]`; unknown bytes are preserved verbatim.
//! - Wired writes enforce `>= 65 ms` post-write pacing to prevent firmware resets.
//! - The 14 firmware-reserved keymap matrix slots are strictly protected against writes.

use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use hidapi::HidApi;

use crate::device::layout::{MCHOSE_G75_PRO_ROWS, default_entry};
use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, KeyboardRgbState,
    KeyboardSleepConfig, KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};

use super::default_mchose_g75_pro_state;
use super::protocol::{
    KEYMAP_SLOTS, KEYMAP_WRITE_BUF_LEN, LED_BLOCK_LEN, LED_COUNT, MCHOSE_DONGLE_PID,
    MCHOSE_DONGLE_USAGE, MCHOSE_DONGLE_USAGE_PAGE, MCHOSE_DONGLE_VID, MCHOSE_LEGACY_DONGLE_PID,
    MCHOSE_LEGACY_DONGLE_VID, MCHOSE_WIRED_PID, MCHOSE_WIRED_USAGE, MCHOSE_WIRED_USAGE_PAGE,
    MCHOSE_WIRED_VID, MODE_PER_KEY, OFF_CUSTOM_GROUP, OFF_LIGHT_MODE, OFF_LIGHT_TYPE,
    VALID_BUILTIN_MODES, apply_led_block_to_state, decode_mchose_keymap_layer,
    decode_per_key_planes, default_rgb_tab, encode_low_latency_into_led_block,
    encode_mchose_keymap_entry, encode_options_into_led_block, encode_per_key_planes,
    encode_polling_rate_into_led_block, encode_rgb_into_led_block, encode_sleep_into_led_block,
    is_mchose_g75_pro_psd, is_rainbow_only_mode, is_reserved_matrix_slot, is_valid_led_block,
    led_effect_slot_offset, mode_uses_rgb_tab, reset_led_block_to_factory_defaults, rgb_tab_color,
    set_rgb_tab_slot0,
};
use super::transport::MchoseTransport;

pub struct MchoseKeyboardDriver {
    transport: MchoseTransport,
    state: DeviceState,
    psd_verified: bool,
    led_block_valid: bool,
    raw_led_block: [u8; LED_BLOCK_LEN],
    rgb_tab_valid: bool,
    raw_rgb_tab: Vec<u8>,
    base_keymap_valid: bool,
    raw_base_keymap: [u8; KEYMAP_WRITE_BUF_LEN],
    fn_keymap_valid: bool,
    raw_fn_keymap: [u8; KEYMAP_WRITE_BUF_LEN],
}

impl MchoseKeyboardDriver {
    fn kb(&self) -> &KeyboardState {
        self.state
            .keyboard
            .as_ref()
            .expect("MCHOSE driver always owns KeyboardState")
    }

    fn kb_mut(&mut self) -> &mut KeyboardState {
        self.state
            .keyboard
            .as_mut()
            .expect("MCHOSE driver always owns KeyboardState")
    }

    fn ensure_write_ready(&mut self) -> Result<(), String> {
        if !self.psd_verified {
            let psd = self.transport.probe_psd()?;
            if !is_mchose_g75_pro_psd(&psd) {
                return Err("Refusing write: device PSD is not MCHOSE G75 Pro".into());
            }
            self.psd_verified = true;
        }
        if !self.led_block_valid {
            let block = self.transport.read_led_block()?;
            self.raw_led_block = block;
            self.led_block_valid = true;
        }
        if !is_valid_led_block(&self.raw_led_block) {
            return Err("Refusing write: cached MCHOSE LED block lacks 5A A5 trailer".into());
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
            let psd = self.transport.probe_psd()?;
            if !is_mchose_g75_pro_psd(&psd) {
                return Err(format!("Unexpected PSD {:02X?}", psd));
            }
            self.psd_verified = true;
        }

        // 1. Read RgbTab (best-effort; needed to reconstruct custom effect colors).
        if let Ok(tab) = self.transport.read_rgb_tab() {
            self.raw_rgb_tab = tab;
            self.rgb_tab_valid = true;
        }

        // 2. Read 128B perf & LED block (mandatory for RMW safety).
        let block = self.transport.read_led_block()?;
        self.raw_led_block = block;
        self.led_block_valid = true;

        // 3. Read Per-Key RGB planes (best-effort).
        let per_key = self
            .transport
            .read_per_key_rgb()
            .ok()
            .map(|buf| decode_per_key_planes(&buf));

        // 4. Read Base & Fn keymap layers (best-effort on open; required before keymap RMW).
        if let Ok(raw_base) = self.transport.read_keymap_layer(0) {
            self.raw_base_keymap = raw_base;
            self.base_keymap_valid = true;
            let decoded = decode_mchose_keymap_layer(&raw_base);
            let kb = self.kb_mut();
            kb.keymap = decoded.clone();
            kb.sub_keymaps[0] = decoded;
        }
        if let Ok(raw_fn) = self.transport.read_keymap_layer(1) {
            self.raw_fn_keymap = raw_fn;
            self.fn_keymap_valid = true;
            self.kb_mut().fn_keymap = decode_mchose_keymap_layer(&raw_fn);
        }

        // Apply perf/LED block + per-key planes to KeyboardState.
        let tab_ref = self.raw_rgb_tab.clone();
        let led_ref = self.raw_led_block;
        {
            let kb = self.kb_mut();
            apply_led_block_to_state(&led_ref, &tab_ref, kb);
            if let Some(pk) = per_key {
                kb.per_key_rgb = pk;
            }
        }

        // 5. Read battery on BOTH wired (`0x87`) and 2.4G dongle (`0x4A`).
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

    fn set_polling_rate(&mut self, hz: u32) -> Result<(), String> {
        self.ensure_write_ready()?;
        let mut next_block = self.raw_led_block;
        let applied = encode_polling_rate_into_led_block(&mut next_block, hz)?;
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;
        self.kb_mut().polling_rate_hz = applied;
        Ok(())
    }

    fn set_low_latency(&mut self, enabled: bool) -> Result<(), String> {
        self.ensure_write_ready()?;
        let mut next_block = self.raw_led_block;
        encode_low_latency_into_led_block(&mut next_block, enabled);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;
        self.kb_mut().mchose_low_latency = Some(enabled);
        Ok(())
    }

    fn kb_set_rgb(&mut self, mut rgb: KeyboardRgbState) -> Result<(), String> {
        self.ensure_write_ready()?;
        rgb.brightness = rgb.brightness.min(9);
        rgb.speed = rgb.speed.clamp(1, 4);

        let is_builtin = VALID_BUILTIN_MODES.contains(&rgb.mode);
        let wired = self.transport.is_wired();

        if is_builtin && is_rainbow_only_mode(rgb.mode) {
            rgb.dazzle = true;
        }

        if is_builtin && !rgb.dazzle && mode_uses_rgb_tab(rgb.mode) {
            if !self.rgb_tab_valid {
                self.raw_rgb_tab = self
                    .transport
                    .read_rgb_tab()
                    .unwrap_or_else(|_| default_rgb_tab(wired));
                self.rgb_tab_valid = true;
            }
            if rgb_tab_color(&self.raw_rgb_tab, rgb.mode, 0) != rgb.color {
                set_rgb_tab_slot0(&mut self.raw_rgb_tab, rgb.mode, rgb.color, wired);
                self.transport.write_rgb_tab(&self.raw_rgb_tab)?;
                if !wired {
                    thread::sleep(Duration::from_millis(60));
                }
            }
        }

        let mut next_block = self.raw_led_block;
        encode_rgb_into_led_block(&mut next_block, rgb);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        if rgb.mode == MODE_PER_KEY && rgb.brightness > 0 {
            let planes = encode_per_key_planes(&self.kb().per_key_rgb, wired);
            if !wired {
                thread::sleep(Duration::from_millis(25));
            }
            self.transport.write_per_key_rgb(&planes)?;
        }

        if rgb.brightness == 0 {
            rgb.mode = 0;
        }
        self.kb_mut().rgb = rgb;
        Ok(())
    }

    fn kb_set_per_key_rgb(&mut self, colors: Vec<(u8, (u8, u8, u8))>) -> Result<(), String> {
        self.ensure_write_ready()?;
        let wired = self.transport.is_wired();

        let mut next_per_key = self.kb().per_key_rgb.clone();
        if next_per_key.len() < 128 {
            next_per_key.resize(128, (0, 0, 0));
        }
        for (slot, col) in colors {
            let idx = slot as usize;
            if idx < LED_COUNT {
                next_per_key[idx] = col;
            }
        }

        let target_brightness = if self.kb().rgb.brightness == 0 {
            self.kb().max_brightness
        } else {
            self.kb().rgb.brightness.min(self.kb().max_brightness)
        };

        let mut next_block = self.raw_led_block;
        next_block[OFF_LIGHT_TYPE] = 1;
        next_block[OFF_LIGHT_MODE] = MODE_PER_KEY;
        if next_block[OFF_CUSTOM_GROUP] == 0 {
            next_block[OFF_CUSTOM_GROUP] = 0x20;
        }
        if let Some(off) = led_effect_slot_offset(MODE_PER_KEY) {
            next_block[off] = target_brightness.clamp(1, 9);
        }

        // Transport already enforces >= 65ms settle after wired write_led_block.
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let planes = encode_per_key_planes(&next_per_key, wired);
        if !wired {
            thread::sleep(Duration::from_millis(25));
        }
        self.transport.write_per_key_rgb(&planes)?;

        let kb = self.kb_mut();
        kb.per_key_rgb = next_per_key;
        kb.rgb.mode = MODE_PER_KEY;
        kb.rgb.brightness = target_brightness;
        kb.rgb.dazzle = false;
        Ok(())
    }

    fn kb_set_options(&mut self, win_lock: bool, mac_mode: bool) -> Result<(), String> {
        self.ensure_write_ready()?;
        let mut next_block = self.raw_led_block;
        let (eff_wl, eff_mac) = encode_options_into_led_block(&mut next_block, win_lock, mac_mode);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let kb = self.kb_mut();
        kb.win_key_lock = eff_wl;
        kb.mac_mode = eff_mac;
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

    fn kb_set_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let slot = matrix_index as usize;
        if slot >= KEYMAP_SLOTS {
            return Err(format!("Matrix slot {slot} out of range (max 95)"));
        }
        if is_reserved_matrix_slot(slot) {
            return Err(format!("Refusing to overwrite reserved slot {slot}"));
        }
        self.ensure_write_ready()?;
        if !self.base_keymap_valid {
            self.raw_base_keymap = self.transport.read_keymap_layer(0)?;
            self.base_keymap_valid = true;
        }
        let mut next_raw = self.raw_base_keymap;
        let wire = encode_mchose_keymap_entry(entry);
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
        if slot >= KEYMAP_SLOTS {
            return Err(format!("Matrix slot {slot} out of range (max 95)"));
        }
        if is_reserved_matrix_slot(slot) {
            return Err(format!("Refusing to overwrite reserved Fn slot {slot}"));
        }
        self.ensure_write_ready()?;
        if !self.fn_keymap_valid {
            self.raw_fn_keymap = self.transport.read_keymap_layer(1)?;
            self.fn_keymap_valid = true;
        }
        let mut next_raw = self.raw_fn_keymap;
        let wire = encode_mchose_keymap_entry(entry);
        let off = slot * 4;
        next_raw[off..off + 4].copy_from_slice(&wire);
        self.transport.write_keymap_layer(1, &next_raw)?;
        self.raw_fn_keymap = next_raw;

        self.kb_mut().fn_keymap[slot] = entry;
        Ok(())
    }

    fn kb_factory_reset(&mut self) -> Result<(), String> {
        self.ensure_write_ready()?;
        if !self.transport.is_wired() {
            self.transport.send_wireless_factory_reset()?;
            thread::sleep(Duration::from_millis(500));
            self.led_block_valid = false;
            self.rgb_tab_valid = false;
            self.base_keymap_valid = false;
            self.fn_keymap_valid = false;
            self.raw_rgb_tab.clear();
            return self.sync_from_hardware();
        }

        // Wired G75 Pro has no dedicated factory-reset opcode in official MCHOSE Web Hub;
        // safely restore factory defaults via RMW while preserving unknown space* & reserved slots.
        let mut next_block = self.raw_led_block;
        reset_led_block_to_factory_defaults(&mut next_block);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let tab = default_rgb_tab(true);
        self.transport.write_rgb_tab(&tab)?;
        self.raw_rgb_tab = tab;
        self.rgb_tab_valid = true;

        let mut default_pk = vec![(0u8, 0u8, 0u8); 128];
        for row in MCHOSE_G75_PRO_ROWS {
            for cap in *row {
                default_pk[cap.slot as usize] = (0x38, 0xC8, 0xFF);
            }
        }
        let planes = encode_per_key_planes(&default_pk, true);
        self.transport.write_per_key_rgb(&planes)?;

        if !self.base_keymap_valid
            && let Ok(raw) = self.transport.read_keymap_layer(0)
        {
            self.raw_base_keymap = raw;
            self.base_keymap_valid = true;
        }
        if self.base_keymap_valid {
            let mut next_base = self.raw_base_keymap;
            for row in MCHOSE_G75_PRO_ROWS {
                for cap in *row {
                    let slot = cap.slot as usize;
                    if slot < KEYMAP_SLOTS && !is_reserved_matrix_slot(slot) {
                        let wire = encode_mchose_keymap_entry(default_entry(cap));
                        let off = slot * 4;
                        next_base[off..off + 4].copy_from_slice(&wire);
                    }
                }
            }
            self.transport.write_keymap_layer(0, &next_base)?;
            self.raw_base_keymap = next_base;
        }

        self.sync_from_hardware()
    }
}

fn product_looks_like_mchose_g75(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("mchose") || lower.contains("g75")
}

/// Discover connected MCHOSE G75 Pro keyboards over USB-C (`258A:010C`) and 2.4G
/// (`41E4:2001` primary / `3554:FA09` legacy).
///
/// Wired interfaces are probed first; if both USB-C and 2.4G dongle belong to a MCHOSE G75 Pro,
/// they are merged into a single active entry with `kb.dual_link_merged = true`.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<MchoseKeyboardDriver> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    let mut candidates: Vec<(bool, &hidapi::DeviceInfo)> = Vec::new();
    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        let up = info.usage_page();
        let u = info.usage();

        if vid == MCHOSE_WIRED_VID
            && pid == MCHOSE_WIRED_PID
            && up == MCHOSE_WIRED_USAGE_PAGE
            && u == MCHOSE_WIRED_USAGE
        {
            candidates.push((true, info));
        } else if ((vid == MCHOSE_DONGLE_VID && pid == MCHOSE_DONGLE_PID)
            || (vid == MCHOSE_LEGACY_DONGLE_VID && pid == MCHOSE_LEGACY_DONGLE_PID))
            && up == MCHOSE_DONGLE_USAGE_PAGE
            && u == MCHOSE_DONGLE_USAGE
        {
            candidates.push((false, info));
        }
    }
    // Wired first (`true` before `false`).
    candidates.sort_by_key(|(is_wired, _)| !*is_wired);

    let mut has_wired_mchose = false;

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
            .unwrap_or_else(|| "MCHOSE G75 Pro".to_string());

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
                        protocol: "MCHOSE G75 Pro HID",
                        reason,
                        is_permission_error: is_perm,
                    });
                }
                continue;
            }
        };

        let mut transport = if is_wired {
            MchoseTransport::wired(hid_dev)
        } else {
            MchoseTransport::dongle(hid_dev)
        };

        // ── CRITICAL Exact 6-Byte PSD Identification Guard (`03 00 00 00 01 15`) ──
        let mut psd_verified = false;
        let mut online = true;

        if is_wired {
            match transport.probe_psd() {
                Ok(psd) if is_mchose_g75_pro_psd(&psd) => {
                    psd_verified = true;
                }
                _ => continue,
            }
        } else {
            if let Ok(link) = transport.check_dongle_link() {
                online = link;
            }
            match transport.probe_psd() {
                Ok(psd) if is_mchose_g75_pro_psd(&psd) => {
                    psd_verified = true;
                }
                Ok(_) => {
                    // Explicit non-G75-Pro PSD -> strictly reject!
                    continue;
                }
                Err(_) => {
                    // Sleeping fallback ONLY on primary MCHOSE dongle `41E4:2001` whose product
                    // string names MCHOSE/G75. Writes stay gated on `psd_verified` until wake!
                    let is_primary_dongle = vid == MCHOSE_DONGLE_VID && pid == MCHOSE_DONGLE_PID;
                    if online || !is_primary_dongle || !product_looks_like_mchose_g75(&raw_product)
                    {
                        continue;
                    }
                }
            }
        }

        // Dual-link deduplication: if wired G75 Pro is already open, merge and skip duplicate 2.4G card.
        if !is_wired && has_wired_mchose {
            for drv in &mut drivers {
                if drv.transport.is_wired() {
                    drv.kb_mut().dual_link_merged = true;
                }
            }
            continue;
        }

        let serial = info
            .serial_number()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| "MCHOSE-G75PRO-0115".to_string());

        let id = format!(
            "mchose:{vid:04x}:{pid:04x}:{}",
            if is_wired { "usb" } else { "24g" }
        );

        let kb = default_mchose_g75_pro_state(!is_wired);
        let connection = if is_wired {
            ConnectionKind::Wired1K
        } else if online {
            ConnectionKind::Wireless1K
        } else {
            ConnectionKind::Sleeping
        };

        let state = DeviceState {
            id,
            name: "MCHOSE G75 Pro".into(),
            product_name: raw_product,
            vendor_id: vid,
            product_id: pid,
            protocol: "MCHOSE G75 Pro HID",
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

        let mut driver = MchoseKeyboardDriver {
            transport,
            state,
            psd_verified,
            led_block_valid: false,
            raw_led_block: [0u8; LED_BLOCK_LEN],
            rgb_tab_valid: false,
            raw_rgb_tab: Vec::new(),
            base_keymap_valid: false,
            raw_base_keymap: [0u8; KEYMAP_WRITE_BUF_LEN],
            fn_keymap_valid: false,
            raw_fn_keymap: [0u8; KEYMAP_WRITE_BUF_LEN],
        };

        driver.apply_captured_dongle_events();
        if online && driver.sync_from_hardware().is_err() {
            driver.state.last_synced_label = "Pending sync".into();
        }
        if is_wired {
            has_wired_mchose = true;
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

impl DeviceDriver for MchoseKeyboardDriver {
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
            DeviceCommand::SetPollingRate { hz, .. } => {
                self.set_polling_rate(hz)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetLowLatency { enabled, .. } => {
                self.set_low_latency(enabled)?;
                Ok(CommandOutcome::dirty())
            }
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
            DeviceCommand::SetProfile { .. } => {
                Err("Multi-profile switching is not supported on MCHOSE G75 Pro".into())
            }
            _ => Err("Not supported on MCHOSE G75 Pro keyboard".into()),
        }
    }
}
