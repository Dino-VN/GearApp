//! Native RongYuan HID driver for **Akko MOD 007 HE** and **MonsGeek FUN60 PRO**
//! keyboards implementing [`crate::providers::DeviceDriver`].

use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::device::keyboard::stale_socd_partners;
use crate::device::layout::default_slot_entry;
use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, DksConfig, KeyboardMacro,
    KeyboardProtocol, KeyboardRgbState, KeyboardSleepConfig, KeyboardState, MagneticKeyConfig,
    ModTapConfig, MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};

use super::catalog::{
    RONGYUAN_VIDS, default_keyboard_state, fallback_spec_for_vid_pid, is_dongle_vid_pid,
    lookup_model_by_device_id,
};
use super::protocol::{
    CMD_CALIBRATE_MIN, CMD_GET_DEVICE_ID, CMD_GET_FEATURE_LIST, CMD_GET_FN, CMD_GET_LEDPARAM,
    CMD_GET_MACRO, CMD_GET_MULTI_MAGNETISM, CMD_GET_RF_VER, CMD_GET_SLEDPARAM, CMD_RY_GET_BATTERY,
    CMD_RY_GET_KEYMAP, CMD_RY_GET_OPTIONS, CMD_RY_GET_POLLING, CMD_RY_GET_PROFILE,
    CMD_RY_GET_SLEEPTIME, CMD_RY_SET_FN, CMD_RY_SET_KEYMAP, CMD_RY_SET_MACRO, CMD_RY_SET_OPTIONS,
    CMD_RY_SET_POLLING, CMD_RY_SET_PROFILE, CMD_RY_SET_RESET, CMD_SET_MULTI_MAGNETISM,
    CMD_SET_SLEDPARAM, CMD_YC_GET_KEYMAP, CMD_YC_GET_MAG_MODE, CMD_YC_GET_OPTIONS,
    CMD_YC_GET_POLLING, CMD_YC_GET_PROFILE, CMD_YC_GET_SLEEPTIME, CMD_YC_GET_USB_VER_8K,
    CMD_YC_SET_FN_SIMPLE, CMD_YC_SET_MACRO, CMD_YC_SET_MAG_MODE, CMD_YC_SET_OPTIONS,
    CMD_YC_SET_POLLING, CMD_YC_SET_PROFILE, CMD_YC_SET_RESET, CMD_YC_SET_SINGLE_KEY, ChecksumMode,
    MAG_ACTUATION, MAG_BOTTOM_DZ, MAG_DKS_TRAVEL, MAG_DKS_TRIGGERS_GET, MAG_DKS_TRIGGERS_SET,
    MAG_MODE_AND_RT, MAG_MT_TIME, MAG_RELEASE, MAG_RT_PRESS, MAG_RT_RELEASE, MAG_SOCD_PARTNER,
    MAG_TOP_DZ, PAYLOAD_LEN, VENDOR_USAGE, VENDOR_USAGE_PAGE, apply_yc3121_preset_to_keys,
    decode_macro_buffer, decode_magnetism_travel_report, decode_polling_rate,
    decode_rgb_get_response, decode_sleep_time_response, encode_macro_buffer, encode_polling_rate,
    encode_rgb_set_packet, encode_rgb_set_packet_cmd, encode_sleep_time_packet, format_fw_u16,
    is_magnetism_echo, magnetism_report_payload, ry5088_raw_to_um10, um10_to_ry5088_raw,
    um10_to_yc3121_dz_raw, um10_to_yc3121_raw, yc3121_dz_raw_to_um10, yc3121_legacy_deadzone_raw,
    yc3121_legacy_deadzone_um10, yc3121_legacy_raw, yc3121_legacy_um10,
    yc3121_precision_from_version, yc3121_raw_to_um10, yc3121_travel_at,
    yc3121_uses_legacy_magnetism,
};
use super::transport::{RongYuanTransport, open_vendor_input_device};

/// Outcome of verifying a per-key / global travel write via `0xE5` readback.
enum ReadbackStatus {
    Verified,
    /// Firmware echoed the `0xE5` read request instead of returning the magnetic table.
    /// The write packet was already sent; surface a non-error notice to the UI.
    Unavailable,
}

pub struct RongYuanKeyboardDriver {
    transport: RongYuanTransport,
    /// Optional vendor input interface (`usage_page = 0xFFFF`, `usage = 0x01`, Report ID `0x05`)
    /// used to receive unsolicited real-time `0x1B` Hall Effect travel reports.
    vendor_input: Option<HidDevice>,
    /// True while real-time `0x1B` magnetism travel reporting is enabled on firmware.
    magnetism_report_active: bool,
    state: DeviceState,
    usb_fw_u16: u16,
    rf_fw_u16: u16,
    /// True when a wired USB-C cable for this same keyboard is also plugged in simultaneously.
    has_wired_sibling: bool,
    /// True only on physical models that actually have an edge/side LED strip.
    has_side_led: bool,
}

impl Drop for RongYuanKeyboardDriver {
    fn drop(&mut self) {
        if self.magnetism_report_active {
            let _ = self
                .transport
                .send_cmd(&magnetism_report_payload(false), ChecksumMode::Bit7);
            self.magnetism_report_active = false;
        }
    }
}

impl RongYuanKeyboardDriver {
    fn kb(&self) -> &KeyboardState {
        self.state
            .keyboard
            .as_ref()
            .expect("RongYuanKeyboardDriver always has keyboard state")
    }

    fn kb_mut(&mut self) -> &mut KeyboardState {
        self.state
            .keyboard
            .as_mut()
            .expect("RongYuanKeyboardDriver always has keyboard state")
    }

    fn probe_versions_and_precision(&mut self) -> Result<(), String> {
        let proto = self.kb().proto;
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_DEVICE_ID], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_DEVICE_ID
                {
                    let usb_v = u16::from_le_bytes([r[7], r[8]]);
                    if usb_v != 0 {
                        self.usb_fw_u16 = usb_v;
                    }
                }
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_RF_VER], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_RF_VER
                {
                    self.rf_fw_u16 = u16::from_le_bytes([r[1], r[2]]);
                }
                let mut scale = {
                    let ver = if self.rf_fw_u16 != 0 {
                        self.rf_fw_u16
                    } else {
                        self.usb_fw_u16
                    };
                    if ver >= 0x0500 {
                        200
                    } else if ver >= 0x0300 {
                        100
                    } else if ver > 0 {
                        10
                    } else {
                        100
                    }
                };
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_FEATURE_LIST], ChecksumMode::Bit7)
                    && r[1] == 0xAA
                {
                    scale = match r[2] {
                        0 => 100,
                        1 => 200,
                        2 => 1000,
                        _ => scale,
                    };
                }
                let ver_eff = if self.rf_fw_u16 != 0 {
                    self.rf_fw_u16
                } else {
                    self.usb_fw_u16
                };
                let kb = self.kb_mut();
                kb.travel_scale = scale;
                kb.travel_step_um10 = if scale >= 100 { 1 } else { 10 };
                kb.supports_top_deadzone = ver_eff >= 0x0400 || scale >= 100;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                if !self.transport.is_dongle && self.kb().supported_polling_rates.contains(&8000) {
                    if let Ok(r) = self
                        .transport
                        .query_cmd(&[CMD_YC_GET_USB_VER_8K], ChecksumMode::Bit7)
                        && r[0] == CMD_YC_GET_USB_VER_8K
                    {
                        let v = u16::from_le_bytes([r[1], r[2]]);
                        if v != 0 {
                            self.usb_fw_u16 = v;
                        }
                    }
                    if let Ok(r) = self
                        .transport
                        .query_cmd(&[CMD_GET_RF_VER], ChecksumMode::Bit7)
                        && r[0] == CMD_GET_RF_VER
                    {
                        let v = u16::from_le_bytes([r[1], r[2]]);
                        if v != 0 {
                            self.rf_fw_u16 = v;
                        }
                    }
                } else if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_GET_RF_VER], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_RF_VER
                {
                    let v = u16::from_le_bytes([r[1], r[2]]);
                    if v != 0 {
                        self.usb_fw_u16 = v;
                    }
                }
                // Akko's official driver selects magnetic precision from the
                // effective USB/RF firmware version. YC3121 travel packets use
                // this precision and are two-byte little-endian values.
                let ver_eff = if self.rf_fw_u16 != 0 {
                    self.rf_fw_u16
                } else {
                    self.usb_fw_u16
                };
                let scale = yc3121_precision_from_version(ver_eff);
                let kb = self.kb_mut();
                kb.travel_scale = scale;
                kb.travel_step_um10 = if scale >= 100 { 1 } else { 10 };
                kb.supports_top_deadzone = ver_eff >= 0x0400 || scale >= 100;
            }
        }
        if self.usb_fw_u16 != 0 {
            self.state.firmware = format_fw_u16(self.usb_fw_u16);
        }
        if self.rf_fw_u16 != 0 {
            self.state.dongle_firmware = Some(format_fw_u16(self.rf_fw_u16));
        }
        Ok(())
    }

    fn read_battery_and_online(&mut self) -> Result<(), String> {
        if self.transport.is_dongle {
            let st = self.transport.poll_dongle_status()?;
            self.state.online = st.kb_online;
            if st.kb_online {
                self.state.battery = Some(st.kb_battery);
            }
        } else {
            self.state.online = true;
        }

        if self.state.online
            && self.kb().proto == KeyboardProtocol::Ry5088
            && let Ok(r) = self
                .transport
                .query_cmd(&[CMD_RY_GET_BATTERY], ChecksumMode::Bit7)
            && r[0] == CMD_RY_GET_BATTERY
            && r[1] <= 100
        {
            if r[1] > 0 || self.state.battery.is_none() {
                self.state.battery = Some(r[1]);
            }
            self.state.charging = r[2] == 1;
        }
        Ok(())
    }

    fn read_magnetism_pages(&mut self, sub_cmd: u8, pages: u8) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity((pages as usize) * PAYLOAD_LEN);
        for page in 0..pages {
            let req = [CMD_GET_MULTI_MAGNETISM, sub_cmd, 0x01, page];
            let r = self.transport.query_cmd(&req, ChecksumMode::Bit7)?;
            if is_magnetism_echo(&req, &r) {
                return Err("0xE5 echoed request packet".into());
            }
            out.extend_from_slice(&r);
        }
        Ok(out)
    }

    fn ensure_yc3121_custom_mode(&mut self) -> Result<(), String> {
        // Akko/YC3121 quirk: the four magnetic presets are firmware-owned
        // profiles. Per-key packets can be acknowledged while a preset is
        // active, yet the preset continues to win over the edited key. Any
        // per-key magnetic or advanced-key write must enter Custom first.
        if self.kb().proto == KeyboardProtocol::Yc3121 && self.kb().mag_preset_mode != Some(3) {
            self.transport
                .send_cmd(&[CMD_YC_SET_MAG_MODE, 3], ChecksumMode::Bit7)?;
            thread::sleep(Duration::from_millis(150));
            self.kb_mut().mag_preset_mode = Some(3);
        }
        Ok(())
    }

    fn write_magnetism_bulk(
        &mut self,
        sub_cmd: u8,
        data: &[u8],
        commit: bool,
    ) -> Result<(), String> {
        let chunks: Vec<&[u8]> = data.chunks(56).collect();
        let total = chunks.len();
        for (idx, chunk) in chunks.into_iter().enumerate() {
            let is_last = commit && (idx + 1 == total);
            let mut payload = [0u8; PAYLOAD_LEN];
            payload[0] = CMD_SET_MULTI_MAGNETISM;
            payload[1] = sub_cmd;
            payload[2] = 0x01; // bulk
            payload[3] = idx as u8;
            payload[4] = if is_last { 1 } else { 0 };
            payload[8..8 + chunk.len()].copy_from_slice(chunk);
            self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        }
        Ok(())
    }

    fn write_magnetism_single(
        &mut self,
        sub_cmd: u8,
        matrix_index: u8,
        val_bytes: &[u8],
        commit: bool,
    ) -> Result<(), String> {
        let mut payload = [0u8; PAYLOAD_LEN];
        payload[0] = CMD_SET_MULTI_MAGNETISM;
        payload[1] = sub_cmd;
        payload[2] = 0x00; // single key
        payload[3] = matrix_index;
        payload[4] = if commit { 1 } else { 0 };
        let n = val_bytes.len().min(56);
        payload[8..8 + n].copy_from_slice(&val_bytes[..n]);
        self.transport.send_cmd(&payload, ChecksumMode::Bit7)
    }

    /// Read back the two travel fields after a per-key write. The RongYuan
    /// write command has no acknowledgement payload, so a successful USB send
    /// alone cannot prove that firmware accepted the setting. This explicit
    /// readback turns the silent Akko snap-back into a visible error.
    fn verify_key_travel_write(
        &mut self,
        idx: usize,
        expected_actuation: u16,
        expected_release: u16,
    ) -> Result<ReadbackStatus, String> {
        let proto = self.kb().proto;
        let scale = self.kb().travel_scale;
        let pages = match proto {
            KeyboardProtocol::Ry5088 => 4,
            // Legacy YC3121 stores one byte per matrix slot, so two 64-byte
            // pages cover the 128-slot magnetic table. Newer precision
            // firmware stores two bytes per slot and needs four pages.
            KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => 2,
            KeyboardProtocol::Yc3121 => 4,
            KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => 2,
        };
        let actual_actuation = match self.read_magnetism_pages(MAG_ACTUATION, pages) {
            Err(e) if e.contains("echoed request packet") => {
                // Some YC3121/Akko firmware revisions echo 0xE5 reads instead
                // of returning the magnetic table. The write packet has
                // already been sent, so this is an unavailable readback path,
                // not proof that the write was rejected.
                return Ok(ReadbackStatus::Unavailable);
            }
            result => result?,
        };
        let actual_release = match self.read_magnetism_pages(MAG_RELEASE, pages) {
            Err(e) if e.contains("echoed request packet") => {
                return Ok(ReadbackStatus::Unavailable);
            }
            result => result?,
        };
        let (expected_a, expected_r, actual_a, actual_r) = match proto {
            KeyboardProtocol::Ry5088 => {
                let a = um10_to_ry5088_raw(expected_actuation, scale).to_le_bytes();
                let r = um10_to_ry5088_raw(expected_release, scale).to_le_bytes();
                let off = idx.saturating_mul(2);
                if off + 1 >= actual_actuation.len() || off + 1 >= actual_release.len() {
                    return Err(format!("Keyboard readback is missing key {}", idx + 1));
                }
                (
                    u16::from_le_bytes(a),
                    u16::from_le_bytes(r),
                    u16::from_le_bytes([actual_actuation[off], actual_actuation[off + 1]]),
                    u16::from_le_bytes([actual_release[off], actual_release[off + 1]]),
                )
            }
            KeyboardProtocol::Yc3121 => {
                if yc3121_uses_legacy_magnetism(scale) {
                    if idx >= actual_actuation.len() || idx >= actual_release.len() {
                        return Err(format!("Keyboard readback is missing key {}", idx + 1));
                    }
                    (
                        yc3121_legacy_raw(expected_actuation) as u16,
                        yc3121_legacy_raw(expected_release) as u16,
                        actual_actuation[idx] as u16,
                        actual_release[idx] as u16,
                    )
                } else {
                    let actual_a = yc3121_travel_at(&actual_actuation, idx)
                        .ok_or_else(|| format!("Keyboard readback is missing key {}", idx + 1))?;
                    let actual_r = yc3121_travel_at(&actual_release, idx)
                        .ok_or_else(|| format!("Keyboard readback is missing key {}", idx + 1))?;
                    (
                        um10_to_yc3121_raw(expected_actuation, scale),
                        um10_to_yc3121_raw(expected_release, scale),
                        actual_a,
                        actual_r,
                    )
                }
            }
            KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                if idx >= actual_actuation.len() || idx >= actual_release.len() {
                    return Err(format!("Keyboard readback is missing key {}", idx + 1));
                }
                (
                    um10_to_yc3121_raw(expected_actuation, 10).min(255),
                    um10_to_yc3121_raw(expected_release, 10).min(255),
                    actual_actuation[idx] as u16,
                    actual_release[idx] as u16,
                )
            }
        };
        if expected_a != actual_a || expected_r != actual_r {
            return Err(format!(
                "Keyboard rejected key {} travel (wanted press {:.2} mm / lift {:.2} mm, read {:.2} mm / {:.2} mm)",
                idx + 1,
                expected_actuation as f32 / 100.0,
                expected_release as f32 / 100.0,
                match proto {
                    KeyboardProtocol::Ry5088 => ry5088_raw_to_um10(actual_a, scale) as f32 / 100.0,
                    KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => {
                        yc3121_legacy_um10(actual_a as u8) as f32 / 100.0
                    }
                    KeyboardProtocol::Yc3121 => yc3121_raw_to_um10(actual_a, scale) as f32 / 100.0,
                    KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                        yc3121_raw_to_um10(actual_a, 10) as f32 / 100.0
                    }
                },
                match proto {
                    KeyboardProtocol::Ry5088 => ry5088_raw_to_um10(actual_r, scale) as f32 / 100.0,
                    KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => {
                        yc3121_legacy_um10(actual_r as u8) as f32 / 100.0
                    }
                    KeyboardProtocol::Yc3121 => yc3121_raw_to_um10(actual_r, scale) as f32 / 100.0,
                    KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                        yc3121_raw_to_um10(actual_r, 10) as f32 / 100.0
                    }
                },
            ));
        }
        Ok(ReadbackStatus::Verified)
    }

    fn write_sub_key_binding(
        &mut self,
        son_profile: u8,
        matrix_index: u8,
        entry: [u8; 4],
        commit: bool,
    ) -> Result<(), String> {
        let idx = (matrix_index as usize).min(127);
        let son = son_profile.min(3);
        let proto = self.kb().proto;
        let profile = self.kb().profile_index;
        let mut payload = [0u8; PAYLOAD_LEN];
        match proto {
            KeyboardProtocol::Ry5088 => {
                payload[0] = CMD_RY_SET_KEYMAP;
                payload[1] = profile;
                payload[2] = idx as u8;
                payload[5] = if commit { 1 } else { 0 };
                payload[6] = son;
                payload[8..12].copy_from_slice(&entry);
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                payload[0] = CMD_YC_SET_SINGLE_KEY;
                payload[1] = profile.saturating_mul(4) + son;
                payload[2] = idx as u8;
                payload[8..12].copy_from_slice(&entry);
            }
        }
        self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        if matches!(
            proto,
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro
        ) {
            // Verified on live Akko MOD 007B V3 HE (YC3121 RF v2.00): each 0x13 single-key
            // write erases/programs NOR flash (~150-300 ms). Waiting <150 ms drops subsequent
            // writes and leaves the keymap/magnetism queue jammed.
            thread::sleep(Duration::from_millis(350));
        }
        let kb = self.kb_mut();
        kb.sub_keymaps[son as usize][idx] = entry;
        if son == 0 {
            kb.keymap[idx] = entry;
        }
        Ok(())
    }

    fn settle_yc3121_commit(&self) {
        if matches!(
            self.kb().proto,
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro
        ) {
            thread::sleep(Duration::from_millis(150));
        }
    }

    fn clear_stale_socd_partners(&mut self, slots: &[usize]) -> Result<(), String> {
        let stale = stale_socd_partners(self.kb(), slots);
        for partner in stale {
            let rt_bit = if self.kb().keys[partner].rapid_trigger {
                0x80
            } else {
                0x00
            };
            self.write_magnetism_single(MAG_MODE_AND_RT, partner as u8, &[rt_bit], false)?;
            self.write_magnetism_single(MAG_SOCD_PARTNER, partner as u8, &[0], false)?;
            let kb = self.kb_mut();
            kb.keys[partner].mode = 0;
            kb.keys[partner].socd_partner = 0xFF;
        }
        Ok(())
    }

    fn refresh_fn_keymap(&mut self) -> Result<(), String> {
        let proto = self.kb().proto;
        let sys: u8 = if self.kb().mac_mode { 1 } else { 0 };
        let mut fn_raw = Vec::with_capacity(512);
        let mut ok = true;
        for page in 0u8..8 {
            let res = match proto {
                KeyboardProtocol::Ry5088 => self
                    .transport
                    .query_cmd(&[CMD_GET_FN, sys, 0, 0xFF, page], ChecksumMode::Bit7),
                KeyboardProtocol::Yc3121
                | KeyboardProtocol::RoyalKludge
                | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => self
                    .transport
                    .query_cmd(&[CMD_GET_FN, 0, page], ChecksumMode::Bit7),
            };
            match res {
                Ok(r) => fn_raw.extend_from_slice(&r),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && fn_raw.len() >= 512 && fn_raw.iter().any(|&b| b != 0) {
            let kb = self.kb_mut();
            kb.fn_keymap[..128].copy_from_slice(&fn_raw.as_chunks::<4>().0[..128]);
        }
        Ok(())
    }

    fn refresh_referenced_macros(&mut self) -> Result<(), String> {
        let mut slots: Vec<u8> = self
            .kb()
            .keymap
            .iter()
            .chain(self.kb().fn_keymap.iter())
            .filter(|e| e[0] == 9)
            .map(|e| e[2].min(15))
            .collect();
        slots.sort_unstable();
        slots.dedup();
        if slots.is_empty() {
            return Ok(());
        }
        let mut loaded = Vec::with_capacity(slots.len());
        for slot in slots {
            let mut raw = Vec::with_capacity(256);
            let mut ok = true;
            for page in 0u8..4 {
                match self
                    .transport
                    .query_cmd(&[CMD_GET_MACRO, slot, page], ChecksumMode::Bit7)
                {
                    Ok(r) => {
                        let all_zero = r.iter().all(|&b| b == 0);
                        raw.extend_from_slice(&r);
                        if all_zero {
                            break;
                        }
                    }
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                loaded.push(decode_macro_buffer(slot, &raw));
            }
        }
        if !loaded.is_empty() {
            self.kb_mut().macros = loaded;
        }
        Ok(())
    }

    fn refresh_magnetism_and_keymap(&mut self) -> Result<(), String> {
        let proto = self.kb().proto;
        let scale = self.kb().travel_scale;
        let profile = self.kb().profile_index;
        let supports_top_dz = self.kb().supports_top_deadzone;

        // 1. Read Layer-0 keymap (8 pages × 64B = 512B = 128 × 4B)
        let mut keymap_raw = Vec::with_capacity(512);
        let mut km_ok = true;
        for page in 0u8..8 {
            let res = match proto {
                KeyboardProtocol::Ry5088 => self.transport.query_cmd(
                    &[CMD_RY_GET_KEYMAP, profile, 0xFF, page, 0],
                    ChecksumMode::Bit7,
                ),
                KeyboardProtocol::Yc3121
                | KeyboardProtocol::RoyalKludge
                | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => self.transport.query_cmd(
                    &[CMD_YC_GET_KEYMAP, profile.saturating_mul(4), page],
                    ChecksumMode::Bit7,
                ),
            };
            match res {
                Ok(r) => keymap_raw.extend_from_slice(&r),
                Err(_) => {
                    km_ok = false;
                    break;
                }
            }
        }
        if km_ok && keymap_raw.len() >= 512 {
            let has_any = keymap_raw.iter().any(|&b| b != 0);
            if has_any {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let off = i * 4;
                    let entry = [
                        keymap_raw[off],
                        keymap_raw[off + 1],
                        keymap_raw[off + 2],
                        keymap_raw[off + 3],
                    ];
                    kb.keymap[i] = entry;
                    kb.sub_keymaps[0][i] = entry;
                }
            }
        }

        // DKS and Mod-Tap use the three additional son-profiles. Read all four
        // profiles and retain best-effort behavior for firmware that does not expose them.
        for son in 1u8..4 {
            let mut sub_raw = Vec::with_capacity(512);
            let mut sub_ok = true;
            for page in 0u8..8 {
                let res = match proto {
                    KeyboardProtocol::Ry5088 => self.transport.query_cmd(
                        &[CMD_RY_GET_KEYMAP, profile, 0xFF, page, son],
                        ChecksumMode::Bit7,
                    ),
                    KeyboardProtocol::Yc3121
                    | KeyboardProtocol::RoyalKludge
                    | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => self.transport.query_cmd(
                        &[CMD_YC_GET_KEYMAP, profile.saturating_mul(4) + son, page],
                        ChecksumMode::Bit7,
                    ),
                };
                match res {
                    Ok(r) => sub_raw.extend_from_slice(&r),
                    Err(_) => {
                        sub_ok = false;
                        break;
                    }
                }
            }
            if sub_ok && sub_raw.len() >= 512 {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let off = i * 4;
                    kb.sub_keymaps[son as usize][i] = [
                        sub_raw[off],
                        sub_raw[off + 1],
                        sub_raw[off + 2],
                        sub_raw[off + 3],
                    ];
                }
            }
        }

        // 2. Read YC3121 hardware magnetic preset mode (0x9D)
        if proto == KeyboardProtocol::Yc3121
            && let Ok(r) = self
                .transport
                .query_cmd(&[CMD_YC_GET_MAG_MODE], ChecksumMode::Bit7)
            && r[0] == CMD_YC_GET_MAG_MODE
            && r[1] <= 3
        {
            self.kb_mut().mag_preset_mode = Some(r[1]);
        }

        // 3. Read Hall Effect parameters via 0xE5 (skip / fall back cleanly if echoed)
        let travel_pages = match proto {
            KeyboardProtocol::Ry5088 => 4,
            KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => 2,
            KeyboardProtocol::Yc3121 => 4,
            KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => 2,
        };
        let ap_res = self.read_magnetism_pages(MAG_ACTUATION, travel_pages);
        if let Ok(ap_bytes) = ap_res {
            self.kb_mut().per_key_magnetism_supported = true;
            let kb = self.kb_mut();
            for i in 0..128 {
                let um10 = match proto {
                    KeyboardProtocol::Ry5088 if i * 2 + 1 < ap_bytes.len() => {
                        let raw = u16::from_le_bytes([ap_bytes[i * 2], ap_bytes[i * 2 + 1]]);
                        if raw == 0 {
                            kb.keys[i].actuation_um10
                        } else {
                            ry5088_raw_to_um10(raw, scale)
                        }
                    }
                    KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => ap_bytes
                        .get(i)
                        .map(|&raw| yc3121_legacy_um10(raw))
                        .unwrap_or(kb.keys[i].actuation_um10),
                    KeyboardProtocol::Yc3121 => yc3121_travel_at(&ap_bytes, i)
                        .map(|raw| yc3121_raw_to_um10(raw, scale))
                        .unwrap_or(kb.keys[i].actuation_um10),
                    _ => kb.keys[i].actuation_um10,
                };
                kb.keys[i].actuation_um10 = um10.clamp(kb.min_travel_um10, kb.max_travel_um10);
            }
            // Akko exposes independent absolute press/lift travel in
            // `MAG_ACTUATION` and `MAG_RELEASE`. Do not confuse this with the
            // separate relative Rapid Trigger release field below.
            if let Ok(release_bytes) = self.read_magnetism_pages(MAG_RELEASE, travel_pages) {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let um10 = match proto {
                        KeyboardProtocol::Ry5088 if i * 2 + 1 < release_bytes.len() => {
                            let raw = u16::from_le_bytes([
                                release_bytes[i * 2],
                                release_bytes[i * 2 + 1],
                            ]);
                            if raw == 0 {
                                kb.keys[i].release_um10
                            } else {
                                ry5088_raw_to_um10(raw, scale)
                            }
                        }
                        KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => {
                            release_bytes
                                .get(i)
                                .map(|&raw| yc3121_legacy_um10(raw))
                                .unwrap_or(kb.keys[i].release_um10)
                        }
                        KeyboardProtocol::Yc3121 => yc3121_travel_at(&release_bytes, i)
                            .map(|raw| yc3121_raw_to_um10(raw, scale))
                            .unwrap_or(kb.keys[i].release_um10),
                        _ => kb.keys[i].release_um10,
                    };
                    kb.keys[i].release_um10 = um10.clamp(kb.min_travel_um10, kb.max_travel_um10);
                }
            }
            if let Ok(rt_p) = self.read_magnetism_pages(MAG_RT_PRESS, travel_pages) {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let um10 = match proto {
                        KeyboardProtocol::Ry5088 if i * 2 + 1 < rt_p.len() => {
                            let raw = u16::from_le_bytes([rt_p[i * 2], rt_p[i * 2 + 1]]);
                            if raw == 0 {
                                kb.keys[i].rt_press_um10
                            } else {
                                ry5088_raw_to_um10(raw, scale)
                            }
                        }
                        KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => rt_p
                            .get(i)
                            .map(|&raw| yc3121_legacy_um10(raw))
                            .unwrap_or(kb.keys[i].rt_press_um10),
                        KeyboardProtocol::Yc3121 => yc3121_travel_at(&rt_p, i)
                            .map(|raw| yc3121_raw_to_um10(raw, scale))
                            .unwrap_or(kb.keys[i].rt_press_um10),
                        _ => kb.keys[i].rt_press_um10,
                    };
                    kb.keys[i].rt_press_um10 = um10.clamp(kb.travel_step_um10, 250);
                }
            }
            if let Ok(rt_r) = self.read_magnetism_pages(MAG_RT_RELEASE, travel_pages) {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let um10 = match proto {
                        KeyboardProtocol::Ry5088 if i * 2 + 1 < rt_r.len() => {
                            let raw = u16::from_le_bytes([rt_r[i * 2], rt_r[i * 2 + 1]]);
                            if raw == 0 {
                                kb.keys[i].rt_release_um10
                            } else {
                                ry5088_raw_to_um10(raw, scale)
                            }
                        }
                        KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => rt_r
                            .get(i)
                            .map(|&raw| yc3121_legacy_um10(raw))
                            .unwrap_or(kb.keys[i].rt_release_um10),
                        KeyboardProtocol::Yc3121 => yc3121_travel_at(&rt_r, i)
                            .map(|raw| yc3121_raw_to_um10(raw, scale))
                            .unwrap_or(kb.keys[i].rt_release_um10),
                        _ => kb.keys[i].rt_release_um10,
                    };
                    kb.keys[i].rt_release_um10 = um10.clamp(kb.travel_step_um10, 250);
                }
            }
            if let Ok(dz_bytes) = self.read_magnetism_pages(MAG_BOTTOM_DZ, travel_pages) {
                let kb = self.kb_mut();
                for i in 0..128 {
                    let um10 = match proto {
                        KeyboardProtocol::Ry5088 if i * 2 + 1 < dz_bytes.len() => {
                            let raw = u16::from_le_bytes([dz_bytes[i * 2], dz_bytes[i * 2 + 1]]);
                            ry5088_raw_to_um10(raw, scale)
                        }
                        KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => dz_bytes
                            .get(i)
                            .map(|&raw| yc3121_legacy_deadzone_um10(raw))
                            .unwrap_or(kb.keys[i].bottom_deadzone_um10),
                        KeyboardProtocol::Yc3121 => yc3121_travel_at(&dz_bytes, i)
                            .map(|raw| yc3121_dz_raw_to_um10(raw, scale))
                            .unwrap_or(kb.keys[i].bottom_deadzone_um10),
                        _ => kb.keys[i].bottom_deadzone_um10,
                    };
                    kb.keys[i].bottom_deadzone_um10 = um10.min(100);
                }
                // Akko limits release travel to full travel minus the bottom
                // deadzone. Keep the decoded lift value in that same range.
                for k in &mut kb.keys {
                    let hi = kb.max_travel_um10.saturating_sub(k.bottom_deadzone_um10);
                    k.release_um10 = k
                        .release_um10
                        .max(kb.min_travel_um10)
                        .min(hi.max(kb.min_travel_um10));
                }
            }
            if let Ok(mode_bytes) = self.read_magnetism_pages(MAG_MODE_AND_RT, 2) {
                let mut has_dks = false;
                let mut has_mt = false;
                {
                    let kb = self.kb_mut();
                    for i in 0..128.min(mode_bytes.len()) {
                        kb.keys[i].rapid_trigger = (mode_bytes[i] & 0x80) != 0;
                        kb.keys[i].mode = mode_bytes[i] & 0x7F;
                        if kb.keys[i].mode == 2 {
                            has_dks = true;
                        } else if kb.keys[i].mode == 3 {
                            has_mt = true;
                        }
                    }
                }
                if has_dks {
                    if let Ok(dks_t) = self.read_magnetism_pages(MAG_DKS_TRAVEL, travel_pages) {
                        let kb = self.kb_mut();
                        for i in 0..128 {
                            let um10 = match proto {
                                KeyboardProtocol::Ry5088 if i * 2 + 1 < dks_t.len() => {
                                    let raw = u16::from_le_bytes([dks_t[i * 2], dks_t[i * 2 + 1]]);
                                    if raw == 0 {
                                        kb.keys[i].dks_travel_um10
                                    } else {
                                        ry5088_raw_to_um10(raw, scale)
                                    }
                                }
                                KeyboardProtocol::Yc3121
                                    if yc3121_uses_legacy_magnetism(scale) =>
                                {
                                    dks_t
                                        .get(i)
                                        .map(|&raw| ((raw as u16 + 2) * 10).min(u16::MAX))
                                        .unwrap_or(kb.keys[i].dks_travel_um10)
                                }
                                KeyboardProtocol::Yc3121 => yc3121_travel_at(&dks_t, i)
                                    .map(|raw| yc3121_raw_to_um10(raw, scale))
                                    .unwrap_or(kb.keys[i].dks_travel_um10),
                                _ => kb.keys[i].dks_travel_um10,
                            };
                            kb.keys[i].dks_travel_um10 =
                                um10.clamp(kb.min_travel_um10, kb.max_travel_um10);
                        }
                    }
                    if let Ok(trig) = self.read_magnetism_pages(MAG_DKS_TRIGGERS_GET, 8)
                        && trig.len() >= 512
                    {
                        let kb = self.kb_mut();
                        for i in 0..128 {
                            kb.keys[i].dks_triggers =
                                [trig[i], trig[128 + i], trig[256 + i], trig[384 + i]];
                        }
                    }
                }
                if has_mt && let Ok(mt_b) = self.read_magnetism_pages(MAG_MT_TIME, travel_pages) {
                    let kb = self.kb_mut();
                    for i in 0..128 {
                        let ms = match proto {
                            KeyboardProtocol::Ry5088 if i * 2 + 1 < mt_b.len() => {
                                u16::from_le_bytes([mt_b[i * 2], mt_b[i * 2 + 1]]) * 10
                            }
                            KeyboardProtocol::Yc3121 if i < mt_b.len() => (mt_b[i] as u16) * 10,
                            _ => kb.keys[i].mt_time_ms,
                        };
                        if ms > 0 {
                            kb.keys[i].mt_time_ms = ms.clamp(10, 2000);
                        }
                    }
                }
            }
            if let Ok(socd_bytes) = self.read_magnetism_pages(MAG_SOCD_PARTNER, 2) {
                let kb = self.kb_mut();
                for i in 0..128.min(socd_bytes.len()) {
                    kb.keys[i].socd_partner = if kb.keys[i].mode == 7 {
                        socd_bytes[i]
                    } else {
                        0xFF
                    };
                }
            }
            if supports_top_dz
                && matches!(proto, KeyboardProtocol::Ry5088 | KeyboardProtocol::Yc3121)
                && let Ok(top_dz) = self.read_magnetism_pages(MAG_TOP_DZ, 2)
            {
                let kb = self.kb_mut();
                for i in 0..128.min(top_dz.len()) {
                    kb.keys[i].top_deadzone_um10 = match proto {
                        KeyboardProtocol::Ry5088 => ry5088_raw_to_um10(top_dz[i] as u16, scale),
                        KeyboardProtocol::Yc3121 => yc3121_raw_to_um10(top_dz[i] as u16, scale),
                        KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => 0,
                    }
                    .min(100);
                }
            }
        } else if proto == KeyboardProtocol::Yc3121 {
            // YC3121 echoed 0xE5 (either hardware preset mode is active or firmware < v2.00).
            let fw_ver = if self.kb().supported_polling_rates.contains(&8000) {
                self.rf_fw_u16
            } else {
                self.usb_fw_u16
            };
            let preset = self.kb().mag_preset_mode.unwrap_or(0);
            let kb = self.kb_mut();
            kb.per_key_magnetism_supported = fw_ver >= 0x0200;
            apply_yc3121_preset_to_keys(kb, preset);
        }
        Ok(())
    }

    fn refresh_full_internal(&mut self) -> Result<(), String> {
        self.read_battery_and_online()?;
        if !self.state.online {
            self.state.last_synced_label = "Sleeping".into();
            return Ok(());
        }

        let _ = self.probe_versions_and_precision();
        let proto = self.kb().proto;

        // Profile
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_RY_GET_PROFILE], ChecksumMode::Bit7)
                {
                    self.kb_mut().profile_index = r[1].min(3);
                }
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_YC_GET_PROFILE], ChecksumMode::Bit7)
                {
                    self.kb_mut().profile_index = (r[1] / 4).min(3);
                }
            }
        }

        // Polling rate
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_RY_GET_POLLING], ChecksumMode::Bit7)
                {
                    self.kb_mut().polling_rate_hz = decode_polling_rate(proto, r[2]);
                }
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                if self.kb().supported_polling_rates.contains(&8000)
                    && let Ok(r) = self
                        .transport
                        .query_cmd(&[CMD_YC_GET_POLLING, 0], ChecksumMode::Bit7)
                    && r[0] == CMD_YC_GET_POLLING
                {
                    self.kb_mut().polling_rate_hz = decode_polling_rate(proto, r[2]);
                }
            }
        }

        // RGB backlight
        if let Ok(r) = self
            .transport
            .query_cmd(&[CMD_GET_LEDPARAM], ChecksumMode::Bit7)
            && r[0] == CMD_GET_LEDPARAM
            && let Some(rgb) = decode_rgb_get_response(&r)
        {
            self.kb_mut().rgb = rgb;
        }

        // Side-strip RGB (0x88) — only query on physical models that actually have side LEDs.
        // RongYuan firmware keeps a dummy 0x88 EEPROM slot even on keyboards without side strips
        // (such as Akko MOD 007 HE and MonsGeek FUN60).
        if self.has_side_led {
            if let Ok(r) = self
                .transport
                .query_cmd(&[CMD_GET_SLEDPARAM], ChecksumMode::Bit7)
                && r[0] == CMD_GET_SLEDPARAM
                && !is_magnetism_echo(&[CMD_GET_SLEDPARAM], &r)
                && let Some(srgb) = decode_rgb_get_response(&r)
            {
                self.kb_mut().side_rgb = Some(srgb);
            }
        } else {
            self.kb_mut().side_rgb = None;
        }

        // Wireless sleep timers (0x91 RY5088 / 0x92 YC3121)
        let sleep_cmd = match proto {
            KeyboardProtocol::Ry5088 => CMD_RY_GET_SLEEPTIME,
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                CMD_YC_GET_SLEEPTIME
            }
        };
        if let Ok(r) = self.transport.query_cmd(&[sleep_cmd], ChecksumMode::Bit7)
            && let Some(sl) = decode_sleep_time_response(proto, &r)
        {
            self.kb_mut().sleep = sl;
        }

        // Keyboard options
        match proto {
            KeyboardProtocol::Ry5088 => {
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_RY_GET_OPTIONS], ChecksumMode::Bit7)
                {
                    let kb = self.kb_mut();
                    kb.mac_mode = r[1] == 1;
                    kb.anti_mistouch = r[3] != 0;
                    kb.rt_stabilizer = r[4].min(5) * 25;
                    kb.wasd_arrow_swap = r[5] == 1;
                }
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                let p = self.kb().profile_index.saturating_mul(4);
                if let Ok(r) = self
                    .transport
                    .query_cmd(&[CMD_YC_GET_OPTIONS, p], ChecksumMode::Bit7)
                {
                    let kb = self.kb_mut();
                    kb.win_key_lock = (r[2] & 0x01) != 0;
                    kb.mac_mode = (r[2] & 0x02) != 0;
                    kb.wasd_arrow_swap = (r[2] & 0x08) != 0;
                }
            }
        }

        // Hall Effect, Layer-0 Keymap, Fn Layer Keymap & bound Macros
        let _ = self.refresh_magnetism_and_keymap();
        let _ = self.refresh_fn_keymap();
        let _ = self.refresh_referenced_macros();
        self.state.last_synced_label = "Synced".into();
        Ok(())
    }

    // ── Command implementations ───────────────────────────────────────────────

    fn set_polling_rate(&mut self, hz: u32) -> Result<CommandOutcome, String> {
        let proto = self.kb().proto;
        let code = encode_polling_rate(proto, hz);
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.transport
                    .send_cmd(&[CMD_RY_SET_POLLING, 0, code], ChecksumMode::Bit7)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                if !self.kb().supported_polling_rates.contains(&8000) {
                    return Ok(CommandOutcome::dirty_with_notice(format!(
                        "Polling rate set to {hz} Hz"
                    )));
                }
                self.transport
                    .send_cmd(&[CMD_YC_SET_POLLING, 0, code], ChecksumMode::Bit7)?;
            }
        }
        self.kb_mut().polling_rate_hz = hz;
        Ok(CommandOutcome::dirty_with_notice(format!(
            "Polling rate set to {hz} Hz"
        )))
    }

    fn set_profile(&mut self, profile: u8) -> Result<CommandOutcome, String> {
        let p = profile.min(3);
        let proto = self.kb().proto;
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.transport
                    .send_cmd(&[CMD_RY_SET_PROFILE, p], ChecksumMode::Bit7)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                self.transport
                    .send_cmd(&[CMD_YC_SET_PROFILE, p * 4], ChecksumMode::Bit7)?;
            }
        }
        self.kb_mut().profile_index = p;
        thread::sleep(Duration::from_millis(80));
        let _ = self.refresh_magnetism_and_keymap();
        Ok(CommandOutcome::dirty_with_notice(format!(
            "Switched to Profile {}",
            p + 1
        )))
    }

    fn kb_set_global_actuation(&mut self, actuation_um10: u16) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let clamped = actuation_um10.clamp(kb.min_travel_um10, kb.max_travel_um10);
        let min_travel = kb.min_travel_um10;
        let max_travel = kb.max_travel_um10;

        let cap = match proto {
            KeyboardProtocol::Ry5088 => 256,
            KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => 128,
            KeyboardProtocol::Yc3121 => 256,
            KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => 128,
        };
        let mut buf = Vec::with_capacity(cap);
        let mut release_buf = Vec::with_capacity(cap);
        for i in 0..128 {
            let release = kb
                .keys
                .get(i)
                .map(|k| {
                    clamped.min(
                        max_travel
                            .saturating_sub(k.bottom_deadzone_um10)
                            .max(min_travel),
                    )
                })
                .unwrap_or(clamped);
            match proto {
                KeyboardProtocol::Ry5088 => {
                    let raw = um10_to_ry5088_raw(clamped, scale);
                    buf.extend_from_slice(&raw.to_le_bytes());
                    release_buf
                        .extend_from_slice(&um10_to_ry5088_raw(release, scale).to_le_bytes());
                }
                KeyboardProtocol::Yc3121 => {
                    if yc3121_uses_legacy_magnetism(scale) {
                        buf.push(yc3121_legacy_raw(clamped));
                        release_buf.push(yc3121_legacy_raw(release));
                    } else {
                        buf.extend_from_slice(&um10_to_yc3121_raw(clamped, scale).to_le_bytes());
                        release_buf
                            .extend_from_slice(&um10_to_yc3121_raw(release, scale).to_le_bytes());
                    }
                }
                KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                    buf.push(um10_to_yc3121_raw(clamped, 10).min(255) as u8);
                    release_buf.push(um10_to_yc3121_raw(release, 10).min(255) as u8);
                }
            }
        }
        let first_release = kb
            .keys
            .first()
            .map(|k| {
                clamped.min(
                    max_travel
                        .saturating_sub(k.bottom_deadzone_um10)
                        .max(min_travel),
                )
            })
            .unwrap_or(clamped);
        self.write_magnetism_bulk(MAG_ACTUATION, &buf, false)?;
        // Akko's global actuation preset links press and lift travel. Keep
        // MAG_RELEASE aligned with the actuation value within each key's
        // bottom-deadzone limit. Per-key edits use MAG_RELEASE independently.
        self.write_magnetism_bulk(MAG_RELEASE, &release_buf, true)?;
        // The official driver waits for the YC3121 flash commit before its
        // first 0xE5 read. A shorter delay can read the previous table and
        // make a successful write look like a firmware rejection.
        thread::sleep(Duration::from_millis(120));
        let status = self.verify_key_travel_write(0, clamped, first_release)?;
        for k in &mut self.kb_mut().keys {
            k.actuation_um10 = clamped;
            k.release_um10 = clamped.min(
                max_travel
                    .saturating_sub(k.bottom_deadzone_um10)
                    .max(min_travel),
            );
        }
        Ok(match status {
            ReadbackStatus::Verified => CommandOutcome::dirty(),
            ReadbackStatus::Unavailable => CommandOutcome::dirty_with_notice(
                "Actuation sent, keyboard readback unavailable",
            ),
        })
    }

    fn kb_set_global_rapid_trigger(
        &mut self,
        enabled: bool,
        press_um10: u16,
        release_um10: u16,
    ) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let step = kb.travel_step_um10;
        let press_c = press_um10.clamp(step, 250);
        let release_c = release_um10.clamp(step, 250);

        let cap = match proto {
            KeyboardProtocol::Ry5088 => 256,
            KeyboardProtocol::Yc3121 if yc3121_uses_legacy_magnetism(scale) => 128,
            KeyboardProtocol::Yc3121 => 256,
            KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => 128,
        };
        let mut p_buf = Vec::with_capacity(cap);
        let mut r_buf = Vec::with_capacity(cap);
        let mut m_buf = Vec::with_capacity(128);
        for k in &kb.keys {
            match proto {
                KeyboardProtocol::Ry5088 => {
                    p_buf.extend_from_slice(&um10_to_ry5088_raw(press_c, scale).to_le_bytes());
                    r_buf.extend_from_slice(&um10_to_ry5088_raw(release_c, scale).to_le_bytes());
                }
                KeyboardProtocol::Yc3121 => {
                    if yc3121_uses_legacy_magnetism(scale) {
                        p_buf.push(yc3121_legacy_raw(press_c));
                        r_buf.push(yc3121_legacy_raw(release_c));
                    } else {
                        p_buf.extend_from_slice(&um10_to_yc3121_raw(press_c, scale).to_le_bytes());
                        r_buf
                            .extend_from_slice(&um10_to_yc3121_raw(release_c, scale).to_le_bytes());
                    }
                }
                KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                    p_buf.push(um10_to_yc3121_raw(press_c, 10).min(255) as u8);
                    r_buf.push(um10_to_yc3121_raw(release_c, 10).min(255) as u8);
                }
            }
            let rt_bit = if enabled { 0x80 } else { 0x00 };
            m_buf.push(rt_bit | (k.mode & 0x7F));
        }
        self.write_magnetism_bulk(MAG_RT_PRESS, &p_buf, false)?;
        self.write_magnetism_bulk(MAG_RT_RELEASE, &r_buf, false)?;
        self.write_magnetism_bulk(MAG_MODE_AND_RT, &m_buf, true)?;
        for k in &mut self.kb_mut().keys {
            k.rapid_trigger = enabled;
            k.rt_press_um10 = press_c;
            k.rt_release_um10 = release_c;
        }
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_global_deadzone(
        &mut self,
        bottom_um10: u16,
        top_um10: u16,
    ) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let supports_top = kb.supports_top_deadzone;
        let bot = bottom_um10.min(100);
        let top = top_um10.min(100);

        let mut b_buf = Vec::with_capacity(if proto == KeyboardProtocol::Ry5088 {
            256
        } else {
            128
        });
        for _ in 0..128 {
            match proto {
                KeyboardProtocol::Ry5088 => {
                    b_buf.extend_from_slice(&um10_to_ry5088_raw(bot, scale).to_le_bytes());
                }
                KeyboardProtocol::Yc3121 => {
                    if yc3121_uses_legacy_magnetism(scale) {
                        b_buf.push(yc3121_legacy_deadzone_raw(bot));
                    } else {
                        b_buf.extend_from_slice(&um10_to_yc3121_dz_raw(bot, scale).to_le_bytes());
                    }
                }
                KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                    b_buf.push(um10_to_yc3121_dz_raw(bot, 10).min(255) as u8);
                }
            }
        }
        let top_supported =
            supports_top && matches!(proto, KeyboardProtocol::Ry5088 | KeyboardProtocol::Yc3121);
        let commit_bottom = !top_supported;
        self.write_magnetism_bulk(MAG_BOTTOM_DZ, &b_buf, commit_bottom)?;
        if top_supported {
            // Akko's top-deadzone field is a one-byte value, unlike the
            // two-byte bottom-deadzone/travel fields.
            let t_raw = match proto {
                KeyboardProtocol::Ry5088 => um10_to_ry5088_raw(top, scale),
                KeyboardProtocol::Yc3121 => um10_to_yc3121_raw(top, scale),
                KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => 0,
            }
            .min(255) as u8;
            let t_buf = vec![t_raw; 128];
            self.write_magnetism_bulk(MAG_TOP_DZ, &t_buf, true)?;
        }
        for k in &mut self.kb_mut().keys {
            k.bottom_deadzone_um10 = bot;
            if supports_top {
                k.top_deadzone_um10 = top;
            }
        }
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_key_magnetism(
        &mut self,
        matrix_index: u8,
        config: MagneticKeyConfig,
    ) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let kb = self.kb();
        let proto = kb.proto;
        let scale = kb.travel_scale;
        let step = kb.travel_step_um10;
        let supports_top = kb.supports_top_deadzone;

        let mut cfg = config;
        cfg.actuation_um10 = cfg
            .actuation_um10
            .clamp(kb.min_travel_um10, kb.max_travel_um10);
        // Akko/RongYuan quirk: MAG_RELEASE is lift distance from the bottom,
        // while MAG_RT_RELEASE is the relative Rapid Trigger threshold.
        cfg.release_um10 = cfg.release_um10.clamp(
            kb.min_travel_um10,
            kb.max_travel_um10
                .saturating_sub(cfg.bottom_deadzone_um10)
                .max(kb.min_travel_um10),
        );
        cfg.rt_press_um10 = cfg.rt_press_um10.clamp(step, 250);
        cfg.rt_release_um10 = cfg.rt_release_um10.clamp(step, 250);
        cfg.bottom_deadzone_um10 = cfg.bottom_deadzone_um10.min(100);
        cfg.top_deadzone_um10 = cfg.top_deadzone_um10.min(100);

        match proto {
            KeyboardProtocol::Ry5088 => {
                let ap = um10_to_ry5088_raw(cfg.actuation_um10, scale).to_le_bytes();
                let rel = um10_to_ry5088_raw(cfg.release_um10, scale).to_le_bytes();
                let rtp = um10_to_ry5088_raw(cfg.rt_press_um10, scale).to_le_bytes();
                let rtr = um10_to_ry5088_raw(cfg.rt_release_um10, scale).to_le_bytes();
                let bdz = um10_to_ry5088_raw(cfg.bottom_deadzone_um10, scale).to_le_bytes();
                let mode_byte = (if cfg.rapid_trigger { 0x80 } else { 0x00 }) | (cfg.mode & 0x7F);
                self.write_magnetism_single(MAG_ACTUATION, idx as u8, &ap, false)?;
                self.write_magnetism_single(MAG_RELEASE, idx as u8, &rel, false)?;
                self.write_magnetism_single(MAG_RT_PRESS, idx as u8, &rtp, false)?;
                self.write_magnetism_single(MAG_RT_RELEASE, idx as u8, &rtr, false)?;
                self.write_magnetism_single(MAG_BOTTOM_DZ, idx as u8, &bdz, false)?;
                if supports_top {
                    let tdz = [um10_to_ry5088_raw(cfg.top_deadzone_um10, scale).min(255) as u8];
                    self.write_magnetism_single(MAG_TOP_DZ, idx as u8, &tdz, false)?;
                }
                self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[mode_byte], true)?;
            }
            KeyboardProtocol::Yc3121 => {
                let mode_byte = (if cfg.rapid_trigger { 0x80 } else { 0x00 }) | (cfg.mode & 0x7F);
                if yc3121_uses_legacy_magnetism(scale) {
                    // Akko YC3121 v2.x firmware uses one byte per key and
                    // stores travel as (mm * 10) - 1. This branch is kept
                    // beside the modern two-byte writer because both formats
                    // use the same 0x65 command and are easy to confuse.
                    self.write_magnetism_single(
                        MAG_ACTUATION,
                        idx as u8,
                        &[yc3121_legacy_raw(cfg.actuation_um10)],
                        false,
                    )?;
                    self.write_magnetism_single(
                        MAG_RELEASE,
                        idx as u8,
                        &[yc3121_legacy_raw(cfg.release_um10)],
                        false,
                    )?;
                    self.write_magnetism_single(
                        MAG_RT_PRESS,
                        idx as u8,
                        &[yc3121_legacy_raw(cfg.rt_press_um10)],
                        false,
                    )?;
                    self.write_magnetism_single(
                        MAG_RT_RELEASE,
                        idx as u8,
                        &[yc3121_legacy_raw(cfg.rt_release_um10)],
                        false,
                    )?;
                    self.write_magnetism_single(
                        MAG_BOTTOM_DZ,
                        idx as u8,
                        &[yc3121_legacy_deadzone_raw(cfg.bottom_deadzone_um10)],
                        false,
                    )?;
                } else {
                    let ap = um10_to_yc3121_raw(cfg.actuation_um10, scale).to_le_bytes();
                    let rel = um10_to_yc3121_raw(cfg.release_um10, scale).to_le_bytes();
                    let rtp = um10_to_yc3121_raw(cfg.rt_press_um10, scale).to_le_bytes();
                    let rtr = um10_to_yc3121_raw(cfg.rt_release_um10, scale).to_le_bytes();
                    let bdz = um10_to_yc3121_dz_raw(cfg.bottom_deadzone_um10, scale).to_le_bytes();
                    self.write_magnetism_single(MAG_ACTUATION, idx as u8, &ap, false)?;
                    self.write_magnetism_single(MAG_RELEASE, idx as u8, &rel, false)?;
                    self.write_magnetism_single(MAG_RT_PRESS, idx as u8, &rtp, false)?;
                    self.write_magnetism_single(MAG_RT_RELEASE, idx as u8, &rtr, false)?;
                    self.write_magnetism_single(MAG_BOTTOM_DZ, idx as u8, &bdz, false)?;
                    if supports_top {
                        let tdz = [um10_to_yc3121_raw(cfg.top_deadzone_um10, scale).min(255) as u8];
                        self.write_magnetism_single(MAG_TOP_DZ, idx as u8, &tdz, false)?;
                    }
                }
                self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[mode_byte], true)?;
            }
            KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                let ap = [um10_to_yc3121_raw(cfg.actuation_um10, 10).min(255) as u8];
                let rel = [um10_to_yc3121_raw(cfg.release_um10, 10).min(255) as u8];
                let rtp = [um10_to_yc3121_raw(cfg.rt_press_um10, 10).min(255) as u8];
                let rtr = [um10_to_yc3121_raw(cfg.rt_release_um10, 10).min(255) as u8];
                let bdz = [um10_to_yc3121_dz_raw(cfg.bottom_deadzone_um10, 10).min(255) as u8];
                let mode_byte = (if cfg.rapid_trigger { 0x80 } else { 0x00 }) | (cfg.mode & 0x7F);
                self.write_magnetism_single(MAG_ACTUATION, idx as u8, &ap, false)?;
                self.write_magnetism_single(MAG_RELEASE, idx as u8, &rel, false)?;
                self.write_magnetism_single(MAG_RT_PRESS, idx as u8, &rtp, false)?;
                self.write_magnetism_single(MAG_RT_RELEASE, idx as u8, &rtr, false)?;
                self.write_magnetism_single(MAG_BOTTOM_DZ, idx as u8, &bdz, false)?;
                self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[mode_byte], true)?;
            }
        }
        // Akko commits magnetic fields asynchronously. Give the firmware the
        // same settle window as its web driver before reading the table back.
        thread::sleep(Duration::from_millis(120));
        let status = self.verify_key_travel_write(idx, cfg.actuation_um10, cfg.release_um10)?;
        self.kb_mut().keys[idx] = cfg;
        Ok(match status {
            ReadbackStatus::Verified => CommandOutcome::dirty_with_notice(format!(
                "Magnetic setting applied to key {}",
                matrix_index + 1
            )),
            ReadbackStatus::Unavailable => CommandOutcome::dirty_with_notice(format!(
                "Magnetic setting sent to key {}, readback unavailable",
                matrix_index + 1
            )),
        })
    }

    fn kb_set_socd_pair(
        &mut self,
        key_a: u8,
        key_b: u8,
        enabled: bool,
    ) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let a = (key_a as usize).min(127);
        let b = (key_b as usize).min(127);
        if a == b {
            return Err("SOCD requires two distinct keys".into());
        }
        self.clear_stale_socd_partners(&[a, b])?;
        let rt_a = self.kb().keys[a].rapid_trigger;
        let rt_b = self.kb().keys[b].rapid_trigger;
        let mode_a = (if rt_a { 0x80 } else { 0x00 }) | if enabled { 7 } else { 0 };
        let mode_b = (if rt_b { 0x80 } else { 0x00 }) | if enabled { 7 } else { 0 };
        let partner_a = if enabled { key_b } else { 0 };
        let partner_b = if enabled { key_a } else { 0 };

        // Match Akko Cloud Driver v4 write order (`setSnapKeySimple`): mode bytes then partner bytes.
        self.write_magnetism_single(MAG_MODE_AND_RT, key_a, &[mode_a], false)?;
        self.write_magnetism_single(MAG_MODE_AND_RT, key_b, &[mode_b], false)?;
        self.write_magnetism_single(MAG_SOCD_PARTNER, key_a, &[partner_a], false)?;
        self.write_magnetism_single(MAG_SOCD_PARTNER, key_b, &[partner_b], true)?;
        self.settle_yc3121_commit();

        let kb = self.kb_mut();
        kb.keys[a].mode = if enabled { 7 } else { 0 };
        kb.keys[a].socd_partner = if enabled { key_b } else { 0xFF };
        kb.keys[b].mode = if enabled { 7 } else { 0 };
        kb.keys[b].socd_partner = if enabled { key_a } else { 0xFF };
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_rgb(&mut self, rgb: KeyboardRgbState) -> Result<CommandOutcome, String> {
        let pkt = encode_rgb_set_packet(rgb);
        // Packet already has Bit8 checksum embedded in pkt[8]
        self.transport.send_cmd(&pkt, ChecksumMode::None)?;
        self.kb_mut().rgb = rgb;
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_options(
        &mut self,
        win_lock: bool,
        mac_mode: bool,
        wasd_swap: bool,
        anti_mistouch: bool,
        rt_stabilizer: u8,
    ) -> Result<CommandOutcome, String> {
        let proto = self.kb().proto;
        let stab = (rt_stabilizer / 25).min(5);
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.transport.send_cmd(
                    &[
                        CMD_RY_SET_OPTIONS,
                        0,
                        0, // fnIndex
                        if anti_mistouch { 1 } else { 0 },
                        stab,
                        if wasd_swap { 1 } else { 0 },
                    ],
                    ChecksumMode::Bit7,
                )?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                let p = self.kb().profile_index.saturating_mul(4);
                let mut flags = 0u8;
                if win_lock {
                    flags |= 0x01;
                }
                if mac_mode {
                    flags |= 0x04;
                }
                if wasd_swap {
                    flags |= 0x08;
                }
                self.transport
                    .send_cmd(&[CMD_YC_SET_OPTIONS, p, flags, 0, 0], ChecksumMode::Bit7)?;
            }
        }
        let kb = self.kb_mut();
        kb.win_key_lock = win_lock;
        kb.mac_mode = mac_mode;
        kb.wasd_arrow_swap = wasd_swap;
        kb.anti_mistouch = anti_mistouch;
        kb.rt_stabilizer = stab * 25;
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_mag_preset(&mut self, preset: u8) -> Result<CommandOutcome, String> {
        if self.kb().proto != KeyboardProtocol::Yc3121 {
            return Ok(CommandOutcome::dirty());
        }
        let p = preset.min(3);
        self.transport
            .send_cmd(&[CMD_YC_SET_MAG_MODE, p], ChecksumMode::Bit7)?;
        thread::sleep(Duration::from_millis(150));
        let kb = self.kb_mut();
        kb.mag_preset_mode = Some(p);
        apply_yc3121_preset_to_keys(kb, p);
        if p == 3 {
            let _ = self.refresh_magnetism_and_keymap();
        }
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_key_binding(
        &mut self,
        matrix_index: u8,
        entry: [u8; 4],
    ) -> Result<CommandOutcome, String> {
        self.write_sub_key_binding(0, matrix_index, entry, true)?;
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_fn_key_binding(
        &mut self,
        matrix_index: u8,
        entry: [u8; 4],
    ) -> Result<CommandOutcome, String> {
        let idx = (matrix_index as usize).min(127);
        let proto = self.kb().proto;
        let sys: u8 = if self.kb().mac_mode { 1 } else { 0 };
        let mut payload = [0u8; PAYLOAD_LEN];
        match proto {
            KeyboardProtocol::Ry5088 => {
                payload[0] = CMD_RY_SET_FN;
                payload[1] = sys;
                payload[2] = 0; // fn layer 0
                payload[3] = idx as u8;
                payload[8..12].copy_from_slice(&entry);
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                payload[0] = CMD_YC_SET_FN_SIMPLE;
                payload[1] = 0; // fn layer 0
                payload[2] = idx as u8;
                payload[8..12].copy_from_slice(&entry);
            }
        }
        self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        self.kb_mut().fn_keymap[idx] = entry;
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_sleep_time(&mut self, sleep: KeyboardSleepConfig) -> Result<CommandOutcome, String> {
        let proto = self.kb().proto;
        let pkt = encode_sleep_time_packet(proto, sleep);
        // Packet already includes Bit7 checksum
        self.transport.send_cmd(&pkt, ChecksumMode::None)?;
        self.kb_mut().sleep = sleep;
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_side_rgb(&mut self, rgb: KeyboardRgbState) -> Result<CommandOutcome, String> {
        let pkt = encode_rgb_set_packet_cmd(CMD_SET_SLEDPARAM, rgb);
        self.transport.send_cmd(&pkt, ChecksumMode::None)?;
        self.kb_mut().side_rgb = Some(rgb);
        Ok(CommandOutcome::dirty())
    }

    fn kb_set_dks(
        &mut self,
        matrix_index: u8,
        config: DksConfig,
    ) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let was_socd = self.kb().keys[idx].mode == 7;
        if was_socd {
            self.clear_stale_socd_partners(&[idx])?;
        }
        let proto = self.kb().proto;
        let scale = self.kb().travel_scale;
        let travel = config
            .dynamic_travel_um10
            .clamp(self.kb().min_travel_um10, self.kb().max_travel_um10);

        for son in 0u8..4 {
            let need_write = proto == KeyboardProtocol::Ry5088
                || self.kb().sub_keymaps[son as usize][idx] != config.keys[son as usize];
            if need_write {
                self.write_sub_key_binding(son, idx as u8, config.keys[son as usize], son == 3)?;
            }
        }
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        let mode_byte = rt_bit | 2;
        if was_socd {
            self.write_magnetism_single(MAG_SOCD_PARTNER, idx as u8, &[0], false)?;
        }
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[mode_byte], false)?;
        match proto {
            KeyboardProtocol::Ry5088 => {
                let raw = um10_to_ry5088_raw(travel, scale).to_le_bytes();
                self.write_magnetism_single(MAG_DKS_TRAVEL, idx as u8, &raw, false)?;
            }
            KeyboardProtocol::Yc3121 => {
                if yc3121_uses_legacy_magnetism(scale) {
                    let raw = (((travel as u32 + 5) / 10)
                        .saturating_sub(2)
                        .min(u8::MAX as u32)) as u8;
                    self.write_magnetism_single(MAG_DKS_TRAVEL, idx as u8, &[raw], false)?;
                } else {
                    let raw = um10_to_yc3121_raw(travel, scale).to_le_bytes();
                    self.write_magnetism_single(MAG_DKS_TRAVEL, idx as u8, &raw, false)?;
                }
            }
            KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                let raw = ((travel + 5) / 10).saturating_sub(2).min(38) as u8;
                self.write_magnetism_single(MAG_DKS_TRAVEL, idx as u8, &[raw], false)?;
            }
        }
        self.write_magnetism_single(MAG_DKS_TRIGGERS_SET, idx as u8, &config.triggers, true)?;
        self.settle_yc3121_commit();

        let kb = self.kb_mut();
        for son in 0..4 {
            kb.sub_keymaps[son][idx] = config.keys[son];
        }
        kb.keymap[idx] = config.keys[0];
        kb.keys[idx].mode = 2;
        kb.keys[idx].socd_partner = 0xFF;
        kb.keys[idx].dks_travel_um10 = travel;
        kb.keys[idx].dks_triggers = config.triggers;
        Ok(CommandOutcome::dirty_with_notice(format!(
            "DKS applied to key {}",
            matrix_index + 1
        )))
    }

    fn kb_set_mod_tap(
        &mut self,
        matrix_index: u8,
        config: ModTapConfig,
    ) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let was_socd = self.kb().keys[idx].mode == 7;
        if was_socd {
            self.clear_stale_socd_partners(&[idx])?;
        }
        let proto = self.kb().proto;
        let hold_ms = (config.hold_ms / 10).clamp(1, 200) * 10;

        if proto == KeyboardProtocol::Ry5088 || self.kb().sub_keymaps[0][idx] != config.hold_key {
            self.write_sub_key_binding(0, idx as u8, config.hold_key, false)?;
        }
        if proto == KeyboardProtocol::Ry5088 || self.kb().sub_keymaps[1][idx] != config.tap_key {
            self.write_sub_key_binding(1, idx as u8, config.tap_key, true)?;
        }
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        if was_socd {
            self.write_magnetism_single(MAG_SOCD_PARTNER, idx as u8, &[0], false)?;
        }
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[rt_bit | 3], false)?;
        let units = hold_ms / 10;
        match proto {
            KeyboardProtocol::Ry5088 => {
                self.write_magnetism_single(MAG_MT_TIME, idx as u8, &units.to_le_bytes(), true)?;
            }
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                self.write_magnetism_single(MAG_MT_TIME, idx as u8, &[units as u8], true)?;
            }
        }
        self.settle_yc3121_commit();

        let kb = self.kb_mut();
        kb.sub_keymaps[0][idx] = config.hold_key;
        kb.sub_keymaps[1][idx] = config.tap_key;
        kb.keymap[idx] = config.hold_key;
        kb.keys[idx].mode = 3;
        kb.keys[idx].socd_partner = 0xFF;
        kb.keys[idx].mt_time_ms = hold_ms;
        Ok(CommandOutcome::dirty_with_notice(format!(
            "Mod-Tap applied to key {}",
            matrix_index + 1
        )))
    }

    fn kb_set_toggle_key(
        &mut self,
        matrix_index: u8,
        hold_mode: bool,
        entry: [u8; 4],
    ) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let was_socd = self.kb().keys[idx].mode == 7;
        if was_socd {
            self.clear_stale_socd_partners(&[idx])?;
        }
        if self.kb().proto == KeyboardProtocol::Ry5088 || self.kb().sub_keymaps[0][idx] != entry {
            self.write_sub_key_binding(0, idx as u8, entry, true)?;
        }
        let mode_code = if hold_mode { 4 } else { 5 };
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        if was_socd {
            self.write_magnetism_single(MAG_SOCD_PARTNER, idx as u8, &[0], false)?;
        }
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[rt_bit | mode_code], true)?;
        self.settle_yc3121_commit();
        let kb = self.kb_mut();
        kb.sub_keymaps[0][idx] = entry;
        kb.keymap[idx] = entry;
        kb.keys[idx].mode = mode_code;
        kb.keys[idx].socd_partner = 0xFF;
        Ok(CommandOutcome::dirty_with_notice(format!(
            "Toggle behavior applied to key {}",
            matrix_index + 1
        )))
    }

    fn kb_clear_advanced_key(&mut self, matrix_index: u8) -> Result<CommandOutcome, String> {
        self.ensure_yc3121_custom_mode()?;
        let idx = (matrix_index as usize).min(127);
        let prev_mode = self.kb().keys[idx].mode;
        if prev_mode == 7 {
            self.clear_stale_socd_partners(&[idx])?;
            self.write_magnetism_single(MAG_SOCD_PARTNER, idx as u8, &[0], false)?;
        }
        let rt_bit = if self.kb().keys[idx].rapid_trigger {
            0x80
        } else {
            0x00
        };
        self.write_magnetism_single(MAG_MODE_AND_RT, idx as u8, &[rt_bit], true)?;
        self.settle_yc3121_commit();
        {
            let kb = self.kb_mut();
            kb.keys[idx].mode = 0;
            kb.keys[idx].socd_partner = 0xFF;
        }
        // DKS, Mod-Tap, and Toggle overwrite `sub_keymaps[0][idx]` (e.g. Mod-Tap puts
        // Left Shift in slot 0). Restore the key's factory binding so clearing does not
        // leave the key emitting the old hold/advanced action.
        if matches!(prev_mode, 2 | 3 | 4 | 5) {
            let def = default_slot_entry(self.kb(), idx as u8);
            if def != [0; 4] && self.kb().keymap[idx] != def {
                self.write_sub_key_binding(0, idx as u8, def, true)?;
            }
        }
        Ok(CommandOutcome::dirty_with_notice(format!(
            "Advanced behavior cleared on key {}",
            matrix_index + 1
        )))
    }

    fn kb_write_macro(
        &mut self,
        macro_slot: u8,
        mut macro_data: KeyboardMacro,
    ) -> Result<CommandOutcome, String> {
        let slot = macro_slot.min(15);
        macro_data.index = slot;
        let proto = self.kb().proto;
        let cmd = match proto {
            KeyboardProtocol::Ry5088 => CMD_RY_SET_MACRO,
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                CMD_YC_SET_MACRO
            }
        };
        let buf = encode_macro_buffer(&macro_data);
        let mut pages = 1usize;
        for p in 0..5 {
            let start = p * 56;
            let end = (start + 56).min(buf.len());
            if buf[start..end].iter().any(|&b| b != 0) {
                pages = p + 1;
            }
        }
        for p in 0..pages {
            let start = p * 56;
            let end = (start + 56).min(buf.len());
            let mut payload = [0u8; PAYLOAD_LEN];
            payload[0] = cmd;
            payload[1] = slot;
            payload[2] = p as u8;
            payload[3] = 56;
            payload[4] = if p + 1 == pages { 1 } else { 0 };
            payload[8..8 + (end - start)].copy_from_slice(&buf[start..end]);
            self.transport.send_cmd(&payload, ChecksumMode::Bit7)?;
        }
        let kb = self.kb_mut();
        if let Some(existing) = kb.macros.iter_mut().find(|m| m.index == slot) {
            *existing = macro_data;
        } else {
            kb.macros.push(macro_data);
            kb.macros.sort_by_key(|m| m.index);
        }
        Ok(CommandOutcome::dirty())
    }

    fn kb_factory_reset(&mut self) -> Result<CommandOutcome, String> {
        let proto = self.kb().proto;
        let (cmd, wait_ms) = match proto {
            KeyboardProtocol::Ry5088 => (CMD_RY_SET_RESET, 2000),
            KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro => {
                (CMD_YC_SET_RESET, 3000)
            }
        };
        self.transport.send_cmd(&[cmd], ChecksumMode::Bit7)?;
        thread::sleep(Duration::from_millis(wait_ms));
        let _ = self.refresh_full_internal();
        Ok(CommandOutcome::dirty_with_notice("Factory reset complete"))
    }

    fn kb_calibrate_start(&mut self) -> Result<CommandOutcome, String> {
        // Resting zero-point magnetic calibration (0x1C): start -> settle 2000ms -> stop.
        self.transport
            .send_cmd(&[CMD_CALIBRATE_MIN, 1], ChecksumMode::Bit7)?;
        thread::sleep(Duration::from_millis(2000));
        self.transport
            .send_cmd(&[CMD_CALIBRATE_MIN, 0], ChecksumMode::Bit7)?;
        Ok(CommandOutcome::dirty_with_notice("Calibration complete"))
    }

    fn kb_set_magnetism_report(&mut self, enabled: bool) -> Result<CommandOutcome, String> {
        if enabled && self.vendor_input.is_none() {
            self.magnetism_report_active = false;
            return Ok(CommandOutcome::travel_mode(enabled, false));
        }
        if !enabled && !self.magnetism_report_active {
            return Ok(CommandOutcome::travel_mode(false, false));
        }
        if enabled {
            // Flush any stale input packets before starting the real-time stream.
            if let Some(input) = self.vendor_input.as_ref() {
                let mut flush_buf = [0u8; PAYLOAD_LEN];
                for _ in 0..32 {
                    match input.read_timeout(&mut flush_buf, 0) {
                        Ok(n) if n > 0 => continue,
                        _ => break,
                    }
                }
            }
        }
        self.transport
            .send_cmd(&magnetism_report_payload(enabled), ChecksumMode::Bit7)?;
        self.magnetism_report_active = enabled;
        Ok(CommandOutcome::travel_mode(
            enabled,
            enabled && self.vendor_input.is_some(),
        ))
    }
}

impl DeviceDriver for RongYuanKeyboardDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn has_active_travel_stream(&self) -> bool {
        self.magnetism_report_active && self.vendor_input.is_some()
    }

    fn poll_status(&mut self) -> Result<(), String> {
        // Pause periodic 0xF7 / 0x8F status polls while live analog travel streaming is active
        // (matches MonsGeek/Akko `forceStopLoopCheckStatus()` so 2.4G packets stay uninterrupted).
        if self.magnetism_report_active {
            return Ok(());
        }
        let was_online = self.state.online;
        self.read_battery_and_online()?;
        if !self.transport.is_dongle {
            // If the user flips the physical keyboard switch from USB-C to 2.4G/BT while the
            // cable remains plugged in for charging, 0x8F stops answering -> trigger rescan so
            // GearApp seamlessly switches to the active 2.4G dongle.
            let alive = self
                .transport
                .query_cmd(&[CMD_GET_DEVICE_ID], ChecksumMode::Bit7)
                .is_ok_and(|r| {
                    let raw = u32::from_le_bytes([r[1], r[2], r[3], r[4]]);
                    r[0] == CMD_GET_DEVICE_ID && raw != 0 && raw != u32::MAX
                });
            if !alive {
                return Err("Wired keyboard switched to wireless/charging-only mode".into());
            }
        } else if self.has_wired_sibling && was_online && !self.state.online {
            // Both USB-C cable & 2.4G dongle are plugged in and the 2.4G link just went
            // offline -> user likely flipped the physical switch to USB-C Wired. Rescan!
            return Err("2.4G keyboard switched to wired USB-C mode".into());
        }
        if !was_online && self.state.online {
            let _ = self.refresh_full_internal();
        }
        Ok(())
    }

    fn poll_events(&mut self, timeout_ms: i32) -> Vec<HardwareEvent> {
        if !self.magnetism_report_active {
            return Vec::new();
        }
        let Some(input) = self.vendor_input.as_ref() else {
            return Vec::new();
        };
        let (travel_scale, max_travel_um10) = {
            let kb = self.kb();
            (kb.travel_scale, kb.max_travel_um10)
        };
        let mut buf = [0u8; PAYLOAD_LEN];
        let mut latest_depth: Option<f32> = None;

        // Wait up to `timeout_ms` for the first packet, then drain any queued packets non-blocking
        // so NKRO / consumer reports on the shared composite interface never lag behind.
        for i in 0..64 {
            let wait = if i == 0 { timeout_ms.max(0) } else { 0 };
            match input.read_timeout(&mut buf, wait) {
                Ok(n) if n > 0 => {
                    if let Some(depth_mm) =
                        decode_magnetism_travel_report(&buf[..n], travel_scale, max_travel_um10)
                    {
                        latest_depth = Some(depth_mm);
                    }
                }
                _ => break,
            }
        }

        latest_depth
            .map(|depth_mm| {
                vec![HardwareEvent::KeyTravel {
                    device_id: self.state.id.clone(),
                    depth_mm,
                }]
            })
            .unwrap_or_default()
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        self.refresh_full_internal()
    }

    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String> {
        match cmd {
            DeviceCommand::SetPollingRate { hz, .. } => self
                .set_polling_rate(hz)
                .map_err(|e| format!("Polling rate update failed: {e}")),
            DeviceCommand::SetProfile { profile, .. } => self
                .set_profile(profile)
                .map_err(|e| format!("Profile switch failed: {e}")),
            DeviceCommand::KbSetGlobalActuation { actuation_um10, .. } => self
                .kb_set_global_actuation(actuation_um10)
                .map_err(|e| format!("Actuation update failed: {e}")),
            DeviceCommand::KbSetGlobalRapidTrigger {
                enabled,
                press_um10,
                release_um10,
                ..
            } => self
                .kb_set_global_rapid_trigger(enabled, press_um10, release_um10)
                .map_err(|e| format!("Rapid Trigger update failed: {e}")),
            DeviceCommand::KbSetGlobalDeadzone {
                bottom_um10,
                top_um10,
                ..
            } => self
                .kb_set_global_deadzone(bottom_um10, top_um10)
                .map_err(|e| format!("Deadzone update failed: {e}")),
            DeviceCommand::KbSetKeyMagnetism {
                matrix_index,
                config,
                ..
            } => self
                .kb_set_key_magnetism(matrix_index, config)
                .map_err(|e| format!("Key magnetic update failed: {e}")),
            DeviceCommand::KbSetSocdPair {
                key_a,
                key_b,
                enabled,
                ..
            } => self
                .kb_set_socd_pair(key_a, key_b, enabled)
                .map_err(|e| format!("SOCD update failed: {e}")),
            DeviceCommand::KbSetRgb { rgb, .. } => self
                .kb_set_rgb(rgb)
                .map_err(|e| format!("RGB update failed: {e}")),
            DeviceCommand::KbSetOptions {
                win_lock,
                mac_mode,
                wasd_swap,
                anti_mistouch,
                rt_stabilizer,
                ..
            } => self
                .kb_set_options(win_lock, mac_mode, wasd_swap, anti_mistouch, rt_stabilizer)
                .map_err(|e| format!("Keyboard options update failed: {e}")),
            DeviceCommand::KbSetKeyBinding {
                matrix_index,
                entry,
                ..
            } => self
                .kb_set_key_binding(matrix_index, entry)
                .map_err(|e| format!("Key remap failed: {e}")),
            DeviceCommand::KbSetFnKeyBinding {
                matrix_index,
                entry,
                ..
            } => self
                .kb_set_fn_key_binding(matrix_index, entry)
                .map_err(|e| format!("Fn key remap failed: {e}")),
            DeviceCommand::KbSetMagPreset { preset, .. } => self
                .kb_set_mag_preset(preset)
                .map_err(|e| format!("Magnetic mode update failed: {e}")),
            DeviceCommand::KbSetSleepTime { sleep, .. } => self
                .kb_set_sleep_time(sleep)
                .map_err(|e| format!("Sleep timer update failed: {e}")),
            DeviceCommand::KbSetSideRgb { rgb, .. } => self
                .kb_set_side_rgb(rgb)
                .map_err(|e| format!("Side RGB update failed: {e}")),
            DeviceCommand::KbSetDks {
                matrix_index,
                config,
                ..
            } => self
                .kb_set_dks(matrix_index, config)
                .map_err(|e| format!("DKS update failed: {e}")),
            DeviceCommand::KbSetModTap {
                matrix_index,
                config,
                ..
            } => self
                .kb_set_mod_tap(matrix_index, config)
                .map_err(|e| format!("Mod-Tap update failed: {e}")),
            DeviceCommand::KbSetToggleKey {
                matrix_index,
                hold_mode,
                entry,
                ..
            } => self
                .kb_set_toggle_key(matrix_index, hold_mode, entry)
                .map_err(|e| format!("Toggle key update failed: {e}")),
            DeviceCommand::KbClearAdvancedKey { matrix_index, .. } => self
                .kb_clear_advanced_key(matrix_index)
                .map_err(|e| format!("Clear key mode failed: {e}")),
            DeviceCommand::KbWriteMacro {
                macro_slot,
                macro_data,
                ..
            } => self
                .kb_write_macro(macro_slot, macro_data)
                .map_err(|e| format!("Macro write failed: {e}")),
            DeviceCommand::KbFactoryReset { .. } => self
                .kb_factory_reset()
                .map_err(|e| format!("Factory reset failed: {e}")),
            DeviceCommand::KbCalibrateStart { .. } => self
                .kb_calibrate_start()
                .map_err(|e| format!("Calibration failed: {e}")),
            DeviceCommand::KbSetMagnetismReport { enabled, .. } => self
                .kb_set_magnetism_report(enabled)
                .map_err(|e| format!("Live key travel failed: {e}")),
            _ => Ok(CommandOutcome::unchanged()),
        }
    }
}

/// Discover all connected Akko MOD 007 HE and MonsGeek FUN60 PRO (RongYuan HID) keyboards.
pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<RongYuanKeyboardDriver> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();

    // Collect candidate vendor HID interfaces (`usage_page == 0xFFFF`, `usage == 0x02`),
    // sorting wired interfaces BEFORE 2.4G dongles so we can cleanly deduplicate a
    // paired dongle when the same keyboard is plugged in over USB-C.
    let mut candidates: Vec<_> = api
        .device_list()
        .filter(|info| {
            RONGYUAN_VIDS.contains(&info.vendor_id())
                && info.usage_page() == VENDOR_USAGE_PAGE
                && info.usage() == VENDOR_USAGE
        })
        .collect();
    candidates.sort_by_key(|info| is_dongle_vid_pid(info.vendor_id(), info.product_id()));

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut open_wired_device_ids: HashSet<u32> = HashSet::new();
    let mut charging_wired_vids: HashSet<u16> = HashSet::new();
    let mut has_wired_kb = false;

    for info in candidates {
        let path_str = info.path().to_string_lossy().into_owned();
        if !seen_paths.insert(path_str.clone()) {
            continue;
        }
        let vid = info.vendor_id();
        let pid = info.product_id();
        let is_dongle = is_dongle_vid_pid(vid, pid);
        let product_name = info
            .product_string()
            .filter(|s| !s.is_empty())
            .unwrap_or(if is_dongle {
                "Akko / MonsGeek 2.4G Keyboard"
            } else {
                "Akko / MonsGeek Keyboard"
            })
            .to_string();

        let dev = match info.open_device(api) {
            Ok(d) => d,
            Err(e) => {
                let err_str = e.to_string();
                let is_perm = is_permission_error(&err_str)
                    || err_str.to_ascii_lowercase().contains("access");
                blocked.push(BlockedDevice {
                    product_name,
                    vendor_id: vid,
                    product_id: pid,
                    protocol: "Akko / MonsGeek HID",
                    reason: err_str,
                    is_permission_error: is_perm,
                });
                continue;
            }
        };

        let mut transport = RongYuanTransport::new(dev, is_dongle);

        // If this is a 2.4G dongle, check online/battery status first.
        let mut dongle_battery: Option<u8> = None;
        let mut online = true;
        if is_dongle {
            if let Ok(st) = transport.poll_dongle_status() {
                online = st.kb_online;
                if st.kb_online {
                    dongle_battery = Some(st.kb_battery);
                } else if has_wired_kb {
                    // Keyboard is currently connected via USB-C cable while its 2.4G dongle
                    // stays plugged in sleeping -> mark merged & skip duplicate sleeping dongle card!
                    for drv in &mut drivers {
                        if drv.state.vendor_id == vid {
                            drv.kb_mut().dual_link_merged = true;
                        }
                    }
                    continue;
                }
            } else if has_wired_kb {
                continue;
            }
        }

        // Probe firmware device_id (0x8F) with 1 retry (matches Akko's ___whoAmI).
        let mut firmware_device_id = 0u32;
        let mut usb_fw_u16 = 0u16;
        let mut responded_8f = false;
        if online {
            for attempt in 0..2 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(35));
                }
                if let Ok(r) = transport.query_cmd(&[CMD_GET_DEVICE_ID], ChecksumMode::Bit7)
                    && r[0] == CMD_GET_DEVICE_ID
                {
                    let raw_id = u32::from_le_bytes([r[1], r[2], r[3], r[4]]);
                    if raw_id != u32::MAX && raw_id != 0 {
                        firmware_device_id = raw_id;
                        responded_8f = true;
                        // Only RY5088 puts USB FW version at bytes 7..9; YC3121 puts Bit7 checksum at byte 7.
                        let is_yc = lookup_model_by_device_id(raw_id)
                            .is_some_and(|s| s.proto == KeyboardProtocol::Yc3121);
                        if !is_yc {
                            usb_fw_u16 = u16::from_le_bytes([r[7], r[8]]);
                        }
                        break;
                    }
                }
            }
        }

        // When a tri-mode keyboard is plugged into USB-C for charging while its physical mode
        // switch is set to 2.4G/Bluetooth, the USB-C interface still enumerates on macOS/Windows
        // but does NOT answer 0x8F (returns empty/zero). Record its VID so the paired 2.4G dongle
        // knows USB-C charging is attached, and skip creating a ghost "ID 0" wired card!
        if !is_dongle && !responded_8f {
            charging_wired_vids.insert(vid);
            continue;
        }

        // Deduplicate: if a wired keyboard with this exact firmware_device_id is already open,
        // mark the wired device as dual-link merged and skip the duplicate 2.4G dongle handle.
        if is_dongle
            && firmware_device_id != 0
            && open_wired_device_ids.contains(&firmware_device_id)
        {
            for drv in &mut drivers {
                if drv.kb().firmware_device_id == firmware_device_id {
                    drv.kb_mut().dual_link_merged = true;
                }
            }
            continue;
        }

        let has_e6 = online
            && transport
                .query_cmd(&[CMD_GET_FEATURE_LIST], ChecksumMode::Bit7)
                .is_ok_and(|r| r[1] == 0xAA);

        let spec = lookup_model_by_device_id(firmware_device_id)
            .unwrap_or_else(|| fallback_spec_for_vid_pid(vid, pid, &product_name, has_e6));

        let max_hz = if is_dongle {
            spec.max_dongle_hz
        } else {
            spec.max_wired_hz
        };
        let connection = match (is_dongle, max_hz) {
            (false, 8000) => ConnectionKind::Wired8K,
            (false, 4000) => ConnectionKind::Wired4K,
            (false, 2000) => ConnectionKind::Wired2K,
            (false, _) => ConnectionKind::Wired1K,
            (true, 8000) => ConnectionKind::Wireless8K,
            (true, 4000) => ConnectionKind::Wireless4K,
            (true, 2000) => ConnectionKind::Wireless2K,
            (true, _) => ConnectionKind::Wireless1K,
        };

        let mut kb =
            default_keyboard_state(spec.layout, spec.proto, firmware_device_id, is_dongle);
        kb.max_travel_um10 = spec.max_travel_um10;
        kb.supported_polling_rates = match (spec.proto, max_hz) {
            (KeyboardProtocol::Ry5088, 8000) => vec![125, 250, 500, 1000, 2000, 4000, 8000],
            (KeyboardProtocol::Ry5088, _) => vec![125, 250, 500, 1000],
            (KeyboardProtocol::Yc3121, 8000) => vec![125, 500, 1000, 2000, 4000, 8000],
            (
                KeyboardProtocol::Yc3121 | KeyboardProtocol::RoyalKludge | KeyboardProtocol::AulaF75 | KeyboardProtocol::AulaF99 | KeyboardProtocol::MchoseG75Pro,
                _,
            ) => vec![1000],
        };
        kb.polling_rate_hz = max_hz;

        let serial = info
            .serial_number()
            .filter(|s| !s.is_empty())
            .unwrap_or("—")
            .to_string();
        let serial_key = if serial != "—" {
            serial.clone()
        } else if firmware_device_id != 0 {
            format!("id{firmware_device_id}")
        } else {
            path_str
        };
        let id = format!("rongyuan:{vid:04x}:{pid:04x}:{serial_key}");

        let has_wired_sibling = is_dongle && charging_wired_vids.contains(&vid);
        if has_wired_sibling {
            kb.dual_link_merged = true;
        }
        let charging_via_usb = has_wired_sibling && dongle_battery.is_some_and(|b| b < 100);

        let state = DeviceState {
            id,
            name: spec.display_name.to_string(),
            product_name,
            vendor_id: vid,
            product_id: pid,
            protocol: match spec.proto {
                KeyboardProtocol::Ry5088 => "RongYuan RY5088 HID",
                KeyboardProtocol::Yc3121 => "RongYuan YC3121 HID",
                KeyboardProtocol::RoyalKludge => "Royal Kludge HID",
                KeyboardProtocol::AulaF75 => "AULA F75 HID",
                KeyboardProtocol::AulaF99 => "AULA F99 HID",
                KeyboardProtocol::MchoseG75Pro => "MCHOSE G75 Pro HID",
            },
            category: DeviceCategory::Keyboard,
            sensor: SensorKind::Paw3950,
            cid_mid: None,
            connection,
            online,
            battery: dongle_battery,
            charging: charging_via_usb,
            voltage_mv: None,
            firmware: format_fw_u16(usb_fw_u16),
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
                "Sleeping".into()
            },
        };

        let vendor_input = open_vendor_input_device(api, vid, pid, info.serial_number());
        let mut driver = RongYuanKeyboardDriver {
            transport,
            vendor_input,
            magnetism_report_active: false,
            state,
            usb_fw_u16,
            rf_fw_u16: 0,
            has_wired_sibling,
            has_side_led: spec.has_side_led,
        };
        if online {
            let _ = driver.refresh_full_internal();
        }
        if !is_dongle {
            has_wired_kb = true;
            if firmware_device_id != 0 {
                open_wired_device_ids.insert(firmware_device_id);
            }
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
