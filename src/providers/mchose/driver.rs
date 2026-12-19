//! Native bidirectional HID driver adapter for **MCHOSE Sinowealth (`KEYBOARDTYPE.BY`)**
//! keyboards — all 18 verified models (12 Report-ID-6 + 6 Report-ID-9).
//!
//! ### Hardware Safety Guarantees
//! - Shared VID:PIDs (`258A:010C`, `3554:FA09`, `41E4:2001`, `05AC:024F`, etc.) are strictly gated
//!   on exact 6-byte hardware PSD verification (`0x82` wired / `0x05` 2.4G) before any write.
//! - Apple-spoofed `05AC:024F` (K87/K99) is ONLY probed on vendor usage page (`FF00`/`FF04`) when
//!   product name is not an Apple keyboard, and ONLY accepts exact K87/K99 PSDs.
//! - The 128-byte perf & LED block (`0x04`) is ALWAYS read-modify-written after verifying `[5A, A5]`
//!   at `[126..128]`; opaque bytes (including `block[98]` inside `space11`) are never overwritten.
//! - `RgbTab` writes NEVER fall back to a synthesized default table if `read_rgb_tab()` fails.
//! - Per-model firmware-reserved keymap slots (`space*`/`noChange*`) are strictly protected.

use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use hidapi::HidApi;

use crate::device::layout::{default_entry, layout_rows};
use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, KeyboardRgbState,
    KeyboardSleepConfig, KeyboardState, MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};

use super::catalog::MchoseModelSpec;
use super::default_mchose_state_for_spec;
use super::protocol::{
    LED_BLOCK_LEN, LED_COUNT, MchoseCandidateKind, USAGE_PAGE_FF02, apply_led_block_to_state_for,
    classify_mchose_hid_candidate, decode_mchose_keymap_layer_for, decode_per_key_planes,
    default_rgb_tab_for, encode_low_latency_into_led_block_for, encode_mchose_keymap_entry,
    encode_options_into_led_block_for, encode_per_key_planes,
    encode_polling_rate_into_led_block_for, encode_rgb_into_led_block_for,
    encode_sleep_into_led_block_for, is_rainbow_only_mode, is_valid_led_block,
    mode_uses_rgb_tab_for, perf_offsets, prepare_keymap_write_buf_for,
    reset_led_block_to_factory_defaults_for, resolve_mchose_psd, rgb_tab_color,
    set_rgb_tab_slot0_for,
};
use super::transport::MchoseTransport;

pub struct MchoseKeyboardDriver {
    spec: &'static MchoseModelSpec,
    transport: MchoseTransport,
    state: DeviceState,
    psd_verified: bool,
    led_block_valid: bool,
    raw_led_block: [u8; LED_BLOCK_LEN],
    rgb_tab_valid: bool,
    raw_rgb_tab: Vec<u8>,
    base_keymap_valid: bool,
    raw_base_keymap: Vec<u8>,
    fn_keymap_valid: bool,
    raw_fn_keymap: Vec<u8>,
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
            if psd != self.spec.psd {
                return Err(format!(
                    "Refusing write: device PSD {:02X?} does not match {}",
                    psd, self.spec.display_name
                ));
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
            if !online {
                self.led_block_valid = false;
                self.state.last_synced_label = "Sleeping · 2.4G".into();
            }
        }
    }

    fn sync_from_hardware(&mut self) -> Result<(), String> {
        // Bug 3 fix: NO AULA-only `13 07` query! Liveness is established by `0x05` (`probe_psd`)
        // and unsolicited `13 0A` link/battery events.
        if !self.psd_verified {
            match self.transport.probe_psd() {
                Ok(psd) if psd == self.spec.psd => {
                    self.psd_verified = true;
                }
                Ok(psd) => {
                    return Err(format!(
                        "Unexpected PSD {:02X?} (expected {:02X?} for {})",
                        psd, self.spec.psd, self.spec.display_name
                    ));
                }
                Err(_) if !self.transport.is_wired() => {
                    self.state.online = false;
                    self.state.connection = ConnectionKind::Sleeping;
                    self.state.last_synced_label = "Sleeping · 2.4G".into();
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }

        if !self.transport.is_wired() {
            self.state.online = true;
            self.state.connection = ConnectionKind::Wireless1K;
        }

        // 1. Read 128B perf & LED block first (mandatory for RMW safety; sequential for Z75 wired).
        let block = self.transport.read_led_block()?;
        self.raw_led_block = block;
        self.led_block_valid = true;

        // 2. Read RgbTab (needed to reconstruct custom effect colors).
        if let Ok(tab) = self.transport.read_rgb_tab(self.spec) {
            self.raw_rgb_tab = tab;
            self.rgb_tab_valid = true;
        }

        // 3. Read Per-Key RGB planes (best-effort).
        let per_key = self
            .transport
            .read_per_key_rgb()
            .ok()
            .map(|buf| decode_per_key_planes(&buf));

        // 4. Read Base (`sub=0`) & Fn (`sub=1`) keymap layers (best-effort on open; required before RMW).
        let spec = self.spec;
        if let Ok(raw_base) = self.transport.read_keymap_layer(spec, 0) {
            self.raw_base_keymap = raw_base.clone();
            self.base_keymap_valid = true;
            let decoded = decode_mchose_keymap_layer_for(spec, &raw_base);
            let kb = self.kb_mut();
            kb.keymap = decoded.clone();
            kb.sub_keymaps[0] = decoded;
        }
        if let Ok(raw_fn) = self.transport.read_keymap_layer(spec, 1) {
            self.raw_fn_keymap = raw_fn.clone();
            self.fn_keymap_valid = true;
            self.kb_mut().fn_keymap = decode_mchose_keymap_layer_for(spec, &raw_fn);
        }

        // Apply perf/LED block + per-key planes to KeyboardState.
        let tab_ref = self.raw_rgb_tab.clone();
        let led_ref = self.raw_led_block;
        {
            let kb = self.kb_mut();
            apply_led_block_to_state_for(spec, &led_ref, &tab_ref, kb);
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
        let applied = encode_polling_rate_into_led_block_for(self.spec, &mut next_block, hz)?;
        if !self.spec.is_rid9() {
            self.transport.write_led_block(&next_block)?;
            self.raw_led_block = next_block;
        }
        self.kb_mut().polling_rate_hz = applied;
        Ok(())
    }

    fn set_low_latency(&mut self, enabled: bool) -> Result<(), String> {
        self.ensure_write_ready()?;
        let mut next_block = self.raw_led_block;
        encode_low_latency_into_led_block_for(self.spec, &mut next_block, enabled);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;
        self.kb_mut().mchose_low_latency = Some(enabled);
        Ok(())
    }

    fn kb_set_rgb(&mut self, mut rgb: KeyboardRgbState) -> Result<(), String> {
        self.ensure_write_ready()?;
        let spec = self.spec;
        rgb.brightness = rgb.brightness.min(spec.max_brightness);
        rgb.speed = rgb.speed.clamp(spec.min_speed(), spec.max_speed());

        let is_builtin = spec.is_valid_builtin_mode(rgb.mode);
        let wired = self.transport.is_wired();

        if is_builtin && is_rainbow_only_mode(rgb.mode) {
            rgb.dazzle = true;
        }

        if is_builtin && !rgb.dazzle && mode_uses_rgb_tab_for(spec, rgb.mode) {
            // Bug 5 fix: NEVER fall back to a synthesized default_rgb_tab() if read_rgb_tab fails!
            if !self.rgb_tab_valid {
                self.raw_rgb_tab = self.transport.read_rgb_tab(spec)?;
                self.rgb_tab_valid = true;
            }
            if rgb_tab_color(&self.raw_rgb_tab, rgb.mode, 0) != rgb.color {
                set_rgb_tab_slot0_for(spec, &mut self.raw_rgb_tab, rgb.mode, rgb.color, wired);
                self.transport.write_rgb_tab(spec, &self.raw_rgb_tab)?;
                if !wired {
                    thread::sleep(Duration::from_millis(60));
                }
            }
        }

        let mut next_block = self.raw_led_block;
        encode_rgb_into_led_block_for(spec, &mut next_block, rgb);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        if rgb.mode == spec.custom_mode_id() && rgb.brightness > 0 {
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
        let spec = self.spec;
        let wired = self.transport.is_wired();
        let custom_id = spec.custom_mode_id();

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
            spec.max_brightness
        } else {
            self.kb().rgb.brightness.min(spec.max_brightness)
        };

        // Bug 6 fix: ONLY write lightType = 1 and lightMode = custom_id (21 or 19);
        // NEVER overwrite block[98] or block[11] inside opaque space* regions.
        let (lt_off, lm_off, _, _, _) = perf_offsets(spec);
        let mut next_block = self.raw_led_block;
        next_block[lt_off] = 1;
        next_block[lm_off] = custom_id;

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
        kb.rgb.mode = custom_id;
        kb.rgb.brightness = target_brightness;
        kb.rgb.dazzle = false;
        Ok(())
    }

    fn kb_set_options(&mut self, win_lock: bool, mac_mode: bool) -> Result<(), String> {
        self.ensure_write_ready()?;
        let mut next_block = self.raw_led_block;
        let (eff_wl, eff_mac) =
            encode_options_into_led_block_for(self.spec, &mut next_block, win_lock, mac_mode);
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
        let applied_secs =
            encode_sleep_into_led_block_for(self.spec, &mut next_block, sleep.rf24_idle_secs);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let kb = self.kb_mut();
        kb.sleep.rf24_idle_secs = applied_secs;
        kb.sleep.bt_idle_secs = applied_secs;
        Ok(())
    }

    fn kb_set_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let spec = self.spec;
        let slot = matrix_index as usize;
        if slot >= spec.keymap_slots {
            return Err(format!(
                "Matrix slot {slot} out of range (max {})",
                spec.keymap_slots.saturating_sub(1)
            ));
        }
        if spec.is_reserved_slot(slot) {
            return Err(format!("Refusing to overwrite reserved slot {slot}"));
        }
        self.ensure_write_ready()?;
        if !self.base_keymap_valid {
            self.raw_base_keymap = self.transport.read_keymap_layer(spec, 0)?;
            self.base_keymap_valid = true;
        }
        let mut next_raw = self.raw_base_keymap.clone();
        let wire = encode_mchose_keymap_entry(entry);
        let off = slot * 4;
        next_raw[off..off + 4].copy_from_slice(&wire);
        self.transport.write_keymap_layer(spec, 0, &next_raw)?;
        self.raw_base_keymap = next_raw;

        let kb = self.kb_mut();
        kb.keymap[slot] = entry;
        kb.sub_keymaps[0][slot] = entry;
        Ok(())
    }

    fn kb_set_fn_key_binding(&mut self, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        let spec = self.spec;
        let slot = matrix_index as usize;
        if slot >= spec.keymap_slots {
            return Err(format!(
                "Matrix slot {slot} out of range (max {})",
                spec.keymap_slots.saturating_sub(1)
            ));
        }
        if spec.is_reserved_slot(slot) {
            return Err(format!("Refusing to overwrite reserved Fn slot {slot}"));
        }
        self.ensure_write_ready()?;
        if !self.fn_keymap_valid {
            self.raw_fn_keymap = self.transport.read_keymap_layer(spec, 1)?;
            self.fn_keymap_valid = true;
        }
        let mut next_raw = self.raw_fn_keymap.clone();
        let wire = encode_mchose_keymap_entry(entry);
        let off = slot * 4;
        next_raw[off..off + 4].copy_from_slice(&wire);
        self.transport.write_keymap_layer(spec, 1, &next_raw)?;
        self.raw_fn_keymap = next_raw;

        self.kb_mut().fn_keymap[slot] = entry;
        Ok(())
    }

    fn kb_factory_reset(&mut self) -> Result<(), String> {
        self.ensure_write_ready()?;
        let spec = self.spec;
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

        // Wired MCHOSE Sinowealth has no dedicated factory-reset opcode in Web Hub;
        // restore factory defaults safely via RMW while preserving unknown space* & reserved slots.
        let mut next_block = self.raw_led_block;
        reset_led_block_to_factory_defaults_for(spec, &mut next_block);
        self.transport.write_led_block(&next_block)?;
        self.raw_led_block = next_block;

        let tab = default_rgb_tab_for(spec, true);
        self.transport.write_rgb_tab(spec, &tab)?;
        self.raw_rgb_tab = tab;
        self.rgb_tab_valid = true;

        let rows = layout_rows(self.kb());
        let mut default_pk = vec![(0u8, 0u8, 0u8); 128];
        for row in rows {
            for cap in *row {
                default_pk[cap.slot as usize] = (0x38, 0xC8, 0xFF);
            }
        }
        let planes = encode_per_key_planes(&default_pk, true);
        self.transport.write_per_key_rgb(&planes)?;

        if !self.base_keymap_valid
            && let Ok(raw) = self.transport.read_keymap_layer(spec, 0)
        {
            self.raw_base_keymap = raw;
            self.base_keymap_valid = true;
        }
        if self.base_keymap_valid {
            let mut next_base = self.raw_base_keymap.clone();
            for row in rows {
                for cap in *row {
                    let slot = cap.slot as usize;
                    if slot < spec.keymap_slots && !spec.is_reserved_slot(slot) {
                        let wire = encode_mchose_keymap_entry(default_entry(cap));
                        let off = slot * 4;
                        next_base[off..off + 4].copy_from_slice(&wire);
                    }
                }
            }
            self.transport.write_keymap_layer(spec, 0, &next_base)?;
            self.raw_base_keymap = next_base;
        }

        if !self.fn_keymap_valid
            && let Ok(raw) = self.transport.read_keymap_layer(spec, 1)
        {
            self.raw_fn_keymap = raw;
            self.fn_keymap_valid = true;
        }
        if self.fn_keymap_valid {
            let mut next_fn = self.raw_fn_keymap.clone();
            // Clear non-reserved Fn slots first, then restore factory default Fn bindings.
            for slot in 0..spec.keymap_slots {
                if !spec.is_reserved_slot(slot) {
                    let off = slot * 4;
                    next_fn[off..off + 4].copy_from_slice(&[0u8; 4]);
                }
            }
            for &(slot_u8, wire) in spec.default_fn_entries {
                let slot = slot_u8 as usize;
                if slot < spec.keymap_slots && !spec.is_reserved_slot(slot) {
                    let off = slot * 4;
                    next_fn[off..off + 4].copy_from_slice(&wire);
                }
            }
            self.transport.write_keymap_layer(spec, 1, &next_fn)?;
            self.raw_fn_keymap = next_fn;
        }

        self.sync_from_hardware()
    }
}

/// Discover connected MCHOSE Sinowealth keyboards (all 18 verified RID-6 & RID-9 models)
/// across all official wired & 2.4G VID:PIDs and usage pages, strictly gated by exact 6-byte PSD.
///
/// Wired interfaces are probed first; if both USB-C and 2.4G dongle match the same model PSD,
/// they are merged into a single active entry with `kb.dual_link_merged = true`.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<MchoseKeyboardDriver> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    struct Candidate<'a> {
        kind: MchoseCandidateKind,
        info: &'a hidapi::DeviceInfo,
        raw_product: String,
    }

    let mut candidates: Vec<Candidate<'_>> = Vec::new();
    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        let up = info.usage_page();
        let raw_product = info
            .product_string()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_default();

        if let Some(kind) = classify_mchose_hid_candidate(vid, pid, up, &raw_product) {
            candidates.push(Candidate {
                kind,
                info,
                raw_product,
            });
        }
    }

    // Priority order:
    // 1. Wired before Dongle.
    // 2. For Wired: prefer usage == 0x0001 (config feature-report collection, incl. Z75 `258A:01B9`).
    // 3. For Dongle: prefer usage_page == 0xFF02 with usage == 0x0002, then 0xFF04, then others.
    candidates.sort_by_key(|c| match c.kind {
        MchoseCandidateKind::Wired { .. } => {
            let u_prio = if c.info.usage() == 0x0001 { 0u8 } else { 1u8 };
            (0u8, u_prio, c.info.usage_page())
        }
        MchoseCandidateKind::Dongle { .. } => {
            let up_prio = if c.info.usage_page() == USAGE_PAGE_FF02 && c.info.usage() == 0x0002 {
                0u8
            } else if c.info.usage_page() == USAGE_PAGE_FF02 {
                1u8
            } else {
                2u8
            };
            (1u8, up_prio, c.info.usage())
        }
    });

    let mut opened_wired_psds: HashSet<[u8; 6]> = HashSet::new();
    let mut opened_dongle_psds: HashSet<[u8; 6]> = HashSet::new();

    for cand in candidates {
        let info = cand.info;
        let path_str = info.path().to_string_lossy().into_owned();
        if !seen_paths.insert(path_str) {
            continue;
        }
        let vid = info.vendor_id();
        let pid = info.product_id();
        let is_wired = matches!(cand.kind, MchoseCandidateKind::Wired { .. });
        let apple_vid_guarded = match cand.kind {
            MchoseCandidateKind::Wired {
                apple_vid_guarded, ..
            }
            | MchoseCandidateKind::Dongle { apple_vid_guarded } => apple_vid_guarded,
        };

        let hid_dev = match api.open_path(info.path()) {
            Ok(d) => d,
            Err(err) => {
                // Never surface permission errors for Apple-VID candidates we haven't verified.
                if !apple_vid_guarded
                    && !blocked
                        .iter()
                        .any(|b| b.vendor_id == vid && b.product_id == pid)
                {
                    let reason = err.to_string();
                    let is_perm = is_permission_error(&reason);
                    blocked.push(BlockedDevice {
                        product_name: if cand.raw_product.is_empty() {
                            "MCHOSE Keyboard".to_string()
                        } else {
                            cand.raw_product
                        },
                        vendor_id: vid,
                        product_id: pid,
                        protocol: "MCHOSE Sinowealth HID",
                        reason,
                        is_permission_error: is_perm,
                    });
                }
                continue;
            }
        };

        let mut transport = match cand.kind {
            MchoseCandidateKind::Wired {
                wire_rid,
                z75_retry,
                ..
            } => MchoseTransport::wired(hid_dev, wire_rid, z75_retry),
            MchoseCandidateKind::Dongle { .. } => MchoseTransport::dongle(hid_dev),
        };

        // ── CRITICAL Exact 6-Byte PSD Identification Guard (all 18 verified models) ──
        let Ok(psd) = transport.probe_psd() else {
            continue;
        };
        let Some(spec) = resolve_mchose_psd(&psd, apple_vid_guarded) else {
            continue;
        };
        if let MchoseCandidateKind::Wired { wire_rid, .. } = cand.kind
            && spec.wire_rid != wire_rid
        {
            continue;
        }

        // Deduplicate multiple HID collections & merge dual-link (USB-C + 2.4G) for same model PSD.
        if is_wired {
            if !opened_wired_psds.insert(spec.psd) {
                continue;
            }
        } else {
            if opened_wired_psds.contains(&spec.psd) {
                for drv in &mut drivers {
                    if drv.transport.is_wired() && drv.spec.psd == spec.psd {
                        drv.kb_mut().dual_link_merged = true;
                    }
                }
                continue;
            }
            if !opened_dongle_psds.insert(spec.psd) {
                continue;
            }
        }

        let product_name = if cand.raw_product.is_empty() {
            spec.display_name.to_string()
        } else {
            cand.raw_product
        };
        let serial = info
            .serial_number()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| {
                format!(
                    "MCHOSE-{}-{:02X}{:02X}",
                    spec.id.to_ascii_uppercase(),
                    spec.psd[4],
                    spec.psd[5]
                )
            });

        let id = format!(
            "mchose:{}:{vid:04x}:{pid:04x}:{}",
            spec.id.to_ascii_lowercase(),
            if is_wired { "usb" } else { "24g" }
        );

        let kb = default_mchose_state_for_spec(spec, !is_wired);
        let connection = if is_wired {
            ConnectionKind::Wired1K
        } else {
            ConnectionKind::Wireless1K
        };

        let state = DeviceState {
            id,
            name: spec.display_name.into(),
            product_name,
            vendor_id: vid,
            product_id: pid,
            protocol: spec.proto.label(),
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection,
            online: true,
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
            last_synced_label: "Connecting...".into(),
        };

        let mut driver = MchoseKeyboardDriver {
            spec,
            transport,
            state,
            psd_verified: true,
            led_block_valid: false,
            raw_led_block: [0u8; LED_BLOCK_LEN],
            rgb_tab_valid: false,
            raw_rgb_tab: Vec::new(),
            base_keymap_valid: false,
            raw_base_keymap: prepare_keymap_write_buf_for(spec, &[]),
            fn_keymap_valid: false,
            raw_fn_keymap: prepare_keymap_write_buf_for(spec, &[]),
        };

        driver.apply_captured_dongle_events();
        if driver.sync_from_hardware().is_err() {
            driver.state.last_synced_label = "Pending sync".into();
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

        // Bug 3 fix: determine 2.4G liveness via unsolicited 13 0A events, `0x4A` battery, and `0x05` PSD.
        self.apply_captured_dongle_events();
        let was_online = self.state.online;

        if !was_online || !self.psd_verified || !self.led_block_valid {
            match self.transport.probe_psd() {
                Ok(psd) if psd == self.spec.psd => {
                    self.psd_verified = true;
                    self.state.online = true;
                    self.state.connection = ConnectionKind::Wireless1K;
                    return self.sync_from_hardware();
                }
                _ => {
                    self.state.online = false;
                    self.state.connection = ConnectionKind::Sleeping;
                    self.state.last_synced_label = "Sleeping · 2.4G".into();
                    return Ok(());
                }
            }
        }

        if let Ok(Some((pct, charging))) = self.transport.query_battery() {
            self.state.battery = Some(pct);
            self.state.charging = charging;
            self.apply_captured_dongle_events();
            if self.state.online {
                self.state.last_synced_label = "Live · 2.4G".into();
            }
            return Ok(());
        }

        // Battery poll didn't answer: verify link liveness via `0x05` (`probe_psd`).
        match self.transport.probe_psd() {
            Ok(psd) if psd == self.spec.psd => {
                self.state.online = true;
                self.state.connection = ConnectionKind::Wireless1K;
                self.apply_captured_dongle_events();
                if self.state.online {
                    self.state.last_synced_label = "Live · 2.4G".into();
                }
            }
            _ => {
                self.state.online = false;
                self.state.connection = ConnectionKind::Sleeping;
                self.led_block_valid = false;
                self.state.last_synced_label = "Sleeping · 2.4G".into();
            }
        }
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
            DeviceCommand::SetProfile { .. } => Err(format!(
                "Multi-profile switching is not supported on {}",
                self.spec.display_name
            )),
            _ => Err(format!("Not supported on {}", self.spec.display_name)),
        }
    }
}
