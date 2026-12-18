//! Unified Adaptive Pro-App Studio — Keyboard Stage, Interactive Switch Lab,
//! and 5 Contextual Inspectors (Hall Effect, Advanced DKS/Mod-Tap/Toggle,
//! Keymap, Lighting, and Performance).

use std::time::Instant;

use gpui::{
    AnyElement, Bounds, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder,
    Pixels, SharedString, Window, canvas, div, point, prelude::*, px, rgb, size,
};

use super::*;
use crate::device::{
    DeviceCommand, DeviceState, DksConfig, KeyboardLayoutKind, KeyboardProtocol, KeyboardState,
    ModTapConfig,
};
use crate::keyboard_studio::KbSlider;
use crate::keyboard_ui as kui;
use crate::studio_state::TourTarget;
use crate::studio_state::{
    ActionPickerState, ConfirmAction, HelpTopic, PickerTarget, StudioDialog, StudioTool,
};
use crate::studio_theme::{
    StudioPalette, StudioStyle, compact_segment, compact_track, s_btn, s_btn_danger, s_chip,
    s_help_btn, s_icon, s_label, s_notice, s_option, s_seg_item, s_seg_track, s_toggle,
    subtle_shadow, tr_pair,
};

struct SliderSpec {
    which: KbSlider,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
}

const KB_SWATCHES: [(u8, u8, u8); 8] = [
    (0xEB, 0x50, 0x40),
    (0xFC, 0xA9, 0x31),
    (0x61, 0xBB, 0x7D),
    (0x33, 0xBE, 0xD4),
    (0x4B, 0x85, 0xF5),
    (0x98, 0x61, 0xEA),
    (0xF3, 0x78, 0xB6),
    (0xFF, 0xFF, 0xFF),
];

fn kb_mm_fmt(kb: &KeyboardState, um10: u16) -> String {
    if kb.travel_step_um10 >= 10 {
        format!("{:.1} mm", um10 as f32 / 100.0)
    } else {
        format!("{:.2} mm", um10 as f32 / 100.0)
    }
}

fn kb_mm_f32(kb: &KeyboardState, mm: f32) -> String {
    if kb.travel_step_um10 >= 10 {
        format!("{:.1} mm", mm)
    } else {
        format!("{:.2} mm", mm)
    }
}

fn kb_slot_label(kb: &KeyboardState, slot: u8) -> String {
    kui::cap_for_slot(kb, slot)
        .map(|c| c.legend.to_string())
        .unwrap_or_else(|| format!("#{}", slot))
}

fn kb_default_slot_entry(kb: &KeyboardState, slot: u8) -> [u8; 4] {
    kui::cap_for_slot(kb, slot)
        .map(|c| kui::default_entry(&c))
        .unwrap_or([0; 4])
}

fn kb_section(title_el: AnyElement, children: Vec<AnyElement>, p: StudioPalette) -> AnyElement {
    kb_section_body(title_el, children, p).into_any_element()
}

fn kb_section_body(title_el: AnyElement, children: Vec<AnyElement>, p: StudioPalette) -> Div {
    div()
        .w_full()
        .py(px(16.0))
        .border_b_1()
        .border_color(p.edge)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(title_el)
        .children(children)
}

fn kb_heading_with_help(
    id: &'static str,
    title: impl Into<SharedString>,
    topic: HelpTopic,
    right: Option<AnyElement>,
    p: StudioPalette,
    cx: &mut Context<GearAppView>,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(s_label(title, 13.5, p.ink).font_weight(FontWeight::SEMIBOLD))
                .child(
                    s_help_btn(id, p).on_click(cx.listener(move |this, _, _, cx| {
                        this.studio.dialog = StudioDialog::Explainer(topic);
                        cx.notify();
                    })),
                ),
        )
        .when_some(right, |d, r| d.child(r))
        .into_any_element()
}

fn kb_scope_pill(text: impl Into<SharedString>, p: StudioPalette) -> AnyElement {
    div()
        .px(px(8.0))
        .py(px(2.5))
        .rounded(px(999.0))
        .bg(p.inset)
        .border_1()
        .border_color(p.edge)
        .child(
            s_label(text, 11.0, p.sub)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
        )
        .into_any_element()
}

fn kb_adv_badge(kb: &KeyboardState, slot: u8) -> Option<&'static str> {
    let mode = kb.keys.get(slot as usize).map(|k| k.mode).unwrap_or(0);
    match mode {
        2 => Some("DKS"),
        3 => Some("MT"),
        4 | 5 => Some("TGL"),
        _ => None,
    }
}

/// Read the 4 DKS actions cleanly from hardware state (`sub_keymaps[0..4]`) for `slot`.
fn kb_dks_config_for(kb: &KeyboardState, slot: u8) -> DksConfig {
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
        DksConfig {
            dynamic_travel_um10: 300u16.clamp(lo, hi),
            keys: [[0; 4]; 4],
            triggers: [0b0001, 0b0010, 0b0100, 0b1000],
        }
    }
}

/// Read Mod-Tap config for `slot`.
fn kb_mt_config_for(kb: &KeyboardState, slot: u8) -> ModTapConfig {
    let cfg = kb.keys.get(slot as usize).copied().unwrap_or_default();
    let own = kb_default_slot_entry(kb, slot);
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

/// Compact mini curve diagram for the 3 Advanced behavior choice cards (`DKS`, `Mod-Tap`, `Toggle`).
fn adv_kind_curve_canvas(kind: usize, p: StudioPalette) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width).max(1.0);
            let h = f32::from(bounds.size.height).max(1.0);
            let sx = |x: f32| px(x0 + x / 64.0 * w);
            let sy = |y: f32| px(y0 + y / 42.0 * h);

            // Reference guide lines
            for gy in [10.0f32, 34.0] {
                let mut pb = PathBuilder::stroke(px(1.0));
                for tick in 0..8 {
                    let x = 4.0 + tick as f32 * 7.0;
                    pb.move_to(point(sx(x), sy(gy)));
                    pb.line_to(point(sx(x + 3.0), sy(gy)));
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, p.tick.alpha(0.55));
                }
            }

            let pts: &[(f32, f32)] = match kind {
                1 => &[(6.0, 7.0), (21.0, 31.0), (42.0, 31.0), (57.0, 7.0)],
                2 => &[
                    (6.0, 33.0),
                    (6.0, 12.0),
                    (16.0, 12.0),
                    (16.0, 33.0),
                    (28.0, 33.0),
                    (28.0, 12.0),
                    (57.0, 12.0),
                    (57.0, 33.0),
                ],
                _ => &[
                    (5.0, 32.0),
                    (15.0, 32.0),
                    (15.0, 10.0),
                    (48.0, 10.0),
                    (48.0, 32.0),
                    (58.0, 32.0),
                ],
            };
            let mut pb = PathBuilder::stroke(px(2.2));
            for (i, &(x, y)) in pts.iter().enumerate() {
                if i == 0 {
                    pb.move_to(point(sx(x), sy(y)));
                } else {
                    pb.line_to(point(sx(x), sy(y)));
                }
            }
            if let Ok(path) = pb.build() {
                window.paint_path(path, p.accent);
            }

            let dots: &[(f32, f32)] = match kind {
                1 => &[(13.0, 18.0), (21.0, 31.0), (42.0, 31.0), (50.0, 18.0)],
                2 => &[(11.0, 12.0), (43.0, 12.0)],
                _ => &[(15.0, 10.0), (48.0, 32.0)],
            };
            for &(dx, dy) in dots {
                let r = 3.2;
                window.paint_quad(
                    gpui::fill(
                        Bounds::new(
                            point(sx(dx) - px(r), sy(dy) - px(r)),
                            size(px(r * 2.0), px(r * 2.0)),
                        ),
                        p.accent,
                    )
                    .corner_radii(px(r)),
                );
            }
        },
    )
    .w(px(61.0))
    .h(px(41.0))
    .flex_none()
    .into_any_element()
}

/// 4-stage DKS travel diagram (shared by the Advanced inspector and the DKS `?` explainer modal).
pub(super) fn v2_dks_plot_canvas(
    deep_mm: f32,
    deep_label: String,
    lang: &str,
    p: StudioPalette,
) -> AnyElement {
    let deep_y = 40.0 + 36.0 * (deep_mm.clamp(0.1, 4.0) / 4.0);
    let press_lbl = tr_pair(lang, "Nhấn ↓", "Press ↓").to_string();
    let release_lbl = tr_pair(lang, "Nhả ↑", "Release ↑").to_string();

    div()
        .relative()
        .w_full()
        .h(px(108.0))
        .rounded(px(10.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.edge)
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                    let x0 = f32::from(bounds.origin.x);
                    let y0 = f32::from(bounds.origin.y);
                    let w = f32::from(bounds.size.width).max(1.0);
                    let h = f32::from(bounds.size.height).max(1.0);
                    let sx = |x: f32| px(x0 + x / 300.0 * w);
                    let sy = |y: f32| px(y0 + y / 108.0 * h);

                    // Horizontal threshold guide lines
                    for gy in [34.0f32, deep_y] {
                        let mut pb = PathBuilder::stroke(px(1.0));
                        pb.move_to(point(sx(14.0), sy(gy)));
                        pb.line_to(point(sx(286.0), sy(gy)));
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, p.tick.alpha(0.65));
                        }
                    }

                    // Accent travel polyline: top-left -> shallow press -> deep press -> deep release -> shallow release -> top-right
                    let pts = [
                        (35.0, 12.0),
                        (59.0, 34.0),
                        (100.0, deep_y),
                        (200.0, deep_y),
                        (241.0, 34.0),
                        (265.0, 12.0),
                    ];
                    let mut pb = PathBuilder::stroke(px(2.4));
                    for (i, &(x, y)) in pts.iter().enumerate() {
                        if i == 0 {
                            pb.move_to(point(sx(x), sy(y)));
                        } else {
                            pb.line_to(point(sx(x), sy(y)));
                        }
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, p.accent);
                    }
                },
            )
            .size_full(),
        )
        // Overlay crisp labels & numbered dots (1..4)
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .left(px(56.0))
                .child(s_label(press_lbl, 10.5, p.mut_text).font_weight(FontWeight::MEDIUM)),
        )
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .right(px(56.0))
                .child(s_label(release_lbl, 10.5, p.mut_text).font_weight(FontWeight::MEDIUM)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(5.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(s_label(deep_label, 11.0, p.deep).font_weight(FontWeight::SEMIBOLD)),
        )
        .children(
            [
                (19.6f32, 31.5f32, "1"),
                (33.3f32, deep_y / 108.0 * 100.0, "2"),
                (66.6f32, deep_y / 108.0 * 100.0, "3"),
                (80.3f32, 31.5f32, "4"),
            ]
            .into_iter()
            .map(move |(pct_x, pct_y, num)| {
                div()
                    .absolute()
                    .left(gpui::relative(pct_x / 100.0))
                    .top(gpui::relative(pct_y / 100.0))
                    .ml(px(-10.0))
                    .mt(px(-10.0))
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded_full()
                    .bg(p.primary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(s_label(num, 10.5, p.primary_ink).font_weight(FontWeight::BOLD))
            }),
        )
        .into_any_element()
}

impl GearAppView {
    // ── Keyboard Center Stage ────────────────────────────────────────────────

    pub(super) fn v2_keyboard_stage(
        &self,
        window: &Window,
        dev: &DeviceState,
        kb: &KeyboardState,
        stage_width: f32,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let show_lab = self.studio.tool == StudioTool::Key && kb.has_hall_effect;
        let stage_w = stage_width - if wide { 96.0 } else { 38.0 };
        let height = f32::from(window.viewport_size().height);
        let max_board_h = if show_lab {
            (height - if wide { 590.0 } else { 493.0 }).clamp(144.0, 350.0)
        } else if wide {
            470.0
        } else {
            345.0
        };
        let max_board_w = stage_w.min(if wide { 960.0 } else { 640.0 });

        let board = self.v2_kb_board(window, dev, kb, size(max_board_w, max_board_h), style, cx);

        let below_board: Option<AnyElement> = match self.studio.tool {
            StudioTool::Key | StudioTool::Map => Some(self.v2_kb_quick_select_bar(kb, p, lang, cx)),
            StudioTool::Extra => Some(self.v2_kb_saved_adv_bar(kb, p, lang, cx)),
            StudioTool::Light if kb.supports_per_key_rgb && kb.rgb.mode == 14 => Some(
                s_label(
                    tr_pair(
                        lang,
                        "Bấm từng phím trên sơ đồ để bật / tô hoặc tắt đèn phím đó.",
                        "Click individual keys on the board to paint or turn them off.",
                    ),
                    11.5,
                    p.sub,
                )
                .into_any_element(),
            ),
            _ => None,
        };

        let switch_lab = if show_lab {
            Some(self.v2_switch_lab(window, kb, p, wide && stage_w >= 620.0, lang, cx))
        } else {
            None
        };

        div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .px(px(if wide { 48.0 } else { 19.0 }))
            .py(px(if wide { 14.0 } else { 8.0 }))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(if wide { 17.0 } else { 16.0 }))
            .when(self.studio.tool == StudioTool::Extra, |d| {
                d.child(
                    div()
                        .w_full()
                        .max_w(px(max_board_w))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            s_label(
                                tr_pair(lang, "Chọn một phím", "Choose one key"),
                                13.5,
                                p.ink,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(s_label(
                            tr_pair(
                                lang,
                                "Mỗi phím dùng một kiểu nâng cao",
                                "One behavior per key",
                            ),
                            13.5,
                            p.ink,
                        )),
                )
            })
            .when(show_lab, |d| {
                let modifier = if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl"
                };
                let hint = if lang.eq_ignore_ascii_case("en") {
                    format!("Shift or {modifier} for multiple keys")
                } else {
                    format!("Giữ Shift hoặc {modifier} để chọn nhiều phím")
                };
                d.child(
                    div()
                        .w_full()
                        .max_w(px(max_board_w))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            s_label(
                                tr_pair(lang, "Chọn phím cần chỉnh", "Select keys to edit"),
                                12.0,
                                p.ink,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(s_label(hint, 12.0, p.sub)),
                )
            })
            .child(board)
            .when_some(below_board, |d, el| d.child(el))
            .when_some(switch_lab, |d, el| d.child(el))
            .into_any_element()
    }

    fn v2_kb_board(
        &self,
        window: &Window,
        dev: &DeviceState,
        kb: &KeyboardState,
        max_size: Size<f32>,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, .. } = style;
        let Size {
            width: max_w,
            height: max_h,
        } = max_size;
        let rows = kui::layout_rows(kb);
        let (max_u, gap_u) = kui::layout_units(rows);
        let total_rows = rows.len().max(1) as f32;
        let pad = if max_w > 640.0 { 14.0 } else { 8.0 };
        let gap = if max_w > 640.0 { 4.0 } else { 2.4 };
        let fn_gap = if kb.layout == KeyboardLayoutKind::Layout75 {
            6.0
        } else {
            0.0
        };
        let inner_w = (max_w - pad * 2.0).max(200.0);
        let inner_h = (max_h - pad * 2.0 - fn_gap).max(120.0);
        let max_u_by_h = ((inner_h - (total_rows - 1.0) * gap) / (total_rows * 0.94)).max(12.0);
        let target_w_from_h = max_u * (max_u_by_h + gap) - gap + gap_u * max_u_by_h;
        let target_w = inner_w.min(target_w_from_h).max(200.0);
        let m = kui::board_metrics(rows, target_w, gap, 0.94);
        let key_h = m.key_h;
        let board_w = m.board_w + pad * 2.0;

        let is_light = self.studio.tool == StudioTool::Light;
        let is_key = self.studio.tool == StudioTool::Key;
        let is_extra = self.studio.tool == StudioTool::Extra;
        let is_map = self.studio.tool == StudioTool::Map;

        // Animate RGB lighting smoothly while in Lighting mode.
        let rgb_phase = if is_light
            && kb.rgb.mode != 0
            && kb.rgb.mode != 1
            && kb.rgb.mode != 14
            && kb.rgb.mode != 17
        {
            let period = kui::rgb_period_ms(&kb.rgb).max(400) as f32;
            let now_ms = self.started.elapsed().as_millis() as f32;
            window.request_animation_frame();
            (now_ms % period) / period
        } else {
            0.0
        };

        let pulse_active = self.studio.kb_pulse_key.and_then(|(slot, at)| {
            let dt = at.elapsed().as_secs_f32();
            if dt < 0.75 {
                window.request_animation_frame();
                Some((slot, (1.0 - dt / 0.75).clamp(0.0, 1.0)))
            } else {
                None
            }
        });

        let chassis = gpui::linear_gradient(
            130.0,
            gpui::linear_color_stop(rgb(0x687773), 0.0),
            gpui::linear_color_stop(p.board_case, 0.8),
        );
        let cap_base = if p.dark { rgb(0x1e2a27) } else { rgb(0x313f3c) };
        let cap_mod = if p.dark { rgb(0x182320) } else { rgb(0x293633) };
        let cap_edge = if p.dark { rgb(0x2f433d) } else { rgb(0x455652) };

        let disabled_short = tr_pair(lang, "Tắt", "Off");
        let dev_id = dev.id.clone();

        let mut row_els: Vec<AnyElement> = Vec::with_capacity(rows.len());
        for (r_idx, row) in rows.iter().enumerate() {
            let mut u_cursor = 0.0f32;
            let mut row_children: Vec<AnyElement> = Vec::with_capacity(row.len());
            for (c_idx, cap) in row.iter().enumerate() {
                if cap.gap_before_u > 0.0 {
                    row_children.push(
                        div()
                            .w(px(cap.gap_before_u * m.unit))
                            .flex_none()
                            .into_any_element(),
                    );
                    u_cursor += cap.gap_before_u;
                }
                let kw = kui::key_width(cap, &m);
                let nx =
                    ((u_cursor + cap.width_u * 0.5) / (max_u + gap_u).max(1.0)).clamp(0.0, 1.0);
                let ny = ((r_idx as f32 + 0.5) / total_rows.max(1.0)).clamp(0.0, 1.0);
                u_cursor += cap.width_u;

                let slot = cap.slot;
                let selected = self.kb_selection.contains(&slot);
                let mag = kb.keys.get(slot as usize).copied().unwrap_or_default();
                let adv_tag = kb_adv_badge(kb, slot);

                let (bg_col, border_col, txt_col, sub_txt, dot_col) = if is_light {
                    let led = if kb.proto == KeyboardProtocol::RoyalKludge {
                        if kb.rgb.mode == 14 {
                            kui::key_rgb_for(kb, nx, ny, slot)
                        } else {
                            kui::key_rgb_rk_at(
                                &kb.rgb,
                                kb.supports_rgb_color,
                                kb.max_brightness,
                                nx,
                                ny,
                                slot,
                                rgb_phase,
                            )
                        }
                    } else {
                        kui::key_rgb_at(&kb.rgb, nx, ny, slot, rgb_phase)
                    };
                    let pulse_boost = pulse_active
                        .filter(|(s, _)| *s == slot)
                        .map(|(_, v)| v)
                        .unwrap_or(0.0);

                    if let Some((col, inten)) = led {
                        let k = (inten + pulse_boost * 0.5).clamp(0.0, 1.0);
                        let bg = kui::mix(cap_base, col, 0.22 + 0.42 * k);
                        let bd = kui::mix(cap_edge, col, 0.45 + 0.50 * k);
                        let tc = kui::mix(rgb(0xdbe5e1), rgb(0xffffff), k);
                        (bg, bd, tc, None, None)
                    } else if pulse_boost > 0.01 {
                        let bg = kui::mix(cap_base, p.accent, 0.45 * pulse_boost);
                        let bd = kui::mix(cap_edge, p.accent, 0.8 * pulse_boost);
                        (bg, bd, rgb(0xffffff), None, None)
                    } else {
                        let base = if kui::is_modifier(cap) {
                            cap_mod
                        } else {
                            cap_base
                        };
                        (base, cap_edge, rgb(0x8ea19b), None, None)
                    }
                } else {
                    let mut caption = None;
                    let mut mark = None;
                    if is_key {
                        if key_h >= 23.0 && m.unit >= 24.0 {
                            caption = Some(format!("{:.1}", mag.actuation_um10 as f32 / 100.0));
                        }
                        if mag.mode == 7 {
                            mark = Some(p.charge);
                        } else if mag.rapid_trigger {
                            mark = Some(p.accent);
                        }
                    } else if is_extra {
                        caption = adv_tag.map(str::to_string);
                        mark = adv_tag.map(|_| p.accent);
                    } else if is_map {
                        let layer = if self.kb_layer == 1 {
                            &kb.fn_keymap
                        } else {
                            &kb.keymap
                        };
                        let default = kui::default_entry(cap);
                        let entry = layer.get(slot as usize).copied().unwrap_or(default);
                        if entry == [0; 4] {
                            caption = Some(disabled_short.to_string());
                            mark = Some(p.danger);
                        } else if entry != default {
                            caption = Some(kui::keymap_entry_label(entry, disabled_short));
                            mark = Some(p.accent);
                        }
                    }
                    if selected {
                        (
                            p.key_sel_bg,
                            p.key_sel_skirt,
                            rgb(0xffffff),
                            caption,
                            Some(rgb(0xffffff)),
                        )
                    } else {
                        (p.key_face, p.key_skirt, p.key_text, caption, mark)
                    }
                };

                let font_sz = (m.unit * 0.32).clamp(9.0, 15.0);
                let sub_sz = (m.unit * 0.26).clamp(7.5, 11.0);
                let did = dev_id.clone();
                let cur_tool = self.studio.tool;
                let rk_per_key_mode = kb.supports_per_key_rgb && kb.rgb.mode == 14;
                let supports_color = kb.supports_rgb_color;
                let paint_color = if supports_color {
                    kb.rgb.color
                } else {
                    (255, 255, 255)
                };
                let existing_led = kb
                    .per_key_rgb
                    .get(slot as usize)
                    .copied()
                    .unwrap_or((0, 0, 0));

                row_children.push(
                    div()
                        .id(("v2-kb-key", r_idx * 32 + c_idx))
                        .relative()
                        .w(px(kw))
                        .h(px(key_h))
                        .flex_none()
                        .rounded(px((m.unit * 0.13).clamp(3.0, 7.0)))
                        .when(is_light, |d| {
                            d.bg(bg_col)
                                .border_1()
                                .border_color(border_col)
                                .hover(move |s| s.border_color(p.ink))
                        })
                        .when(!is_light, |d| {
                            let face = gpui::linear_gradient(
                                180.0,
                                gpui::linear_color_stop(kui::lighten(bg_col, 0.05), 0.0),
                                gpui::linear_color_stop(kui::mix(bg_col, border_col, 0.35), 1.0),
                            );
                            d.bg(face)
                                .border_b(px((key_h * 0.10).clamp(2.0, 4.0)))
                                .border_color(border_col)
                                .hover(move |s| s.bg(kui::lighten(bg_col, 0.12)))
                        })
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .px(px(1.0))
                        .overflow_hidden()
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                            if cur_tool == StudioTool::Light {
                                this.studio.kb_pulse_key = Some((slot, Instant::now()));
                                if rk_per_key_mode {
                                    let next_col = if existing_led == paint_color
                                        || (!supports_color && existing_led != (0, 0, 0))
                                    {
                                        (0, 0, 0)
                                    } else {
                                        paint_color
                                    };
                                    this.send(
                                        DeviceCommand::KbSetPerKeyRgb {
                                            device_id: did.clone(),
                                            colors: vec![(slot, next_col)],
                                        },
                                        cx,
                                    );
                                }
                                cx.notify();
                                return;
                            }
                            if cur_tool == StudioTool::Extra {
                                // Strictly single-key in Advanced mode.
                                this.kb_selection = vec![slot];
                                this.kb_remap_slot = slot;
                                this.studio.changing_adv_kind = false;
                                cx.notify();
                                return;
                            }
                            let additive = ev.modifiers().shift
                                || ev.modifiers().platform
                                || ev.modifiers().control;
                            this.kb_click_key(slot, additive, cx);
                            this.studio.switch_lab.reset();
                        }))
                        .when_some(dot_col, |d, dc| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(3.0))
                                    .right(px(3.0))
                                    .w(px(4.5))
                                    .h(px(4.5))
                                    .rounded_full()
                                    .bg(dc),
                            )
                        })
                        .child(
                            studio_theme::static_label(
                                match cap.legend {
                                    "Bksp" => "⌫",
                                    "Space" => "␣",
                                    other => other,
                                },
                                font_sz,
                                txt_col,
                            )
                            .line_height(px(font_sz + 2.0))
                            .font_weight(if selected {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .truncate(),
                        )
                        .when_some(sub_txt, |d, st| {
                            d.child(
                                studio_theme::static_label(st, sub_sz, txt_col.alpha(0.84))
                                    .line_height(px(sub_sz + 1.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate(),
                            )
                        })
                        .into_any_element(),
                );
            }
            let mut row_div = div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(gap))
                .children(row_children);
            if kb.layout == KeyboardLayoutKind::Layout75 && r_idx == 0 {
                row_div = row_div.child(div().flex_1()).mb(px(fn_gap)).child(
                    div()
                        .size(px(key_h))
                        .rounded_full()
                        .bg(rgb(0xdee3e1))
                        .border_2()
                        .border_color(rgb(0x8a9994))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .mt(px(1.0))
                                .w(px(2.0))
                                .h(px(key_h * 0.25))
                                .bg(rgb(0x475b54)),
                        ),
                );
            }
            row_els.push(row_div.into_any_element());
        }

        div()
            .w(px(board_w))
            .children(self.studio.marker(TourTarget::Preview))
            .p(px(pad))
            .rounded(px(board_w * 0.016))
            .bg(chassis)
            .border_b(px(3.0))
            .border_color(p.board_shadow)
            .shadow(subtle_shadow(p))
            .flex()
            .flex_col()
            .gap(px(gap))
            .children(row_els)
            .into_any_element()
    }

    fn v2_kb_quick_select_bar(
        &self,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let all = kui::layout_slots(kb);
        let wasd = kui::slots_for_hid(kb, &[26, 4, 22, 7]);
        let digits = kui::slots_for_hid(kb, &[30, 31, 32, 33, 34]);
        let arrows = kui::slots_for_hid(kb, &[82, 80, 81, 79]);
        let same = |a: &[u8], b: &[u8]| {
            if a.len() != b.len() {
                return false;
            }
            let mut x = a.to_vec();
            let mut y = b.to_vec();
            x.sort_unstable();
            y.sort_unstable();
            x == y
        };

        let all_on = !all.is_empty() && same(&self.kb_selection, &all);
        let wasd_on = !wasd.is_empty() && same(&self.kb_selection, &wasd);
        let dig_on = !digits.is_empty() && same(&self.kb_selection, &digits);
        let arr_on = !arrows.is_empty() && same(&self.kb_selection, &arrows);

        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(
                s_chip("v2-qsel-all", tr_pair(lang, "Tất cả", "All"), all_on, p).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.kb_selection = all.clone();
                        if let Some(&first) = this.kb_selection.first() {
                            this.kb_remap_slot = first;
                        }
                        this.studio.switch_lab.reset();
                        cx.notify();
                    }),
                ),
            )
            .child(
                s_chip("v2-qsel-wasd", "WASD", wasd_on, p).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.kb_selection = wasd.clone();
                        if let Some(&first) = this.kb_selection.first() {
                            this.kb_remap_slot = first;
                        }
                        this.studio.switch_lab.reset();
                        cx.notify();
                    },
                )),
            )
            .child(
                s_chip("v2-qsel-dig", "1–5", dig_on, p).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.kb_selection = digits.clone();
                        if let Some(&first) = this.kb_selection.first() {
                            this.kb_remap_slot = first;
                        }
                        this.studio.switch_lab.reset();
                        cx.notify();
                    },
                )),
            );

        if !arrows.is_empty() {
            bar = bar.child(
                s_chip("v2-qsel-arr", tr_pair(lang, "Mũi tên", "Arrows"), arr_on, p).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.kb_selection = arrows.clone();
                        if let Some(&first) = this.kb_selection.first() {
                            this.kb_remap_slot = first;
                        }
                        this.studio.switch_lab.reset();
                        cx.notify();
                    }),
                ),
            );
        }

        bar.child(
            s_chip("v2-qsel-clear", tr_pair(lang, "Bỏ chọn", "Clear"), false, p).on_click(
                cx.listener(|this, _, _, cx| {
                    this.kb_selection.clear();
                    this.studio.switch_lab.reset();
                    cx.notify();
                }),
            ),
        )
        .into_any_element()
    }

    fn v2_kb_saved_adv_bar(
        &self,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let configured: Vec<(u8, String, &'static str)> = kui::layout_slots(kb)
            .into_iter()
            .filter_map(|slot| {
                let tag = kb_adv_badge(kb, slot)?;
                Some((slot, kb_slot_label(kb, slot), tag))
            })
            .collect();

        if configured.is_empty() {
            return s_label(
                tr_pair(
                    lang,
                    "Các phím đã thiết lập sẽ xuất hiện ở đây.",
                    "Configured keys will appear here.",
                ),
                12.0,
                p.mut_text,
            )
            .py(px(4.0))
            .text_center()
            .children(self.studio.marker(TourTarget::SavedKeys))
            .into_any_element();
        }

        let pills: Vec<AnyElement> = configured
            .into_iter()
            .enumerate()
            .map(|(i, (slot, name, tag))| {
                let active = self.kb_selection.len() == 1 && self.kb_selection[0] == slot;
                s_chip(
                    ("v2-saved-adv", i),
                    format!("{} · {}", name, tag),
                    active,
                    p,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.kb_selection = vec![slot];
                    this.kb_remap_slot = slot;
                    this.studio.changing_adv_kind = false;
                    cx.notify();
                }))
                .into_any_element()
            })
            .collect();

        div()
            .id("v2-saved-keys")
            .children(self.studio.marker(TourTarget::SavedKeys))
            .w_full()
            .max_h(px(76.0))
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(7.0))
            .children(pills)
            .into_any_element()
    }

    // ── Interactive Switch Cross-Section Simulator (`v2_switch_lab`) ─────────

    fn v2_switch_lab(
        &self,
        window: &Window,
        kb: &KeyboardState,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focus_slot = self.kb_selection.first().copied();
        let focus_key = focus_slot
            .and_then(|s| kb.keys.get(s as usize).copied())
            .unwrap_or_else(|| kb.primary_key());
        let symbol = focus_slot
            .map(|s| kb_slot_label(kb, s))
            .unwrap_or_else(|| "↓".to_string());

        // Advance simulation timer if active
        if self.studio.switch_lab.sim_started.is_some() {
            window.request_animation_frame();
        }

        let lab = &self.studio.switch_lab;
        let depth_mm = lab.depth_mm;
        let active = lab.active;
        let triggered = lab.triggered;
        let extreme = lab.extreme;
        let act_mm = (focus_key.actuation_um10 as f32 / 100.0).clamp(0.1, 4.0);
        let top_mm = (focus_key.top_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let bot_mm = (focus_key.bottom_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let rt_on = focus_key.rapid_trigger;
        let rt_up = (focus_key.rt_release_um10 as f32 / 100.0).clamp(0.01, 4.0);
        let rt_down = (focus_key.rt_press_um10 as f32 / 100.0).clamp(0.01, 4.0);

        let depth_txt = kb_mm_f32(kb, depth_mm);
        let act_txt = kb_mm_f32(kb, act_mm);
        let signal_txt = if lab.done_hint {
            tr_pair(
                lang,
                "Đã nhả phím. Thử đổi điểm nhận rồi bấm lại.",
                "Released. Change the trigger point and try again.",
            )
            .to_string()
        } else if depth_mm <= 0.005 {
            if lang.eq_ignore_ascii_case("en") {
                format!("The key registers at {}. You can stop there.", act_txt)
            } else {
                format!(
                    "Nhấn sâu {} để máy nhận phím. Không cần nhấn hết hành trình.",
                    act_txt
                )
            }
        } else if active {
            if rt_on {
                let up_s = kb_mm_f32(kb, rt_up);
                if lang.eq_ignore_ascii_case("en") {
                    format!("Active. Lift {} from the deepest point to release.", up_s)
                } else {
                    format!("Đã nhận. Nhấc lên {} từ điểm sâu nhất để nhả.", up_s)
                }
            } else {
                tr_pair(
                    lang,
                    "Đã nhận. Nhấc lên trên vạch cam để nhả.",
                    "Active. Lift above the orange line to release.",
                )
                .to_string()
            }
        } else if triggered {
            let dn_s = kb_mm_f32(kb, rt_down);
            if lang.eq_ignore_ascii_case("en") {
                format!("Released. Press down {} to reactivate.", dn_s)
            } else {
                format!("Đã nhả. Nhấn xuống thêm {} để nhận lại.", dn_s)
            }
        } else if depth_mm < lab.prev_depth {
            tr_pair(lang, "Đã nhả phím.", "Released.").to_string()
        } else {
            tr_pair(
                lang,
                "Chưa nhận. Nhấn xuống qua vạch cam.",
                "Not active yet. Press down past the line.",
            )
            .to_string()
        };

        let bounds_ref = self.studio.switch_lab.bounds.clone();
        let bounds_paint = bounds_ref.clone();
        let cap_lbl = symbol.clone();
        let act_lbl = act_txt.clone();

        let switch_canvas = div()
            .id("v2-switch-lab-canvas")
            .relative()
            .w(px(if wide { 300.0 } else { 246.0 }))
            .h(px(if wide { 154.0 } else { 126.0 }))
            .flex_none()
            .cursor_ns_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.studio.switch_lab.sim_started = None;
                    let start_d = this.studio.switch_lab.depth_mm;
                    this.studio.switch_lab.drag_origin = Some((f32::from(ev.position.y), start_d));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                let Some((y0, start_d)) = this.studio.switch_lab.drag_origin else {
                    return;
                };
                let h = this
                    .studio
                    .switch_lab
                    .bounds
                    .borrow()
                    .map(|b| f32::from(b.size.height).max(40.0))
                    .unwrap_or(118.0);
                let dy = f32::from(ev.position.y) - y0;
                let next_d = start_d + dy * 5.2 / h;
                let k = this
                    .kb_live(cx)
                    .map(|(_, kb)| {
                        this.kb_selection
                            .first()
                            .and_then(|&s| kb.keys.get(s as usize).copied())
                            .unwrap_or_else(|| kb.primary_key())
                    })
                    .unwrap_or_default();
                this.studio.switch_lab.move_to(next_d, k, false);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseUpEvent, _, cx| {
                    let Some((y0, _)) = this.studio.switch_lab.drag_origin.take() else {
                        return;
                    };
                    let was_tap = (f32::from(ev.position.y) - y0).abs() < 3.0;
                    let k = this
                        .kb_live(cx)
                        .map(|(_, kb)| {
                            this.kb_selection
                                .first()
                                .and_then(|&s| kb.keys.get(s as usize).copied())
                                .unwrap_or_else(|| kb.primary_key())
                        })
                        .unwrap_or_default();
                    if was_tap {
                        this.studio.switch_lab.reset();
                        this.studio.switch_lab.sim_started = Some(Instant::now());
                    } else {
                        this.studio.switch_lab.move_to(0.0, k, true);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.studio.switch_lab.drag_origin.take().is_some() {
                        let k = this
                            .kb_live(cx)
                            .map(|(_, kb)| {
                                this.kb_selection
                                    .first()
                                    .and_then(|&s| kb.keys.get(s as usize).copied())
                                    .unwrap_or_else(|| kb.primary_key())
                            })
                            .unwrap_or_default();
                        this.studio.switch_lab.move_to(0.0, k, true);
                        cx.notify();
                    }
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        *bounds_paint.borrow_mut() = Some(bounds);
                    },
                    move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                        let x0 = f32::from(bounds.origin.x);
                        let y0 = f32::from(bounds.origin.y);
                        let w = f32::from(bounds.size.width).max(1.0);
                        let h = f32::from(bounds.size.height).max(1.0);
                        let sx = |x: f32| px(x0 + x / 240.0 * w);
                        let sy = |y: f32| px(y0 + y / 132.0 * h);
                        let sw = |dx: f32| px(dx / 240.0 * w);
                        let sh = |dy: f32| px(dy / 132.0 * h);

                        // Switch housing outer shell
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(point(sx(20.0), sy(55.0)), size(sw(86.0), sh(60.0))),
                                p.surface,
                            )
                            .border_widths(px(1.5))
                            .border_color(p.tick)
                            .corner_radii(px(4.0)),
                        );
                        // Housing inner walls
                        window.paint_quad(gpui::fill(
                            Bounds::new(point(sx(20.0), sy(55.0)), size(sw(18.0), sh(52.0))),
                            p.tick.alpha(0.35),
                        ));
                        window.paint_quad(gpui::fill(
                            Bounds::new(point(sx(88.0), sy(55.0)), size(sw(18.0), sh(52.0))),
                            p.tick.alpha(0.35),
                        ));
                        for (x, y, width) in
                            [(16.0, 53.0, 26.0), (84.0, 53.0, 26.0), (16.0, 112.0, 94.0)]
                        {
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(point(sx(x), sy(y)), size(sw(width), sh(4.0))),
                                    p.mut_text,
                                )
                                .corner_radii(px(2.0)),
                            );
                        }
                        // Base PCB plate
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(point(sx(12.0), sy(116.0)), size(sw(102.0), sh(5.0))),
                                p.tick.alpha(0.85),
                            )
                            .corner_radii(px(2.5)),
                        );

                        // Sensor lamp (glows accent when active)
                        let lamp_col = if active { p.accent } else { p.mut_text };
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(point(sx(49.0), sy(105.0)), size(sw(28.0), sh(8.0))),
                                lamp_col,
                            )
                            .corner_radii(px(3.0)),
                        );

                        // Compressed coil spring zigzag
                        let shift = depth_mm * 10.0;
                        let mut spring = PathBuilder::stroke(px(1.8));
                        for i in 0..=10 {
                            let cx_pt = if i % 2 == 1 { 74.0 } else { 52.0 };
                            let cy_pt = 58.0 + shift + (46.0 - shift) * (i as f32 / 10.0);
                            if i == 0 {
                                spring.move_to(point(sx(cx_pt), sy(cy_pt)));
                            } else {
                                spring.line_to(point(sx(cx_pt), sy(cy_pt)));
                            }
                        }
                        if let Ok(path) = spring.build() {
                            window.paint_path(path, p.mut_text);
                        }

                        // Plunger stem & magnet tip
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(53.0), sy(28.0 + shift)),
                                    size(sw(20.0), sh(29.0)),
                                ),
                                p.tick,
                            )
                            .corner_radii(px(3.0)),
                        );
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(55.0), sy(45.0 + shift)),
                                    size(sw(16.0), sh(12.0)),
                                ),
                                p.accent,
                            )
                            .corner_radii(px(2.0)),
                        );

                        // Keycap silhouette
                        let cap_point = |x, y: f32| point(sx(x), sy(y + shift));
                        let mut cap = PathBuilder::fill();
                        cap.move_to(cap_point(20.0, 14.0));
                        cap.curve_to(cap_point(28.0, 8.0), cap_point(21.0, 8.0));
                        cap.line_to(cap_point(98.0, 8.0));
                        cap.curve_to(cap_point(106.0, 14.0), cap_point(105.0, 8.0));
                        cap.line_to(cap_point(112.0, 32.0));
                        cap.curve_to(cap_point(106.0, 37.0), cap_point(113.0, 37.0));
                        cap.line_to(cap_point(20.0, 37.0));
                        cap.curve_to(cap_point(14.0, 32.0), cap_point(13.0, 37.0));
                        cap.close();
                        if let Ok(path) = cap.build() {
                            window.paint_path(
                                path,
                                if active { rgb(0xb63922) } else { rgb(0x526b62) },
                            );
                        }
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(cap_point(21.0, 7.0), size(sw(84.0), sh(23.0))),
                                rgb(0x364e46),
                            )
                            .corner_radii(px(6.0)),
                        );

                        for i in 0..=4 {
                            let mark = if i % 2 == 0 { 6.0 } else { 4.0 };
                            let y = 15.0 + 25.0 * i as f32;
                            window.paint_quad(gpui::fill(
                                Bounds::new(point(sx(145.0), sy(y)), size(sw(mark), px(1.0))),
                                p.mut_text,
                            ));
                        }
                        // Vertical 0..4 mm gauge bar
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(point(sx(133.0), sy(15.0)), size(sw(10.0), sh(100.0))),
                                p.track,
                            )
                            .corner_radii(px(5.0)),
                        );
                        // Filled depth bar
                        if depth_mm > 0.01 {
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(
                                        point(sx(133.0), sy(15.0)),
                                        size(sw(10.0), sh(depth_mm * 25.0)),
                                    ),
                                    p.accent,
                                )
                                .corner_radii(px(4.0)),
                            );
                        }

                        // Deadzones (top & bottom)
                        if top_mm > 0.005 {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(sx(132.0), sy(15.0)),
                                    size(sw(12.0), sh(top_mm * 25.0)),
                                ),
                                p.mut_text.alpha(0.32),
                            ));
                        }
                        if bot_mm > 0.005 {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(sx(132.0), sy(115.0 - bot_mm * 25.0)),
                                    size(sw(12.0), sh(bot_mm * 25.0)),
                                ),
                                p.mut_text.alpha(0.32),
                            ));
                        }

                        // Rapid Trigger dynamic band
                        if rt_on && triggered {
                            let lo = if active {
                                (extreme - rt_up).max(0.0)
                            } else {
                                extreme
                            };
                            let hi = if active {
                                extreme
                            } else {
                                (extreme + rt_down).min(4.0)
                            };
                            if hi > lo {
                                window.paint_quad(
                                    gpui::fill(
                                        Bounds::new(
                                            point(sx(131.0), sy(15.0 + lo * 25.0)),
                                            size(sw(14.0), sh((hi - lo) * 25.0)),
                                        ),
                                        p.accent.alpha(0.36),
                                    )
                                    .corner_radii(px(2.0)),
                                );
                            }
                        }

                        // Actuation trigger line
                        let act_y = 15.0 + act_mm * 25.0;
                        let mut line = PathBuilder::stroke(px(2.0));
                        line.move_to(point(sx(127.0), sy(act_y)));
                        line.line_to(point(sx(154.0), sy(act_y)));
                        if let Ok(path) = line.build() {
                            window.paint_path(path, p.accent);
                        }

                        // Depth pointer arrow
                        let ptr_y = 15.0 + depth_mm * 25.0;
                        let mut ptr = PathBuilder::fill();
                        ptr.move_to(point(sx(119.0), sy(ptr_y - 4.5)));
                        ptr.line_to(point(sx(129.0), sy(ptr_y)));
                        ptr.line_to(point(sx(119.0), sy(ptr_y + 4.5)));
                        ptr.close();
                        if let Ok(path) = ptr.build() {
                            window.paint_path(path, p.ink);
                        }
                    },
                )
                .size_full(),
            )
            // Keycap symbol overlay tracking plunger depth
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(22.0 / 240.0))
                    .top(gpui::relative((11.0 + depth_mm * 10.0) / 132.0))
                    .w(gpui::relative(82.0 / 240.0))
                    .flex()
                    .justify_center()
                    .child(
                        s_label(cap_lbl, 14.0, rgb(0xffffff))
                            .font_weight(FontWeight::BOLD)
                            .truncate(),
                    ),
            )
            // Scale labels (0 mm, Trigger, 4 mm)
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(157.0 / 240.0))
                    .top(px(6.0))
                    .child(s_label("0 mm", 12.0, p.mut_text)),
            )
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(157.0 / 240.0))
                    .top(gpui::relative(
                        ((15.0 + act_mm * 25.0).clamp(36.0, 82.0) - 10.0) / 132.0,
                    ))
                    .flex()
                    .flex_col()
                    .child(
                        s_label(tr_pair(lang, "Điểm nhận", "Trigger"), 11.5, p.deep)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(s_label(act_lbl, 11.5, p.deep).font_weight(FontWeight::BOLD)),
            )
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(157.0 / 240.0))
                    .bottom(px(6.0))
                    .child(s_label("4 mm", 12.0, p.mut_text)),
            );

        let title = if focus_slot.is_some() {
            if lang.eq_ignore_ascii_case("en") {
                format!("Try key {}", symbol)
            } else {
                format!("Thử nhấn {}", symbol)
            }
        } else {
            tr_pair(lang, "Thử phím mẫu", "Sample switch").to_string()
        };

        div()
            .w_full()
            .max_w(px(if wide { 820.0 } else { 640.0 }))
            .pt(px(10.0))
            .border_t_1()
            .border_color(p.tick)
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(switch_canvas)
            .children(self.studio.marker(TourTarget::Lab))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                s_label(title, 13.5, p.ink)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                s_label(depth_txt, 12.0, if active { p.deep } else { p.mut_text })
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(
                        s_label(signal_txt, 12.0, p.sub)
                            .min_h(px(34.0))
                            .line_height(px(16.0)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .mt(px(2.0))
                            .child(
                                s_btn(
                                    "v2-switch-sim-btn",
                                    tr_pair(lang, "Nhấn thử", "Simulate"),
                                    p,
                                )
                                .h(px(30.0))
                                .flex_row_reverse()
                                .child(s_icon("icons/play.svg", 12.0, p.ink))
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.studio.switch_lab.reset();
                                        this.studio.switch_lab.sim_started = Some(Instant::now());
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(s_label(
                                tr_pair(lang, "hoặc kéo nắp phím", "or drag keycap"),
                                12.0,
                                p.mut_text,
                            )),
                    ),
            )
            .into_any_element()
    }

    // ── Inspector 1: Hall Effect (`Phím từ`) ─────────────────────────────────

    pub(super) fn v2_kb_hall_inspector(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hall_section = |target, title, rows, palette| {
            kb_section_body(title, rows, palette)
                .children(self.studio.marker(target))
                .into_any_element()
        };
        let mut sections: Vec<AnyElement> = Vec::new();

        // 1. Quick Presets (Entire keyboard) + optional YC3121 Magnetic Mode
        let mut preset_children: Vec<AnyElement> = Vec::new();
        let presets: [(&str, u16, bool, u16); 3] = [
            ("FPS / Valorant", 20, true, 20),
            ("Gaming", 50, true, 20),
            (tr_pair(lang, "Gõ văn bản", "Typing"), 200, false, 20),
        ];
        preset_children.push(
            s_seg_track(
                p,
                presets
                    .into_iter()
                    .enumerate()
                    .map(|(i, (lbl, ap, rt, rv))| {
                        let active = self.studio.kb_preset_idx == Some(i);
                        s_seg_item(("v2-kb-preset", i), lbl, active, p)
                            .style(|d| d.px(px(3.0)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.studio.kb_preset_idx = Some(i);
                                this.kb_apply_preset(ap, rt, rv, false, cx);
                                this.studio.switch_lab.reset();
                                cx.notify();
                            }))
                    })
                    .collect(),
            )
            .into_any_element(),
        );

        if let Some(mag_mode) = kb.mag_preset_mode {
            let did = dev.id.clone();
            let labels = [
                tr_pair(lang, "Êm ái (2.0)", "Soft (2.0)"),
                tr_pair(lang, "Nhạy (0.5)", "Fast (0.5)"),
                tr_pair(lang, "Gaming (+RT)", "Gaming (+RT)"),
                tr_pair(lang, "Tùy chỉnh", "Custom"),
            ];
            preset_children.push(
                div()
                    .mt(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(kb_heading_with_help(
                        "v2-help-preset",
                        tr_pair(lang, "Chế độ từ", "Magnetic mode"),
                        HelpTopic::Preset,
                        None,
                        p,
                        cx,
                    ))
                    .child(div().grid().grid_cols(2).gap(px(6.0)).children(
                        labels.into_iter().enumerate().map(|(i, lbl)| {
                            let did = did.clone();
                            s_option(("v2-mag-mode", i), lbl, mag_mode as usize == i, p)
                                .h(px(30.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.studio.kb_preset_idx = None;
                                    this.send(
                                        DeviceCommand::KbSetMagPreset {
                                            device_id: did.clone(),
                                            preset: i as u8,
                                        },
                                        cx,
                                    );
                                }))
                        }),
                    ))
                    .into_any_element(),
            );
        }

        sections.push(kb_section(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    s_label(
                        tr_pair(lang, "Cấu hình nhanh", "Quick presets"),
                        13.5,
                        p.ink,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
                .child(s_label(
                    tr_pair(lang, "Cả bàn phím", "Entire keyboard"),
                    12.0,
                    p.mut_text,
                ))
                .into_any_element(),
            preset_children,
            p,
        ));

        // 2. When NO keys are selected: show clear guided prompts (never auto-select WASD).
        if self.kb_selection.is_empty() {
            sections.push(hall_section(TourTarget::Actuation,
                kb_heading_with_help(
                    "v2-help-act-empty",
                    tr_pair(lang, "Điểm nhận", "Actuation"),
                    HelpTopic::Act,
                    None,
                    p,
                    cx,
                ),
                vec![s_label(
                    tr_pair(
                        lang,
                        "Chọn phím trên sơ đồ để chỉnh độ sâu cần nhấn. Thử mô phỏng bên trái để xem khi nào máy nhận tín hiệu.",
                        "Select keys on the board to adjust actuation depth. Try the switch simulator on the left to see when it registers.",
                    ),
                    12.0,
                    p.sub,
                )
                .into_any_element()],
                p,
            ));
            sections.push(hall_section(
                TourTarget::RapidTrigger,
                kb_heading_with_help(
                    "v2-help-rt-empty",
                    "Rapid Trigger",
                    HelpTopic::Rt,
                    None,
                    p,
                    cx,
                ),
                vec![s_label(
                    tr_pair(
                        lang,
                        "Nhấc nhẹ để nhả rồi nhấn lại nhanh. Bấm dấu hỏi để xem ví dụ.",
                        "Lift slightly to release and press again quickly. Click ? for an example.",
                    ),
                    12.0,
                    p.sub,
                )
                .into_any_element()],
                p,
            ));
            sections.push(kb_section(
                kb_heading_with_help(
                    "v2-help-socd-empty",
                    "SOCD / Snap Tap",
                    HelpTopic::Socd,
                    None,
                    p,
                    cx,
                ),
                vec![
                    s_label(
                        tr_pair(
                            lang,
                            "Ưu tiên phím nhấn sau khi giữ hai phím đối hướng.",
                            "Give priority to the last pressed of two opposing keys.",
                        ),
                        12.0,
                        p.sub,
                    )
                    .into_any_element(),
                    div().h(px(6.0)).into_any_element(),
                    kb_heading_with_help(
                        "v2-help-dead-empty",
                        tr_pair(lang, "Vùng chết", "Dead zones"),
                        HelpTopic::Dead,
                        None,
                        p,
                        cx,
                    ),
                    s_label(
                        tr_pair(
                            lang,
                            "Bỏ qua chuyển động rất nhỏ ở cuối hành trình.",
                            "Ignore tiny movements at the ends of key travel.",
                        ),
                        12.0,
                        p.sub,
                    )
                    .into_any_element(),
                ],
                p,
            ));

            return div()
                .w_full()
                .flex()
                .flex_col()
                .children(sections)
                .into_any_element();
        }

        // Keys selected: inspect first selected key (and range if mixed)
        let first_slot = self.kb_selection[0];
        let fk = kb
            .keys
            .get(first_slot as usize)
            .copied()
            .unwrap_or_default();
        let step = kb.travel_step_um10.max(1) as f32;
        let lo_ap = kb.min_travel_um10.max(kb.travel_step_um10.max(1)) as f32;
        let hi_ap = kb.max_travel_um10.max(lo_ap as u16) as f32;
        let scope_txt = if self.kb_selection.len() <= 4 {
            self.kb_selection
                .iter()
                .map(|&s| kb_slot_label(kb, s))
                .collect::<Vec<_>>()
                .join(" · ")
        } else if lang.eq_ignore_ascii_case("en") {
            format!("{} keys", self.kb_selection.len())
        } else {
            format!("{} phím", self.kb_selection.len())
        };

        // Actuation section
        let act_presets: [(u16, &str); 4] = [
            (20, "0.2 mm"),
            (50, "0.5 mm"),
            (100, "1.0 mm"),
            (200, "2.0 mm"),
        ];
        sections.push(hall_section(
            TourTarget::Actuation,
            kb_heading_with_help(
                "v2-help-act",
                tr_pair(lang, "Điểm nhận", "Actuation"),
                HelpTopic::Act,
                Some(kb_scope_pill(scope_txt, p)),
                p,
                cx,
            ),
            vec![
                s_label(
                    tr_pair(
                        lang,
                        "Số càng nhỏ, phím càng nhạy. Nếu hay gõ nhầm, hãy tăng lên.",
                        "Smaller values trigger earlier. Raise it if you mistype.",
                    ),
                    11.5,
                    p.sub,
                )
                .into_any_element(),
                self.v2_kb_slider_row(
                    "v2-sl-act",
                    tr_pair(lang, "Độ sâu cần nhấn", "Trigger depth"),
                    kb_mm_fmt(kb, fk.actuation_um10),
                    SliderSpec {
                        which: KbSlider::Actuation,
                        value: fk.actuation_um10 as f32,
                        min: lo_ap,
                        max: hi_ap,
                        step,
                    },
                    p,
                    cx,
                ),
                div()
                    .w_full()
                    .flex()
                    .gap(px(5.0))
                    .children(act_presets.into_iter().enumerate().map(|(i, (um10, lbl))| {
                        s_option(("v2-act-pre", i), lbl, fk.actuation_um10 == um10, p)
                            .flex_1()
                            .h(px(28.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.studio.kb_preset_idx = None;
                                this.kb_set_param(KbSlider::Actuation, um10, cx);
                                this.studio.switch_lab.reset();
                            }))
                    }))
                    .into_any_element(),
            ],
            p,
        ));

        // Rapid Trigger section
        let rt_on = fk.rapid_trigger;
        let rt_lo = 10.0f32.max(step);
        let mut rt_children: Vec<AnyElement> = vec![
            s_label(
                tr_pair(
                    lang,
                    "Nhấc nhẹ để nhả, nhấn lại ngay để lặp phím. Hữu ích khi đổi hướng trong game.",
                    "Lift slightly to release, press again immediately to repeat.",
                ),
                11.5,
                p.sub,
            )
            .into_any_element(),
        ];
        if rt_on {
            rt_children.push(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        s_label(
                            tr_pair(lang, "Dùng chung hai ngưỡng", "Link press & release"),
                            12.5,
                            p.ink,
                        )
                        .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        s_toggle("v2-rt-linked", self.kb_rt_linked, true, p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.kb_rt_linked = !this.kb_rt_linked;
                                if this.kb_rt_linked
                                    && let Some((_, kb)) = this.kb_live(cx)
                                    && let Some(&s) = this.kb_selection.first()
                                {
                                    let v = kb
                                        .keys
                                        .get(s as usize)
                                        .map(|k| k.rt_press_um10)
                                        .unwrap_or(20);
                                    this.kb_set_param(KbSlider::RtPress, v, cx);
                                }
                                cx.notify();
                            },
                        )),
                    )
                    .into_any_element(),
            );
            rt_children.push(self.v2_kb_slider_row(
                "v2-sl-rt-down",
                tr_pair(lang, "↓ Nhấn lại", "↓ Press again"),
                kb_mm_fmt(kb, fk.rt_press_um10),
                SliderSpec {
                    which: KbSlider::RtPress,
                    value: fk.rt_press_um10 as f32,
                    min: rt_lo,
                    max: 250.0,
                    step,
                },
                p,
                cx,
            ));
            rt_children.push(self.v2_kb_slider_row(
                "v2-sl-rt-up",
                tr_pair(lang, "↑ Nhả phím", "↑ Release"),
                kb_mm_fmt(kb, fk.rt_release_um10),
                SliderSpec {
                    which: KbSlider::RtRelease,
                    value: fk.rt_release_um10 as f32,
                    min: rt_lo,
                    max: 250.0,
                    step,
                },
                p,
                cx,
            ));
        }

        sections.push(hall_section(
            TourTarget::RapidTrigger,
            kb_heading_with_help(
                "v2-help-rt",
                "Rapid Trigger",
                HelpTopic::Rt,
                Some(
                    s_toggle("v2-rt-master", rt_on, true, p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.kb_preset_idx = None;
                            this.kb_toggle_rt(cx);
                            this.studio.switch_lab.reset();
                        }))
                        .into_any_element(),
                ),
                p,
                cx,
            ),
            rt_children,
            p,
        ));

        // SOCD / Snap Tap section
        let mut socd_pairs: Vec<(u8, u8)> = Vec::new();
        let a_slot = kui::slots_for_hid(kb, &[4]).first().copied();
        let d_slot = kui::slots_for_hid(kb, &[7]).first().copied();
        let w_slot = kui::slots_for_hid(kb, &[26]).first().copied();
        let s_slot = kui::slots_for_hid(kb, &[22]).first().copied();
        if let (Some(a), Some(d)) = (a_slot, d_slot) {
            socd_pairs.push((a, d));
        }
        if let (Some(w), Some(s)) = (w_slot, s_slot) {
            socd_pairs.push((w, s));
        }
        // Include active hardware SOCD pairs
        for (idx, k) in kb.keys.iter().enumerate() {
            if k.mode == 7 && k.socd_partner != 0xFF {
                let (lo, hi) = if (idx as u8) < k.socd_partner {
                    (idx as u8, k.socd_partner)
                } else {
                    (k.socd_partner, idx as u8)
                };
                if !socd_pairs
                    .iter()
                    .any(|&(x, y)| (x == lo && y == hi) || (x == hi && y == lo))
                {
                    socd_pairs.push((lo, hi));
                }
            }
        }
        // Include dynamic 2-key selection pair
        if self.kb_selection.len() == 2 {
            let (x, y) = (self.kb_selection[0], self.kb_selection[1]);
            if x != y
                && !socd_pairs
                    .iter()
                    .any(|&(a, b)| (a == x && b == y) || (a == y && b == x))
            {
                socd_pairs.push((x, y));
            }
        }

        let did = dev.id.clone();
        let mut socd_children: Vec<AnyElement> = vec![
            s_label(
                tr_pair(
                    lang,
                    "Giữ A rồi nhấn D, máy chỉ nhận D. Chọn hai phím trên sơ đồ để tạo cặp khác.",
                    "Hold A then press D to output only D. Select any two keys to add a custom pair.",
                ),
                11.5,
                p.sub,
            )
            .into_any_element(),
        ];
        for (i, (ka, kb_s)) in socd_pairs.into_iter().enumerate() {
            let on = kb
                .keys
                .get(ka as usize)
                .is_some_and(|c| c.mode == 7 && c.socd_partner == kb_s);
            let pair_lbl = format!("{} ↔ {}", kb_slot_label(kb, ka), kb_slot_label(kb, kb_s));
            let did = did.clone();
            socd_children.push(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(s_label(pair_lbl, 12.5, p.ink).font_weight(FontWeight::MEDIUM))
                    .child(
                        s_toggle(("v2-socd-pair", i), on, true, p).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::KbSetSocdPair {
                                        device_id: did.clone(),
                                        key_a: ka,
                                        key_b: kb_s,
                                        enabled: !on,
                                    },
                                    cx,
                                );
                            },
                        )),
                    )
                    .into_any_element(),
            );
        }

        sections.push(kb_section(
            kb_heading_with_help(
                "v2-help-socd",
                "SOCD / Snap Tap",
                HelpTopic::Socd,
                None,
                p,
                cx,
            ),
            socd_children,
            p,
        ));

        // Deadzones section
        let mut dz_children: Vec<AnyElement> = vec![
            s_label(
                tr_pair(
                    lang,
                    "Bỏ qua chuyển động nhỏ ở cuối hành trình để tránh tín hiệu chập chờn.",
                    "Ignore tiny jitter near the end of key travel.",
                ),
                11.5,
                p.sub,
            )
            .into_any_element(),
            self.v2_kb_slider_row(
                "v2-sl-dz-bot",
                tr_pair(lang, "Đáy", "Bottom"),
                kb_mm_fmt(kb, fk.bottom_deadzone_um10),
                SliderSpec {
                    which: KbSlider::DzBottom,
                    value: fk.bottom_deadzone_um10 as f32,
                    min: 0.0,
                    max: 100.0,
                    step,
                },
                p,
                cx,
            ),
        ];
        if kb.supports_top_deadzone {
            dz_children.push(self.v2_kb_slider_row(
                "v2-sl-dz-top",
                tr_pair(lang, "Đỉnh", "Top"),
                kb_mm_fmt(kb, fk.top_deadzone_um10),
                SliderSpec {
                    which: KbSlider::DzTop,
                    value: fk.top_deadzone_um10 as f32,
                    min: 0.0,
                    max: 100.0,
                    step,
                },
                p,
                cx,
            ));
        }

        sections.push(kb_section(
            kb_heading_with_help(
                "v2-help-dead",
                tr_pair(lang, "Vùng chết", "Dead zones"),
                HelpTopic::Dead,
                None,
                p,
                cx,
            ),
            dz_children,
            p,
        ));

        div()
            .w_full()
            .flex()
            .flex_col()
            .children(sections)
            .into_any_element()
    }

    // ── Inspector 2: Advanced (`Nâng cao`: DKS / Mod-Tap / Toggle) ───────────

    pub(super) fn v2_kb_advanced_inspector(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let single_slot = if self.kb_selection.len() == 1 {
            Some(self.kb_selection[0])
        } else {
            None
        };
        let key_name = single_slot.map(|s| kb_slot_label(kb, s));
        let cur_mode = single_slot
            .and_then(|s| kb.keys.get(s as usize).map(|k| k.mode))
            .unwrap_or(0);
        let active_kind: usize = match cur_mode {
            2 => 1,
            3 => 2,
            4 | 5 => 3,
            _ => 0,
        };
        let choosing = single_slot.is_none() || active_kind == 0 || self.studio.changing_adv_kind;

        let kind_meta: [(usize, &'static str, &str, HelpTopic); 3] = [
            (
                1,
                "DKS",
                tr_pair(
                    lang,
                    "Gán tối đa 4 hành động theo độ sâu khi nhấn và nhả.",
                    "Assign up to 4 actions across press and release depth.",
                ),
                HelpTopic::Dks,
            ),
            (
                2,
                "Mod-Tap",
                tr_pair(
                    lang,
                    "Bấm nhanh ra một phím, giữ lâu ra phím khác.",
                    "Tap for one key, hold for another.",
                ),
                HelpTopic::ModTap,
            ),
            (
                3,
                "Toggle",
                tr_pair(
                    lang,
                    "Bấm một lần để giữ phím, bấm lần nữa để nhả.",
                    "Press once to hold, press again to release.",
                ),
                HelpTopic::Toggle,
            ),
        ];

        let key_badge = |txt: String| {
            div()
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(7.0))
                .bg(p.pale)
                .border_1()
                .border_color(p.accent.alpha(0.45))
                .child(s_label(txt, 12.0, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element()
        };

        if choosing {
            let mut body: Vec<AnyElement> = Vec::new();
            if single_slot.is_none() {
                body.push(
                    s_label(
                        tr_pair(
                            lang,
                            "Chọn một phím trên sơ đồ trước khi thiết lập.",
                            "Select a single key on the board to configure it.",
                        ),
                        12.0,
                        p.sub,
                    )
                    .into_any_element(),
                );
            }

            let did = dev.id.clone();
            let mut choices = div().w_full().flex().flex_col();
            for (kind, name, desc, topic) in kind_meta {
                let is_cur = active_kind == kind;
                let did_c = did.clone();
                let mut row_card = div()
                    .id(("v2-adv-kind", kind))
                    .flex_1()
                    .min_w(px(0.0))
                    .px(px(4.0))
                    .py(px(16.0))
                    .flex()
                    .items_center()
                    .gap(px(15.0))
                    .child(adv_kind_curve_canvas(kind, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(s_label(name, 14.0, p.ink).font_weight(FontWeight::SEMIBOLD))
                            .child(s_label(desc, 12.0, p.mut_text).line_height(px(17.5))),
                    );

                if let Some(slot) = single_slot {
                    let dks_init = kb_dks_config_for(kb, slot);
                    let mt_init = kb_mt_config_for(kb, slot);
                    let own = kb_default_slot_entry(kb, slot);
                    row_card = row_card
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .child(
                            s_label(
                                if is_cur { "✓" } else { "›" },
                                14.0,
                                if is_cur { p.deep } else { p.mut_text },
                            )
                            .font_weight(FontWeight::BOLD),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.studio.changing_adv_kind = false;
                            match kind {
                                1 => this.send(
                                    DeviceCommand::KbSetDks {
                                        device_id: did_c.clone(),
                                        matrix_index: slot,
                                        config: dks_init,
                                    },
                                    cx,
                                ),
                                2 => this.send(
                                    DeviceCommand::KbSetModTap {
                                        device_id: did_c.clone(),
                                        matrix_index: slot,
                                        config: mt_init,
                                    },
                                    cx,
                                ),
                                _ => this.send(
                                    DeviceCommand::KbSetToggleKey {
                                        device_id: did_c.clone(),
                                        matrix_index: slot,
                                        hold_mode: false,
                                        entry: own,
                                    },
                                    cx,
                                ),
                            }
                            cx.notify();
                        }));
                }

                choices = choices.child(
                    div()
                        .w_full()
                        .border_b_1()
                        .border_color(p.edge)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(row_card)
                        .child(
                            s_help_btn(("v2-help-adv-choice", kind), p)
                                .size(px(30.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.studio.dialog = StudioDialog::Explainer(topic);
                                    cx.notify();
                                })),
                        ),
                );
            }
            body.push(choices.into_any_element());

            if self.studio.changing_adv_kind && single_slot.is_some() {
                body.push(
                    s_btn("v2-adv-cancel-chg", tr_pair(lang, "Hủy", "Cancel"), p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.changing_adv_kind = false;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }

            let head = if let Some(nm) = key_name {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(key_badge(nm))
                    .child(
                        s_label(tr_pair(lang, "Chọn kiểu", "Choose behavior"), 13.5, p.ink)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .into_any_element()
            } else {
                s_label(
                    tr_pair(lang, "Ba cách dùng một phím", "Three ways to use a key"),
                    13.5,
                    p.ink,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element()
            };

            return div()
                .w_full()
                .py(px(15.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(head)
                .children(body)
                .into_any_element();
        }

        // Active single-key editor (DKS / Mod-Tap / Toggle)
        let slot = single_slot.unwrap();
        let name = key_name.unwrap();
        let did = dev.id.clone();
        let (kind_name, help_topic) = match active_kind {
            1 => ("DKS", HelpTopic::Dks),
            2 => ("Mod-Tap", HelpTopic::ModTap),
            _ => ("Toggle", HelpTopic::Toggle),
        };

        let header = kb_section(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(key_badge(name.clone()))
                        .child(s_label(kind_name, 14.0, p.ink).font_weight(FontWeight::SEMIBOLD))
                        .child(s_help_btn("v2-help-adv-cur", p).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.studio.dialog = StudioDialog::Explainer(help_topic);
                                cx.notify();
                            },
                        ))),
                )
                .child(
                    s_btn(
                        "v2-adv-change-kind",
                        tr_pair(lang, "Đổi kiểu", "Change type"),
                        p,
                    )
                    .h(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.studio.changing_adv_kind = true;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            vec![],
            p,
        );

        let editor: AnyElement = match active_kind {
            1 => {
                // DKS Editor
                let dks = kb_dks_config_for(kb, slot);
                let step = kb.travel_step_um10.max(1) as f32;
                let lo = kb.min_travel_um10.max(kb.travel_step_um10.max(1)) as f32;
                let hi = kb.max_travel_um10.max(lo as u16) as f32;
                let stage_names = [
                    tr_pair(lang, "Nhấn nông", "Light press"),
                    tr_pair(lang, "Nhấn sâu", "Deep press"),
                    tr_pair(lang, "Nhả sâu", "Deep release"),
                    tr_pair(lang, "Nhả nông", "Light release"),
                ];
                let mut rows: Vec<AnyElement> = vec![
                    v2_dks_plot_canvas(
                        dks.dynamic_travel_um10 as f32 / 100.0,
                        kb_mm_fmt(kb, dks.dynamic_travel_um10),
                        lang,
                        p,
                    ),
                    self.v2_kb_slider_row(
                        "v2-sl-dks-deep",
                        tr_pair(lang, "Điểm nhấn sâu", "Deep press"),
                        kb_mm_fmt(kb, dks.dynamic_travel_um10),
                        SliderSpec { which: KbSlider::DksTravel, value: dks.dynamic_travel_um10 as f32, min: lo, max: hi, step },
                        p,
                        cx,
                    ),
                    s_label(
                        tr_pair(
                            lang,
                            "Chọn hành động theo số trên hình. Bỏ trống mốc không dùng.",
                            "Assign actions matching the numbered points. Leave unused points empty.",
                        ),
                        11.5,
                        p.sub,
                    )
                    .into_any_element(),
                ];

                for (i, st_lbl) in stage_names.into_iter().enumerate() {
                    let entry = dks.keys[i];
                    let assigned = entry != [0; 4];
                    let val_lbl = if assigned {
                        kui::keymap_entry_label(entry, tr_pair(lang, "Trống", "Empty"))
                    } else {
                        tr_pair(lang, "Chọn phím", "Choose key").to_string()
                    };
                    let src_name = name.clone();
                    let st_lbl_s = st_lbl.to_string();
                    rows.push(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .w(px(20.0))
                                            .h(px(20.0))
                                            .rounded_full()
                                            .bg(p.primary)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                s_label(format!("{}", i + 1), 10.5, p.primary_ink)
                                                    .font_weight(FontWeight::BOLD),
                                            ),
                                    )
                                    .child(s_label(st_lbl, 12.5, p.ink)),
                            )
                            .child(
                                s_btn(("v2-dks-pick", i), format!("{}  ›", val_lbl), p)
                                    .h(px(30.0))
                                    .when(!assigned, |d| d.opacity(0.75))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.studio.dialog =
                                            StudioDialog::ActionPicker(ActionPickerState {
                                                source_slot: slot,
                                                source_label: src_name.clone(),
                                                target: PickerTarget::DksStep(i),
                                                step_label: st_lbl_s.clone(),
                                                current: entry,
                                                group: 0,
                                                query: String::new(),
                                                capture: false,
                                            });
                                        cx.notify();
                                    })),
                            )
                            .into_any_element(),
                    );
                }

                kb_section(div().into_any_element(), rows, p)
            }
            2 => {
                // Mod-Tap Editor
                let mt = kb_mt_config_for(kb, slot);
                let tap_lbl =
                    kui::keymap_entry_label(mt.tap_key, tr_pair(lang, "Chọn phím", "Choose key"));
                let hold_lbl =
                    kui::keymap_entry_label(mt.hold_key, tr_pair(lang, "Chọn phím", "Choose key"));
                let tap_title = tr_pair(lang, "Bấm nhanh", "Tap");
                let hold_title = tr_pair(lang, "Giữ lâu", "Hold");
                let example = if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "Release before {} ms for {}. Hold for {} ms or more for {}.",
                        mt.hold_ms, tap_lbl, mt.hold_ms, hold_lbl
                    )
                } else {
                    format!(
                        "Thả trước {} ms để gửi {}. Giữ từ {} ms để gửi {}.",
                        mt.hold_ms, tap_lbl, mt.hold_ms, hold_lbl
                    )
                };
                let src1 = name.clone();
                let src2 = name.clone();

                let diagram = div()
                    .w_full()
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.edge)
                    .flex()
                    .items_center()
                    .justify_around()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(key_badge(tap_lbl.clone()))
                            .child(s_label(tap_title, 11.0, p.sub)),
                    )
                    .child(div().w(px(1.0)).h(px(34.0)).bg(p.edge))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(key_badge(hold_lbl.clone()))
                            .child(s_label(hold_title, 11.0, p.sub)),
                    )
                    .into_any_element();

                kb_section(
                    div().into_any_element(),
                    vec![
                        diagram,
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(s_label(tap_title, 12.5, p.ink))
                            .child(
                                s_btn("v2-mt-pick-tap", format!("{}  ›", tap_lbl), p)
                                    .h(px(30.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.studio.dialog =
                                            StudioDialog::ActionPicker(ActionPickerState {
                                                source_slot: slot,
                                                source_label: src1.clone(),
                                                target: PickerTarget::ModTapTap,
                                                step_label: tap_title.to_string(),
                                                current: mt.tap_key,
                                                group: 0,
                                                query: String::new(),
                                                capture: false,
                                            });
                                        cx.notify();
                                    })),
                            )
                            .into_any_element(),
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(s_label(hold_title, 12.5, p.ink))
                            .child(
                                s_btn("v2-mt-pick-hold", format!("{}  ›", hold_lbl), p)
                                    .h(px(30.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.studio.dialog =
                                            StudioDialog::ActionPicker(ActionPickerState {
                                                source_slot: slot,
                                                source_label: src2.clone(),
                                                target: PickerTarget::ModTapHold,
                                                step_label: hold_title.to_string(),
                                                current: mt.hold_key,
                                                group: 1,
                                                query: String::new(),
                                                capture: false,
                                            });
                                        cx.notify();
                                    })),
                            )
                            .into_any_element(),
                        self.v2_kb_slider_row(
                            "v2-sl-mt-ms",
                            tr_pair(lang, "Ngưỡng giữ", "Hold threshold"),
                            format!("{} ms", mt.hold_ms),
                            SliderSpec {
                                which: KbSlider::MtTime,
                                value: mt.hold_ms as f32,
                                min: 50.0,
                                max: 1000.0,
                                step: 10.0,
                            },
                            p,
                            cx,
                        ),
                        s_label(example, 11.5, p.sub).into_any_element(),
                    ],
                    p,
                )
            }
            _ => {
                // Toggle Editor (`mode == 4` hold / `mode == 5` toggle)
                let hold_mode = cur_mode == 4;
                let own = kb_default_slot_entry(kb, slot);
                let did1 = did.clone();
                let did2 = did.clone();
                let diagram = div()
                    .w_full()
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.edge)
                    .flex()
                    .items_center()
                    .justify_around()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(key_badge(format!("{} ↓", name)))
                            .child(s_label(
                                if hold_mode {
                                    tr_pair(lang, "Khi nhấn", "On press")
                                } else {
                                    tr_pair(lang, "Lần bấm 1", "First press")
                                },
                                11.0,
                                p.sub,
                            )),
                    )
                    .child(div().w(px(1.0)).h(px(34.0)).bg(p.edge))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(key_badge(format!("{} ↑", name)))
                            .child(s_label(
                                if hold_mode {
                                    tr_pair(lang, "Khi thả", "On release")
                                } else {
                                    tr_pair(lang, "Lần bấm 2", "Second press")
                                },
                                11.0,
                                p.sub,
                            )),
                    )
                    .into_any_element();

                kb_section(
                    s_label(tr_pair(lang, "Cách giữ phím", "Hold behavior"), 13.0, p.ink)
                        .font_weight(FontWeight::SEMIBOLD)
                        .into_any_element(),
                    vec![
                        s_seg_track(
                            p,
                            vec![
                                s_seg_item(
                                    "v2-tgl-toggle",
                                    tr_pair(lang, "Bật / tắt", "Toggle"),
                                    !hold_mode,
                                    p,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::KbSetToggleKey {
                                            device_id: did1.clone(),
                                            matrix_index: slot,
                                            hold_mode: false,
                                            entry: own,
                                        },
                                        cx,
                                    );
                                })),
                                s_seg_item(
                                    "v2-tgl-hold",
                                    tr_pair(lang, "Nhấn giữ", "Hold"),
                                    hold_mode,
                                    p,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::KbSetToggleKey {
                                            device_id: did2.clone(),
                                            matrix_index: slot,
                                            hold_mode: true,
                                            entry: own,
                                        },
                                        cx,
                                    );
                                })),
                            ],
                        )
                        .into_any_element(),
                        diagram,
                        s_label(
                            if hold_mode {
                                tr_pair(
                                    lang,
                                    "Chỉ giữ tín hiệu khi ngón tay còn nhấn phím.",
                                    "The signal stays active only while you hold the key.",
                                )
                            } else {
                                tr_pair(
                                    lang,
                                    "Máy tiếp tục nhận phím sau khi bạn thả tay. Bấm lại để dừng.",
                                    "The key stays active after lifting your finger. Press again to stop.",
                                )
                            },
                            11.5,
                            p.sub,
                        )
                        .into_any_element(),
                    ],
                    p,
                )
            }
        };

        let clear_sec = div()
            .w_full()
            .py(px(14.0))
            .child(
                s_btn_danger(
                    "v2-adv-clear",
                    tr_pair(lang, "Xóa cấu hình nâng cao", "Clear advanced behavior"),
                    p,
                )
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.studio.changing_adv_kind = false;
                    this.send(
                        DeviceCommand::KbClearAdvancedKey {
                            device_id: did.clone(),
                            matrix_index: slot,
                        },
                        cx,
                    );
                })),
            )
            .into_any_element();

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(editor)
            .child(clear_sec)
            .into_any_element()
    }

    /// Commit a selected `[u8; 4]` action from `StudioDialog::ActionPicker` straight to hardware.
    pub(super) fn v2_apply_action_picker(&mut self, entry: [u8; 4], cx: &mut Context<Self>) {
        let picker = match &self.studio.dialog {
            StudioDialog::ActionPicker(st) => st.clone(),
            _ => return,
        };
        let Some((id, kb)) = self.kb_live(cx) else {
            self.studio.dialog = StudioDialog::None;
            cx.notify();
            return;
        };
        match picker.target {
            PickerTarget::DksStep(idx) => {
                let mut dks = kb_dks_config_for(&kb, picker.source_slot);
                if idx < 4 {
                    dks.keys[idx] = entry;
                    dks.triggers[idx] = if entry == [0; 4] { 0 } else { 1u8 << idx };
                }
                self.send(
                    DeviceCommand::KbSetDks {
                        device_id: id,
                        matrix_index: picker.source_slot,
                        config: dks,
                    },
                    cx,
                );
            }
            PickerTarget::ModTapTap => {
                let mut mt = kb_mt_config_for(&kb, picker.source_slot);
                mt.tap_key = entry;
                self.send(
                    DeviceCommand::KbSetModTap {
                        device_id: id,
                        matrix_index: picker.source_slot,
                        config: mt,
                    },
                    cx,
                );
            }
            PickerTarget::ModTapHold => {
                let mut mt = kb_mt_config_for(&kb, picker.source_slot);
                mt.hold_key = entry;
                self.send(
                    DeviceCommand::KbSetModTap {
                        device_id: id,
                        matrix_index: picker.source_slot,
                        config: mt,
                    },
                    cx,
                );
            }
        }
        self.studio.dialog = StudioDialog::None;
        cx.notify();
    }

    // ── Inspector 3: Keymap (`Gán phím`) ─────────────────────────────────────

    pub(super) fn v2_kb_keymap_inspector(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_layer = if kb.supports_fn_layer {
            self.kb_layer
        } else {
            0
        };
        let layer_map = if active_layer == 1 {
            &kb.fn_keymap
        } else {
            &kb.keymap
        };

        let changed_count = kui::layout_slots(kb)
            .into_iter()
            .filter(|&slot| {
                let cur = layer_map
                    .get(slot as usize)
                    .copied()
                    .unwrap_or_else(|| kb_default_slot_entry(kb, slot));
                cur != kb_default_slot_entry(kb, slot)
            })
            .count();

        let mut layer_children: Vec<AnyElement> = Vec::new();
        if kb.supports_fn_layer {
            layer_children.push(
                s_seg_track(
                    p,
                    vec![
                        s_seg_item(
                            "v2-layer-0",
                            tr_pair(lang, "Lớp chính (L0)", "Main layer (L0)"),
                            active_layer == 0,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.kb_layer = 0;
                            cx.notify();
                        })),
                        s_seg_item(
                            "v2-layer-1",
                            tr_pair(lang, "Lớp Fn", "Fn layer"),
                            active_layer == 1,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.kb_layer = 1;
                            cx.notify();
                        })),
                    ],
                )
                .into_any_element(),
            );
        }
        layer_children.push(
            s_btn(
                "v2-open-disabled-keys",
                if lang.eq_ignore_ascii_case("en") {
                    format!("Disabled / remapped keys ({})", changed_count)
                } else {
                    format!("Phím đã tắt / đã đổi ({})", changed_count)
                },
                p,
            )
            .w_full()
            .on_click(cx.listener(|this, _, _, cx| {
                this.studio.dialog = StudioDialog::DisabledKeys;
                cx.notify();
            }))
            .into_any_element(),
        );

        let layer_sec = kb_section(
            kb_heading_with_help(
                "v2-help-layer",
                tr_pair(lang, "Lớp phím", "Key layers"),
                HelpTopic::Layer,
                None,
                p,
                cx,
            ),
            layer_children,
            p,
        );

        if self.kb_selection.is_empty() {
            return div()
                .w_full()
                .flex()
                .flex_col()
                .child(layer_sec)
                .child(div().py(px(16.0)).child(s_notice(
                    tr_pair(
                        lang,
                        "Chọn một hoặc nhiều phím trên sơ đồ bên trái để gán lại chức năng.",
                        "Select one or more keys on the board to remap them.",
                    ),
                    p,
                )))
                .into_any_element();
        }

        let first = self.kb_selection[0];
        let cur_entry = layer_map
            .get(first as usize)
            .copied()
            .unwrap_or_else(|| kb_default_slot_entry(kb, first));
        let cur_lbl = if cur_entry == [0; 4] {
            tr_pair(lang, "Vô hiệu hóa", "Disabled").to_string()
        } else if cur_entry == kb_default_slot_entry(kb, first) {
            format!(
                "{} ({})",
                kb_slot_label(kb, first),
                tr_pair(lang, "Mặc định", "Default")
            )
        } else {
            kui::keymap_entry_label(cur_entry, tr_pair(lang, "Vô hiệu hóa", "Disabled"))
        };

        let sel_title = if self.kb_selection.len() == 1 {
            kb_slot_label(kb, first)
        } else if lang.eq_ignore_ascii_case("en") {
            format!("{} keys selected", self.kb_selection.len())
        } else {
            format!("{} phím đang chọn", self.kb_selection.len())
        };

        let did = dev.id.clone();
        let slots_disable = self.kb_selection.clone();
        let mod_defs: [(u8, &str); 4] = [
            (0x01, "Ctrl"),
            (0x02, "Shift"),
            (0x04, "Alt"),
            (0x08, "Win"),
        ];

        let cat_defs: Vec<(usize, &str)> = if kb.has_hall_effect {
            vec![
                (0, tr_pair(lang, "Chữ & Số", "Letters")),
                (1, tr_pair(lang, "Điều khiển", "Control")),
                (2, tr_pair(lang, "Đa phương tiện", "Media")),
                (3, tr_pair(lang, "Chuột", "Mouse")),
                (4, tr_pair(lang, "Hệ thống", "System")),
            ]
        } else {
            vec![
                (0, tr_pair(lang, "Chữ & Số", "Letters")),
                (1, tr_pair(lang, "Điều khiển", "Control")),
                (2, tr_pair(lang, "Đa phương tiện", "Media")),
                (4, tr_pair(lang, "Hệ thống", "System")),
            ]
        };
        let active_cat = if cat_defs.iter().any(|(c, _)| *c == self.kb_remap_category) {
            self.kb_remap_category
        } else {
            0
        };
        let opts = kui::remap_options(active_cat);
        let cols = if active_cat == 0 { 6 } else { 2 };

        let assign_sec = kb_section(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(s_label(sel_title, 13.5, p.ink).font_weight(FontWeight::SEMIBOLD))
                .child(kb_scope_pill(cur_lbl, p))
                .into_any_element(),
            vec![
                s_btn_danger(
                    "v2-km-disable",
                    tr_pair(lang, "Vô hiệu hóa phím", "Disable key"),
                    p,
                )
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    for &s in &slots_disable {
                        let cmd = if active_layer == 1 {
                            DeviceCommand::KbSetFnKeyBinding {
                                device_id: did.clone(),
                                matrix_index: s,
                                entry: [0; 4],
                            }
                        } else {
                            DeviceCommand::KbSetKeyBinding {
                                device_id: did.clone(),
                                matrix_index: s,
                                entry: [0; 4],
                            }
                        };
                        this.send(cmd, cx);
                    }
                    this.studio_toast("Đã vô hiệu hóa phím", cx);
                }))
                .into_any_element(),
                s_label(tr_pair(lang, "Tổ hợp phím", "Modifier combo"), 12.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                div()
                    .w_full()
                    .flex()
                    .gap(px(5.0))
                    .children(mod_defs.into_iter().map(|(bit, lbl)| {
                        let on = (self.kb_combo_mods & bit) != 0;
                        s_option(("v2-km-mod", bit as usize), lbl, on, p)
                            .flex_1()
                            .h(px(28.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.kb_combo_mods ^= bit;
                                cx.notify();
                            }))
                    }))
                    .into_any_element(),
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(cat_defs.into_iter().map(|(cid, lbl)| {
                        s_chip(("v2-km-cat", cid), lbl, active_cat == cid, p).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.kb_remap_category = cid;
                                cx.notify();
                            },
                        ))
                    }))
                    .into_any_element(),
                div()
                    .w_full()
                    .grid()
                    .grid_cols(cols)
                    .gap(px(5.0))
                    .children(opts.into_iter().enumerate().map(|(i, (lbl, base_entry))| {
                        let mut entry = base_entry;
                        if entry[0] == 0 && entry[1] == 0 && self.kb_combo_mods != 0 {
                            entry[1] = self.kb_combo_mods;
                        }
                        let is_cur = cur_entry == entry;
                        let did_o = dev.id.clone();
                        let slots = self.kb_selection.clone();
                        s_option(("v2-km-opt", active_cat * 128 + i), lbl, is_cur, p)
                            .h(px(30.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                for &s in &slots {
                                    let cmd = if active_layer == 1 {
                                        DeviceCommand::KbSetFnKeyBinding {
                                            device_id: did_o.clone(),
                                            matrix_index: s,
                                            entry,
                                        }
                                    } else {
                                        DeviceCommand::KbSetKeyBinding {
                                            device_id: did_o.clone(),
                                            matrix_index: s,
                                            entry,
                                        }
                                    };
                                    this.send(cmd, cx);
                                }
                                this.studio_toast("Đã cập nhật phím", cx);
                            }))
                    }))
                    .into_any_element(),
            ],
            p,
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(layer_sec)
            .child(assign_sec)
            .into_any_element()
    }

    // ── Inspector 4: Lighting (`Đèn nền`) ────────────────────────────────────

    pub(super) fn v2_kb_lighting_inspector(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
        let mono = !kb.supports_rgb_color;
        let mut sections: Vec<AnyElement> = Vec::new();

        // 1. RK84 Quick controls + backlight auto-off timer
        if is_rk {
            let quick: [(u8, &str); 3] = [
                (0, tr_pair(lang, "Tắt", "Off")),
                (17, tr_pair(lang, "Tĩnh", "Static")),
                (16, tr_pair(lang, "Nhịp thở", "Breathing")),
            ];
            let mut rk_items: Vec<AnyElement> = vec![
                div()
                    .w_full()
                    .flex()
                    .gap(px(6.0))
                    .children(quick.into_iter().map(|(m_id, lbl)| {
                        s_option(("v2-rk-quick", m_id as usize), lbl, kb.rgb.mode == m_id, p)
                            .flex_1()
                            .h(px(30.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.kb_set_rgb(
                                    |r| {
                                        r.mode = m_id;
                                        if m_id != 0 && r.brightness == 0 {
                                            r.brightness = 3;
                                        }
                                    },
                                    cx,
                                );
                            }))
                    }))
                    .into_any_element(),
            ];

            if let Some(sleep_code) = kb.rk_sleep_code {
                let did = dev.id.clone();
                let sleep_opts: [(u8, &str); 5] = [
                    (1, tr_pair(lang, "5 phút", "5m")),
                    (2, tr_pair(lang, "10 phút", "10m")),
                    (3, tr_pair(lang, "20 phút", "20m")),
                    (4, tr_pair(lang, "30 phút", "30m")),
                    (5, tr_pair(lang, "Tắt", "Off")),
                ];
                rk_items.push(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            s_label(
                                tr_pair(lang, "Tự tắt đèn nền", "Backlight timer"),
                                12.5,
                                p.ink,
                            )
                            .font_weight(FontWeight::MEDIUM),
                        )
                        .child(div().w_full().flex().gap(px(4.0)).children(
                            sleep_opts.into_iter().map(|(code, lbl)| {
                                let did_s = did.clone();
                                s_option(("v2-rk-sleep", code as usize), lbl, sleep_code == code, p)
                                    .flex_1()
                                    .h(px(28.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(
                                            DeviceCommand::KbSetRkSleep {
                                                device_id: did_s.clone(),
                                                sleep_code: code,
                                            },
                                            cx,
                                        );
                                    }))
                            }),
                        ))
                        .into_any_element(),
                );
            }
            sections.push(kb_section(
                s_label(tr_pair(lang, "Chỉnh nhanh", "Quick controls"), 13.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                rk_items,
                p,
            ));
        }

        // 2. Brightness, Speed, Color Swatches & Rainbow/Dazzle
        let max_b = kb.max_brightness.max(1);
        let bri_pct = ((kb.rgb.brightness as f32 / max_b as f32) * 100.0).round() as u32;
        let mut light_items: Vec<AnyElement> = vec![
            self.v2_kb_slider_row(
                "v2-sl-bri",
                tr_pair(lang, "Độ sáng", "Brightness"),
                format!("{}%", bri_pct),
                SliderSpec {
                    which: KbSlider::Brightness,
                    value: kb.rgb.brightness as f32,
                    min: 0.0,
                    max: max_b as f32,
                    step: 1.0,
                },
                p,
                cx,
            ),
            self.v2_kb_slider_row(
                "v2-sl-spd",
                tr_pair(lang, "Tốc độ", "Speed"),
                format!("{}/{}", kb.rgb.speed, kb.max_speed),
                SliderSpec {
                    which: KbSlider::Speed,
                    value: kb.rgb.speed as f32,
                    min: kb.min_speed as f32,
                    max: kb.max_speed as f32,
                    step: 1.0,
                },
                p,
                cx,
            ),
        ];

        if !mono {
            light_items.push(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .children(KB_SWATCHES.into_iter().enumerate().map(|(i, col)| {
                        let active = !kb.rgb.dazzle && kb.rgb.color == col;
                        let bg =
                            rgb(((col.0 as u32) << 16) | ((col.1 as u32) << 8) | (col.2 as u32));
                        div()
                            .id(("v2-rgb-sw", i))
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(bg)
                            .border_2()
                            .border_color(if active { p.accent } else { p.ctrl_edge })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.kb_set_rgb(
                                    |r| {
                                        r.color = col;
                                        r.dazzle = false;
                                    },
                                    cx,
                                );
                            }))
                    }))
                    .into_any_element(),
            );
            if kb.rgb.mode != 14 {
                light_items.push(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            s_label(
                                if is_rk {
                                    tr_pair(lang, "Cầu vồng", "Rainbow")
                                } else {
                                    tr_pair(lang, "Cầu vồng / Dazzle", "Rainbow / Dazzle")
                                },
                                12.5,
                                p.ink,
                            )
                            .font_weight(FontWeight::MEDIUM),
                        )
                        .child(s_toggle("v2-rgb-dazzle", kb.rgb.dazzle, true, p).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.kb_set_rgb(|r| r.dazzle = !r.dazzle, cx);
                            }),
                        ))
                        .into_any_element(),
                );
            }
        }

        sections.push(kb_section(
            s_label(
                if mono {
                    tr_pair(lang, "Đèn đơn sắc", "Monochrome lighting")
                } else {
                    tr_pair(lang, "Đèn RGB", "RGB lighting")
                },
                13.5,
                p.ink,
            )
            .font_weight(FontWeight::SEMIBOLD)
            .into_any_element(),
            light_items,
            p,
        ));

        // 3. Per-Key Custom Lighting (RK84)
        if kb.supports_per_key_rgb {
            let is_pk = kb.rgb.mode == 14;
            let did = dev.id.clone();
            let all_slots = kui::layout_slots(kb);
            let wasd_slots = kui::slots_for_hid(kb, &[26, 4, 22, 7]);
            let paint_col = if mono { (255, 255, 255) } else { kb.rgb.color };

            let make_paint =
                |slots: Vec<u8>, on_slots: Vec<u8>, col: (u8, u8, u8)| -> Vec<(u8, (u8, u8, u8))> {
                    slots
                        .into_iter()
                        .map(|s| {
                            (
                                s,
                                if on_slots.contains(&s) {
                                    col
                                } else {
                                    (0, 0, 0)
                                },
                            )
                        })
                        .collect()
                };

            let all_on_vec = make_paint(all_slots.clone(), all_slots.clone(), paint_col);
            let wasd_vec = make_paint(all_slots.clone(), wasd_slots, paint_col);
            let all_off_vec = make_paint(all_slots, Vec::new(), paint_col);

            let did1 = did.clone();
            let did2 = did.clone();
            let did3 = did.clone();

            sections.push(kb_section(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        s_label(
                            tr_pair(lang, "Đèn từng phím", "Per-key lighting"),
                            13.5,
                            p.ink,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        s_option("v2-pk-toggle", tr_pair(lang, "Tô phím", "Custom"), is_pk, p)
                            .h(px(28.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.kb_set_rgb(
                                    |r| {
                                        r.mode = 14;
                                        if r.brightness == 0 {
                                            r.brightness = 4;
                                        }
                                    },
                                    cx,
                                );
                            })),
                    )
                    .into_any_element(),
                vec![
                    div()
                        .w_full()
                        .flex()
                        .gap(px(5.0))
                        .child(
                            s_chip("v2-pk-all", tr_pair(lang, "Bật tất cả", "All on"), false, p)
                                .flex_1()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.kb_set_rgb(|r| r.mode = 14, cx);
                                    this.send(
                                        DeviceCommand::KbSetPerKeyRgb {
                                            device_id: did1.clone(),
                                            colors: all_on_vec.clone(),
                                        },
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            s_chip(
                                "v2-pk-wasd",
                                tr_pair(lang, "Chỉ WASD", "WASD only"),
                                false,
                                p,
                            )
                            .flex_1()
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.kb_set_rgb(|r| r.mode = 14, cx);
                                    this.send(
                                        DeviceCommand::KbSetPerKeyRgb {
                                            device_id: did2.clone(),
                                            colors: wasd_vec.clone(),
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            s_chip(
                                "v2-pk-off",
                                tr_pair(lang, "Tắt tất cả", "All off"),
                                false,
                                p,
                            )
                            .flex_1()
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.kb_set_rgb(|r| r.mode = 14, cx);
                                    this.send(
                                        DeviceCommand::KbSetPerKeyRgb {
                                            device_id: did3.clone(),
                                            colors: all_off_vec.clone(),
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                        .into_any_element(),
                ],
                p,
            ));
        }

        // 4. Full Effects Grid
        let modes = kui::rgb_modes_for(kb);
        let eff_title = if lang.eq_ignore_ascii_case("en") {
            format!("{} effects", modes.len())
        } else {
            format!("{} hiệu ứng", modes.len())
        };
        sections.push(kb_section(
            s_label(eff_title, 13.5, p.ink)
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
            vec![
                div()
                    .w_full()
                    .grid()
                    .grid_cols(2)
                    .gap(px(5.0))
                    .children(modes.iter().enumerate().map(|(i, &(m_id, _fallback))| {
                        let key = kui::rgb_mode_i18n_key_for(kb, m_id);
                        let lbl = crate::i18n::tr(lang, key);
                        s_option(("v2-rgb-eff", i), lbl, kb.rgb.mode == m_id, p)
                            .h(px(30.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.kb_set_rgb(
                                    |r| {
                                        r.mode = m_id;
                                        if m_id != 0 && r.brightness == 0 {
                                            r.brightness = 3;
                                        }
                                    },
                                    cx,
                                );
                            }))
                    }))
                    .into_any_element(),
            ],
            p,
        ));

        // 5. Optional Side RGB strip (if hardware reports side_rgb)
        if let Some(side) = kb.side_rgb {
            let side_modes: [(u8, &str); 5] = [
                (0, tr_pair(lang, "Tắt", "Off")),
                (1, tr_pair(lang, "Tĩnh", "Static")),
                (2, tr_pair(lang, "Nhịp thở", "Breath")),
                (3, "Neon"),
                (4, tr_pair(lang, "Sóng", "Wave")),
            ];
            sections.push(kb_section(
                s_label(tr_pair(lang, "Đèn viền cạnh", "Side RGB"), 13.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                vec![
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .gap(px(5.0))
                        .children(side_modes.into_iter().map(|(m_id, lbl)| {
                            s_chip(("v2-side-m", m_id as usize), lbl, side.mode == m_id, p)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.kb_set_rgb_target(true, |r| r.mode = m_id, cx);
                                }))
                        }))
                        .into_any_element(),
                    self.v2_kb_slider_row(
                        "v2-sl-sbri",
                        tr_pair(lang, "Độ sáng viền", "Side brightness"),
                        format!("{}%", (side.brightness as u32 * 25).min(100)),
                        SliderSpec {
                            which: KbSlider::SideBrightness,
                            value: side.brightness as f32,
                            min: 0.0,
                            max: 4.0,
                            step: 1.0,
                        },
                        p,
                        cx,
                    ),
                ],
                p,
            ));
        }

        // 6. Maintenance on RK84 (since RK84 doesn't have a separate Performance tab)
        if is_rk {
            let did = dev.id.clone();
            let rst_title: String =
                tr_pair(lang, "Khôi phục cài đặt gốc?", "Factory reset?").into();
            let rst_body: String = tr_pair(
                lang,
                "Mọi thiết lập đèn và phím sẽ trở về mặc định của nhà sản xuất.",
                "All lighting and key settings will be restored to factory defaults.",
            )
            .into();
            let rst_confirm: String = tr_pair(lang, "Khôi phục", "Reset").into();
            sections.push(kb_section(
                s_label(tr_pair(lang, "Bảo trì", "Maintenance"), 13.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                vec![
                    s_btn_danger(
                        "v2-rk-reset",
                        tr_pair(lang, "Khôi phục cài đặt gốc", "Factory reset"),
                        p,
                    )
                    .w_full()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.studio.dialog = StudioDialog::Confirm {
                            title: rst_title.clone(),
                            body: rst_body.clone(),
                            confirm_label: rst_confirm.clone(),
                            danger: true,
                            action: ConfirmAction::FactoryReset(did.clone()),
                        };
                        cx.notify();
                    }))
                    .into_any_element(),
                ],
                p,
            ));
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .children(sections)
            .into_any_element()
    }

    // ── Inspector 5: Keyboard Performance (`Hiệu suất`) ──────────────────────

    pub(super) fn v2_kb_perf_inspector(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut sections: Vec<AnyElement> = Vec::new();
        let did = dev.id.clone();

        // 1. Polling rate
        if !kb.supported_polling_rates.is_empty() {
            sections.push(kb_section(
                kb_heading_with_help(
                    "v2-help-kb-hz",
                    tr_pair(lang, "Tần số quét", "Polling rate"),
                    HelpTopic::Hz,
                    Some(
                        s_label(format!("{} Hz", fmt_num(kb.polling_rate_hz)), 12.5, p.sub)
                            .font_weight(FontWeight::SEMIBOLD)
                            .into_any_element(),
                    ),
                    p,
                    cx,
                ),
                vec![self.polling_segments(dev, p, cx)],
                p,
            ));
        }

        // 2. System toggles + RT Stabilizer
        let make_opts_cmd = |win_lock: bool,
                             mac_mode: bool,
                             wasd_swap: bool,
                             anti_mistouch: bool,
                             rt_stabilizer: u8| {
            DeviceCommand::KbSetOptions {
                device_id: did.clone(),
                win_lock,
                mac_mode,
                wasd_swap,
                anti_mistouch,
                rt_stabilizer,
            }
        };

        let toggle_row = |id: &'static str,
                          title: &'static str,
                          on: bool,
                          cmd: DeviceCommand,
                          cx: &mut Context<Self>| {
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(s_label(title, 12.5, p.ink).font_weight(FontWeight::MEDIUM))
                .child(
                    s_toggle(id, on, true, p).on_click(cx.listener(move |this, _, _, cx| {
                        this.send(cmd.clone(), cx);
                    })),
                )
                .into_any_element()
        };

        let mut sys_items: Vec<AnyElement> = vec![
            toggle_row(
                "v2-opt-win",
                tr_pair(lang, "Khóa phím Windows", "Win key lock"),
                kb.win_key_lock,
                make_opts_cmd(
                    !kb.win_key_lock,
                    kb.mac_mode,
                    kb.wasd_arrow_swap,
                    kb.anti_mistouch,
                    kb.rt_stabilizer,
                ),
                cx,
            ),
            toggle_row(
                "v2-opt-mac",
                tr_pair(lang, "Chế độ macOS", "macOS mode"),
                kb.mac_mode,
                make_opts_cmd(
                    kb.win_key_lock,
                    !kb.mac_mode,
                    kb.wasd_arrow_swap,
                    kb.anti_mistouch,
                    kb.rt_stabilizer,
                ),
                cx,
            ),
            toggle_row(
                "v2-opt-swap",
                tr_pair(lang, "Đảo WASD ↔ Mũi tên", "Swap WASD ↔ Arrows"),
                kb.wasd_arrow_swap,
                make_opts_cmd(
                    kb.win_key_lock,
                    kb.mac_mode,
                    !kb.wasd_arrow_swap,
                    kb.anti_mistouch,
                    kb.rt_stabilizer,
                ),
                cx,
            ),
            toggle_row(
                "v2-opt-anti",
                tr_pair(lang, "Chống chạm nhầm", "Anti-mistouch"),
                kb.anti_mistouch,
                make_opts_cmd(
                    kb.win_key_lock,
                    kb.mac_mode,
                    kb.wasd_arrow_swap,
                    !kb.anti_mistouch,
                    kb.rt_stabilizer,
                ),
                cx,
            ),
        ];

        if kb.supports_rt_stabilizer {
            let stab_vals: [u8; 6] = [0, 25, 50, 75, 100, 125];
            sys_items.push(
                div()
                    .w_full()
                    .pt(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                s_label(
                                    tr_pair(lang, "Ổn định Rapid Trigger", "RT Stabilizer"),
                                    12.5,
                                    p.ink,
                                )
                                .font_weight(FontWeight::MEDIUM),
                            )
                            .child(kb_scope_pill(kb.rt_stabilizer.to_string(), p)),
                    )
                    .child(compact_track(
                        p,
                        stab_vals
                            .into_iter()
                            .map(|sv| {
                                let cmd = make_opts_cmd(
                                    kb.win_key_lock,
                                    kb.mac_mode,
                                    kb.wasd_arrow_swap,
                                    kb.anti_mistouch,
                                    sv,
                                );
                                compact_segment(
                                    ("v2-rt-stab", sv as usize),
                                    format!("{}", sv),
                                    kb.rt_stabilizer == sv,
                                    p,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.send(cmd.clone(), cx);
                                    },
                                ))
                            })
                            .collect(),
                    ))
                    .into_any_element(),
            );
        }

        sections.push(kb_section(
            s_label(
                tr_pair(lang, "Tùy chọn hệ thống", "System options"),
                13.5,
                p.ink,
            )
            .font_weight(FontWeight::SEMIBOLD)
            .into_any_element(),
            sys_items,
            p,
        ));

        // 3. Wireless sleep timers (when supported)
        if kb.supports_sleep_time {
            let sleep = kb.sleep;
            let idle_choices: [(u16, &str); 4] = [
                (120, "2m"),
                (300, "5m"),
                (600, "10m"),
                (0, tr_pair(lang, "Tắt", "Off")),
            ];
            let deep_choices: [(u16, &str); 4] = [
                (900, "15m"),
                (1800, "30m"),
                (3600, "60m"),
                (0, tr_pair(lang, "Tắt", "Off")),
            ];
            let make_sleep_row = |id_pfx: &'static str,
                                  lbl: &str,
                                  cur: u16,
                                  choices: [(u16, &str); 4],
                                  field: usize,
                                  cx: &mut Context<Self>| {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                s_label(lbl.to_string(), 12.0, p.sub)
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .when(!choices.iter().any(|(secs, _)| *secs == cur), |d| {
                                let value = if cur.is_multiple_of(60) {
                                    format!("{}m", cur / 60)
                                } else {
                                    format!("{}s", cur)
                                };
                                d.child(
                                    s_label(value, 12.0, p.sub).font_weight(FontWeight::SEMIBOLD),
                                )
                            }),
                    )
                    .child(compact_track(
                        p,
                        choices
                            .into_iter()
                            .enumerate()
                            .map(|(i, (secs, clbl))| {
                                let mut next_sleep = sleep;
                                match field {
                                    0 => next_sleep.rf24_idle_secs = secs,
                                    1 => next_sleep.rf24_deep_secs = secs,
                                    2 => next_sleep.bt_idle_secs = secs,
                                    _ => next_sleep.bt_deep_secs = secs,
                                }
                                let did_s = did.clone();
                                compact_segment((id_pfx, i), clbl, cur == secs, p).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.send(
                                            DeviceCommand::KbSetSleepTime {
                                                device_id: did_s.clone(),
                                                sleep: next_sleep,
                                            },
                                            cx,
                                        );
                                    }),
                                )
                            })
                            .collect(),
                    ))
                    .into_any_element()
            };

            sections.push(kb_section(
                s_label(
                    tr_pair(lang, "Thời gian ngủ không dây", "Wireless sleep"),
                    13.5,
                    p.ink,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
                vec![
                    make_sleep_row(
                        "v2-slp-rf-i",
                        tr_pair(lang, "2.4 GHz · Tắt đèn chờ", "2.4 GHz · Idle"),
                        sleep.rf24_idle_secs,
                        idle_choices,
                        0,
                        cx,
                    ),
                    make_sleep_row(
                        "v2-slp-rf-d",
                        tr_pair(lang, "2.4 GHz · Ngủ sâu", "2.4 GHz · Deep sleep"),
                        sleep.rf24_deep_secs,
                        deep_choices,
                        1,
                        cx,
                    ),
                    make_sleep_row(
                        "v2-slp-bt-i",
                        tr_pair(lang, "Bluetooth · Tắt đèn chờ", "Bluetooth · Idle"),
                        sleep.bt_idle_secs,
                        idle_choices,
                        2,
                        cx,
                    ),
                    make_sleep_row(
                        "v2-slp-bt-d",
                        tr_pair(lang, "Bluetooth · Ngủ sâu", "Bluetooth · Deep sleep"),
                        sleep.bt_deep_secs,
                        deep_choices,
                        3,
                        cx,
                    ),
                ],
                p,
            ));
        }

        // 4. Maintenance (Calibrate + Factory Reset)
        let did_cal = did.clone();
        let did_rst = did.clone();
        let cal_title: String = tr_pair(
            lang,
            "Hiệu chuẩn cảm biến từ?",
            "Calibrate magnetic sensors?",
        )
        .into();
        let cal_body: String = tr_pair(
            lang,
            "Nhấn hết hành trình từng phím một lần trong quá trình hiệu chuẩn để cảm biến đọc chính xác nhất.",
            "Press every key fully once during calibration for accurate travel readings.",
        )
        .into();
        let cal_confirm: String = tr_pair(lang, "Bắt đầu", "Start").into();
        let rst_title: String = tr_pair(lang, "Khôi phục cài đặt gốc?", "Factory reset?").into();
        let rst_body: String = tr_pair(
            lang,
            "Toàn bộ thiết lập phím từ, gán phím, DKS/Mod-Tap và đèn RGB sẽ trở về mặc định.",
            "All actuation, keymap, advanced keys, and RGB settings will be reset to factory defaults.",
        )
        .into();
        let rst_confirm: String = tr_pair(lang, "Khôi phục", "Reset").into();
        sections.push(kb_section(
            s_label(tr_pair(lang, "Bảo trì", "Maintenance"), 13.5, p.ink)
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
            vec![
                s_btn(
                    "v2-kb-calibrate",
                    tr_pair(lang, "Hiệu chuẩn cảm biến", "Calibrate sensors"),
                    p,
                )
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.studio.dialog = StudioDialog::Confirm {
                        title: cal_title.clone(),
                        body: cal_body.clone(),
                        confirm_label: cal_confirm.clone(),
                        danger: false,
                        action: ConfirmAction::Calibrate(did_cal.clone()),
                    };
                    cx.notify();
                }))
                .into_any_element(),
                s_btn_danger(
                    "v2-kb-factory-reset",
                    tr_pair(lang, "Khôi phục cài đặt gốc", "Factory reset"),
                    p,
                )
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.studio.dialog = StudioDialog::Confirm {
                        title: rst_title.clone(),
                        body: rst_body.clone(),
                        confirm_label: rst_confirm.clone(),
                        danger: true,
                        action: ConfirmAction::FactoryReset(did_rst.clone()),
                    };
                    cx.notify();
                }))
                .into_any_element(),
            ],
            p,
        ));

        div()
            .w_full()
            .flex()
            .flex_col()
            .children(sections)
            .into_any_element()
    }

    // ── Shared Interactive Studio V2 Keyboard Slider ─────────────────────────

    fn v2_kb_slider_row(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        value_txt: impl Into<SharedString>,
        spec: SliderSpec,
        p: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let SliderSpec {
            which,
            value,
            min,
            max,
            step,
        } = spec;
        let frac = ((value - min) / (max - min).max(0.0001)).clamp(0.0, 1.0);
        let bounds_cell = self.kb_slider_bounds.clone();
        let idx = which as usize;

        let apply_at = move |this: &mut Self, x: Pixels, cx: &mut Context<Self>| {
            let Some(b) = this.kb_slider_bounds.borrow()[idx] else {
                return;
            };
            let w = f32::from(b.size.width).max(1.0);
            let t = ((f32::from(x) - f32::from(b.origin.x)) / w).clamp(0.0, 1.0);
            let raw = min + t * (max - min);
            let v = ((raw / step).round() * step).clamp(min, max);
            this.v2_apply_kb_slider(which, v, cx);
        };

        // Lighting reports only a handful of levels. Glide between these even
        // during a drag, while continuous travel sliders follow the pointer directly.
        let stepped = matches!(
            which,
            KbSlider::Brightness | KbSlider::Speed | KbSlider::SideBrightness
        );
        let direct = !stepped
            && self.studio.kb_he_slider_dragging == Some(which)
            && self.studio.slider_moved;
        let bar = div()
            .id(id)
            .relative()
            .w_full()
            .h(px(22.0))
            .cursor_ew_resize()
            .flex()
            .items_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.studio.kb_he_slider_dragging = Some(which);
                    this.studio.slider_moved = false;
                    apply_at(this, ev.position.x, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if this.studio.kb_he_slider_dragging == Some(which) {
                    this.studio.slider_moved = true;
                    apply_at(this, ev.position.x, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if this.studio.kb_he_slider_dragging == Some(which) {
                        this.studio.kb_he_slider_dragging = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if this.studio.kb_he_slider_dragging == Some(which) {
                        this.studio.kb_he_slider_dragging = None;
                        cx.notify();
                    }
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        bounds_cell.borrow_mut()[idx] = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(studio_theme::slider_track(id, frac, direct, 16., p));

        let v_down = (value - step).clamp(min, max);
        let v_up = (value + step).clamp(min, max);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(s_label(label, 12.5, p.ink).font_weight(FontWeight::MEDIUM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id((id, 1usize))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(6.0))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.ctrl_edge)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.v2_apply_kb_slider(which, v_down, cx);
                                    }))
                                    .child(s_label("−", 12.0, p.ink)),
                            )
                            .child(
                                self.kb_rolls
                                    .slider_digits(which, &value_txt.into(), direct, p.deep)
                                    .min_w(px(52.0))
                                    .justify_center(),
                            )
                            .child(
                                div()
                                    .id((id, 2usize))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(6.0))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.ctrl_edge)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.v2_apply_kb_slider(which, v_up, cx);
                                    }))
                                    .child(s_label("+", 12.0, p.ink)),
                            ),
                    ),
            )
            .child(bar)
            .into_any_element()
    }

    fn v2_apply_kb_slider(&mut self, which: KbSlider, v: f32, cx: &mut Context<Self>) {
        match which {
            KbSlider::DksTravel => {
                let Some((id, kb)) = self.kb_live(cx) else {
                    return;
                };
                if self.kb_selection.len() != 1 {
                    return;
                }
                let slot = self.kb_selection[0];
                let mut dks = kb_dks_config_for(&kb, slot);
                dks.dynamic_travel_um10 = v.round().max(10.0) as u16;
                self.send(
                    DeviceCommand::KbSetDks {
                        device_id: id,
                        matrix_index: slot,
                        config: dks,
                    },
                    cx,
                );
            }
            KbSlider::MtTime => {
                let Some((id, kb)) = self.kb_live(cx) else {
                    return;
                };
                if self.kb_selection.len() != 1 {
                    return;
                }
                let slot = self.kb_selection[0];
                let mut mt = kb_mt_config_for(&kb, slot);
                mt.hold_ms = (((v.round() as u16) + 5) / 10 * 10).clamp(50, 1000);
                self.send(
                    DeviceCommand::KbSetModTap {
                        device_id: id,
                        matrix_index: slot,
                        config: mt,
                    },
                    cx,
                );
            }
            KbSlider::Brightness => {
                let (max_b, is_rk) = self
                    .kb_live(cx)
                    .map(|(_, kb)| (kb.max_brightness, kb.proto == KeyboardProtocol::RoyalKludge))
                    .unwrap_or((4, false));
                let lv = v.round().clamp(0.0, max_b as f32) as u8;
                self.kb_set_rgb(
                    |r| {
                        r.brightness = lv;
                        if is_rk && lv > 0 && r.mode == 0 {
                            r.mode = 17; // Steady
                        }
                    },
                    cx,
                );
            }
            KbSlider::Speed => {
                let (min_s, max_s) = self
                    .kb_live(cx)
                    .map(|(_, kb)| (kb.min_speed, kb.max_speed))
                    .unwrap_or((0, 4));
                let lv = v.round().clamp(min_s as f32, max_s as f32) as u8;
                self.kb_set_rgb(|r| r.speed = lv, cx);
            }
            KbSlider::SideBrightness => {
                let lv = v.round().clamp(0.0, 4.0) as u8;
                self.kb_set_rgb_target(true, |r| r.brightness = lv, cx);
            }
            KbSlider::Actuation
            | KbSlider::RtPress
            | KbSlider::RtRelease
            | KbSlider::DzBottom
            | KbSlider::DzTop => {
                self.studio.kb_preset_idx = None;
                self.kb_set_param(which, v.round().max(0.0) as u16, cx);
            }
        }
    }
}
