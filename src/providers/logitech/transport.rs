//! HID++ 2.0 `hidapi` transport layer for direct USB Logitech mice and Lightspeed receivers.
//!
//! Layer 1 module: depends only on `hidapi` and `super::protocol`. Zero `gpui` imports.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi, HidDevice};

use super::protocol::{
    DIRECT_USB_INDEX, DeviceIds, FEAT_DEVICE_FW_VERSION, FEAT_DEVICE_NAME, FEAT_ROOT,
    FirmwareEntity, ResponseMatch, build_long_request, build_short_request, hidpp_error_label,
    match_response, parse_device_ids, parse_firmware_entity,
};

/// Logitech vendor HID++ usage page (`0xFF00`).
pub const HIDPP_USAGE_PAGE: u16 = 0xFF00;
/// Long HID++ 2.0 report collection (`0x11`, 20 bytes).
pub const HIDPP_USAGE_LONG: u16 = 0x0002;
/// Short HID++ report collection (`0x10`, 7 bytes).
pub const HIDPP_USAGE_SHORT: u16 = 0x0001;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HidppError {
    Io(String),
    Timeout,
    Offline,
    Unsupported(String),
    Protocol {
        is_hidpp20: bool,
        code: u8,
        label: &'static str,
    },
}

impl std::fmt::Display for HidppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "HID I/O error: {e}"),
            Self::Timeout => write!(f, "HID++ request timed out"),
            Self::Offline => write!(f, "Logitech device is sleeping or offline"),
            Self::Unsupported(msg) => write!(f, "Unsupported HID++ feature: {msg}"),
            Self::Protocol {
                is_hidpp20,
                code,
                label,
            } => write!(
                f,
                "HID++ {} error 0x{code:02X} ({label})",
                if *is_hidpp20 { "2.0" } else { "1.0" }
            ),
        }
    }
}

impl From<HidppError> for String {
    fn from(value: HidppError) -> Self {
        value.to_string()
    }
}

/// Rank a Logitech HID interface candidate (higher is better).
/// Returns `None` if the interface is not a HID++ vendor interface.
pub fn hidpp_interface_priority(info: &DeviceInfo) -> Option<u8> {
    if info.usage_page() != HIDPP_USAGE_PAGE {
        return None;
    }
    match info.usage() {
        HIDPP_USAGE_LONG => Some(3),
        HIDPP_USAGE_SHORT => Some(2),
        _ => Some(1),
    }
}

/// Open a specific `hidapi` device path and wrap it in a [`HidppTransport`].
pub fn open_transport(
    api: &HidApi,
    path: &std::ffi::CStr,
    dev_idx: u8,
    prefer_long: bool,
) -> Result<HidppTransport, String> {
    let dev = api
        .open_path(path)
        .map_err(|e| format!("Failed to open Logitech HID++ interface: {e}"))?;
    Ok(HidppTransport::new(dev, dev_idx, prefer_long))
}

/// Stateful HID++ 2.0 transport with feature-index cache and notification filtering.
pub struct HidppTransport {
    dev: HidDevice,
    dev_idx: u8,
    prefer_long: bool,
    feature_cache: HashMap<u16, Option<u8>>,
}

impl HidppTransport {
    pub fn new(dev: HidDevice, dev_idx: u8, prefer_long: bool) -> Self {
        let mut feature_cache = HashMap::new();
        feature_cache.insert(FEAT_ROOT, Some(0));
        Self {
            dev,
            dev_idx,
            prefer_long,
            feature_cache,
        }
    }

    pub fn device_index(&self) -> u8 {
        self.dev_idx
    }

    pub fn is_receiver_slot(&self) -> bool {
        self.dev_idx != DIRECT_USB_INDEX
    }

    pub fn set_device_index(&mut self, dev_idx: u8) {
        self.dev_idx = dev_idx;
        self.clear_feature_cache();
    }

    /// Clear cached feature indices (e.g. if a wireless mouse re-enumerates after sleep).
    pub fn clear_feature_cache(&mut self) {
        self.feature_cache.clear();
        self.feature_cache.insert(FEAT_ROOT, Some(0));
    }

    /// Drain any pending unsolicited HID++ notifications before starting a request.
    fn drain_stale(&self) {
        let mut scratch = [0u8; 64];
        for _ in 0..8 {
            match self.dev.read_timeout(&mut scratch, 0) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
    }

    /// Send a HID++ 2.0 request to `(feat_idx, func_id)` and await the matching response.
    pub fn request_raw(
        &self,
        feat_idx: u8,
        func_id: u8,
        params: &[u8],
        timeout_ms: u64,
    ) -> Result<[u8; 16], HidppError> {
        self.drain_stale();

        let long_pkt = build_long_request(self.dev_idx, feat_idx, func_id, params);
        let short_pkt = build_short_request(self.dev_idx, feat_idx, func_id, params);

        let write_res = if self.prefer_long || params.len() > 3 {
            self.dev.write(&long_pkt).or_else(|long_err| {
                if params.len() <= 3 {
                    self.dev.write(&short_pkt).map_err(|_| long_err)
                } else {
                    Err(long_err)
                }
            })
        } else {
            self.dev
                .write(&short_pkt)
                .or_else(|_| self.dev.write(&long_pkt))
        };
        write_res.map_err(|e| HidppError::Io(e.to_string()))?;

        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut buf = [0u8; 64];
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err(HidppError::Timeout);
            }
            let wait_ms = rem.as_millis().clamp(1, 200) as i32;
            let n = self
                .dev
                .read_timeout(&mut buf, wait_ms)
                .map_err(|e| HidppError::Io(e.to_string()))?;
            if n == 0 {
                continue;
            }
            match match_response(&buf[..n], self.dev_idx, feat_idx, func_id) {
                ResponseMatch::Matched(p) => return Ok(p),
                ResponseMatch::HidppError { is_hidpp20, code } => {
                    if !is_hidpp20 && matches!(code, 0x05 | 0x09 | 0x0A) {
                        return Err(HidppError::Offline);
                    }
                    return Err(HidppError::Protocol {
                        is_hidpp20,
                        code,
                        label: hidpp_error_label(is_hidpp20, code),
                    });
                }
                ResponseMatch::Ignore => continue,
            }
        }
    }

    /// Ping the device via `0x0000` (`IRoot::getProtocolVersion`) and return `(major, minor)`.
    pub fn ping_protocol_version(&self, timeout_ms: u64) -> Result<(u8, u8), HidppError> {
        let p = self.request_raw(0x00, 0x01, &[0x00, 0x00, 0xAA], timeout_ms)?;
        Ok((p[0], p[1]))
    }

    /// Resolve a 16-bit HID++ 2.0 feature ID to its runtime feature index (cached).
    pub fn feature_index(&mut self, feature_id: u16) -> Result<Option<u8>, HidppError> {
        if let Some(&cached) = self.feature_cache.get(&feature_id) {
            return Ok(cached);
        }
        let be = feature_id.to_be_bytes();
        let p = self.request_raw(0x00, 0x00, &be, 350)?;
        let idx = (p[0] != 0).then_some(p[0]);
        self.feature_cache.insert(feature_id, idx);
        Ok(idx)
    }

    /// Convenience helper: call a feature by 16-bit feature ID.
    pub fn request_feature(
        &mut self,
        feature_id: u16,
        func_id: u8,
        params: &[u8],
        timeout_ms: u64,
    ) -> Result<[u8; 16], HidppError> {
        let idx = self
            .feature_index(feature_id)?
            .ok_or_else(|| HidppError::Unsupported(format!("0x{feature_id:04X}")))?;
        self.request_raw(idx, func_id, params, timeout_ms)
    }

    /// Read `0x0003` (`DEVICE_FW_VERSION`) device IDs (unit ID, WPID, USB ID).
    pub fn read_device_ids(&mut self) -> Result<DeviceIds, HidppError> {
        let p = self.request_feature(FEAT_DEVICE_FW_VERSION, 0x00, &[], 350)?;
        Ok(parse_device_ids(&p))
    }

    /// Read all firmware entities from `0x0003` and return `(main_fw, extra_fw)`.
    pub fn read_firmware_versions(
        &mut self,
        entity_count: u8,
    ) -> Result<(Option<String>, Option<String>), HidppError> {
        let mut main_fw: Option<String> = None;
        let mut extra_fw: Option<String> = None;
        for idx in 0..entity_count.min(8) {
            if let Ok(p) = self.request_feature(FEAT_DEVICE_FW_VERSION, 0x10, &[idx], 300)
                && let Some(ent) = parse_firmware_entity(&p)
            {
                apply_firmware_entity(&mut main_fw, &mut extra_fw, ent);
            }
        }
        Ok((main_fw, extra_fw))
    }

    /// Read the friendly UTF-8 device name from `0x0005` (`DEVICE_NAME`).
    pub fn read_device_name(&mut self) -> Result<String, HidppError> {
        let len_reply = self.request_feature(FEAT_DEVICE_NAME, 0x00, &[], 300)?;
        let total = usize::from(len_reply[0]).min(64);
        if total == 0 {
            return Ok(String::new());
        }
        let mut raw = Vec::with_capacity(total);
        while raw.len() < total {
            let off = raw.len() as u8;
            let chunk = self.request_feature(FEAT_DEVICE_NAME, 0x10, &[off], 300)?;
            let take = (total - raw.len()).min(16);
            raw.extend_from_slice(&chunk[..take]);
        }
        Ok(String::from_utf8_lossy(&raw)
            .trim_matches(char::from(0))
            .trim()
            .to_string())
    }

    /// Non-blocking / short-timeout read for unsolicited HID++ 2.0 notifications (`sw_id == 0`).
    /// Returns `(feat_idx, func_id, params[16])` when an event matching our `dev_idx` arrives.
    pub fn poll_notification(&self, timeout_ms: i32) -> Option<(u8, u8, [u8; 16])> {
        let mut buf = [0u8; 64];
        let n = self.dev.read_timeout(&mut buf, timeout_ms).ok()?;
        if n < 7 {
            return None;
        }
        if buf[0] != super::protocol::REPORT_ID_SHORT && buf[0] != super::protocol::REPORT_ID_LONG {
            return None;
        }
        let pkt_dev = buf[1];
        let dev_ok = if self.dev_idx == DIRECT_USB_INDEX {
            pkt_dev == DIRECT_USB_INDEX || pkt_dev == 0x00 || pkt_dev == 0x01
        } else {
            pkt_dev == self.dev_idx
        };
        if !dev_ok {
            return None;
        }
        let feat_idx = buf[2];
        let func_sw = buf[3];
        // Unsolicited hardware events carry software ID 0 in the low nibble.
        if (func_sw & 0x0F) != 0 {
            return None;
        }
        let func_id = (func_sw >> 4) & 0x0F;
        let mut params = [0u8; 16];
        let avail = n.saturating_sub(4).min(16);
        params[..avail].copy_from_slice(&buf[4..4 + avail]);
        Some((feat_idx, func_id, params))
    }

    /// Read the cached index of `feature_id` without issuing any HID I/O.
    pub fn cached_feature_index(&self, feature_id: u16) -> Option<u8> {
        self.feature_cache.get(&feature_id).copied().flatten()
    }
}

fn apply_firmware_entity(
    main_fw: &mut Option<String>,
    extra_fw: &mut Option<String>,
    ent: FirmwareEntity,
) {
    let ver = ent.format_version();
    if ent.entity_type == 0 && main_fw.is_none() {
        *main_fw = Some(ver);
    } else if ent.entity_type == 1 && extra_fw.is_none() {
        *extra_fw = Some(ver);
    }
}
