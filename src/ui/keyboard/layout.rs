//! Keyboard UI layout geometry, millimeter formatting, HID usage labels, and remap tables.
//!
//! Pure physical matrix definitions (`KeyCapDef`, `*_ROWS`, `layout_rows`, `layout_slots`,
//! `cap_for_slot`, `default_entry`, `default_slot_entry`, etc.) live in `crate::device::layout`
//! and are re-exported here so callers have one cohesive UI layout surface without duplicating
//! any matrix tables.

#[allow(unused_imports)]
pub use crate::device::layout::*;

use crate::device::KeyboardProtocol;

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
        104 => "F13",
        105 => "F14",
        106 => "F15",
        107 => "F16",
        108 => "F17",
        109 => "F18",
        110 => "F19",
        111 => "F20",
        112 => "F21",
        113 => "F22",
        114 => "F23",
        115 => "F24",
        144 => "IME On",
        145 => "IME Off",
        224 => "LCtrl",
        225 => "LShift",
        226 => "LAlt",
        227 => "Win",
        228 => "RCtrl",
        229 => "RShift",
        230 => "RAlt",
        231 => "RWin",
        _ => "?",
    }
}

/// True when `entry` is a firmware-owned Fn shortcut.
///
/// MCHOSE/Sinowealth entries are normalized to tags `11` and `12` by the
/// provider codec. Akko / MonsGeek RongYuan firmware uses tags `6` (Mic/App),
/// `8` (Profile), `11`/`12` (normalized `0x0A`/`0x0B`/`0x0D`), `0x0E`
/// (BT/2.4G/USB/Pair), and `18..=24` (Siri/Web/DPI/Gamepad/Snap/MDS/MT).
pub fn is_builtin_fn_entry(entry: [u8; 4]) -> bool {
    matches!(entry[0], 6 | 8 | 11 | 12 | 0x0E | 18..=24)
}

/// Decode the Akko / MonsGeek RongYuan Fn-layer connection selector (`tag 0x0E`).
///
/// Values 0..=4 select Bluetooth slots 1..=5, 5 selects 2.4G, 6 selects USB,
/// and `(3, 0, 0)` triggers wireless pairing.
fn keyboard_fn_label(entry: [u8; 4]) -> String {
    match (entry[1], entry[2], entry[3]) {
        (0, 0, 0) => "BT 1".into(),
        (0, 1, 0) => "BT 2".into(),
        (0, 2, 0) => "BT 3".into(),
        (0, 3, 0) => "BT 4".into(),
        (0, 4, 0) => "BT 5".into(),
        (0, 5, 0) => "2.4G".into(),
        (0, 6, 0) => "USB".into(),
        (3, 0, 0) => "BT Pair".into(),
        _ => format!(
            "Keyboard Function {:02X}{:02X}{:02X}",
            entry[1], entry[2], entry[3]
        ),
    }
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
                if entry[3] != 0 {
                    parts.push(hid_usage_label(entry[3]));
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
            (245, 1) | (247, 0) => "Scroll ↑".into(),
            (245, 255) | (248, 0) => "Scroll ↓".into(),
            (245, 0) => "Scroll ←".into(),
            (246, 0) => "Scroll →".into(),
            (246, 1..=127) => "Mouse →".into(),
            (246, 128..=255) => "Mouse ←".into(),
            (247, 1..=127) => "Mouse ↓".into(),
            (247, 128..=255) => "Mouse ↑".into(),
            _ => "Mouse".into(),
        },
        2 => match entry[2] {
            129 => "Power".into(),
            130 => "Sleep".into(),
            131 => "Wake".into(),
            155 => "DND".into(),
            _ => "System".into(),
        },
        3 => match u16::from_le_bytes([entry[2], entry[3]]) {
            205 => "Play/Pause".into(),
            183 => "Stop".into(),
            181 => "Next".into(),
            182 => "Prev".into(),
            207 => "Dictation".into(),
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
            671 => "Mission Ctrl".into(),
            672 => "Launchpad".into(),
            _ => "Media".into(),
        },
        6 => match (entry[1], entry[2], entry[3]) {
            (128, 0, 0) => "Mic Mute".into(),
            (128, 0, n @ 1..=3) => format!("App {n}"),
            _ => format!("Sys {:02X}{:02X}", entry[1], entry[3]),
        },
        8 => match (entry[1], entry[2], entry[3]) {
            (0, 0, _) => "Profile".into(),
            (0, 1, _) => "Profile +".into(),
            (0, 2, _) => "Profile −".into(),
            (0, 3, 0) => "Profile Cycle".into(),
            (0, 3, n) => format!("Profile {n}"),
            (0, 4, n) => format!("Profile {}", n + 1),
            _ => format!("Profile {:02X}", entry[2]),
        },
        10 => match (entry[1], entry[2]) {
            (1, 1) => "RFn".into(),
            (2, _) => "Fn2".into(),
            _ => "Fn".into(),
        },
        11 => match entry[1] {
            // Akko / MonsGeek RongYuan 0x0A system sub-functions
            0x0A => match (entry[2], entry[3]) {
                (0x00, 0x01) => "System Key".into(),
                (5, 3) | (22, _) | (26, _) => "OS Switch".into(),
                (10, _) => "WASD↔Arrows".into(),
                (11, _) => "Fn Layer".into(),
                (13, _) => "Fn Lock".into(),
                (14 | 15, _) => "Vol↔Bri".into(),
                (23, _) => "Fn Mode".into(),
                (24, n @ 0..=3) => format!("Preset {}", n + 1),
                (b1, 0) => format!("Fn {:02X}", b1),
                (b1, b2) => format!("Fn {:02X}{:02X}", b1, b2),
            },
            // Akko / MonsGeek RongYuan 0x0B Fire / OLED controls
            0x0B => match (entry[2], entry[3]) {
                (0, _) => "Fire".into(),
                (10, 1) => "OLED Font".into(),
                (10, 2) => "OLED Bg".into(),
                (10, 3) => "OLED OK".into(),
                (b1, b2) => format!("OLED {:02X}{:02X}", b1, b2),
            },
            // Sinowealth / MCHOSE / AULA & shared canonical builtins
            0 if entry[2] == 0 => match entry[3] {
                0x01 => "Win Lock".into(),
                0x04 => "Reset".into(),
                0x05 => "BT 1".into(),
                0x06 => "BT 2".into(),
                0x07 => "BT 3".into(),
                0x08 => "2.4G".into(),
                0x0B | 0x26 => "LED On/Off".into(),
                0x0C | 0x2E => "LED Status".into(),
                0x0E | 0x18 | 0x20 => "Win Mode".into(),
                0x0F | 0x1A | 0x21 => "Mac Mode".into(),
                0x11 | 0x27 | 0x30 => "Battery".into(),
                0x16 | 0x19 | 0x22 => "Android".into(),
                0x1B | 0x23 => "iOS".into(),
                0x1D => "Knob FX".into(),
                other => format!("Fn {:02X}", other),
            },
            _ => format!("Fn {:02X}{:02X}", entry[2], entry[3]),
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
                    (0x05, 0x01) => format!("{z}LED Dir →"),
                    (0x05, 0x02) => format!("{z}LED Dir ←"),
                    (0x05, _) => format!("{z}LED Dir"),
                    (0x06, 128) => format!("{z}LED Rec"),
                    (0x06, _) => format!("{z}LED Custom"),
                    _ => format!("LED {:02X}", entry[1]),
                }
            }
        }
        // Akko / MonsGeek RongYuan uses tag 0x0E for wireless/USB connection shortcuts.
        0x0E => keyboard_fn_label(entry),
        9 => match entry[1] {
            1 => format!("Macro {} (Tgl)", entry[2] + 1),
            2 => format!("Macro {} (Hold)", entry[2] + 1),
            _ => format!("Macro {}", entry[2] + 1),
        },
        18 => match (entry[1], entry[2], entry[3]) {
            (0, 227, 44) => "Siri".into(),
            (0, 0, 0) => "Open Web".into(),
            _ => "Shortcut".into(),
        },
        19 => match (entry[1], entry[2], entry[3]) {
            (0, 0, 0) => "Web Driver".into(),
            _ => "Screen".into(),
        },
        20 => match entry[1] {
            0 => "DPI Cycle".into(),
            1 => "DPI +".into(),
            2 => "DPI −".into(),
            3 => "DPI Shift".into(),
            _ => "DPI".into(),
        },
        21 => "Gamepad".into(),
        22 => match entry[1] {
            1 => "Snap".into(),
            _ => "Recoil".into(),
        },
        23 => "MDS".into(),
        24 => "Mod-Tap".into(),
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

/// Protocol-specific built-in keyboard Fn shortcuts (connectivity, OS/system,
/// profiles, onboard lighting) that users can reassign or restore if cleared.
///
/// Every returned entry is guaranteed to be losslessly encodable by `proto`'s
/// wire keymap codec. Protocols whose keymap codec cannot encode custom Fn
/// opcodes (`AulaS75Pro`, `RoyalKludge`) return an empty list.
pub fn fn_builtin_options(proto: KeyboardProtocol) -> Vec<(&'static str, [u8; 4])> {
    match proto {
        KeyboardProtocol::Ry5088 | KeyboardProtocol::Yc3121 => vec![
            // Connectivity
            ("BT 1", [0x0E, 0, 0, 0]),
            ("BT 2", [0x0E, 0, 1, 0]),
            ("BT 3", [0x0E, 0, 2, 0]),
            ("BT 4", [0x0E, 0, 3, 0]),
            ("BT 5", [0x0E, 0, 4, 0]),
            ("2.4G", [0x0E, 0, 5, 0]),
            ("USB", [0x0E, 0, 6, 0]),
            ("BT Pair", [0x0E, 3, 0, 0]),
            // System / OS / Fn modes
            ("Win Lock", [11, 0, 0, 0x01]),
            ("Win Mode", [11, 0, 0, 0x20]),
            ("Mac Mode", [11, 0, 0, 0x21]),
            ("Android", [11, 0, 0, 0x22]),
            ("OS Switch", [11, 0x0A, 5, 3]),
            ("Battery", [11, 0, 0, 0x30]),
            ("WASD↔Arrows", [11, 0x0A, 10, 0]),
            ("Fn Layer", [11, 0x0A, 11, 0]),
            ("Fn Lock", [11, 0x0A, 13, 0]),
            ("Fn Mode", [11, 0x0A, 23, 0]),
            ("Vol↔Bri", [11, 0x0A, 14, 0]),
            ("Mic Mute", [6, 128, 0, 0]),
            ("Siri", [18, 0, 227, 44]),
            ("Reset", [11, 0, 0, 0x04]),
            // Profiles
            ("Profile 1", [8, 0, 4, 0]),
            ("Profile 2", [8, 0, 4, 1]),
            ("Profile 3", [8, 0, 4, 2]),
            ("Profile 4", [8, 0, 4, 3]),
            ("Profile 5", [8, 0, 4, 4]),
            ("Profile Cycle", [8, 0, 3, 0]),
            // Onboard lighting
            ("LED On/Off", [11, 0, 0, 0x26]),
            ("LED Mode", [12, 0x00, 0, 0]),
            ("LED Color", [12, 0x02, 0, 0]),
            ("LED +", [12, 0x03, 0x01, 0]),
            ("LED −", [12, 0x03, 0x02, 0]),
            ("Spd +", [12, 0x04, 0x01, 0]),
            ("Spd −", [12, 0x04, 0x02, 0]),
            ("LED Dir →", [12, 0x05, 0x01, 0]),
            ("LED Dir ←", [12, 0x05, 0x02, 0]),
            ("Side LED Mode", [12, 0x00, 0, 2]),
            ("Side LED Color", [12, 0x02, 0, 2]),
            ("Side LED +", [12, 0x03, 0x01, 2]),
            ("Side LED −", [12, 0x03, 0x02, 2]),
            ("Strip LED Mode", [12, 0x00, 0, 1]),
            ("Strip LED Color", [12, 0x02, 0, 1]),
        ],
        KeyboardProtocol::AulaF75
        | KeyboardProtocol::AulaF87
        | KeyboardProtocol::AulaF99
        | KeyboardProtocol::AulaF99Pro
        | KeyboardProtocol::AulaF68 => {
            let mut opts = vec![
                // Connectivity
                ("BT 1", [11, 0, 0, 0x05]),
                ("BT 2", [11, 0, 0, 0x06]),
                ("BT 3", [11, 0, 0, 0x07]),
                ("2.4G", [11, 0, 0, 0x08]),
                // System / OS
                ("Win Lock", [11, 0, 0, 0x01]),
                ("Win Mode", [11, 0, 0, 0x0E]),
                ("Mac Mode", [11, 0, 0, 0x0F]),
                ("Android", [11, 0, 0, 0x16]),
                ("iOS", [11, 0, 0, 0x1B]),
                ("Battery", [11, 0, 0, 0x11]),
                ("Reset", [11, 0, 0, 0x04]),
            ];
            if proto == KeyboardProtocol::AulaF75 {
                opts.push(("Knob FX", [11, 0, 0, 0x1D]));
            }
            opts.extend_from_slice(&[
                // Onboard lighting
                ("LED On/Off", [11, 0, 0, 0x0B]),
                ("LED Status", [11, 0, 0, 0x0C]),
                ("LED Mode", [12, 0x00, 0x00, 0x00]),
                ("LED Color", [12, 0x02, 0x00, 0x00]),
                ("LED +", [12, 0x03, 0x01, 0x00]),
                ("LED −", [12, 0x03, 0x02, 0x00]),
                ("Spd +", [12, 0x04, 0x01, 0x00]),
                ("Spd −", [12, 0x04, 0x02, 0x00]),
                ("Side LED Mode", [12, 0x00, 0x00, 0x02]),
                ("Side LED Color", [12, 0x02, 0x00, 0x02]),
                ("Side LED +", [12, 0x03, 0x01, 0x02]),
                ("Side LED −", [12, 0x03, 0x02, 0x02]),
            ]);
            opts
        }
        KeyboardProtocol::MchoseG75Pro | KeyboardProtocol::MchoseRid6 => vec![
            // Connectivity
            ("BT 1", [11, 0, 0, 0x05]),
            ("BT 2", [11, 0, 0, 0x06]),
            ("BT 3", [11, 0, 0, 0x07]),
            ("2.4G", [11, 0, 0, 0x08]),
            // System / OS
            ("Win Lock", [11, 0, 0, 0x01]),
            ("Win Mode", [11, 0, 0, 0x18]),
            ("Mac Mode", [11, 0, 0, 0x1A]),
            ("Android", [11, 0, 0, 0x19]),
            ("iOS", [11, 0, 0, 0x1B]),
            ("Battery", [11, 0, 0, 0x11]),
            ("Reset", [11, 0, 0, 0x04]),
            // Onboard lighting
            ("LED On/Off", [11, 0, 0, 0x0B]),
            ("LED Status", [11, 0, 0, 0x0C]),
            ("LED Mode", [12, 0x00, 0x00, 0x00]),
            ("LED Color", [12, 0x02, 0x00, 0x00]),
            ("LED +", [12, 0x03, 0x01, 0x00]),
            ("LED −", [12, 0x03, 0x02, 0x00]),
            ("Spd +", [12, 0x04, 0x01, 0x00]),
            ("Spd −", [12, 0x04, 0x02, 0x00]),
            ("Side LED Mode", [12, 0x00, 0x00, 0x02]),
            ("Side LED Color", [12, 0x02, 0x00, 0x02]),
            ("Side LED +", [12, 0x03, 0x01, 0x02]),
            ("Side LED −", [12, 0x03, 0x02, 0x02]),
        ],
        KeyboardProtocol::MchoseRid9 => vec![
            // Connectivity
            ("BT 1", [11, 0, 0, 0x05]),
            ("BT 2", [11, 0, 0, 0x06]),
            ("BT 3", [11, 0, 0, 0x07]),
            ("2.4G", [11, 0, 0, 0x08]),
            // System / OS (RID-9 uses 0x20..0x23 / 0x30 and 0x08 0xFF for Reset)
            ("Win Lock", [11, 0, 0, 0x01]),
            ("Win Mode", [11, 0, 0, 0x20]),
            ("Mac Mode", [11, 0, 0, 0x21]),
            ("Android", [11, 0, 0, 0x22]),
            ("iOS", [11, 0, 0, 0x23]),
            ("Battery", [11, 0, 0, 0x30]),
            ("Reset", [12, 0xFF, 0x00, 0x00]),
            // Onboard lighting
            ("LED On/Off", [11, 0, 0, 0x26]),
            ("LED Status", [11, 0, 0, 0x2E]),
            ("LED Mode", [12, 0x00, 0x00, 0x00]),
            ("LED Color", [12, 0x02, 0x00, 0x00]),
            ("LED +", [12, 0x03, 0x01, 0x00]),
            ("LED −", [12, 0x03, 0x02, 0x00]),
            ("Spd +", [12, 0x04, 0x01, 0x00]),
            ("Spd −", [12, 0x04, 0x02, 0x00]),
            ("Side LED Mode", [12, 0x00, 0x00, 0x02]),
            ("Side LED Color", [12, 0x02, 0x00, 0x02]),
            ("Side LED +", [12, 0x03, 0x01, 0x02]),
            ("Side LED −", [12, 0x03, 0x02, 0x02]),
            ("Strip LED Mode", [12, 0x00, 0x00, 0x01]),
            ("Strip LED Color", [12, 0x02, 0x00, 0x01]),
        ],
        KeyboardProtocol::Zuoya => vec![
            // Connectivity
            ("BT 1", [11, 0, 0, 0x05]),
            ("BT 2", [11, 0, 0, 0x06]),
            ("BT 3", [11, 0, 0, 0x07]),
            ("2.4G", [11, 0, 0, 0x08]),
            // System
            ("Win Lock", [11, 0, 0, 0x01]),
            ("Reset", [11, 0, 0, 0x04]),
            // Onboard lighting
            ("LED On/Off", [11, 0, 0, 0x0B]),
            ("LED Mode", [12, 0x00, 0x00, 0]),
            ("LED Color", [12, 0x02, 0x00, 0]),
            ("LED +", [12, 0x03, 0x01, 0]),
            ("LED −", [12, 0x03, 0x02, 0]),
            ("Spd +", [12, 0x04, 0x01, 0]),
            ("Spd −", [12, 0x04, 0x02, 0]),
            ("Side LED Mode", [12, 0x00, 0x00, 2]),
            ("Side LED Color", [12, 0x02, 0x00, 2]),
        ],
        KeyboardProtocol::AulaS75Pro | KeyboardProtocol::RoyalKludge => Vec::new(),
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
        assert_eq!(keymap_entry_label([11, 0, 0, 0x0A], "Off"), "Fn 0A");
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
        assert_eq!(
            keymap_entry_label([12, 0x02, 0, 1], "Off"),
            "Strip LED Color"
        );
        assert_eq!(keymap_entry_label([12, 0x03, 0x01, 0], "Off"), "LED +");
        assert_eq!(
            keymap_entry_label([12, 0x03, 0x02, 1], "Off"),
            "Strip LED −"
        );
        assert_eq!(
            keymap_entry_label([12, 0x03, 0x00, 2], "Off"),
            "Side LED Bri"
        );
        assert_eq!(keymap_entry_label([12, 0x04, 0x01, 0], "Off"), "Spd +");
        assert_eq!(keymap_entry_label([12, 0x04, 0x02, 2], "Off"), "Side Spd −");
        assert_eq!(keymap_entry_label([12, 0x04, 0x00, 1], "Off"), "Strip Spd");
        assert_eq!(keymap_entry_label([12, 0x09, 0x00, 0], "Off"), "LED 09");
        assert_eq!(keymap_entry_label([0x0E, 0, 0, 0], "Off"), "BT 1");
        assert_eq!(keymap_entry_label([0x0E, 0, 1, 0], "Off"), "BT 2");
        assert_eq!(keymap_entry_label([0x0E, 0, 2, 0], "Off"), "BT 3");
        assert_eq!(keymap_entry_label([0x0E, 0, 5, 0], "Off"), "2.4G");
        assert_eq!(keymap_entry_label([0x0E, 0, 6, 0], "Off"), "USB");
        assert_eq!(
            keymap_entry_label([0x0E, 1, 0, 0], "Off"),
            "Keyboard Function 010000"
        );
    }

    #[test]
    fn keymap_entry_label_decodes_akko_and_monsgeek_fn_actions() {
        // Extended HID keys & modifier combos
        assert_eq!(keymap_entry_label([0, 0, 104, 0], "Off"), "F13");
        assert_eq!(keymap_entry_label([0, 0x01, 82, 0], "Off"), "Ctrl+↑");
        assert_eq!(
            keymap_entry_label([0, 0x03, 41, 0], "Off"),
            "Ctrl+Shift+Esc"
        );
        assert_eq!(
            keymap_entry_label([0, 0x0A, 114, 0], "Off"),
            "Shift+Win+F23"
        );
        assert_eq!(keymap_entry_label([0, 0, 4, 5], "Off"), "A+B");

        // System / Mac consumer / Mic / App / Profile
        assert_eq!(keymap_entry_label([2, 0, 155, 0], "Off"), "DND");
        assert_eq!(keymap_entry_label([3, 0, 207, 0], "Off"), "Dictation");
        assert_eq!(keymap_entry_label([3, 0, 159, 2], "Off"), "Mission Ctrl");
        assert_eq!(keymap_entry_label([3, 0, 160, 2], "Off"), "Launchpad");
        assert!(is_builtin_fn_entry([6, 128, 0, 0]));
        assert_eq!(keymap_entry_label([6, 128, 0, 0], "Off"), "Mic Mute");
        assert_eq!(keymap_entry_label([6, 128, 0, 2], "Off"), "App 2");
        assert!(is_builtin_fn_entry([8, 0, 4, 0]));
        assert_eq!(keymap_entry_label([8, 0, 4, 0], "Off"), "Profile 1");
        assert_eq!(keymap_entry_label([8, 0, 4, 4], "Off"), "Profile 5");
        assert_eq!(keymap_entry_label([8, 0, 3, 0], "Off"), "Profile Cycle");
        assert_eq!(keymap_entry_label([10, 1, 1, 0], "Off"), "RFn");

        // Akko 0x0A / 0x0B system & OLED entries
        assert!(is_builtin_fn_entry([11, 0x0A, 10, 0]));
        assert_eq!(keymap_entry_label([11, 0x0A, 0, 1], "Off"), "System Key");
        assert_eq!(keymap_entry_label([11, 0x0A, 5, 3], "Off"), "OS Switch");
        assert_eq!(keymap_entry_label([11, 0x0A, 10, 0], "Off"), "WASD↔Arrows");
        assert_eq!(keymap_entry_label([11, 0x0A, 11, 0], "Off"), "Fn Layer");
        assert_eq!(keymap_entry_label([11, 0x0A, 13, 0], "Off"), "Fn Lock");
        assert_eq!(keymap_entry_label([11, 0x0A, 14, 0], "Off"), "Vol↔Bri");
        assert_eq!(keymap_entry_label([11, 0x0A, 23, 0], "Off"), "Fn Mode");
        assert_eq!(keymap_entry_label([11, 0x0A, 24, 0], "Off"), "Preset 1");
        assert_eq!(keymap_entry_label([11, 0x0B, 0, 0], "Off"), "Fire");
        assert_eq!(keymap_entry_label([11, 0x0B, 10, 1], "Off"), "OLED Font");

        // Extended LED direction / custom / BT 4-5 / BT Pair / Siri / Web Driver / DPI
        assert_eq!(keymap_entry_label([12, 0x05, 1, 0], "Off"), "LED Dir →");
        assert_eq!(keymap_entry_label([12, 0x05, 2, 0], "Off"), "LED Dir ←");
        assert_eq!(keymap_entry_label([12, 0x05, 0, 0], "Off"), "LED Dir");
        assert_eq!(keymap_entry_label([12, 0x06, 128, 0], "Off"), "LED Rec");
        assert_eq!(keymap_entry_label([12, 0x06, 1, 0], "Off"), "LED Custom");
        assert_eq!(keymap_entry_label([0x0E, 0, 3, 0], "Off"), "BT 4");
        assert_eq!(keymap_entry_label([0x0E, 0, 4, 0], "Off"), "BT 5");
        assert_eq!(keymap_entry_label([0x0E, 3, 0, 0], "Off"), "BT Pair");
        assert!(is_builtin_fn_entry([18, 0, 227, 44]));
        assert_eq!(keymap_entry_label([18, 0, 227, 44], "Off"), "Siri");
        assert_eq!(keymap_entry_label([18, 0, 0, 0], "Off"), "Open Web");
        assert_eq!(keymap_entry_label([19, 0, 0, 0], "Off"), "Web Driver");
        assert_eq!(keymap_entry_label([20, 1, 0, 0], "Off"), "DPI +");
        assert_eq!(keymap_entry_label([24, 0, 225, 4], "Off"), "Mod-Tap");
    }

    #[test]
    fn fn_builtin_options_round_trip_and_match_labels_for_every_protocol() {
        use crate::providers::akko::{decode_akko_keymap_entry, encode_akko_keymap_entry};
        use crate::providers::aula::protocol::{
            decode_aula_keymap_entry, encode_aula_keymap_entry,
        };
        use crate::providers::mchose::protocol::{
            decode_mchose_keymap_entry, encode_mchose_keymap_entry,
        };
        use crate::providers::zuoya::protocol::{decode_via_keycode, encode_via_keycode};

        // Akko / MonsGeek (RY5088 & YC3121)
        for proto in [KeyboardProtocol::Ry5088, KeyboardProtocol::Yc3121] {
            let opts = fn_builtin_options(proto);
            assert!(!opts.is_empty());
            for (label, entry) in opts {
                assert!(is_builtin_fn_entry(entry), "{proto:?} {label}");
                assert_eq!(keymap_entry_label(entry, "Off"), label);
                assert!(!label.contains("Bluetooth"), "use BT shorthand: {label}");
                let wire = encode_akko_keymap_entry(entry);
                assert_eq!(
                    decode_akko_keymap_entry(wire),
                    entry,
                    "Akko round-trip failed for {label} ({entry:02X?})"
                );
            }
        }

        // AULA Sinowealth F-series
        for proto in [
            KeyboardProtocol::AulaF75,
            KeyboardProtocol::AulaF87,
            KeyboardProtocol::AulaF99,
            KeyboardProtocol::AulaF99Pro,
            KeyboardProtocol::AulaF68,
        ] {
            let opts = fn_builtin_options(proto);
            assert!(!opts.is_empty());
            for (label, entry) in opts {
                assert!(is_builtin_fn_entry(entry), "{proto:?} {label}");
                assert_eq!(keymap_entry_label(entry, "Off"), label);
                assert!(!label.contains("Bluetooth"), "use BT shorthand: {label}");
                let wire = encode_aula_keymap_entry(entry);
                assert_eq!(
                    decode_aula_keymap_entry(wire),
                    entry,
                    "AULA round-trip failed for {label} ({entry:02X?})"
                );
            }
        }

        // MCHOSE RID-6 & RID-9
        for proto in [
            KeyboardProtocol::MchoseG75Pro,
            KeyboardProtocol::MchoseRid6,
            KeyboardProtocol::MchoseRid9,
        ] {
            let opts = fn_builtin_options(proto);
            assert!(!opts.is_empty());
            for (label, entry) in opts {
                assert!(is_builtin_fn_entry(entry), "{proto:?} {label}");
                assert_eq!(keymap_entry_label(entry, "Off"), label);
                assert!(!label.contains("Bluetooth"), "use BT shorthand: {label}");
                let wire = encode_mchose_keymap_entry(entry);
                assert_eq!(
                    decode_mchose_keymap_entry(wire),
                    entry,
                    "MCHOSE round-trip failed for {label} ({entry:02X?})"
                );
            }
        }

        // Zuoya VIA (v2 & v3)
        let zuoya_opts = fn_builtin_options(KeyboardProtocol::Zuoya);
        assert!(!zuoya_opts.is_empty());
        for (label, entry) in zuoya_opts {
            assert!(is_builtin_fn_entry(entry), "Zuoya {label}");
            assert_eq!(keymap_entry_label(entry, "Off"), label);
            assert!(!label.contains("Bluetooth"), "use BT shorthand: {label}");
            for via_proto in [0x0009u16, 0x000Cu16] {
                let kc = encode_via_keycode(entry, via_proto);
                assert_ne!(kc, 0, "Zuoya encoded to KC_NO for {label}");
                assert_eq!(
                    decode_via_keycode(kc, via_proto),
                    entry,
                    "Zuoya VIA {via_proto:#X} round-trip failed for {label} ({entry:02X?})"
                );
            }
        }

        // Protocols without custom Fn opcodes expose no fake options
        assert!(fn_builtin_options(KeyboardProtocol::AulaS75Pro).is_empty());
        assert!(fn_builtin_options(KeyboardProtocol::RoyalKludge).is_empty());
    }
}
