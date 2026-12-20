//! Verified hardware model catalog for **Zuoya** mechanical keyboards (Layer 1, zero `hidapi`).
//!
//! Structured as a table-driven model registry so adding future Zuoya VIA / 0xFF1C models
//! (such as GMK67, GMK67-S, or GMK104) only requires adding a layout table and a
//! [`ZuoyaModelSpec`] entry to [`ZUOYA_MODELS`].

use crate::device::layout::KeyCapDef;
use crate::device::layout_gmk87::{
    GMK87_MATRIX_COLS, GMK87_MATRIX_ROWS, GMK87_ROWS, GMK87_SLOT_KNOB_CCW, GMK87_SLOT_KNOB_CW,
    GMK87_SLOT_KNOB_PRESS, gmk87_slot,
};
use crate::device::{KeyboardLayoutKind, KeyboardProtocol};

/// USB Vendor ID used by Zuoya VIA keyboards (Sonix / Evil / Zuoya OEM).
pub const ZUOYA_VID: u16 = 0x320F;

/// All USB Vendor IDs claimed by the Zuoya provider.
pub const ZUOYA_SUPPORTED_VIDS: &[u16] = &[ZUOYA_VID];

/// Standard QMK/VIA Raw HID usage page & usage (`MI_01`, 32-byte payload).
pub const ZUOYA_USAGE_PAGE_VIA: u16 = 0xFF60;
pub const ZUOYA_USAGE_VIA: u16 = 0x0061;

/// Zuoya Vendor Config / Lighting / Display HID usage page (`MI_03`, Report ID `0x04`, 64B out / 8B in).
pub const ZUOYA_USAGE_PAGE_CONFIG: u16 = 0xFF1C;

/// Table-driven hardware specification for a Zuoya keyboard model.
#[derive(Clone, Copy, Debug)]
pub struct ZuoyaModelSpec {
    /// Short lowercase model identifier used in stable device IDs (e.g. `"gmk87"`).
    pub id: &'static str,
    /// Human-readable model name (e.g. `"Zuoya GMK87"`).
    pub display_name: &'static str,
    pub wired_product_label: &'static str,
    pub dongle_product_label: &'static str,
    pub demo_product_label: &'static str,
    pub vid: u16,
    pub wired_pid: u16,
    pub dongle_pid: Option<u16>,
    pub layout: KeyboardLayoutKind,
    pub proto: KeyboardProtocol,
    pub via_usage_page: u16,
    pub via_usage: u16,
    /// Optional `0xFF1C` Vendor Config usage page (`None` for VIA-only models without 0xFF1C).
    pub config_usage_page: Option<u16>,
    pub matrix_rows: u8,
    pub matrix_cols: u8,
    pub keymap_layers: usize,
    /// Matrix slot of the physical Fn key (excluded from Layer-1 override display).
    pub fn_slot: u8,
    pub max_effect: u8,
    pub max_brightness: u8,
    pub max_speed: u8,
    /// True when the model exposes a secondary Logo / Screen indicator LED mapped to `side_rgb`.
    pub has_logo_led: bool,
    pub default_encoder_entries: &'static [(u8, [u8; 4])],
    pub default_fn_entries: &'static [(u8, [u8; 4])],
}

impl ZuoyaModelSpec {
    pub const fn layer_slots(&self) -> usize {
        (self.matrix_rows as usize) * (self.matrix_cols as usize)
    }

    pub const fn layer_bytes(&self) -> usize {
        self.layer_slots() * 2
    }

    pub const fn slot_to_rc(&self, slot: u8) -> Option<(u8, u8)> {
        let total = self.layer_slots();
        if (slot as usize) >= total || self.matrix_cols == 0 {
            return None;
        }
        Some((slot / self.matrix_cols, slot % self.matrix_cols))
    }

    pub const fn is_dongle_pid(&self, pid: u16) -> bool {
        match self.dongle_pid {
            Some(dp) => pid == dp,
            None => false,
        }
    }

    pub const fn matches_vid_pid(&self, vid: u16, pid: u16) -> bool {
        vid == self.vid && (pid == self.wired_pid || self.is_dongle_pid(pid))
    }

    pub fn layout_rows(&self) -> &'static [&'static [KeyCapDef]] {
        match self.layout {
            KeyboardLayoutKind::LayoutTklGmk87 => GMK87_ROWS,
            _ => GMK87_ROWS,
        }
    }
}

/// Factory default Layer-0 overrides for the GMK87 rotary encoder (`Vol−`, `Mute`, `Vol+`).
pub const GMK87_ENCODER_DEFAULTS: &[(u8, [u8; 4])] = &[
    (GMK87_SLOT_KNOB_CCW, [3, 0, 234, 0]),   // Vol -
    (GMK87_SLOT_KNOB_PRESS, [3, 0, 226, 0]), // Mute
    (GMK87_SLOT_KNOB_CW, [3, 0, 233, 0]),    // Vol +
];

/// Authentic factory default Fn-layer (`Layer 1`) shortcuts verified from `keymap_v0104.bin` / `keymap_v0112.bin`.
pub const GMK87_DEFAULT_FN_ENTRIES: &[(u8, [u8; 4])] = &[
    (gmk87_slot(0, 6), [3, 0, 182, 0]),       // Fn+F6   = Prev Track
    (gmk87_slot(0, 7), [3, 0, 205, 0]),       // Fn+F7   = Play/Pause
    (gmk87_slot(0, 8), [3, 0, 181, 0]),       // Fn+F8   = Next Track
    (gmk87_slot(0, 9), [3, 0, 138, 1]),       // Fn+F9   = Mail
    (gmk87_slot(0, 10), [3, 0, 35, 2]),       // Fn+F10  = WWW Home
    (gmk87_slot(0, 11), [3, 0, 146, 1]),      // Fn+F11  = Calculator
    (gmk87_slot(0, 12), [3, 0, 33, 2]),       // Fn+F12  = Search
    (gmk87_slot(1, 11), [12, 0x04, 0x02, 0]), // Fn+-    = RGB Speed -
    (gmk87_slot(1, 12), [12, 0x04, 0x01, 0]), // Fn+=    = RGB Speed +
    (gmk87_slot(1, 13), [11, 0, 0, 0x0B]),    // Fn+Bksp = RGB On/Off
    (gmk87_slot(2, 1), [11, 0, 0, 0x05]),     // Fn+Q    = BT 1
    (gmk87_slot(2, 2), [11, 0, 0, 0x06]),     // Fn+W    = BT 2
    (gmk87_slot(2, 3), [11, 0, 0, 0x07]),     // Fn+E    = BT 3
    (gmk87_slot(2, 4), [11, 0, 0, 0x08]),     // Fn+R    = 2.4G
    (gmk87_slot(2, 13), [12, 0x00, 0x00, 0]), // Fn+\    = RGB Mode
    (gmk87_slot(3, 14), [12, 0x00, 0x00, 2]), // Fn+PgUp = Logo LED Mode
    (gmk87_slot(5, 6), [12, 0x02, 0x00, 2]),  // Fn+PgDn = Logo LED Color
    (gmk87_slot(4, 14), [12, 0x03, 0x01, 0]), // Fn+Up   = RGB Bright +
    (gmk87_slot(5, 14), [12, 0x03, 0x02, 0]), // Fn+Down = RGB Bright -
    (gmk87_slot(5, 13), [12, 0x02, 0x00, 0]), // Fn+Left = RGB Color
    (gmk87_slot(5, 7), [12, 0x02, 0x00, 0]),  // Fn+Right = RGB Color
    (gmk87_slot(5, 1), [11, 0, 0, 0x01]),     // Fn+Win  = Win Lock
    (gmk87_slot(5, 8), [11, 0, 0, 0x04]),     // Fn+Space = Reset
];

/// Zuoya GMK87 — TKL 87-key (85 switches + rotary encoder + TFT LCD), USB-C (`320F:5055`) & 2.4G (`320F:5088`).
pub const GMK87_SPEC: ZuoyaModelSpec = ZuoyaModelSpec {
    id: "gmk87",
    display_name: "Zuoya GMK87",
    wired_product_label: "Zuoya GMK87 · USB-C Wired",
    dongle_product_label: "Zuoya GMK87 · 2.4G Wireless",
    demo_product_label: "Zuoya GMK87 TKL Mechanical · Knob & LCD",
    vid: ZUOYA_VID,
    wired_pid: 0x5055,
    dongle_pid: Some(0x5088),
    layout: KeyboardLayoutKind::LayoutTklGmk87,
    proto: KeyboardProtocol::Zuoya,
    via_usage_page: ZUOYA_USAGE_PAGE_VIA,
    via_usage: ZUOYA_USAGE_VIA,
    config_usage_page: Some(ZUOYA_USAGE_PAGE_CONFIG),
    matrix_rows: GMK87_MATRIX_ROWS,
    matrix_cols: GMK87_MATRIX_COLS,
    keymap_layers: 4,
    fn_slot: gmk87_slot(5, 10),
    max_effect: 18,
    max_brightness: 9,
    max_speed: 4,
    has_logo_led: true,
    default_encoder_entries: GMK87_ENCODER_DEFAULTS,
    default_fn_entries: GMK87_DEFAULT_FN_ENTRIES,
};

/// Single source of truth for all supported Zuoya keyboard models.
/// Add future models (e.g. GMK67, GMK67-S, GMK104) here once their VID/PID & matrix are verified.
pub const ZUOYA_MODELS: &[&ZuoyaModelSpec] = &[&GMK87_SPEC];

/// Look up a Zuoya model specification by USB `(vid, pid)`.
/// Returns `(spec, is_dongle)` when matched.
pub fn find_model_by_vid_pid(vid: u16, pid: u16) -> Option<(&'static ZuoyaModelSpec, bool)> {
    ZUOYA_MODELS.iter().copied().find_map(|spec| {
        if spec.matches_vid_pid(vid, pid) {
            Some((spec, spec.is_dongle_pid(pid)))
        } else {
            None
        }
    })
}

/// Look up a Zuoya model specification by its physical layout kind (falling back to GMK87).
pub fn find_model_by_layout(layout: KeyboardLayoutKind) -> &'static ZuoyaModelSpec {
    ZUOYA_MODELS
        .iter()
        .copied()
        .find(|spec| spec.layout == layout)
        .unwrap_or(&GMK87_SPEC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_matches_gmk87_wired_and_dongle_pids() {
        let (wired, is_dongle_w) = find_model_by_vid_pid(0x320F, 0x5055).unwrap();
        assert_eq!(wired.id, "gmk87");
        assert!(!is_dongle_w);

        let (dongle, is_dongle_d) = find_model_by_vid_pid(0x320F, 0x5088).unwrap();
        assert_eq!(dongle.id, "gmk87");
        assert!(is_dongle_d);

        assert!(find_model_by_vid_pid(0x320F, 0x9999).is_none());
        assert!(find_model_by_vid_pid(0x1234, 0x5055).is_none());
    }

    #[test]
    fn catalog_spec_matrix_helpers_match_gmk87_geometry() {
        assert_eq!(GMK87_SPEC.layer_slots(), 120);
        assert_eq!(GMK87_SPEC.layer_bytes(), 240);
        assert_eq!(GMK87_SPEC.slot_to_rc(0), Some((0, 0)));
        assert_eq!(GMK87_SPEC.slot_to_rc(14), Some((0, 14)));
        assert_eq!(GMK87_SPEC.slot_to_rc(105), Some((7, 0)));
        assert_eq!(GMK87_SPEC.slot_to_rc(119), Some((7, 14)));
        assert_eq!(GMK87_SPEC.slot_to_rc(120), None);
        assert_eq!(
            find_model_by_layout(KeyboardLayoutKind::LayoutTklGmk87).id,
            "gmk87"
        );
    }
}
