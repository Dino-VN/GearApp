//! Private dual-link HID transport for **MCHOSE G75 Pro** keyboards.
//!
//! Abstracts both verified links behind one coherent transport surface:
//! - **Wired USB-C** (`0x06`, 520-byte Feature Report, `>= 60 ms` post-write pacing, stale-buffer check)
//! - **2.4GHz Wireless Dongle** (`0x13`, 20-byte Output/Input Report with ACK/NAK, last-chunk `yy`
//!   trailing-zero trimming for `0x09`/`0x01`/`0x06`, and unsolicited event capture)

use std::collections::BTreeMap;
use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidDevice;

use super::protocol::{
    DCMD_EVENT, DCMD_FACTORY_RESET, DCMD_KEYMAP, DCMD_LED_BLOCK, DCMD_LINK_STATUS, DCMD_PER_KEY,
    DCMD_PSD, DCMD_READ_BATTERY, DCMD_RGB_TAB, DONGLE_MAX_CHUNK, DONGLE_PACKET_LEN,
    DONGLE_REPORT_ID, DongleEvent, KEYMAP_SLOTS_BYTES, KEYMAP_WIRED_HEADER_LEN,
    KEYMAP_WRITE_BUF_LEN, LED_BLOCK_LEN, PER_KEY_PLANES_LEN, RGB_TAB_DONGLE_READ_LEN,
    RGB_TAB_WIRED_LEN, WCMD_KEYMAP, WCMD_LED_BLOCK, WCMD_PER_KEY, WCMD_READ_BATTERY,
    WCMD_READ_PSD, WCMD_RGB_TAB, WIRED_MAX_CHUNK, WIRED_PACKET_LEN, WIRED_REPORT_ID,
    build_dongle_packet, build_dongle_rgb_tab_write_buf, build_wired_packet, chunk_dongle_payload,
    is_dongle_nak, is_valid_led_block, parse_battery_bytes, parse_dongle_event,
    prepare_keymap_write_buf,
};

pub(super) enum MchoseTransport {
    Wired(HidDevice),
    Dongle {
        dev: HidDevice,
        last_write: Option<Instant>,
        last_battery: Option<(u8, bool)>,
        last_link: Option<bool>,
    },
}

impl MchoseTransport {
    pub(super) fn wired(dev: HidDevice) -> Self {
        Self::Wired(dev)
    }

    pub(super) fn dongle(dev: HidDevice) -> Self {
        Self::Dongle {
            dev,
            last_write: None,
            last_battery: None,
            last_link: None,
        }
    }

    pub(super) fn is_wired(&self) -> bool {
        matches!(self, Self::Wired(_))
    }

    pub(super) fn take_captured_battery(&mut self) -> Option<(u8, bool)> {
        match self {
            Self::Wired(_) => None,
            Self::Dongle { last_battery, .. } => last_battery.take(),
        }
    }

    pub(super) fn take_captured_link(&mut self) -> Option<bool> {
        match self {
            Self::Wired(_) => None,
            Self::Dongle { last_link, .. } => last_link.take(),
        }
    }

    /// Wait until 500ms have passed since the last 2.4G write before issuing a 2.4G read.
    fn settle_before_dongle_read(&self) {
        if let Self::Dongle {
            last_write: Some(at),
            ..
        } = self
        {
            let elapsed = at.elapsed();
            let min_gap = Duration::from_millis(500);
            if elapsed < min_gap {
                thread::sleep(min_gap - elapsed);
            }
        }
    }

    fn wired_read(
        dev: &HidDevice,
        read_cmd: u8,
        sub: u8,
        total_len: usize,
    ) -> Result<Vec<u8>, String> {
        let total_pkts = total_len.div_ceil(WIRED_MAX_CHUNK).max(1);
        let mut out = Vec::with_capacity(total_len);
        let mut remaining = total_len;

        for idx in 0..total_pkts {
            let chunk_len = remaining.min(WIRED_MAX_CHUNK) as u16;
            let req =
                build_wired_packet(read_cmd, sub, total_pkts as u8, idx as u8, chunk_len, &[]);

            let mut last_err = String::new();
            let mut got = None;
            for attempt in 0..4 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(40));
                }
                if let Err(e) = dev.send_feature_report(&req) {
                    last_err = format!("MCHOSE wired read send failed (0x{read_cmd:02X}): {e}");
                    continue;
                }
                thread::sleep(Duration::from_millis(25));
                let mut buf = [0u8; WIRED_PACKET_LEN];
                buf[0] = WIRED_REPORT_ID;
                match dev.get_feature_report(&mut buf) {
                    Ok(n) if n >= 8 + chunk_len as usize && buf[0] == WIRED_REPORT_ID => {
                        let header_matches = buf[1..8] == req[1..8];
                        let not_echo = buf[8..12] != req[1..5];
                        if header_matches && not_echo {
                            got = Some(buf[8..8 + chunk_len as usize].to_vec());
                            break;
                        }
                        last_err = format!(
                            "MCHOSE wired stale/echo buffer for 0x{read_cmd:02X} idx {idx}: cmd=0x{:02X} idx={}",
                            buf[1], buf[5]
                        );
                    }
                    Ok(n) if n >= 7 + chunk_len as usize && buf[0] != WIRED_REPORT_ID => {
                        // Some HID backends omit the leading report ID byte on get_feature_report.
                        let header_matches = buf[0..7] == req[1..8];
                        let not_echo = buf[7..11] != req[1..5];
                        if header_matches && not_echo {
                            got = Some(buf[7..7 + chunk_len as usize].to_vec());
                            break;
                        }
                        last_err = format!(
                            "MCHOSE wired stale/echo buffer (no RID) for 0x{read_cmd:02X} idx {idx}: cmd=0x{:02X} idx={}",
                            buf[0], buf[4]
                        );
                    }
                    Ok(n) => {
                        last_err =
                            format!("MCHOSE wired short read for 0x{read_cmd:02X}: got {n} bytes");
                    }
                    Err(e) => {
                        last_err = format!(
                            "MCHOSE wired get_feature_report failed (0x{read_cmd:02X}): {e}"
                        );
                    }
                }
            }
            let chunk = got.ok_or(last_err)?;
            out.extend_from_slice(&chunk);
            remaining = remaining.saturating_sub(chunk_len as usize);
        }
        Ok(out)
    }

    fn wired_write_packet(
        dev: &HidDevice,
        write_cmd: u8,
        sub: u8,
        header_len: u16,
        payload: &[u8],
    ) -> Result<(), String> {
        let pkt = build_wired_packet(write_cmd, sub, 1, 0, header_len, payload);
        let mut last_err = String::new();
        let mut ok = false;
        for attempt in 0..3 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(70));
            }
            match dev.send_feature_report(&pkt) {
                Ok(()) => {
                    ok = true;
                    break;
                }
                Err(e) => {
                    last_err = format!("MCHOSE wired write failed (0x{write_cmd:02X}): {e}");
                }
            }
        }
        if !ok {
            return Err(last_err);
        }
        // CRITICAL: G75 Pro firmware requires >= 60ms settle after every wired write
        // (rapid back-to-back Feature Reports, especially 0x04 -> 0x06, can reset the board).
        thread::sleep(Duration::from_millis(65));
        Ok(())
    }

    fn wired_write(dev: &HidDevice, write_cmd: u8, sub: u8, data: &[u8]) -> Result<(), String> {
        let total_pkts = data.len().div_ceil(WIRED_MAX_CHUNK).max(1);
        for idx in 0..total_pkts {
            let start = idx * WIRED_MAX_CHUNK;
            let end = (start + WIRED_MAX_CHUNK).min(data.len());
            let chunk = if start < data.len() {
                &data[start..end]
            } else {
                &[]
            };
            let pkt = build_wired_packet(
                write_cmd,
                sub,
                total_pkts as u8,
                idx as u8,
                chunk.len() as u16,
                chunk,
            );
            let mut last_err = String::new();
            let mut ok = false;
            for attempt in 0..3 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(70));
                }
                match dev.send_feature_report(&pkt) {
                    Ok(()) => {
                        ok = true;
                        break;
                    }
                    Err(e) => {
                        last_err = format!("MCHOSE wired write failed (0x{write_cmd:02X}): {e}");
                    }
                }
            }
            if !ok {
                return Err(last_err);
            }
            thread::sleep(Duration::from_millis(65));
        }
        Ok(())
    }

    fn record_dongle_event(
        pkt: &[u8],
        last_battery: &mut Option<(u8, bool)>,
        last_link: &mut Option<bool>,
    ) {
        if let Some(ev) = parse_dongle_event(pkt) {
            match ev {
                DongleEvent::Battery(pct, charging) => *last_battery = Some((pct, charging)),
                DongleEvent::Link(online) => *last_link = Some(online),
            }
        }
    }

    fn dongle_write_raw(
        dev: &HidDevice,
        cmd: u8,
        sub: u8,
        data: &[u8],
        trim_last_zeros: bool,
        last_battery: &mut Option<(u8, bool)>,
        last_link: &mut Option<bool>,
    ) -> Result<(), String> {
        let no_ack = (cmd & 0x80) != 0 || cmd == DCMD_FACTORY_RESET;
        let packets = chunk_dongle_payload(cmd, sub, data, trim_last_zeros);

        for (idx, pkt) in packets.iter().enumerate() {
            let mut acked = false;
            let mut last_err = String::new();

            for attempt in 0..5 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(20));
                }
                if let Err(e) = dev.write(pkt) {
                    last_err = format!("MCHOSE 2.4G write failed (0x{cmd:02X} pkt {idx}): {e}");
                    continue;
                }
                if no_ack {
                    thread::sleep(Duration::from_millis(20));
                    acked = true;
                    break;
                }

                let deadline = Instant::now() + Duration::from_millis(280);
                let mut buf = [0u8; 64];
                while Instant::now() < deadline {
                    let rem = deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis()
                        .clamp(1, 50) as i32;
                    match dev.read_timeout(&mut buf, rem) {
                        Ok(0) => continue,
                        Ok(n) if n >= DONGLE_PACKET_LEN && buf[0] == DONGLE_REPORT_ID => {
                            let r = &buf[..DONGLE_PACKET_LEN];
                            if r[1] == DCMD_EVENT {
                                Self::record_dongle_event(r, last_battery, last_link);
                                continue;
                            }
                            if r[1] == cmd && r[3] == idx as u8 {
                                if is_dongle_nak(r) {
                                    last_err = format!(
                                        "MCHOSE 2.4G NAK on cmd 0x{cmd:02X} pkt {idx} (attempt {})",
                                        attempt + 1
                                    );
                                    break;
                                }
                                acked = true;
                                break;
                            }
                        }
                        Ok(_) => continue,
                        Err(e) => {
                            last_err = format!("MCHOSE 2.4G read error (0x{cmd:02X}): {e}");
                            break;
                        }
                    }
                }
                if acked {
                    thread::sleep(Duration::from_millis(15));
                    break;
                }
                if last_err.is_empty() {
                    last_err = format!(
                        "MCHOSE 2.4G ACK timeout on cmd 0x{cmd:02X} pkt {idx} (attempt {})",
                        attempt + 1
                    );
                }
            }
            if !acked {
                return Err(last_err);
            }
        }
        Ok(())
    }

    fn dongle_read_raw(
        dev: &HidDevice,
        read_cmd: u8,
        sub: u8,
        min_len: usize,
        last_battery: &mut Option<(u8, bool)>,
        last_link: &mut Option<bool>,
    ) -> Result<Vec<u8>, String> {
        let req = build_dongle_packet(read_cmd, 1, 0, sub, &[]);
        let mut last_err = String::new();

        for attempt in 0..3 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(45));
            }
            if let Err(e) = dev.write(&req) {
                last_err = format!("MCHOSE 2.4G read req failed (0x{read_cmd:02X}): {e}");
                continue;
            }

            let mut chunks: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
            let mut expected_total: Option<u8> = None;
            let mut nak = false;
            let overall_deadline = Instant::now() + Duration::from_millis(1400);
            let mut idle_deadline = Instant::now() + Duration::from_millis(340);
            let mut buf = [0u8; 64];

            while Instant::now() < overall_deadline && Instant::now() < idle_deadline {
                let rem = idle_deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .clamp(1, 50) as i32;
                match dev.read_timeout(&mut buf, rem) {
                    Ok(0) => continue,
                    Ok(n) if n >= DONGLE_PACKET_LEN && buf[0] == DONGLE_REPORT_ID => {
                        let r = &buf[..DONGLE_PACKET_LEN];
                        if r[1] == DCMD_EVENT {
                            Self::record_dongle_event(r, last_battery, last_link);
                            continue;
                        }
                        if r[1] != read_cmd {
                            continue;
                        }
                        if is_dongle_nak(r) {
                            nak = true;
                            last_err = format!("MCHOSE 2.4G read NAK on 0x{read_cmd:02X}");
                            break;
                        }
                        let total = r[2] & 0x7F;
                        let idx = r[3];
                        let chunk_len = ((r[4] & 0x0F) as usize).min(DONGLE_MAX_CHUNK);
                        chunks.insert(idx, r[5..5 + chunk_len].to_vec());
                        if total > 0 {
                            expected_total = Some(total);
                        }
                        idle_deadline = Instant::now() + Duration::from_millis(240);

                        if let Some(tot) = expected_total
                            && chunks.len() >= tot as usize
                            && (0..tot).all(|i| chunks.contains_key(&i))
                        {
                            break;
                        }
                    }
                    Ok(_) => continue,
                    Err(e) => {
                        last_err = format!("MCHOSE 2.4G read failed (0x{read_cmd:02X}): {e}");
                        break;
                    }
                }
            }

            if nak {
                continue;
            }
            if let Some(tot) = expected_total
                && (0..tot).all(|i| chunks.contains_key(&i))
            {
                let mut out = Vec::with_capacity(tot as usize * DONGLE_MAX_CHUNK);
                for i in 0..tot {
                    if let Some(c) = chunks.get(&i) {
                        out.extend_from_slice(c);
                    }
                }
                if out.len() >= min_len {
                    return Ok(out);
                }
                last_err = format!(
                    "MCHOSE 2.4G short reply for 0x{read_cmd:02X}: got {} bytes (expected >= {min_len})",
                    out.len()
                );
            } else if last_err.is_empty() {
                last_err = format!(
                    "MCHOSE 2.4G incomplete reply for 0x{read_cmd:02X}: received {} / {:?} packets",
                    chunks.len(),
                    expected_total
                );
            }
        }
        Err(last_err)
    }

    fn dongle_query_single(
        dev: &HidDevice,
        cmd: u8,
        timeout_ms: u64,
        last_battery: &mut Option<(u8, bool)>,
        last_link: &mut Option<bool>,
    ) -> Result<[u8; DONGLE_PACKET_LEN], String> {
        let req = build_dongle_packet(cmd, 1, 0, 0, &[]);
        dev.write(&req)
            .map_err(|e| format!("MCHOSE 2.4G query 0x{cmd:02X} write failed: {e}"))?;

        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut buf = [0u8; 64];
        let mut matched: Option<[u8; DONGLE_PACKET_LEN]> = None;

        while Instant::now() < deadline {
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .clamp(1, 40) as i32;
            match dev.read_timeout(&mut buf, rem) {
                Ok(0) => {
                    if matched.is_some() {
                        break;
                    }
                }
                Ok(n) if n >= DONGLE_PACKET_LEN && buf[0] == DONGLE_REPORT_ID => {
                    let mut pkt = [0u8; DONGLE_PACKET_LEN];
                    pkt.copy_from_slice(&buf[..DONGLE_PACKET_LEN]);
                    if pkt[1] == DCMD_EVENT {
                        Self::record_dongle_event(&pkt, last_battery, last_link);
                        if matched.is_some() {
                            break;
                        }
                        continue;
                    }
                    if pkt[1] == cmd {
                        if is_dongle_nak(&pkt) {
                            return Err(format!("MCHOSE 2.4G NAK for 0x{cmd:02X}"));
                        }
                        matched = Some(pkt);
                        if cmd == DCMD_PSD {
                            let extra_deadline = Instant::now() + Duration::from_millis(35);
                            if extra_deadline < deadline {
                                let mut b2 = [0u8; 64];
                                while Instant::now() < extra_deadline {
                                    let r2 = extra_deadline
                                        .saturating_duration_since(Instant::now())
                                        .as_millis()
                                        .clamp(1, 20)
                                        as i32;
                                    match dev.read_timeout(&mut b2, r2) {
                                        Ok(m)
                                            if m >= DONGLE_PACKET_LEN
                                                && b2[0] == DONGLE_REPORT_ID
                                                && b2[1] == DCMD_EVENT =>
                                        {
                                            Self::record_dongle_event(
                                                &b2[..DONGLE_PACKET_LEN],
                                                last_battery,
                                                last_link,
                                            );
                                            break;
                                        }
                                        Ok(0) => break,
                                        _ => continue,
                                    }
                                }
                            }
                        }
                        break;
                    }
                }
                Ok(_) => continue,
                Err(e) => return Err(format!("MCHOSE 2.4G query 0x{cmd:02X} read failed: {e}")),
            }
        }
        matched.ok_or_else(|| format!("MCHOSE 2.4G timeout waiting for 0x{cmd:02X}"))
    }

    pub(super) fn probe_psd(&mut self) -> Result<[u8; 6], String> {
        match self {
            Self::Wired(dev) => {
                let data = Self::wired_read(dev, WCMD_READ_PSD, 0x01, 6)?;
                let mut psd = [0u8; 6];
                psd.copy_from_slice(&data[..6]);
                Ok(psd)
            }
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => {
                let pkt = Self::dongle_query_single(dev, DCMD_PSD, 320, last_battery, last_link)?;
                let mut psd = [0u8; 6];
                psd.copy_from_slice(&pkt[5..11]);
                Ok(psd)
            }
        }
    }

    pub(super) fn check_dongle_link(&mut self) -> Result<bool, String> {
        match self {
            Self::Wired(_) => Ok(true),
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => {
                if let Ok(pkt) =
                    Self::dongle_query_single(dev, DCMD_LINK_STATUS, 220, last_battery, last_link)
                {
                    return Ok(pkt[5] != 0);
                }
                // Fallback if a 41E4:2001 dongle firmware doesn't answer 0x07 directly: probe 0x05 PSD.
                match Self::dongle_query_single(dev, DCMD_PSD, 240, last_battery, last_link) {
                    Ok(_) => Ok(true),
                    Err(_) => Ok(false),
                }
            }
        }
    }

    pub(super) fn query_battery(&mut self) -> Result<Option<(u8, bool)>, String> {
        match self {
            Self::Wired(dev) => match Self::wired_read(dev, WCMD_READ_BATTERY, 0, 2) {
                Ok(data) if data.len() >= 2 => Ok(Some(parse_battery_bytes(data[0], data[1]))),
                _ => Ok(None),
            },
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => {
                if let Ok(data) =
                    Self::dongle_read_raw(dev, DCMD_READ_BATTERY, 0, 2, last_battery, last_link)
                {
                    return Ok(Some(parse_battery_bytes(data[0], data[1])));
                }
                if let Some(bat) = last_battery.take() {
                    return Ok(Some(bat));
                }
                let _ = Self::dongle_query_single(dev, DCMD_PSD, 240, last_battery, last_link);
                Ok(last_battery.take())
            }
        }
    }

    pub(super) fn read_led_block(&mut self) -> Result<[u8; LED_BLOCK_LEN], String> {
        self.settle_before_dongle_read();
        let data = match self {
            Self::Wired(dev) => Self::wired_read(dev, WCMD_LED_BLOCK | 0x80, 0, LED_BLOCK_LEN)?,
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => Self::dongle_read_raw(
                dev,
                DCMD_LED_BLOCK | 0x40,
                0,
                LED_BLOCK_LEN,
                last_battery,
                last_link,
            )?,
        };
        if data.len() < LED_BLOCK_LEN {
            return Err(format!("LED block too short: {} bytes", data.len()));
        }
        let mut block = [0u8; LED_BLOCK_LEN];
        block.copy_from_slice(&data[..LED_BLOCK_LEN]);
        if !is_valid_led_block(&block) {
            return Err(format!(
                "LED block magic mismatch: got {:02X} {:02X} (expected 5A A5)",
                block[126], block[127]
            ));
        }
        Ok(block)
    }

    pub(super) fn write_led_block(&mut self, block: &[u8; LED_BLOCK_LEN]) -> Result<(), String> {
        if !is_valid_led_block(block) {
            return Err("Refusing to write MCHOSE LED block without valid 5A A5 magic".into());
        }
        match self {
            Self::Wired(dev) => Self::wired_write(dev, WCMD_LED_BLOCK, 0, block),
            Self::Dongle {
                dev,
                last_write,
                last_battery,
                last_link,
            } => {
                let res = Self::dongle_write_raw(
                    dev,
                    DCMD_LED_BLOCK,
                    0,
                    block,
                    false,
                    last_battery,
                    last_link,
                );
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn read_rgb_tab(&mut self) -> Result<Vec<u8>, String> {
        self.settle_before_dongle_read();
        match self {
            Self::Wired(dev) => Self::wired_read(dev, WCMD_RGB_TAB | 0x80, 0, RGB_TAB_WIRED_LEN),
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => {
                let mut v = Self::dongle_read_raw(
                    dev,
                    DCMD_RGB_TAB | 0x40,
                    0,
                    RGB_TAB_DONGLE_READ_LEN,
                    last_battery,
                    last_link,
                )?;
                v.truncate(RGB_TAB_DONGLE_READ_LEN);
                Ok(v)
            }
        }
    }

    pub(super) fn write_rgb_tab(&mut self, tab: &[u8]) -> Result<(), String> {
        match self {
            Self::Wired(dev) => {
                let mut buf = [0u8; RGB_TAB_WIRED_LEN];
                let n = tab.len().min(RGB_TAB_WIRED_LEN);
                buf[..n].copy_from_slice(&tab[..n]);
                buf[506] = 0x5A;
                buf[507] = 0xA5;
                Self::wired_write(dev, WCMD_RGB_TAB, 0, &buf)
            }
            Self::Dongle {
                dev,
                last_write,
                last_battery,
                last_link,
            } => {
                let buf = build_dongle_rgb_tab_write_buf(tab);
                let res = Self::dongle_write_raw(
                    dev,
                    DCMD_RGB_TAB,
                    0,
                    &buf,
                    true,
                    last_battery,
                    last_link,
                );
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn read_per_key_rgb(&mut self) -> Result<Vec<u8>, String> {
        self.settle_before_dongle_read();
        match self {
            // Wired per-key READ uses exact length 378 (0x017A); WRITE uses 384 (0x0180).
            Self::Wired(dev) => Self::wired_read(dev, WCMD_PER_KEY | 0x80, 0, PER_KEY_PLANES_LEN),
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => Self::dongle_read_raw(
                dev,
                DCMD_PER_KEY | 0x40,
                0,
                PER_KEY_PLANES_LEN,
                last_battery,
                last_link,
            ),
        }
    }

    pub(super) fn write_per_key_rgb(&mut self, planes: &[u8]) -> Result<(), String> {
        match self {
            Self::Wired(dev) => Self::wired_write(dev, WCMD_PER_KEY, 0, planes),
            Self::Dongle {
                dev,
                last_write,
                last_battery,
                last_link,
            } => {
                let res = Self::dongle_write_raw(
                    dev,
                    DCMD_PER_KEY,
                    0,
                    planes,
                    false,
                    last_battery,
                    last_link,
                );
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn read_keymap_layer(
        &mut self,
        layer: u8,
    ) -> Result<[u8; KEYMAP_WRITE_BUF_LEN], String> {
        self.settle_before_dongle_read();
        let data = match self {
            Self::Wired(dev) => Self::wired_read(
                dev,
                WCMD_KEYMAP | 0x80,
                layer,
                KEYMAP_WIRED_HEADER_LEN as usize,
            )?,
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => Self::dongle_read_raw(
                dev,
                DCMD_KEYMAP | 0x40,
                layer,
                KEYMAP_SLOTS_BYTES,
                last_battery,
                last_link,
            )?,
        };
        Ok(prepare_keymap_write_buf(&data))
    }

    pub(super) fn write_keymap_layer(
        &mut self,
        layer: u8,
        raw: &[u8; KEYMAP_WRITE_BUF_LEN],
    ) -> Result<(), String> {
        let buf = prepare_keymap_write_buf(raw);
        match self {
            Self::Wired(dev) => {
                // Header length is 0x01F8 (504), while all 512 payload bytes (incl. 5A A5 at [510..512]) are sent.
                Self::wired_write_packet(dev, WCMD_KEYMAP, layer, KEYMAP_WIRED_HEADER_LEN, &buf)
            }
            Self::Dongle {
                dev,
                last_write,
                last_battery,
                last_link,
            } => {
                let res = Self::dongle_write_raw(
                    dev,
                    DCMD_KEYMAP,
                    layer,
                    &buf,
                    true,
                    last_battery,
                    last_link,
                );
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn send_wireless_factory_reset(&mut self) -> Result<(), String> {
        let Self::Dongle {
            dev,
            last_write,
            last_battery,
            last_link,
        } = self
        else {
            return Err("Wireless factory reset opcode is 2.4G-only".into());
        };
        let res = Self::dongle_write_raw(
            dev,
            DCMD_FACTORY_RESET,
            0,
            &[0u8; DONGLE_MAX_CHUNK],
            true,
            last_battery,
            last_link,
        );
        *last_write = Some(Instant::now());
        res
    }

    pub(super) fn drain_dongle_events(&mut self, timeout_ms: i32) {
        let Self::Dongle {
            dev,
            last_battery,
            last_link,
            ..
        } = self
        else {
            return;
        };
        let mut buf = [0u8; 64];
        let wait = timeout_ms.clamp(0, 10);
        if let Ok(n) = dev.read_timeout(&mut buf, wait)
            && n >= DONGLE_PACKET_LEN
            && buf[0] == DONGLE_REPORT_ID
            && buf[1] == DCMD_EVENT
        {
            Self::record_dongle_event(&buf[..DONGLE_PACKET_LEN], last_battery, last_link);
        }
    }
}
