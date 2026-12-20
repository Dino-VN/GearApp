//! Keyboard UI layout geometry, millimeter formatting, HID usage labels, and remap tables.
//!
//! Pure physical matrix definitions (`KeyCapDef`, `*_ROWS`, `layout_rows`, `layout_slots`,
//! `cap_for_slot`, `default_entry`, `default_slot_entry`, etc.) live in `crate::device::layout`
//! and are re-exported here so callers have one cohesive UI layout surface without duplicating
//! any matrix tables.

#[allow(unused_imports)]
pub use crate::device::layout::*;

/// Format a travel value stored in `0.01 mm` units with two decimal places (e.g. `"2.00 mm"`).
pub fn format_mm(um10: u16) -> String {
    format!("{}.{:02} mm", um10 / 100, um10 % 100)
}

/// Format a travel value stored in `0.01 mm` units compactly without units (e.g. `"2.0"` or `"0.25"`).
pub fn format_mm_compact(um10: u16) -> String {
    if um10.is_multiple_of(10) {
        format!("{}.{}", um10 / 100, (um10 % 100) / 10)
    } else {
        format!("{}.{:02}", um10 / 100, um10 % 100)
    }
}

/// Media remap targets (`(label, 4-byte RongYuan keymap entry)`).
pub const KB_REMAP_MEDIA: &[(&str, [u8; 4])] = &[
    ("Play/Pause", [3, 0, 205, 0]),
    ("Next", [3, 0, 181, 0]),
    ("Prev", [3, 0, 182, 0]),
    ("Vol +", [3, 0, 233, 0]),
    ("Vol −", [3, 0, 234, 0]),
    ("Mute", [3, 0, 226, 0]),
];

/// Mouse button & scroll matrix entries verified against Akko Cloud Driver (`to` table).
pub const KB_REMAP_MOUSE: &[(&str, [u8; 4])] = &[
    ("Mouse L", [1, 0, 240, 0]),
    ("Mouse R", [1, 0, 241, 0]),
    ("Mouse M", [1, 0, 242, 0]),
    ("Mouse Back", [1, 0, 243, 0]),
    ("Mouse Fwd", [1, 0, 244, 0]),
    ("Scroll ↑", [1, 0, 245, 1]),
    ("Scroll ↓", [1, 0, 245, 255]),
];

/// System / Function / Brightness / Search entries verified against Akko Cloud Driver (`Dx` table).
pub const KB_REMAP_SYSTEM: &[(&str, [u8; 4])] = &[
    ("Bright +", [3, 0, 111, 0]),
    ("Bright −", [3, 0, 112, 0]),
    ("Search", [3, 0, 33, 2]),
    ("Home", [3, 0, 35, 2]),
    ("Calc", [3, 0, 146, 1]),
    ("Computer", [3, 0, 148, 1]),
    ("Mail", [3, 0, 138, 1]),
    ("Sleep", [2, 0, 130, 0]),
    ("Fn", [10, 1, 0, 0]),
];

pub fn hid_usage_label(code: u8) -> &'static str {
    match code {
        4 => "A",
        5 => "B",
        6 => "C",
        7 => "D",
        8 => "E",
        9 => "F",
        10 => "G",
        11 => "H",
        12 => "I",
        13 => "J",
        14 => "K",
        15 => "L",
        16 => "M",
        17 => "N",
        18 => "O",
        19 => "P",
        20 => "Q",
        21 => "R",
        22 => "S",
        23 => "T",
        24 => "U",
        25 => "V",
        26 => "W",
        27 => "X",
        28 => "Y",
        29 => "Z",
        30 => "1",
        31 => "2",
        32 => "3",
        33 => "4",
        34 => "5",
        35 => "6",
        36 => "7",
        37 => "8",
        38 => "9",
        39 => "0",
        40 => "Enter",
        41 => "Esc",
        42 => "Bksp",
        43 => "Tab",
        44 => "Space",
        45 => "-",
        46 => "=",
        47 => "[",
        48 => "]",
        49 => "\\",
        51 => ";",
        52 => "'",
        53 => "`",
        54 => ",",
        55 => ".",
        56 => "/",
        57 => "Caps",
        58 => "F1",
        59 => "F2",
        60 => "F3",
        61 => "F4",
        62 => "F5",
        63 => "F6",
        64 => "F7",
        65 => "F8",
        66 => "F9",
        67 => "F10",
        68 => "F11",
        69 => "F12",
        70 => "PrtSc",
        71 => "ScrLk",
        72 => "Pause",
        73 => "Ins",
        74 => "Home",
        75 => "PgUp",
        76 => "Del",
        77 => "End",
        78 => "PgDn",
        79 => "→",
        80 => "←",
        81 => "↓",
        82 => "↑",
        83 => "NumLock",
        84 => "Num/",
        85 => "Num*",
        86 => "Num-",
        87 => "Num+",
        88 => "Num↵",
        89 => "Num1",
        90 => "Num2",
        91 => "Num3",
        92 => "Num4",
        93 => "Num5",
        94 => "Num6",
        95 => "Num7",
        96 => "Num8",
        97 => "Num9",
        98 => "Num0",
        99 => "Num.",
        101 => "Menu",
        224 => "LCtrl",
        225 => "LShift",
        226 => "LAlt",
        227 => "Win",
        228 => "RCtrl",
        229 => "RShift",
        230 => "RAlt",
        _ => "?",
    }
}

/// True when `entry` is a firmware built-in Sinowealth Fn shortcut (`0x07` tag 11 or `0x08` tag 12).
pub fn is_builtin_fn_entry(entry: [u8; 4]) -> bool {
    matches!(entry[0], 11 | 12)
}

pub fn keymap_entry_label(entry: [u8; 4], disabled_label: &str) -> String {
    match entry[0] {
        0 => {
            if entry[1] == 0 && entry[2] == 0 && entry[3] == 0 {
                disabled_label.to_string()
            } else {
                let mut parts = Vec::new();
                let m = entry[1];
                if (m & 0x01) != 0 {
                    parts.push("Ctrl");
                }
                if (m & 0x02) != 0 {
                    parts.push("Shift");
                }
                if (m & 0x04) != 0 {
                    parts.push("Alt");
                }
                if (m & 0x08) != 0 {
                    parts.push("Win");
                }
                if entry[2] != 0 {
                    parts.push(hid_usage_label(entry[2]));
                }
                if parts.is_empty() {
                    disabled_label.to_string()
                } else {
                    parts.join("+")
                }
            }
        }
        1 => match (entry[2], entry[3]) {
            (240, _) => "Mouse L".into(),
            (241, _) => "Mouse R".into(),
            (242, _) => "Mouse M".into(),
            (243, _) => "Mouse Back".into(),
            (244, _) => "Mouse Fwd".into(),
            (245, 1) => "Scroll ↑".into(),
            (245, 255) => "Scroll ↓".into(),
            (245, 0) => "Scroll ←".into(),
            (246, 0) => "Scroll →".into(),
            _ => "Mouse".into(),
        },
        2 => match entry[2] {
            129 => "Power".into(),
            130 => "Sleep".into(),
            131 => "Wake".into(),
            _ => "System".into(),
        },
        3 => match u16::from_le_bytes([entry[2], entry[3]]) {
            205 => "Play/Pause".into(),
            183 => "Stop".into(),
            181 => "Next".into(),
            182 => "Prev".into(),
            233 => "Vol +".into(),
            234 => "Vol −".into(),
            226 => "Mute".into(),
            111 => "Bright +".into(),
            112 => "Bright −".into(),
            387 => "Player".into(),
            402 => "Calc".into(),
            394 => "Mail".into(),
            404 => "Computer".into(),
            545 => "Search".into(),
            547 => "Home".into(),
            548 => "Back".into(),
            551 => "Refresh".into(),
            _ => "Media".into(),
        },
        10 => {
            if entry[1] == 2 {
                "Fn2".into()
            } else {
                "Fn".into()
            }
        }
        11 => match entry[3] {
            0x01 if entry[1] == 0 && entry[2] == 0 => "Win Lock".into(),
            0x04 if entry[1] == 0 && entry[2] == 0 => "Reset".into(),
            0x05 if entry[1] == 0 && entry[2] == 0 => "BT 1".into(),
            0x06 if entry[1] == 0 && entry[2] == 0 => "BT 2".into(),
            0x07 if entry[1] == 0 && entry[2] == 0 => "BT 3".into(),
            0x08 if entry[1] == 0 && entry[2] == 0 => "2.4G".into(),
            0x0B | 0x26 if entry[1] == 0 && entry[2] == 0 => "LED On/Off".into(),
            0x0C | 0x2E if entry[1] == 0 && entry[2] == 0 => "LED Status".into(),
            0x0E | 0x18 | 0x20 if entry[1] == 0 && entry[2] == 0 => "Win Mode".into(),
            0x0F | 0x1A | 0x21 if entry[1] == 0 && entry[2] == 0 => "Mac Mode".into(),
            0x11 | 0x27 | 0x30 if entry[1] == 0 && entry[2] == 0 => "Battery".into(),
            0x16 | 0x19 | 0x22 if entry[1] == 0 && entry[2] == 0 => "Android".into(),
            0x1B | 0x23 if entry[1] == 0 && entry[2] == 0 => "iOS".into(),
            0x1D if entry[1] == 0 && entry[2] == 0 => "Knob FX".into(),
            _ => {
                if entry[1] != 0 || entry[2] != 0 {
                    format!("Fn {:02X}{:02X}", entry[2], entry[3])
                } else {
                    format!("Fn {:02X}", entry[3])
                }
            }
        },
        12 => {
            if entry[1] == 0xFF {
                "Reset".into()
            } else {
                let z = match entry[3] {
                    1 => "Strip ",
                    2 => "Side ",
                    _ => "",
                };
                match (entry[1], entry[2]) {
                    (0x00, _) => format!("{z}LED Mode"),
                    (0x02, _) => format!("{z}LED Color"),
                    (0x03, 0x01) => format!("{z}LED +"),
                    (0x03, 0x02) => format!("{z}LED −"),
                    (0x03, _) => format!("{z}LED Bri"),
                    (0x04, 0x01) => format!("{z}Spd +"),
                    (0x04, 0x02) => format!("{z}Spd −"),
                    (0x04, _) => format!("{z}Spd"),
                    _ => format!("LED {:02X}", entry[1]),
                }
            }
        }
        // Akko/RongYuan uses tag 0x0E for the firmware-owned keyboard
        // controls exposed on the Fn layer. These entries are valid bindings,
        // but older GearApp builds fell through to the generic `0x0E` text.
        // Keep the raw selector visible when a newer firmware adds a control.
        // The 0x0E sub-selector is firmware/model-specific, so do not invent a
        // name for an unknown byte combination.
        0x0E if entry[1..].iter().all(|byte| *byte == 0) => "Keyboard Fn".into(),
        0x0E => format!(
            "Keyboard Fn {:02X}{:02X}{:02X}",
            entry[1], entry[2], entry[3]
        ),
        9 => match entry[1] {
            1 => format!("Macro {} (Tgl)", entry[2] + 1),
            2 => format!("Macro {} (Hold)", entry[2] + 1),
            _ => format!("Macro {}", entry[2] + 1),
        },
        _ => format!("0x{:02X}", entry[0]),
    }
}

/// Remap targets for category `0 = Letters & Numbers`, `1 = Navigation & Edit`,
/// `2 = F1–F12`, `3 = Media & System`, `4 = Mouse`.
pub fn remap_options(cat: usize) -> Vec<(&'static str, [u8; 4])> {
    let std_key = |c: u8| (hid_usage_label(c), [0u8, 0, c, 0]);
    match cat {
        0 => (4u8..=39)
            .chain([45u8, 46, 47, 48, 49, 51, 52, 53, 54, 55, 56])
            .map(std_key)
            .collect(),
        1 => {
            let mut v: Vec<(&'static str, [u8; 4])> = [
                41u8, 43, 57, 44, 40, 42, 76, 73, 74, 77, 75, 78, 82, 81, 80, 79, 224, 225, 226,
                227, 228, 229, 230, 101,
            ]
            .into_iter()
            .map(std_key)
            .collect();
            v.push(("Fn", [10, 1, 0, 0]));
            v
        }
        2 => (58u8..=73).map(std_key).collect(),
        3 => {
            let mut v = KB_REMAP_MEDIA.to_vec();
            v.extend_from_slice(KB_REMAP_SYSTEM);
            v
        }
        4 => KB_REMAP_MOUSE.to_vec(),
        _ => KB_REMAP_MEDIA.to_vec(),
    }
}

// ── Layout geometry ──────────────────────────────────────────────────────────

/// Widest row as `(sum of key widths in U, sum of cluster gaps in U)`.
pub fn layout_units(rows: &[&[KeyCapDef]]) -> (f32, f32) {
    rows.iter()
        .map(|r| {
            (
                r.iter().map(|k| k.width_u).sum::<f32>(),
                r.iter().map(|k| k.gap_before_u).sum::<f32>(),
            )
        })
        .fold(
            (0.0, 0.0),
            |acc, v| if v.0 + v.1 > acc.0 + acc.1 { v } else { acc },
        )
}

#[derive(Clone, Copy, Debug)]
pub struct BoardMetrics {
    pub unit: f32,
    pub gap: f32,
    pub key_h: f32,
    pub board_w: f32,
}

/// Solve the 1U size so the widest row spans exactly `target_w` pixels.
pub fn board_metrics(
    rows: &[&[KeyCapDef]],
    target_w: f32,
    gap: f32,
    key_ratio: f32,
) -> BoardMetrics {
    let (u, g) = layout_units(rows);
    let unit = ((target_w + gap - u * gap) / (u + g).max(1.0)).max(6.0);
    let board_w = u * (unit + gap) - gap + g * unit;
    BoardMetrics {
        unit,
        gap,
        key_h: unit * key_ratio,
        board_w,
    }
}

pub fn key_width(cap: &KeyCapDef, m: &BoardMetrics) -> f32 {
    cap.width_u * m.unit + (cap.width_u - 1.0).max(0.0) * m.gap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_entry_label_decodes_fn_and_sinowealth_builtins() {
        assert_eq!(keymap_entry_label([10, 1, 0, 0], "Off"), "Fn");
        assert_eq!(keymap_entry_label([10, 2, 0, 0], "Off"), "Fn2");
        assert!(!is_builtin_fn_entry([10, 1, 0, 0]));

        assert!(is_builtin_fn_entry([11, 0, 0, 0x01]));
        assert_eq!(keymap_entry_label([11, 0, 0, 0x01], "Off"), "Win Lock");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x04], "Off"), "Reset");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x05], "Off"), "BT 1");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x08], "Off"), "2.4G");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x26], "Off"), "LED On/Off");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x2E], "Off"), "LED Status");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x20], "Off"), "Win Mode");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x21], "Off"), "Mac Mode");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x30], "Off"), "Battery");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x22], "Off"), "Android");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x23], "Off"), "iOS");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x1D], "Off"), "Knob FX");
        assert_eq!(keymap_entry_label([11, 0, 0, 0x0A], "Off"), "Fn 0A");
        assert_eq!(keymap_entry_label([11, 0, 0x12, 0x34], "Off"), "Fn 1234");

        assert!(is_builtin_fn_entry([12, 0xFF, 0, 0]));
        assert_eq!(keymap_entry_label([12, 0xFF, 0, 0], "Off"), "Reset");
        assert_eq!(keymap_entry_label([12, 0x00, 0, 0], "Off"), "LED Mode");
        assert_eq!(keymap_entry_label([12, 0x02, 0, 1], "Off"), "Strip LED Color");
        assert_eq!(keymap_entry_label([12, 0x03, 0x01, 0], "Off"), "LED +");
        assert_eq!(keymap_entry_label([12, 0x03, 0x02, 1], "Off"), "Strip LED −");
        assert_eq!(keymap_entry_label([12, 0x03, 0x00, 2], "Off"), "Side LED Bri");
        assert_eq!(keymap_entry_label([12, 0x04, 0x01, 0], "Off"), "Spd +");
        assert_eq!(keymap_entry_label([12, 0x04, 0x02, 2], "Off"), "Side Spd −");
        assert_eq!(keymap_entry_label([12, 0x04, 0x00, 1], "Off"), "Strip Spd");
        assert_eq!(keymap_entry_label([12, 0x09, 0x00, 0], "Off"), "LED 09");
        assert_eq!(keymap_entry_label([0x0E, 0, 0, 0], "Off"), "Keyboard Fn");
        assert_eq!(
            keymap_entry_label([0x0E, 0x01, 0, 0], "Off"),
            "Keyboard Fn 010000"
        );
    }
}
