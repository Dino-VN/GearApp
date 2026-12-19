//! Private dual-link HID transport for **MCHOSE Sinowealth (`KEYBOARDTYPE.BY`)** keyboards
//! (both Report-ID-6 `0x06` and Report-ID-9 `0x09` families, plus 2.4G Report `0x13`).
//!
//! ### Key Protocol Guarantees (`SPEC.md` §2 & §3)
//! - **Wired USB-C** (`0x06` or `0x09`, 520-byte Feature Report): relaxed response header match
//!   (`buf[1] == read_cmd && buf[5] == idx`), `>= 65 ms` post-write pacing, and Z75/Z75S/G98_Pro
//!   4-second retry window on transient `258A:01B9` feature-report errors.
//! - **2.4GHz Wireless Dongle** (`0x13`, 20-byte Output/Input Report):
//!   - Always reassembles all 14 payload bytes `r[5..19]` by `seq = r[3]` into an indexed buffer
//!     (NEVER slices by `r[4] & 0x0F`, and supports out-of-order `K99_V2` `0x41` replies) with a
//!     `2500 ms` overall read deadline.
//!   - Write ACK timeout is `1500 ms` with 3 retries and `100 ms * attempt` backoff.
//!   - No AULA-only `13 07` opcode: 2.4G liveness is determined strictly via `0x05` (`probe_psd`),
//!     `0x4A` (`query_battery`), and unsolicited `13 0A` events.

use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidDevice;

use super::catalog::MchoseModelSpec;
use super::protocol::{
    DCMD_EVENT, DCMD_FACTORY_RESET, DCMD_KEYMAP, DCMD_LED_BLOCK, DCMD_PER_KEY, DCMD_PSD,
    DCMD_READ_BATTERY, DCMD_RGB_TAB, DONGLE_MAX_CHUNK, DONGLE_PACKET_LEN, DONGLE_REPORT_ID,
    DongleEvent, DongleYyMode, KEYMAP_WIRED_HEADER_LEN, LED_BLOCK_LEN, PER_KEY_PLANES_LEN,
    RGB_TAB_WIRED_LEN, WCMD_KEYMAP, WCMD_LED_BLOCK, WCMD_PER_KEY, WCMD_READ_BATTERY, WCMD_READ_PSD,
    WCMD_RGB_TAB, WIRED_MAX_CHUNK, WIRED_PACKET_LEN, assemble_dongle_slots, build_dongle_packet,
    build_dongle_rgb_tab_write_buf_for, build_wired_packet_with_rid,
    build_wired_rgb_tab_write_buf_for, chunk_dongle_payload_mode, is_dongle_nak,
    is_valid_led_block, parse_battery_bytes, parse_dongle_event, prepare_keymap_write_buf_for,
};

const Z75_RETRY_WINDOW: Duration = Duration::from_millis(4000);
const DONGLE_ACK_TIMEOUT: Duration = Duration::from_millis(1500);
const DONGLE_READ_OVERALL_TIMEOUT: Duration = Duration::from_millis(2500);
const DONGLE_READ_IDLE_TIMEOUT: Duration = Duration::from_millis(650);

pub(super) enum MchoseTransport {
    Wired {
        dev: HidDevice,
        wire_rid: u8,
        z75_retry: bool,
    },
    Dongle {
        dev: HidDevice,
        last_write: Option<Instant>,
        last_battery: Option<(u8, bool)>,
        last_link: Option<bool>,
    },
}

impl MchoseTransport {
    pub(super) fn wired(dev: HidDevice, wire_rid: u8, z75_retry: bool) -> Self {
        Self::Wired {
            dev,
            wire_rid,
            z75_retry,
        }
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
        matches!(self, Self::Wired { .. })
    }

    pub(super) fn take_captured_battery(&mut self) -> Option<(u8, bool)> {
        match self {
            Self::Wired { .. } => None,
            Self::Dongle { last_battery, .. } => last_battery.take(),
        }
    }

    pub(super) fn take_captured_link(&mut self) -> Option<bool> {
        match self {
            Self::Wired { .. } => None,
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

    fn wired_read_once(
        dev: &HidDevice,
        wire_rid: u8,
        read_cmd: u8,
        sub: u8,
        total_len: usize,
    ) -> Result<Vec<u8>, String> {
        let total_pkts = total_len.div_ceil(WIRED_MAX_CHUNK).max(1);
        let mut out = Vec::with_capacity(total_len);
        let mut remaining = total_len;

        for idx in 0..total_pkts {
            let chunk_len = remaining.min(WIRED_MAX_CHUNK) as u16;
            let req = build_wired_packet_with_rid(
                wire_rid,
                read_cmd,
                sub,
                total_pkts as u8,
                idx as u8,
                chunk_len,
                &[],
            );

            let mut last_err = String::new();
            let mut got = None;
            for attempt in 0..4 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(40));
                }
                if let Err(e) = dev.send_feature_report(&req) {
                    last_err = format!(
                        "MCHOSE wired read send failed (rid=0x{wire_rid:02X} cmd=0x{read_cmd:02X}): {e}"
                    );
                    continue;
                }
                thread::sleep(Duration::from_millis(25));
                let mut buf = [0u8; WIRED_PACKET_LEN];
                buf[0] = wire_rid;
                match dev.get_feature_report(&mut buf) {
                    Ok(n) if n >= 8 + chunk_len as usize && buf[0] == wire_rid => {
                        // Bug 1 fix: match `aula/transport.rs` relaxed header check only
                        // (`buf[1] == read_cmd && buf[5] == idx`), dropping strict `buf[1..8]`
                        // and `not_echo` checks that broke firmware-modified length/flag bytes,
                        // while strictly matching `sub` on keymap (`0x83`) reads so Layer 0
                        // cannot satisfy a Layer 1 request.
                        let sub_ok = read_cmd != (WCMD_KEYMAP | 0x80) || buf[2] == sub;
                        if buf[1] == read_cmd && buf[5] == idx as u8 && sub_ok {
                            got = Some(buf[8..8 + chunk_len as usize].to_vec());
                            break;
                        }
                        last_err = format!(
                            "MCHOSE wired stale header for 0x{read_cmd:02X} sub={sub} idx {idx}: cmd=0x{:02X} sub={} idx={}",
                            buf[1], buf[2], buf[5]
                        );
                    }
                    Ok(n) if n >= 7 + chunk_len as usize && buf[0] != wire_rid => {
                        // Some HID backends omit the leading report ID byte on get_feature_report.
                        let sub_ok = read_cmd != (WCMD_KEYMAP | 0x80) || buf[1] == sub;
                        if buf[0] == read_cmd && buf[4] == idx as u8 && sub_ok {
                            got = Some(buf[7..7 + chunk_len as usize].to_vec());
                            break;
                        }
                        last_err = format!(
                            "MCHOSE wired stale header (no RID) for 0x{read_cmd:02X} sub={sub} idx {idx}: cmd=0x{:02X} sub={} idx={}",
                            buf[0], buf[1], buf[4]
                        );
                    }
                    Ok(n) => {
                        last_err =
                            format!("MCHOSE wired short read for 0x{read_cmd:02X}: got {n} bytes");
                    }
                    Err(e) => {
                        last_err = format!(
                            "MCHOSE wired get_feature_report failed (rid=0x{wire_rid:02X} cmd=0x{read_cmd:02X}): {e}"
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

    fn wired_read(
        dev: &HidDevice,
        wire_rid: u8,
        z75_retry: bool,
        read_cmd: u8,
        sub: u8,
        total_len: usize,
    ) -> Result<Vec<u8>, String> {
        if !z75_retry {
            return Self::wired_read_once(dev, wire_rid, read_cmd, sub, total_len);
        }
        let started = Instant::now();
        let mut last_err = String::new();
        for outer in 0..3 {
            if outer > 0 {
                if started.elapsed() >= Z75_RETRY_WINDOW {
                    break;
                }
                thread::sleep(Duration::from_millis(100 * (outer as u64)));
            }
            match Self::wired_read_once(dev, wire_rid, read_cmd, sub, total_len) {
                Ok(data) => return Ok(data),
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }

    fn wired_write_packet(
        dev: &HidDevice,
        wire_rid: u8,
        z75_retry: bool,
        write_cmd: u8,
        sub: u8,
        header_len: u16,
        payload: &[u8],
    ) -> Result<(), String> {
        let pkt = build_wired_packet_with_rid(wire_rid, write_cmd, sub, 1, 0, header_len, payload);
        let started = Instant::now();
        let max_attempts = if z75_retry { 4 } else { 3 };
        let mut last_err = String::new();
        let mut ok = false;
        for attempt in 0..max_attempts {
            if attempt > 0 {
                if z75_retry && started.elapsed() >= Z75_RETRY_WINDOW {
                    break;
                }
                let backoff = if z75_retry {
                    100 * (attempt as u64)
                } else {
                    70
                };
                thread::sleep(Duration::from_millis(backoff));
            }
            match dev.send_feature_report(&pkt) {
                Ok(()) => {
                    ok = true;
                    break;
                }
                Err(e) => {
                    last_err = format!(
                        "MCHOSE wired write failed (rid=0x{wire_rid:02X} cmd=0x{write_cmd:02X}): {e}"
                    );
                }
            }
        }
        if !ok {
            return Err(last_err);
        }
        // Firmware requires >= 60ms settle after every wired Feature Report write.
        thread::sleep(Duration::from_millis(65));
        Ok(())
    }

    fn wired_write(
        dev: &HidDevice,
        wire_rid: u8,
        z75_retry: bool,
        write_cmd: u8,
        sub: u8,
        data: &[u8],
    ) -> Result<(), String> {
        let total_pkts = data.len().div_ceil(WIRED_MAX_CHUNK).max(1);
        for idx in 0..total_pkts {
            let start = idx * WIRED_MAX_CHUNK;
            let end = (start + WIRED_MAX_CHUNK).min(data.len());
            let chunk = if start < data.len() {
                &data[start..end]
            } else {
                &[]
            };
            let pkt = build_wired_packet_with_rid(
                wire_rid,
                write_cmd,
                sub,
                total_pkts as u8,
                idx as u8,
                chunk.len() as u16,
                chunk,
            );
            let started = Instant::now();
            let max_attempts = if z75_retry { 4 } else { 3 };
            let mut last_err = String::new();
            let mut ok = false;
            for attempt in 0..max_attempts {
                if attempt > 0 {
                    if z75_retry && started.elapsed() >= Z75_RETRY_WINDOW {
                        break;
                    }
                    let backoff = if z75_retry {
                        100 * (attempt as u64)
                    } else {
                        70
                    };
                    thread::sleep(Duration::from_millis(backoff));
                }
                match dev.send_feature_report(&pkt) {
                    Ok(()) => {
                        ok = true;
                        break;
                    }
                    Err(e) => {
                        last_err = format!(
                            "MCHOSE wired write failed (rid=0x{wire_rid:02X} cmd=0x{write_cmd:02X}): {e}"
                        );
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
        yy_mode: DongleYyMode,
        last_battery: &mut Option<(u8, bool)>,
        last_link: &mut Option<bool>,
    ) -> Result<(), String> {
        let no_ack = (cmd & 0x80) != 0 || cmd == DCMD_FACTORY_RESET;
        let packets = chunk_dongle_payload_mode(cmd, sub, data, yy_mode);

        for (idx, pkt) in packets.iter().enumerate() {
            let mut acked = false;
            let mut last_err = String::new();

            // Bug 7 fix: 1500ms ACK timeout, 3 retries with 100ms * attempt backoff.
            for attempt in 0..3 {
                if attempt > 0 {
                    thread::sleep(Duration::from_millis(100 * (attempt as u64)));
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

                let deadline = Instant::now() + DONGLE_ACK_TIMEOUT;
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
                thread::sleep(Duration::from_millis(100 * (attempt as u64)));
            }
            if let Err(e) = dev.write(&req) {
                last_err = format!("MCHOSE 2.4G read req failed (0x{read_cmd:02X}): {e}");
                continue;
            }

            // Bug 2 fix: indexed Vec<Option<[u8; 14]>> keyed by `seq = r[3]`, ALWAYS copying all
            // 14 payload bytes `r[5..19]` (ignoring `r[4] & 0x0F` zero-trimming) so offsets never
            // shift and out-of-order `K99_V2` `0x41` replies reassemble cleanly!
            let mut slots: Vec<Option<[u8; DONGLE_MAX_CHUNK]>> = Vec::new();
            let mut expected_total: Option<usize> = None;
            let mut nak = false;
            let overall_deadline = Instant::now() + DONGLE_READ_OVERALL_TIMEOUT;
            let mut idle_deadline = Instant::now() + DONGLE_READ_IDLE_TIMEOUT;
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
                        let total = (r[2] & 0x7F) as usize;
                        let seq = r[3] as usize;
                        if total == 0 || seq >= total {
                            continue;
                        }
                        if let Some(prev_tot) = expected_total {
                            if total != prev_tot {
                                continue;
                            }
                        } else {
                            expected_total = Some(total);
                            slots.resize(total, None);
                        }
                        let mut chunk = [0u8; DONGLE_MAX_CHUNK];
                        chunk.copy_from_slice(&r[5..5 + DONGLE_MAX_CHUNK]);
                        slots[seq] = Some(chunk);
                        idle_deadline = Instant::now() + DONGLE_READ_IDLE_TIMEOUT;

                        if slots.iter().all(|s| s.is_some()) {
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
            if let Some(out) = assemble_dongle_slots(&slots) {
                if out.len() >= min_len {
                    return Ok(out);
                }
                last_err = format!(
                    "MCHOSE 2.4G short reply for 0x{read_cmd:02X}: got {} bytes (expected >= {min_len})",
                    out.len()
                );
            } else if last_err.is_empty() {
                let got_cnt = slots.iter().filter(|s| s.is_some()).count();
                last_err = format!(
                    "MCHOSE 2.4G incomplete reply for 0x{read_cmd:02X}: received {got_cnt} / {:?} packets",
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
                            // Capture any immediate unsolicited 13 0A battery/link follow-up.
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
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => {
                let data = Self::wired_read(dev, *wire_rid, *z75_retry, WCMD_READ_PSD, 0x01, 6)?;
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
                let pkt = Self::dongle_query_single(dev, DCMD_PSD, 400, last_battery, last_link)?;
                let mut psd = [0u8; 6];
                psd.copy_from_slice(&pkt[5..11]);
                Ok(psd)
            }
        }
    }

    pub(super) fn query_battery(&mut self) -> Result<Option<(u8, bool)>, String> {
        match self {
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => match Self::wired_read(dev, *wire_rid, *z75_retry, WCMD_READ_BATTERY, 0, 2) {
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
                Ok(None)
            }
        }
    }

    pub(super) fn read_led_block(&mut self) -> Result<[u8; LED_BLOCK_LEN], String> {
        self.settle_before_dongle_read();
        let data = match self {
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => Self::wired_read(
                dev,
                *wire_rid,
                *z75_retry,
                WCMD_LED_BLOCK | 0x80,
                0,
                LED_BLOCK_LEN,
            )?,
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
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => Self::wired_write(dev, *wire_rid, *z75_retry, WCMD_LED_BLOCK, 0, block),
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
                    DongleYyMode::ChunkLen,
                    last_battery,
                    last_link,
                );
                *last_write = Some(Instant::now());
                res
            }
        }
    }

    pub(super) fn read_rgb_tab(&mut self, spec: &MchoseModelSpec) -> Result<Vec<u8>, String> {
        self.settle_before_dongle_read();
        let read_len = spec.rgb_tab_dongle_read_len();
        match self {
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => Self::wired_read(
                dev,
                *wire_rid,
                *z75_retry,
                WCMD_RGB_TAB | 0x80,
                0,
                RGB_TAB_WIRED_LEN,
            ),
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
                    read_len,
                    last_battery,
                    last_link,
                )?;
                v.truncate(read_len);
                Ok(v)
            }
        }
    }

    pub(super) fn write_rgb_tab(
        &mut self,
        spec: &MchoseModelSpec,
        tab: &[u8],
    ) -> Result<(), String> {
        match self {
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => {
                let buf = build_wired_rgb_tab_write_buf_for(spec, tab);
                Self::wired_write(dev, *wire_rid, *z75_retry, WCMD_RGB_TAB, 0, &buf)
            }
            Self::Dongle {
                dev,
                last_write,
                last_battery,
                last_link,
            } => {
                let buf = build_dongle_rgb_tab_write_buf_for(spec, tab);
                let res = Self::dongle_write_raw(
                    dev,
                    DCMD_RGB_TAB,
                    0,
                    &buf,
                    DongleYyMode::TrimTrailingZerosFromBase,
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
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => Self::wired_read(
                dev,
                *wire_rid,
                *z75_retry,
                WCMD_PER_KEY | 0x80,
                0,
                PER_KEY_PLANES_LEN,
            ),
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
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => Self::wired_write(dev, *wire_rid, *z75_retry, WCMD_PER_KEY, 0, planes),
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
                    DongleYyMode::AlwaysFull,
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
        spec: &MchoseModelSpec,
        layer: u8,
    ) -> Result<Vec<u8>, String> {
        self.settle_before_dongle_read();
        let data = match self {
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => Self::wired_read(
                dev,
                *wire_rid,
                *z75_retry,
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
                spec.keymap_slots * 4,
                last_battery,
                last_link,
            )?,
        };
        Ok(prepare_keymap_write_buf_for(spec, &data))
    }

    pub(super) fn write_keymap_layer(
        &mut self,
        spec: &MchoseModelSpec,
        layer: u8,
        raw: &[u8],
    ) -> Result<(), String> {
        let buf = prepare_keymap_write_buf_for(spec, raw);
        match self {
            Self::Wired {
                dev,
                wire_rid,
                z75_retry,
            } => {
                // Header length is ALWAYS 0x01F8 (504), while the full payload (512B/504B/510B
                // ending in 5A A5) is sent inside the 512-byte data region.
                Self::wired_write_packet(
                    dev,
                    *wire_rid,
                    *z75_retry,
                    WCMD_KEYMAP,
                    layer,
                    KEYMAP_WIRED_HEADER_LEN,
                    &buf,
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
                    &buf,
                    DongleYyMode::TrimTrailingZerosFromBase,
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
            DongleYyMode::TrimTrailingZerosFromBase,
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
