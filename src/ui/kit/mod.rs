//! Reusable, device-agnostic GPUI UI kit for GearApp Studio.
//!
//! Consolidates theme tokens & animated appearance interpolation, critically-damped
//! motion primitives, live & odometer numeric labels, interactive controls, sliders,
//! inspector/settings framing, modal chrome, and the stage backdrop behind one clean surface.

pub mod backdrop;
pub mod controls;
pub mod label;
pub mod modal;
pub mod motion;
pub mod palette;
pub mod roller;
pub mod section;
pub mod slider;

pub use backdrop::{clear_backdrop_caches, studio_stage_backdrop};
pub use controls::{
    Choice, choice_row, compact_segment, compact_track, icon_button, s_btn, s_btn_danger,
    s_btn_primary, s_chip, s_help_btn, s_icon_btn, s_notice, s_option, s_scrollbar, s_seg_item,
    s_seg_track, s_toggle,
};
#[allow(unused_imports)]
pub use controls::{Toggle, swatch_dot};
pub use label::{RefreshIcon, begin_labels, s_icon, s_label, s_vdivider, static_label};
#[allow(unused_imports)]
pub use modal::{confirm_dialog_body, modal_head, modal_shell};
#[allow(unused_imports)]
pub use motion::{Reveal, critical_spring, glide, motion, motion_disabled, reveal};
#[allow(unused_imports)]
pub use palette::{
    ACCENT, Appearance, DARK_PALETTE, LIGHT_PALETTE, StudioPalette, StudioStyle, card_shadow,
    fmt_num, glow, palette, stage_rgb, subtle_shadow, tr_pair,
};
pub use roller::{NumberRollTracker, TextRollMap, rolling_tenths, rolling_u32};
#[allow(unused_imports)]
pub use section::{
    inspector_group, kb_section, kb_section_body, key_badge, pref_group, pref_row, scope_pill,
    section_head, toggle_row,
};
pub use slider::{s_slider_bar, slider_track};
