//! Cross-platform HID transport for **Zuoya** keyboards (VIA `0xFF60` + Vendor Config `0xFF1C`).
//!
//! - **VIA Raw HID (`0xFF60` / `0x61`)**: 33-byte `hid_write` (`[0x00, 32B payload]`),
//!   32-byte `hid_read_timeout`. Works over both USB-C wired and 2.4G dongle.
//! - **Vendor Config (`0xFF1C`)**: 64-byte `hid_write` (Report ID `0x04` + 16-bit LE checksum),
//!   8-byte `hid_read_timeout`. Uses the exact clean sniffed sequence (`INIT → PREP_READ×10 → COMMIT
//!   → READ_CONFIG×12[+4]` and `INIT → WRITE_CONFIG×1[..2] → COMMIT`), with the 100 ms pre-COMMIT
//!   settle delay and zero invalid `0x00`/`0x23` reset frames.

use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidDevice;

use super::protocol::{
    CFG_CMD_COMMIT, CFG_CMD_INIT, CFG_CMD_PREPARE_READ, CFG_CMD_READ_CONFIG, CFG_CMD_WRITE_CONFIG,
    CONFIG_BASE_LEN, CONFIG_EXTENDED_LEN, CONFIG_MAX_PAYLOAD, VIA_CMD_CUSTOM_GET,
    VIA_CMD_CUSTOM_SAVE, VIA_CMD_CUSTOM_SET, VIA_CMD_GET_LAYER_COUNT, VIA_CMD_GET_PROTOCOL_VERSION,
    VIA_KEYMAP_MAX_CHUNK, VIA_LIGHT_BRIGHTNESS, VIA_LIGHT_COLOR, VIA_LIGHT_EFFECT, VIA_LIGHT_SPEED,
    VIA_LIGHTING_CHANNEL, VIA_PAYLOAD_LEN, ZuoyaConfigBlock, build_config_packet, build_via_packet,
    encode_via_get_keymap_chunk, encode_via_set_keycode, extract_via_reply, parse_config_reply,
    parse_via_protocol_version,
};

const VIA_TIMEOUT_MS: i32 = 600;
const CFG_REPLY_TIMEOUT: Duration = Duration::from_millis(2500);
const CFG_EXTENDED_TIMEOUT: Duration = Duration::from_millis(750);
const CFG_COMMIT_DELAY: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ViaV3Lighting {
    pub brightness: u8,
    pub effect: u8,
    pub speed: u8,
    pub hue: u8,
    pub sat: u8,
}

pub(super) struct ZuoyaTransport {
    via: Option<HidDevice>,
    config: Option<HidDevice>,
}

impl ZuoyaTransport {
    pub(super) fn new(via: Option<HidDevice>, config: Option<HidDevice>) -> Self {
        Self { via, config }
    }

    pub(super) fn has_via(&self) -> bool {
        self.via.is_some()
    }

    pub(super) fn has_config(&self) -> bool {
        self.config.is_some()
    }

    // ── VIA Raw HID (`0xFF60`) ───────────────────────────────────────────────

    fn via_transact(&self, payload: &[u8]) -> Result<[u8; VIA_PAYLOAD_LEN], String> {
        let dev = self
            .via
            .as_ref()
            .ok_or_else(|| "Zuoya VIA interface (0xFF60) not available".to_string())?;
        let expected_cmd = *payload.first().unwrap_or(&0);

        // Drain any stale queued input reports before issuing a command.
        let mut drain_buf = [0u8; VIA_PAYLOAD_LEN + 1];
        for _ in 0..8 {
            match dev.read_timeout(&mut drain_buf, 0) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }

        let pkt = build_via_packet(payload);
        dev.write(&pkt)
            .map_err(|e| format!("Zuoya VIA write failed (cmd=0x{expected_cmd:02X}): {e}"))?;

        let mut reply = [0u8; VIA_PAYLOAD_LEN + 1];
        let n = dev
            .read_timeout(&mut reply, VIA_TIMEOUT_MS)
            .map_err(|e| format!("Zuoya VIA read failed (cmd=0x{expected_cmd:02X}): {e}"))?;
        if n == 0 {
            return Err(format!(
                "Zuoya VIA timeout waiting for cmd 0x{expected_cmd:02X}"
            ));
        }
        extract_via_reply(&reply[..n], expected_cmd)
    }

    pub(super) fn get_via_protocol_version(&self) -> Result<u16, String> {
        let reply = self.via_transact(&[VIA_CMD_GET_PROTOCOL_VERSION, 0, 0])?;
        Ok(parse_via_protocol_version(&reply))
    }

    #[allow(dead_code)]
    pub(super) fn get_via_layer_count(&self) -> Result<u8, String> {
        let reply = self.via_transact(&[VIA_CMD_GET_LAYER_COUNT, 0])?;
        Ok(reply[1].max(2))
    }

    /// Read `layers` layers (`layers * layer_bytes` bytes) from the VIA keymap buffer via `0x12`.
    pub(super) fn read_via_keymap_buffer(
        &self,
        layers: usize,
        max_layers: usize,
        layer_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        let layers = layers.clamp(2, max_layers.max(2));
        let total = layers * layer_bytes;
        let mut out = vec![0u8; total];
        let mut offset = 0usize;
        while offset < total {
            let chunk_len = (total - offset).min(VIA_KEYMAP_MAX_CHUNK);
            let req = encode_via_get_keymap_chunk(offset as u16, chunk_len as u8);
            let reply = self.via_transact(&req)?;
            let got_off = u16::from_be_bytes([reply[1], reply[2]]) as usize;
            if got_off != offset {
                return Err(format!(
                    "Zuoya VIA keymap chunk offset mismatch: got {got_off}, expected {offset}"
                ));
            }
            out[offset..offset + chunk_len].copy_from_slice(&reply[4..4 + chunk_len]);
            offset += chunk_len;
        }
        Ok(out)
    }

    pub(super) fn set_via_keycode(
        &self,
        layer: u8,
        row: u8,
        col: u8,
        keycode: u16,
    ) -> Result<(), String> {
        let req = encode_via_set_keycode(layer, row, col, keycode);
        self.via_transact(&req)?;
        Ok(())
    }

    fn via_custom_get(&self, channel: u8, value_id: u8, len: usize) -> Result<Vec<u8>, String> {
        let reply = self.via_transact(&[VIA_CMD_CUSTOM_GET, channel, value_id])?;
        if reply[1] != channel || reply[2] != value_id {
            return Err(format!(
                "Zuoya VIA custom get mismatch: got {}/{}, expected {channel}/{value_id}",
                reply[1], reply[2]
            ));
        }
        Ok(reply[3..3 + len.min(VIA_PAYLOAD_LEN - 3)].to_vec())
    }

    fn via_custom_set(&self, channel: u8, value_id: u8, val: &[u8]) -> Result<(), String> {
        let mut req = Vec::with_capacity(3 + val.len());
        req.push(VIA_CMD_CUSTOM_SET);
        req.push(channel);
        req.push(value_id);
        req.extend_from_slice(val);
        self.via_transact(&req)?;
        Ok(())
    }

    fn via_custom_save(&self, channel: u8) -> Result<(), String> {
        self.via_transact(&[VIA_CMD_CUSTOM_SAVE, channel])?;
        Ok(())
    }

    /// Read backlight state over VIA V3 channel 3 (`qmk_rgb_matrix`, firmware V0112+).
    pub(super) fn read_via_v3_lighting(&self) -> Result<ViaV3Lighting, String> {
        let brightness = self.via_custom_get(VIA_LIGHTING_CHANNEL, VIA_LIGHT_BRIGHTNESS, 1)?[0];
        let effect = self.via_custom_get(VIA_LIGHTING_CHANNEL, VIA_LIGHT_EFFECT, 1)?[0];
        let speed = self.via_custom_get(VIA_LIGHTING_CHANNEL, VIA_LIGHT_SPEED, 1)?[0];
        let color = self.via_custom_get(VIA_LIGHTING_CHANNEL, VIA_LIGHT_COLOR, 2)?;
        Ok(ViaV3Lighting {
            brightness,
            effect,
            speed,
            hue: color[0],
            sat: color[1],
        })
    }

    /// Write backlight state over VIA V3 channel 3 and persist once with `0x09`.
    pub(super) fn write_via_v3_lighting(&self, desired: ViaV3Lighting) -> Result<(), String> {
        self.via_custom_set(VIA_LIGHTING_CHANNEL, VIA_LIGHT_EFFECT, &[desired.effect])?;
        self.via_custom_set(
            VIA_LIGHTING_CHANNEL,
            VIA_LIGHT_BRIGHTNESS,
            &[desired.brightness],
        )?;
        self.via_custom_set(VIA_LIGHTING_CHANNEL, VIA_LIGHT_SPEED, &[desired.speed])?;
        self.via_custom_set(
            VIA_LIGHTING_CHANNEL,
            VIA_LIGHT_COLOR,
            &[desired.hue, desired.sat],
        )?;
        self.via_custom_save(VIA_LIGHTING_CHANNEL)?;
        Ok(())
    }

    // ── Vendor Config HID (`0xFF1C`, Report ID `0x04`) ───────────────────────

    fn config_drain(dev: &HidDevice) {
        let mut buf = [0u8; 64];
        for _ in 0..32 {
            match dev.read_timeout(&mut buf, 10) {
                Ok(n) if n > 0 => continue,
                _ => break,
            }
        }
    }

    fn config_transact(
        &self,
        cmd: u8,
        data: &[u8],
        position: u32,
        timeout: Duration,
    ) -> Result<[u8; 4], String> {
        let dev = self
            .config
            .as_ref()
            .ok_or_else(|| "Zuoya Vendor Config interface (0xFF1C) not available".to_string())?;

        if cmd == CFG_CMD_COMMIT {
            thread::sleep(CFG_COMMIT_DELAY);
        }

        let pkt = build_config_packet(cmd, data, position);
        dev.write(&pkt)
            .map_err(|e| format!("Zuoya config write failed (cmd=0x{cmd:02X}): {e}"))?;

        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 64];
        while Instant::now() < deadline {
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .clamp(1, 500) as i32;
            match dev.read_timeout(&mut buf, rem) {
                Ok(n) if n > 0 => {
                    if let Some(payload) = parse_config_reply(&buf[..n], cmd) {
                        return Ok(payload);
                    }
                }
                Ok(_) => continue,
                Err(e) => {
                    return Err(format!("Zuoya config read failed (cmd=0x{cmd:02X}): {e}"));
                }
            }
        }

        Err(format!(
            "Zuoya config timeout waiting for cmd 0x{cmd:02X} at pos {position}"
        ))
    }

    /// Read the 48-byte (V0104) or 64-byte (V0112) hardware config block over `0xFF1C`.
    pub(super) fn read_config_block(&self) -> Result<ZuoyaConfigBlock, String> {
        let dev = self
            .config
            .as_ref()
            .ok_or_else(|| "Zuoya Vendor Config interface (0xFF1C) not available".to_string())?;
        Self::config_drain(dev);

        self.config_transact(CFG_CMD_INIT, &[], 0, CFG_REPLY_TIMEOUT)?;
        for i in 0..9u32 {
            self.config_transact(CFG_CMD_PREPARE_READ, &[0u8; 4], i * 4, CFG_REPLY_TIMEOUT)?;
        }
        self.config_transact(CFG_CMD_PREPARE_READ, &[0u8; 1], 36, CFG_REPLY_TIMEOUT)?;
        self.config_transact(CFG_CMD_COMMIT, &[], 0, CFG_REPLY_TIMEOUT)?;

        let mut raw = [0u8; CONFIG_EXTENDED_LEN];
        for pos in (0..CONFIG_BASE_LEN).step_by(4) {
            let chunk = self.config_transact(
                CFG_CMD_READ_CONFIG,
                &[0u8; 4],
                pos as u32,
                CFG_REPLY_TIMEOUT,
            )?;
            raw[pos..pos + 4].copy_from_slice(&chunk);
        }

        // Probe V0112 extended tail (bytes 48..64); fall back cleanly to 48 bytes on V0104.
        let mut extended_ok = true;
        for pos in (CONFIG_BASE_LEN..CONFIG_EXTENDED_LEN).step_by(4) {
            match self.config_transact(
                CFG_CMD_READ_CONFIG,
                &[0u8; 4],
                pos as u32,
                CFG_EXTENDED_TIMEOUT,
            ) {
                Ok(chunk) => raw[pos..pos + 4].copy_from_slice(&chunk),
                Err(_) => {
                    extended_ok = false;
                    break;
                }
            }
        }

        if extended_ok {
            ZuoyaConfigBlock::from_bytes(&raw)
        } else {
            ZuoyaConfigBlock::from_bytes(&raw[..CONFIG_BASE_LEN])
        }
    }

    /// Write the full 48-byte or 64-byte config block over `0xFF1C`, repairing any damaged
    /// V0112 VIA protocol selector at `0x31` on the way.
    pub(super) fn write_config_block(&self, cfg: &ZuoyaConfigBlock) -> Result<(), String> {
        let dev = self
            .config
            .as_ref()
            .ok_or_else(|| "Zuoya Vendor Config interface (0xFF1C) not available".to_string())?;
        let mut safe_cfg = cfg.clone();
        safe_cfg.repair_protocol_selector();
        let bytes = safe_cfg.as_bytes();

        Self::config_drain(dev);
        self.config_transact(CFG_CMD_INIT, &[], 0, CFG_REPLY_TIMEOUT)?;
        let mut pos = 0usize;
        while pos < bytes.len() {
            let len = (bytes.len() - pos).min(CONFIG_MAX_PAYLOAD);
            self.config_transact(
                CFG_CMD_WRITE_CONFIG,
                &bytes[pos..pos + len],
                pos as u32,
                CFG_REPLY_TIMEOUT,
            )?;
            pos += len;
        }
        self.config_transact(CFG_CMD_COMMIT, &[], 0, CFG_REPLY_TIMEOUT)?;
        Ok(())
    }
}
