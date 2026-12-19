//! Pure Royal Kludge (`CDevRKKB::WriteDevice`) wire codecs.
//!
//! Zero HID I/O, zero filesystem, zero UI imports: splits logical payloads into
//! 65-byte `0x0A` Feature Reports and encodes lighting, per-key LED, and
//! base/Fn keymap frames.

use crate::device::KeyboardRgbState;

pub const RK_REPORT_ID: u8 = 0x0A;
pub const RK_CHUNK_SIZE: usize = 62;
pub const RK_REPORT_LEN: usize = 65;

/// Split a logical Royal Kludge payload into 65-byte `0x0A` Feature Reports.
pub fn chunk_rk_payload(payload: &[u8]) -> Vec<[u8; RK_REPORT_LEN]> {
    let total = payload.len().div_ceil(RK_CHUNK_SIZE).max(1);
    let mut out = Vec::with_capacity(total);
    for idx in 0..total {
        let mut pkt = [0u8; RK_REPORT_LEN];
        pkt[0] = RK_REPORT_ID;
        pkt[1] = total as u8;
        pkt[2] = (idx + 1) as u8;
        let start = idx * RK_CHUNK_SIZE;
        if start < payload.len() {
            let end = (start + RK_CHUNK_SIZE).min(payload.len());
            let chunk = &payload[start..end];
            pkt[3..3 + chunk.len()].copy_from_slice(chunk);
        }
        out.push(pkt);
    }
    out
}

/// Encode `0x02 0x29` lighting & sleep payload (60 bytes -> 1 Feature Report).
pub fn encode_rk_lighting_payload(
    rgb: KeyboardRgbState,
    sleep_code: u8,
    rgb_capable: bool,
) -> [u8; 60] {
    let mut buf = [0u8; 60];
    buf[0] = 0x02;
    buf[1] = 0x29;
    let off = rgb.mode == 0 || rgb.brightness == 0;
    buf[2] = if off { 17 } else { rgb.mode.clamp(1, 21) };
    buf[3] = 0x01;
    buf[4] = rgb.speed.clamp(1, 5);
    buf[5] = if off { 0 } else { rgb.brightness.min(5) };
    if rgb_capable {
        buf[6] = rgb.color.0;
        buf[7] = rgb.color.1;
        buf[8] = rgb.color.2;
        buf[9] = u8::from(rgb.dazzle);
    } else {
        // Single-color LED boards (258A:0057) ignore RGB tint; send white + rainbow=0.
        buf[6] = 0xFF;
        buf[7] = 0xFF;
        buf[8] = 0xFF;
        buf[9] = 0x00;
    }
    buf[10] = sleep_code.clamp(1, 5);
    buf
}

/// Encode `0x03 0x7E 0x01` per-key custom lighting payload (381 bytes -> 7 Feature Reports).
pub fn encode_rk_per_key_payload(per_key_rgb: &[(u8, u8, u8)], rgb_capable: bool) -> [u8; 381] {
    let mut buf = [0u8; 381];
    buf[0] = 0x03;
    buf[1] = 0x7E;
    buf[2] = 0x01;
    for idx in 0..126 {
        let (r, g, b) = per_key_rgb.get(idx).copied().unwrap_or((0, 0, 0));
        let off = 3 + idx * 3;
        if rgb_capable {
            buf[off] = r;
            buf[off + 1] = g;
            buf[off + 2] = b;
        } else if (r | g | b) != 0 {
            buf[off] = 0xFF;
            buf[off + 1] = 0xFF;
            buf[off + 2] = 0xFF;
        }
    }
    buf
}

/// Convert a GearApp internal 4-byte keymap entry into Royal Kludge wire format.
pub fn encode_rk_keymap_entry(entry: [u8; 4]) -> [u8; 4] {
    match entry[0] {
        // Standard HID key or modifier+key combo (including modifiers 0xE0..=0xE7 in entry[2]).
        0 => [0x00, entry[1], entry[2], 0x00],
        // Fn layer shift key (verified from keylume PROTOCOL.md).
        10 => [0x00, 0x00, 0xB0, 0x00],
        // Consumer/Media control: GearApp stores LE [3, 0, lo, hi]; RK84 expects [0x01, 0x00, hi, lo].
        3 => [0x01, 0x00, entry[3], entry[2]],
        // System power/sleep control.
        2 => [0x02, 0x00, 0x00, entry[2]],
        // Mouse/macro/unknown entries are cleared to disabled rather than sending garbage.
        _ => [0x00, 0x00, 0x00, 0x00],
    }
}

/// Encode `0x01 0xF8` (base layer) or `0x10 0xF8` (Fn layer) 505-byte keymap payload (9 reports).
pub fn encode_rk_keymap_payload(is_fn: bool, table: &[[u8; 4]]) -> [u8; 505] {
    let mut buf = [0u8; 505];
    buf[0] = if is_fn { 0x10 } else { 0x01 };
    buf[1] = 0xF8;
    for slot in 0..126 {
        let entry = table.get(slot).copied().unwrap_or([0; 4]);
        let wire = encode_rk_keymap_entry(entry);
        let off = 2 + slot * 4;
        let len = (505 - off).min(4);
        buf[off..off + len].copy_from_slice(&wire[..len]);
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::layout::layout_slots;
    use crate::providers::royalkludge::default_rk84_state;

    #[test]
    fn rk_packet_chunking_matches_vendor_framing() {
        let light = [0xAAu8; 60];
        let pkts = chunk_rk_payload(&light);
        assert_eq!(pkts.len(), 1);
        assert_eq!(pkts[0][0], 0x0A);
        assert_eq!(pkts[0][1], 1);
        assert_eq!(pkts[0][2], 1);
        assert_eq!(&pkts[0][3..63], &light);
        assert_eq!(&pkts[0][63..65], &[0, 0]);

        let per_key = [0x11u8; 381];
        let pkts7 = chunk_rk_payload(&per_key);
        assert_eq!(pkts7.len(), 7);
        for (i, p) in pkts7.iter().enumerate() {
            assert_eq!(p[0], 0x0A);
            assert_eq!(p[1], 7);
            assert_eq!(p[2], (i + 1) as u8);
        }

        let keymap = [0x22u8; 505];
        let pkts9 = chunk_rk_payload(&keymap);
        assert_eq!(pkts9.len(), 9);
        assert_eq!(pkts9[8][2], 9);
    }

    #[test]
    fn rk_lighting_payload_encodes_rgb_single_and_off() {
        let rgb = KeyboardRgbState {
            mode: 17,
            brightness: 5,
            speed: 3,
            color: (0xFF, 0x40, 0x10),
            dazzle: true,
            option: 0,
        };
        let p_rgb = encode_rk_lighting_payload(rgb, 2, true);
        assert_eq!(
            &p_rgb[0..11],
            &[0x02, 0x29, 17, 0x01, 3, 5, 0xFF, 0x40, 0x10, 1, 2]
        );

        let p_single = encode_rk_lighting_payload(rgb, 4, false);
        assert_eq!(
            &p_single[0..11],
            &[0x02, 0x29, 17, 0x01, 3, 5, 0xFF, 0xFF, 0xFF, 0, 4]
        );

        let mut off_rgb = rgb;
        off_rgb.mode = 0;
        let p_off = encode_rk_lighting_payload(off_rgb, 5, false);
        assert_eq!(p_off[2], 17);
        assert_eq!(p_off[5], 0);
        assert_eq!(p_off[10], 5);
    }

    #[test]
    fn rk_per_key_payload_enforces_binary_on_single_led() {
        let mut table = vec![(0, 0, 0); 128];
        table[0] = (12, 34, 56);
        table[14] = (0, 0, 0);
        let p_rgb = encode_rk_per_key_payload(&table, true);
        assert_eq!(&p_rgb[0..6], &[0x03, 0x7E, 0x01, 12, 34, 56]);

        let p_single = encode_rk_per_key_payload(&table, false);
        assert_eq!(&p_single[0..6], &[0x03, 0x7E, 0x01, 0xFF, 0xFF, 0xFF]);
        assert_eq!(&p_single[3 + 14 * 3..3 + 14 * 3 + 3], &[0, 0, 0]);
    }

    #[test]
    fn rk_keymap_payload_preserves_fn_and_media_codes() {
        let kb = default_rk84_state(0x00C8);
        assert!(kb.supports_rgb_color);
        assert!(kb.supports_keymap);
        assert!(!kb.has_hall_effect);
        assert_eq!(kb.keymap[59], [10, 1, 0, 0]); // Fn key

        let mut table = kb.keymap.clone();
        table[0] = [3, 0, 0xE9, 0x00]; // Vol+ (Consumer 0x00E9)
        let payload = encode_rk_keymap_payload(false, &table);
        assert_eq!(&payload[0..2], &[0x01, 0xF8]);
        // Slot 0 = Vol+ -> [0x01, 0x00, 0x00, 0xE9]
        assert_eq!(&payload[2..6], &[0x01, 0x00, 0x00, 0xE9]);
        // Slot 59 = Fn -> [0x00, 0x00, 0xB0, 0x00]
        assert_eq!(
            &payload[2 + 59 * 4..2 + 59 * 4 + 4],
            &[0x00, 0x00, 0xB0, 0x00]
        );
        // Slot 4 = LShift (0xE1) -> [0x00, 0x00, 0xE1, 0x00]
        assert_eq!(
            &payload[2 + 4 * 4..2 + 4 * 4 + 4],
            &[0x00, 0x00, 0xE1, 0x00]
        );

        let fn_payload = encode_rk_keymap_payload(true, &kb.fn_keymap);
        assert_eq!(&fn_payload[0..2], &[0x10, 0xF8]);
    }

    #[test]
    fn rk84_single_gates_rgb_and_keymap_and_uses_57_arrow_indices() {
        let kb = default_rk84_state(0x0057);
        assert!(!kb.has_hall_effect);
        assert!(!kb.supports_rgb_color);
        assert!(!kb.supports_keymap);
        assert!(kb.rk_single_matrix);
        assert_eq!(kb.keymap[82], [0, 0, 82, 0]); // Up
        assert_eq!(kb.keymap[71], [0, 0, 80, 0]); // Left
        assert_eq!(kb.keymap[83], [0, 0, 81, 0]); // Down
        assert_eq!(kb.keymap[95], [0, 0, 79, 0]); // Right
        assert_eq!(layout_slots(&kb).len(), 84);
    }
}
