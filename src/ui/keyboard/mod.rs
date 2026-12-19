//! Keyboard Studio UI modules: layout geometry, live RGB preview, command dispatch,
//! interactive 2.5D board, Hall Effect switch cross-section simulator, and 5 contextual
//! inspectors (Hall Effect, Advanced DKS/Mod-Tap/Toggle/SOCD, Keymap, Lighting, Performance).

pub mod actions;
pub mod advanced;
pub mod board;
pub mod hall_effect;
pub mod keymap;
pub mod layout;
pub mod lighting;
pub mod performance;
pub mod rgb_preview;
pub mod switch_lab_view;

pub(crate) use advanced::dks_plot_canvas;

use gpui::{AnyElement, Context, SharedString, prelude::*};

use crate::app::GearAppView;
use crate::device::layout::{cap_for_slot, default_slot_entry};
use crate::device::{DksConfig, KeyboardProtocol, KeyboardState, MagneticKeyConfig, ModTapConfig};
use crate::ui::kit::{StudioPalette, s_help_btn, section_head};
use crate::ui::state::{HelpTopic, KbSlider, StudioDialog};

pub(super) struct SliderSpec {
    pub which: KbSlider,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

pub(super) const KB_SWATCHES: [(u8, u8, u8); 8] = [
    (0xEB, 0x50, 0x40),
    (0xFC, 0xA9, 0x31),
    (0x61, 0xBB, 0x7D),
    (0x33, 0xBE, 0xD4),
    (0x4B, 0x85, 0xF5),
    (0x98, 0x61, 0xEA),
    (0xF3, 0x78, 0xB6),
    (0xFF, 0xFF, 0xFF),
];

pub(super) fn kb_mm_fmt(kb: &KeyboardState, um10: u16) -> String {
    if kb.travel_step_um10 >= 10 {
        format!("{:.1} mm", um10 as f32 / 100.0)
    } else {
        format!("{:.2} mm", um10 as f32 / 100.0)
    }
}

pub(super) fn kb_mm_f32(kb: &KeyboardState, mm: f32) -> String {
    if kb.travel_step_um10 >= 10 {
        format!("{:.1} mm", mm)
    } else {
        format!("{:.2} mm", mm)
    }
}

pub(super) fn kb_slot_label(kb: &KeyboardState, slot: u8) -> String {
    if kb.proto == KeyboardProtocol::AulaF75 && slot == 84 {
        return "Knob".to_string();
    }
    cap_for_slot(kb, slot)
        .map(|c| c.legend.to_string())
        .unwrap_or_else(|| format!("#{}", slot))
}

/// Current onboard output used as the source action when enabling an advanced
/// behavior. This is separate from the factory default used by remap badges.
pub(super) fn kb_current_slot_entry(kb: &KeyboardState, slot: u8) -> [u8; 4] {
    kb.keymap
        .get(slot as usize)
        .copied()
        .filter(|entry| *entry != [0; 4])
        .unwrap_or_else(|| default_slot_entry(kb, slot))
}

/// Source key action when switching into DKS/Mod-Tap/Toggle from another mode.
/// When leaving Mod-Tap (`mode == 3`), `sub_keymaps[0]` holds the hold modifier
/// (e.g. Left Shift), so prefer `sub_keymaps[1]` (the tap key) or the default.
pub(super) fn kb_source_slot_entry(kb: &KeyboardState, slot: u8) -> [u8; 4] {
    let idx = slot as usize;
    if kb.keys.get(idx).is_some_and(|k| k.mode == 3) {
        if let Some(&tap) = kb.sub_keymaps[1].get(idx)
            && tap != [0; 4]
        {
            return tap;
        }
        return default_slot_entry(kb, slot);
    }
    kb_current_slot_entry(kb, slot)
}

/// Pack a single DKS travel point using Akko/RongYuan's 2-bit-per-point
/// representation. The fourth point occupies bits 6..7.
pub(super) fn dks_trigger_for_point(point: usize) -> u8 {
    if point < 4 { 1u8 << (point * 2) } else { 0 }
}

pub(super) fn kb_heading_with_help(
    id: &'static str,
    title: impl Into<SharedString>,
    topic: HelpTopic,
    right: Option<AnyElement>,
    p: StudioPalette,
    cx: &mut Context<GearAppView>,
) -> AnyElement {
    let help = s_help_btn(id, p)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.studio.dialog = StudioDialog::Explainer(topic);
            cx.notify();
        }))
        .into_any_element();
    section_head(title, Some(help), right, p).into_any_element()
}

pub(super) fn kb_adv_badge(kb: &KeyboardState, slot: u8) -> Option<&'static str> {
    let mode = kb.keys.get(slot as usize).map(|k| k.mode).unwrap_or(0);
    match mode {
        2 => Some("DKS"),
        3 => Some("MT"),
        4 | 5 => Some("TGL"),
        _ => None,
    }
}

/// Return a compact badge for a per-key setting that differs from the factory
/// Hall Effect configuration. This keeps the board and the Advanced inspector
/// consistent without duplicating the comparison logic at each call site.
pub(super) fn kb_custom_badge(kb: &KeyboardState, slot: u8) -> Option<&'static str> {
    if let Some(tag) = kb_adv_badge(kb, slot) {
        return Some(tag);
    }
    let key = kb.keys.get(slot as usize).copied().unwrap_or_default();
    if key.mode == 7 {
        Some("SOCD")
    } else if kb
        .keymap
        .get(slot as usize)
        .is_some_and(|entry| *entry != default_slot_entry(kb, slot))
    {
        Some("Gán phím")
    } else if key != MagneticKeyConfig::default() {
        Some("Tùy chỉnh")
    } else {
        None
    }
}

/// Read the 4 DKS actions cleanly from hardware state (`sub_keymaps[0..4]`) for `slot`.
pub(super) fn kb_dks_config_for(kb: &KeyboardState, slot: u8) -> DksConfig {
    let cfg = kb.keys.get(slot as usize).copied().unwrap_or_default();
    let lo = kb.min_travel_um10.max(kb.travel_step_um10.max(1));
    let hi = kb.max_travel_um10.max(lo);
    let sub = |i: usize| {
        kb.sub_keymaps[i]
            .get(slot as usize)
            .copied()
            .unwrap_or([0; 4])
    };
    if cfg.mode == 2 {
        DksConfig {
            dynamic_travel_um10: cfg.dks_travel_um10.clamp(lo, hi),
            keys: [sub(0), sub(1), sub(2), sub(3)],
            triggers: cfg.dks_triggers,
        }
    } else {
        // Preserve the key's normal output when DKS is enabled for the first
        // time. The remaining stages stay empty until the user assigns them.
        let own = kb_source_slot_entry(kb, slot);
        DksConfig {
            dynamic_travel_um10: 300u16.clamp(lo, hi),
            keys: [own, [0; 4], [0; 4], [0; 4]],
            triggers: [0b0001, 0, 0, 0],
        }
    }
}

/// Read Mod-Tap config for `slot`.
pub(super) fn kb_mt_config_for(kb: &KeyboardState, slot: u8) -> ModTapConfig {
    let cfg = kb.keys.get(slot as usize).copied().unwrap_or_default();
    let own = kb_source_slot_entry(kb, slot);
    let sub = |i: usize| {
        kb.sub_keymaps[i]
            .get(slot as usize)
            .copied()
            .unwrap_or([0; 4])
    };
    if cfg.mode == 3 {
        ModTapConfig {
            hold_key: sub(0),
            tap_key: sub(1),
            hold_ms: cfg.mt_time_ms.clamp(50, 1000),
        }
    } else {
        ModTapConfig {
            hold_key: [0, 0, 225, 0], // Left Shift
            tap_key: own,
            hold_ms: 180,
        }
    }
}

#[cfg(test)]
mod dks_trigger_tests {
    use super::dks_trigger_for_point;

    #[test]
    fn dks_points_use_two_bits_each() {
        assert_eq!(dks_trigger_for_point(0), 0b0000_0001);
        assert_eq!(dks_trigger_for_point(1), 0b0000_0100);
        assert_eq!(dks_trigger_for_point(2), 0b0001_0000);
        assert_eq!(dks_trigger_for_point(3), 0b0100_0000);
        assert_eq!(dks_trigger_for_point(4), 0);
    }
}
