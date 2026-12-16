//! Real HID protocol driver for ATK / VXE / MAD R mice using the COMPX protocol.
//!
//! Protocol summary (matching ATK Hub v3 `filter-QV_QQ2H9.js`):
//! - Vendor IDs: `0x373B` (ATK / Compx), `0x3554` (VXE / Compx)
//! - HID Report ID: `0x08`, payload length: 16 bytes (17 bytes on wire including report ID)
//! - Packet layout:
//!   - `[0]` command_id
//!   - `[1]` command_status (`0` = success)
//!   - `[2..4]` eeprom_address (big-endian u16)
//!   - `[4]` data_valid_len
//!   - `[5..15]` payload (up to 10 bytes)
//!   - `[15]` checksum = `0x55u8.wrapping_sub(0x08u8.wrapping_add(sum(bytes[0..15])))`
//! - EEPROM single-byte values are paired with a 1-byte CRC = `0x55u8.wrapping_sub(value)`.
//! - Unsolicited input report `cmd = 0x0A` (`ReportMouseStatus`) notifies hardware DPI /
//!   polling rate / profile / battery changes in real time.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use crate::device::{ConnectionKind, DeviceCategory, DeviceState, DpiStage, MouseSettings};
use crate::drivers::{BlockedDevice, HardwareEvent, MouseDriver};
use crate::models::{SensorKind, compx_has_dpi_led, lookup_compx_model};

const REPORT_ID: u8 = 0x08;
const PACKET_LEN: usize = 16;
const BASE_OFFSET: usize = 5;

/// Known COMPX / ATK / VXE vendor IDs.
const COMPX_VIDS: &[u16] = &[0x373B, 0x3554];

// Command IDs (`w` enum in ATK Hub)
const CMD_DOWNLOAD_DATA: u8 = 0x01;
const CMD_GET_WIRELESS_ONLINE: u8 = 0x03;
const CMD_GET_BATTERY: u8 = 0x04;
const CMD_SET_EEPROM: u8 = 0x07;
const CMD_GET_EEPROM: u8 = 0x08;
const CMD_REPORT_MOUSE_STATUS: u8 = 0x0A;
const CMD_GET_CURRENT_CONFIG: u8 = 0x0E;
const CMD_SET_CURRENT_CONFIG: u8 = 0x0F;
const CMD_GET_MOUSE_CID_MID: u8 = 0x10;
const CMD_GET_MOUSE_VERSION: u8 = 0x12;
const CMD_GET_DONGLE_VERSION: u8 = 0x1D;

// EEPROM Addresses (`i.Address` enum in ATK Hub)
const ADDR_REPORT_RATE: u16 = 0;
const ADDR_SILENT_HEIGHT: u16 = 10;
const ADDR_DPI_CLASSIC: [u16; 4] = [12, 20, 28, 36];
const ADDR_DPI_COLOR: [u16; 4] = [44, 52, 60, 68];
const ADDR_DPI_RGB_EFFECT: u16 = 76;
const ADDR_STABILIZATION_TIME: u16 = 169;
const ADDR_SENSOR_ENABLE: u16 = 181;
const ADDR_PAW3955_DPI: [u16; 8] = [6912, 6918, 6924, 6930, 6936, 6942, 6948, 6954];

const STATUS_SUCCESS: u8 = 0;

fn compx_checksum(payload_15: &[u8]) -> u8 {
    let sum = payload_15
        .iter()
        .copied()
        .fold(REPORT_ID, |acc, b| acc.wrapping_add(b));
    0x55u8.wrapping_sub(sum)
}

fn eeprom_crc(value: u8) -> u8 {
    0x55u8.wrapping_sub(value)
}

fn build_packet(cmd: u8, eeprom_addr: u16, valid_len: u8, data: &[u8]) -> [u8; PACKET_LEN] {
    let mut pkt = [0u8; PACKET_LEN];
    pkt[0] = cmd;
    pkt[1] = 0;
    let addr_bytes = eeprom_addr.to_be_bytes();
    pkt[2] = addr_bytes[0];
    pkt[3] = addr_bytes[1];
    pkt[4] = valid_len;
    let copy_len = data.len().min(PACKET_LEN - BASE_OFFSET - 1);
    pkt[BASE_OFFSET..BASE_OFFSET + copy_len].copy_from_slice(&data[..copy_len]);
    pkt[15] = compx_checksum(&pkt[..15]);
    pkt
}

fn decode_report_rate(code: u8) -> u32 {
    match code {
        1 => 1000,
        2 => 500,
        4 => 250,
        8 => 125,
        16 => 2000,
        32 => 4000,
        64 => 8000,
        _ => 1000,
    }
}

fn encode_report_rate(hz: u32) -> u8 {
    match hz {
        125 => 8,
        250 => 4,
        500 => 2,
        1000 => 1,
        2000 => 16,
        4000 => 32,
        8000 => 64,
        _ => 1,
    }
}

fn format_bcd_version(major: u8, minor: u8) -> String {
    format!("{:x}.{:02x}", major, minor)
}

pub struct CompxDriver {
    device: HidDevice,
    state: DeviceState,
    /// Cached raw EEPROM blocks so writes do safe read-modify-write without
    /// clobbering unrelated fields (bhop, fast trigger, sensor model, etc.).
    raw_report_block: [u8; 10],
    raw_motion_block: [u8; 10],
    raw_sensor_block: [u8; 6],
    raw_dpi_led_block: [u8; 8],
    pending_status_flags: VecDeque<u8>,
}

impl CompxDriver {
    fn write_and_read(
        device: &HidDevice,
        pending_status_flags: &mut VecDeque<u8>,
        pkt: &[u8; PACKET_LEN],
        timeout_ms: u64,
    ) -> Result<[u8; PACKET_LEN], String> {
        let mut wire = [0u8; PACKET_LEN + 1];
        wire[0] = REPORT_ID;
        wire[1..].copy_from_slice(pkt);

        let expected_cmd = pkt[0];
        let mut last_err = String::new();

        for attempt in 0..3 {
            if let Err(e) = device.write(&wire) {
                last_err = format!("HID write failed (cmd 0x{expected_cmd:02X}): {e}");
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }

            let deadline = Instant::now() + Duration::from_millis(timeout_ms);
            let mut buf = [0u8; 65];

            while Instant::now() < deadline {
                let rem = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .clamp(1, 120) as i32;
                match device.read_timeout(&mut buf, rem) {
                    Ok(0) => continue,
                    Ok(n) => {
                        let Some(reply) = extract_compx_payload(&buf[..n]) else {
                            continue;
                        };
                        if reply[0] == CMD_REPORT_MOUSE_STATUS {
                            pending_status_flags.push_back(reply[BASE_OFFSET]);
                            if expected_cmd != CMD_REPORT_MOUSE_STATUS {
                                continue;
                            }
                        }
                        if reply[0] == expected_cmd {
                            return Ok(reply);
                        }
                    }
                    Err(e) => {
                        last_err = format!("HID read failed (cmd 0x{expected_cmd:02X}): {e}");
                        break;
                    }
                }
            }

            if last_err.is_empty() {
                last_err = format!(
                    "HID timeout waiting for reply to cmd 0x{expected_cmd:02X} (attempt {})",
                    attempt + 1
                );
            }
        }

        Err(last_err)
    }

    fn transfer(&mut self, pkt: &[u8; PACKET_LEN]) -> Result<[u8; PACKET_LEN], String> {
        Self::write_and_read(&self.device, &mut self.pending_status_flags, pkt, 350)
    }

    fn transfer_fast(&mut self, pkt: &[u8; PACKET_LEN]) -> Result<[u8; PACKET_LEN], String> {
        Self::write_and_read(&self.device, &mut self.pending_status_flags, pkt, 200)
    }

    fn get_eeprom(&mut self, addr: u16, len: u8) -> Result<[u8; PACKET_LEN], String> {
        let pkt = build_packet(CMD_GET_EEPROM, addr, len, &[]);
        self.transfer(&pkt)
    }

    fn set_eeprom(&mut self, addr: u16, data: &[u8]) -> Result<(), String> {
        let pkt = build_packet(CMD_SET_EEPROM, addr, data.len() as u8, data);
        let reply = self.transfer(&pkt)?;
        if reply[1] != STATUS_SUCCESS {
            return Err(format!(
                "Mouse rejected EEPROM write at addr {addr} (status={})",
                reply[1]
            ));
        }
        Ok(())
    }

    fn check_wireless_online(&mut self) -> Option<bool> {
        let pkt = build_packet(CMD_GET_WIRELESS_ONLINE, 0, 0, &[]);
        let reply = self.transfer_fast(&pkt).ok()?;
        if reply[1] != STATUS_SUCCESS {
            return None;
        }
        Some(reply[BASE_OFFSET] == 1)
    }

    fn read_mouse_info(&mut self) -> Result<Option<ConnectionKind>, String> {
        let pkt = build_packet(CMD_DOWNLOAD_DATA, 0, 8, &[0x12, 0x34, 0x56, 0x78]);
        let reply = self.transfer(&pkt)?;
        if reply[1] != STATUS_SUCCESS {
            return Ok(None);
        }
        let cid = reply[BASE_OFFSET + 4];
        let mid = reply[BASE_OFFSET + 5];
        let device_type = reply[BASE_OFFSET + 6];
        if cid != 0 || mid != 0 {
            self.apply_cid_mid(cid, mid);
        }
        Ok(Some(ConnectionKind::from_compx_device_type(device_type)))
    }

    fn read_cid_mid(&mut self) -> Result<(), String> {
        let pkt = build_packet(CMD_GET_MOUSE_CID_MID, 0, 0, &[]);
        let reply = self.transfer(&pkt)?;
        if reply[1] != STATUS_SUCCESS {
            return Ok(());
        }
        let cid = reply[BASE_OFFSET];
        let mid = reply[BASE_OFFSET + 1];
        if cid != 0 || mid != 0 {
            self.apply_cid_mid(cid, mid);
        }
        let uid = format!(
            "{:02x}.{:02x}.{:02x}.{:02x}",
            reply[BASE_OFFSET + 6],
            reply[BASE_OFFSET + 7],
            reply[BASE_OFFSET + 8],
            reply[BASE_OFFSET + 9]
        );
        if uid != "00.00.00.00" {
            self.state.serial = uid.to_uppercase();
        }
        Ok(())
    }

    fn apply_cid_mid(&mut self, cid: u8, mid: u8) {
        self.state.cid_mid = Some((cid, mid));
        self.state.has_dpi_led = compx_has_dpi_led(cid, mid);
        if !self.state.has_dpi_led {
            self.state.settings.dpi_led_enabled = false;
        }
        if let Some(spec) = lookup_compx_model(cid, mid) {
            self.state.name = spec.name.to_string();
            self.state.sensor = spec.sensor;
        }
    }

    fn read_battery(&mut self) -> Result<(), String> {
        let pkt = build_packet(CMD_GET_BATTERY, 0, 0, &[]);
        let reply = self.transfer(&pkt)?;
        if reply[1] != STATUS_SUCCESS {
            return Err(format!("Battery query status {}", reply[1]));
        }
        let level = reply[BASE_OFFSET].min(100);
        let charging = reply[BASE_OFFSET + 1] > 0;
        let voltage_mv = u16::from_be_bytes([reply[BASE_OFFSET + 2], reply[BASE_OFFSET + 3]]);
        self.state.battery = Some(level);
        self.state.charging = charging;
        self.state.voltage_mv = if voltage_mv > 0 { Some(voltage_mv) } else { None };
        Ok(())
    }

    fn read_versions(&mut self) {
        let mouse_ver_pkt = build_packet(CMD_GET_MOUSE_VERSION, 0, 0, &[]);
        if let Ok(reply) = self.transfer_fast(&mouse_ver_pkt) {
            if reply[1] == STATUS_SUCCESS {
                let ver = format_bcd_version(reply[BASE_OFFSET], reply[BASE_OFFSET + 1]);
                if ver != "0.00" {
                    self.state.firmware = ver;
                }
            }
        }

        let dongle_ver_pkt = build_packet(CMD_GET_DONGLE_VERSION, 0, 0, &[]);
        if let Ok(reply) = self.transfer_fast(&dongle_ver_pkt) {
            if reply[1] == STATUS_SUCCESS {
                let ver = format_bcd_version(reply[BASE_OFFSET], reply[BASE_OFFSET + 1]);
                if ver != "0.00" {
                    self.state.dongle_firmware = Some(ver);
                }
            }
        }
    }

    fn read_profile(&mut self) {
        let pkt = build_packet(CMD_GET_CURRENT_CONFIG, 0, 0, &[]);
        if let Ok(reply) = self.transfer_fast(&pkt) {
            if reply[1] == STATUS_SUCCESS {
                self.state.settings.profile_index = reply[BASE_OFFSET].min(3);
            }
        }
    }

    fn read_report_rate_and_dpi_meta(&mut self) -> Result<(), String> {
        let reply = self.get_eeprom(ADDR_REPORT_RATE, 10)?;
        if reply[1] != STATUS_SUCCESS {
            return Err(format!("Failed reading reportRate block: {}", reply[1]));
        }
        self.raw_report_block
            .copy_from_slice(&reply[BASE_OFFSET..BASE_OFFSET + 10]);
        let hz = decode_report_rate(self.raw_report_block[0]);
        let max_dpi = (self.raw_report_block[2] as usize).clamp(1, 8);
        let cur_dpi = (self.raw_report_block[4] as usize).min(max_dpi.saturating_sub(1));
        self.state.settings.polling_rate_hz = hz;
        self.state.settings.max_dpi_stages = max_dpi;
        self.state.settings.active_dpi_index = cur_dpi;
        Ok(())
    }

    fn read_dpi_stages(&mut self) -> Result<(), String> {
        let mut colors = [(139u8, 242u8, 46u8); 8];
        for (chunk_idx, &addr) in ADDR_DPI_COLOR.iter().enumerate() {
            if let Ok(reply) = self.get_eeprom(addr, 8) {
                if reply[1] == STATUS_SUCCESS {
                    for slot in 0..2 {
                        let off = BASE_OFFSET + slot * 4;
                        let r = reply[off];
                        let g = reply[off + 1];
                        let b = reply[off + 2];
                        colors[chunk_idx * 2 + slot] = (r, g, b);
                    }
                }
            }
        }

        let mut stages = Vec::with_capacity(8);
        if self.state.sensor.is_paw3955_master() {
            for (idx, &addr) in ADDR_PAW3955_DPI.iter().enumerate() {
                let reply = self.get_eeprom(addr, 6)?;
                if reply[1] != STATUS_SUCCESS {
                    continue;
                }
                let p = BASE_OFFSET;
                let x_base = u16::from_le_bytes([reply[p], reply[p + 1]]) as u32;
                let y_base = u16::from_le_bytes([reply[p + 2], reply[p + 3]]) as u32;
                let dpi_ex = reply[p + 4];
                let x_mult = if (dpi_ex & 1) != 0 { 2 } else { 1 };
                let y_mult = if (dpi_ex & 16) != 0 { 2 } else { 1 };
                stages.push(DpiStage {
                    x: (x_base + 1) * x_mult,
                    y: (y_base + 1) * y_mult,
                    color: colors[idx],
                });
            }
        } else {
            for (chunk_idx, &addr) in ADDR_DPI_CLASSIC.iter().enumerate() {
                let reply = self.get_eeprom(addr, 8)?;
                if reply[1] != STATUS_SUCCESS {
                    continue;
                }
                for slot in 0..2 {
                    let off = BASE_OFFSET + slot * 4;
                    let (x, y) = self.state.sensor.decode_classic_dpi(
                        reply[off],
                        reply[off + 1],
                        reply[off + 2],
                    );
                    stages.push(DpiStage {
                        x,
                        y,
                        color: colors[chunk_idx * 2 + slot],
                    });
                }
            }
        }

        if !stages.is_empty() {
            self.state.settings.dpi_stages = stages;
            let count = self.state.settings.active_stage_count();
            if self.state.settings.active_dpi_index >= count {
                self.state.settings.active_dpi_index = 0;
            }
        }
        Ok(())
    }

    fn read_motion_and_sensor(&mut self) {
        if let Ok(reply) = self.get_eeprom(ADDR_STABILIZATION_TIME, 10) {
            if reply[1] == STATUS_SUCCESS {
                self.raw_motion_block
                    .copy_from_slice(&reply[BASE_OFFSET..BASE_OFFSET + 10]);
                self.state.settings.debounce_ms = self.raw_motion_block[0];
                self.state.settings.motion_sync = self.raw_motion_block[2] != 0;
                let led_sleep = (self.raw_motion_block[4] as u16) * 10;
                if led_sleep > 0 {
                    self.state.settings.sleep_secs = led_sleep;
                }
                self.state.settings.angle_snapping = self.raw_motion_block[6] != 0;
                self.state.settings.ripple_control = self.raw_motion_block[8] != 0;
            }
        }

        if let Ok(reply) = self.get_eeprom(ADDR_SENSOR_ENABLE, 6) {
            if reply[1] == STATUS_SUCCESS {
                self.raw_sensor_block
                    .copy_from_slice(&reply[BASE_OFFSET..BASE_OFFSET + 6]);
                self.state.settings.sleep_enabled = self.raw_sensor_block[0] != 0;
                let sensor_sleep = (self.raw_sensor_block[2] as u16) * 10;
                if sensor_sleep > 0 {
                    self.state.settings.sleep_secs = sensor_sleep;
                }
                self.state.settings.sensor_mode = self.raw_sensor_block[4].min(2);
            }
        }

        if let Ok(reply) = self.get_eeprom(ADDR_SILENT_HEIGHT, 2) {
            if reply[1] == STATUS_SUCCESS {
                self.state.settings.lod_level = reply[BASE_OFFSET];
            }
        }

        if self.state.has_dpi_led {
            if let Ok(reply) = self.get_eeprom(ADDR_DPI_RGB_EFFECT, 8) {
                if reply[1] == STATUS_SUCCESS {
                    self.raw_dpi_led_block
                        .copy_from_slice(&reply[BASE_OFFSET..BASE_OFFSET + 8]);
                    self.state.settings.dpi_led_mode =
                        if self.raw_dpi_led_block[0] == 2 { 2 } else { 1 };
                    self.state.settings.dpi_led_enabled = self.raw_dpi_led_block[6] == 1;
                }
            }
        } else {
            self.state.settings.dpi_led_enabled = false;
        }
    }

    fn write_report_block(&mut self) -> Result<(), String> {
        let block = self.raw_report_block;
        self.set_eeprom(ADDR_REPORT_RATE, &block)
    }

    fn write_motion_block(&mut self) -> Result<(), String> {
        let block = self.raw_motion_block;
        self.set_eeprom(ADDR_STABILIZATION_TIME, &block)
    }

    fn write_sensor_block(&mut self) -> Result<(), String> {
        let block = self.raw_sensor_block;
        self.set_eeprom(ADDR_SENSOR_ENABLE, &block)
    }

    fn handle_status_flag(&mut self, flags: u8, out: &mut Vec<HardwareEvent>) {
        // Bit 0: DPI changed, Bit 1: Report rate changed, Bit 2: Profile changed, Bit 6: Battery changed
        let prev_dpi_idx = self.state.settings.active_dpi_index;
        let prev_hz = self.state.settings.polling_rate_hz;
        let prev_profile = self.state.settings.profile_index;

        if (flags & 0x04) != 0 {
            self.read_profile();
            let _ = self.read_report_rate_and_dpi_meta();
            let _ = self.read_dpi_stages();
            if self.state.settings.profile_index != prev_profile {
                out.push(HardwareEvent::ProfileChanged {
                    profile: self.state.settings.profile_index,
                });
            }
        }

        if (flags & 0x03) != 0 {
            let _ = self.read_report_rate_and_dpi_meta();
            if (flags & 0x01) != 0 || self.state.settings.active_dpi_index != prev_dpi_idx {
                out.push(HardwareEvent::DpiChanged {
                    device_name: self.state.name.clone(),
                    stage_index: self.state.settings.active_dpi_index,
                    dpi: self.state.settings.active_dpi(),
                });
            }
            if (flags & 0x02) != 0 && self.state.settings.polling_rate_hz != prev_hz {
                out.push(HardwareEvent::PollingRateChanged {
                    hz: self.state.settings.polling_rate_hz,
                });
            }
        }

        if (flags & 0x40) != 0 {
            let _ = self.read_battery();
        }
    }
}

impl MouseDriver for CompxDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn poll_status(&mut self) -> Result<(), String> {
        let was_online = self.state.online;
        let wireless_online = self.check_wireless_online();
        let is_wired = self.state.connection.is_wired();

        if let Some(false) = wireless_online {
            if !is_wired {
                self.state.online = false;
                self.state.connection = ConnectionKind::Sleeping;
                self.state.last_synced_label = "Mouse sleeping".into();
                return Ok(());
            }
        }

        self.state.online = true;
        if !was_online {
            return self.refresh_full();
        }

        self.read_battery()?;
        let _ = self.read_report_rate_and_dpi_meta();
        self.state.last_synced_label = "Live · HID".into();
        Ok(())
    }

    fn poll_events(&mut self, timeout_ms: i32) -> Vec<HardwareEvent> {
        let mut events = Vec::new();
        let mut buf = [0u8; 65];

        // Drain any non-blocking reports waiting in the kernel HID ring buffer.
        if let Ok(n) = self.device.read_timeout(&mut buf, timeout_ms) {
            if n > 0 {
                if let Some(reply) = extract_compx_payload(&buf[..n]) {
                    if reply[0] == CMD_REPORT_MOUSE_STATUS {
                        self.pending_status_flags.push_back(reply[BASE_OFFSET]);
                    }
                }
            }
        }

        while let Some(flags) = self.pending_status_flags.pop_front() {
            self.handle_status_flag(flags, &mut events);
        }

        events
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        let online_check = self.check_wireless_online();
        if let Ok(Some(conn)) = self.read_mouse_info() {
            self.state.connection = conn;
        }
        self.read_versions();

        if matches!(online_check, Some(false)) && !self.state.connection.is_wired() {
            self.state.online = false;
            self.state.connection = ConnectionKind::Sleeping;
            self.state.last_synced_label = "Mouse sleeping".into();
            return Ok(());
        }

        self.state.online = true;
        let _ = self.read_cid_mid();
        let _ = self.read_battery();
        self.read_profile();
        let _ = self.read_report_rate_and_dpi_meta();
        let _ = self.read_dpi_stages();
        self.read_motion_and_sensor();
        self.state.last_synced_label = "Live · HID".into();
        Ok(())
    }

    fn set_active_dpi_stage(&mut self, stage_index: usize) -> Result<u32, String> {
        let count = self.state.settings.active_stage_count();
        let idx = stage_index.min(count.saturating_sub(1));
        self.raw_report_block[4] = idx as u8;
        self.raw_report_block[5] = eeprom_crc(idx as u8);
        self.write_report_block()?;
        self.state.settings.active_dpi_index = idx;
        Ok(self.state.settings.active_dpi())
    }

    fn set_stage_dpi(&mut self, stage_index: usize, dpi: u32) -> Result<u32, String> {
        if stage_index >= self.state.settings.dpi_stages.len() {
            return Err("DPI stage index out of range".into());
        }
        let clamped = dpi.clamp(self.state.sensor.min_dpi(), self.state.sensor.max_dpi());
        let rounded = ((clamped + 25) / 50 * 50).max(50);

        if self.state.sensor.is_paw3955_master() {
            let (base, mult) = if rounded < 40_000 {
                ((rounded - 1) as u16, false)
            } else {
                let half = (rounded / 2).saturating_sub(1).min(u16::MAX as u32) as u16;
                (half, true)
            };
            let b = base.to_le_bytes();
            let ex = if mult { 0x11u8 } else { 0u8 };
            let sum = b[0]
                .wrapping_add(b[1])
                .wrapping_add(b[0])
                .wrapping_add(b[1])
                .wrapping_add(ex);
            let crc = 0x55u8.wrapping_sub(sum);
            let payload = [b[0], b[1], b[0], b[1], ex, crc];
            self.set_eeprom(ADDR_PAW3955_DPI[stage_index], &payload)?;
        } else {
            // Classic sensors store 2 DPI stages per 8-byte EEPROM block.
            let pair_idx = stage_index / 2;
            let first_idx = pair_idx * 2;
            let second_idx = first_idx + 1;

            let mut stages_copy = self.state.settings.dpi_stages.clone();
            stages_copy[stage_index].x = rounded;
            stages_copy[stage_index].y = rounded;

            let mut block = [0u8; 8];
            for (slot, idx) in [first_idx, second_idx].into_iter().enumerate() {
                let stage = stages_copy
                    .get(idx)
                    .copied()
                    .unwrap_or_else(|| DpiStage::new(800, (139, 242, 46)));
                let (x_raw, y_raw, ex) = self.state.sensor.encode_classic_dpi(stage.x, stage.y);
                let crc = 0x55u8
                    .wrapping_sub(x_raw.wrapping_add(y_raw).wrapping_add(ex));
                let off = slot * 4;
                block[off] = x_raw;
                block[off + 1] = y_raw;
                block[off + 2] = ex;
                block[off + 3] = crc;
            }
            self.set_eeprom(ADDR_DPI_CLASSIC[pair_idx], &block)?;
        }

        self.state.settings.dpi_stages[stage_index].x = rounded;
        self.state.settings.dpi_stages[stage_index].y = rounded;
        Ok(rounded)
    }

    fn set_polling_rate(&mut self, hz: u32) -> Result<(), String> {
        let code = encode_report_rate(hz);
        self.raw_report_block[0] = code;
        self.raw_report_block[1] = eeprom_crc(code);
        self.write_report_block()?;
        self.state.settings.polling_rate_hz = hz;
        Ok(())
    }

    fn set_profile(&mut self, profile: u8) -> Result<(), String> {
        let p = profile.min(3);
        let pkt = build_packet(CMD_SET_CURRENT_CONFIG, 0, 1, &[p]);
        let reply = self.transfer(&pkt)?;
        if reply[1] != STATUS_SUCCESS {
            return Err(format!("Failed switching profile (status={})", reply[1]));
        }
        self.state.settings.profile_index = p;
        // Switching onboard profile swaps the active EEPROM bank, so re-read settings.
        let _ = self.read_report_rate_and_dpi_meta();
        let _ = self.read_dpi_stages();
        self.read_motion_and_sensor();
        Ok(())
    }

    fn set_motion_sync(&mut self, enabled: bool) -> Result<(), String> {
        let v = u8::from(enabled);
        self.raw_motion_block[2] = v;
        self.raw_motion_block[3] = eeprom_crc(v);
        self.write_motion_block()?;
        self.state.settings.motion_sync = enabled;
        Ok(())
    }

    fn set_ripple_control(&mut self, enabled: bool) -> Result<(), String> {
        let v = u8::from(enabled);
        self.raw_motion_block[8] = v;
        self.raw_motion_block[9] = eeprom_crc(v);
        self.write_motion_block()?;
        self.state.settings.ripple_control = enabled;
        Ok(())
    }

    fn set_angle_snapping(&mut self, enabled: bool) -> Result<(), String> {
        let v = u8::from(enabled);
        self.raw_motion_block[6] = v;
        self.raw_motion_block[7] = eeprom_crc(v);
        self.write_motion_block()?;
        self.state.settings.angle_snapping = enabled;
        Ok(())
    }

    fn set_debounce_ms(&mut self, ms: u8) -> Result<(), String> {
        let clamped = ms.min(20);
        self.raw_motion_block[0] = clamped;
        self.raw_motion_block[1] = eeprom_crc(clamped);
        self.write_motion_block()?;
        self.state.settings.debounce_ms = clamped;
        Ok(())
    }

    fn set_lod(&mut self, level: u8) -> Result<(), String> {
        let clamped = level.clamp(1, 3);
        let data = [clamped, eeprom_crc(clamped)];
        self.set_eeprom(ADDR_SILENT_HEIGHT, &data)?;
        self.state.settings.lod_level = clamped;
        Ok(())
    }

    fn set_sleep(&mut self, enabled: bool, secs: u16) -> Result<(), String> {
        let encoded_tens = ((secs / 10).clamp(1, 255)) as u8;
        let en_u8 = u8::from(enabled);

        self.raw_motion_block[4] = encoded_tens;
        self.raw_motion_block[5] = eeprom_crc(encoded_tens);
        self.write_motion_block()?;

        self.raw_sensor_block[0] = en_u8;
        self.raw_sensor_block[1] = eeprom_crc(en_u8);
        self.raw_sensor_block[2] = encoded_tens;
        self.raw_sensor_block[3] = eeprom_crc(encoded_tens);
        self.write_sensor_block()?;

        self.state.settings.sleep_enabled = enabled;
        self.state.settings.sleep_secs = (encoded_tens as u16) * 10;
        Ok(())
    }

    fn set_sensor_mode(&mut self, mode: u8) -> Result<(), String> {
        let val = mode.min(2);
        self.raw_sensor_block[4] = val;
        self.raw_sensor_block[5] = eeprom_crc(val);
        self.write_sensor_block()?;
        self.state.settings.sensor_mode = val;
        Ok(())
    }

    fn set_dpi_led(&mut self, enabled: bool, mode: u8) -> Result<(), String> {
        let mode_val = if mode == 2 { 2 } else { 1 };
        let en_val = u8::from(enabled);
        self.raw_dpi_led_block[0] = mode_val;
        self.raw_dpi_led_block[1] = eeprom_crc(mode_val);
        self.raw_dpi_led_block[6] = en_val;
        self.raw_dpi_led_block[7] = eeprom_crc(en_val);
        let block = self.raw_dpi_led_block;
        self.set_eeprom(ADDR_DPI_RGB_EFFECT, &block)?;
        self.state.settings.dpi_led_enabled = enabled;
        self.state.settings.dpi_led_mode = mode_val;
        Ok(())
    }
}

fn extract_compx_payload(buf: &[u8]) -> Option<[u8; PACKET_LEN]> {
    if buf.len() >= PACKET_LEN + 1 && buf[0] == REPORT_ID {
        let mut out = [0u8; PACKET_LEN];
        out.copy_from_slice(&buf[1..1 + PACKET_LEN]);
        return Some(out);
    }
    if buf.len() == PACKET_LEN && buf[0] != 0x0D {
        let mut out = [0u8; PACKET_LEN];
        out.copy_from_slice(buf);
        return Some(out);
    }
    None
}

/// Priority score for selecting the vendor control HID interface across macOS & Windows.
/// - Windows exposes each Top-Level Collection separately (`usage_page == 0xFF04, usage == 2`).
/// - macOS exposes a composite vendor interface whose `PrimaryUsagePage` may be `0xFF05`,
///   `0xFF04`, or `0xFF02` while `DeviceUsagePairs` contains `0xFF04 / usage 2`.
fn interface_priority(usage_page: u16, usage: u16) -> Option<u8> {
    if usage_page == 0xFF04 && usage == 2 {
        Some(0)
    } else if usage_page == 0xFF02 && usage == 2 {
        Some(1)
    } else if cfg!(windows) && usage_page == 0xFF05 && usage == 1 {
        // Windows separates Top-Level Collections; 0xFF05/1 belongs to BitMouse.
        None
    } else if usage_page >= 0xFF00 {
        Some(2)
    } else {
        None
    }
}

pub struct CompxDiscovery {
    pub drivers: Vec<CompxDriver>,
    pub blocked: Vec<BlockedDevice>,
}

pub fn discover_compx_devices(api: &HidApi) -> CompxDiscovery {
    let mut candidates: Vec<_> = api
        .device_list()
        .filter(|info| COMPX_VIDS.contains(&info.vendor_id()))
        .filter_map(|info| {
            let prio = interface_priority(info.usage_page(), info.usage())?;
            Some((prio, info))
        })
        .collect();

    // Try the highest-priority vendor interfaces first (0xFF04/2 before generic >=0xFF00).
    candidates.sort_by_key(|(prio, _)| *prio);

    let mut opened_devices = Vec::new();
    let mut blocked = Vec::new();
    let mut seen_keys: HashSet<(u16, u16, String)> = HashSet::new();
    let mut seen_blocked: HashSet<(u16, u16, String)> = HashSet::new();

    for (_prio, info) in candidates {
        let vid = info.vendor_id();
        let pid = info.product_id();
        let serial_key = info
            .serial_number()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("if{}", info.interface_number()));
        let dedup_key = (vid, pid, serial_key.clone());
        if seen_keys.contains(&dedup_key) {
            continue;
        }

        let product_name = info
            .product_string()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("ATK Mouse")
            .trim()
            .to_string();

        let hid_dev = match info.open_device(api) {
            Ok(dev) => dev,
            Err(err) => {
                let reason = err.to_string();
                let is_perm = reason.contains("0xE00002E2")
                    || reason.to_lowercase().contains("not permitted")
                    || reason.to_lowercase().contains("access is denied");
                if seen_blocked.insert(dedup_key) {
                    blocked.push(BlockedDevice {
                        product_name,
                        vendor_id: vid,
                        product_id: pid,
                        protocol: "ATK COMPX HID",
                        reason,
                        is_permission_error: is_perm,
                    });
                }
                continue;
            }
        };

        // Probe the interface with COMPX Report ID 0x08.
        let mut pending = VecDeque::new();
        let probe_ok = probe_compx_interface(&hid_dev, &mut pending);
        if !probe_ok {
            continue;
        }

        seen_keys.insert(dedup_key);

        let id = format!("compx:{vid:04x}:{pid:04x}:{serial_key}");
        let state = DeviceState {
            id,
            name: product_name.clone(),
            product_name,
            vendor_id: vid,
            product_id: pid,
            protocol: "ATK COMPX HID",
            category: DeviceCategory::Mouse,
            sensor: SensorKind::Paw3950Ultra,
            cid_mid: None,
            connection: ConnectionKind::Wireless1K,
            online: true,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: "Unknown".into(),
            dongle_firmware: None,
            serial: info
                .serial_number()
                .filter(|s| !s.is_empty())
                .unwrap_or("—")
                .to_string(),
            has_dpi_led: true,
            is_demo: false,
            settings: MouseSettings::default(),
            last_synced_label: "Connecting...".into(),
        };

        let mut driver = CompxDriver {
            device: hid_dev,
            state,
            raw_report_block: [1, eeprom_crc(1), 4, eeprom_crc(4), 0, eeprom_crc(0), 0, eeprom_crc(0), 0, eeprom_crc(0)],
            raw_motion_block: [4, eeprom_crc(4), 1, eeprom_crc(1), 18, eeprom_crc(18), 0, eeprom_crc(0), 0, eeprom_crc(0)],
            raw_sensor_block: [1, eeprom_crc(1), 18, eeprom_crc(18), 0, eeprom_crc(0)],
            raw_dpi_led_block: [1, eeprom_crc(1), 128, eeprom_crc(128), 3, eeprom_crc(3), 1, eeprom_crc(1)],
            pending_status_flags: pending,
        };

        let _ = driver.refresh_full();
        opened_devices.push(driver);
    }

    // Drop blocked entries if another interface for the same (vid, pid) opened cleanly.
    blocked.retain(|b| {
        !opened_devices
            .iter()
            .any(|d| d.state.vendor_id == b.vendor_id && d.state.product_id == b.product_id)
    });

    CompxDiscovery {
        drivers: opened_devices,
        blocked,
    }
}

fn probe_compx_interface(device: &HidDevice, pending: &mut VecDeque<u8>) -> bool {
    let probes = [
        build_packet(CMD_GET_WIRELESS_ONLINE, 0, 0, &[]),
        build_packet(CMD_GET_DONGLE_VERSION, 0, 0, &[]),
        build_packet(CMD_GET_MOUSE_VERSION, 0, 0, &[]),
        build_packet(CMD_GET_BATTERY, 0, 0, &[]),
    ];
    for pkt in &probes {
        if CompxDriver::write_and_read(device, pending, pkt, 180).is_ok() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{SensorKind, compx_has_dpi_led, lookup_compx_model};

    #[test]
    fn compx_packet_checksum_matches_atk_hub() {
        // GetBatteryLevel: cmd=4, rest=0, checksum = 0x55 - (0x08 + 0x04) = 0x49
        let pkt = build_packet(CMD_GET_BATTERY, 0, 0, &[]);
        assert_eq!(pkt[0], 0x04);
        assert_eq!(pkt[15], 0x49);

        // GetEEPROM addr=0x00A9 (169), len=10
        let pkt2 = build_packet(CMD_GET_EEPROM, ADDR_STABILIZATION_TIME, 10, &[]);
        assert_eq!(pkt2[2], 0x00);
        assert_eq!(pkt2[3], 0xA9);
        assert_eq!(pkt2[4], 10);
        let expected = 0x55u8.wrapping_sub(
            0x08u8
                .wrapping_add(0x08)
                .wrapping_add(0xA9)
                .wrapping_add(10),
        );
        assert_eq!(pkt2[15], expected);
    }

    #[test]
    fn polling_rate_roundtrips() {
        for hz in [125, 250, 500, 1000, 2000, 4000, 8000] {
            assert_eq!(decode_report_rate(encode_report_rate(hz)), hz);
        }
    }

    #[test]
    fn dpi_roundtrips_across_sensors() {
        for sensor in [
            SensorKind::Paw3950Ultra,
            SensorKind::Paw3950,
            SensorKind::Paw3395,
            SensorKind::Paw3395Ultra,
            SensorKind::Core26K,
        ] {
            for dpi in [400u32, 800, 1600, 3200, 6400, 12000, 20000] {
                if dpi > sensor.max_dpi() {
                    continue;
                }
                let (xr, yr, ex) = sensor.encode_classic_dpi(dpi, dpi);
                let (dx, dy) = sensor.decode_classic_dpi(xr, yr, ex);
                assert_eq!((dx, dy), (dpi, dpi), "sensor={sensor:?} dpi={dpi}");
            }
        }
    }

    #[test]
    fn cid_mid_catalog_resolves_flagship_atk_models() {
        let f1_v2 = lookup_compx_model(1, 8).expect("ATK F1 Ultimate 2.0");
        assert_eq!(f1_v2.name, "ATK F1 Ultimate 2.0");
        assert_eq!(f1_v2.sensor, SensorKind::Paw3950Ultra);
        assert!(!compx_has_dpi_led(1, 8));
        assert!(!compx_has_dpi_led(2, 85));
        assert!(compx_has_dpi_led(1, 32));

        let f1 = lookup_compx_model(2, 42).expect("ATK F1 Ultimate");
        assert_eq!(f1.name, "ATK F1 Ultimate");
    }
}
