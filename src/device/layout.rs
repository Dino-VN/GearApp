//! Pure physical keyboard matrix definitions and slot-lookup helpers.
//!
//! Layer 0 module: zero `gpui`, zero `hidapi`, zero provider dependencies.
//! Shared by both hardware providers (`src/providers/*`) and the UI (`src/ui/*`)
//! so protocol code never imports UI modules.

use super::keyboard::{KeyboardLayoutKind, KeyboardProtocol, KeyboardState};
use super::layout_gmk87::{
    GMK87_ROWS, GMK87_SLOT_KNOB_CCW, GMK87_SLOT_KNOB_CW, GMK87_SLOT_KNOB_PRESS,
};
use super::layout_sinowealth::{
    AULA_F68_ROWS, AULA_F87_ROWS, AULA_F99_PRO_ROWS, MCHOSE_G75_V2_ROWS, MCHOSE_G87_ROWS,
    MCHOSE_G87_V2_ROWS, MCHOSE_G98_PRO_ROWS, MCHOSE_G98_ROWS, MCHOSE_G98_V2_ROWS, MCHOSE_GX87_ROWS,
    MCHOSE_K87_ROWS, MCHOSE_KX75_ROWS, MCHOSE_X75_ROWS, MCHOSE_X75_V2_ROWS, MCHOSE_Z75_ROWS,
};

#[derive(Clone, Copy, Debug, PartialEq)]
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

pub(super) const fn k(legend: &'static str, hid_code: u8, width_u: f32, slot: u8) -> KeyCapDef {
    KeyCapDef {
        legend,
        hid_code,
        width_u,
        gap_before_u: 0.0,
        slot,
    }
}

pub(super) const fn kg(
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

/// 75% 80-key ANSI layout + top-right rotary knob (slot 84) — AULA F75 / F75 Pro.
/// Verified 1:1 against OEM `KB.ini`, OpenRGB, and real hardware matrix (`bIndex = col * 6 + row`).
pub const AULA_F75_ROWS: &[&[KeyCapDef]] = &[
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
        kg("Del", 76, 1.0, 0.25, 85),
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
        kg("↑", 82, 1.0, 0.25, 82),
        k("End", 77, 1.0, 88),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 11),
        k("Alt", 226, 1.25, 17),
        k("Space", 44, 6.25, 35),
        k("Fn", 0, 1.25, 53),
        k("Ctrl", 228, 1.25, 59),
        kg("←", 80, 1.0, 0.75, 77),
        k("↓", 81, 1.0, 83),
        k("→", 79, 1.0, 89),
    ],
];

/// 75% 82-key ANSI layout (no knob, no Right Alt, Ins/Del top-right) — MCHOSE G75 Pro.
/// Verified 1:1 against official MCHOSE Web Hub (`purify.es` `G75_Pro`) and `resist15/openrgb-mchose`
/// (`bIndex = col * 6 + row`, 6×16 = 96 slots; all 6 rows span exact 16.0U).
pub const MCHOSE_G75_PRO_ROWS: &[&[KeyCapDef]] = &[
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
        kg("Ins", 73, 1.0, 0.25, 78),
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
        k("PgUp", 75, 1.0, 92),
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
        k("PgDn", 78, 1.0, 93),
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
        k("Shift", 229, 1.75, 82),
        k("↑", 82, 1.0, 88),
        k("End", 77, 1.0, 94),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 11),
        k("Alt", 226, 1.25, 17),
        k("Space", 44, 6.25, 35),
        k("Fn", 0, 1.25, 53),
        k("Ctrl", 228, 1.25, 59),
        kg("←", 80, 1.0, 0.50, 83),
        k("↓", 81, 1.0, 89),
        k("→", 79, 1.0, 95),
    ],
];

/// 96% (1800-compact) 99-key ANSI layout (no knob, 1U Num0) — AULA F99 (`00 A4` / `00 9A` / `03 C3`).
/// Verified 1:1 against official vendor `f99-1/device.ini`, `f99-wired-wired/device.ini`,
/// OpenRGB `SinowealthKeyboard10cDevices.cpp`, and `papihaj/aula-f99-mood`
/// (`slot = col * 6 + row`, max slot 112, widest rows span exact 19.25U).
pub const AULA_F99_ROWS: &[&[KeyCapDef]] = &[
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
        kg("Home", 74, 1.0, 0.25, 90),
        k("End", 77, 1.0, 96),
        k("PgUp", 75, 1.0, 102),
        k("PgDn", 78, 1.0, 108),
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
        kg("Num", 83, 1.0, 0.25, 91),
        k("/", 84, 1.0, 97),
        k("*", 85, 1.0, 103),
        k("-", 86, 1.0, 109),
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
        kg("7", 95, 1.0, 0.25, 92),
        k("8", 96, 1.0, 98),
        k("9", 97, 1.0, 104),
        k("+", 87, 1.0, 110),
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
        kg("4", 92, 1.0, 0.25, 93),
        k("5", 93, 1.0, 99),
        k("6", 94, 1.0, 105),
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
        k("Shift", 229, 1.75, 82),
        kg("↑", 82, 1.0, 0.25, 88),
        k("1", 89, 1.0, 94),
        k("2", 90, 1.0, 100),
        k("3", 91, 1.0, 106),
        k("↵", 88, 1.0, 112),
    ],
    &[
        k("Ctrl", 224, 1.25, 5),
        k("Win", 227, 1.25, 11),
        k("Alt", 226, 1.25, 17),
        k("Space", 44, 6.25, 35),
        k("Alt", 230, 1.0, 53),
        k("Fn", 0, 1.0, 59),
        k("Ctrl", 228, 1.0, 65),
        kg("←", 80, 1.0, 0.25, 83),
        k("↓", 81, 1.0, 89),
        k("→", 79, 1.0, 95),
        k("0", 98, 1.0, 101),
        k(".", 99, 1.0, 107),
    ],
];

/// 75% ANSI 80-key layout + top-right rotary knob + 135x240 TFT screen — AULA S75 Pro (`0C45:800A` / `05AC:024F`).
/// Matrix/LED slot indices match community reverse-engineered `s75pro.ts` / `s75pro.layout.js` (Fn = slot 96).
/// Rows 3 and 4 are 15.00U wide, leaving the 1U right column for the vertical TFT screen.
pub const AULA_S75_PRO_ROWS: &[&[KeyCapDef]] = &[
    &[
        k("Esc", 41, 1.0, 1),
        kg("F1", 58, 1.0, 0.25, 2),
        k("F2", 59, 1.0, 3),
        k("F3", 60, 1.0, 4),
        k("F4", 61, 1.0, 5),
        kg("F5", 62, 1.0, 0.25, 6),
        k("F6", 63, 1.0, 7),
        k("F7", 64, 1.0, 8),
        k("F8", 65, 1.0, 9),
        kg("F9", 66, 1.0, 0.25, 10),
        k("F10", 67, 1.0, 11),
        k("F11", 68, 1.0, 12),
        k("F12", 69, 1.0, 13),
        kg("Del", 76, 1.0, 0.25, 119),
    ],
    &[
        k("`", 53, 1.0, 19),
        k("1", 30, 1.0, 20),
        k("2", 31, 1.0, 21),
        k("3", 32, 1.0, 22),
        k("4", 33, 1.0, 23),
        k("5", 34, 1.0, 24),
        k("6", 35, 1.0, 25),
        k("7", 36, 1.0, 26),
        k("8", 37, 1.0, 27),
        k("9", 38, 1.0, 28),
        k("0", 39, 1.0, 29),
        k("-", 45, 1.0, 30),
        k("=", 46, 1.0, 31),
        k("Bksp", 42, 2.0, 103),
        k("Home", 74, 1.0, 117),
    ],
    &[
        k("Tab", 43, 1.5, 37),
        k("Q", 20, 1.0, 38),
        k("W", 26, 1.0, 39),
        k("E", 8, 1.0, 40),
        k("R", 21, 1.0, 41),
        k("T", 23, 1.0, 42),
        k("Y", 28, 1.0, 43),
        k("U", 24, 1.0, 44),
        k("I", 12, 1.0, 45),
        k("O", 18, 1.0, 46),
        k("P", 19, 1.0, 47),
        k("[", 47, 1.0, 48),
        k("]", 48, 1.0, 49),
        k("\\", 49, 1.5, 67),
        k("End", 77, 1.0, 120),
    ],
    &[
        k("Caps", 57, 1.75, 55),
        k("A", 4, 1.0, 56),
        k("S", 22, 1.0, 57),
        k("D", 7, 1.0, 58),
        k("F", 9, 1.0, 59),
        k("G", 10, 1.0, 60),
        k("H", 11, 1.0, 61),
        k("J", 13, 1.0, 62),
        k("K", 14, 1.0, 63),
        k("L", 15, 1.0, 64),
        k(";", 51, 1.0, 65),
        k("'", 52, 1.0, 66),
        k("Enter", 40, 2.25, 85),
    ],
    &[
        k("Shift", 225, 2.25, 73),
        k("Z", 29, 1.0, 74),
        k("X", 27, 1.0, 75),
        k("C", 6, 1.0, 76),
        k("V", 25, 1.0, 77),
        k("B", 5, 1.0, 78),
        k("N", 17, 1.0, 79),
        k("M", 16, 1.0, 80),
        k(",", 54, 1.0, 81),
        k(".", 55, 1.0, 82),
        k("/", 56, 1.0, 83),
        k("Shift", 229, 1.75, 84),
        k("↑", 82, 1.0, 101),
    ],
    &[
        k("Ctrl", 224, 1.25, 91),
        k("Win", 227, 1.25, 92),
        k("Alt", 226, 1.25, 93),
        k("Space", 44, 6.25, 94),
        k("Alt", 230, 1.0, 95),
        k("Fn", 0, 1.0, 96),
        k("Ctrl", 228, 1.0, 98),
        k("←", 80, 1.0, 99),
        k("↓", 81, 1.0, 100),
        k("→", 79, 1.0, 102),
    ],
];

/// Return the physical keycap row table for a keyboard state.
pub fn layout_rows(kb: &KeyboardState) -> &'static [&'static [KeyCapDef]] {
    match kb.layout {
        KeyboardLayoutKind::Layout60 => FUN60_ROWS,
        KeyboardLayoutKind::Layout75Knob80 => AULA_F75_ROWS,
        KeyboardLayoutKind::LayoutTklAulaF87 => AULA_F87_ROWS,
        KeyboardLayoutKind::Layout96F99 => AULA_F99_ROWS,
        KeyboardLayoutKind::Layout96AulaF99Pro => AULA_F99_PRO_ROWS,
        KeyboardLayoutKind::Layout65AulaF68 => AULA_F68_ROWS,
        KeyboardLayoutKind::Layout75AulaS75Pro => AULA_S75_PRO_ROWS,
        KeyboardLayoutKind::Layout75NoKnob82 => MCHOSE_G75_PRO_ROWS,
        KeyboardLayoutKind::Layout75MchoseG75V2 => MCHOSE_G75_V2_ROWS,
        KeyboardLayoutKind::LayoutTklMchoseG87 => MCHOSE_G87_ROWS,
        KeyboardLayoutKind::LayoutTklMchoseG87V2 => MCHOSE_G87_V2_ROWS,
        KeyboardLayoutKind::Layout98MchoseG98 => MCHOSE_G98_ROWS,
        KeyboardLayoutKind::Layout98MchoseG98Pro => MCHOSE_G98_PRO_ROWS,
        KeyboardLayoutKind::Layout98MchoseG98V2 => MCHOSE_G98_V2_ROWS,
        KeyboardLayoutKind::LayoutTklMchoseGX87 => MCHOSE_GX87_ROWS,
        KeyboardLayoutKind::LayoutTklMchoseK87 => MCHOSE_K87_ROWS,
        KeyboardLayoutKind::Layout75MchoseKX75 => MCHOSE_KX75_ROWS,
        KeyboardLayoutKind::Layout75MchoseX75 => MCHOSE_X75_ROWS,
        KeyboardLayoutKind::Layout75MchoseX75V2 => MCHOSE_X75_V2_ROWS,
        KeyboardLayoutKind::Layout75MchoseZ75 => MCHOSE_Z75_ROWS,
        KeyboardLayoutKind::LayoutTklGmk87 => GMK87_ROWS,
        KeyboardLayoutKind::Layout75 => match kb.proto {
            KeyboardProtocol::Ry5088 => MOD007_RY_ROWS,
            _ => MOD007_YC_ROWS,
        },
        KeyboardLayoutKind::Layout75Compact84 => {
            if kb.rk_single_matrix {
                RK84_SINGLE_ROWS
            } else {
                RK84_RGB_ROWS
            }
        }
    }
}

/// Two-tone PBT split: alphanumerics + punctuation + space are "alpha" caps,
/// everything else (F-row, nav cluster, modifiers, arrows) is a darker "mod" cap.
#[allow(dead_code)]
pub fn is_modifier(cap: &KeyCapDef) -> bool {
    let c = cap.hid_code;
    !((4..=39).contains(&c) || (45..=56).contains(&c) || (89..=99).contains(&c) || c == 44)
}

/// Factory Layer-0 keymap entry for a physical key.
pub fn default_entry(cap: &KeyCapDef) -> [u8; 4] {
    if cap.hid_code == 0 {
        [10, 1, 0, 0]
    } else {
        [0, 0, cap.hid_code, 0]
    }
}

/// Build a 128-slot Layer-0 keymap populated with factory defaults for `rows`.
pub fn default_keymap_for_rows(rows: &[&[KeyCapDef]]) -> Vec<[u8; 4]> {
    let mut keymap = vec![[0u8; 4]; 128];
    for row in rows {
        for cap in *row {
            let idx = cap.slot as usize;
            if idx < keymap.len() {
                keymap[idx] = default_entry(cap);
            }
        }
    }
    keymap
}

/// Canonical factory Layer-0 keymap entry for a matrix `slot` on `kb`,
/// including non-row controls such as the AULA F75 rotary knob press (slot 84 = Mute)
/// and MCHOSE special volume/calc/shortcut slots.
pub fn default_slot_entry(kb: &KeyboardState, slot: u8) -> [u8; 4] {
    if kb.proto == KeyboardProtocol::AulaF75 && slot == 84 {
        return [3, 0, 226, 0];
    }
    match (kb.layout, slot) {
        (KeyboardLayoutKind::LayoutTklMchoseG87, 99)
        | (KeyboardLayoutKind::LayoutTklMchoseG87V2, 102)
        | (KeyboardLayoutKind::Layout98MchoseG98V2, 87) => return [3, 0, 226, 0],
        (KeyboardLayoutKind::Layout98MchoseG98V2, 85) => return [3, 0, 146, 1],
        (KeyboardLayoutKind::LayoutTklMchoseGX87, 84) => return [0, 8, 7, 0],
        (KeyboardLayoutKind::LayoutTklGmk87, GMK87_SLOT_KNOB_CCW) => return [3, 0, 234, 0],
        (KeyboardLayoutKind::LayoutTklGmk87, GMK87_SLOT_KNOB_PRESS) => return [3, 0, 226, 0],
        (KeyboardLayoutKind::LayoutTklGmk87, GMK87_SLOT_KNOB_CW) => return [3, 0, 233, 0],
        _ => {}
    }
    cap_for_slot(kb, slot)
        .map(|c| default_entry(&c))
        .unwrap_or([0; 4])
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

/// Find the physical matrix slot for a HID usage received from the host keyboard.
pub fn slot_for_hid(kb: &KeyboardState, code: u8) -> Option<u8> {
    layout_rows(kb)
        .iter()
        .flat_map(|r| r.iter())
        .find(|k| k.hid_code == code && code != 0)
        .map(|k| k.slot)
}

/// Look up the [`KeyCapDef`] for a given matrix slot on `kb`.
pub fn cap_for_slot(kb: &KeyboardState, slot: u8) -> Option<KeyCapDef> {
    layout_rows(kb)
        .iter()
        .flat_map(|r| r.iter())
        .find(|k| k.slot == slot)
        .copied()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn count_unique_slots(rows: &[&[KeyCapDef]]) -> usize {
        let mut seen = HashSet::new();
        let mut total = 0;
        for row in rows {
            for cap in *row {
                assert!(
                    seen.insert(cap.slot),
                    "duplicate matrix slot {} ({})",
                    cap.slot,
                    cap.legend
                );
                total += 1;
            }
        }
        total
    }

    #[test]
    fn layout_tables_have_expected_unique_slot_counts() {
        assert_eq!(count_unique_slots(FUN60_ROWS), 61);
        assert_eq!(count_unique_slots(MOD007_YC_ROWS), 82);
        assert_eq!(count_unique_slots(MOD007_RY_ROWS), 82);
        assert_eq!(count_unique_slots(RK84_RGB_ROWS), 84);
        assert_eq!(count_unique_slots(RK84_SINGLE_ROWS), 84);
        assert_eq!(count_unique_slots(AULA_F75_ROWS), 80);
        assert_eq!(count_unique_slots(AULA_F87_ROWS), 87);
        assert_eq!(count_unique_slots(AULA_F99_ROWS), 99);
        assert_eq!(count_unique_slots(AULA_F99_PRO_ROWS), 100);
        assert_eq!(count_unique_slots(AULA_F68_ROWS), 67);
        assert_eq!(count_unique_slots(MCHOSE_G75_PRO_ROWS), 82);
        assert_eq!(count_unique_slots(MCHOSE_G75_V2_ROWS), 81);
        assert_eq!(count_unique_slots(MCHOSE_G87_ROWS), 88);
        assert_eq!(count_unique_slots(MCHOSE_G87_V2_ROWS), 88);
        assert_eq!(count_unique_slots(MCHOSE_G98_ROWS), 99);
        assert_eq!(count_unique_slots(MCHOSE_G98_PRO_ROWS), 99);
        assert_eq!(count_unique_slots(MCHOSE_G98_V2_ROWS), 101);
        assert_eq!(count_unique_slots(MCHOSE_GX87_ROWS), 88);
        assert_eq!(count_unique_slots(MCHOSE_K87_ROWS), 87);
        assert_eq!(count_unique_slots(MCHOSE_KX75_ROWS), 81);
        assert_eq!(count_unique_slots(MCHOSE_X75_ROWS), 82);
        assert_eq!(count_unique_slots(MCHOSE_X75_V2_ROWS), 83);
        assert_eq!(count_unique_slots(MCHOSE_Z75_ROWS), 80);
        assert_eq!(count_unique_slots(GMK87_ROWS), 88);

        // Spot-check AULA F99 nav, arrows & numpad matrix slots
        let f99 = KeyboardState::blank(
            KeyboardLayoutKind::Layout96F99,
            KeyboardProtocol::AulaF99,
            0,
            true,
            false,
        );
        assert_eq!(slot_for_hid(&f99, 76), Some(78)); // Del
        assert_eq!(slot_for_hid(&f99, 74), Some(90)); // Home
        assert_eq!(slot_for_hid(&f99, 78), Some(108)); // PgDn
        assert_eq!(slot_for_hid(&f99, 83), Some(91)); // NumLock
        assert_eq!(slot_for_hid(&f99, 87), Some(110)); // Num+
        assert_eq!(slot_for_hid(&f99, 88), Some(112)); // NumEnter
        assert_eq!(slot_for_hid(&f99, 98), Some(101)); // Num0
        assert_eq!(slot_for_hid(&f99, 99), Some(107)); // Num.
        assert_eq!(slot_for_hid(&f99, 82), Some(88)); // Up
        assert_eq!(slot_for_hid(&f99, 80), Some(83)); // Left
        assert_eq!(slot_for_hid(&f99, 81), Some(89)); // Down
        assert_eq!(slot_for_hid(&f99, 79), Some(95)); // Right
        assert_eq!(default_slot_entry(&f99, 59), [10, 1, 0, 0]); // Fn
        assert_eq!(layout_slots(&f99).len(), 99);

        // Spot-check AULA F99 Pro: slot 78 = Del (76), slot 84 = Ins (73), no duplicate Del
        let f99_pro = KeyboardState::blank(
            KeyboardLayoutKind::Layout96AulaF99Pro,
            KeyboardProtocol::AulaF99Pro,
            0,
            true,
            false,
        );
        assert_eq!(slot_for_hid(&f99_pro, 76), Some(78)); // Del
        assert_eq!(slot_for_hid(&f99_pro, 73), Some(84)); // Ins
        assert_eq!(
            AULA_F99_PRO_ROWS
                .iter()
                .flat_map(|r| r.iter())
                .filter(|c| c.hid_code == 76)
                .count(),
            1
        );
        assert_eq!(layout_slots(&f99_pro).len(), 100);

        // Spot-check MCHOSE G75 Pro right-nav & bottom-row matrix slots
        let mchose = KeyboardState::blank(
            KeyboardLayoutKind::Layout75NoKnob82,
            KeyboardProtocol::MchoseG75Pro,
            0,
            true,
            false,
        );
        assert_eq!(slot_for_hid(&mchose, 73), Some(78)); // Ins
        assert_eq!(slot_for_hid(&mchose, 76), Some(90)); // Del
        assert_eq!(slot_for_hid(&mchose, 74), Some(91)); // Home
        assert_eq!(slot_for_hid(&mchose, 229), Some(82)); // RShift
        assert_eq!(slot_for_hid(&mchose, 82), Some(88)); // Up
        assert_eq!(slot_for_hid(&mchose, 77), Some(94)); // End
        assert_eq!(default_slot_entry(&mchose, 53), [10, 1, 0, 0]); // Fn
        assert_eq!(slot_for_hid(&mchose, 228), Some(59)); // RCtrl
        assert_eq!(slot_for_hid(&mchose, 80), Some(83)); // Left
        assert_eq!(slot_for_hid(&mchose, 81), Some(89)); // Down
        assert_eq!(slot_for_hid(&mchose, 79), Some(95)); // Right
        assert_eq!(layout_slots(&mchose).len(), 82);

        // Spot-check Zuoya GMK87 TKL + rotary encoder matrix slots
        let gmk87 = KeyboardState::blank(
            KeyboardLayoutKind::LayoutTklGmk87,
            KeyboardProtocol::Zuoya,
            0,
            false,
            false,
        );
        assert_eq!(slot_for_hid(&gmk87, 41), Some(0)); // Esc (0,0)
        assert_eq!(slot_for_hid(&gmk87, 26), Some(32)); // W (2,2)
        assert_eq!(
            default_slot_entry(&gmk87, GMK87_SLOT_KNOB_CCW),
            [3, 0, 234, 0]
        );
        assert_eq!(
            default_slot_entry(&gmk87, GMK87_SLOT_KNOB_PRESS),
            [3, 0, 226, 0]
        );
        assert_eq!(
            default_slot_entry(&gmk87, GMK87_SLOT_KNOB_CW),
            [3, 0, 233, 0]
        );
        assert_eq!(layout_slots(&gmk87).len(), 88);
    }

    #[test]
    fn default_slot_entry_handles_keys_fn_and_aula_knob() {
        let akko = KeyboardState::blank(
            KeyboardLayoutKind::Layout75,
            KeyboardProtocol::Yc3121,
            1637,
            false,
            false,
        );
        assert_eq!(default_slot_entry(&akko, 9), [0, 0, 4, 0]); // A
        assert_eq!(default_slot_entry(&akko, 59), [10, 1, 0, 0]); // Fn
        assert_eq!(slot_for_hid(&akko, 26), Some(14)); // W
        assert_eq!(slots_for_hid(&akko, &[26, 4, 22, 7]), vec![14, 9, 15, 21]);

        let aula = KeyboardState::blank(
            KeyboardLayoutKind::Layout75Knob80,
            KeyboardProtocol::AulaF75,
            0,
            true,
            false,
        );
        assert_eq!(default_slot_entry(&aula, 84), [3, 0, 226, 0]); // Rotary knob Mute
        assert_eq!(layout_slots(&aula).len(), 80);
    }
}
