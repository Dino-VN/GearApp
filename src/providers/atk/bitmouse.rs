//! Real HID protocol driver for ATK / VXE / NearLink mice using the BITMOUSE protocol.
//!
//! Protocol summary (matching ATK Hub v3 `filter-BKxAh_cR.js`):
//! - Vendor ID: `0x373B` (ATK / NearLink / BitMouse)
//! - HID Interface: `usagePage == 0xFF05`, `usage == 1`
//! - HID Report ID: `0x08`, payload length: 63 bytes (64 bytes on wire including Report ID)
//! - TX Packet layout (63 bytes after Report ID `0x08`):
//!   - `[0]` checksum = `sum(bytes[1..63]) & 0xFF`
//!   - `[1]` cmdCode = `0x72` (`114`)
//!   - `[2]` paramLen
//!   - `[3]` cmdSn (`0` for standard commands)
//!   - `[4]` target (`0` = wired mouse or dongle itself, `1` = wireless mouse via dongle)
//!   - `[5]` commandId
//!   - `[6]` cmdLen
//!   - `[7..63]` payload (`BASE_OFFSET = 7`)
//! - RX Packet layout (after Report ID `0x08` at wire byte 0):
//!   - `[0]` Report ID (`0x08`), `[1]` cmdCode (`0x72`), `[2]` returnStatus (`0` = ok, `2` = ack/ignore, `0xFF` = err),
//!     `[3]` cmdSn, `[4]` target, `[5]` commandId, `[6]` cmdLen, `[7..]` payload.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use crate::device::{
    ButtonBinding, ButtonSlot, ConnectionKind, DeviceCategory, DeviceCommand, DeviceState,
    DpiStage, LodMode, MouseSettings, SensorKind,
};
use crate::providers::hid::{is_permission_error, retain_unopened_blocked};
use crate::providers::{
    BlockedDevice, CommandOutcome, DeviceDriver, DiscoveryResult, HardwareEvent,
};

use super::catalog::{
    bitmouse_has_dpi_led, bitmouse_has_long_range, lookup_bitmouse_model, lookup_bitmouse_pid,
};
use super::connection_from_compx_device_type;

const REPORT_ID: u8 = 0x08;
const PAYLOAD_LEN: usize = 63;
const WIRE_LEN: usize = PAYLOAD_LEN + 1; // 64 bytes
const BASE_OFFSET: usize = 7;

const CMD_CODE_STD: u8 = 0x72; // 114
const CMD_CODE_EVENT: u8 = 0x73; // 115

const BITMOUSE_VIDS: &[u16] = &[0x373B];

// Target byte (`Xt` enum)
const TARGET_LOCAL: u8 = 0; // Wired mouse or dongle itself
const TARGET_WIRELESS_MOUSE: u8 = 1; // Wireless mouse through dongle

// Command IDs (`h` enum in ATK Hub v3 `filter-BKxAh_cR.js`)
const CMD_SET_REPORT_RATE: u8 = 1;
const CMD_SET_DPI: u8 = 2;
const CMD_SET_SILENT_HEIGHT: u8 = 3;
const CMD_SET_BUTTON_KEY: u8 = 5;
const CMD_GET_BATTERY_LEVEL: u8 = 7;
const CMD_GET_CURRENT_MOUSE_CONFIG: u8 = 9;
const CMD_SET_CURRENT_MOUSE_CONFIG: u8 = 10;
const CMD_SET_LINEAR_CORRECTION: u8 = 11;
const CMD_SET_RIPPLE_CONTROL: u8 = 12;
const CMD_SET_MOTION_SYNC: u8 = 13;
const CMD_GET_BATTERY_CHARGING: u8 = 15;
const CMD_SET_LED_LIGHT_EFFECT: u8 = 20;
const CMD_SET_SENSOR_SLEEP_TIME: u8 = 21;
const CMD_SET_STABILIZATION_TIME: u8 = 22;
const CMD_GET_ADDRESS_DATA: u8 = 23;
const CMD_GET_DEVICE_TYPE: u8 = 26;
const CMD_SET_FAR_DISTANCE: u8 = 27;
const CMD_GET_DEVICE_VERSION: u8 = 28;
const CMD_SET_SENSOR_MODEL: u8 = 31;
const CMD_GET_MOUSE_ONLINE_STATUS: u8 = 35;
const CMD_SET_PERFORMANCE_MODE: u8 = 37;
const CMD_MOUSE_CID_MID: u8 = 74;
const CMD_GET_DONGLE_CONNECT_STATUS: u8 = 129;
const CMD_GET_DONGLE_VERSION: u8 = 136;
const CMD_GET_MOUSE_CID_MID_DONGLE: u8 = 137;
const CMD_GET_MOUSE_FEATURE_SUPPORT: u8 = 177;

const ADDR_DPI_START: u16 = 1;
const ADDR_SENSOR_MODEL: u16 = 74;
const ADDR_FAR_DISTANCE: u16 = 75;
const ADDR_LIGHT_CONFIG: u16 = 76;
const ADDR_KEY_MATRIX: u16 = 82;

/// Known BITMOUSE wireless receiver PIDs (fallback if GetDeviceType returns unknown).
fn is_known_receiver_pid(pid: u16) -> bool {
    matches!(
        pid,
        0x11DC // NK mouse 8K NANO dongle (4572)
            | 0x1216 // NK mouse NANO dongle (4630)
            | 0x133F // NK mouse NANO dongle (4927)
            | 0x1295
            | 0x1296
            | 0x12BA
            | 0x12BC
            | 0x1302
            | 0x1332
            | 0x133E
            | 0x1346
            | 0x1347
            | 0x1348
            | 0x134B
            | 0x1375
    )
}

fn bitmouse_checksum(payload_63: &[u8; PAYLOAD_LEN]) -> u8 {
    payload_63[1..]
        .iter()
        .copied()
        .fold(0u8, |acc, b| acc.wrapping_add(b))
}

fn build_packet(
    cmd_id: u8,
    param_len: u8,
    cmd_len: u8,
    target: u8,
    data: &[u8],
) -> [u8; PAYLOAD_LEN] {
    let mut pkt = [0u8; PAYLOAD_LEN];
    pkt[1] = CMD_CODE_STD;
    pkt[2] = param_len;
    pkt[3] = 0; // cmdSn
    pkt[4] = target;
    pkt[5] = cmd_id;
    pkt[6] = cmd_len;
    let copy_len = data.len().min(PAYLOAD_LEN - BASE_OFFSET);
    pkt[BASE_OFFSET..BASE_OFFSET + copy_len].copy_from_slice(&data[..copy_len]);
    pkt[0] = bitmouse_checksum(&pkt);
    pkt
}

/// Normalize a raw `hidapi::read_timeout` buffer into a 64-byte aligned frame:
/// `[0] = report_id (0x08)`, `[1] = cmdCode`, `[2] = status`, `[3] = cmdSn`,
/// `[4] = target`, `[5] = commandId`, `[6] = cmdLen`, `[7..64] = payload`.
fn normalize_bitmouse_rx(buf: &[u8]) -> Option<[u8; WIRE_LEN]> {
    if buf.len() < 7 {
        return None;
    }
    let mut out = [0u8; WIRE_LEN];
    if buf[0] == REPORT_ID && (buf[1] == CMD_CODE_STD || buf[1] == CMD_CODE_EVENT) {
        let n = buf.len().min(WIRE_LEN);
        out[..n].copy_from_slice(&buf[..n]);
        return Some(out);
    }
    // Unsolicited event where report ID sits at [0], byte [1] is 0/checksum, byte [2] is 0x73.
    if buf[0] == REPORT_ID && buf.len() >= 8 && buf[2] == CMD_CODE_EVENT {
        let n = (buf.len() - 1).min(WIRE_LEN - 1);
        out[0] = REPORT_ID;
        out[1..1 + n].copy_from_slice(&buf[1..1 + n]);
        return Some(out);
    }
    // Platform stripped Report ID (byte 0 is already cmdCode 0x72 or 0x73).
    if buf[0] == CMD_CODE_STD || buf[0] == CMD_CODE_EVENT {
        let n = buf.len().min(PAYLOAD_LEN);
        out[0] = REPORT_ID;
        out[1..1 + n].copy_from_slice(&buf[..n]);
        return Some(out);
    }
    None
}

fn decode_report_rate(code: u8) -> u32 {
    match code {
        0 => 1000,
        1 => 500,
        2 => 250,
        3 => 125,
        4 => 8000,
        5 => 4000,
        6 => 2000,
        _ => 1000,
    }
}

fn encode_report_rate(hz: u32) -> u8 {
    match hz {
        125 => 3,
        250 => 2,
        500 => 1,
        1000 => 0,
        2000 => 6,
        4000 => 5,
        8000 => 4,
        _ => 0,
    }
}

fn decode_dpi_block(raw: &[u8]) -> Option<(usize, usize, Vec<DpiStage>)> {
    if raw.len() < 66 {
        return None;
    }
    let current_idx = (raw[0] as usize).min(7);
    let max_stages = (raw[1] as usize).clamp(1, 8);
    let mut stages = Vec::with_capacity(max_stages);
    for i in 0..max_stages {
        let s = 2 + i * 8;
        let x = u16::from_le_bytes([raw[s], raw[s + 1]]) as u32;
        let y = u16::from_le_bytes([raw[s + 2], raw[s + 3]]) as u32;
        let b = raw[s + 4];
        let g = raw[s + 5];
        let r = raw[s + 6];
        let dpi_x = if x >= 50 { x } else { 800 };
        let dpi_y = if y >= 50 { y } else { dpi_x };
        stages.push(DpiStage {
            x: dpi_x,
            y: dpi_y,
            color: (r, g, b),
        });
    }
    Some((
        current_idx.min(stages.len().saturating_sub(1)),
        max_stages,
        stages,
    ))
}

fn decode_bitmouse_lod(sensor: SensorKind, offset_cal: u8) -> u8 {
    let max_lvl = match sensor.lod_mode() {
        LodMode::ElevenStep => 11,
        LodMode::ThreeStep => 3,
        _ => 2,
    };
    offset_cal.saturating_add(1).clamp(1, max_lvl)
}

fn encode_bitmouse_lod(sensor: SensorKind, level: u8) -> Option<(u8, [u8; 2])> {
    let max_lvl = match sensor.lod_mode() {
        LodMode::ElevenStep => 11,
        LodMode::ThreeStep => 3,
        LodMode::TwoStep => 2,
        LodMode::None => return None,
    };
    let clamped = level.clamp(1, max_lvl);
    Some((clamped, [0, clamped.saturating_sub(1)]))
}

fn decode_bitmouse_dpi_led(data: &[u8], prev_mode: u8) -> (bool, u8, u8, u8) {
    let (enabled, mode) = match data.first().copied() {
        Some(1) => (true, 2), // Breathing
        Some(2) => (true, 1), // Steady
        _ => (false, prev_mode),
    };
    let brightness = match data.get(1).copied() {
        Some(85) => 0,
        Some(170) => 1,
        Some(255) => 2,
        _ => 0,
    };
    let speed = match data.get(2).copied() {
        Some(10) => 0,
        Some(15) => 1,
        Some(20) => 2,
        _ => 0,
    };
    (enabled, mode, brightness, speed)
}

fn encode_bitmouse_dpi_led(
    enabled: bool,
    mode: u8,
    brightness: u8,
    speed: u8,
) -> ([u8; 3], u8, u8, u8) {
    let mode_val = if mode == 2 { 2 } else { 1 };
    let bright_idx = brightness.min(2);
    let speed_idx = speed.min(2);
    // BITMOUSE LED modes: 0 = Off, 1 = Breathing, 2 = SteadyOn
    let proto_mode = if !enabled {
        0
    } else if mode_val == 2 {
        1
    } else {
        2
    };
    let proto_bright = match bright_idx {
        0 => 85,
        1 => 170,
        _ => 255,
    };
    let proto_speed = match speed_idx {
        0 => 10,
        1 => 15,
        _ => 20,
    };
    (
        [proto_mode, proto_bright, proto_speed],
        mode_val,
        bright_idx,
        speed_idx,
    )
}

#[derive(Clone, Copy, Debug)]
enum PendingBitmouseEvent {
    DpiChanged(Option<usize>),
    ProfileChanged,
    SleepState(bool),
}

pub struct BitMouseDriver {
    device: HidDevice,
    state: DeviceState,
    is_receiver: bool,
    supports_fps_13k: bool,
    pending_events: VecDeque<PendingBitmouseEvent>,
}

impl BitMouseDriver {
    fn mouse_target(&self) -> u8 {
        if self.is_receiver {
            TARGET_WIRELESS_MOUSE
        } else {
            TARGET_LOCAL
        }
    }

    fn write_and_read(
        device: &HidDevice,
        pending_events: &mut VecDeque<PendingBitmouseEvent>,
        pkt: &[u8; PAYLOAD_LEN],
        timeout_ms: u64,
    ) -> Result<[u8; WIRE_LEN], String> {
        let mut wire = [0u8; WIRE_LEN];
        wire[0] = REPORT_ID;
        wire[1..].copy_from_slice(pkt);

        let expected_cmd = pkt[5];
        let mut last_err = String::new();

        for attempt in 0..3 {
            if let Err(e) = device.write(&wire) {
                last_err = format!("BitMouse HID write failed (cmd 0x{expected_cmd:02X}): {e}");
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
                        let Some(frame) = normalize_bitmouse_rx(&buf[..n]) else {
                            continue;
                        };
                        if let Some(ev) = parse_unsolicited_event(&frame) {
                            pending_events.push_back(ev);
                            continue;
                        }
                        // Intermediate status `2` is ignored by ATK Hub (`if (r == 2) return`).
                        if frame[1] == CMD_CODE_STD && frame[2] == 2 {
                            continue;
                        }
                        if frame[1] == CMD_CODE_STD && frame[5] == expected_cmd {
                            return Ok(frame);
                        }
                        if frame[1] == CMD_CODE_STD
                            && frame[5] == CMD_SET_DPI
                            && expected_cmd != CMD_SET_DPI
                        {
                            pending_events.push_back(PendingBitmouseEvent::DpiChanged(Some(
                                frame[BASE_OFFSET] as usize,
                            )));
                        }
                    }
                    Err(e) => {
                        last_err =
                            format!("BitMouse HID read failed (cmd 0x{expected_cmd:02X}): {e}");
                        break;
                    }
                }
            }

            if last_err.is_empty() {
                last_err = format!(
                    "BitMouse HID timeout waiting for cmd 0x{expected_cmd:02X} (attempt {})",
                    attempt + 1
                );
            }
        }

        Err(last_err)
    }

    fn transfer(&mut self, pkt: &[u8; PAYLOAD_LEN]) -> Result<[u8; WIRE_LEN], String> {
        Self::write_and_read(&self.device, &mut self.pending_events, pkt, 450)
    }

    fn transfer_fast(&mut self, pkt: &[u8; PAYLOAD_LEN]) -> Result<[u8; WIRE_LEN], String> {
        Self::write_and_read(&self.device, &mut self.pending_events, pkt, 240)
    }

    fn get_address_data(&mut self, addr: u16, len: u8) -> Result<Vec<u8>, String> {
        let a = addr.to_le_bytes();
        let pkt = build_packet(
            CMD_GET_ADDRESS_DATA,
            10,
            13,
            self.mouse_target(),
            &[a[0], a[1], len],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err(format!("BitMouse address read 0x{addr:04X} rejected"));
        }
        let actual_len = (reply[BASE_OFFSET + 2] as usize).min(WIRE_LEN - (BASE_OFFSET + 3));
        let take_len = actual_len.min(len as usize);
        Ok(reply[BASE_OFFSET + 3..BASE_OFFSET + 3 + take_len].to_vec())
    }

    fn read_device_type(&mut self) -> Option<ConnectionKind> {
        let pkt = build_packet(CMD_GET_DEVICE_TYPE, 2, 1, TARGET_LOCAL, &[]);
        let reply = self.transfer_fast(&pkt).ok()?;
        if reply[2] == 0xFF {
            return None;
        }
        let code = reply[BASE_OFFSET];
        let conn = connection_from_compx_device_type(code);
        self.is_receiver = !conn.is_wired();
        Some(conn)
    }

    fn check_wireless_online(&mut self) -> Option<bool> {
        if !self.is_receiver {
            return Some(true);
        }
        let pkt = build_packet(CMD_GET_DONGLE_CONNECT_STATUS, 3, 1, TARGET_LOCAL, &[]);
        let reply = self.transfer_fast(&pkt).ok()?;
        if reply[2] == 0xFF {
            return None;
        }
        if reply[BASE_OFFSET] == 0 {
            return Some(false);
        }
        let pkt2 = build_packet(
            CMD_GET_MOUSE_ONLINE_STATUS,
            3,
            1,
            TARGET_WIRELESS_MOUSE,
            &[],
        );
        match self.transfer_fast(&pkt2) {
            // In ATK Hub v3 (`g7`), `mouseStatus == 0` means awake/online and `!= 0` means sleeping.
            Ok(r2) if r2[2] != 0xFF => Some(r2[BASE_OFFSET] == 0),
            Ok(_) => Some(false),
            Err(_) => Some(false),
        }
    }

    fn read_versions(&mut self) {
        if self.is_receiver {
            let dpkt = build_packet(CMD_GET_DONGLE_VERSION, 5, 3, TARGET_LOCAL, &[]);
            if let Ok(reply) = self.transfer_fast(&dpkt)
                && reply[2] != 0xFF
            {
                let v = format!(
                    "{}.{}.{}",
                    reply[BASE_OFFSET],
                    reply[BASE_OFFSET + 1],
                    reply[BASE_OFFSET + 2]
                );
                if v != "0.0.0" {
                    self.state.dongle_firmware = Some(v);
                }
            }
        }
        if self.state.online {
            let mpkt = build_packet(CMD_GET_DEVICE_VERSION, 5, 3, self.mouse_target(), &[]);
            if let Ok(reply) = self.transfer_fast(&mpkt)
                && reply[2] != 0xFF
            {
                let v = format!(
                    "{}.{}.{}",
                    reply[BASE_OFFSET],
                    reply[BASE_OFFSET + 1],
                    reply[BASE_OFFSET + 2]
                );
                if v != "0.0.0" {
                    self.state.firmware = v;
                }
            }
        }
    }

    fn read_cid_mid(&mut self, from_dongle: bool) {
        let pkt = if from_dongle {
            build_packet(CMD_GET_MOUSE_CID_MID_DONGLE, 8, 6, TARGET_LOCAL, &[0])
        } else {
            build_packet(CMD_MOUSE_CID_MID, 8, 6, self.mouse_target(), &[0])
        };
        if let Ok(reply) = self.transfer_fast(&pkt)
            && reply[2] != 0xFF
        {
            let cid = reply[BASE_OFFSET + 1];
            let mid = u32::from_le_bytes([
                reply[BASE_OFFSET + 2],
                reply[BASE_OFFSET + 3],
                reply[BASE_OFFSET + 4],
                reply[BASE_OFFSET + 5],
            ]);
            if cid != 0 || mid != 0 {
                self.state.cid_mid = Some((cid, mid.min(u8::MAX as u32) as u8));
                self.state.has_dpi_led = bitmouse_has_dpi_led(cid, mid);
                if !self.state.has_dpi_led {
                    self.state.settings.dpi_led_enabled = false;
                }
                self.state.has_long_range = bitmouse_has_long_range(cid, mid);
                if !self.state.has_long_range {
                    self.state.settings.long_range_mode = false;
                }
                if let Some(spec) = lookup_bitmouse_model(cid, mid) {
                    self.state.name = spec.name.to_string();
                    self.state.sensor = spec.sensor;
                }
            }
        }
    }

    fn read_battery(&mut self) -> Result<(), String> {
        let pkt = build_packet(CMD_GET_BATTERY_LEVEL, 2, 1, self.mouse_target(), &[]);
        let reply = self.transfer_fast(&pkt)?;
        if reply[2] == 0xFF {
            return Err("BitMouse battery query rejected".into());
        }
        self.state.battery = Some(reply[BASE_OFFSET].min(100));

        let cpkt = build_packet(CMD_GET_BATTERY_CHARGING, 2, 1, self.mouse_target(), &[]);
        if let Ok(creply) = self.transfer_fast(&cpkt)
            && creply[2] != 0xFF
        {
            self.state.charging = creply[BASE_OFFSET] == 1;
        }
        Ok(())
    }

    fn read_mouse_config(&mut self) -> Result<(), String> {
        let pkt = build_packet(
            CMD_GET_CURRENT_MOUSE_CONFIG,
            20,
            18,
            self.mouse_target(),
            &[],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("BitMouse config query rejected".into());
        }
        self.state.settings.profile_index = reply[BASE_OFFSET].min(3);
        self.state.settings.polling_rate_hz = decode_report_rate(reply[BASE_OFFSET + 2]);
        let offset_cal = reply[BASE_OFFSET + 5];
        self.state.settings.lod_level = decode_bitmouse_lod(self.state.sensor, offset_cal);
        self.state.settings.motion_sync = reply[BASE_OFFSET + 6] != 0;
        self.state.settings.angle_snapping = reply[BASE_OFFSET + 7] != 0;
        self.state.settings.ripple_control = reply[BASE_OFFSET + 8] != 0;
        let sleep_secs = u16::from_le_bytes([reply[BASE_OFFSET + 9], reply[BASE_OFFSET + 10]]);
        self.state.settings.sleep_enabled = sleep_secs > 0;
        if sleep_secs > 0 {
            self.state.settings.sleep_secs = sleep_secs;
        }
        self.state.settings.debounce_ms = reply[BASE_OFFSET + 11].min(30);
        Ok(())
    }

    fn read_dpi_stages(&mut self) -> Result<(), String> {
        let mut raw = Vec::with_capacity(70);
        for chunk in 0..7u16 {
            let part = self.get_address_data(ADDR_DPI_START + chunk * 10, 10)?;
            raw.extend_from_slice(&part);
        }
        if let Some((active_idx, _max, stages)) = decode_dpi_block(&raw) {
            self.state.settings.dpi_stages = stages;
            self.state.settings.active_dpi_index = active_idx;
        }
        Ok(())
    }

    fn read_sensor_mode(&mut self) {
        let feat_pkt = build_packet(
            CMD_GET_MOUSE_FEATURE_SUPPORT,
            3,
            1,
            self.mouse_target(),
            &[],
        );
        if let Ok(reply) = self.transfer_fast(&feat_pkt)
            && reply[2] == 0
            && reply[6] >= 1
        {
            self.supports_fps_13k = (reply[BASE_OFFSET] & 0x08) != 0;
        }
        if self.supports_fps_13k {
            let pkt = build_packet(CMD_SET_PERFORMANCE_MODE, 5, 3, self.mouse_target(), &[0]);
            if let Ok(reply) = self.transfer_fast(&pkt)
                && reply[2] != 0xFF
            {
                self.state.settings.sensor_mode = reply[BASE_OFFSET + 1].min(2);
                return;
            }
        }
        if let Ok(data) = self.get_address_data(ADDR_SENSOR_MODEL, 1)
            && let Some(&raw_mode) = data.first()
        {
            self.state.settings.sensor_mode = match raw_mode {
                5 => 2,     // Se.GameHighPerformance -> Max / Extreme
                2 | 4 => 1, // Se.HighPerformance / Se.Game -> Competitive
                _ => 0,     // Se.Auth / LowPerformance / Office -> Standard
            };
        }
    }

    fn read_light_config(&mut self) {
        if !self.state.has_dpi_led {
            self.state.settings.dpi_led_enabled = false;
            return;
        }
        match self.get_address_data(ADDR_LIGHT_CONFIG, 3) {
            Ok(data) => {
                let (enabled, mode, brightness, speed) =
                    decode_bitmouse_dpi_led(&data, self.state.settings.dpi_led_mode);
                self.state.settings.dpi_led_enabled = enabled;
                self.state.settings.dpi_led_mode = mode;
                self.state.settings.dpi_led_brightness = brightness;
                self.state.settings.dpi_led_speed = speed;
            }
            Err(_) => {
                self.state.settings.dpi_led_enabled = false;
            }
        }
    }

    fn read_long_range(&mut self) {
        if !self.state.has_long_range {
            self.state.settings.long_range_mode = false;
            return;
        }
        if let Ok(data) = self.get_address_data(ADDR_FAR_DISTANCE, 1)
            && let Some(&val) = data.first()
        {
            self.state.settings.long_range_mode = val != 0;
        }
    }

    fn read_button_bindings(&mut self) {
        let mut raw = Vec::with_capacity(30);
        for chunk in 0..3u16 {
            let Ok(part) = self.get_address_data(ADDR_KEY_MATRIX + chunk * 10, 10) else {
                return;
            };
            raw.extend_from_slice(&part);
        }
        if raw.len() < 30 {
            return;
        }
        for slot in ButtonSlot::ALL {
            let off = slot.index() * 5;
            let entry = [
                raw[off],
                raw[off + 1],
                raw[off + 2],
                raw[off + 3],
                raw[off + 4],
            ];
            self.state.settings.button_bindings[slot.index()] =
                decode_bitmouse_key_entry(slot, entry);
        }
    }

    fn write_dpi_stage(
        &mut self,
        stage_index: usize,
        stage: DpiStage,
        activate: bool,
    ) -> Result<(), String> {
        let x = (stage.x.min(u16::MAX as u32) as u16).to_le_bytes();
        let y = (stage.y.min(u16::MAX as u32) as u16).to_le_bytes();
        let data = [
            stage_index as u8,
            x[0],
            x[1],
            y[0],
            y[1],
            stage.color.2, // B
            stage.color.1, // G
            stage.color.0, // R
            0,
            u8::from(activate),
        ];
        let pkt = build_packet(CMD_SET_DPI, 12, 10, self.mouse_target(), &data);
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected DPI update".into());
        }
        Ok(())
    }

    fn set_active_dpi_stage(&mut self, stage_index: usize) -> Result<u32, String> {
        let count = self.state.settings.active_stage_count();
        let idx = stage_index.min(count.saturating_sub(1));
        let stage = self
            .state
            .settings
            .dpi_stages
            .get(idx)
            .copied()
            .unwrap_or_else(|| DpiStage::new(800, (139, 242, 46)));
        self.write_dpi_stage(idx, stage, true)?;
        self.state.settings.active_dpi_index = idx;
        Ok(self.state.settings.active_dpi())
    }

    fn set_stage_dpi(&mut self, stage_index: usize, dpi: u32) -> Result<u32, String> {
        if stage_index >= self.state.settings.dpi_stages.len() {
            return Err("DPI stage index out of range".into());
        }
        let clamped = dpi.clamp(self.state.sensor.min_dpi(), self.state.sensor.max_dpi());
        let rounded = ((clamped + 25) / 50 * 50).max(50);
        let mut stage = self.state.settings.dpi_stages[stage_index];
        stage.x = rounded;
        stage.y = rounded;
        let is_active = self.state.settings.active_dpi_index == stage_index;
        self.write_dpi_stage(stage_index, stage, is_active)?;
        self.state.settings.dpi_stages[stage_index] = stage;
        Ok(rounded)
    }

    fn set_stage_color(&mut self, stage_index: usize, color: (u8, u8, u8)) -> Result<(), String> {
        if stage_index >= self.state.settings.dpi_stages.len() {
            return Err("DPI stage index out of range".into());
        }
        let mut stage = self.state.settings.dpi_stages[stage_index];
        stage.color = color;
        let is_active = self.state.settings.active_dpi_index == stage_index;
        self.write_dpi_stage(stage_index, stage, is_active)?;
        self.state.settings.dpi_stages[stage_index] = stage;
        Ok(())
    }

    fn set_polling_rate(&mut self, hz: u32) -> Result<(), String> {
        let code = encode_report_rate(hz);
        let pkt = build_packet(CMD_SET_REPORT_RATE, 3, 1, self.mouse_target(), &[code]);
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected polling rate change".into());
        }
        self.state.settings.polling_rate_hz = decode_report_rate(code);
        Ok(())
    }

    fn set_profile(&mut self, profile: u8) -> Result<(), String> {
        let p = profile.min(3);
        let pkt = build_packet(
            CMD_SET_CURRENT_MOUSE_CONFIG,
            3,
            1,
            self.mouse_target(),
            &[p],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected profile switch".into());
        }
        self.state.settings.profile_index = p;
        let _ = self.read_mouse_config();
        let _ = self.read_dpi_stages();
        self.read_button_bindings();
        Ok(())
    }

    fn set_motion_sync(&mut self, enabled: bool) -> Result<(), String> {
        let pkt = build_packet(
            CMD_SET_MOTION_SYNC,
            3,
            1,
            self.mouse_target(),
            &[u8::from(enabled)],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected Motion Sync change".into());
        }
        self.state.settings.motion_sync = enabled;
        Ok(())
    }

    fn set_ripple_control(&mut self, enabled: bool) -> Result<(), String> {
        let pkt = build_packet(
            CMD_SET_RIPPLE_CONTROL,
            3,
            1,
            self.mouse_target(),
            &[u8::from(enabled)],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected Ripple Control change".into());
        }
        self.state.settings.ripple_control = enabled;
        Ok(())
    }

    fn set_angle_snapping(&mut self, enabled: bool) -> Result<(), String> {
        let pkt = build_packet(
            CMD_SET_LINEAR_CORRECTION,
            3,
            1,
            self.mouse_target(),
            &[u8::from(enabled)],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected Angle Snapping change".into());
        }
        self.state.settings.angle_snapping = enabled;
        Ok(())
    }

    fn set_debounce_ms(&mut self, ms: u8) -> Result<(), String> {
        let clamped = ms.min(30);
        let pkt = build_packet(
            CMD_SET_STABILIZATION_TIME,
            3,
            1,
            self.mouse_target(),
            &[clamped],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected debounce change".into());
        }
        self.state.settings.debounce_ms = clamped;
        Ok(())
    }

    fn set_lod(&mut self, level: u8) -> Result<(), String> {
        let Some((clamped, payload)) = encode_bitmouse_lod(self.state.sensor, level) else {
            return Ok(());
        };
        let pkt = build_packet(CMD_SET_SILENT_HEIGHT, 4, 2, self.mouse_target(), &payload);
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected LOD change".into());
        }
        self.state.settings.lod_level = clamped;
        Ok(())
    }

    fn set_sleep(&mut self, enabled: bool, secs: u16) -> Result<(), String> {
        let value = if enabled { secs.clamp(10, 3600) } else { 0 };
        let b = value.to_le_bytes();
        let pkt = build_packet(CMD_SET_SENSOR_SLEEP_TIME, 5, 2, self.mouse_target(), &b);
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected sleep timer change".into());
        }
        self.state.settings.sleep_enabled = enabled;
        if enabled {
            self.state.settings.sleep_secs = value;
        }
        Ok(())
    }

    fn set_sensor_mode(&mut self, mode: u8) -> Result<(), String> {
        let clamped = mode.min(2);
        if self.supports_fps_13k {
            let corded = u8::from(clamped == 2);
            let pkt = build_packet(
                CMD_SET_PERFORMANCE_MODE,
                5,
                3,
                self.mouse_target(),
                &[1, clamped, corded],
            );
            let reply = self.transfer(&pkt)?;
            if reply[2] == 0xFF {
                return Err("Mouse rejected sensor sampling rate change".into());
            }
        } else {
            // Standard BITMOUSE `Se` enum: 0 = Auth (Standard), 4 = Game (Competitive), 5 = GameHighPerformance (Max).
            let proto = match clamped {
                0 => 0,
                1 => 4,
                _ => 5,
            };
            let pkt = build_packet(CMD_SET_SENSOR_MODEL, 3, 1, self.mouse_target(), &[proto]);
            let reply = self.transfer(&pkt)?;
            if reply[2] == 0xFF {
                return Err("Mouse rejected sensor sampling rate change".into());
            }
        }
        self.state.settings.sensor_mode = clamped;
        Ok(())
    }

    fn set_long_range(&mut self, enabled: bool) -> Result<(), String> {
        let pkt = build_packet(
            CMD_SET_FAR_DISTANCE,
            3,
            1,
            self.mouse_target(),
            &[u8::from(enabled)],
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected Ultra Long Range change".into());
        }
        self.state.settings.long_range_mode = enabled;
        Ok(())
    }

    fn set_dpi_led(
        &mut self,
        enabled: bool,
        mode: u8,
        brightness: u8,
        speed: u8,
    ) -> Result<(), String> {
        let (payload, mode_val, bright_idx, speed_idx) =
            encode_bitmouse_dpi_led(enabled, mode, brightness, speed);
        let pkt = build_packet(
            CMD_SET_LED_LIGHT_EFFECT,
            6,
            3,
            self.mouse_target(),
            &payload,
        );
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected DPI LED change".into());
        }
        self.state.settings.dpi_led_enabled = enabled;
        self.state.settings.dpi_led_mode = mode_val;
        self.state.settings.dpi_led_brightness = bright_idx;
        self.state.settings.dpi_led_speed = speed_idx;
        Ok(())
    }

    fn set_button_binding(
        &mut self,
        slot: ButtonSlot,
        binding: ButtonBinding,
    ) -> Result<(), String> {
        if slot.index() >= ButtonSlot::ALL.len() {
            return Err("This button slot is not present on this mouse".into());
        }
        let enc = encode_bitmouse_binding(binding)?;
        let payload = [slot.index() as u8, enc[0], enc[1], enc[2], enc[3]];
        let pkt = build_packet(CMD_SET_BUTTON_KEY, 8, 5, self.mouse_target(), &payload);
        let reply = self.transfer(&pkt)?;
        if reply[2] == 0xFF {
            return Err("Mouse rejected button remap".into());
        }
        self.state.settings.button_bindings[slot.index()] = binding;
        Ok(())
    }
}

fn parse_unsolicited_event(frame: &[u8; WIRE_LEN]) -> Option<PendingBitmouseEvent> {
    // `we` class (`cmdCode == 115 / 0x73`), `type` sits at byte 2 (or byte 3 when shifted).
    let ev_type = if frame[1] == CMD_CODE_EVENT {
        frame[2]
    } else if frame[2] == CMD_CODE_EVENT {
        frame[3]
    } else {
        return None;
    };
    match ev_type {
        1 => Some(PendingBitmouseEvent::DpiChanged(None)),
        2 => Some(PendingBitmouseEvent::ProfileChanged),
        4 => Some(PendingBitmouseEvent::SleepState(true)),
        5 => Some(PendingBitmouseEvent::SleepState(false)),
        _ => None,
    }
}

impl DeviceDriver for BitMouseDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn poll_status(&mut self) -> Result<(), String> {
        let was_online = self.state.online;
        if let Some(false) = self.check_wireless_online()
            && self.is_receiver
        {
            self.state.online = false;
            self.state.connection = ConnectionKind::Sleeping;
            self.state.last_synced_label = "Mouse sleeping".into();
            return Ok(());
        }

        self.state.online = true;
        if !was_online {
            return self.refresh_full();
        }

        let _ = self.read_battery();
        let _ = self.read_mouse_config();
        let _ = self.read_dpi_stages();
        self.state.last_synced_label = "Live · NearLink HID".into();
        Ok(())
    }

    fn poll_events(&mut self, timeout_ms: i32) -> Vec<HardwareEvent> {
        let mut out = Vec::new();
        let mut buf = [0u8; 65];

        if let Ok(n) = self.device.read_timeout(&mut buf, timeout_ms)
            && n > 0
            && let Some(frame) = normalize_bitmouse_rx(&buf[..n])
        {
            if let Some(ev) = parse_unsolicited_event(&frame) {
                self.pending_events.push_back(ev);
            } else if frame[1] == CMD_CODE_STD && frame[5] == CMD_SET_DPI {
                self.pending_events
                    .push_back(PendingBitmouseEvent::DpiChanged(Some(
                        frame[BASE_OFFSET] as usize,
                    )));
            }
        }

        while let Some(ev) = self.pending_events.pop_front() {
            match ev {
                PendingBitmouseEvent::DpiChanged(idx_hint) => {
                    if self.read_dpi_stages().is_err()
                        && let Some(idx) = idx_hint
                    {
                        let count = self.state.settings.active_stage_count();
                        self.state.settings.active_dpi_index = idx.min(count.saturating_sub(1));
                    }
                    out.push(HardwareEvent::Dpi {
                        device_name: self.state.name.clone(),
                        stage_index: self.state.settings.active_dpi_index,
                        dpi: self.state.settings.active_dpi(),
                    });
                }
                PendingBitmouseEvent::ProfileChanged => {
                    let _ = self.read_mouse_config();
                    let _ = self.read_dpi_stages();
                    out.push(HardwareEvent::Profile {
                        profile: self.state.settings.profile_index,
                    });
                }
                PendingBitmouseEvent::SleepState(asleep) => {
                    self.state.online = !asleep;
                    if asleep {
                        self.state.connection = ConnectionKind::Sleeping;
                        self.state.last_synced_label = "Mouse sleeping".into();
                    } else {
                        let _ = self.refresh_full();
                    }
                }
            }
        }

        out
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        if let Some(conn) = self.read_device_type() {
            self.state.connection = conn;
        }
        let online = self.check_wireless_online().unwrap_or(true);
        self.state.online = online;

        if !online && self.is_receiver {
            self.state.connection = ConnectionKind::Sleeping;
            self.read_versions();
            self.read_cid_mid(true);
            self.state.last_synced_label = "Mouse sleeping".into();
            return Ok(());
        }

        self.read_versions();
        self.read_cid_mid(false);
        if self.state.cid_mid.is_none() && self.is_receiver {
            self.read_cid_mid(true);
        }
        let _ = self.read_battery();
        let _ = self.read_mouse_config();
        let _ = self.read_dpi_stages();
        self.read_sensor_mode();
        self.read_light_config();
        self.read_long_range();
        self.read_button_bindings();
        self.state.last_synced_label = "Live · NearLink HID".into();
        Ok(())
    }

    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String> {
        match cmd {
            DeviceCommand::SetActiveDpiStage { stage_index, .. } => {
                let dpi = self
                    .set_active_dpi_stage(stage_index)
                    .map_err(|e| format!("DPI stage update failed: {e}"))?;
                Ok(CommandOutcome::dpi_changed(
                    self.state.settings.active_dpi_index,
                    dpi,
                ))
            }
            DeviceCommand::SetStageDpi {
                stage_index, dpi, ..
            } => {
                let applied = self
                    .set_stage_dpi(stage_index, dpi)
                    .map_err(|e| format!("DPI write failed: {e}"))?;
                Ok(CommandOutcome::dpi_changed(stage_index, applied))
            }
            DeviceCommand::SetStageColor {
                stage_index, color, ..
            } => {
                self.set_stage_color(stage_index, color)
                    .map_err(|e| format!("DPI color update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetPollingRate { hz, .. } => {
                self.set_polling_rate(hz)
                    .map_err(|e| format!("Polling rate update failed: {e}"))?;
                Ok(CommandOutcome::dirty_with_notice(format!(
                    "Polling rate set to {hz} Hz"
                )))
            }
            DeviceCommand::SetProfile { profile, .. } => {
                self.set_profile(profile)
                    .map_err(|e| format!("Profile switch failed: {e}"))?;
                Ok(CommandOutcome::dirty_with_notice(format!(
                    "Switched to Profile {}",
                    profile + 1
                )))
            }
            DeviceCommand::SetMotionSync { enabled, .. } => {
                self.set_motion_sync(enabled)
                    .map_err(|e| format!("Motion Sync failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetRippleControl { enabled, .. } => {
                self.set_ripple_control(enabled)
                    .map_err(|e| format!("Ripple Control failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetAngleSnapping { enabled, .. } => {
                self.set_angle_snapping(enabled)
                    .map_err(|e| format!("Angle Snapping failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetDebounceMs { ms, .. } => {
                self.set_debounce_ms(ms)
                    .map_err(|e| format!("Debounce update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetLod { level, .. } => {
                self.set_lod(level)
                    .map_err(|e| format!("LOD update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetSleep { enabled, secs, .. } => {
                self.set_sleep(enabled, secs)
                    .map_err(|e| format!("Sleep setting failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetSensorMode { mode, .. } => {
                self.set_sensor_mode(mode)
                    .map_err(|e| format!("Sensor sampling rate failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetLongRange { enabled, .. } => {
                self.set_long_range(enabled)
                    .map_err(|e| format!("Ultra Long Range update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetDpiLed {
                enabled,
                mode,
                brightness,
                speed,
                ..
            } => {
                self.set_dpi_led(enabled, mode, brightness, speed)
                    .map_err(|e| format!("DPI LED update failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            DeviceCommand::SetButtonBinding { slot, binding, .. } => {
                self.set_button_binding(slot, binding)
                    .map_err(|e| format!("Button remap failed: {e}"))?;
                Ok(CommandOutcome::dirty())
            }
            _ => Ok(CommandOutcome::unchanged()),
        }
    }
}

fn decode_bitmouse_key_entry(slot: ButtonSlot, b: [u8; 5]) -> ButtonBinding {
    if b[0] == 0 {
        return slot.default_binding();
    }
    match b[0] {
        255 => ButtonBinding::Disabled,
        1 => match b[2] {
            0 => ButtonBinding::LeftClick,
            1 => ButtonBinding::RightClick,
            2 => ButtonBinding::MiddleClick,
            3 => ButtonBinding::SideBack,
            4 => ButtonBinding::SideForward,
            5 => ButtonBinding::DpiCycle,
            _ => slot.default_binding(),
        },
        2 => match u16::from_le_bytes([b[3], b[4]]) {
            0x00CD => ButtonBinding::PlayPause,
            0x00B5 => ButtonBinding::NextTrack,
            0x00B6 => ButtonBinding::PrevTrack,
            0x00E9 => ButtonBinding::VolumeUp,
            0x00EA => ButtonBinding::VolumeDown,
            0x00E2 => ButtonBinding::Mute,
            _ => slot.default_binding(),
        },
        3 => ButtonBinding::KeyCombo {
            modifiers: b[1],
            keycode: b[3],
        },
        5 => ButtonBinding::DoubleClick,
        10 => ButtonBinding::DpiCycle,
        11 => ButtonBinding::DpiUp,
        12 => ButtonBinding::DpiDown,
        13 => ButtonBinding::ScrollUp,
        14 => ButtonBinding::ScrollDown,
        17..=21 => ButtonBinding::ProfileCycle,
        _ => slot.default_binding(),
    }
}

fn encode_bitmouse_binding(binding: ButtonBinding) -> Result<[u8; 4], String> {
    Ok(match binding {
        ButtonBinding::Disabled => [255, 0, 0, 0],
        ButtonBinding::LeftClick => [1, 0, 0, 0],
        ButtonBinding::RightClick => [1, 0, 1, 0],
        ButtonBinding::MiddleClick => [1, 0, 2, 0],
        ButtonBinding::SideBack => [1, 0, 3, 0],
        ButtonBinding::SideForward => [1, 0, 4, 0],
        ButtonBinding::DoubleClick => [5, 2, 30, 0],
        ButtonBinding::ScrollUp => [13, 0, 0, 0],
        ButtonBinding::ScrollDown => [14, 0, 0, 0],
        ButtonBinding::ScrollLeft
        | ButtonBinding::ScrollRight
        | ButtonBinding::DpiShift
        | ButtonBinding::GShift => {
            return Err("This binding is only supported on Logitech G502 mice".into());
        }
        ButtonBinding::DpiCycle => [10, 0, 0, 0],
        ButtonBinding::DpiUp => [11, 0, 0, 0],
        ButtonBinding::DpiDown => [12, 0, 0, 0],
        ButtonBinding::PollingRateCycle => {
            return Err("Polling rate cycle binding is not supported on this mouse".into());
        }
        ButtonBinding::ProfileCycle => [21, 0, 0, 0],
        ButtonBinding::PlayPause => [2, 0, 0xCD, 0],
        ButtonBinding::NextTrack => [2, 0, 0xB5, 0],
        ButtonBinding::PrevTrack => [2, 0, 0xB6, 0],
        ButtonBinding::VolumeUp => [2, 0, 0xE9, 0],
        ButtonBinding::VolumeDown => [2, 0, 0xEA, 0],
        ButtonBinding::Mute => [2, 0, 0xE2, 0],
        ButtonBinding::KeyCombo { modifiers, keycode } => [3, modifiers, keycode, 0],
    })
}

fn interface_priority(usage_page: u16, usage: u16) -> Option<u8> {
    if usage_page == 0xFF05 && usage == 1 {
        Some(0)
    } else if usage_page == 0xFF05 {
        Some(1)
    } else {
        None
    }
}

pub fn discover(api: &HidApi) -> DiscoveryResult {
    let mut candidates: Vec<_> = api
        .device_list()
        .filter(|info| BITMOUSE_VIDS.contains(&info.vendor_id()))
        .filter_map(|info| {
            let prio = interface_priority(info.usage_page(), info.usage())?;
            Some((prio, info))
        })
        .collect();

    candidates.sort_by_key(|(prio, _)| *prio);

    let mut opened_devices: Vec<BitMouseDriver> = Vec::new();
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
            .unwrap_or("ATK NearLink Mouse")
            .trim()
            .to_string();

        let hid_dev = match info.open_device(api) {
            Ok(dev) => dev,
            Err(err) => {
                let reason = err.to_string();
                let is_perm = is_permission_error(&reason);
                if seen_blocked.insert(dedup_key) {
                    blocked.push(BlockedDevice {
                        product_name,
                        vendor_id: vid,
                        product_id: pid,
                        protocol: "ATK BitMouse HID",
                        reason,
                        is_permission_error: is_perm,
                    });
                }
                continue;
            }
        };

        let mut pending = VecDeque::new();
        let Some(probe_conn) = probe_bitmouse_interface(&hid_dev, &mut pending) else {
            continue;
        };

        seen_keys.insert(dedup_key);

        let is_receiver = match probe_conn {
            Some(conn) => !conn.is_wired(),
            None => is_known_receiver_pid(pid),
        };
        let (default_name, default_sensor) = lookup_bitmouse_pid(pid)
            .map(|(n, s)| (n.to_string(), s))
            .unwrap_or_else(|| (product_name.clone(), SensorKind::Paw3395Ultra));

        let id = format!("bitmouse:{vid:04x}:{pid:04x}:{serial_key}");
        let state = DeviceState {
            id,
            name: default_name,
            product_name,
            vendor_id: vid,
            product_id: pid,
            protocol: "ATK BitMouse HID",
            category: DeviceCategory::Mouse,
            sensor: default_sensor,
            cid_mid: None,
            connection: probe_conn.unwrap_or(ConnectionKind::Wireless8K),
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
            has_dpi_led: false,
            has_long_range: false,
            is_demo: false,
            settings: MouseSettings::default(),
            keyboard: None,
            last_synced_label: "Connecting...".into(),
        };

        let mut driver = BitMouseDriver {
            device: hid_dev,
            state,
            is_receiver,
            supports_fps_13k: false,
            pending_events: pending,
        };

        let _ = driver.refresh_full();
        opened_devices.push(driver);
    }

    let opened_vid_pids: Vec<(u16, u16)> = opened_devices
        .iter()
        .map(|d| (d.state.vendor_id, d.state.product_id))
        .collect();
    retain_unopened_blocked(&mut blocked, &opened_vid_pids);

    DiscoveryResult {
        drivers: opened_devices
            .into_iter()
            .map(|d| Box::new(d) as Box<dyn DeviceDriver>)
            .collect(),
        blocked,
    }
}

fn probe_bitmouse_interface(
    device: &HidDevice,
    pending: &mut VecDeque<PendingBitmouseEvent>,
) -> Option<Option<ConnectionKind>> {
    let type_pkt = build_packet(CMD_GET_DEVICE_TYPE, 2, 1, TARGET_LOCAL, &[]);
    if let Ok(reply) = BitMouseDriver::write_and_read(device, pending, &type_pkt, 200) {
        if reply[2] != 0xFF {
            return Some(Some(connection_from_compx_device_type(reply[BASE_OFFSET])));
        }
        return Some(None);
    }
    let fallbacks = [
        build_packet(CMD_GET_DONGLE_CONNECT_STATUS, 3, 1, TARGET_LOCAL, &[]),
        build_packet(CMD_GET_DONGLE_VERSION, 5, 3, TARGET_LOCAL, &[]),
        build_packet(CMD_GET_CURRENT_MOUSE_CONFIG, 20, 18, TARGET_LOCAL, &[]),
    ];
    for pkt in &fallbacks {
        if BitMouseDriver::write_and_read(device, pending, pkt, 180).is_ok() {
            return Some(None);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmouse_packet_checksum_and_header_match_atk_hub() {
        // GetDeviceType: cmd=26, paramLen=2, cmdLen=1, target=0
        let pkt = build_packet(CMD_GET_DEVICE_TYPE, 2, 1, TARGET_LOCAL, &[]);
        assert_eq!(pkt[1], 0x72);
        assert_eq!(pkt[2], 2);
        assert_eq!(pkt[4], 0);
        assert_eq!(pkt[5], 26);
        assert_eq!(pkt[6], 1);
        let expected = (0x72u8).wrapping_add(2).wrapping_add(26).wrapping_add(1);
        assert_eq!(pkt[0], expected);
    }

    #[test]
    fn bitmouse_polling_rate_roundtrips() {
        for hz in [125, 250, 500, 1000, 2000, 4000, 8000] {
            assert_eq!(decode_report_rate(encode_report_rate(hz)), hz);
        }
    }

    #[test]
    fn bitmouse_dpi_block_decodes_le_values_and_bgr_colors() {
        let mut raw = [0u8; 70];
        raw[0] = 1; // active stage index 1
        raw[1] = 4; // 4 stages
        // Stage 0: 400 DPI, RGB (255, 0, 0) -> stored B=0, G=0, R=255
        raw[2..4].copy_from_slice(&400u16.to_le_bytes());
        raw[4..6].copy_from_slice(&400u16.to_le_bytes());
        raw[6] = 0;
        raw[7] = 0;
        raw[8] = 255;
        // Stage 1: 1600 DPI, RGB (16, 128, 240)
        raw[10..12].copy_from_slice(&1600u16.to_le_bytes());
        raw[12..14].copy_from_slice(&1600u16.to_le_bytes());
        raw[14] = 240;
        raw[15] = 128;
        raw[16] = 16;

        let (active, max_stages, stages) = decode_dpi_block(&raw).expect("valid dpi block");
        assert_eq!(active, 1);
        assert_eq!(max_stages, 4);
        assert_eq!(stages[0].x, 400);
        assert_eq!(stages[0].color, (255, 0, 0));
        assert_eq!(stages[1].x, 1600);
        assert_eq!(stages[1].color, (16, 128, 240));
    }

    #[test]
    fn bitmouse_catalog_resolves_a9_pro_max_nk() {
        let spec = lookup_bitmouse_model(2, 1).expect("ATK A9 Pro Max 2.0 NK");
        assert_eq!(spec.name, "ATK A9 Pro Max 2.0 NK");
        assert_eq!(spec.sensor, SensorKind::Paw3395Ultra);
        assert!(!bitmouse_has_dpi_led(2, 1));
        assert!(!bitmouse_has_dpi_led(2, 14));
        assert!(bitmouse_has_dpi_led(2, 17));
    }

    #[test]
    fn bitmouse_lod_and_dpi_led_encoding_match_atk_hub() {
        assert_eq!(decode_bitmouse_lod(SensorKind::Paw3950Ultra, 0), 1);
        assert_eq!(decode_bitmouse_lod(SensorKind::Paw3950Ultra, 10), 11);
        assert_eq!(decode_bitmouse_lod(SensorKind::Paw3950Ultra, 20), 11);
        assert_eq!(decode_bitmouse_lod(SensorKind::Paw3950, 2), 3);
        assert_eq!(decode_bitmouse_lod(SensorKind::Paw3950, 5), 3);
        assert_eq!(decode_bitmouse_lod(SensorKind::Paw3395Ultra, 5), 2);

        assert_eq!(
            encode_bitmouse_lod(SensorKind::Paw3950Ultra, 11),
            Some((11, [0, 10]))
        );
        assert_eq!(
            encode_bitmouse_lod(SensorKind::Paw3950Ultra, 15),
            Some((11, [0, 10]))
        );
        assert_eq!(
            encode_bitmouse_lod(SensorKind::Paw3950, 3),
            Some((3, [0, 2]))
        );
        assert_eq!(
            encode_bitmouse_lod(SensorKind::Paw3395Se, 3),
            Some((2, [0, 1]))
        );
        assert_eq!(encode_bitmouse_lod(SensorKind::Paw3311, 1), None);

        // Breathing (2) -> proto 1, High (2) -> 255, Slow (0) -> 10
        let (payload, mode, bright, speed) = encode_bitmouse_dpi_led(true, 2, 2, 0);
        assert_eq!(payload, [1, 255, 10]);
        assert_eq!((mode, bright, speed), (2, 2, 0));
        assert_eq!(decode_bitmouse_dpi_led(&payload, 1), (true, 2, 2, 0));

        // Steady (1) -> proto 2, Low (0) -> 85, Fast (2) -> 20
        let (payload2, mode2, bright2, speed2) = encode_bitmouse_dpi_led(true, 1, 0, 2);
        assert_eq!(payload2, [2, 85, 20]);
        assert_eq!((mode2, bright2, speed2), (1, 0, 2));
        assert_eq!(decode_bitmouse_dpi_led(&payload2, 2), (true, 1, 0, 2));

        // Off -> proto 0, keeps prev_mode on decode
        let (off_payload, _, _, _) = encode_bitmouse_dpi_led(false, 2, 1, 1);
        assert_eq!(off_payload, [0, 170, 15]);
        assert_eq!(decode_bitmouse_dpi_led(&off_payload, 2), (false, 2, 1, 1));

        // FarDistance packet
        let far_pkt = build_packet(CMD_SET_FAR_DISTANCE, 3, 1, TARGET_WIRELESS_MOUSE, &[1]);
        assert_eq!(far_pkt[2], 3);
        assert_eq!(far_pkt[4], TARGET_WIRELESS_MOUSE);
        assert_eq!(far_pkt[5], 27);
        assert_eq!(far_pkt[6], 1);
        assert_eq!(far_pkt[BASE_OFFSET], 1);
    }

    #[test]
    fn bitmouse_button_remapping_matches_atk_hub_v3() {
        // Factory-default zero byte resolves per slot
        assert_eq!(
            decode_bitmouse_key_entry(ButtonSlot::Left, [0, 0, 0, 0, 0]),
            ButtonBinding::LeftClick
        );
        assert_eq!(
            decode_bitmouse_key_entry(ButtonSlot::Dpi, [0, 0, 0, 0, 0]),
            ButtonBinding::DpiCycle
        );
        assert_eq!(
            decode_bitmouse_key_entry(ButtonSlot::Back, [255, 0, 0, 0, 0]),
            ButtonBinding::Disabled
        );
        // Ctrl+C read vs write layout
        assert_eq!(
            encode_bitmouse_binding(ButtonBinding::KeyCombo {
                modifiers: 0x01,
                keycode: 0x06
            }),
            Ok([3, 0x01, 0x06, 0])
        );
        assert_eq!(
            decode_bitmouse_key_entry(ButtonSlot::Forward, [3, 0x01, 0, 0x06, 0]),
            ButtonBinding::KeyCombo {
                modifiers: 0x01,
                keycode: 0x06
            }
        );
        // Mouse button write puts mouseValue at p1 (byte 10)
        assert_eq!(
            encode_bitmouse_binding(ButtonBinding::SideForward),
            Ok([1, 0, 4, 0])
        );
        assert_eq!(
            encode_bitmouse_binding(ButtonBinding::DoubleClick),
            Ok([5, 2, 30, 0])
        );
        assert_eq!(
            encode_bitmouse_binding(ButtonBinding::PlayPause),
            Ok([2, 0, 0xCD, 0])
        );
        assert!(encode_bitmouse_binding(ButtonBinding::PollingRateCycle).is_err());
    }
}
