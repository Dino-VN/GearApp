//! Native HID driver for **Zuoya** mechanical keyboards (starting with GMK87).
//!
//! Combines:
//! - **VIA Raw HID (`0xFF60`/`0x61`)** for live Layer 0 & Fn-layer keymap read/write
//!   (both V0104 VIA v2 and V0112 VIA v3) and V0112 VIA V3 lighting fallback (especially over 2.4G).
//! - **Vendor Config HID (`0xFF1C`)** for full 18-effect RGB lighting, speed/brightness/rainbow,
//!   Logo/Screen indicator LED, and Win-key lock via safe 48B/64B Read-Modify-Write.

use std::collections::{BTreeMap, HashSet};

use hidapi::{DeviceInfo, HidApi};

use crate::device::layout::default_slot_entry;
use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, KeyboardRgbState, KeyboardState,
    MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};

use super::catalog::{ZuoyaModelSpec, find_model_by_vid_pid};
use super::default_zuoya_state;
use super::protocol::{
    VIA_PROTOCOL_V2, VIA_PROTOCOL_V3, ZUOYA_KC_TRNS, ZuoyaConfigBlock, decode_via_keymap_layers,
    encode_via_keycode, is_zuoya_fixed_rainbow_mode, qmk_hs_to_rgb, rgb_to_qmk_hs,
};
use super::transport::{ViaV3Lighting, ZuoyaTransport};

pub struct ZuoyaKeyboardDriver {
    spec: &'static ZuoyaModelSpec,
    transport: ZuoyaTransport,
    state: DeviceState,
    via_protocol: u16,
    cached_config: Option<ZuoyaConfigBlock>,
}

impl ZuoyaKeyboardDriver {
    fn kb(&self) -> &KeyboardState {
        self.state
            .keyboard
            .as_ref()
            .expect("Zuoya driver always owns KeyboardState")
    }

    fn kb_mut(&mut self) -> &mut KeyboardState {
        self.state
            .keyboard
            .as_mut()
            .expect("Zuoya driver always owns KeyboardState")
    }

    fn ensure_config_loaded(&mut self) -> Result<(), String> {
        if self.cached_config.is_some() {
            return Ok(());
        }
        let cfg = self.transport.read_config_block()?;
        self.cached_config = Some(cfg);
        Ok(())
    }

    fn sync_from_hardware(&mut self) -> Result<(), String> {
        let mut synced_any = false;
        let is_dongle = self.spec.is_dongle_pid(self.state.product_id);

        // 1. VIA protocol version & Layer 0/1 keymaps
        if self.transport.has_via() {
            match self.transport.get_via_protocol_version() {
                Ok(proto) => {
                    self.via_protocol = proto;
                    synced_any = true;
                    let fw_tag = if proto >= VIA_PROTOCOL_V3 {
                        format!("VIA v3 (proto {proto})")
                    } else {
                        format!("VIA v2 (proto {proto})")
                    };
                    self.state.firmware = fw_tag;
                }
                Err(_) if is_dongle => {
                    self.state.online = false;
                    self.state.connection = ConnectionKind::Sleeping;
                    self.state.last_synced_label = "Sleeping · 2.4G".into();
                    return Ok(());
                }
                Err(e) if !self.transport.has_config() => return Err(e),
                Err(_) => {}
            }

            if let Ok(raw_keymap) = self.transport.read_via_keymap_buffer(
                2,
                self.spec.keymap_layers,
                self.spec.layer_bytes(),
            ) {
                let (l0, l1) = decode_via_keymap_layers(
                    &raw_keymap,
                    self.spec.layer_slots(),
                    self.spec.fn_slot as usize,
                    self.via_protocol,
                );
                let kb = self.kb_mut();
                kb.keymap = l0.clone();
                kb.sub_keymaps[0] = l0;
                kb.fn_keymap = l1;
                synced_any = true;
            }
        }

        // 2. Vendor Config (`0xFF1C`) lighting, Logo LED, and Win-lock (primary source on wired)
        let mut config_synced = false;
        if self.transport.has_config()
            && let Ok(cfg) = self.transport.read_config_block()
        {
            if let Some(sel) = cfg.protocol_selector()
                && (sel == VIA_PROTOCOL_V2 as u8 || sel == VIA_PROTOCOL_V3 as u8)
                && self.via_protocol == 0
            {
                self.via_protocol = sel as u16;
            }
            let has_logo_led = self.spec.has_logo_led;
            cfg.apply_to_state(self.kb_mut(), has_logo_led);
            self.cached_config = Some(cfg);
            config_synced = true;
            synced_any = true;
        }

        // 3. Fallback: VIA V3 channel 3 (`qmk_rgb_matrix`) lighting when `0xFF1C` isn't present
        if !config_synced
            && self.transport.has_via()
            && self.via_protocol >= VIA_PROTOCOL_V3
            && let Ok(vl) = self.transport.read_via_v3_lighting()
        {
            let mode = vl.effect.min(self.spec.max_effect);
            let max_bri = self.spec.max_brightness;
            let max_spd = self.spec.max_speed;
            let color = qmk_hs_to_rgb(vl.hue, vl.sat);
            let kb = self.kb_mut();
            kb.rgb = KeyboardRgbState {
                mode,
                brightness: vl.brightness.min(max_bri),
                speed: vl.speed.min(max_spd),
                color,
                dazzle: is_zuoya_fixed_rainbow_mode(mode),
                option: 0,
            };
            kb.side_rgb = None;
            synced_any = true;
        }

        if !synced_any {
            return Err(format!(
                "{} did not answer VIA or Vendor Config probes",
                self.spec.display_name
            ));
        }

        self.state.online = true;
        if is_dongle {
            self.state.connection = ConnectionKind::Wireless1K;
            self.state.last_synced_label = "Live · 2.4G".into();
        } else {
            self.state.connection = ConnectionKind::Wired1K;
            self.state.last_synced_label = "Live · USB-C".into();
        }
        Ok(())
    }

    fn set_rgb(&mut self, mut rgb: KeyboardRgbState) -> Result<(), String> {
        rgb.mode = rgb.mode.min(self.spec.max_effect);
        rgb.brightness = rgb.brightness.min(self.spec.max_brightness);
        rgb.speed = rgb.speed.min(self.spec.max_speed);
        if is_zuoya_fixed_rainbow_mode(rgb.mode) {
            rgb.dazzle = true;
        }

        if self.transport.has_config() {
            self.ensure_config_loaded()?;
            let mut next = self
                .cached_config
                .clone()
                .ok_or_else(|| "Missing Zuoya config cache".to_string())?;
            next.apply_rgb(rgb);
            self.transport.write_config_block(&next)?;
            self.cached_config = Some(next);
            self.kb_mut().rgb = rgb;
            return Ok(());
        }

        if self.transport.has_via() && self.via_protocol >= VIA_PROTOCOL_V3 {
            let (hue, sat) = rgb_to_qmk_hs(rgb.color);
            self.transport.write_via_v3_lighting(ViaV3Lighting {
                brightness: rgb.brightness,
                effect: rgb.mode,
                speed: rgb.speed,
                hue,
                sat,
            })?;
            self.kb_mut().rgb = rgb;
            return Ok(());
        }

        Err(
            "RGB configuration requires USB-C cable (0xFF1C) or firmware V0112 (VIA v3)".into(),
        )
    }

    fn set_side_rgb(&mut self, side: KeyboardRgbState) -> Result<(), String> {
        if !self.spec.has_logo_led || !self.transport.has_config() {
            return Err("Logo LED configuration requires USB-C connection".into());
        }
        self.ensure_config_loaded()?;
        let mut next = self
            .cached_config
            .clone()
            .ok_or_else(|| "Missing Zuoya config cache".to_string())?;
        next.apply_side_rgb(side);
        self.transport.write_config_block(&next)?;
        self.cached_config = Some(next);
        // Mirror the exact requested KeyboardRgbState so write_queue optimistic matching succeeds.
        self.kb_mut().side_rgb = Some(side);
        Ok(())
    }

    fn set_options(&mut self, win_lock: bool) -> Result<(), String> {
        if !self.transport.has_config() {
            return Err("Win key lock requires USB-C connection (0xFF1C)".into());
        }
        self.ensure_config_loaded()?;
        let mut next = self
            .cached_config
            .clone()
            .ok_or_else(|| "Missing Zuoya config cache".to_string())?;
        next.set_win_lock(win_lock);
        self.transport.write_config_block(&next)?;
        self.cached_config = Some(next);
        self.kb_mut().win_key_lock = win_lock;
        Ok(())
    }

    fn set_key_binding(&mut self, layer: u8, matrix_index: u8, entry: [u8; 4]) -> Result<(), String> {
        if !self.transport.has_via() {
            return Err("Keymap remapping requires Zuoya VIA interface (0xFF60)".into());
        }
        let Some((row, col)) = self.spec.slot_to_rc(matrix_index) else {
            return Err(format!(
                "Invalid {} matrix slot {matrix_index}",
                self.spec.display_name
            ));
        };
        let via_proto = if self.via_protocol == 0 {
            VIA_PROTOCOL_V3
        } else {
            self.via_protocol
        };
        let kc = if layer == 1 && entry == [0; 4] {
            // Clearing a Layer-1 override restores pass-through to the Layer-0 binding.
            let base = self
                .kb()
                .keymap
                .get(matrix_index as usize)
                .copied()
                .unwrap_or([0; 4]);
            let base_kc = encode_via_keycode(base, via_proto);
            if base_kc == 0 {
                ZUOYA_KC_TRNS
            } else {
                base_kc
            }
        } else {
            encode_via_keycode(entry, via_proto)
        };

        self.transport.set_via_keycode(layer, row, col, kc)?;

        let kb = self.kb_mut();
        if layer == 1 {
            if let Some(slot) = kb.fn_keymap.get_mut(matrix_index as usize) {
                *slot = entry;
            }
        } else if let Some(slot) = kb.keymap.get_mut(matrix_index as usize) {
            *slot = entry;
            kb.sub_keymaps[0][matrix_index as usize] = entry;
        }
        Ok(())
    }

    fn factory_reset(&mut self) -> Result<(), String> {
        // 1. Reset lighting & Win-lock safely via RMW (preserves LCD frames & V0112 protocol selector)
        if self.transport.has_config() {
            self.ensure_config_loaded()?;
            if let Some(mut next) = self.cached_config.clone() {
                next.reset_user_settings_to_defaults();
                self.transport.write_config_block(&next)?;
                let has_logo_led = self.spec.has_logo_led;
                next.apply_to_state(self.kb_mut(), has_logo_led);
                self.cached_config = Some(next);
            }
        } else if self.transport.has_via() && self.via_protocol >= VIA_PROTOCOL_V3 {
            let (hue, sat) = rgb_to_qmk_hs((0x38, 0x98, 0xFF));
            self.transport.write_via_v3_lighting(ViaV3Lighting {
                brightness: self.spec.max_brightness,
                effect: 1,
                speed: 2,
                hue,
                sat,
            })?;
        }

        // 2. Restore modified Layer-0 and Layer-1 (Fn) keys back to factory defaults via VIA `0x05`
        if self.transport.has_via() {
            let via_proto = if self.via_protocol == 0 {
                VIA_PROTOCOL_V3
            } else {
                self.via_protocol
            };
            let current_kb = self.kb().clone();
            let default_kb = default_zuoya_state(
                self.spec.layout,
                self.spec.is_dongle_pid(self.state.product_id),
            );
            for row_defs in self.spec.layout_rows() {
                for cap in *row_defs {
                    let Some((r, c)) = self.spec.slot_to_rc(cap.slot) else {
                        continue;
                    };
                    let idx = cap.slot as usize;

                    let def_l0 = default_slot_entry(&default_kb, cap.slot);
                    let cur_l0 = current_kb.keymap.get(idx).copied().unwrap_or(def_l0);
                    let l0_changed = cur_l0 != def_l0;
                    if l0_changed {
                        let kc = encode_via_keycode(def_l0, via_proto);
                        if let Err(e) = self.transport.set_via_keycode(0, r, c, kc) {
                            let _ = self.sync_from_hardware();
                            return Err(format!(
                                "Factory reset failed restoring Layer 0 slot {} ({r},{c}): {e}",
                                cap.slot
                            ));
                        }
                    }

                    if cap.slot == self.spec.fn_slot {
                        continue;
                    }
                    let def_l1 = default_kb.fn_keymap.get(idx).copied().unwrap_or([0; 4]);
                    let cur_l1 = current_kb.fn_keymap.get(idx).copied().unwrap_or([0; 4]);
                    if cur_l1 != def_l1 || (l0_changed && def_l1 == [0; 4]) {
                        let kc1 = if def_l1 != [0; 4] {
                            encode_via_keycode(def_l1, via_proto)
                        } else {
                            let base_kc = encode_via_keycode(def_l0, via_proto);
                            if base_kc == 0 {
                                ZUOYA_KC_TRNS
                            } else {
                                base_kc
                            }
                        };
                        if let Err(e) = self.transport.set_via_keycode(1, r, c, kc1) {
                            let _ = self.sync_from_hardware();
                            return Err(format!(
                                "Factory reset failed restoring Layer 1 slot {} ({r},{c}): {e}",
                                cap.slot
                            ));
                        }
                    }
                }
            }
        }

        self.sync_from_hardware()?;
        Ok(())
    }
}

impl DeviceDriver for ZuoyaKeyboardDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn poll_status(&mut self) -> Result<(), String> {
        if self.transport.has_via() {
            match self.transport.get_via_protocol_version() {
                Ok(proto) => {
                    let was_offline = !self.state.online;
                    self.via_protocol = proto;
                    self.state.online = true;
                    if was_offline {
                        let _ = self.sync_from_hardware();
                    }
                    Ok(())
                }
                Err(_) if self.spec.is_dongle_pid(self.state.product_id) => {
                    self.state.online = false;
                    self.state.connection = ConnectionKind::Sleeping;
                    self.state.last_synced_label = "Sleeping · 2.4G".into();
                    Ok(())
                }
                Err(e) => Err(e),
            }
        } else {
            Ok(())
        }
    }

    fn poll_events(&mut self, _timeout_ms: i32) -> Vec<HardwareEvent> {
        Vec::new()
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        self.cached_config = None;
        self.sync_from_hardware()
    }

    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String> {
        match cmd {
            DeviceCommand::KbSetRgb { rgb, .. } => {
                self.set_rgb(rgb)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetSideRgb { rgb, .. } => {
                self.set_side_rgb(rgb)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetOptions { win_lock, .. } => {
                self.set_options(win_lock)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.set_key_binding(0, matrix_index, entry)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbSetFnKeyBinding {
                matrix_index,
                entry,
                ..
            } => {
                self.set_key_binding(1, matrix_index, entry)?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::KbFactoryReset { .. } => {
                self.factory_reset()?;
                Ok(CommandOutcome::dirty_with_notice(format!(
                    "{} settings restored to defaults",
                    self.spec.display_name
                )))
            }
            _ => Ok(CommandOutcome::unchanged()),
        }
    }
}

struct ZuoyaCandidateGroup<'a> {
    spec: &'static ZuoyaModelSpec,
    pid: u16,
    is_dongle: bool,
    serial: String,
    product_name: String,
    via_info: Option<&'a DeviceInfo>,
    config_info: Option<&'a DeviceInfo>,
}

/// Discover all connected Zuoya keyboards defined in [`super::catalog::ZUOYA_MODELS`].
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<Box<dyn DeviceDriver>> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();
    let mut groups: BTreeMap<(&'static str, u16, String), ZuoyaCandidateGroup<'_>> = BTreeMap::new();

    for info in api.device_list() {
        let vid = info.vendor_id();
        let pid = info.product_id();
        let Some((spec, is_dongle)) = find_model_by_vid_pid(vid, pid) else {
            continue;
        };

        let up = info.usage_page();
        let usage = info.usage();
        let is_via = up == spec.via_usage_page && (usage == spec.via_usage || usage == 0);
        let is_config = spec.config_usage_page.is_some_and(|cfg_up| up == cfg_up);
        if !is_via && !is_config {
            continue;
        }

        let serial = info.serial_number().unwrap_or_default().trim().to_string();
        let product = info
            .product_string()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(spec.display_name)
            .to_string();

        let entry = groups
            .entry((spec.id, pid, serial.clone()))
            .or_insert_with(|| ZuoyaCandidateGroup {
                spec,
                pid,
                is_dongle,
                serial,
                product_name: product,
                via_info: None,
                config_info: None,
            });
        if is_via && entry.via_info.is_none() {
            entry.via_info = Some(info);
        } else if is_config && entry.config_info.is_none() {
            entry.config_info = Some(info);
        }
    }

    let mut opened_vid_pids: HashSet<(u16, u16)> = HashSet::new();

    for (_, group) in groups {
        let spec = group.spec;
        let mut via_dev = None;
        let mut cfg_dev = None;

        if let Some(vi) = group.via_info {
            match api.open_path(vi.path()) {
                Ok(dev) => via_dev = Some(dev),
                Err(e) => {
                    let msg = e.to_string();
                    blocked.push(BlockedDevice {
                        product_name: format!("{} ({})", spec.display_name, group.product_name),
                        vendor_id: spec.vid,
                        product_id: group.pid,
                        protocol: "Zuoya VIA HID",
                        is_permission_error: is_permission_error(&msg),
                        reason: msg,
                    });
                }
            }
        }

        if let Some(ci) = group.config_info {
            match api.open_path(ci.path()) {
                Ok(dev) => cfg_dev = Some(dev),
                Err(e) => {
                    let msg = e.to_string();
                    blocked.push(BlockedDevice {
                        product_name: format!("{} ({})", spec.display_name, group.product_name),
                        vendor_id: spec.vid,
                        product_id: group.pid,
                        protocol: "Zuoya Config HID",
                        is_permission_error: is_permission_error(&msg),
                        reason: msg,
                    });
                }
            }
        }

        if via_dev.is_none() && cfg_dev.is_none() {
            continue;
        }

        let has_via = via_dev.is_some();
        let has_cfg = cfg_dev.is_some();
        let mut kb = default_zuoya_state(spec.layout, group.is_dongle);
        kb.supports_keymap = has_via;
        kb.supports_fn_layer = has_via;
        if !has_cfg || !spec.has_logo_led {
            kb.side_rgb = None;
        }

        let serial_label = if group.serial.is_empty() {
            format!("{}-{:04X}", spec.id.to_ascii_uppercase(), group.pid)
        } else {
            group.serial.clone()
        };
        let id = format!(
            "zuoya-{}-{:04x}-{:04x}-{}",
            spec.id, spec.vid, group.pid, serial_label
        );

        let state = DeviceState {
            id,
            name: spec.display_name.into(),
            product_name: if group.is_dongle {
                spec.dongle_product_label.into()
            } else {
                spec.wired_product_label.into()
            },
            vendor_id: spec.vid,
            product_id: group.pid,
            protocol: "Zuoya VIA + HID",
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection: if group.is_dongle {
                ConnectionKind::Wireless1K
            } else {
                ConnectionKind::Wired1K
            },
            online: true,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: if group.is_dongle {
                "2.4G VIA".into()
            } else {
                "USB-C VIA".into()
            },
            dongle_firmware: None,
            serial: serial_label,
            has_dpi_led: false,
            has_long_range: false,
            is_demo: false,
            settings: MouseSettings::default(),
            keyboard: Some(kb),
            last_synced_label: if group.is_dongle {
                "2.4G".into()
            } else {
                "USB-C".into()
            },
        };

        let mut driver = ZuoyaKeyboardDriver {
            spec,
            transport: ZuoyaTransport::new(via_dev, cfg_dev),
            state,
            via_protocol: 0,
            cached_config: None,
        };

        let _ = driver.sync_from_hardware();
        opened_vid_pids.insert((spec.vid, group.pid));
        drivers.push(Box::new(driver));
    }

    let opened_vec: Vec<(u16, u16)> = opened_vid_pids.into_iter().collect();
    retain_unopened_blocked(&mut blocked, &opened_vec);

    DiscoveryResult { drivers, blocked }
}
