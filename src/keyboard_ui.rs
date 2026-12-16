//! Interactive Hall Effect keyboard layouts, vector chassis preview, keycode
//! formatting, and RGB metadata for **Akko MOD 007 HE (75%)** and
//! **MonsGeek FUN60 PRO (60%)**.

use std::f32::consts::TAU;

use gpui::{
    AnyElement, Background, Bounds, BoxShadow, Div, FontWeight, PathBuilder, Rgba, SharedString,
    Size, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
};

use crate::device::{KeyboardLayoutKind, KeyboardProtocol, KeyboardRgbState, KeyboardState};
use crate::theme::{ACCENT, TEXT_3, label};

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
    if um10 % 10 == 0 {
        format!("{}.{}", um10 / 100, (um10 % 100) / 10)
    } else {
        format!("{}.{:02}", um10 / 100, um10 % 100)
    }
}

/// Curated RGB effect modes supported across Akko MOD 007 HE & MonsGeek FUN60 PRO.
pub const KB_RGB_MODES: &[(u8, &'static str)] = &[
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
pub const RK_SINGLE_MODES: &[(u8, &'static str)] = &[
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
pub const RK_RGB_MODES: &[(u8, &'static str)] = &[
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

#[allow(dead_code)]
pub fn rgb_mode_i18n_key(mode: u8) -> &'static str {
    KB_RGB_MODES
        .iter()
        .find(|&&(id, _)| id == mode)
        .map(|&(_, k)| k)
        .unwrap_or("kb.rgb_mode_custom")
}

pub const KB_RGB_SWATCHES: &[(u8, u8, u8)] = &[
    (0x38, 0x98, 0xFF), // GearApp Blue
    (0x00, 0xE5, 0xFF), // Cyan Ice
    (0x34, 0xD3, 0x99), // Mint Green
    (0xA7, 0x8B, 0xFA), // Violet
    (0xF4, 0x72, 0xB6), // Pink
    (0xFF, 0x3B, 0x30), // Crimson Red
    (0xFF, 0x95, 0x00), // Amber Orange
    (0xFF, 0xD6, 0x0A), // Gold Yellow
    (0xFF, 0xFF, 0xFF), // Pure White
];

/// Media remap targets (`(label, 4-byte RongYuan keymap entry)`).
pub const KB_REMAP_MEDIA: &[(&'static str, [u8; 4])] = &[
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

/// Rapid Trigger / ultra-sensitive cyan.
pub const RT_CYAN: Rgba = c8(0x22, 0xd3, 0xee);
/// Medium-sensitivity soft blue.
pub const HEAT_MID: Rgba = c8(0x60, 0xa5, 0xfa);
/// Lightly-tuned muted blue.
pub const HEAT_SOFT: Rgba = c8(0x81, 0x93, 0xb8);
/// Factory default (>= 2.0 mm) dim graphite.
pub const HEAT_DEFAULT: Rgba = c8(0x4a, 0x52, 0x63);
/// Deep recessed switch plate.
pub const PLATE: Rgba = c8(0x09, 0x0b, 0x0f);
pub const ALPHA_FACE: Rgba = c8(0x2a, 0x30, 0x3c);
pub const ALPHA_SKIRT: Rgba = c8(0x18, 0x1c, 0x24);
pub const MOD_FACE: Rgba = c8(0x1f, 0x24, 0x2e);
pub const MOD_SKIRT: Rgba = c8(0x12, 0x15, 0x1b);
pub const ACCENT_FACE: Rgba = c8(0x2c, 0x3b, 0x58);
pub const ACCENT_SKIRT: Rgba = c8(0x19, 0x22, 0x35);
pub const CASE_TOP: Rgba = c8(0x2d, 0x33, 0x3e);
pub const CASE_BOTTOM: Rgba = c8(0x19, 0x1d, 0x25);
pub const CASE_LIP: Rgba = c8(0x0a, 0x0c, 0x10);

pub fn wa(a: f32) -> Rgba {
    Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a,
    }
}

pub fn ba(a: f32) -> Rgba {
    Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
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

/// Subtle accent caps (Esc / Enter).
pub fn is_accent_key(cap: &KeyCapDef) -> bool {
    matches!(cap.hid_code, 40 | 41)
}

/// `(face, skirt, legend)` colors for a keycap.
pub fn keycap_palette(cap: &KeyCapDef) -> (Rgba, Rgba, Rgba) {
    if is_accent_key(cap) {
        (ACCENT_FACE, ACCENT_SKIRT, c8(0xb4, 0xcf, 0xff))
    } else if is_modifier(cap) {
        (MOD_FACE, MOD_SKIRT, c8(0xa3, 0xaa, 0xb8))
    } else {
        (ALPHA_FACE, ALPHA_SKIRT, c8(0xe8, 0xeb, 0xf0))
    }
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
        .fold((0.0, 0.0), |acc, v| if v.0 + v.1 > acc.0 + acc.1 { v } else { acc })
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

// ── Heatmap ──────────────────────────────────────────────────────────────────

/// Actuation heat color: `<=0.40` cyan, `<=1.00` soft blue, `<2.00` muted, default graphite.
pub fn heat_color(ap_um10: u16) -> Rgba {
    match ap_um10 {
        0..=40 => RT_CYAN,
        41..=100 => HEAT_MID,
        101..=199 => HEAT_SOFT,
        _ => HEAT_DEFAULT,
    }
}

/// `0.40 mm` or `0.40 – 2.00 mm` when the scope holds mixed values.
pub fn format_mm_range(lo: u16, hi: u16) -> String {
    if lo == hi {
        format_mm(lo)
    } else {
        format!(
            "{}.{:02} – {}.{:02} mm",
            lo / 100,
            lo % 100,
            hi / 100,
            hi % 100
        )
    }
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
        let c = kb.per_key_rgb.get(slot as usize).copied().unwrap_or((0, 0, 0));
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
    key_rgb_rk_at(&kb.rgb, kb.supports_rgb_color, kb.max_brightness, x, y, slot, 0.0)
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
            (pick(dist * 1.6 - p), 0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0))
        }
        3 | 5 | 10 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU - p;
            (pick(ang + dist * 0.5), 0.25 + 0.75 * (0.5 + 0.5 * (ang * TAU * 2.0).cos()))
        }
        4 => (pick(x * 1.1 - p), 0.22 + 0.78 * (0.5 + 0.5 * ((x - p) * TAU * 1.5).sin())),
        6 => {
            let phase = ((hash % 1000) as f32 / 1000.0 + p).fract();
            let sparkle = (-((phase - 0.2) / 0.12).powi(2)).exp();
            (pick((hash % 360) as f32 / 360.0 + p), 0.12 + 0.88 * sparkle)
        }
        7 | 8 | 19 => (pick(y * 0.8 + x * 0.2 - p), 0.40 + 0.60 * (0.5 + 0.5 * ((y - p) * TAU).sin())),
        9 | 11 | 12 => {
            let band = 0.5 + 0.5 * ((x * 2.2 + y * 0.9 - p * 2.0) * TAU).sin();
            (pick(x + y * 0.4 - p), 0.20 + 0.80 * band)
        }
        13 => {
            let t = (x + y * 0.6) * 0.8 - p;
            (pick(t), 0.25 + 0.75 * (0.5 + 0.5 * (t * TAU * 1.4).sin()))
        }
        20 => (pick(0.55 + x * 0.2), if matches!(slot, 9 | 14 | 15 | 21) { 0.12 } else { 0.95 }),
        21 => (pick(0.55 + x * 0.2), if matches!(slot, 9 | 14 | 15 | 21) { 1.0 } else { 0.12 }),
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Ambient plate/underglow tint for any keyboard (`None` when off).
pub fn rgb_ambient_for(kb: &KeyboardState) -> Option<(Rgba, f32)> {
    if kb.proto != KeyboardProtocol::RoyalKludge {
        return rgb_ambient(&kb.rgb);
    }
    let st = &kb.rgb;
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let max_b = kb.max_brightness.max(1) as f32;
    let bri = 0.35 + 0.65 * (st.brightness.min(kb.max_brightness) as f32 / max_b);
    let tint = if !kb.supports_rgb_color {
        c8(0xDC, 0xEE, 0xFF)
    } else if st.dazzle || matches!(st.mode, 1 | 5 | 15 | 19) {
        c8(0x6d, 0x8c, 0xff)
    } else {
        tuple_rgb(st.color)
    };
    Some((tint, bri))
}

/// 8-sample color strip previewing an effect for any keyboard.
pub fn effect_strip_for(kb: &KeyboardState, mode: u8) -> Vec<Rgba> {
    if kb.proto != KeyboardProtocol::RoyalKludge {
        return effect_strip(&kb.rgb, mode);
    }
    let mut probe = kb.clone();
    probe.rgb.mode = mode;
    probe.rgb.brightness = kb.max_brightness;
    (0..8)
        .map(|i| {
            let x = i as f32 / 7.0;
            key_rgb_for(&probe, x, 0.5, (i * 13) as u8)
                .map(|(c, int)| mix(c8(0x20, 0x24, 0x2c), c, 0.25 + 0.75 * int))
                .unwrap_or(c8(0x2a, 0x2f, 0x39))
        })
        .collect()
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
            (pick(dist * 1.6), 0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0))
        }
        6 => (
            pick((hash % 360) as f32 / 360.0),
            if hash % 5 == 0 { 1.0 } else { 0.14 },
        ),
        8 => (
            pick(0.55 + x * 0.2),
            if matches!(seed, 9 | 14 | 15 | 21) { 1.0 } else { 0.10 },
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
            (pick(dist * 1.6 - p), 0.12 + 0.88 * ring * (1.0 - dist).clamp(0.2, 1.0))
        }
        6 => {
            let f = p * 6.0 + (hash32(seed as u32 + 0x51) % 100) as f32 / 100.0;
            let step = f.floor() as u32;
            let fr = f - f.floor();
            let h = hash32(seed as u32 + 0x9e37 + step.wrapping_mul(977));
            let lit = h % 5 == 0;
            (pick((h % 360) as f32 / 360.0), if lit { 1.0 - fr * 0.85 } else { 0.12 })
        }
        8 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (pick(0.55 + x * 0.2), if matches!(seed, 9 | 14 | 15 | 21) { 0.25 + 0.75 * pulse } else { 0.10 })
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
            let tail = if t < c { (1.0 - (c - t) / 0.45).clamp(0.0, 1.0) * 0.6 } else { 0.0 };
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
                if i1 > i2 { rainbow(0.02 + d1) } else { rainbow(0.55 + d2) }
            } else {
                base
            };
            (c, i1.max(i2).max(0.05))
        }
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Ambient plate/underglow tint for the current effect (`None` when off).
pub fn rgb_ambient(st: &KeyboardRgbState) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let bri = 0.40 + 0.60 * (st.brightness.min(4) as f32 / 4.0);
    let multi = st.dazzle || matches!(st.mode, 3 | 11 | 16);
    let tint = if multi {
        c8(0x6d, 0x8c, 0xff)
    } else {
        tuple_rgb(st.color)
    };
    Some((tint, bri))
}

/// 8-sample color strip previewing an effect (for effect picker cards).
pub fn effect_strip(st: &KeyboardRgbState, mode: u8) -> Vec<Rgba> {
    let probe = KeyboardRgbState {
        mode,
        brightness: 4,
        ..*st
    };
    (0..8)
        .map(|i| {
            let x = i as f32 / 7.0;
            key_rgb(&probe, x, 0.5, (i * 13) as u8)
                .map(|(c, int)| mix(c8(0x20, 0x24, 0x2c), c, 0.25 + 0.75 * int))
                .unwrap_or(c8(0x2a, 0x2f, 0x39))
        })
        .collect()
}

// ── Remap catalog ────────────────────────────────────────────────────────────

/// Mouse button & scroll matrix entries verified against Akko Cloud Driver (`to` table).
#[allow(dead_code)]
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
#[allow(dead_code)]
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

// ── Hardware render primitives ───────────────────────────────────────────────

/// Soft horizontal elliptical floor glow (gaussian shadow — zero banding).
pub fn floor_glow(w: f32, h: f32, tint: Rgba, alpha: f32) -> Div {
    div()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .rounded_full()
        .shadow(vec![
            BoxShadow::new(px(0.0), px(0.0), tint.alpha(alpha).into())
                .blur_radius(px(h * 1.5))
                .spread_radius(px(h * 0.10)),
        ])
}

/// CNC-machined MOD 007 HE rotary knob with knurled ring and milled cap.
pub fn rotary_knob(size: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let (cx, cy) = (ox + w * 0.5, oy + h * 0.5);
            let r = (w.min(h) * 0.5 - 1.0).max(3.0);
            let circle = |rr: f32| {
                Bounds::new(
                    point(px(cx - rr), px(cy - rr)),
                    Size::new(px(rr * 2.0), px(rr * 2.0)),
                )
            };
            window.paint_quad(fill(circle(r + 1.0), ba(0.65)).corner_radii(px(r + 1.0)));
            window.paint_quad(
                fill(
                    circle(r),
                    linear_gradient(
                        155.0,
                        linear_color_stop(c8(0x66, 0x6d, 0x7b), 0.0),
                        linear_color_stop(c8(0x20, 0x24, 0x2c), 1.0),
                    ),
                )
                .corner_radii(px(r)),
            );
            let stroke_w = (r * 0.06).clamp(0.6, 1.4);
            let mut light = PathBuilder::stroke(px(stroke_w));
            let mut dark = PathBuilder::stroke(px(stroke_w));
            let n = 44;
            for i in 0..n {
                let a = i as f32 / n as f32 * TAU;
                let (s, c) = a.sin_cos();
                let p0 = point(px(cx + c * r * 0.80), px(cy + s * r * 0.80));
                let p1 = point(px(cx + c * r * 0.97), px(cy + s * r * 0.97));
                let pb = if i % 2 == 0 { &mut light } else { &mut dark };
                pb.move_to(p0);
                pb.line_to(p1);
            }
            if let Ok(p) = light.build() {
                window.paint_path(p, wa(0.17));
            }
            if let Ok(p) = dark.build() {
                window.paint_path(p, ba(0.40));
            }
            let ri = r * 0.66;
            window.paint_quad(
                fill(
                    circle(ri),
                    linear_gradient(
                        200.0,
                        linear_color_stop(c8(0x50, 0x56, 0x63), 0.0),
                        linear_color_stop(c8(0x1b, 0x1f, 0x26), 1.0),
                    ),
                )
                .corner_radii(px(ri))
                .border_widths(px(1.0))
                .border_color(wa(0.16)),
            );
            let rd = ri * 0.36;
            window.paint_quad(
                fill(circle(rd), c8(0x15, 0x18, 0x1e))
                    .corner_radii(px(rd))
                    .border_widths(px(1.0))
                    .border_color(wa(0.07)),
            );
            let dot = (r * 0.085).max(1.1);
            window.paint_quad(
                fill(
                    Bounds::new(
                        point(px(cx - dot), px(cy - ri * 0.80 - dot)),
                        Size::new(px(dot * 2.0), px(dot * 2.0)),
                    ),
                    wa(0.80),
                )
                .corner_radii(px(dot)),
            );
        },
    )
    .size(px(size))
    .flex_none()
    .into_any_element()
}

/// Small sculpted 2-tier keycap with a legend (pair diagrams, remap preview).
pub fn ui_keycap(
    text: impl Into<SharedString>,
    w: f32,
    h: f32,
    font: f32,
    legend: Rgba,
    ring: Option<Rgba>,
) -> Div {
    let lip = (h * 0.12).max(3.0);
    let mut sh =
        vec![BoxShadow::new(px(0.0), px(1.5), ba(0.6).into()).blur_radius(px(3.0))];
    if let Some(c) = ring {
        sh.push(
            BoxShadow::new(px(0.0), px(0.0), c.alpha(0.40).into())
                .blur_radius(px(10.0))
                .spread_radius(px(-1.0)),
        );
    }
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(7.0))
        .bg(ALPHA_SKIRT)
        .shadow(sh)
        .child(
            div()
                .absolute()
                .top(px(1.0))
                .left(px(2.5))
                .right(px(2.5))
                .bottom(px(lip))
                .rounded(px(5.5))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(lighten(ALPHA_FACE, 0.06), 0.0),
                    linear_color_stop(ALPHA_FACE, 1.0),
                ))
                .border_1()
                .border_color(ring.unwrap_or(wa(0.06)))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(label(text, font, legend).font_weight(FontWeight::SEMIBOLD)),
        )
}

fn mini_keycap(
    cap: &KeyCapDef,
    w: f32,
    h: f32,
    scale: f32,
    lit: Option<(Rgba, f32)>,
    legend_sz: Option<f32>,
) -> Div {
    let (face, skirt, legend) = keycap_palette(cap);
    let r = (2.1 * scale).clamp(1.4, 7.0);
    let lip = (h * 0.13).max(1.2);
    let inset = (h * 0.075).max(0.8);
    let mut top = lighten(face, 0.05);
    let mut bot = face;
    let mut lc = legend.alpha(0.82);
    let mut sh = vec![
        BoxShadow::new(px(0.0), px((0.7 * scale).max(0.6)), ba(0.6).into())
            .blur_radius(px((1.2 * scale).max(1.0))),
    ];
    if let Some((c, i)) = lit {
        top = mix(top, c, 0.10 * i);
        bot = mix(face, c, 0.26 * i);
        lc = mix(legend, c, 0.55 * i);
        sh.push(
            BoxShadow::new(px(0.0), px(0.8 * scale), c.alpha(0.55 * i).into())
                .blur_radius(px(3.5 * scale)),
        );
    }
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .rounded(px(r))
        .bg(skirt)
        .shadow(sh)
        .child(
            div()
                .absolute()
                .top(px(inset * 0.5))
                .left(px(inset))
                .right(px(inset))
                .bottom(px(lip))
                .rounded(px(r * 0.8))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(top, 0.0),
                    linear_color_stop(bot, 1.0),
                ))
                .border_1()
                .border_color(wa(0.045))
                .when_some(legend_sz, |d, sz| {
                    let s = if cap.legend.chars().count() > 3 { sz * 0.78 } else { sz };
                    d.flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .child(label(cap.legend, s, lc).font_weight(FontWeight::MEDIUM))
                }),
        )
}

/// Studio-grade 2.5D hardware render of an Akko MOD 007 HE (75% + knob) or
/// MonsGeek FUN60 PRO (60%): CNC aluminum case with lit top chamfer and a
/// darker base lip, recessed plate, two-tone sculpted PBT caps and a per-key
/// Live-RGB frame matching `kb.rgb`.
pub fn keyboard_chassis_preview(kb: &KeyboardState, scale: f32) -> AnyElement {
    let has_knob = kb.layout == KeyboardLayoutKind::Layout75;
    let is_wide_75 = matches!(
        kb.layout,
        KeyboardLayoutKind::Layout75 | KeyboardLayoutKind::Layout75Compact84
    );
    let body_w = (if is_wide_75 { 216.0 } else { 196.0 }) * scale;
    let case_pad = 6.0 * scale;
    let plate_pad = 3.0 * scale;
    let lip = (2.8 * scale).max(2.0);
    let gap = (1.45 * scale).max(1.0);
    let rows = layout_rows(kb);
    let m = board_metrics(rows, body_w - 2.0 * (case_pad + plate_pad), gap, 0.94);
    let n_rows = (rows.len().max(2) - 1) as f32;
    let legend_sz = (m.unit >= 22.0).then(|| (m.unit * 0.25).clamp(7.0, 12.0));

    let row_els: Vec<AnyElement> = rows
        .iter()
        .enumerate()
        .map(|(r_ix, row)| {
            let mut x = 0.0_f32;
            let mut r = div()
                .w(px(m.board_w))
                .flex()
                .items_center()
                .gap(px(gap));
            for cap in row.iter() {
                x += cap.gap_before_u * m.unit;
                let kw = key_width(cap, &m);
                let xf = (x + kw * 0.5) / m.board_w.max(1.0);
                x += kw + gap;
                let lit = key_rgb_for(kb, xf, r_ix as f32 / n_rows, cap.slot);
                r = r.child(
                    mini_keycap(cap, kw, m.key_h, scale, lit, legend_sz)
                        .when(cap.gap_before_u > 0.0, |d| d.ml(px(cap.gap_before_u * m.unit))),
                );
            }
            if has_knob && r_ix == 0 {
                r = r.child(div().flex_1()).child(rotary_knob(m.key_h));
            }
            r.into_any_element()
        })
        .collect();

    let ambient = rgb_ambient_for(kb);
    let plate_bg: Background = match ambient {
        Some((tint, ti)) => linear_gradient(
            180.0,
            linear_color_stop(PLATE, 0.0),
            linear_color_stop(mix(PLATE, tint, 0.24 * ti), 1.0),
        ),
        None => PLATE.into(),
    };
    let plate = div()
        .w(px(m.board_w + 2.0 * plate_pad))
        .p(px(plate_pad))
        .rounded(px(4.5 * scale))
        .bg(plate_bg)
        .shadow(vec![
            BoxShadow::new(px(0.0), px(1.2 * scale), ba(0.9).into())
                .blur_radius(px(3.0 * scale))
                .inset(),
        ])
        .flex()
        .flex_col()
        .gap(px(gap))
        .children(row_els);

    let case = div()
        .relative()
        .p(px(case_pad))
        .rounded(px(9.0 * scale))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(CASE_TOP, 0.0),
            linear_color_stop(CASE_BOTTOM, 1.0),
        ))
        .border_1()
        .border_color(wa(0.06))
        .child(
            div()
                .absolute()
                .top_0()
                .left(px(10.0 * scale))
                .right(px(10.0 * scale))
                .h(px(1.0))
                .bg(wa(0.16)),
        )
        .child(plate);

    let mut shadows = vec![
        BoxShadow::new(px(0.0), px(14.0 * scale), ba(0.62).into())
            .blur_radius(px(26.0 * scale))
            .spread_radius(px(-6.0 * scale)),
        BoxShadow::new(px(0.0), px(3.0 * scale), ba(0.55).into()).blur_radius(px(6.0 * scale)),
    ];
    if let Some((tint, ti)) = ambient {
        shadows.push(
            BoxShadow::new(px(0.0), px(8.0 * scale), tint.alpha(0.26 * ti).into())
                .blur_radius(px(30.0 * scale))
                .spread_radius(px(-4.0 * scale)),
        );
    }
    div()
        .relative()
        .flex_none()
        .pb(px(lip))
        .rounded(px(10.0 * scale))
        .bg(CASE_LIP)
        .shadow(shadows)
        .child(case)
        .into_any_element()
}

// ── Switch cross-section visualizer ──────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
pub struct SwitchViz {
    pub travel_max: u16,
    pub actuation: u16,
    pub rt_on: bool,
    pub rt_press: u16,
    pub rt_release: u16,
    pub dz_bottom: u16,
    pub dz_top: u16,
}

/// Vertical Hall Effect switch cross-section: sliding keycap + stem, 0–4 mm
/// travel gauge, blue actuation line, cyan Rapid Trigger ↓/↑ bands and the
/// hatched bottom deadzone — all redrawn instantly from live values.
pub fn switch_visualizer(v: SwitchViz, w: f32, h: f32) -> AnyElement {
    let travel = v.travel_max.max(100) as f32;
    let cap_h = (h * 0.13).clamp(16.0, 30.0);
    let housing_h = (h * 0.13).clamp(16.0, 30.0);
    let g_top = cap_h + 12.0;
    let g_bot = h - housing_h - 8.0;
    let ymm = move |um: f32| g_top + (um / travel).clamp(0.0, 1.0) * (g_bot - g_top);
    let sx = w * 0.30;
    let cap_w = (w * 0.38).min(126.0);
    let rail_x = w * 0.64;
    let ap = v.actuation as f32;
    let ap_y = ymm(ap);

    let mut labels: Vec<AnyElement> = Vec::new();
    let mm_max = (travel / 100.0).round() as i32;
    for mm in 0..=mm_max {
        let y = ymm(mm as f32 * 100.0);
        labels.push(
            div()
                .absolute()
                .right(px(2.0))
                .top(px(y - 7.0))
                .child(label(format!("{mm}"), 10.0, TEXT_3))
                .into_any_element(),
        );
    }
    labels.push(
        div()
            .absolute()
            .left(px(rail_x + 22.0))
            .top(px(ap_y - 8.0))
            .child(
                label(format_mm_compact(v.actuation), 11.5, ACCENT)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .into_any_element(),
    );

    let paint = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let p = |x: f32, y: f32| point(px(ox + x), px(oy + y));
            let rect = |x: f32, y: f32, rw: f32, rh: f32| {
                Bounds::new(p(x, y), Size::new(px(rw.max(0.0)), px(rh.max(0.0))))
            };
            // Stem (drawn first; the housing hides its lower part).
            window.paint_quad(
                fill(rect(sx - 4.5, ap_y, 9.0, g_bot + 4.0 - ap_y), c8(0xc4, 0xcc, 0xd9))
                    .corner_radii(px(2.0)),
            );
            // Housing + top plate + PCB with hall sensor.
            let hw = cap_w * 0.86;
            window.paint_quad(
                fill(
                    rect(sx - hw * 0.5, g_bot + 3.0, hw, housing_h),
                    linear_gradient(
                        180.0,
                        linear_color_stop(c8(0x2d, 0x33, 0x3e), 0.0),
                        linear_color_stop(c8(0x14, 0x17, 0x1d), 1.0),
                    ),
                )
                .corner_radii(px(4.0)),
            );
            window.paint_quad(
                fill(rect(sx - cap_w * 0.62, g_bot + 1.0, cap_w * 1.24, 3.0), c8(0x3c, 0x43, 0x50))
                    .corner_radii(px(1.5)),
            );
            let mag_y = g_bot + 6.0 + (housing_h - 13.0).max(2.0) * (ap / travel).clamp(0.0, 1.0);
            window.paint_quad(
                fill(rect(sx - 7.0, mag_y, 14.0, 3.0), c8(0xef, 0x44, 0x44).alpha(0.9))
                    .corner_radii(px(1.0)),
            );
            window.paint_quad(
                fill(rect(sx - 7.0, mag_y + 3.0, 14.0, 3.0), c8(0x3b, 0x82, 0xf6).alpha(0.9))
                    .corner_radii(px(1.0)),
            );
            window.paint_quad(fill(
                rect(sx - cap_w * 0.62, h - 4.0, cap_w * 1.24, 2.0),
                c8(0x1d, 0x3b, 0x2f),
            ));
            window.paint_quad(
                fill(rect(sx - 6.0, h - 7.0, 12.0, 3.0), c8(0x34, 0xd3, 0x99).alpha(0.85))
                    .corner_radii(px(1.0)),
            );

            // Ghost keycap at rest.
            let trap = |bottom: f32| {
                let top = bottom - cap_h;
                [
                    p(sx - cap_w * 0.5, bottom),
                    p(sx + cap_w * 0.5, bottom),
                    p(sx + cap_w * 0.38, top),
                    p(sx - cap_w * 0.38, top),
                ]
            };
            if ap > travel * 0.08 {
                let pts = trap(ymm(0.0));
                let mut g = PathBuilder::stroke(px(1.0));
                g.move_to(pts[0]);
                for pt in &pts[1..] {
                    g.line_to(*pt);
                }
                g.close();
                if let Ok(path) = g.build() {
                    window.paint_path(path, wa(0.10));
                }
            }
            // Live keycap at actuation depth.
            let pts = trap(ap_y);
            let mut kp = PathBuilder::fill();
            kp.move_to(pts[0]);
            for pt in &pts[1..] {
                kp.line_to(*pt);
            }
            kp.close();
            if let Ok(path) = kp.build() {
                window.paint_path(
                    path,
                    linear_gradient(
                        180.0,
                        linear_color_stop(c8(0x41, 0x49, 0x59), 0.0),
                        linear_color_stop(c8(0x23, 0x28, 0x31), 1.0),
                    ),
                );
            }
            let mut hl = PathBuilder::stroke(px(1.2));
            hl.move_to(p(sx - cap_w * 0.36, ap_y - cap_h + 1.0));
            hl.line_to(p(sx + cap_w * 0.36, ap_y - cap_h + 1.0));
            if let Ok(path) = hl.build() {
                window.paint_path(path, wa(0.24));
            }

            // Travel rail + 0.5 mm ticks (left of rail).
            window.paint_quad(
                fill(rect(rail_x - 1.5, g_top, 3.0, g_bot - g_top), wa(0.10)).corner_radii(px(1.5)),
            );
            let steps = (travel / 50.0).round() as i32;
            for i in 0..=steps {
                let y = ymm(i as f32 * 50.0);
                let major = i % 2 == 0;
                let tw = if major { 9.0 } else { 5.0 };
                window.paint_quad(fill(
                    rect(rail_x - 4.0 - tw, y - 0.5, tw, 1.0),
                    wa(if major { 0.30 } else { 0.14 }),
                ));
            }
            // Top deadzone.
            if v.dz_top > 0 {
                let y1 = ymm(v.dz_top as f32);
                window.paint_quad(
                    fill(rect(rail_x - 12.0, g_top, 24.0, y1 - g_top), c8(0x8b, 0x93, 0xa5).alpha(0.16))
                        .corner_radii(px(2.0)),
                );
            }
            // Bottom deadzone (hatched).
            if v.dz_bottom > 0 {
                let y0 = ymm(travel - v.dz_bottom as f32);
                window.paint_quad(
                    fill(rect(rail_x - 12.0, y0, 24.0, g_bot - y0), c8(0x8b, 0x93, 0xa5).alpha(0.18))
                        .corner_radii(px(2.0)),
                );
                let mut yy = y0 + 2.0;
                while yy < g_bot - 0.5 {
                    window.paint_quad(fill(rect(rail_x - 12.0, yy, 24.0, 1.0), wa(0.10)));
                    yy += 3.0;
                }
            }
            // Rapid Trigger bands: ↓ press (solid) and ↑ release (soft).
            if v.rt_on {
                let pe = ymm((ap + v.rt_press as f32).min(travel));
                let rs = ymm((ap - v.rt_release as f32).max(0.0));
                window.paint_quad(
                    fill(rect(rail_x + 4.0, ap_y, 5.0, (pe - ap_y).max(2.0)), RT_CYAN.alpha(0.92))
                        .corner_radii(px(2.0)),
                );
                window.paint_quad(
                    fill(rect(rail_x + 11.0, rs, 5.0, (ap_y - rs).max(2.0)), RT_CYAN.alpha(0.45))
                        .corner_radii(px(2.0)),
                );
                let mut tri = PathBuilder::fill();
                let by = pe.max(ap_y + 2.0);
                tri.move_to(p(rail_x + 2.5, by + 1.0));
                tri.line_to(p(rail_x + 10.5, by + 1.0));
                tri.line_to(p(rail_x + 6.5, by + 5.5));
                tri.close();
                if let Ok(path) = tri.build() {
                    window.paint_path(path, RT_CYAN);
                }
                let mut up = PathBuilder::fill();
                let ty = rs.min(ap_y - 2.0);
                up.move_to(p(rail_x + 9.5, ty - 1.0));
                up.line_to(p(rail_x + 17.5, ty - 1.0));
                up.line_to(p(rail_x + 13.5, ty - 5.5));
                up.close();
                if let Ok(path) = up.build() {
                    window.paint_path(path, RT_CYAN.alpha(0.6));
                }
            }
            // Actuation line + glowing rail marker.
            window.paint_quad(fill(
                rect(sx + cap_w * 0.5 + 4.0, ap_y - 1.0, rail_x + 20.0 - (sx + cap_w * 0.5 + 4.0), 2.0),
                ACCENT.alpha(0.95),
            ));
            window.paint_quad(
                fill(rect(rail_x - 8.0, ap_y - 8.0, 16.0, 16.0), ACCENT.alpha(0.22)).corner_radii(px(8.0)),
            );
            window.paint_quad(
                fill(rect(rail_x - 4.5, ap_y - 4.5, 9.0, 9.0), ACCENT)
                    .corner_radii(px(4.5))
                    .border_widths(px(1.5))
                    .border_color(wa(0.9)),
            );
        },
    )
    .absolute()
    .inset_0();

    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_none()
        .child(paint)
        .children(labels)
        .into_any_element()
}
