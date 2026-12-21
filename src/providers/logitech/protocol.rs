//! Pure Logitech HID++ 2.0 packet codecs, CRC-CCITT, battery/DPI/report-rate parsers,
//! and lossless `0x8100` Onboard Profiles 256-byte sector Read-Modify-Write logic.
//!
//! Layer 1 pure module: zero `hidapi`, zero `gpui`, 100% unit-testable offline.

use crate::device::{ButtonBinding, ButtonSlot, DpiStage};

pub const REPORT_ID_SHORT: u8 = 0x10;
pub const REPORT_ID_LONG: u8 = 0x11;
pub const SHORT_REPORT_LEN: usize = 7;
pub const LONG_REPORT_LEN: usize = 20;

/// Software ID embedded in the low nibble of the `func_sw` byte (`0x08` avoids kernel `0x01`).
pub const SW_ID: u8 = 0x08;
/// HID++ device index for direct wired USB devices.
pub const DIRECT_USB_INDEX: u8 = 0xFF;

/// HID++ 2.0 feature IDs used by Logitech G502 series mice.
pub const FEAT_ROOT: u16 = 0x0000;
pub const FEAT_DEVICE_FW_VERSION: u16 = 0x0003;
pub const FEAT_DEVICE_NAME: u16 = 0x0005;
pub const FEAT_BATTERY_LEVEL_STATUS: u16 = 0x1000;
pub const FEAT_BATTERY_VOLTAGE: u16 = 0x1001;
pub const FEAT_UNIFIED_BATTERY: u16 = 0x1004;
pub const FEAT_ADJUSTABLE_DPI: u16 = 0x2201;
pub const FEAT_ADJUSTABLE_REPORT_RATE: u16 = 0x8060;
pub const FEAT_ONBOARD_PROFILES: u16 = 0x8100;

/// HID++ 1.0 / 2.0 error response sub-IDs.
pub const HIDPP10_ERROR_SUB_ID: u8 = 0x8F;
pub const HIDPP20_ERROR_SUB_ID: u8 = 0xFF;

/// `0x8100` Onboard Profiles constants.
pub const PROFILE_SECTOR_SIZE: usize = 256;
pub const USER_PROFILES_SECTOR: u16 = 0x0000;
pub const ROM_PROFILES_SECTOR_BASE: u16 = 0x0100;
pub const ONBOARD_MODE_ONBOARD: u8 = 0x01;

/// Default stage dot colors shown in GearApp's DPI stage list for Logitech mice.
pub const LOGITECH_STAGE_COLORS: [(u8, u8, u8); 5] = [
    (68, 129, 232), // Blue
    (52, 179, 108), // Emerald
    (232, 169, 44), // Amber
    (224, 90, 58),  // Coral Red
    (168, 92, 232), // Violet
];

/// Logitech CRC-CCITT (seed `0xFFFF`, polynomial `0x1021`) used for `0x8100` flash sectors.
pub fn crc_ccitt(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        let temp = (crc >> 8) ^ u16::from(byte);
        crc <<= 8;
        let mut quick = temp ^ (temp >> 4);
        crc ^= quick;
        quick <<= 5;
        crc ^= quick;
        quick <<= 7;
        crc ^= quick;
    }
    crc
}

/// Build a 7-byte HID++ short report (`0x10`).
pub fn build_short_request(
    dev_idx: u8,
    feat_idx: u8,
    func_id: u8,
    params: &[u8],
) -> [u8; SHORT_REPORT_LEN] {
    let mut pkt = [0u8; SHORT_REPORT_LEN];
    pkt[0] = REPORT_ID_SHORT;
    pkt[1] = dev_idx;
    pkt[2] = feat_idx;
    pkt[3] = ((func_id & 0x0F) << 4) | (SW_ID & 0x0F);
    let n = params.len().min(3);
    pkt[4..4 + n].copy_from_slice(&params[..n]);
    pkt
}

/// Build a 20-byte HID++ long report (`0x11`).
pub fn build_long_request(
    dev_idx: u8,
    feat_idx: u8,
    func_id: u8,
    params: &[u8],
) -> [u8; LONG_REPORT_LEN] {
    let mut pkt = [0u8; LONG_REPORT_LEN];
    pkt[0] = REPORT_ID_LONG;
    pkt[1] = dev_idx;
    pkt[2] = feat_idx;
    pkt[3] = ((func_id & 0x0F) << 4) | (SW_ID & 0x0F);
    let n = params.len().min(16);
    pkt[4..4 + n].copy_from_slice(&params[..n]);
    pkt
}

/// Parsed outcome of comparing an incoming HID++ report against an in-flight request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResponseMatch {
    /// Reply matched our request; carries the 16-byte parameter slice (short replies zero-padded).
    Matched([u8; 16]),
    /// Device returned a HID++ 1.0 or 2.0 error for our request.
    HidppError { is_hidpp20: bool, code: u8 },
    /// Unrelated packet (notification, different device index, or different software ID).
    Ignore,
}

/// Match an incoming HID++ report against `(dev_idx, feat_idx, func_id)`.
pub fn match_response(buf: &[u8], dev_idx: u8, feat_idx: u8, func_id: u8) -> ResponseMatch {
    if buf.len() < SHORT_REPORT_LEN {
        return ResponseMatch::Ignore;
    }
    let report_id = buf[0];
    if report_id != REPORT_ID_SHORT && report_id != REPORT_ID_LONG {
        return ResponseMatch::Ignore;
    }
    let pkt_dev = buf[1];
    // Some direct-USB Logitech devices echo 0xFF or 0x00/0x01; for receiver slots, match exact index.
    let dev_ok = if dev_idx == DIRECT_USB_INDEX {
        pkt_dev == DIRECT_USB_INDEX || pkt_dev == 0x00 || pkt_dev == 0x01
    } else {
        pkt_dev == dev_idx
    };
    if !dev_ok {
        return ResponseMatch::Ignore;
    }

    let sub_id = buf[2];
    let expected_func_sw = ((func_id & 0x0F) << 4) | (SW_ID & 0x0F);

    if sub_id == HIDPP20_ERROR_SUB_ID && buf.len() >= 6 {
        if buf[3] == feat_idx && buf[4] == expected_func_sw {
            return ResponseMatch::HidppError {
                is_hidpp20: true,
                code: buf[5],
            };
        }
        return ResponseMatch::Ignore;
    }
    if sub_id == HIDPP10_ERROR_SUB_ID && buf.len() >= 6 {
        if buf[3] == feat_idx && buf[4] == expected_func_sw {
            return ResponseMatch::HidppError {
                is_hidpp20: false,
                code: buf[5],
            };
        }
        return ResponseMatch::Ignore;
    }

    if sub_id == feat_idx && buf[3] == expected_func_sw {
        let mut params = [0u8; 16];
        let avail = buf.len().saturating_sub(4).min(16);
        params[..avail].copy_from_slice(&buf[4..4 + avail]);
        return ResponseMatch::Matched(params);
    }

    ResponseMatch::Ignore
}

pub fn hidpp_error_label(is_hidpp20: bool, code: u8) -> &'static str {
    if is_hidpp20 {
        match code {
            0x01 => "Unknown",
            0x02 => "InvalidArgument",
            0x03 => "OutOfRange",
            0x04 => "HardwareError",
            0x05 => "LogitechInternal",
            0x06 => "InvalidFeatureIndex",
            0x07 => "InvalidFunctionId",
            0x08 => "Busy",
            0x09 => "Unsupported",
            _ => "UnknownHidpp20Error",
        }
    } else {
        match code {
            0x01 => "Success",
            0x02 => "InvalidSubId",
            0x03 => "InvalidAddress",
            0x04 => "InvalidValue",
            0x05 => "ConnectFail",
            0x06 => "TooManyDevices",
            0x07 => "AlreadyExists",
            0x08 => "Busy",
            0x09 => "UnknownDevice",
            0x0A => "ResourceError",
            0x0B => "RequestUnavailable",
            _ => "UnknownHidpp10Error",
        }
    }
}

/// Decoded `0x0003` (`DEVICE_FW_VERSION`) function `0x00` response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceIds {
    pub entity_count: u8,
    pub unit_id: [u8; 4],
    pub bt_id: Option<u16>,
    pub ble_id: Option<u16>,
    pub wpid: Option<u16>,
    pub usb_id: Option<u16>,
}

impl DeviceIds {
    pub fn serial_hex(&self) -> String {
        format!(
            "{:02X}{:02X}{:02X}{:02X}",
            self.unit_id[0], self.unit_id[1], self.unit_id[2], self.unit_id[3]
        )
    }
}

pub fn parse_device_ids(params: &[u8; 16]) -> DeviceIds {
    let entity_count = params[0];
    let unit_id = [params[1], params[2], params[3], params[4]];
    let transport_bits = params[6];
    let model_id = &params[7..13];
    let mut offset = 0usize;
    let mut take_id = |flag: u8| -> Option<u16> {
        if (transport_bits & flag) != 0 && offset + 2 <= model_id.len() {
            let id = u16::from_be_bytes([model_id[offset], model_id[offset + 1]]);
            offset += 2;
            Some(id)
        } else {
            None
        }
    };
    let bt_id = take_id(0x01);
    let ble_id = take_id(0x02);
    let wpid = take_id(0x04);
    let usb_id = take_id(0x08);
    DeviceIds {
        entity_count,
        unit_id,
        bt_id,
        ble_id,
        wpid,
        usb_id,
    }
}

/// Decoded `0x0003` (`DEVICE_FW_VERSION`) function `0x10` firmware entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirmwareEntity {
    pub entity_type: u8,
    pub prefix: String,
    pub major: u8,
    pub minor: u8,
    pub build: u16,
}

impl FirmwareEntity {
    pub fn format_version(&self) -> String {
        if self.build != 0 {
            format!("{:02X}.{:02X}.B{:04X}", self.major, self.minor, self.build)
        } else {
            format!("{:02X}.{:02X}", self.major, self.minor)
        }
    }
}

pub fn parse_firmware_entity(params: &[u8; 16]) -> Option<FirmwareEntity> {
    let entity_type = params[0] & 0x0F;
    if entity_type > 2 {
        return None;
    }
    let prefix: String = params[1..4]
        .iter()
        .copied()
        .filter(|b| b.is_ascii_graphic())
        .map(char::from)
        .collect();
    let major = params[4];
    let minor = params[5];
    let build = u16::from_be_bytes([params[6], params[7]]);
    Some(FirmwareEntity {
        entity_type,
        prefix,
        major,
        minor,
        build,
    })
}

/// Normalized battery reading from `0x1004`, `0x1000`, or `0x1001`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryReading {
    pub percent: Option<u8>,
    pub charging: bool,
    pub voltage_mv: Option<u16>,
}

/// Decode `0x1004` (`UNIFIED_BATTERY`) function `0x10` (`getStatus`).
pub fn parse_unified_battery(params: &[u8; 16]) -> BatteryReading {
    let soc = params[0];
    let level_mask = params[1];
    let status = params[2];
    let percent = if soc > 0 && soc <= 100 {
        Some(soc)
    } else if (level_mask & 0x08) != 0 {
        Some(90)
    } else if (level_mask & 0x04) != 0 {
        Some(50)
    } else if (level_mask & 0x02) != 0 {
        Some(20)
    } else if (level_mask & 0x01) != 0 {
        Some(5)
    } else {
        None
    };
    let charging = matches!(status, 1..=4);
    BatteryReading {
        percent,
        charging,
        voltage_mv: None,
    }
}

/// Decode `0x1000` (`BATTERY_LEVEL_STATUS`) function `0x00`.
pub fn parse_battery_level_status(params: &[u8; 16]) -> BatteryReading {
    let level = params[0];
    let status = params[2];
    BatteryReading {
        percent: (level > 0 && level <= 100).then_some(level),
        charging: matches!(status, 1..=4),
        voltage_mv: None,
    }
}

/// Decode `0x1001` (`BATTERY_VOLTAGE`) function `0x00`.
pub fn parse_battery_voltage(params: &[u8; 16]) -> BatteryReading {
    let mv = u16::from_be_bytes([params[0], params[1]]);
    let flags = params[2];
    let charging = (flags & 0x80) != 0 || (flags & 0x10) != 0;
    let is_full = (flags & 0x80) != 0 && (flags & 0x03) == 0x02;
    let percent = if is_full {
        Some(100)
    } else if mv >= 3000 {
        Some(estimate_liion_pct(mv))
    } else {
        None
    };
    BatteryReading {
        percent,
        charging,
        voltage_mv: (mv > 0).then_some(mv),
    }
}

/// Piecewise linear Li-ion discharge curve matching Solaar's voltage-to-percentage table.
pub fn estimate_liion_pct(mv: u16) -> u8 {
    const CURVE: &[(u16, u8)] = &[
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3560, 5),
        (3400, 1),
    ];
    if mv >= CURVE[0].0 {
        return 100;
    }
    for win in CURVE.windows(2) {
        let (hi_v, hi_p) = win[0];
        let (lo_v, lo_p) = win[1];
        if mv >= lo_v {
            let span_v = u32::from(hi_v - lo_v).max(1);
            let span_p = u32::from(hi_p - lo_p);
            let pct = u32::from(lo_p) + (u32::from(mv - lo_v) * span_p) / span_v;
            return pct.min(100) as u8;
        }
    }
    1
}

/// Convert `0x8060` / `0x8100` interval in ms (`1, 2, 4, 8`) to Hz (`1000, 500, 250, 125`).
pub fn rate_ms_to_hz(rate_ms: u8) -> u32 {
    match rate_ms {
        1 => 1000,
        2 => 500,
        4 => 250,
        8 => 125,
        0 => 1000,
        other => (1000 / u32::from(other)).clamp(125, 1000),
    }
}

/// Convert polling rate Hz (`125, 250, 500, 1000`) to `0x8060` / `0x8100` interval in ms.
pub fn hz_to_rate_ms(hz: u32) -> u8 {
    match hz {
        ..=187 => 8,
        188..=375 => 4,
        376..=750 => 2,
        _ => 1,
    }
}

/// Decode `0x2201` (`ADJUSTABLE_DPI`) function `0x20` (`getSensorDpi`) -> `(current_dpi, default_dpi)`.
pub fn parse_adjustable_dpi(params: &[u8; 16]) -> (u32, u32) {
    let cur = u16::from_be_bytes([params[1], params[2]]) as u32;
    let def = u16::from_be_bytes([params[3], params[4]]) as u32;
    (cur, def)
}

/// Decoded `0x8100` (`ONBOARD_PROFILES`) function `0x00` descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnboardProfilesDesc {
    pub memory_model_id: u8,
    pub profile_format_id: u8,
    pub macro_format_id: u8,
    pub profile_count: u8,
    pub rom_profile_count: u8,
    pub button_count: u8,
    pub sector_count: u8,
    pub sector_size: u16,
    pub mechanical_layout: u8,
    pub various_info: u8,
}

impl OnboardProfilesDesc {
    pub fn parse(params: &[u8; 16]) -> Self {
        Self {
            memory_model_id: params[0],
            profile_format_id: params[1],
            macro_format_id: params[2],
            profile_count: params[3],
            rom_profile_count: params[4],
            button_count: params[5].min(16),
            sector_count: params[6],
            sector_size: u16::from_be_bytes([params[7], params[8]]),
            mechanical_layout: params[9],
            various_info: params[10],
        }
    }

    pub fn is_supported(&self) -> bool {
        self.memory_model_id == 0x01
            && (1..=5).contains(&self.profile_format_id)
            && self.macro_format_id == 0x01
            && self.profile_count > 0
            && self.sector_size == PROFILE_SECTOR_SIZE as u16
    }
}

/// Entry in `0x8100` profile directory sector (`0x0000`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileDirEntry {
    pub sector_addr: u16,
    pub enabled: bool,
}

/// Parse profile directory sector (`0x0000`). Returns `None` if CRC-CCITT is invalid
/// (factory-fresh flash, requiring fallback to ROM profiles `0x0101..`).
pub fn parse_profile_directory(
    sector_data: &[u8],
    profile_count: usize,
) -> Option<Vec<ProfileDirEntry>> {
    if !is_sector_crc_valid(sector_data) {
        return None;
    }
    let mut entries = Vec::with_capacity(profile_count);
    for i in 0..profile_count {
        let base = i * 4;
        if base + 4 > sector_data.len().saturating_sub(2) {
            break;
        }
        let addr = u16::from_be_bytes([sector_data[base], sector_data[base + 1]]);
        if addr == 0xFFFF {
            break;
        }
        let enabled = sector_data[base + 2] != 0;
        entries.push(ProfileDirEntry {
            sector_addr: addr,
            enabled,
        });
    }
    if entries.is_empty() {
        return None;
    }
    while entries.len() < profile_count {
        entries.push(ProfileDirEntry {
            sector_addr: (entries.len() + 1) as u16,
            enabled: false,
        });
    }
    Some(entries)
}

/// Encode profile directory sector (`0x0000`) with big-endian CRC-CCITT in the last 2 bytes.
pub fn encode_profile_directory(enabled_flags: &[bool], sector_size: usize) -> Vec<u8> {
    let size = sector_size.max(PROFILE_SECTOR_SIZE);
    let mut buf = vec![0xFFu8; size];
    let mut idx = 0usize;
    for (i, &enabled) in enabled_flags.iter().enumerate() {
        if idx + 8 > size - 2 {
            break;
        }
        buf[idx] = 0x00;
        buf[idx + 1] = (i + 1) as u8;
        buf[idx + 2] = u8::from(enabled);
        buf[idx + 3] = 0x00;
        idx += 4;
    }
    buf[idx] = 0xFF;
    buf[idx + 1] = 0xFF;
    buf[idx + 2] = 0x00;
    buf[idx + 3] = 0x00;
    let crc = crc_ccitt(&buf[..size - 2]);
    let crc_bytes = crc.to_be_bytes();
    buf[size - 2] = crc_bytes[0];
    buf[size - 1] = crc_bytes[1];
    buf
}

pub fn is_sector_crc_valid(sector_data: &[u8]) -> bool {
    if sector_data.len() < 4 {
        return false;
    }
    let payload_len = sector_data.len() - 2;
    let expected = crc_ccitt(&sector_data[..payload_len]);
    let actual = u16::from_be_bytes([sector_data[payload_len], sector_data[payload_len + 1]]);
    expected == actual
}

/// Lossless Read-Modify-Write wrapper around a 256-byte `0x8100` onboard profile sector.
///
/// Preserves untouched bytes including extra G502 buttons (`6..16`), G-Shift `alternate_buttons`,
/// profile name, RGB LEDs (`leds`/`alt_leds`), custom animation byte, and macro pointers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardProfileSector {
    pub raw: [u8; PROFILE_SECTOR_SIZE],
    pub enabled: bool,
    pub from_rom: bool,
}

impl OnboardProfileSector {
    pub fn from_bytes(bytes: &[u8], enabled: bool, from_rom: bool) -> Option<Self> {
        if bytes.len() < PROFILE_SECTOR_SIZE {
            return None;
        }
        let mut raw = [0u8; PROFILE_SECTOR_SIZE];
        raw.copy_from_slice(&bytes[..PROFILE_SECTOR_SIZE]);
        Some(Self {
            raw,
            enabled,
            from_rom,
        })
    }

    pub fn is_crc_valid(&self) -> bool {
        is_sector_crc_valid(&self.raw)
    }

    pub fn finalize_crc(&mut self) {
        let crc = crc_ccitt(&self.raw[..PROFILE_SECTOR_SIZE - 2]);
        let be = crc.to_be_bytes();
        self.raw[PROFILE_SECTOR_SIZE - 2] = be[0];
        self.raw[PROFILE_SECTOR_SIZE - 1] = be[1];
    }

    pub fn report_rate_hz(&self) -> u32 {
        rate_ms_to_hz(self.raw[0])
    }

    pub fn set_report_rate_hz(&mut self, hz: u32) {
        self.raw[0] = hz_to_rate_ms(hz);
    }

    pub fn default_dpi_index(&self) -> usize {
        usize::from(self.raw[1]).min(4)
    }

    /// Raw 5 DPI slots (`0` means disabled).
    pub fn raw_dpi_slots(&self) -> [u16; 5] {
        let mut out = [0u16; 5];
        for (i, slot) in out.iter_mut().enumerate() {
            let off = 3 + i * 2;
            *slot = u16::from_le_bytes([self.raw[off], self.raw[off + 1]]);
        }
        out
    }

    /// Build GearApp's `(dpi_stages, active_stage_count)` from the 5 onboard DPI slots.
    pub fn dpi_stages(&self, min_dpi: u32, max_dpi: u32) -> (Vec<DpiStage>, usize) {
        let raw = self.raw_dpi_slots();
        let mut stages = Vec::with_capacity(5);
        let mut active_count = 0usize;
        for (i, &val) in raw.iter().enumerate() {
            let color = LOGITECH_STAGE_COLORS[i];
            if val > 0 {
                active_count = i + 1;
                stages.push(DpiStage::new(u32::from(val).clamp(min_dpi, max_dpi), color));
            } else {
                // Keep a sensible fallback value for any trailing zero slot.
                let fallback = match i {
                    0 => 400,
                    1 => 800,
                    2 => 1600,
                    3 => 3200,
                    _ => 6400,
                }
                .clamp(min_dpi, max_dpi);
                stages.push(DpiStage::new(fallback, color));
            }
        }
        (stages, active_count.max(1))
    }

    pub fn set_stage_dpi(&mut self, stage_index: usize, dpi: u32) {
        if stage_index >= 5 {
            return;
        }
        let off = 3 + stage_index * 2;
        let le = (dpi.min(u32::from(u16::MAX)) as u16).to_le_bytes();
        self.raw[off] = le[0];
        self.raw[off + 1] = le[1];
    }

    pub fn angle_snapping(&self) -> bool {
        self.raw[17] != 0
    }

    pub fn set_angle_snapping(&mut self, enabled: bool) {
        self.raw[17] = u8::from(enabled);
    }

    /// Decode `(sleep_enabled, sleep_secs)` from `powersave_timeout` (`[28..30]`) and
    /// `poweroff_timeout` (`[30..32]`).
    pub fn sleep_config(&self) -> (bool, u16) {
        let powersave = u16::from_le_bytes([self.raw[28], self.raw[29]]);
        let poweroff = u16::from_le_bytes([self.raw[30], self.raw[31]]);
        if powersave == 0 || powersave == 0xFFFF {
            if poweroff == 0 || poweroff == 0xFFFF {
                return (false, 300);
            }
            return (true, snap_sleep_secs(poweroff));
        }
        (true, snap_sleep_secs(powersave))
    }

    pub fn set_sleep_config(&mut self, enabled: bool, secs: u16) {
        if !enabled {
            self.raw[28..30].copy_from_slice(&0u16.to_le_bytes());
            self.raw[30..32].copy_from_slice(&0u16.to_le_bytes());
        } else {
            let ps = secs.clamp(30, 3600);
            let po = ps.saturating_mul(2).clamp(ps, 3600);
            self.raw[28..30].copy_from_slice(&ps.to_le_bytes());
            self.raw[30..32].copy_from_slice(&po.to_le_bytes());
        }
    }

    /// Read all 11 G502 mouse button slots (`buttons[0..11]`, bytes `32..76`).
    pub fn button_bindings(&self) -> [ButtonBinding; ButtonSlot::COUNT] {
        let mut out = ButtonBinding::default_all();
        for slot in ButtonSlot::LOGITECH_G502 {
            let off = 32 + slot.index() * 4;
            let raw_btn = [
                self.raw[off],
                self.raw[off + 1],
                self.raw[off + 2],
                self.raw[off + 3],
            ];
            out[slot.index()] =
                decode_button_binding(raw_btn).unwrap_or_else(|| slot.default_binding_for(true));
        }
        out
    }

    pub fn set_button_binding(
        &mut self,
        slot: ButtonSlot,
        binding: ButtonBinding,
    ) -> Result<(), String> {
        let encoded = encode_button_binding(binding)?;
        let off = 32 + slot.index() * 4;
        self.raw[off..off + 4].copy_from_slice(&encoded);
        Ok(())
    }
}

fn snap_sleep_secs(raw: u16) -> u16 {
    const CHOICES: [u16; 6] = [30, 60, 120, 180, 300, 1200];
    CHOICES
        .into_iter()
        .min_by_key(|&c| c.abs_diff(raw))
        .unwrap_or(180)
}

/// Decode a 4-byte HID++ `0x8100` button binding into GearApp's [`ButtonBinding`].
/// Returns `None` for macro / G-Shift / proprietary bindings so callers can handle gracefully.
pub fn decode_button_binding(raw: [u8; 4]) -> Option<ButtonBinding> {
    match raw[0] {
        0xFF => Some(ButtonBinding::Disabled),
        0x80 => match raw[1] {
            0x00 => Some(ButtonBinding::Disabled),
            0x01 => {
                let mask = u16::from_be_bytes([raw[2], raw[3]]);
                match mask {
                    0x0001 => Some(ButtonBinding::LeftClick),
                    0x0002 => Some(ButtonBinding::RightClick),
                    0x0004 => Some(ButtonBinding::MiddleClick),
                    0x0008 => Some(ButtonBinding::SideBack),
                    0x0010 => Some(ButtonBinding::SideForward),
                    _ => None,
                }
            }
            0x02 => Some(ButtonBinding::KeyCombo {
                modifiers: raw[2],
                keycode: raw[3],
            }),
            0x03 => {
                let usage = u16::from_be_bytes([raw[2], raw[3]]);
                match usage {
                    0x00CD => Some(ButtonBinding::PlayPause),
                    0x00B5 => Some(ButtonBinding::NextTrack),
                    0x00B6 => Some(ButtonBinding::PrevTrack),
                    0x00E9 => Some(ButtonBinding::VolumeUp),
                    0x00EA => Some(ButtonBinding::VolumeDown),
                    0x00E2 => Some(ButtonBinding::Mute),
                    _ => None,
                }
            }
            _ => None,
        },
        0x90 => match raw[1] {
            0x01 => Some(ButtonBinding::ScrollLeft),
            0x02 => Some(ButtonBinding::ScrollRight),
            0x03 => Some(ButtonBinding::DpiUp),
            0x04 => Some(ButtonBinding::DpiDown),
            0x05 | 0x07 => Some(ButtonBinding::DpiCycle),
            0x06 => Some(ButtonBinding::DpiShift),
            0x08..=0x0A => Some(ButtonBinding::ProfileCycle),
            0x0B => Some(ButtonBinding::GShift),
            0x10 => Some(ButtonBinding::ScrollDown),
            0x11 => Some(ButtonBinding::ScrollUp),
            _ => None,
        },
        _ => None,
    }
}

/// Encode GearApp's [`ButtonBinding`] into a 4-byte HID++ `0x8100` button binding.
pub fn encode_button_binding(binding: ButtonBinding) -> Result<[u8; 4], String> {
    match binding {
        ButtonBinding::LeftClick => Ok([0x80, 0x01, 0x00, 0x01]),
        ButtonBinding::RightClick => Ok([0x80, 0x01, 0x00, 0x02]),
        ButtonBinding::MiddleClick => Ok([0x80, 0x01, 0x00, 0x04]),
        ButtonBinding::SideBack => Ok([0x80, 0x01, 0x00, 0x08]),
        ButtonBinding::SideForward => Ok([0x80, 0x01, 0x00, 0x10]),
        ButtonBinding::ScrollDown => Ok([0x90, 0x10, 0x00, 0x00]),
        ButtonBinding::ScrollUp => Ok([0x90, 0x11, 0x00, 0x00]),
        ButtonBinding::ScrollLeft => Ok([0x90, 0x01, 0x00, 0x00]),
        ButtonBinding::ScrollRight => Ok([0x90, 0x02, 0x00, 0x00]),
        ButtonBinding::DpiUp => Ok([0x90, 0x03, 0x00, 0x00]),
        ButtonBinding::DpiDown => Ok([0x90, 0x04, 0x00, 0x00]),
        ButtonBinding::DpiCycle => Ok([0x90, 0x05, 0x00, 0x00]),
        ButtonBinding::DpiShift => Ok([0x90, 0x06, 0x00, 0x00]),
        ButtonBinding::GShift => Ok([0x90, 0x0B, 0x00, 0x00]),
        ButtonBinding::ProfileCycle => Ok([0x90, 0x0A, 0x00, 0x00]),
        ButtonBinding::PlayPause => Ok([0x80, 0x03, 0x00, 0xCD]),
        ButtonBinding::NextTrack => Ok([0x80, 0x03, 0x00, 0xB5]),
        ButtonBinding::PrevTrack => Ok([0x80, 0x03, 0x00, 0xB6]),
        ButtonBinding::VolumeUp => Ok([0x80, 0x03, 0x00, 0xE9]),
        ButtonBinding::VolumeDown => Ok([0x80, 0x03, 0x00, 0xEA]),
        ButtonBinding::Mute => Ok([0x80, 0x03, 0x00, 0xE2]),
        ButtonBinding::KeyCombo { modifiers, keycode } => Ok([0x80, 0x02, modifiers, keycode]),
        ButtonBinding::Disabled => Ok([0xFF, 0x00, 0x00, 0x00]),
        ButtonBinding::PollingRateCycle => Err(
            "Logitech HID++ onboard profiles do not support a polling-rate cycle button binding"
                .into(),
        ),
        ButtonBinding::DoubleClick => Err(
            "Logitech HID++ onboard profiles do not support single-opcode double-click bindings"
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_ccitt_matches_standard_vector() {
        // Standard CCITT-FALSE (seed 0xFFFF, poly 0x1021) test vector for "123456789" is 0x29B1.
        assert_eq!(crc_ccitt(b"123456789"), 0x29B1);
    }

    #[test]
    fn profile_directory_roundtrips_with_valid_crc() {
        let dir = encode_profile_directory(&[true, true, false, false, false], 256);
        assert!(is_sector_crc_valid(&dir));
        let parsed = parse_profile_directory(&dir, 5).expect("valid dir");
        assert_eq!(parsed.len(), 5);
        assert_eq!(
            parsed[0],
            ProfileDirEntry {
                sector_addr: 1,
                enabled: true
            }
        );
        assert_eq!(
            parsed[1],
            ProfileDirEntry {
                sector_addr: 2,
                enabled: true
            }
        );
        assert_eq!(
            parsed[2],
            ProfileDirEntry {
                sector_addr: 3,
                enabled: false
            }
        );
        assert_eq!(
            parsed[4],
            ProfileDirEntry {
                sector_addr: 5,
                enabled: false
            }
        );

        let mut corrupted = dir.clone();
        corrupted[10] ^= 0x01;
        assert!(parse_profile_directory(&corrupted, 5).is_none());
    }

    #[test]
    fn onboard_profile_rmw_preserves_untouched_regions() {
        let mut raw = [0xA5u8; PROFILE_SECTOR_SIZE];
        raw[0] = 1; // 1000 Hz
        raw[1] = 1; // default stage 1
        raw[3..5].copy_from_slice(&400u16.to_le_bytes());
        raw[5..7].copy_from_slice(&800u16.to_le_bytes());
        raw[7..9].copy_from_slice(&1600u16.to_le_bytes());
        raw[9..11].copy_from_slice(&3200u16.to_le_bytes());
        raw[11..13].copy_from_slice(&0u16.to_le_bytes()); // 5th slot disabled
        raw[17] = 0; // angle snapping off
        raw[28..30].copy_from_slice(&180u16.to_le_bytes());
        raw[30..32].copy_from_slice(&600u16.to_le_bytes());
        // Buttons 0..6
        raw[32..36].copy_from_slice(&[0x80, 0x01, 0x00, 0x01]);
        raw[36..40].copy_from_slice(&[0x80, 0x01, 0x00, 0x02]);
        raw[40..44].copy_from_slice(&[0x80, 0x01, 0x00, 0x04]);
        raw[44..48].copy_from_slice(&[0x80, 0x01, 0x00, 0x08]);
        raw[48..52].copy_from_slice(&[0x80, 0x01, 0x00, 0x10]);
        raw[52..56].copy_from_slice(&[0x90, 0x05, 0x00, 0x00]);
        // Sentinel bytes in extra buttons (6..16), G-Shift layer (96..160), and LEDs (208..252)
        let extra_buttons_before = raw[56..96].to_vec();
        let gshift_before = raw[96..160].to_vec();
        let leds_before = raw[208..253].to_vec();

        let mut sector = OnboardProfileSector::from_bytes(&raw, true, false).unwrap();
        assert_eq!(sector.report_rate_hz(), 1000);
        let (stages, count) = sector.dpi_stages(100, 25_600);
        assert_eq!(count, 4);
        assert_eq!(stages[1].x, 800);
        assert_eq!(sector.sleep_config(), (true, 180));

        sector.set_stage_dpi(1, 1200);
        sector.set_report_rate_hz(500);
        sector.set_angle_snapping(true);
        sector
            .set_button_binding(
                ButtonSlot::Forward,
                ButtonBinding::KeyCombo {
                    modifiers: 0x01,
                    keycode: 0x06,
                },
            )
            .unwrap();
        sector.finalize_crc();

        assert!(sector.is_crc_valid());
        assert_eq!(sector.report_rate_hz(), 500);
        assert!(sector.angle_snapping());
        assert_eq!(sector.raw_dpi_slots()[1], 1200);
        assert_eq!(
            sector.button_bindings()[ButtonSlot::Forward.index()],
            ButtonBinding::KeyCombo {
                modifiers: 0x01,
                keycode: 0x06
            }
        );
        // Untouched flash sections are preserved byte-for-byte!
        assert_eq!(&sector.raw[56..96], extra_buttons_before.as_slice());
        assert_eq!(&sector.raw[96..160], gshift_before.as_slice());
        assert_eq!(&sector.raw[208..253], leds_before.as_slice());
    }

    #[test]
    fn parses_device_ids_and_wpid() {
        let mut params = [0u8; 16];
        params[0] = 3; // 3 firmware entities
        params[1..5].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        params[6] = 0x04 | 0x08; // WPID + USB ID
        params[7..9].copy_from_slice(&0x409Fu16.to_be_bytes());
        params[9..11].copy_from_slice(&0xC098u16.to_be_bytes());
        let ids = parse_device_ids(&params);
        assert_eq!(ids.entity_count, 3);
        assert_eq!(ids.serial_hex(), "DEADBEEF");
        assert_eq!(ids.wpid, Some(0x409F));
        assert_eq!(ids.usb_id, Some(0xC098));
        assert_eq!(ids.bt_id, None);
    }

    #[test]
    fn decodes_battery_features() {
        let mut p_uni = [0u8; 16];
        p_uni[0] = 84;
        p_uni[1] = 0x08;
        p_uni[2] = 0x00;
        assert_eq!(
            parse_unified_battery(&p_uni),
            BatteryReading {
                percent: Some(84),
                charging: false,
                voltage_mv: None
            }
        );

        let mut p_volt = [0u8; 16];
        p_volt[0..2].copy_from_slice(&3922u16.to_be_bytes());
        p_volt[2] = 0x80; // recharging
        let r = parse_battery_voltage(&p_volt);
        assert_eq!(r.percent, Some(70));
        assert!(r.charging);
        assert_eq!(r.voltage_mv, Some(3922));
    }

    #[test]
    fn matches_hidpp_responses_and_errors() {
        let ok = build_long_request(0x01, 0x05, 0x02, &[0xAA, 0xBB]);
        assert!(matches!(
            match_response(&ok, 0x01, 0x05, 0x02),
            ResponseMatch::Matched(p) if p[0] == 0xAA && p[1] == 0xBB
        ));
        let err = [
            REPORT_ID_SHORT,
            0x01,
            HIDPP20_ERROR_SUB_ID,
            0x05,
            0x28,
            0x02,
            0x00,
        ];
        assert_eq!(
            match_response(&err, 0x01, 0x05, 0x02),
            ResponseMatch::HidppError {
                is_hidpp20: true,
                code: 0x02
            }
        );
        // Unsolicited notification (sw_id = 0) must be ignored.
        let notif = [REPORT_ID_SHORT, 0x01, 0x05, 0x20, 0x01, 0x02, 0x03];
        assert_eq!(
            match_response(&notif, 0x01, 0x05, 0x02),
            ResponseMatch::Ignore
        );
    }

    #[test]
    fn button_binding_roundtrips() {
        let cases = [
            ButtonBinding::LeftClick,
            ButtonBinding::RightClick,
            ButtonBinding::MiddleClick,
            ButtonBinding::SideBack,
            ButtonBinding::SideForward,
            ButtonBinding::ScrollUp,
            ButtonBinding::ScrollDown,
            ButtonBinding::ScrollLeft,
            ButtonBinding::ScrollRight,
            ButtonBinding::DpiCycle,
            ButtonBinding::DpiUp,
            ButtonBinding::DpiDown,
            ButtonBinding::DpiShift,
            ButtonBinding::GShift,
            ButtonBinding::ProfileCycle,
            ButtonBinding::PlayPause,
            ButtonBinding::NextTrack,
            ButtonBinding::PrevTrack,
            ButtonBinding::VolumeUp,
            ButtonBinding::VolumeDown,
            ButtonBinding::Mute,
            ButtonBinding::KeyCombo {
                modifiers: 0x03,
                keycode: 0x04,
            },
            ButtonBinding::Disabled,
        ];
        for b in cases {
            let enc = encode_button_binding(b).expect("encodable");
            assert_eq!(decode_button_binding(enc), Some(b));
        }
        assert!(encode_button_binding(ButtonBinding::PollingRateCycle).is_err());
        assert!(encode_button_binding(ButtonBinding::DoubleClick).is_err());
    }
}
