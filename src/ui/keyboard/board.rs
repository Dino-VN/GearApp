//! Keyboard center stage, 2.5D interactive keyboard matrix, and quick-selection bar.

use std::time::Instant;

use gpui::{AnyElement, Context, FontWeight, Size, Window, div, prelude::*, px, rgb, size};

use crate::app::GearAppView;
use crate::device::layout::{
    default_slot_entry, is_modifier, layout_rows, layout_slots, slots_for_hid,
};
use crate::device::{
    DeviceCommand, DeviceState, KeyboardLayoutKind, KeyboardProtocol, KeyboardState,
};
use crate::ui::kit::{
    StudioPalette, StudioStyle, s_chip, s_label, static_label, subtle_shadow, tr_pair,
};
use crate::ui::state::{StudioTool, TourTarget};

use super::kb_custom_badge;
use super::layout::{
    board_metrics, is_builtin_fn_entry, key_width, keymap_entry_label, layout_units,
};
use super::rgb_preview::{
    key_rgb_at, key_rgb_aula_s75_pro_at, key_rgb_for, key_rgb_gmk87_at, key_rgb_rk_at,
    key_rgb_sinowealth_at, lighten, mix, rgb_period_ms,
};

impl GearAppView {
    // ── Keyboard Center Stage ────────────────────────────────────────────────

    pub(crate) fn v2_keyboard_stage(
        &self,
        window: &Window,
        dev: &DeviceState,
        kb: &KeyboardState,
        stage_width: f32,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let show_lab =
            matches!(self.studio.tool, StudioTool::Key | StudioTool::Extra) && kb.has_hall_effect;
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
            StudioTool::Extra => None,
            StudioTool::Light if kb.is_per_key_rgb_active() => Some(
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
            Some(self.v2_switch_lab(window, dev, kb, p, wide && stage_w >= 620.0, lang, cx))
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
            // The Advanced page uses the same key-selection row as the other
            // Hall Effect tools. Rendering a second "Choose one key / One
            // behavior per key" row here made two instruction rows overlap at
            // compact widths.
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
        let rows = layout_rows(kb);
        let (max_u, gap_u) = layout_units(rows);
        let total_rows = rows.len().max(1) as f32;
        let is_wide_board = max_u + gap_u > 17.5;
        let pad = if is_wide_board {
            if max_w > 640.0 { 11.0 } else { 7.0 }
        } else if max_w > 640.0 {
            14.0
        } else {
            8.0
        };
        let gap = if is_wide_board {
            if max_w > 640.0 { 3.2 } else { 2.0 }
        } else if max_w > 640.0 {
            4.0
        } else {
            2.4
        };
        let has_fn_gap = rows.len() >= 6 && kb.layout != KeyboardLayoutKind::Layout75Compact84;
        let fn_gap = if has_fn_gap { 6.0 } else { 0.0 };
        let inner_w = (max_w - pad * 2.0).max(200.0);
        let inner_h = (max_h - pad * 2.0 - fn_gap).max(120.0);
        let max_u_by_h = ((inner_h - (total_rows - 1.0) * gap) / (total_rows * 0.94)).max(12.0);
        let target_w_from_h = max_u * (max_u_by_h + gap) - gap + gap_u * max_u_by_h;
        let target_w = inner_w.min(target_w_from_h).max(200.0);
        let m = board_metrics(rows, target_w, gap, 0.94);
        let key_h = m.key_h;
        let board_w = m.board_w + pad * 2.0;

        let is_light = self.studio.tool == StudioTool::Light;
        let is_key = self.studio.tool == StudioTool::Key;
        let is_extra = self.studio.tool == StudioTool::Extra;
        let is_map = self.studio.tool == StudioTool::Map;

        // RGB animation pacing (30 FPS) is owned by `render_studio_v2`; just compute phase here.
        let is_static_or_per_key =
            kb.rgb.mode == 0 || kb.rgb.mode == kb.static_rgb_mode() || kb.is_per_key_rgb_active();
        let rgb_phase = if is_light && !is_static_or_per_key {
            let period = rgb_period_ms(&kb.rgb).max(400) as f32;
            let now_ms = self.started.elapsed().as_millis() as f32;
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
                    u_cursor += cap.gap_before_u;
                }
                let kw = key_width(cap, &m);
                let nx =
                    ((u_cursor + cap.width_u * 0.5) / (max_u + gap_u).max(1.0)).clamp(0.0, 1.0);
                let ny = ((r_idx as f32 + 0.5) / total_rows.max(1.0)).clamp(0.0, 1.0);
                u_cursor += cap.width_u;

                let slot = cap.slot;
                let selected = self.kb_selection.contains(&slot);
                let mag = kb.keys.get(slot as usize).copied().unwrap_or_default();
                let custom_tag = kb_custom_badge(kb, slot);

                let (bg_col, border_col, txt_col, sub_txt, dot_col) = if is_light {
                    let led = if kb.is_per_key_rgb_active() {
                        key_rgb_for(kb, nx, ny, slot)
                    } else {
                        match kb.proto {
                            KeyboardProtocol::RoyalKludge => key_rgb_rk_at(
                                &kb.rgb,
                                kb.supports_rgb_color,
                                kb.max_brightness,
                                nx,
                                ny,
                                slot,
                                rgb_phase,
                            ),
                            KeyboardProtocol::AulaF75
                            | KeyboardProtocol::AulaF87
                            | KeyboardProtocol::AulaF99
                            | KeyboardProtocol::AulaF99Pro
                            | KeyboardProtocol::AulaF68
                            | KeyboardProtocol::MchoseG75Pro
                            | KeyboardProtocol::MchoseRid6
                            | KeyboardProtocol::MchoseRid9 => key_rgb_sinowealth_at(
                                kb.proto,
                                &kb.rgb,
                                kb.max_brightness,
                                nx,
                                ny,
                                slot,
                                rgb_phase,
                            ),
                            KeyboardProtocol::AulaS75Pro => key_rgb_aula_s75_pro_at(
                                &kb.rgb,
                                kb.max_brightness,
                                nx,
                                ny,
                                slot,
                                rgb_phase,
                            ),
                            KeyboardProtocol::Zuoya => key_rgb_gmk87_at(
                                &kb.rgb,
                                kb.max_brightness,
                                nx,
                                ny,
                                slot,
                                rgb_phase,
                            ),
                            KeyboardProtocol::Ry5088 | KeyboardProtocol::Yc3121 => {
                                key_rgb_at(&kb.rgb, nx, ny, slot, rgb_phase)
                            }
                        }
                    };
                    let pulse_boost = pulse_active
                        .filter(|(s, _)| *s == slot)
                        .map(|(_, v)| v)
                        .unwrap_or(0.0);

                    if let Some((col, inten)) = led {
                        let k = (inten + pulse_boost * 0.5).clamp(0.0, 1.0);
                        let bg = mix(cap_base, col, 0.22 + 0.42 * k);
                        let bd = mix(cap_edge, col, 0.45 + 0.50 * k);
                        let tc = mix(rgb(0xdbe5e1), rgb(0xffffff), k);
                        (bg, bd, tc, None, None)
                    } else if pulse_boost > 0.01 {
                        let bg = mix(cap_base, p.accent, 0.45 * pulse_boost);
                        let bd = mix(cap_edge, p.accent, 0.8 * pulse_boost);
                        (bg, bd, rgb(0xffffff), None, None)
                    } else {
                        let base = if is_modifier(cap) { cap_mod } else { cap_base };
                        (base, cap_edge, rgb(0x8ea19b), None, None)
                    }
                } else {
                    let mut caption = None;
                    let mut mark = None;
                    let mut fn_tint: Option<gpui::Rgba> = None;
                    if is_key {
                        if key_h >= 23.0 && m.unit >= 24.0 {
                            caption = Some(format!("{:.1}", mag.actuation_um10 as f32 / 100.0));
                        }
                        if mag.mode == 7 {
                            mark = Some(p.charge);
                        } else if mag.rapid_trigger {
                            mark = Some(p.accent);
                        }
                        if custom_tag.is_some() {
                            mark = Some(p.accent);
                        }
                    } else if is_extra {
                        caption = custom_tag.map(str::to_string);
                        mark = custom_tag.map(|_| p.accent);
                    } else if is_map {
                        if kb.supports_fn_layer && self.kb_layer == 1 {
                            let entry = kb.fn_keymap.get(slot as usize).copied().unwrap_or([0; 4]);
                            if entry != [0; 4] {
                                caption = Some(keymap_entry_label(entry, disabled_short));
                                if is_builtin_fn_entry(entry) {
                                    mark = Some(p.charge);
                                    fn_tint = Some(p.charge);
                                } else {
                                    mark = Some(p.accent);
                                    fn_tint = Some(p.accent);
                                }
                            }
                        } else {
                            let default = default_slot_entry(kb, slot);
                            let entry = kb.keymap.get(slot as usize).copied().unwrap_or(default);
                            if entry == [0; 4] {
                                caption = Some(disabled_short.to_string());
                                mark = Some(p.danger);
                            } else if entry != default {
                                caption = Some(keymap_entry_label(entry, disabled_short));
                                mark = Some(p.accent);
                            }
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
                    } else if let Some(tint) = fn_tint {
                        let face = mix(p.key_face, tint, if p.dark { 0.22 } else { 0.13 });
                        let skirt = mix(p.key_skirt, tint, 0.34);
                        (face, skirt, p.key_text, caption, mark)
                    } else {
                        (p.key_face, p.key_skirt, p.key_text, caption, mark)
                    }
                };

                let font_sz = (m.unit * 0.32).clamp(8.5, 15.0);
                let sub_sz = (m.unit * 0.24).clamp(7.0, 10.5);
                let did = dev_id.clone();
                let cur_tool = self.studio.tool;
                let per_key_mode = kb.is_per_key_rgb_active();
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
                        .when(cap.gap_before_u > 0.0, |d| {
                            d.ml(px(cap.gap_before_u * m.unit))
                        })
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
                                gpui::linear_color_stop(lighten(bg_col, 0.05), 0.0),
                                gpui::linear_color_stop(mix(bg_col, border_col, 0.35), 1.0),
                            );
                            d.bg(face)
                                .border_b(px((key_h * 0.10).clamp(2.0, 4.0)))
                                .border_color(border_col)
                                .hover(move |s| s.bg(lighten(bg_col, 0.12)))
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
                                if per_key_mode {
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
                                // Advanced supports a two-key selection for
                                // Snap Tap. A plain second click completes the
                                // pair, while Shift/Cmd keeps normal additive
                                // selection behavior.
                                let additive = ev.modifiers().shift
                                    || ev.modifiers().platform
                                    || ev.modifiers().control;
                                if !additive
                                    && this.kb_selection.len() == 1
                                    && this.kb_selection[0] != slot
                                {
                                    this.kb_selection.push(slot);
                                } else {
                                    this.kb_click_key(slot, additive, cx);
                                }
                                this.kb_remap_slot = slot;
                                this.studio.changing_adv_kind = false;
                                cx.notify();
                                return;
                            }
                            let additive = ev.modifiers().shift
                                || ev.modifiers().platform
                                || ev.modifiers().control;
                            this.kb_click_key(slot, additive, cx);
                            this.studio.switch_lab.reset_reading();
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
                            static_label(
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
                                static_label(st, sub_sz, txt_col.alpha(0.84))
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
            if kb.layout.has_knob() && r_idx == 0 {
                let knob_slot = 84u8;
                let knob_clickable = kb.proto == KeyboardProtocol::AulaF75 && is_map;
                let knob_selected = knob_clickable && self.kb_selection.contains(&knob_slot);
                let knob_modified = if knob_clickable {
                    if kb.supports_fn_layer && self.kb_layer == 1 {
                        kb.fn_keymap
                            .get(knob_slot as usize)
                            .copied()
                            .is_some_and(|e| e != [0; 4])
                    } else {
                        let def = default_slot_entry(kb, knob_slot);
                        kb.keymap
                            .get(knob_slot as usize)
                            .copied()
                            .is_some_and(|e| e != def)
                    }
                } else {
                    false
                };
                let mut knob_el =
                    div()
                        .id("v2-kb-knob")
                        .relative()
                        .size(px(key_h))
                        .rounded_full()
                        .bg(if knob_selected {
                            p.key_sel_bg
                        } else {
                            rgb(0xdee3e1)
                        })
                        .border_2()
                        .border_color(if knob_selected || knob_modified {
                            p.accent
                        } else {
                            rgb(0x8a9994)
                        })
                        .flex()
                        .justify_center()
                        .child(div().mt(px(1.0)).w(px(2.0)).h(px(key_h * 0.25)).bg(
                            if knob_selected {
                                rgb(0xffffff)
                            } else {
                                rgb(0x475b54)
                            },
                        ));
                if knob_clickable {
                    knob_el = knob_el
                        .cursor_pointer()
                        .hover(move |s| s.border_color(p.accent))
                        .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                            let additive = ev.modifiers().shift
                                || ev.modifiers().platform
                                || ev.modifiers().control;
                            this.kb_click_key(knob_slot, additive, cx);
                        }));
                }
                row_div = row_div.child(div().flex_1()).mb(px(fn_gap)).child(knob_el);
            } else if has_fn_gap && r_idx == 0 {
                row_div = row_div.mb(px(fn_gap));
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
        let all = layout_slots(kb);
        let wasd = slots_for_hid(kb, &[26, 4, 22, 7]);
        let digits = slots_for_hid(kb, &[30, 31, 32, 33, 34]);
        let arrows = slots_for_hid(kb, &[82, 80, 81, 79]);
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
                        this.studio.switch_lab.reset_reading();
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
                        this.studio.switch_lab.reset_reading();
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
                        this.studio.switch_lab.reset_reading();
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
                        this.studio.switch_lab.reset_reading();
                        cx.notify();
                    }),
                ),
            );
        }

        bar.child(
            s_chip("v2-qsel-clear", tr_pair(lang, "Bỏ chọn", "Clear"), false, p).on_click(
                cx.listener(|this, _, _, cx| {
                    this.kb_selection.clear();
                    this.studio.switch_lab.reset_reading();
                    cx.notify();
                }),
            ),
        )
        .into_any_element()
    }
}
