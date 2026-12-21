//! Pure protocol codecs for **Zuoya** mechanical keyboards (Layer 1, zero `hidapi`).
//!
//! Covers BOTH hardware HID interfaces verified against official Zuoya VIA JSON files,
//! sniffed vendor-app USB captures (`gmk87-node` / Python reference), and live V0104/V0112
//! firmware dumps (`GMK87Control`):
//!
//! 1. **VIA Raw HID** (`usage_page == 0xFF60`, `usage == 0x0061`, 32-byte payload):
//!    - Available on both USB-C Wired and 2.4G Wireless Dongle.
//!    - Protocol version query (`0x01`): `9` on V0104 (VIA v2), `11` on V0112 (VIA v3).
//!    - Layer count (`0x11`) and 28-byte chunked keymap buffer reads (`0x12`).
//!    - Single-key live remap (`0x05`) persisted immediately by firmware.
//!    - VIA V3 custom lighting (`0x07`/`0x08`/`0x09` on channel `3` `qmk_rgb_matrix`) for V0112.
//! 2. **Vendor Config HID** (`usage_page == 0xFF1C`, Report ID `0x04`, 64B out / 8B in):
//!    - Clean read-modify-write over 48-byte (V0104) or 64-byte (V0112) flash settings block.
//!    - Preserves all unknown bytes, LCD screen frame counts, frame delay, and clock verbatim.
//!    - Protects V0112's VIA protocol selector at offset `0x31` (`9` or `11`), repairing damaged
//!      `0xFF` bytes back to `11` (VIA V3) before writing so encoder support is never broken.

use crate::device::{KeyboardRgbState, KeyboardState};

pub const CONFIG_REPORT_ID: u8 = 0x04;
pub const CONFIG_OUT_LEN: usize = 64;
pub const CONFIG_MAX_PAYLOAD: usize = 56;
pub const CONFIG_BASE_LEN: usize = 48;
pub const CONFIG_EXTENDED_LEN: usize = 64;

// Vendor Config (`0xFF1C`) commands
pub const CFG_CMD_INIT: u8 = 0x01;
pub const CFG_CMD_COMMIT: u8 = 0x02;
pub const CFG_CMD_PREPARE_READ: u8 = 0x03;
pub const CFG_CMD_READ_CONFIG: u8 = 0x05;
pub const CFG_CMD_WRITE_CONFIG: u8 = 0x06;

// Config block offsets (verified against V0104 & V0112 hardware captures)
const OFF_EFFECT: usize = 1;
const OFF_BRIGHTNESS: usize = 2;
const OFF_SPEED: usize = 3;
const OFF_DIRECTION: usize = 4;
const OFF_RAINBOW: usize = 5;
const OFF_RED: usize = 6;
const OFF_GREEN: usize = 7;
const OFF_BLUE: usize = 8;
const OFF_WIN_LOCK: usize = 21;
const OFF_LOGO_MODE: usize = 28;
const OFF_LOGO_BRIGHTNESS: usize = 29;
const OFF_LOGO_RAINBOW: usize = 31;
const OFF_LOGO_COLOR: usize = 32;
const OFF_PROTOCOL_SELECTOR: usize = 0x31;

pub const ZUOYA_MAX_EFFECT: u8 = 18;
pub const ZUOYA_MAX_BRIGHTNESS: u8 = 9;
pub const ZUOYA_MAX_SPEED: u8 = 4;
pub const ZUOYA_MAX_LOGO_MODE: u8 = 4;
pub const ZUOYA_MAX_LOGO_BRIGHTNESS: u8 = 9;

pub const VIA_PROTOCOL_V2: u16 = 9;
pub const VIA_PROTOCOL_V3: u16 = 11;

// VIA Raw HID commands
pub const VIA_PAYLOAD_LEN: usize = 32;
pub const VIA_CMD_GET_PROTOCOL_VERSION: u8 = 0x01;
pub const VIA_CMD_SET_KEYCODE: u8 = 0x05;
pub const VIA_CMD_CUSTOM_SET: u8 = 0x07;
pub const VIA_CMD_CUSTOM_GET: u8 = 0x08;
pub const VIA_CMD_CUSTOM_SAVE: u8 = 0x09;
#[allow(dead_code)]
pub const VIA_CMD_GET_LAYER_COUNT: u8 = 0x11;
pub const VIA_CMD_GET_KEYMAP_BUFFER: u8 = 0x12;
pub const VIA_KEYMAP_MAX_CHUNK: usize = 28;

// VIA V3 lighting channel (`qmk_rgb_matrix`)
pub const VIA_LIGHTING_CHANNEL: u8 = 3;
pub const VIA_LIGHT_BRIGHTNESS: u8 = 1;
pub const VIA_LIGHT_EFFECT: u8 = 2;
pub const VIA_LIGHT_SPEED: u8 = 3;
pub const VIA_LIGHT_COLOR: u8 = 4;

/// Zuoya firmware Fn keycode (`0x5F10`), confirmed working on BOTH V0104 and V0112.
pub const ZUOYA_KC_FN: u16 = 0x5F10;
pub const ZUOYA_KC_NONE: u16 = 0x0000;
pub const ZUOYA_KC_TRNS: u16 = 0x0001;
pub const ZUOYA_KC_BLOCKED: u16 = 0xFFFF;

/// Returns `true` for Zuoya RGB modes that are always rainbow / fixed-palette in firmware.
pub const fn is_zuoya_fixed_rainbow_mode(mode: u8) -> bool {
    matches!(mode, 4 | 11 | 12 | 18)
}

// ── Vendor Config (`0xFF1C`) Packet & Block Codec ────────────────────────────

/// Build one 64-byte Vendor Config (`0xFF1C`) output report with Report ID `0x04`
/// and 16-bit little-endian byte sum over `buf[3..64]`.
pub fn build_config_packet(cmd: u8, data: &[u8], position: u32) -> [u8; CONFIG_OUT_LEN] {
    let len = data.len().min(CONFIG_MAX_PAYLOAD);
    let mut buf = [0u8; CONFIG_OUT_LEN];
    buf[0] = CONFIG_REPORT_ID;
    buf[3] = cmd;
    buf[4] = len as u8;
    buf[5] = (position & 0xFF) as u8;
    buf[6] = ((position >> 8) & 0xFF) as u8;
    buf[7] = ((position >> 16) & 0xFF) as u8;
    buf[8..8 + len].copy_from_slice(&data[..len]);

    let sum: u16 = buf[3..]
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(b as u16));
    buf[1] = (sum & 0xFF) as u8;
    buf[2] = (sum >> 8) as u8;
    buf
}

/// Parse an input report from the `0xFF1C` Vendor Config interface.
///
/// Handles both 8-byte reports with leading Report ID `0x04` (`[0x04, ck_lo, ck_hi, cmd, d0..d3]`)
/// and 7-byte reports if an OS HID backend omits the leading Report ID.
pub fn parse_config_reply(buf: &[u8], expected_cmd: u8) -> Option<[u8; 4]> {
    if buf.len() >= 8 && buf[0] == CONFIG_REPORT_ID && buf[3] == expected_cmd {
        return Some([buf[4], buf[5], buf[6], buf[7]]);
    }
    if buf.len() >= 7 && buf[0] != CONFIG_REPORT_ID && buf[2] == expected_cmd {
        return Some([buf[3], buf[4], buf[5], buf[6]]);
    }
    None
}

/// 48-byte (V0104) or 64-byte (V0112) Zuoya flash settings block.
///
/// All undocumented bytes (LCD frame counts, frame delay, clock, firmware state tail)
/// are preserved verbatim across Read-Modify-Write cycles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZuoyaConfigBlock {
    raw: Vec<u8>,
}

impl ZuoyaConfigBlock {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != CONFIG_BASE_LEN && bytes.len() != CONFIG_EXTENDED_LEN {
            return Err(format!(
                "Zuoya config block must be 48 or 64 bytes, got {}",
                bytes.len()
            ));
        }
        Ok(Self {
            raw: bytes.to_vec(),
        })
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.raw
    }

    pub fn is_extended(&self) -> bool {
        self.raw.len() == CONFIG_EXTENDED_LEN
    }

    /// V0112 VIA protocol selector at offset `0x31` (`9` = VIA v2, `11` = VIA v3).
    pub fn protocol_selector(&self) -> Option<u8> {
        self.is_extended().then(|| self.raw[OFF_PROTOCOL_SELECTOR])
    }

    /// Repair a damaged (`!= 9 && != 11`) protocol selector on V0112 64-byte blocks
    /// back to VIA V3 (`11`) before writing, matching `GMK87Control`'s safety guard.
    pub fn repair_protocol_selector(&mut self) -> bool {
        if let Some(sel) = self.protocol_selector()
            && sel != VIA_PROTOCOL_V2 as u8
            && sel != VIA_PROTOCOL_V3 as u8
        {
            self.raw[OFF_PROTOCOL_SELECTOR] = VIA_PROTOCOL_V3 as u8;
            return true;
        }
        false
    }

    pub fn effect(&self) -> u8 {
        self.raw[OFF_EFFECT].min(ZUOYA_MAX_EFFECT)
    }

    pub fn set_effect(&mut self, effect: u8) {
        self.raw[OFF_EFFECT] = effect.min(ZUOYA_MAX_EFFECT);
    }

    pub fn brightness(&self) -> u8 {
        self.raw[OFF_BRIGHTNESS].min(ZUOYA_MAX_BRIGHTNESS)
    }

    pub fn set_brightness(&mut self, brightness: u8) {
        self.raw[OFF_BRIGHTNESS] = brightness.min(ZUOYA_MAX_BRIGHTNESS);
    }

    /// Raw firmware speed byte (`0` = fastest, `4` = slowest).
    pub fn raw_speed(&self) -> u8 {
        self.raw[OFF_SPEED].min(ZUOYA_MAX_SPEED)
    }

    /// UI/VIA speed level (`0` = slowest, `4` = fastest).
    pub fn speed_level(&self) -> u8 {
        ZUOYA_MAX_SPEED.saturating_sub(self.raw_speed())
    }

    pub fn set_speed_level(&mut self, level: u8) {
        self.raw[OFF_SPEED] = ZUOYA_MAX_SPEED.saturating_sub(level.min(ZUOYA_MAX_SPEED));
    }

    pub fn reverse_direction(&self) -> bool {
        self.raw[OFF_DIRECTION] != 0
    }

    pub fn set_reverse_direction(&mut self, rev: bool) {
        self.raw[OFF_DIRECTION] = u8::from(rev);
    }

    pub fn rainbow(&self) -> bool {
        self.raw[OFF_RAINBOW] != 0
    }

    /// Write `0xFF` for rainbow (matching V0112 firmware's own hue key) or `0x00` for fixed RGB.
    pub fn set_rainbow(&mut self, rainbow: bool) {
        if rainbow != self.rainbow() {
            self.raw[OFF_RAINBOW] = if rainbow { 0xFF } else { 0x00 };
        }
    }

    pub fn color(&self) -> (u8, u8, u8) {
        (self.raw[OFF_RED], self.raw[OFF_GREEN], self.raw[OFF_BLUE])
    }

    pub fn set_color(&mut self, (r, g, b): (u8, u8, u8)) {
        self.raw[OFF_RED] = r;
        self.raw[OFF_GREEN] = g;
        self.raw[OFF_BLUE] = b;
    }

    pub fn win_lock(&self) -> bool {
        self.raw[OFF_WIN_LOCK] != 0
    }

    pub fn set_win_lock(&mut self, locked: bool) {
        self.raw[OFF_WIN_LOCK] = u8::from(locked);
    }

    pub fn logo_mode(&self) -> u8 {
        self.raw[OFF_LOGO_MODE].min(ZUOYA_MAX_LOGO_MODE)
    }

    pub fn set_logo_mode(&mut self, mode: u8) {
        self.raw[OFF_LOGO_MODE] = mode.min(ZUOYA_MAX_LOGO_MODE);
    }

    pub fn logo_brightness(&self) -> u8 {
        self.raw[OFF_LOGO_BRIGHTNESS].min(ZUOYA_MAX_LOGO_BRIGHTNESS)
    }

    pub fn set_logo_brightness(&mut self, bri: u8) {
        self.raw[OFF_LOGO_BRIGHTNESS] = bri.min(ZUOYA_MAX_LOGO_BRIGHTNESS);
    }

    pub fn logo_rainbow(&self) -> bool {
        self.raw[OFF_LOGO_RAINBOW] != 0
    }

    pub fn set_logo_rainbow(&mut self, rainbow: bool) {
        self.raw[OFF_LOGO_RAINBOW] = u8::from(rainbow);
    }

    pub fn logo_color(&self) -> u8 {
        self.raw[OFF_LOGO_COLOR].min(8)
    }

    pub fn set_logo_color(&mut self, color: u8) {
        self.raw[OFF_LOGO_COLOR] = color.min(8);
    }

    /// Project this hardware config block into GearApp's [`KeyboardState`].
    pub fn apply_to_state(&self, kb: &mut KeyboardState, has_logo_led: bool) {
        let mode = self.effect();
        kb.rgb = KeyboardRgbState {
            mode,
            brightness: self.brightness(),
            speed: self.speed_level(),
            color: self.color(),
            dazzle: is_zuoya_fixed_rainbow_mode(mode) || self.rainbow(),
            option: u8::from(self.reverse_direction()),
        };
        kb.win_key_lock = self.win_lock();

        if !has_logo_led {
            kb.side_rgb = None;
            return;
        }

        // Map Zuoya logo/screen indicator LED onto GearApp's optional `side_rgb` controls
        // (Side RGB UI uses modes 0=Off, 1=Static, 2=Breath, 3=Neon, 4=Wave and brightness 0..=4).
        let lb = self.logo_brightness();
        let ui_bri = ((lb as u16 * 4 + 4) / 9).min(4) as u8;
        let ui_mode = if lb == 0 || self.logo_color() == 8 {
            0
        } else {
            match self.logo_mode() {
                3 => 1,     // Fixed colour -> Static
                0 | 2 => 2, // Blinking -> Breath
                1 => 3,     // Pulse rainbow -> Neon
                _ => 4,     // Fixed alt -> Wave
            }
        };
        kb.side_rgb = Some(KeyboardRgbState {
            mode: ui_mode,
            brightness: ui_bri,
            speed: 2,
            color: logo_color_index_to_rgb(self.logo_color()),
            dazzle: self.logo_rainbow(),
            option: 0,
        });
    }

    /// Encode main RGB lighting changes into this config block without touching unrelated bytes.
    pub fn apply_rgb(&mut self, rgb: KeyboardRgbState) {
        self.set_effect(rgb.mode);
        self.set_brightness(rgb.brightness);
        self.set_speed_level(rgb.speed);
        self.set_reverse_direction(rgb.option != 0);
        if is_zuoya_fixed_rainbow_mode(rgb.mode) {
            self.set_rainbow(true);
        } else {
            self.set_rainbow(rgb.dazzle);
            self.set_color(rgb.color);
        }
    }

    /// Encode GearApp `side_rgb` controls onto the Zuoya Logo indicator LED fields.
    pub fn apply_side_rgb(&mut self, side: KeyboardRgbState) {
        if side.mode == 0 {
            self.set_logo_brightness(0);
            return;
        }
        let hw_bri = if side.brightness == 0 {
            // Turning on a non-Off mode after Off (when brightness was read back as 0)
            // should restore a visible brightness rather than leaving the LED stuck off.
            ZUOYA_MAX_LOGO_BRIGHTNESS
        } else {
            ((side.brightness.min(4) as u16 * 9 + 2) / 4).clamp(1, 9) as u8
        };
        self.set_logo_brightness(hw_bri);
        if self.logo_color() == 8 {
            self.set_logo_color(5); // Default to Blue if previously Off
        }
        match side.mode {
            1 => {
                self.set_logo_mode(3);
                self.set_logo_rainbow(false);
            }
            2 => {
                self.set_logo_mode(0);
                self.set_logo_rainbow(false);
            }
            3 => {
                self.set_logo_mode(1);
                self.set_logo_rainbow(true);
            }
            _ => {
                self.set_logo_mode(4);
                self.set_logo_rainbow(true);
            }
        }
    }

    /// Reset lighting & Win-lock fields to factory defaults while preserving LCD frames,
    /// clock, and the V0112 protocol selector at `0x31`.
    pub fn reset_user_settings_to_defaults(&mut self) {
        self.set_effect(1); // Wave
        self.set_brightness(ZUOYA_MAX_BRIGHTNESS);
        self.set_speed_level(2);
        self.set_reverse_direction(false);
        self.set_rainbow(true);
        self.set_color((0x38, 0x98, 0xFF));
        self.set_win_lock(false);
        self.set_logo_mode(1);
        self.set_logo_brightness(ZUOYA_MAX_LOGO_BRIGHTNESS);
        self.set_logo_rainbow(true);
        self.set_logo_color(0);
        self.repair_protocol_selector();
    }
}

fn logo_color_index_to_rgb(idx: u8) -> (u8, u8, u8) {
    match idx {
        0 => (0xEB, 0x50, 0x40), // Red
        1 => (0xFC, 0xA9, 0x31), // Orange
        2 => (0xF5, 0xE0, 0x42), // Yellow
        3 => (0x61, 0xBB, 0x7D), // Green
        4 => (0x33, 0xBE, 0xD4), // Teal
        5 => (0x4B, 0x85, 0xF5), // Blue
        6 => (0x98, 0x61, 0xEA), // Purple
        7 => (0xFF, 0xFF, 0xFF), // White
        _ => (0x00, 0x00, 0x00), // Off
    }
}

// ── VIA Raw HID (`0xFF60`) Packet Codecs ─────────────────────────────────────

/// Wrap a VIA command payload into a 33-byte `hid_write` buffer (`[0x00, payload..]`).
pub fn build_via_packet(payload: &[u8]) -> [u8; VIA_PAYLOAD_LEN + 1] {
    let mut pkt = [0u8; VIA_PAYLOAD_LEN + 1];
    let n = payload.len().min(VIA_PAYLOAD_LEN);
    pkt[1..1 + n].copy_from_slice(&payload[..n]);
    pkt
}

/// Normalize a raw `hid_read_timeout` buffer from `0xFF60` into its 32-byte VIA reply
/// (handling both 32-byte reads without Report ID and 33-byte reads with leading `0x00`).
pub fn extract_via_reply(raw: &[u8], expected_cmd: u8) -> Result<[u8; VIA_PAYLOAD_LEN], String> {
    let slice = if raw.len() >= VIA_PAYLOAD_LEN + 1 && raw[0] == 0x00 {
        &raw[1..=VIA_PAYLOAD_LEN]
    } else if raw.len() >= VIA_PAYLOAD_LEN {
        &raw[..VIA_PAYLOAD_LEN]
    } else {
        return Err(format!("Short VIA HID reply ({} bytes)", raw.len()));
    };

    // Zuoya firmware answers unimplemented VIA commands with byte[0] = 0x01, byte[2] = 0x09.
    if expected_cmd != VIA_CMD_GET_PROTOCOL_VERSION && slice[0] == 0x01 && slice[2] == 0x09 {
        return Err(format!(
            "Zuoya firmware does not implement VIA command 0x{expected_cmd:02X}"
        ));
    }
    if slice[0] != expected_cmd {
        return Err(format!(
            "VIA command 0x{expected_cmd:02X} received reply for 0x{:02X}",
            slice[0]
        ));
    }
    let mut out = [0u8; VIA_PAYLOAD_LEN];
    out.copy_from_slice(slice);
    Ok(out)
}

pub fn parse_via_protocol_version(reply: &[u8; VIA_PAYLOAD_LEN]) -> u16 {
    u16::from_be_bytes([reply[1], reply[2]])
}

pub fn encode_via_get_keymap_chunk(offset: u16, size: u8) -> [u8; 4] {
    let [hi, lo] = offset.to_be_bytes();
    [
        VIA_CMD_GET_KEYMAP_BUFFER,
        hi,
        lo,
        size.min(VIA_KEYMAP_MAX_CHUNK as u8),
    ]
}

pub fn encode_via_set_keycode(layer: u8, row: u8, col: u8, keycode: u16) -> [u8; 6] {
    let [hi, lo] = keycode.to_be_bytes();
    [VIA_CMD_SET_KEYCODE, layer, row, col, hi, lo]
}

// ── QMK HSV <-> RGB Color Math (VIA V3 Channel 3) ────────────────────────────

/// Convert 8-bit RGB to QMK `(hue, saturation)` in `0..=255`.
pub fn rgb_to_qmk_hs((r, g, b): (u8, u8, u8)) -> (u8, u8) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;

    let mut deg = 0.0;
    if delta > 0.0 {
        deg = if (max - rf).abs() < f64::EPSILON {
            60.0 * (((gf - bf) / delta) % 6.0)
        } else if (max - gf).abs() < f64::EPSILON {
            60.0 * ((bf - rf) / delta + 2.0)
        } else {
            60.0 * ((rf - gf) / delta + 4.0)
        };
        if deg < 0.0 {
            deg += 360.0;
        }
    }
    let sat = if max == 0.0 { 0.0 } else { delta / max };
    let h = ((deg / 360.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    let s = (sat * 255.0).round().clamp(0.0, 255.0) as u8;
    (h, s)
}

/// Convert QMK `(hue, saturation)` in `0..=255` (at full value) to 8-bit RGB.
pub fn qmk_hs_to_rgb(hue: u8, sat: u8) -> (u8, u8, u8) {
    let h = (hue as f64 / 255.0) * 360.0;
    let c = sat as f64 / 255.0;
    let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
    let m = 1.0 - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

// ── QMK/VIA Keycode <-> GearApp `[u8; 4]` Codec ──────────────────────────────

/// Decode a single QMK/VIA 16-bit keycode into GearApp's canonical 4-byte keymap entry.
///
/// Supports both legacy V0104 (VIA protocol 9) and modern V0112 (VIA protocol 11+) tables.
pub fn decode_via_keycode(code: u16, via_protocol: u16) -> [u8; 4] {
    let modern = via_protocol >= VIA_PROTOCOL_V3;

    // Empty / transparent / vendor-blocked
    if matches!(code, ZUOYA_KC_NONE | ZUOYA_KC_TRNS | ZUOYA_KC_BLOCKED) {
        return [0, 0, 0, 0];
    }

    // Standard USB HID keyboard usages (`0x0004..=0x00A4` and modifiers `0x00E0..=0x00E7`)
    if (0x0004..=0x00A4).contains(&code) || (0x00E0..=0x00E7).contains(&code) {
        return [0, 0, code as u8, 0];
    }

    // QMK System & Consumer Media keys (`0x00A5..=0x00BE`)
    match code {
        0x00A5 => return [2, 0, 129, 0], // Power
        0x00A6 => return [2, 0, 130, 0], // Sleep
        0x00A7 => return [2, 0, 131, 0], // Wake
        0x00A8 => return [3, 0, 226, 0], // Mute
        0x00A9 => return [3, 0, 233, 0], // Vol +
        0x00AA => return [3, 0, 234, 0], // Vol -
        0x00AB => return [3, 0, 181, 0], // Next Track
        0x00AC => return [3, 0, 182, 0], // Prev Track
        0x00AD => return [3, 0, 183, 0], // Stop
        0x00AE => return [3, 0, 205, 0], // Play/Pause
        0x00AF => return [3, 0, 131, 1], // Media Player (387)
        0x00B1 => return [3, 0, 138, 1], // Mail (394)
        0x00B2 => return [3, 0, 146, 1], // Calculator (402)
        0x00B3 => return [3, 0, 148, 1], // My Computer (404)
        0x00B4 => return [3, 0, 33, 2],  // WWW Search (545)
        0x00B5 => return [3, 0, 35, 2],  // WWW Home (547)
        0x00B6 => return [3, 0, 36, 2],  // WWW Back (548)
        0x00B9 => return [3, 0, 39, 2],  // WWW Refresh (551)
        0x00BD => return [3, 0, 111, 0], // Brightness +
        0x00BE => return [3, 0, 112, 0], // Brightness -
        _ => {}
    }

    // Mouse buttons & scroll wheel (legacy 0xF0.. vs modern 0xCD..)
    let mouse_base: u16 = if modern { 0x00CD } else { 0x00F0 };
    if code >= mouse_base && code <= mouse_base + 15 {
        let off = code - mouse_base;
        match (modern, off) {
            (_, 4) => return [1, 0, 240, 0],                     // Mouse L
            (_, 5) => return [1, 0, 241, 0],                     // Mouse R
            (_, 6) => return [1, 0, 242, 0],                     // Mouse M
            (_, 7) => return [1, 0, 243, 0],                     // Mouse Back
            (_, 8) => return [1, 0, 244, 0],                     // Mouse Fwd
            (false, 9) | (true, 12) => return [1, 0, 245, 1],    // Wheel Up
            (false, 10) | (true, 13) => return [1, 0, 245, 255], // Wheel Down
            (false, 11) | (true, 14) => return [1, 0, 245, 0],   // Wheel Left
            (false, 12) | (true, 15) => return [1, 0, 246, 0],   // Wheel Right
            _ => {}
        }
    }

    // QMK Modifier + Basic Key combos (`0x0100..=0x1FFF`)
    if (0x0100..=0x1FFF).contains(&code) {
        let mods = ((code >> 8) & 0x0F) as u8;
        let hid = (code & 0xFF) as u8;
        if hid != 0 {
            return [0, mods, hid, 0];
        }
    }

    // Fn / Momentary Layer 1 (`0x5F10`, legacy `MO(1) = 0x5101`, modern `MO(1) = 0x5221`)
    if code == ZUOYA_KC_FN || (!modern && code == 0x5101) || (modern && code == 0x5221) {
        return [10, 1, 0, 0];
    }
    if (!modern && code == 0x5F11) || (modern && code == 0x5222) {
        return [10, 2, 0, 0];
    }

    // Zuoya built-in Fn shortcuts (RGB, wireless channels, Win Lock, Logo LED, Reset)
    if modern {
        match code {
            0x7F00 => return [11, 0, 0, 0x08],             // 2.4G
            0x7F01 => return [11, 0, 0, 0x05],             // BT 1
            0x7F02 => return [11, 0, 0, 0x06],             // BT 2
            0x7F03 => return [11, 0, 0, 0x07],             // BT 3
            0x7F04 => return [11, 0, 0, 0x01],             // Win Lock
            0x7F05 => return [12, 0x00, 0x00, 2],          // Side/Logo LED Mode
            0x7F06 => return [12, 0x02, 0x00, 2],          // Side/Logo LED Color
            0x7C00 => return [11, 0, 0, 0x04],             // Reset
            0x7820 => return [11, 0, 0, 0x0B],             // RGB Toggle (LED On/Off)
            0x7821 | 0x7822 => return [12, 0x00, 0x00, 0], // RGB Mode +/-
            0x7823 | 0x7824 => return [12, 0x02, 0x00, 0], // RGB Hue +/-
            0x7825 | 0x7826 => return [12, 0x02, 0x00, 0], // RGB Sat +/-
            0x7827 => return [12, 0x03, 0x01, 0],          // RGB Bright +
            0x7828 => return [12, 0x03, 0x02, 0],          // RGB Bright -
            0x7829 => return [12, 0x04, 0x01, 0],          // RGB Speed +
            0x782A => return [12, 0x04, 0x02, 0],          // RGB Speed -
            _ => {}
        }
    } else {
        match code {
            0x5F80 => return [11, 0, 0, 0x08],             // 2.4G
            0x5F81 => return [11, 0, 0, 0x05],             // BT 1
            0x5F82 => return [11, 0, 0, 0x06],             // BT 2
            0x5F83 => return [11, 0, 0, 0x07],             // BT 3
            0x5F84 => return [11, 0, 0, 0x01],             // Win Lock
            0x5F85 => return [3, 0, 112, 0],               // Desktop Bright -
            0x5F86 => return [3, 0, 111, 0],               // Desktop Bright +
            0x5F87 => return [12, 0x00, 0x00, 2],          // Side/Logo LED Mode
            0x5F88 => return [12, 0x02, 0x00, 2],          // Side/Logo LED Color
            0x5C00 => return [11, 0, 0, 0x04],             // Reset
            0x5CC2 => return [11, 0, 0, 0x0B],             // RGB Toggle
            0x5CC3 | 0x5CC4 => return [12, 0x00, 0x00, 0], // RGB Mode +/-
            0x5CC5 | 0x5CC6 => return [12, 0x02, 0x00, 0], // RGB Hue +/-
            0x5CC7 | 0x5CC8 => return [12, 0x02, 0x00, 0], // RGB Sat +/-
            0x5CC9 => return [12, 0x03, 0x01, 0],          // RGB Bright +
            0x5CCA => return [12, 0x03, 0x02, 0],          // RGB Bright -
            0x5CCB => return [12, 0x04, 0x01, 0],          // RGB Speed +
            0x5CCC => return [12, 0x04, 0x02, 0],          // RGB Speed -
            _ => {}
        }
    }

    // Fallback: preserve other Zuoya custom vendor keycodes (OLED page/power, scan delay) as tag 11
    let [hi, lo] = code.to_be_bytes();
    [11, 0, hi, lo]
}

/// Encode a GearApp 4-byte keymap entry into a QMK/VIA 16-bit keycode for `via_protocol`.
pub fn encode_via_keycode(entry: [u8; 4], via_protocol: u16) -> u16 {
    let modern = via_protocol >= VIA_PROTOCOL_V3;
    match entry[0] {
        0 => {
            if entry[1] == 0 && entry[2] == 0 && entry[3] == 0 {
                ZUOYA_KC_NONE
            } else if entry[1] != 0 {
                (((entry[1] & 0x0F) as u16) << 8) | (entry[2] as u16)
            } else {
                entry[2] as u16
            }
        }
        1 => {
            let base: u16 = if modern { 0x00CD } else { 0x00F0 };
            match (entry[2], entry[3]) {
                (240, _) => base + 4,
                (241, _) => base + 5,
                (242, _) => base + 6,
                (243, _) => base + 7,
                (244, _) => base + 8,
                (245, 1) => base + if modern { 12 } else { 9 },
                (245, 255) => base + if modern { 13 } else { 10 },
                (245, 0) => base + if modern { 14 } else { 11 },
                (246, 0) => base + if modern { 15 } else { 12 },
                _ => ZUOYA_KC_NONE,
            }
        }
        2 => match entry[2] {
            129 => 0x00A5, // Power
            130 => 0x00A6, // Sleep
            131 => 0x00A7, // Wake
            _ => ZUOYA_KC_NONE,
        },
        3 => match u16::from_le_bytes([entry[2], entry[3]]) {
            226 => 0x00A8, // Mute
            233 => 0x00A9, // Vol +
            234 => 0x00AA, // Vol -
            181 => 0x00AB, // Next
            182 => 0x00AC, // Prev
            183 => 0x00AD, // Stop
            205 => 0x00AE, // Play/Pause
            387 => 0x00AF, // Player
            394 => 0x00B1, // Mail
            402 => 0x00B2, // Calc
            404 => 0x00B3, // Computer
            545 => 0x00B4, // Search
            547 => 0x00B5, // Home
            548 => 0x00B6, // Back
            551 => 0x00B9, // Refresh
            111 => 0x00BD, // Bright +
            112 => 0x00BE, // Bright -
            _ => ZUOYA_KC_NONE,
        },
        // Always write `0x5F10` for Fn: confirmed working on BOTH V0104 and V0112.
        10 => {
            if entry[1] == 2 {
                if modern { 0x5222 } else { 0x5F11 }
            } else {
                ZUOYA_KC_FN
            }
        }
        11 => {
            if entry[1] == 0 && entry[2] == 0 {
                match entry[3] {
                    0x01 => {
                        if modern {
                            0x7F04
                        } else {
                            0x5F84
                        }
                    }
                    0x04 => {
                        if modern {
                            0x7C00
                        } else {
                            0x5C00
                        }
                    }
                    0x05 => {
                        if modern {
                            0x7F01
                        } else {
                            0x5F81
                        }
                    }
                    0x06 => {
                        if modern {
                            0x7F02
                        } else {
                            0x5F82
                        }
                    }
                    0x07 => {
                        if modern {
                            0x7F03
                        } else {
                            0x5F83
                        }
                    }
                    0x08 => {
                        if modern {
                            0x7F00
                        } else {
                            0x5F80
                        }
                    }
                    0x0B => {
                        if modern {
                            0x7820
                        } else {
                            0x5CC2
                        }
                    }
                    _ => ZUOYA_KC_NONE,
                }
            } else {
                u16::from_be_bytes([entry[2], entry[3]])
            }
        }
        12 => match (entry[1], entry[2], entry[3]) {
            (0x00, _, 2) => {
                if modern {
                    0x7F05
                } else {
                    0x5F87
                }
            }
            (0x02, _, 2) => {
                if modern {
                    0x7F06
                } else {
                    0x5F88
                }
            }
            (0x00, _, _) => {
                if modern {
                    0x7821
                } else {
                    0x5CC3
                }
            }
            (0x02, _, _) => {
                if modern {
                    0x7823
                } else {
                    0x5CC5
                }
            }
            (0x03, 0x01, _) => {
                if modern {
                    0x7827
                } else {
                    0x5CC9
                }
            }
            (0x03, 0x02, _) => {
                if modern {
                    0x7828
                } else {
                    0x5CCA
                }
            }
            (0x04, 0x01, _) => {
                if modern {
                    0x7829
                } else {
                    0x5CCB
                }
            }
            (0x04, 0x02, _) => {
                if modern {
                    0x782A
                } else {
                    0x5CCC
                }
            }
            _ => ZUOYA_KC_NONE,
        },
        _ => ZUOYA_KC_NONE,
    }
}

/// Decode a raw VIA keymap buffer (`>= 2 * layer_slots * 2` bytes for layers 0 and 1) into
/// GearApp's 128-slot `layer0` and `fn_layer` tables.
///
/// On Zuoya firmware, unmodified Layer-1 slots mirror Layer 0 rather than holding `KC_TRNS`
/// (`0x0001`). We normalize pass-through mirrors (`l1 == l0`) to `[0; 4]` so only genuine
/// Fn-layer overrides appear active in GearApp's Fn-layer editor.
pub fn decode_via_keymap_layers(
    buf: &[u8],
    layer_slots: usize,
    fn_slot: usize,
    via_protocol: u16,
) -> (Vec<[u8; 4]>, Vec<[u8; 4]>) {
    let mut layer0 = vec![[0u8; 4]; 128];
    let mut layer1 = vec![[0u8; 4]; 128];

    let layer_bytes = layer_slots * 2;
    let max_slots = layer_slots.min(128);
    for slot in 0..max_slots {
        let off0 = slot * 2;
        if off0 + 1 >= buf.len() {
            break;
        }
        let kc0 = u16::from_be_bytes([buf[off0], buf[off0 + 1]]);
        layer0[slot] = decode_via_keycode(kc0, via_protocol);

        let off1 = layer_bytes + slot * 2;
        if off1 + 1 < buf.len() {
            let kc1 = u16::from_be_bytes([buf[off1], buf[off1 + 1]]);
            if kc1 != kc0
                && !matches!(kc1, ZUOYA_KC_NONE | ZUOYA_KC_TRNS | ZUOYA_KC_BLOCKED)
                && slot != fn_slot
            {
                layer1[slot] = decode_via_keycode(kc1, via_protocol);
            }
        }
    }

    (layer0, layer1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::layout_gmk87::gmk87_slot;
    use crate::providers::zuoya::catalog::GMK87_SPEC;

    #[test]
    fn config_packet_checksum_and_header_match_sniffed_protocol() {
        let pkt = build_config_packet(CFG_CMD_INIT, &[], 0);
        assert_eq!(pkt[0], 0x04);
        assert_eq!(pkt[1], 0x01);
        assert_eq!(pkt[2], 0x00);
        assert_eq!(pkt[3], CFG_CMD_INIT);
        assert_eq!(pkt[4], 0);

        let payload = [0x10u8, 0x20, 0x30, 0x40];
        let pkt2 = build_config_packet(CFG_CMD_WRITE_CONFIG, &payload, 0x000138);
        assert_eq!(pkt2[0], 0x04);
        assert_eq!(pkt2[3], CFG_CMD_WRITE_CONFIG);
        assert_eq!(pkt2[4], 4);
        assert_eq!(&pkt2[5..8], &[0x38, 0x01, 0x00]);
        assert_eq!(&pkt2[8..12], &payload);
        let expected_sum: u16 = pkt2[3..].iter().map(|&b| b as u16).sum();
        assert_eq!(u16::from_le_bytes([pkt2[1], pkt2[2]]), expected_sum);
    }

    #[test]
    fn config_reply_parser_supports_report_id_and_stripped_frames() {
        let with_id = [
            0x04,
            0x00,
            0x00,
            CFG_CMD_READ_CONFIG,
            0xAA,
            0xBB,
            0xCC,
            0xDD,
        ];
        assert_eq!(
            parse_config_reply(&with_id, CFG_CMD_READ_CONFIG),
            Some([0xAA, 0xBB, 0xCC, 0xDD])
        );
        assert_eq!(parse_config_reply(&with_id, CFG_CMD_COMMIT), None);

        let stripped = [0x00, 0x00, CFG_CMD_READ_CONFIG, 0x11, 0x22, 0x33, 0x44];
        assert_eq!(
            parse_config_reply(&stripped, CFG_CMD_READ_CONFIG),
            Some([0x11, 0x22, 0x33, 0x44])
        );
    }

    #[test]
    fn config_block_v0112_repairs_damaged_protocol_selector_and_preserves_tail() {
        let mut raw = [0u8; 64];
        raw[OFF_EFFECT] = 6; // Static
        raw[OFF_BRIGHTNESS] = 9;
        raw[OFF_SPEED] = 1; // UI speed = 4 - 1 = 3
        raw[OFF_RAINBOW] = 0;
        raw[OFF_RED] = 0x12;
        raw[OFF_GREEN] = 0x34;
        raw[OFF_BLUE] = 0x56;
        raw[OFF_WIN_LOCK] = 1;
        raw[0x30] = 0xFE;
        raw[0x31] = 0xFF; // Damaged by a 48-byte writer
        raw[0x32] = 0xA5;

        let mut cfg = ZuoyaConfigBlock::from_bytes(&raw).unwrap();
        assert!(cfg.is_extended());
        assert_eq!(cfg.effect(), 6);
        assert_eq!(cfg.brightness(), 9);
        assert_eq!(cfg.speed_level(), 3);
        assert_eq!(cfg.color(), (0x12, 0x34, 0x56));
        assert!(cfg.win_lock());

        assert!(cfg.repair_protocol_selector());
        assert_eq!(cfg.protocol_selector(), Some(11));
        assert!(!cfg.repair_protocol_selector());

        // Tail bytes outside 0x31 stay untouched
        assert_eq!(cfg.as_bytes()[0x30], 0xFE);
        assert_eq!(cfg.as_bytes()[0x32], 0xA5);

        // Rainbow toggle writes 0xFF
        cfg.set_rainbow(true);
        assert_eq!(cfg.as_bytes()[OFF_RAINBOW], 0xFF);
        cfg.set_rainbow(false);
        assert_eq!(cfg.as_bytes()[OFF_RAINBOW], 0x00);
    }

    #[test]
    fn via_reply_rejects_unimplemented_firmware_stub() {
        let mut stub = [0u8; 32];
        stub[0] = 0x01;
        stub[2] = 0x09;
        // Command 0x01 (GetProtocolVersion) accepts 01 00 09 as valid protocol v9!
        let ok = extract_via_reply(&stub, VIA_CMD_GET_PROTOCOL_VERSION).unwrap();
        assert_eq!(parse_via_protocol_version(&ok), 9);

        // Any other command receiving 01 ?? 09 must be treated as unimplemented!
        assert!(extract_via_reply(&stub, VIA_CMD_CUSTOM_GET).is_err());
    }

    #[test]
    fn qmk_rgb_hs_roundtrips_primaries_and_hue_wheel() {
        assert_eq!(rgb_to_qmk_hs((255, 0, 0)), (0, 255));
        assert_eq!(rgb_to_qmk_hs((0, 255, 0)), (85, 255));
        assert_eq!(rgb_to_qmk_hs((0, 0, 255)), (170, 255));
        assert_eq!(rgb_to_qmk_hs((255, 255, 255)), (0, 0));
        assert_eq!(rgb_to_qmk_hs((0, 0, 0)), (0, 0));

        for hue in (0u8..=250).step_by(5) {
            let rgb = qmk_hs_to_rgb(hue, 255);
            let (h2, s2) = rgb_to_qmk_hs(rgb);
            let diff = hue.abs_diff(h2).min(255 - hue.abs_diff(h2));
            assert!(diff <= 1, "hue {hue} roundtripped to {h2}");
            assert_eq!(s2, 255);
        }
    }

    #[test]
    fn via_keycode_codec_handles_both_v0104_and_v0112() {
        // Basic key, modifier combo, media, Fn
        assert_eq!(decode_via_keycode(0x0004, 9), [0, 0, 4, 0]); // A
        assert_eq!(encode_via_keycode([0, 0, 4, 0], 11), 0x0004);
        assert_eq!(decode_via_keycode(0x0106, 11), [0, 1, 6, 0]); // Ctrl+C
        assert_eq!(encode_via_keycode([0, 1, 6, 0], 11), 0x0106);
        assert_eq!(decode_via_keycode(0x00A8, 9), [3, 0, 226, 0]); // Mute
        assert_eq!(encode_via_keycode([3, 0, 226, 0], 9), 0x00A8);

        // Fn key decodes both 0x5F10 and V0112 MO(1)=0x5221, always encodes to working 0x5F10
        assert_eq!(decode_via_keycode(0x5F10, 9), [10, 1, 0, 0]);
        assert_eq!(decode_via_keycode(0x5221, 11), [10, 1, 0, 0]);
        assert_eq!(encode_via_keycode([10, 1, 0, 0], 11), 0x5F10);

        // Vendor shortcuts across V0104 (proto 9) vs V0112 (proto 11)
        assert_eq!(decode_via_keycode(0x5F80, 9), [11, 0, 0, 0x08]); // 2.4G
        assert_eq!(decode_via_keycode(0x7F00, 11), [11, 0, 0, 0x08]); // 2.4G
        assert_eq!(decode_via_keycode(0x5CC2, 9), [11, 0, 0, 0x0B]); // RGB Toggle
        assert_eq!(decode_via_keycode(0x7820, 11), [11, 0, 0, 0x0B]); // RGB Toggle
        assert_eq!(decode_via_keycode(0x5C00, 9), [11, 0, 0, 0x04]); // Reset
        assert_eq!(decode_via_keycode(0x7C00, 11), [11, 0, 0, 0x04]); // Reset

        // Mouse buttons differ between V0104 (0xF4..) and V0112 (0xD1..)
        assert_eq!(decode_via_keycode(0x00F4, 9), [1, 0, 240, 0]);
        assert_eq!(decode_via_keycode(0x00D1, 11), [1, 0, 240, 0]);
        assert_eq!(encode_via_keycode([1, 0, 240, 0], 9), 0x00F4);
        assert_eq!(encode_via_keycode([1, 0, 240, 0], 11), 0x00D1);
    }

    #[test]
    fn keymap_layer_decoder_filters_passthrough_mirrors_on_layer1() {
        let layer_bytes = GMK87_SPEC.layer_bytes();
        let mut buf = vec![0u8; layer_bytes * 2];
        // Put A (0x0004) on slot 46 in both Layer 0 and Layer 1 (GMK87 pass-through mirror)
        let slot_a = gmk87_slot(3, 1) as usize;
        buf[slot_a * 2..slot_a * 2 + 2].copy_from_slice(&0x0004u16.to_be_bytes());
        buf[layer_bytes + slot_a * 2..layer_bytes + slot_a * 2 + 2]
            .copy_from_slice(&0x0004u16.to_be_bytes());

        // Put R (0x0015) on L0 and 2.4G (0x7F00) on L1
        let slot_r = gmk87_slot(2, 4) as usize;
        buf[slot_r * 2..slot_r * 2 + 2].copy_from_slice(&0x0015u16.to_be_bytes());
        buf[layer_bytes + slot_r * 2..layer_bytes + slot_r * 2 + 2]
            .copy_from_slice(&0x7F00u16.to_be_bytes());

        let (l0, l1) = decode_via_keymap_layers(
            &buf,
            GMK87_SPEC.layer_slots(),
            GMK87_SPEC.fn_slot as usize,
            11,
        );
        assert_eq!(l0[slot_a], [0, 0, 4, 0]);
        assert_eq!(l1[slot_a], [0, 0, 0, 0]); // pass-through filtered!
        assert_eq!(l0[slot_r], [0, 0, 21, 0]);
        assert_eq!(l1[slot_r], [11, 0, 0, 0x08]); // 2.4G preserved!
    }

    #[test]
    fn side_rgb_off_then_static_recovers_non_zero_brightness() {
        let mut cfg = ZuoyaConfigBlock::from_bytes(&[0u8; 64]).unwrap();
        cfg.set_logo_color(8); // Previously Off
        cfg.apply_side_rgb(KeyboardRgbState {
            mode: 0,
            brightness: 4,
            speed: 2,
            color: (0x4B, 0x85, 0xF5),
            dazzle: false,
            option: 0,
        });
        assert_eq!(cfg.logo_brightness(), 0);

        // Selecting Static while UI brightness was still 0 must turn the Logo LED back on.
        cfg.apply_side_rgb(KeyboardRgbState {
            mode: 1,
            brightness: 0,
            speed: 2,
            color: (0x4B, 0x85, 0xF5),
            dazzle: false,
            option: 0,
        });
        assert_eq!(cfg.logo_brightness(), ZUOYA_MAX_LOGO_BRIGHTNESS);
        assert_eq!(cfg.logo_mode(), 3);
        assert_ne!(cfg.logo_color(), 8);
    }
}
