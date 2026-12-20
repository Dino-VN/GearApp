//! Physical keycap layout for the **Zuoya GMK87** TKL mechanical keyboard
//! (85 physical switches + 3-way rotary encoder = 88 VIA matrix entries, 8×15 matrix).
//!
//! Verified 1:1 against the official Zuoya GMK87 VIA JSON definitions (Wired `320F:5055`
//! and 2.4G `320F:5088`) and real hardware keymap dumps (`V0104` / `V0112`).
//!
//! Matrix indexing: `slot = row * 15 + col` (range `0..120`, strictly `< 128`).
//! - Row 0 spans exact 18.25U (`Esc`, `F1..F12`, `PrtSc`, plus rotary encoder `Vol−`/`Mute`/`Vol+`).
//! - Row 1 spans exact 18.25U (`~..Bksp` + `Ins/Home/PgUp`).
//! - Row 2 spans exact 18.25U (`Tab..\` + `Del/End/PgDn`).
//! - Row 3 spans 15.00U (`Caps..Enter`; right 3.25U houses the TFT LCD screen).
//! - Row 4 spans 17.25U (`LShift..RShift` + `↑` centered above `↓`).
//! - Row 5 spans exact 18.25U (`LCtrl..RCtrl` + `←/↓/→`).
//!
//! Layer 0 module: zero `gpui`, zero `hidapi`, zero provider dependencies.

use super::layout::{KeyCapDef, k, kg};

/// Number of matrix columns on the Zuoya GMK87 (`matrix: { rows: 8, cols: 15 }`).
pub const GMK87_MATRIX_COLS: u8 = 15;
/// Number of matrix rows on the Zuoya GMK87.
pub const GMK87_MATRIX_ROWS: u8 = 8;

/// Matrix slot of the GMK87 rotary encoder press (`(0, 14)` → Mute).
pub const GMK87_SLOT_KNOB_PRESS: u8 = 14;
/// Matrix slot of the GMK87 rotary encoder counter-clockwise turn (`(7, 0)` → Vol−).
pub const GMK87_SLOT_KNOB_CCW: u8 = 105;
/// Matrix slot of the GMK87 rotary encoder clockwise turn (`(7, 1)` → Vol+).
pub const GMK87_SLOT_KNOB_CW: u8 = 106;

/// Convert a GMK87 VIA `(row, col)` matrix coordinate into its flat GearApp slot index.
pub const fn gmk87_slot(row: u8, col: u8) -> u8 {
    row * GMK87_MATRIX_COLS + col
}

/// Convert a flat GearApp slot index (`0..120`) back into `(row, col)`.
#[allow(dead_code)]
pub const fn gmk87_slot_to_rc(slot: u8) -> Option<(u8, u8)> {
    if slot >= GMK87_MATRIX_ROWS * GMK87_MATRIX_COLS {
        None
    } else {
        Some((slot / GMK87_MATRIX_COLS, slot % GMK87_MATRIX_COLS))
    }
}

/// TKL 87-key ANSI + rotary encoder + LCD layout — Zuoya GMK87 (`320F:5055` / `320F:5088`).
pub const GMK87_ROWS: &[&[KeyCapDef]] = &[
    // Row 0: 17 entries, exact 18.25U
    &[
        k("Esc", 41, 1.0, gmk87_slot(0, 0)),
        kg("F1", 58, 1.0, 0.25, gmk87_slot(0, 1)),
        k("F2", 59, 1.0, gmk87_slot(0, 2)),
        k("F3", 60, 1.0, gmk87_slot(0, 3)),
        k("F4", 61, 1.0, gmk87_slot(0, 4)),
        kg("F5", 62, 1.0, 0.25, gmk87_slot(0, 5)),
        k("F6", 63, 1.0, gmk87_slot(0, 6)),
        k("F7", 64, 1.0, gmk87_slot(0, 7)),
        k("F8", 65, 1.0, gmk87_slot(0, 8)),
        kg("F9", 66, 1.0, 0.25, gmk87_slot(0, 9)),
        k("F10", 67, 1.0, gmk87_slot(0, 10)),
        k("F11", 68, 1.0, gmk87_slot(0, 11)),
        k("F12", 69, 1.0, gmk87_slot(0, 12)),
        kg("PrtSc", 70, 1.0, 0.25, gmk87_slot(0, 13)),
        kg("Vol−", 0, 1.0, 0.25, GMK87_SLOT_KNOB_CCW),
        k("Mute", 0, 1.0, GMK87_SLOT_KNOB_PRESS),
        k("Vol+", 0, 1.0, GMK87_SLOT_KNOB_CW),
    ],
    // Row 1: 17 keys, exact 18.25U
    &[
        k("`", 53, 1.0, gmk87_slot(1, 0)),
        k("1", 30, 1.0, gmk87_slot(1, 1)),
        k("2", 31, 1.0, gmk87_slot(1, 2)),
        k("3", 32, 1.0, gmk87_slot(1, 3)),
        k("4", 33, 1.0, gmk87_slot(1, 4)),
        k("5", 34, 1.0, gmk87_slot(1, 5)),
        k("6", 35, 1.0, gmk87_slot(1, 6)),
        k("7", 36, 1.0, gmk87_slot(1, 7)),
        k("8", 37, 1.0, gmk87_slot(1, 8)),
        k("9", 38, 1.0, gmk87_slot(1, 9)),
        k("0", 39, 1.0, gmk87_slot(1, 10)),
        k("-", 45, 1.0, gmk87_slot(1, 11)),
        k("=", 46, 1.0, gmk87_slot(1, 12)),
        k("Bksp", 42, 2.0, gmk87_slot(1, 13)),
        kg("Ins", 73, 1.0, 0.25, gmk87_slot(1, 14)),
        k("Home", 74, 1.0, gmk87_slot(5, 4)),
        k("PgUp", 75, 1.0, gmk87_slot(3, 14)),
    ],
    // Row 2: 17 keys, exact 18.25U
    &[
        k("Tab", 43, 1.5, gmk87_slot(2, 0)),
        k("Q", 20, 1.0, gmk87_slot(2, 1)),
        k("W", 26, 1.0, gmk87_slot(2, 2)),
        k("E", 8, 1.0, gmk87_slot(2, 3)),
        k("R", 21, 1.0, gmk87_slot(2, 4)),
        k("T", 23, 1.0, gmk87_slot(2, 5)),
        k("Y", 28, 1.0, gmk87_slot(2, 6)),
        k("U", 24, 1.0, gmk87_slot(2, 7)),
        k("I", 12, 1.0, gmk87_slot(2, 8)),
        k("O", 18, 1.0, gmk87_slot(2, 9)),
        k("P", 19, 1.0, gmk87_slot(2, 10)),
        k("[", 47, 1.0, gmk87_slot(2, 11)),
        k("]", 48, 1.0, gmk87_slot(2, 12)),
        k("\\", 49, 1.5, gmk87_slot(2, 13)),
        kg("Del", 76, 1.0, 0.25, gmk87_slot(2, 14)),
        k("End", 77, 1.0, gmk87_slot(5, 5)),
        k("PgDn", 78, 1.0, gmk87_slot(5, 6)),
    ],
    // Row 3: 13 keys, 15.00U (right 3.25U is occupied by the TFT LCD screen)
    &[
        k("Caps", 57, 1.75, gmk87_slot(3, 0)),
        k("A", 4, 1.0, gmk87_slot(3, 1)),
        k("S", 22, 1.0, gmk87_slot(3, 2)),
        k("D", 7, 1.0, gmk87_slot(3, 3)),
        k("F", 9, 1.0, gmk87_slot(3, 4)),
        k("G", 10, 1.0, gmk87_slot(3, 5)),
        k("H", 11, 1.0, gmk87_slot(3, 6)),
        k("J", 13, 1.0, gmk87_slot(3, 7)),
        k("K", 14, 1.0, gmk87_slot(3, 8)),
        k("L", 15, 1.0, gmk87_slot(3, 9)),
        k(";", 51, 1.0, gmk87_slot(3, 10)),
        k("'", 52, 1.0, gmk87_slot(3, 11)),
        k("Enter", 40, 2.25, gmk87_slot(3, 13)),
    ],
    // Row 4: 13 keys, 17.25U (↑ sits at x=16.25U directly above ↓)
    &[
        k("Shift", 225, 2.25, gmk87_slot(4, 0)),
        k("Z", 29, 1.0, gmk87_slot(4, 2)),
        k("X", 27, 1.0, gmk87_slot(4, 3)),
        k("C", 6, 1.0, gmk87_slot(4, 4)),
        k("V", 25, 1.0, gmk87_slot(4, 5)),
        k("B", 5, 1.0, gmk87_slot(4, 6)),
        k("N", 17, 1.0, gmk87_slot(4, 7)),
        k("M", 16, 1.0, gmk87_slot(4, 8)),
        k(",", 54, 1.0, gmk87_slot(4, 9)),
        k(".", 55, 1.0, gmk87_slot(4, 10)),
        k("/", 56, 1.0, gmk87_slot(4, 11)),
        k("Shift", 229, 2.75, gmk87_slot(4, 13)),
        kg("↑", 82, 1.0, 1.25, gmk87_slot(4, 14)),
    ],
    // Row 5: 11 keys, exact 18.25U
    &[
        k("Ctrl", 224, 1.25, gmk87_slot(5, 0)),
        k("Win", 227, 1.25, gmk87_slot(5, 1)),
        k("Alt", 226, 1.25, gmk87_slot(5, 2)),
        k("Space", 44, 6.25, gmk87_slot(5, 8)),
        k("Alt", 230, 1.25, gmk87_slot(5, 9)),
        k("Fn", 0, 1.25, gmk87_slot(5, 10)),
        k("Menu", 101, 1.25, gmk87_slot(5, 11)),
        k("Ctrl", 228, 1.25, gmk87_slot(5, 12)),
        kg("←", 80, 1.0, 0.25, gmk87_slot(5, 13)),
        k("↓", 81, 1.0, gmk87_slot(5, 14)),
        k("→", 79, 1.0, gmk87_slot(5, 7)),
    ],
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn gmk87_rows_have_88_unique_matrix_slots_within_8x15() {
        let mut seen = HashSet::new();
        let mut count = 0usize;
        for row in GMK87_ROWS {
            for cap in *row {
                assert!(
                    gmk87_slot_to_rc(cap.slot).is_some(),
                    "slot {} ({}) out of 8x15 range",
                    cap.slot,
                    cap.legend
                );
                assert!(
                    seen.insert(cap.slot),
                    "duplicate slot {} ({})",
                    cap.slot,
                    cap.legend
                );
                count += 1;
            }
        }
        assert_eq!(count, 88);
    }

    #[test]
    fn gmk87_row_widths_align_to_18_25u_tkl_grid() {
        let row_width = |r: usize| -> f32 {
            GMK87_ROWS[r]
                .iter()
                .map(|c| c.width_u + c.gap_before_u)
                .sum()
        };
        assert!((row_width(0) - 18.25).abs() < 1e-4);
        assert!((row_width(1) - 18.25).abs() < 1e-4);
        assert!((row_width(2) - 18.25).abs() < 1e-4);
        assert!((row_width(3) - 15.00).abs() < 1e-4);
        assert!((row_width(4) - 17.25).abs() < 1e-4);
        assert!((row_width(5) - 18.25).abs() < 1e-4);
    }

    #[test]
    fn gmk87_slot_roundtrips_row_col_coordinates() {
        assert_eq!(gmk87_slot(0, 0), 0);
        assert_eq!(gmk87_slot(0, 14), GMK87_SLOT_KNOB_PRESS);
        assert_eq!(gmk87_slot(7, 0), GMK87_SLOT_KNOB_CCW);
        assert_eq!(gmk87_slot(7, 1), GMK87_SLOT_KNOB_CW);
        assert_eq!(gmk87_slot(5, 10), 85); // Fn
        assert_eq!(gmk87_slot_to_rc(85), Some((5, 10)));
        assert_eq!(gmk87_slot_to_rc(119), Some((7, 14)));
        assert_eq!(gmk87_slot_to_rc(120), None);
    }
}
