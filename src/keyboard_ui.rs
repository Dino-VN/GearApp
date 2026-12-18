//! Interactive Hall Effect keyboard layouts, vector chassis preview, keycode
//! formatting, and RGB metadata for **Akko MOD 007 HE (75%)** and
//! **MonsGeek FUN60 PRO (60%)**.

use std::f32::consts::TAU;

use gpui::Rgba;

use crate::device::{KeyboardLayoutKind, KeyboardProtocol, KeyboardRgbState, KeyboardState};

#[derive(Clone, Copy, Debug)]
pub struct KeyCapDef {
    pub legend: &'static str,
    pub hid_code: u8,
    /// Key width in standard 1U keycap units (1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.75, 6.25).
    pub width_u: f32,
    /// Optional left gap before this key in U units (e.g. F-row cluster gaps or arrow offset).
    pub gap_before_u: f32,
    /// Firmware matrix index (`0..127`) for this physical key.
    pub slot: u8,
}

const fn k(legend: &'static str, hid_code: u8, width_u: f32, slot: u8) -> KeyCapDef {
    KeyCapDef {
        legend,
        hid_code,
        width_u,
        gap_before_u: 0.0,
        slot,
    }
}

const fn kg(
    legend: &'static str,
    hid_code: u8,
    width_u: f32,
    gap_before_u: f32,
    slot: u8,
) -> KeyCapDef {
    KeyCapDef {
        legend,
        hid_code,
        width_u,
        gap_before_u,
        slot,
    }
}

/// 60% 61-key ANSI layout (`Common61_gk06`) — MonsGeek FUN60 PRO / MAX / Ultra.
pub const FUN60_ROWS: &[&[KeyCapDef]] = &[
    &[
        k("Esc", 41, 1.0, 1),
        k("1", 30, 1.0, 7),
        k("2", 31, 1.0, 13),
        k("3", 32, 1.0, 19),
        k("4", 33, 1.0, 25),
        k("5", 34, 1.0, 31),
        k("6", 35, 1.0, 37),
        k("7", 36, 1.0, 43),
        k("8", 37, 1.0, 49),
        k("9", 38, 1.0, 55),
        k("0", 39, 1.0, 61),
        k("-", 45, 1.0, 67),
        k("=", 46, 1.0, 73),
        k("Bksp", 42, 2.0, 79),
    ],
    &[
        k("Tab", 43, 1.5, 2),
        k("Q", 20, 1.0, 8),
        k("W", 26, 1.0, 14),
        k("E", 8, 1.0, 20),
        k("R", 21, 1.0, 26),
        k("T", 23, 1.0, 32),
        k("Y", 28, 1.0, 38),
        k("U", 24, 1.0, 44),
        k("I", 12, 1.0, 50),
        k("O", 18, 1.0, 56),
        k("P", 19, 1.0, 62),
        k("[", 47, 1.0, 68),
        k("]", 48, 1.0, 74),
        k("\\", 49, 1.5, 80),
    ],
    &[
        k("Caps", 57, 1.75, 3),
        k("A", 4, 1.0, 9),
        k("S", 22, 1.0, 15),
        k("D", 7, 1.0, 21),
        k("F", 9, 1.0, 27),
        k("G", 10, 1.0, 33),
        k("H", 11, 1.0, 39),
        k("J", 13, 1.0, 45),
        k("K", 14, 1.0, 51),
        k("L", 15, 1.0, 57),
        k(";", 51, 1.0, 63),
        k("'", 52, 1.0, 69),
        k("Enter", 40, 2.25, 81),
    ],
    &[
        k("Shift", 225, 2.25, 4),
        k("Z", 29, 1.0, 16),
        k("X", 27, 1.0, 22),
        k("C", 6, 1.0, 28),
        k("V", 25, 1.0, 34),
        k("B", 5, 1.0, 40),
        k("N", 17, 1.0, 46),
        k("M", 16, 1.0, 52),
        k(",", 54, 1.0, 58),
        k(".", 55, 1.0, 64),
        k("/", 56, 1.0, 70),
        k("Shift", 229, 2.75, 76),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 17),
        k("Alt", 226, 1.25, 23),
        k("Space", 44, 6.25, 41),
        k("Alt", 230, 1.25, 65),
        k("Fn", 0, 1.25, 71),
        k("Menu", 101, 1.25, 77),
        k("Ctrl", 228, 1.25, 83),
    ],
];

/// 75% 82-key ANSI layout (`Common82_MOD007BHE`) — Akko MOD 007 HE (YC3121 matrix slots).
pub const MOD007_YC_ROWS: &[&[KeyCapDef]] = &[
    &[
        k("Esc", 41, 1.0, 0),
        kg("F1", 58, 1.0, 0.25, 12),
        k("F2", 59, 1.0, 18),
        k("F3", 60, 1.0, 24),
        k("F4", 61, 1.0, 30),
        kg("F5", 62, 1.0, 0.25, 36),
        k("F6", 63, 1.0, 42),
        k("F7", 64, 1.0, 48),
        k("F8", 65, 1.0, 54),
        kg("F9", 66, 1.0, 0.25, 60),
        k("F10", 67, 1.0, 66),
        k("F11", 68, 1.0, 72),
        k("F12", 69, 1.0, 78),
        kg("Del", 76, 1.0, 0.25, 84),
    ],
    &[
        k("`", 53, 1.0, 1),
        k("1", 30, 1.0, 7),
        k("2", 31, 1.0, 13),
        k("3", 32, 1.0, 19),
        k("4", 33, 1.0, 25),
        k("5", 34, 1.0, 31),
        k("6", 35, 1.0, 37),
        k("7", 36, 1.0, 43),
        k("8", 37, 1.0, 49),
        k("9", 38, 1.0, 55),
        k("0", 39, 1.0, 61),
        k("-", 45, 1.0, 67),
        k("=", 46, 1.0, 73),
        k("Bksp", 42, 2.0, 79),
        kg("Home", 74, 1.0, 0.25, 85),
    ],
    &[
        k("Tab", 43, 1.5, 2),
        k("Q", 20, 1.0, 8),
        k("W", 26, 1.0, 14),
        k("E", 8, 1.0, 20),
        k("R", 21, 1.0, 26),
        k("T", 23, 1.0, 32),
        k("Y", 28, 1.0, 38),
        k("U", 24, 1.0, 44),
        k("I", 12, 1.0, 50),
        k("O", 18, 1.0, 56),
        k("P", 19, 1.0, 62),
        k("[", 47, 1.0, 68),
        k("]", 48, 1.0, 74),
        k("\\", 49, 1.5, 80),
        kg("PgUp", 75, 1.0, 0.25, 86),
    ],
    &[
        k("Caps", 57, 1.75, 3),
        k("A", 4, 1.0, 9),
        k("S", 22, 1.0, 15),
        k("D", 7, 1.0, 21),
        k("F", 9, 1.0, 27),
        k("G", 10, 1.0, 33),
        k("H", 11, 1.0, 39),
        k("J", 13, 1.0, 45),
        k("K", 14, 1.0, 51),
        k("L", 15, 1.0, 57),
        k(";", 51, 1.0, 63),
        k("'", 52, 1.0, 69),
        k("Enter", 40, 2.25, 81),
        kg("PgDn", 78, 1.0, 0.25, 87),
    ],
    &[
        k("Shift", 225, 2.25, 4),
        k("Z", 29, 1.0, 16),
        k("X", 27, 1.0, 22),
        k("C", 6, 1.0, 28),
        k("V", 25, 1.0, 34),
        k("B", 5, 1.0, 40),
        k("N", 17, 1.0, 46),
        k("M", 16, 1.0, 52),
        k(",", 54, 1.0, 58),
        k(".", 55, 1.0, 64),
        k("/", 56, 1.0, 70),
        k("Shift", 229, 1.75, 76),
        kg("↑", 82, 1.0, 0.12, 82),
        kg("End", 77, 1.0, 0.13, 88),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 17),
        k("Alt", 226, 1.25, 23),
        k("Space", 44, 6.25, 35),
        k("Alt", 230, 1.0, 53),
        k("Fn", 0, 1.0, 59),
        k("Ctrl", 228, 1.0, 65),
        kg("←", 80, 1.0, 0.25, 77),
        k("↓", 81, 1.0, 83),
        k("→", 79, 1.0, 89),
    ],
];

/// 75% 82-key ANSI layout — Akko MOD 007 V3/V5/PC HE (RY5088 matrix slots).
pub const MOD007_RY_ROWS: &[&[KeyCapDef]] = &[
    &[
        k("Esc", 41, 1.0, 0),
        kg("F1", 58, 1.0, 0.25, 6),
        k("F2", 59, 1.0, 12),
        k("F3", 60, 1.0, 18),
        k("F4", 61, 1.0, 24),
        kg("F5", 62, 1.0, 0.25, 30),
        k("F6", 63, 1.0, 36),
        k("F7", 64, 1.0, 42),
        k("F8", 65, 1.0, 48),
        kg("F9", 66, 1.0, 0.25, 54),
        k("F10", 67, 1.0, 60),
        k("F11", 68, 1.0, 66),
        k("F12", 69, 1.0, 72),
        kg("Del", 76, 1.0, 0.25, 78),
    ],
    &[
        k("`", 53, 1.0, 1),
        k("1", 30, 1.0, 7),
        k("2", 31, 1.0, 13),
        k("3", 32, 1.0, 19),
        k("4", 33, 1.0, 25),
        k("5", 34, 1.0, 31),
        k("6", 35, 1.0, 37),
        k("7", 36, 1.0, 43),
        k("8", 37, 1.0, 49),
        k("9", 38, 1.0, 55),
        k("0", 39, 1.0, 61),
        k("-", 45, 1.0, 67),
        k("=", 46, 1.0, 73),
        k("Bksp", 42, 2.0, 79),
        kg("Home", 74, 1.0, 0.25, 85),
    ],
    &[
        k("Tab", 43, 1.5, 2),
        k("Q", 20, 1.0, 8),
        k("W", 26, 1.0, 14),
        k("E", 8, 1.0, 20),
        k("R", 21, 1.0, 26),
        k("T", 23, 1.0, 32),
        k("Y", 28, 1.0, 38),
        k("U", 24, 1.0, 44),
        k("I", 12, 1.0, 50),
        k("O", 18, 1.0, 56),
        k("P", 19, 1.0, 62),
        k("[", 47, 1.0, 68),
        k("]", 48, 1.0, 74),
        k("\\", 49, 1.5, 80),
        kg("PgUp", 75, 1.0, 0.25, 86),
    ],
    &[
        k("Caps", 57, 1.75, 3),
        k("A", 4, 1.0, 9),
        k("S", 22, 1.0, 15),
        k("D", 7, 1.0, 21),
        k("F", 9, 1.0, 27),
        k("G", 10, 1.0, 33),
        k("H", 11, 1.0, 39),
        k("J", 13, 1.0, 45),
        k("K", 14, 1.0, 51),
        k("L", 15, 1.0, 57),
        k(";", 51, 1.0, 63),
        k("'", 52, 1.0, 69),
        k("Enter", 40, 2.25, 81),
        kg("PgDn", 78, 1.0, 0.25, 87),
    ],
    &[
        k("Shift", 225, 2.25, 4),
        k("Z", 29, 1.0, 16),
        k("X", 27, 1.0, 22),
        k("C", 6, 1.0, 28),
        k("V", 25, 1.0, 34),
        k("B", 5, 1.0, 40),
        k("N", 17, 1.0, 46),
        k("M", 16, 1.0, 52),
        k(",", 54, 1.0, 58),
        k(".", 55, 1.0, 64),
        k("/", 56, 1.0, 70),
        k("Shift", 229, 1.75, 76),
        kg("↑", 82, 1.0, 0.12, 82),
        kg("End", 77, 1.0, 0.13, 88),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 17),
        k("Alt", 226, 1.25, 23),
        k("Space", 44, 6.25, 41),
        k("Alt", 230, 1.0, 59),
        k("Fn", 0, 1.0, 65),
        k("Ctrl", 228, 1.0, 71),
        kg("←", 80, 1.0, 0.25, 77),
        k("↓", 81, 1.0, 83),
        k("→", 79, 1.0, 89),
    ],
];

/// 75% compact 84-key ANSI layout — Royal Kludge RK84 RGB (`258A:00C8`/`00F3`/`010D`/`00F4`).
/// Verified 1:1 against Rangoli `c8.json`/`f3.json`/`10d.json` `bIndex` matrix.
pub const RK84_RGB_ROWS: &[&[KeyCapDef]] = &[
    &[
        k("Esc", 41, 1.0, 0),
        k("F1", 58, 1.0, 6),
        k("F2", 59, 1.0, 12),
        k("F3", 60, 1.0, 18),
        k("F4", 61, 1.0, 24),
        k("F5", 62, 1.0, 30),
        k("F6", 63, 1.0, 36),
        k("F7", 64, 1.0, 42),
        k("F8", 65, 1.0, 48),
        k("F9", 66, 1.0, 54),
        k("F10", 67, 1.0, 60),
        k("F11", 68, 1.0, 66),
        k("F12", 69, 1.0, 72),
        k("PrtSc", 70, 1.0, 78),
        k("Pause", 72, 1.0, 84),
        k("Del", 76, 1.0, 90),
    ],
    &[
        k("`", 53, 1.0, 1),
        k("1", 30, 1.0, 7),
        k("2", 31, 1.0, 13),
        k("3", 32, 1.0, 19),
        k("4", 33, 1.0, 25),
        k("5", 34, 1.0, 31),
        k("6", 35, 1.0, 37),
        k("7", 36, 1.0, 43),
        k("8", 37, 1.0, 49),
        k("9", 38, 1.0, 55),
        k("0", 39, 1.0, 61),
        k("-", 45, 1.0, 67),
        k("=", 46, 1.0, 73),
        k("Bksp", 42, 2.0, 79),
        k("Home", 74, 1.0, 91),
    ],
    &[
        k("Tab", 43, 1.5, 2),
        k("Q", 20, 1.0, 8),
        k("W", 26, 1.0, 14),
        k("E", 8, 1.0, 20),
        k("R", 21, 1.0, 26),
        k("T", 23, 1.0, 32),
        k("Y", 28, 1.0, 38),
        k("U", 24, 1.0, 44),
        k("I", 12, 1.0, 50),
        k("O", 18, 1.0, 56),
        k("P", 19, 1.0, 62),
        k("[", 47, 1.0, 68),
        k("]", 48, 1.0, 74),
        k("\\", 49, 1.5, 80),
        k("End", 77, 1.0, 92),
    ],
    &[
        k("Caps", 57, 1.75, 3),
        k("A", 4, 1.0, 9),
        k("S", 22, 1.0, 15),
        k("D", 7, 1.0, 21),
        k("F", 9, 1.0, 27),
        k("G", 10, 1.0, 33),
        k("H", 11, 1.0, 39),
        k("J", 13, 1.0, 45),
        k("K", 14, 1.0, 51),
        k("L", 15, 1.0, 57),
        k(";", 51, 1.0, 63),
        k("'", 52, 1.0, 69),
        k("Enter", 40, 2.25, 81),
        k("PgUp", 75, 1.0, 93),
    ],
    &[
        k("Shift", 225, 2.25, 4),
        k("Z", 29, 1.0, 10),
        k("X", 27, 1.0, 16),
        k("C", 6, 1.0, 22),
        k("V", 25, 1.0, 28),
        k("B", 5, 1.0, 34),
        k("N", 17, 1.0, 40),
        k("M", 16, 1.0, 46),
        k(",", 54, 1.0, 52),
        k(".", 55, 1.0, 58),
        k("/", 56, 1.0, 64),
        k("Shift", 229, 1.75, 70),
        k("↑", 82, 1.0, 88),
        k("PgDn", 78, 1.0, 94),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 11),
        k("Alt", 226, 1.25, 17),
        k("Space", 44, 6.25, 35),
        k("Alt", 230, 1.0, 53),
        k("Fn", 0, 1.0, 59),
        k("Ctrl", 228, 1.0, 65),
        k("←", 80, 1.0, 83),
        k("↓", 81, 1.0, 89),
        k("→", 79, 1.0, 95),
    ],
];

/// 75% compact 84-key ANSI layout — Royal Kludge RK84 Single Backlight (`258A:0057`).
/// Verified 1:1 against Rangoli `57.json` (arrow slots Up=82, Left=71, Down=83, Right=95).
pub const RK84_SINGLE_ROWS: &[&[KeyCapDef]] = &[
    RK84_RGB_ROWS[0],
    RK84_RGB_ROWS[1],
    RK84_RGB_ROWS[2],
    RK84_RGB_ROWS[3],
    &[
        k("Shift", 225, 2.25, 4),
        k("Z", 29, 1.0, 10),
        k("X", 27, 1.0, 16),
        k("C", 6, 1.0, 22),
        k("V", 25, 1.0, 28),
        k("B", 5, 1.0, 34),
        k("N", 17, 1.0, 40),
        k("M", 16, 1.0, 46),
        k(",", 54, 1.0, 52),
        k(".", 55, 1.0, 58),
        k("/", 56, 1.0, 64),
        k("Shift", 229, 1.75, 70),
        k("↑", 82, 1.0, 82),
        k("PgDn", 78, 1.0, 94),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 11),
        k("Alt", 226, 1.25, 17),
        k("Space", 44, 6.25, 35),
        k("Alt", 230, 1.0, 53),
        k("Fn", 0, 1.0, 59),
        k("Ctrl", 228, 1.0, 65),
        k("←", 80, 1.0, 71),
        k("↓", 81, 1.0, 83),
        k("→", 79, 1.0, 95),
    ],
];

pub fn layout_rows(kb: &KeyboardState) -> &'static [&'static [KeyCapDef]] {
    match (kb.layout, kb.proto) {
        (KeyboardLayoutKind::Layout60, _) => FUN60_ROWS,
        (KeyboardLayoutKind::Layout75, KeyboardProtocol::Ry5088) => MOD007_RY_ROWS,
        (KeyboardLayoutKind::Layout75, KeyboardProtocol::Yc3121) => MOD007_YC_ROWS,
        (KeyboardLayoutKind::Layout75Compact84, _) | (_, KeyboardProtocol::RoyalKludge) => {
            if kb.rk_single_matrix {
                RK84_SINGLE_ROWS
            } else {
                RK84_RGB_ROWS
            }
        }
    }
}

pub fn format_mm(um10: u16) -> String {
    format!("{}.{:02} mm", um10 / 100, um10 % 100)
}

pub fn format_mm_compact(um10: u16) -> String {
    if um10.is_multiple_of(10) {
        format!("{}.{}", um10 / 100, (um10 % 100) / 10)
    } else {
        format!("{}.{:02}", um10 / 100, um10 % 100)
    }
}

/// Curated RGB effect modes supported across Akko MOD 007 HE & MonsGeek FUN60 PRO.
pub const KB_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (2, "kb.rgb_mode_breathing"),
    (3, "kb.rgb_mode_neon"),
    (4, "kb.rgb_mode_wave"),
    (5, "kb.rgb_mode_ripple"),
    (6, "kb.rgb_mode_raindrop"),
    (8, "kb.rgb_mode_reactive"),
    (11, "kb.rgb_mode_kaleidoscope"),
    (16, "kb.rgb_mode_dazzling"),
    (18, "kb.rgb_mode_meteor"),
    (24, "kb.rgb_mode_fireworks"),
];

/// Lighting effects for Royal Kludge RK84 Single Backlight (`258A:0057`).
/// Mode `0` sends brightness 0 (Off); `1..=21` map directly to SinoWealth `0x02 0x29`.
pub const RK_SINGLE_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (17, "kb.rgb_mode_static"),
    (18, "kb.rgb_mode_breathing"),
    (14, "kb.rk_mode_custom"),
    (4, "kb.rk_mode_sine_wave"),
    (2, "kb.rgb_mode_ripple"),
    (6, "kb.rk_mode_stars"),
    (20, "kb.rk_mode_shadow"),
    (21, "kb.rk_mode_flash_away"),
    (3, "kb.rk_mode_windmill"),
    (9, "kb.rk_mode_marquee"),
    (11, "kb.rk_mode_serpentine"),
    (12, "kb.rk_mode_snake"),
    (13, "kb.rk_mode_diagonal"),
    (7, "kb.rk_mode_layer"),
    (16, "kb.rk_mode_streamer"),
];

/// Full 21-effect catalog (+ Off) for Royal Kludge RK84 RGB (`258A:00C8`/`00F3`/`010D`/`00F4`).
pub const RK_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (17, "kb.rgb_mode_static"),
    (18, "kb.rgb_mode_breathing"),
    (14, "kb.rk_mode_custom"),
    (1, "kb.rk_mode_neon_stream"),
    (4, "kb.rk_mode_sine_wave"),
    (5, "kb.rk_mode_roulette"),
    (2, "kb.rgb_mode_ripple"),
    (6, "kb.rk_mode_stars"),
    (15, "kb.rk_mode_ambilight"),
    (19, "kb.rgb_mode_neon"),
    (20, "kb.rk_mode_shadow"),
    (21, "kb.rk_mode_flash_away"),
    (3, "kb.rk_mode_windmill"),
    (9, "kb.rk_mode_marquee"),
    (10, "kb.rk_mode_storm"),
    (11, "kb.rk_mode_serpentine"),
    (12, "kb.rk_mode_snake"),
    (13, "kb.rk_mode_diagonal"),
    (7, "kb.rk_mode_layer"),
    (8, "kb.rk_mode_rich"),
    (16, "kb.rk_mode_streamer"),
];

pub fn rgb_modes_for(kb: &KeyboardState) -> &'static [(u8, &'static str)] {
    if kb.proto == KeyboardProtocol::RoyalKludge {
        if kb.supports_rgb_color {
            RK_RGB_MODES
        } else {
            RK_SINGLE_MODES
        }
    } else {
        KB_RGB_MODES
    }
}

pub fn rgb_mode_i18n_key_for(kb: &KeyboardState, mode: u8) -> &'static str {
    if mode == 0 || kb.rgb.brightness == 0 {
        return "kb.rgb_mode_off";
    }
    rgb_modes_for(kb)
        .iter()
        .find(|&&(id, _)| id == mode)
        .map(|&(_, k)| k)
        .unwrap_or("kb.rgb_mode_custom")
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
        10 => "Fn".into(),
        9 => match entry[1] {
            1 => format!("Macro {} (Tgl)", entry[2] + 1),
            2 => format!("Macro {} (Hold)", entry[2] + 1),
            _ => format!("Macro {}", entry[2] + 1),
        },
        _ => format!("0x{:02X}", entry[0]),
    }
}

// ── Flagship 2.5D palette ─────────────────────────────────────────────────────

const fn c8(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

pub fn wa(a: f32) -> Rgba {
    Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a,
    }
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub fn lighten(c: Rgba, amt: f32) -> Rgba {
    mix(c, Rgba { a: c.a, ..wa(1.0) }, amt)
}

pub fn tuple_rgb((r, g, b): (u8, u8, u8)) -> Rgba {
    c8(r, g, b)
}

pub fn hsv(h: f32, s: f32, v: f32) -> Rgba {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let i = h6.floor();
    let f = h6 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i as i32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Rgba { r, g, b, a: 1.0 }
}

fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

// ── Keycap classification ────────────────────────────────────────────────────

/// Two-tone PBT split: alphanumerics + punctuation + space are "alpha" caps,
/// everything else (F-row, nav cluster, modifiers, arrows) is a darker "mod" cap.
pub fn is_modifier(cap: &KeyCapDef) -> bool {
    let c = cap.hid_code;
    !((4..=39).contains(&c) || (45..=56).contains(&c) || c == 44)
}

/// Factory Layer-0 keymap entry for a physical key.
pub fn default_entry(cap: &KeyCapDef) -> [u8; 4] {
    if cap.hid_code == 0 {
        [10, 1, 0, 0]
    } else {
        [0, 0, cap.hid_code, 0]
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

/// Every physical matrix slot present on the layout.
pub fn layout_slots(kb: &KeyboardState) -> Vec<u8> {
    layout_rows(kb)
        .iter()
        .flat_map(|r| r.iter().map(|k| k.slot))
        .collect()
}

/// Matrix slots for the given HID usages (in order, skipping absent keys).
pub fn slots_for_hid(kb: &KeyboardState, codes: &[u8]) -> Vec<u8> {
    let rows = layout_rows(kb);
    codes
        .iter()
        .filter_map(|&c| {
            rows.iter()
                .flat_map(|r| r.iter())
                .find(|k| k.hid_code == c && c != 0)
                .map(|k| k.slot)
        })
        .collect()
}

pub fn cap_for_slot(kb: &KeyboardState, slot: u8) -> Option<KeyCapDef> {
    layout_rows(kb)
        .iter()
        .flat_map(|r| r.iter())
        .find(|k| k.slot == slot)
        .copied()
}

// ── Live RGB preview engine ──────────────────────────────────────────────────

/// Per-key lighting frame for any keyboard (RongYuan or Royal Kludge, RGB or Single-LED).
pub fn key_rgb_for(kb: &KeyboardState, x: f32, y: f32, slot: u8) -> Option<(Rgba, f32)> {
    if kb.proto != KeyboardProtocol::RoyalKludge {
        return key_rgb(&kb.rgb, x, y, slot);
    }
    if kb.rgb.mode == 14 {
        if kb.rgb.brightness == 0 {
            return None;
        }
        let max_b = kb.max_brightness.max(1) as f32;
        let bri = 0.35 + 0.65 * (kb.rgb.brightness.min(kb.max_brightness) as f32 / max_b);
        let c = kb
            .per_key_rgb
            .get(slot as usize)
            .copied()
            .unwrap_or((0, 0, 0));
        if c == (0, 0, 0) {
            return None;
        }
        let col = if kb.supports_rgb_color {
            tuple_rgb(c)
        } else {
            c8(0xDC, 0xEE, 0xFF)
        };
        return Some((col, bri));
    }
    key_rgb_rk_at(
        &kb.rgb,
        kb.supports_rgb_color,
        kb.max_brightness,
        x,
        y,
        slot,
        0.0,
    )
}

/// Animated per-key lighting frame for Royal Kludge RK84 at phase `p` in `[0, 1)`.
pub fn key_rgb_rk_at(
    st: &KeyboardRgbState,
    rgb_capable: bool,
    max_brightness: u8,
    x: f32,
    y: f32,
    slot: u8,
    p: f32,
) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let max_b = max_brightness.max(1) as f32;
    let bri = 0.35 + 0.65 * (st.brightness.min(max_brightness) as f32 / max_b);
    let single_tint = c8(0xDC, 0xEE, 0xFF);
    let base = if rgb_capable {
        tuple_rgb(st.color)
    } else {
        single_tint
    };
    let rainbow = |h: f32| {
        if rgb_capable {
            hsv(h, 0.74, 1.0)
        } else {
            single_tint
        }
    };
    let pick = |h: f32| {
        if rgb_capable && st.dazzle {
            rainbow(h)
        } else {
            base
        }
    };
    let hash = hash32(slot as u32 + 0x9e37);
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let (col, int) = match st.mode {
        17 => (pick(x * 0.85), 1.0), // Steady
        18 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (pick(x * 0.85 + p), 0.14 + 0.86 * pulse)
        } // Breathing
        1 | 15 | 16 => (
            pick(x * 1.05 + y * 0.08 - p),
            0.30 + 0.70 * (0.5 + 0.5 * ((x - y * 0.15 - p) * TAU * 1.2).sin()),
        ),
        2 => {
            let ring = 0.5 + 0.5 * ((dist * 3.0 - p * 2.0) * TAU).cos();
            (
                pick(dist * 1.6 - p),
                0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        }
        3 | 5 | 10 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU - p;
            (
                pick(ang + dist * 0.5),
                0.25 + 0.75 * (0.5 + 0.5 * (ang * TAU * 2.0).cos()),
            )
        }
        4 => (
            pick(x * 1.1 - p),
            0.22 + 0.78 * (0.5 + 0.5 * ((x - p) * TAU * 1.5).sin()),
        ),
        6 => {
            let phase = ((hash % 1000) as f32 / 1000.0 + p).fract();
            let sparkle = (-((phase - 0.2) / 0.12).powi(2)).exp();
            (pick((hash % 360) as f32 / 360.0 + p), 0.12 + 0.88 * sparkle)
        }
        7 | 8 | 19 => (
            pick(y * 0.8 + x * 0.2 - p),
            0.40 + 0.60 * (0.5 + 0.5 * ((y - p) * TAU).sin()),
        ),
        9 | 11 | 12 => {
            let band = 0.5 + 0.5 * ((x * 2.2 + y * 0.9 - p * 2.0) * TAU).sin();
            (pick(x + y * 0.4 - p), 0.20 + 0.80 * band)
        }
        13 => {
            let t = (x + y * 0.6) * 0.8 - p;
            (pick(t), 0.25 + 0.75 * (0.5 + 0.5 * (t * TAU * 1.4).sin()))
        }
        20 => (
            pick(0.55 + x * 0.2),
            if matches!(slot, 9 | 14 | 15 | 21) {
                0.12
            } else {
                0.95
            },
        ),
        21 => (
            pick(0.55 + x * 0.2),
            if matches!(slot, 9 | 14 | 15 | 21) {
                1.0
            } else {
                0.12
            },
        ),
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Per-key lighting frame for the current effect at normalized board position
/// `(x, y)` in `[0, 1]`. Returns `(color, intensity)` or `None` when unlit.
pub fn key_rgb(st: &KeyboardRgbState, x: f32, y: f32, seed: u8) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let bri = 0.40 + 0.60 * (st.brightness.min(4) as f32 / 4.0);
    let base = tuple_rgb(st.color);
    let rainbow = |h: f32| hsv(h, 0.74, 1.0);
    let pick = |h: f32| if st.dazzle { rainbow(h) } else { base };
    let hash = hash32(seed as u32 + 0x9e37);
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let (col, int) = match st.mode {
        1 => (pick(x * 0.85), 1.0),
        2 => (
            pick(x * 0.85),
            0.50 + 0.40 * (1.0 - dist * 1.7).clamp(0.0, 1.0),
        ),
        3 => (hsv(0.52 + x * 0.42 + y * 0.06, 0.80, 1.0), 0.95),
        4 => {
            if st.dazzle {
                (rainbow(x * 1.05 + y * 0.06), 1.0)
            } else {
                (base, 0.28 + 0.72 * (0.5 + 0.5 * (x * TAU * 1.4).sin()))
            }
        }
        5 => {
            let ring = 0.5 + 0.5 * (dist * TAU * 3.0).cos();
            (
                pick(dist * 1.6),
                0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        }
        6 => (
            pick((hash % 360) as f32 / 360.0),
            if hash.is_multiple_of(5) { 1.0 } else { 0.14 },
        ),
        8 => (
            pick(0.55 + x * 0.2),
            if matches!(seed, 9 | 14 | 15 | 21) {
                1.0
            } else {
                0.10
            },
        ),
        11 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU;
            (rainbow(ang + dist * 0.6), 0.95)
        }
        16 => (rainbow((hash % 997) as f32 / 997.0), 1.0),
        18 => {
            let t = x - y * 0.30;
            let head = (-((t - 0.66) / 0.07).powi(2)).exp();
            let tail = if t < 0.66 {
                (1.0 - (0.66 - t) / 0.45).clamp(0.0, 1.0) * 0.6
            } else {
                0.0
            };
            (pick(t), head.max(tail).max(0.06))
        }
        24 => {
            let d1 = ((x - 0.27).powi(2) + ((y - 0.35) * 0.42).powi(2)).sqrt();
            let d2 = ((x - 0.72).powi(2) + ((y - 0.62) * 0.42).powi(2)).sqrt();
            let i1 = (-d1 * 9.0).exp();
            let i2 = (-d2 * 9.0).exp();
            let c = if st.dazzle {
                if i1 > i2 {
                    rainbow(0.02 + d1)
                } else {
                    rainbow(0.55 + d2)
                }
            } else {
                base
            };
            (c, i1.max(i2).max(0.05))
        }
        _ => (pick(x), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Loop period of the animated RGB preview (`speed` 0..=4 → 6.0 s .. 2.0 s).
pub fn rgb_period_ms(st: &KeyboardRgbState) -> u64 {
    6000 - 1000 * st.speed.min(4) as u64
}

/// Animated per-key lighting frame at loop phase `p ∈ [0, 1)` — the live
/// counterpart of [`key_rgb`] (every mode is periodic in `p`).
pub fn key_rgb_at(st: &KeyboardRgbState, x: f32, y: f32, seed: u8, p: f32) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let bri = 0.40 + 0.60 * (st.brightness.min(4) as f32 / 4.0);
    let base = tuple_rgb(st.color);
    let rainbow = |h: f32| hsv(h, 0.74, 1.0);
    let pick = |h: f32| if st.dazzle { rainbow(h) } else { base };
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let wave = |v: f32| 0.5 + 0.5 * (v * TAU).sin();
    let (col, int) = match st.mode {
        1 => (pick(x * 0.85), 1.0),
        2 => (pick(x * 0.85), 0.12 + 0.88 * (0.5 - 0.5 * (p * TAU).cos())),
        3 => (hsv(0.52 + x * 0.42 + y * 0.06 + p, 0.80, 1.0), 0.95),
        4 => {
            if st.dazzle {
                (rainbow(x * 1.05 + y * 0.06 - p), 1.0)
            } else {
                (base, 0.22 + 0.78 * wave(x * 1.4 - p))
            }
        }
        5 => {
            let ring = 0.5 + 0.5 * ((dist * 3.0 - p) * TAU).cos();
            (
                pick(dist * 1.6 - p),
                0.12 + 0.88 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        }
        6 => {
            let f = p * 6.0 + (hash32(seed as u32 + 0x51) % 100) as f32 / 100.0;
            let step = f.floor() as u32;
            let fr = f - f.floor();
            let h = hash32(seed as u32 + 0x9e37 + step.wrapping_mul(977));
            let lit = h.is_multiple_of(5);
            (
                pick((h % 360) as f32 / 360.0),
                if lit { 1.0 - fr * 0.85 } else { 0.12 },
            )
        }
        8 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(seed, 9 | 14 | 15 | 21) {
                    0.25 + 0.75 * pulse
                } else {
                    0.10
                },
            )
        }
        11 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU;
            (rainbow(ang + dist * 0.6 + p), 0.95)
        }
        16 => {
            let h = hash32(seed as u32 + 0x9e37);
            let tw = wave((h % 1000) as f32 / 1000.0 + p);
            (rainbow((h % 997) as f32 / 997.0 + p), 0.45 + 0.55 * tw)
        }
        18 => {
            let t = x - y * 0.30;
            let c = -0.35 + p * 1.7;
            let head = (-((t - c) / 0.07).powi(2)).exp();
            let tail = if t < c {
                (1.0 - (c - t) / 0.45).clamp(0.0, 1.0) * 0.6
            } else {
                0.0
            };
            (pick(t - p), head.max(tail).max(0.06))
        }
        24 => {
            let burst = |cx: f32, cy: f32, ph: f32| {
                let q = (p + ph).rem_euclid(1.0);
                let d = ((x - cx).powi(2) + ((y - cy) * 0.42).powi(2)).sqrt();
                let r = q * 0.42;
                ((-((d - r) / 0.05).powi(2)).exp() * (1.0 - q), d)
            };
            let (i1, d1) = burst(0.27, 0.35, 0.0);
            let (i2, d2) = burst(0.72, 0.62, 0.5);
            let c = if st.dazzle {
                if i1 > i2 {
                    rainbow(0.02 + d1)
                } else {
                    rainbow(0.55 + d2)
                }
            } else {
                base
            };
            (c, i1.max(i2).max(0.05))
        }
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

// ── Remap catalog ────────────────────────────────────────────────────────────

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
