//! Private dual-link HID transport for **AULA `BytechMechanical`** keyboards
//! (`F75` / `F75 Pro`, `F87` / `F87 Pro`, `F99`, `F99 Pro`, `F68`).
//!
//! Abstracts both verified links behind one coherent transport surface:
//! - **Wired USB-C** (`0x06`, 520-byte Feature Report)
//! - **2.4GHz Wireless Dongle** (`0x13`, 20-byte Output/Input Report with ACK/NAK + event capture)

use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidDevice;

use super::protocol::{
    DCMD_EVENT, DCMD_FACTORY_RESET, DCMD_KEYMAP, DCMD_LED_BLOCK, DCMD_LINK_STATUS, DCMD_PER_KEY,
    DCMD_PSD, DCMD_READ_BATTERY, DCMD_RGB_TAB, DONGLE_MAX_CHUNK, DONGLE_PACKET_LEN,
    DONGLE_REPORT_ID, DongleEvent, KEYMAP_DONGLE_LEN, KEYMAP_WIRED_LEN, LED_BLOCK_LEN,
    PER_KEY_PLANES_LEN, PER_KEY_WIRED_LEN, RGB_TAB_DONGLE_LEN, RGB_TAB_WIRED_LEN,
    WCMD_FACTORY_RESET, WCMD_KEYMAP, WCMD_LED_BLOCK, WCMD_PER_KEY, WCMD_READ_BATTERY,
    WCMD_READ_PSD, WCMD_RGB_TAB, WIRED_MAX_CHUNK, WIRED_PACKET_LEN, WIRED_REPORT_ID,
    build_dongle_packet, build_wired_packet, chunk_dongle_payload, is_dongle_nak,
    is_valid_led_block, parse_dongle_battery_bytes, parse_dongle_event, reassemble_dongle_chunks,
};

pub(super) enum AulaTransport {
    Wired(HidDevice),
    Dongle {
        dev: HidDevice,
        last_write: Option<Instant>,
        last_battery: Option<(u8, bool)>,
        last_link: Option<bool>,
    },
}

impl AulaTransport {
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
            for attempt in 0..3 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(40));
                }
                if let Err(e) = dev.send_feature_report(&req) {
                    last_err = format!("AULA wired read send failed (0x{read_cmd:02X}): {e}");
                    continue;
                }
                thread::sleep(Duration::from_millis(20));
                let mut buf = [0u8; WIRED_PACKET_LEN];
                buf[0] = WIRED_REPORT_ID;
                match dev.get_feature_report(&mut buf) {
                    Ok(n) if n >= 8 + chunk_len as usize && buf[0] == WIRED_REPORT_ID => {
                        let sub_ok = read_cmd != (WCMD_KEYMAP | 0x80) || buf[2] == sub;
                        if buf[1] == read_cmd && buf[5] == idx as u8 && sub_ok {
                            got = Some(buf[8..8 + chunk_len as usize].to_vec());
                            break;
                        }
                        last_err = format!(
                            "AULA wired stale header for 0x{read_cmd:02X} sub={sub} idx {idx}: got cmd=0x{:02X} sub={} idx={}",
                            buf[1], buf[2], buf[5]
                        );
                    }
                    Ok(n) if n >= 7 + chunk_len as usize && buf[0] != WIRED_REPORT_ID => {
                        // Some HID backends omit the report ID byte on get_feature_report.
                        let sub_ok = read_cmd != (WCMD_KEYMAP | 0x80) || buf[1] == sub;
                        if buf[0] == read_cmd && buf[4] == idx as u8 && sub_ok {
                            got = Some(buf[7..7 + chunk_len as usize].to_vec());
                            break;
                        }
                        last_err = format!(
                            "AULA wired stale header (no RID) for 0x{read_cmd:02X} sub={sub} idx {idx}: got cmd=0x{:02X} sub={} idx={}",
                            buf[0], buf[1], buf[4]
                        );
                    }
                    Ok(n) => {
                        last_err =
                            format!("AULA wired short read for 0x{read_cmd:02X}: got {n} bytes");
                    }
                    Err(e) => {
                        last_err =
                            format!("AULA wired get_feature_report failed (0x{read_cmd:02X}): {e}");
                    }
                }
            }
            let chunk = got.ok_or(last_err)?;
            out.extend_from_slice(&chunk);
            remaining = remaining.saturating_sub(chunk_len as usize);
        }
        Ok(out)
    }

    fn wired_write_with_header_len(
        dev: &HidDevice,
        write_cmd: u8,
        sub: u8,
        header_len: u16,
        data: &[u8],
    ) -> Result<(), String> {
        let pkt = build_wired_packet(write_cmd, sub, 1, 0, header_len, data);
        let mut last_err = String::new();
        for attempt in 0..3 {
            thread::sleep(Duration::from_millis(if attempt == 0 { 20 } else { 70 }));
            match dev.send_feature_report(&pkt) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = format!("AULA wired write failed (0x{write_cmd:02X}): {e}");
                }
            }
        }
        Err(last_err)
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
                thread::sleep(Duration::from_millis(if attempt == 0 { 20 } else { 70 }));
                match dev.send_feature_report(&pkt) {
                    Ok(()) => {
                        ok = true;
                        break;
                    }
                    Err(e) => {
                        last_err = format!("AULA wired write failed (0x{write_cmd:02X}): {e}");
                    }
                }
            }
            if !ok {
                return Err(last_err);
            }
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
        last_battery: &mut Option<(u8, bool)>,
        last_link: &mut Option<bool>,
    ) -> Result<(), String> {
        let no_ack = (cmd & 0x80) != 0 || cmd == DCMD_FACTORY_RESET;
        let packets = chunk_dongle_payload(cmd, sub, data);

        for (idx, pkt) in packets.iter().enumerate() {
            let mut acked = false;
            let mut last_err = String::new();

            for attempt in 0..3 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(25));
                }
                if let Err(e) = dev.write(pkt) {
                    last_err = format!("AULA 2.4G write failed (0x{cmd:02X} pkt {idx}): {e}");
                    continue;
                }
                if no_ack {
                    thread::sleep(Duration::from_millis(15));
                    acked = true;
                    break;
                }

                let deadline = Instant::now() + Duration::from_millis(1500);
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
                            if r[1] == cmd && (r[3] & 0x7F) == idx as u8 {
                                if is_dongle_nak(r) {
                                    last_err = format!(
                                        "AULA 2.4G NAK on cmd 0x{cmd:02X} pkt {idx} (attempt {})",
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
                            last_err = format!("AULA 2.4G read error (0x{cmd:02X}): {e}");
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
                        "AULA 2.4G ACK timeout on cmd 0x{cmd:02X} pkt {idx} (attempt {})",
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
                last_err = format!("AULA 2.4G read req failed (0x{read_cmd:02X}): {e}");
                continue;
            }

            let mut slots: Vec<Option<[u8; DONGLE_MAX_CHUNK]>> = Vec::new();
            let mut expected_total: Option<usize> = None;
            let mut nak = false;
            let overall_deadline = Instant::now() + Duration::from_millis(2500);
            let mut idle_deadline = Instant::now() + Duration::from_millis(450);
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
                            last_err = format!("AULA 2.4G read NAK on 0x{read_cmd:02X}");
                            break;
                        }
                        let total = (r[2] & 0x7F) as usize;
                        let idx = (r[3] & 0x7F) as usize;
                        if total > 0 {
                            expected_total = Some(total);
                            if slots.len() < total {
                                slots.resize(total, None);
                            }
                        }
                        if idx >= slots.len() {
                            slots.resize(idx + 1, None);
                        }
                        // Always copy all 14 payload bytes r[5..19] — never trim mid-stream by
                        // r[4] & 0x0F, which shifts offsets when chunks contain trailing zeros.
                        let mut chunk = [0u8; DONGLE_MAX_CHUNK];
                        chunk.copy_from_slice(&r[5..5 + DONGLE_MAX_CHUNK]);
                        slots[idx] = Some(chunk);
                        idle_deadline = Instant::now() + Duration::from_millis(350);

                        if let Some(tot) = expected_total
                            && slots.len() >= tot
                            && slots[..tot].iter().all(Option::is_some)
                        {
                            break;
                        }
                    }
                    Ok(_) => continue,
                    Err(e) => {
                        last_err = format!("AULA 2.4G read failed (0x{read_cmd:02X}): {e}");
                        break;
                    }
                }
            }

            if nak {
                continue;
            }
            if let Some(tot) = expected_total
                && let Some(out) = reassemble_dongle_chunks(&slots, tot)
            {
                if out.len() >= min_len {
                    return Ok(out);
                }
                last_err = format!(
                    "AULA 2.4G short reply for 0x{read_cmd:02X}: got {} bytes (expected >= {min_len})",
                    out.len()
                );
            } else if last_err.is_empty() {
                let received = slots.iter().filter(|s| s.is_some()).count();
                last_err = format!(
                    "AULA 2.4G incomplete reply for 0x{read_cmd:02X}: received {received} / {expected_total:?} packets",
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
            .map_err(|e| format!("AULA 2.4G query 0x{cmd:02X} write failed: {e}"))?;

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
                            return Err(format!("AULA 2.4G NAK for 0x{cmd:02X}"));
                        }
                        matched = Some(pkt);
                        // For PSD (0x05), give the dongle a tiny window (35ms) to deliver its
                        // companion 13 0A 05 battery packet right behind it.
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
                Err(e) => return Err(format!("AULA 2.4G query 0x{cmd:02X} read failed: {e}")),
            }
        }
        matched.ok_or_else(|| format!("AULA 2.4G timeout waiting for 0x{cmd:02X}"))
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
                let pkt =
                    Self::dongle_query_single(dev, DCMD_LINK_STATUS, 220, last_battery, last_link)?;
                Ok(pkt[5] != 0)
            }
        }
    }

    pub(super) fn query_battery(&mut self) -> Result<Option<(u8, bool)>, String> {
        match self {
            Self::Wired(dev) => match Self::wired_read(dev, WCMD_READ_BATTERY, 0x02, 2) {
                Ok(data) if data.len() >= 2 => {
                    Ok(Some(parse_dongle_battery_bytes(data[0], data[1])))
                }
                _ => Ok(None),
            },
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => {
                // Try direct 0x4A query first; fall back to 0x05 trigger -> 13 0A 05 event.
                if let Ok(data) =
                    Self::dongle_read_raw(dev, DCMD_READ_BATTERY, 0, 2, last_battery, last_link)
                {
                    return Ok(Some(parse_dongle_battery_bytes(data[0], data[1])));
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
            return Err("Refusing to write AULA LED block without valid 5A A5 magic".into());
        }
        match self {
            Self::Wired(dev) => Self::wired_write(dev, WCMD_LED_BLOCK, 0, block),
            Self::Dongle {
                dev,
                last_write,
                last_battery,
                last_link,
            } => {
                let res =
                    Self::dongle_write_raw(dev, DCMD_LED_BLOCK, 0, block, last_battery, last_link);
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
                    RGB_TAB_DONGLE_LEN,
                    last_battery,
                    last_link,
                )?;
                v.truncate(RGB_TAB_DONGLE_LEN);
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
                let mut buf = vec![0u8; RGB_TAB_DONGLE_LEN];
                let n = tab.len().min(RGB_TAB_DONGLE_LEN);
                buf[..n].copy_from_slice(&tab[..n]);
                let res =
                    Self::dongle_write_raw(dev, DCMD_RGB_TAB, 0, &buf, last_battery, last_link);
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn read_per_key_rgb(&mut self) -> Result<Vec<u8>, String> {
        self.settle_before_dongle_read();
        match self {
            Self::Wired(dev) => Self::wired_read(dev, WCMD_PER_KEY | 0x80, 0, PER_KEY_WIRED_LEN),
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
                let res =
                    Self::dongle_write_raw(dev, DCMD_PER_KEY, 0, planes, last_battery, last_link);
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn read_keymap_layer(
        &mut self,
        layer: u8,
    ) -> Result<[u8; KEYMAP_WIRED_LEN], String> {
        self.settle_before_dongle_read();
        let data = match self {
            Self::Wired(dev) => {
                // Request 504 bytes (0x01F8 = [0xF8, 0x01]) matching `h3t` in SPEC.md §4.1.
                Self::wired_read(dev, WCMD_KEYMAP | 0x80, layer, KEYMAP_DONGLE_LEN)?
            }
            Self::Dongle {
                dev,
                last_battery,
                last_link,
                ..
            } => Self::dongle_read_raw(
                dev,
                DCMD_KEYMAP | 0x40,
                layer,
                KEYMAP_DONGLE_LEN,
                last_battery,
                last_link,
            )?,
        };
        let mut raw = [0u8; KEYMAP_WIRED_LEN];
        let copy_len = data.len().min(KEYMAP_WIRED_LEN);
        raw[..copy_len].copy_from_slice(&data[..copy_len]);
        if self.is_wired() {
            raw[510] = 0x5A;
            raw[511] = 0xA5;
        }
        Ok(raw)
    }

    pub(super) fn write_keymap_layer(
        &mut self,
        layer: u8,
        raw: &[u8; KEYMAP_WIRED_LEN],
    ) -> Result<(), String> {
        match self {
            Self::Wired(dev) => {
                let mut wired_buf = *raw;
                wired_buf[510] = 0x5A;
                wired_buf[511] = 0xA5;
                // AULA `0x83` keymap protocol requires header length 504 (0x01F8) while
                // sending the full 512-byte buffer carrying the `5A A5` trailer at [510..512].
                Self::wired_write_with_header_len(
                    dev,
                    WCMD_KEYMAP,
                    layer,
                    KEYMAP_DONGLE_LEN as u16,
                    &wired_buf,
                )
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
                    &raw[..KEYMAP_DONGLE_LEN],
                    last_battery,
                    last_link,
                );
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn send_factory_reset(&mut self) -> Result<(), String> {
        match self {
            Self::Wired(dev) => Self::wired_write(dev, WCMD_FACTORY_RESET, 0, &[0x00]),
            Self::Dongle {
                dev,
                last_write,
                last_battery,
                last_link,
            } => {
                let res = Self::dongle_write_raw(
                    dev,
                    DCMD_FACTORY_RESET,
                    0,
                    &[0x00],
                    last_battery,
                    last_link,
                );
                *last_write = Some(Instant::now());
                res
            }
        }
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
