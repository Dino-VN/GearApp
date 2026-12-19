//! RongYuan HID transport: 64-byte Report ID `0x00` Feature Reports,
//! 2.4GHz dongle `0xF6`/`0xF7`/`0xFC` state machine, and vendor input handle opening.

use std::thread;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use super::protocol::{
    ChecksumMode, DONGLE_READ_NOTICE, DONGLE_SELECT, DONGLE_STATUS, DONGLE_TARGET_KB, PAYLOAD_LEN,
    VENDOR_INPUT_ALT_USAGE_PAGE, VENDOR_INPUT_USAGE, VENDOR_USAGE_PAGE, encode_packet,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct DongleStatus {
    pub can_read: bool,
    pub kb_battery: u8,
    pub kb_online: bool,
    pub can_send: bool,
}

pub(crate) struct RongYuanTransport {
    dev: HidDevice,
    pub(crate) is_dongle: bool,
    dongle_selected: bool,
}

impl RongYuanTransport {
    pub(crate) fn new(dev: HidDevice, is_dongle: bool) -> Self {
        Self {
            dev,
            is_dongle,
            dongle_selected: false,
        }
    }

    fn send_feature_raw(&self, payload: &[u8; PAYLOAD_LEN]) -> Result<(), String> {
        let mut buf = [0u8; PAYLOAD_LEN + 1];
        buf[0] = 0x00; // Report ID 0
        buf[1..].copy_from_slice(payload);
        self.dev
            .send_feature_report(&buf)
            .map_err(|e| format!("HID send_feature_report failed: {e}"))
    }

    fn get_feature_raw(&self) -> Result<[u8; PAYLOAD_LEN], String> {
        let mut buf = [0u8; PAYLOAD_LEN + 1];
        buf[0] = 0x00;
        let n = self
            .dev
            .get_feature_report(&mut buf)
            .map_err(|e| format!("HID get_feature_report failed: {e}"))?;
        if n == 0 {
            return Err("Empty HID feature report".into());
        }
        let mut out = [0u8; PAYLOAD_LEN];
        if n > PAYLOAD_LEN {
            out.copy_from_slice(&buf[1..=PAYLOAD_LEN]);
        } else {
            // Some macOS/Windows drivers omit leading report ID 0x00 when len == 64.
            let copy_len = n.min(PAYLOAD_LEN);
            out[..copy_len].copy_from_slice(&buf[..copy_len]);
        }
        Ok(out)
    }

    pub(crate) fn poll_dongle_status(&self) -> Result<DongleStatus, String> {
        let req = encode_packet(&[DONGLE_STATUS], ChecksumMode::None);
        self.send_feature_raw(&req)?;
        thread::sleep(Duration::from_millis(10));
        let r = self.get_feature_raw()?;
        Ok(DongleStatus {
            can_read: r[0] == 1,
            kb_battery: r[1].min(100),
            kb_online: r[3] == 0,
            can_send: r[5] == 1,
        })
    }

    fn wait_dongle_can_send(&mut self) -> Result<(), String> {
        for _ in 0..14 {
            let st = self.poll_dongle_status()?;
            if !st.kb_online {
                return Err("Keyboard is sleeping or out of 2.4G range".into());
            }
            if st.can_send {
                if !self.dongle_selected {
                    let sel = encode_packet(&[DONGLE_SELECT, DONGLE_TARGET_KB], ChecksumMode::None);
                    self.send_feature_raw(&sel)?;
                    thread::sleep(Duration::from_millis(10));
                    self.dongle_selected = true;
                }
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("2.4G dongle busy (canSend timeout)".into())
    }

    fn wait_dongle_read(&self) -> Result<[u8; PAYLOAD_LEN], String> {
        for _ in 0..14 {
            let st = self.poll_dongle_status()?;
            if st.can_read {
                let notice = encode_packet(&[DONGLE_READ_NOTICE], ChecksumMode::None);
                self.send_feature_raw(&notice)?;
                thread::sleep(Duration::from_millis(10));
                return self.get_feature_raw();
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("2.4G dongle read timeout".into())
    }

    pub(crate) fn send_cmd(&mut self, payload: &[u8], mode: ChecksumMode) -> Result<(), String> {
        let pkt = encode_packet(payload, mode);
        if self.is_dongle {
            self.wait_dongle_can_send()?;
            thread::sleep(Duration::from_millis(10));
            self.send_feature_raw(&pkt)?;
            thread::sleep(Duration::from_millis(15));
        } else {
            self.send_feature_raw(&pkt)?;
            thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    pub(crate) fn query_cmd(
        &mut self,
        payload: &[u8],
        mode: ChecksumMode,
    ) -> Result<[u8; PAYLOAD_LEN], String> {
        let pkt = encode_packet(payload, mode);
        if self.is_dongle {
            self.wait_dongle_can_send()?;
            thread::sleep(Duration::from_millis(10));
            self.send_feature_raw(&pkt)?;
            self.wait_dongle_read()
        } else {
            thread::sleep(Duration::from_millis(10));
            self.send_feature_raw(&pkt)?;
            thread::sleep(Duration::from_millis(15));
            self.get_feature_raw()
        }
    }
}

/// Open the optional vendor input interface (`usage_page = 0xFFFF`, `usage = 0x01`)
/// used for unsolicited real-time `0x1B` Hall Effect travel depth reports.
pub(crate) fn open_vendor_input_device(
    api: &HidApi,
    vid: u16,
    pid: u16,
    serial: Option<&str>,
) -> Option<HidDevice> {
    let expected_page = if vid == 0x3151 && pid == 0x4017 {
        VENDOR_INPUT_ALT_USAGE_PAGE
    } else {
        VENDOR_USAGE_PAGE
    };
    let clean_serial = serial.filter(|s| !s.is_empty());
    let mut fallback = None;
    for info in api.device_list() {
        if info.vendor_id() != vid
            || info.product_id() != pid
            || info.usage_page() != expected_page
            || info.usage() != VENDOR_INPUT_USAGE
        {
            continue;
        }
        if clean_serial.is_some() && info.serial_number() == clean_serial {
            if let Ok(dev) = info.open_device(api) {
                return Some(dev);
            }
        } else if fallback.is_none() {
            fallback = Some(info);
        }
    }
    fallback.and_then(|info| info.open_device(api).ok())
}
