//! Keyboard Advanced inspector (`Nâng cao` / `Advanced`):
//! DKS (4-stage dynamic keystroke + curve plot), Mod-Tap, Toggle (hold / auto-repeat),
//! SOCD / Snap Tap pairing, and ActionPicker commit handler.

use gpui::{
    AnyElement, Bounds, Context, FontWeight, PathBuilder, Pixels, Window, canvas, div, point,
    prelude::*, px, size,
};

use crate::app::GearAppView;
use crate::device::layout::default_slot_entry;
use crate::device::{DeviceCommand, DeviceState, KeyboardState};
use crate::ui::kit::{
    StudioPalette, kb_section, key_badge, s_btn, s_btn_danger, s_help_btn, s_label, s_seg_item,
    s_seg_track, tr_pair,
};
use crate::ui::state::{ActionPickerState, HelpTopic, KbSlider, PickerTarget, StudioDialog};

use super::layout::keymap_entry_label;
use super::{
    SliderSpec, dks_trigger_for_point, kb_dks_config_for, kb_mm_fmt, kb_mt_config_for,
    kb_slot_label, kb_source_slot_entry,
};

/// Compact mini curve diagram for the 4 Advanced behavior choice cards (`DKS`, `Mod-Tap`, `Toggle`, `SOCD / Snap Tap`).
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
                3 => &[
                    (5.0, 32.0),
                    (15.0, 32.0),
                    (15.0, 10.0),
                    (48.0, 10.0),
                    (48.0, 32.0),
                    (58.0, 32.0),
                ],
                _ => &[(7.0, 11.0), (27.0, 31.0), (37.0, 31.0), (57.0, 11.0)],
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
                3 => &[(15.0, 10.0), (48.0, 32.0)],
                _ => &[(7.0, 11.0), (57.0, 11.0)],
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
pub(crate) fn dks_plot_canvas(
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
    // ── Inspector 2: Advanced (`Nâng cao`: DKS / Mod-Tap / Toggle / SOCD) ────

    pub(crate) fn v2_kb_advanced_inspector(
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
            7 => 4,
            _ => 0,
        };
        let single_socd_pair = single_slot.and_then(|s| {
            let k = kb.keys.get(s as usize)?;
            (k.mode == 7 && k.socd_partner < 128 && k.socd_partner != s)
                .then_some((s, k.socd_partner))
        });
        let pair_selected = self.kb_selection.len() == 2;
        let pair_enabled = pair_selected
            && kb
                .keys
                .get(self.kb_selection[0] as usize)
                .is_some_and(|key| key.mode == 7 && key.socd_partner == self.kb_selection[1]);
        let active_socd_pair = if pair_enabled {
            Some((self.kb_selection[0], self.kb_selection[1]))
        } else {
            single_socd_pair
        };
        let choosing = if self.studio.changing_adv_kind {
            true
        } else if active_socd_pair.is_some() {
            false
        } else {
            single_slot.is_none() || active_kind == 0
        };

        let kind_meta: [(usize, &'static str, &str, HelpTopic); 4] = [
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
                    "Bấm 1 lần để giữ liên tục hoặc nhấn lặp, bấm lại để dừng.",
                    "Tap once to hold continuously or auto-repeat, tap again to stop.",
                ),
                HelpTopic::Toggle,
            ),
            (
                4,
                "SOCD / Snap Tap",
                tr_pair(
                    lang,
                    "Ghép hai phím để ưu tiên phím được nhấn sau.",
                    "Pair two keys so the most recently pressed key wins.",
                ),
                HelpTopic::Socd,
            ),
        ];
        let select_second_hint = tr_pair(
            lang,
            "Giữ Shift hoặc Cmd rồi bấm thêm một phím thứ hai trên sơ đồ để ghép cặp SOCD",
            "Hold Shift or Cmd and click a second key on the board to pair SOCD",
        )
        .to_string();

        let cap_badge = |txt: String| key_badge(txt, true, p);

        if choosing {
            let mut body: Vec<AnyElement> = Vec::new();
            if pair_selected {
                body.push(
                    s_label(
                        tr_pair(
                            lang,
                            "Đang chọn 2 phím: bấm SOCD / Snap Tap bên dưới để ghép cặp, hoặc chọn 1 phím cho DKS / Mod-Tap / Toggle.",
                            "Two keys selected: click SOCD / Snap Tap below to pair them, or select 1 key for DKS / Mod-Tap / Toggle.",
                        ),
                        12.0,
                        p.sub,
                    )
                    .into_any_element(),
                );
            } else if single_slot.is_none() {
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
                let is_cur = active_kind == kind || (kind == 4 && pair_enabled);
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

                if kind == 4 {
                    let pair = self.kb_selection.clone();
                    let select_second_hint = select_second_hint.clone();
                    let toast_msg = if pair_enabled {
                        tr_pair(lang, "Đã gỡ cặp SOCD", "SOCD pair removed")
                    } else {
                        tr_pair(lang, "Đã ghép cặp SOCD", "SOCD pair enabled")
                    }
                    .to_string();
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
                            if pair.len() == 2 {
                                this.studio.changing_adv_kind = false;
                                this.send(
                                    DeviceCommand::KbSetSocdPair {
                                        device_id: did_c.clone(),
                                        key_a: pair[0],
                                        key_b: pair[1],
                                        enabled: !pair_enabled,
                                    },
                                    cx,
                                );
                                this.studio_toast(toast_msg.clone(), cx);
                            } else {
                                this.studio_toast(select_second_hint.clone(), cx);
                            }
                        }));
                } else if let Some(slot) = single_slot {
                    let dks_init = kb_dks_config_for(kb, slot);
                    let mt_init = kb_mt_config_for(kb, slot);
                    let own = kb_source_slot_entry(kb, slot);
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
                                        hold_mode: true,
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

            if self.studio.changing_adv_kind
                && (single_slot.is_some() || active_socd_pair.is_some())
            {
                body.push(
                    s_btn("v2-adv-cancel-chg", tr_pair(lang, "Hủy", "Cancel"), p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.changing_adv_kind = false;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }

            let head = if pair_selected {
                let nm_a = kb_slot_label(kb, self.kb_selection[0]);
                let nm_b = kb_slot_label(kb, self.kb_selection[1]);
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cap_badge(nm_a))
                    .child(s_label("↔", 13.0, p.sub))
                    .child(cap_badge(nm_b))
                    .child(
                        s_label(tr_pair(lang, "Ghép cặp SOCD", "Pair SOCD"), 13.5, p.ink)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .into_any_element()
            } else if let Some(nm) = key_name {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(cap_badge(nm))
                    .child(
                        s_label(tr_pair(lang, "Chọn kiểu", "Choose behavior"), 13.5, p.ink)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .into_any_element()
            } else {
                s_label(
                    tr_pair(lang, "Bốn cách dùng một phím", "Four ways to use a key"),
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

        // Active SOCD / Snap Tap pair editor (works for 1 paired key OR both keys selected)
        if let Some((slot_a, slot_b)) = active_socd_pair {
            let name_a = kb_slot_label(kb, slot_a);
            let name_b = kb_slot_label(kb, slot_b);
            let did = dev.id.clone();
            let toast_unpaired = tr_pair(lang, "Đã gỡ cặp SOCD", "SOCD pair removed").to_string();

            let mut head_row = div()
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
                        .child(cap_badge(name_a.clone()))
                        .child(s_label("↔", 12.5, p.sub))
                        .child(cap_badge(name_b.clone()))
                        .child(s_label("SOCD", 14.0, p.ink).font_weight(FontWeight::SEMIBOLD))
                        .child(s_help_btn("v2-help-adv-socd", p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.studio.dialog = StudioDialog::Explainer(HelpTopic::Socd);
                                cx.notify();
                            },
                        ))),
                );
            if single_slot.is_some() {
                head_row = head_row.child(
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
                );
            }

            let header = kb_section(head_row.into_any_element(), vec![], p);
            let diagram = div()
                .w_full()
                .p(px(14.0))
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
                        .child(cap_badge(name_a.clone()))
                        .child(s_label(tr_pair(lang, "Phím 1", "Key 1"), 11.0, p.sub)),
                )
                .child(s_label("↔", 16.0, p.accent).font_weight(FontWeight::BOLD))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .child(cap_badge(name_b.clone()))
                        .child(s_label(tr_pair(lang, "Phím 2", "Key 2"), 11.0, p.sub)),
                )
                .into_any_element();

            let desc = if lang.eq_ignore_ascii_case("en") {
                format!(
                    "When {name_a} and {name_b} are held at the same time, the most recently pressed key takes priority immediately without needing to release the first key."
                )
            } else {
                format!(
                    "Khi nhấn đồng thời {name_a} và {name_b}, phím bấm sau sẽ được ưu tiên ngay lập tức mà không cần nhả phím trước."
                )
            };

            let body = kb_section(
                s_label(
                    tr_pair(lang, "Cặp Snap Tap đang bật", "Active Snap Tap pair"),
                    13.0,
                    p.ink,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
                vec![diagram, s_label(desc, 12.0, p.sub).into_any_element()],
                p,
            );

            let clear_sec = div()
                .w_full()
                .py(px(14.0))
                .child(
                    s_btn_danger(
                        "v2-adv-clear-socd",
                        tr_pair(lang, "Gỡ cặp SOCD", "Unpair SOCD"),
                        p,
                    )
                    .w_full()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.studio.changing_adv_kind = false;
                        this.send(
                            DeviceCommand::KbSetSocdPair {
                                device_id: did.clone(),
                                key_a: slot_a,
                                key_b: slot_b,
                                enabled: false,
                            },
                            cx,
                        );
                        this.studio_toast(toast_unpaired.clone(), cx);
                    })),
                )
                .into_any_element();

            return div()
                .w_full()
                .flex()
                .flex_col()
                .child(header)
                .child(body)
                .child(clear_sec)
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
                        .child(cap_badge(name.clone()))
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
                    dks_plot_canvas(
                        dks.dynamic_travel_um10 as f32 / 100.0,
                        kb_mm_fmt(kb, dks.dynamic_travel_um10),
                        lang,
                        p,
                    ),
                    self.v2_kb_slider_row(
                        "v2-sl-dks-deep",
                        tr_pair(lang, "Điểm nhấn sâu", "Deep press"),
                        kb_mm_fmt(kb, dks.dynamic_travel_um10),
                        SliderSpec {
                            which: KbSlider::DksTravel,
                            value: dks.dynamic_travel_um10 as f32,
                            min: lo,
                            max: hi,
                            step,
                        },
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
                        keymap_entry_label(entry, tr_pair(lang, "Trống", "Empty"))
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
                    keymap_entry_label(mt.tap_key, tr_pair(lang, "Chọn phím", "Choose key"));
                let hold_lbl =
                    keymap_entry_label(mt.hold_key, tr_pair(lang, "Chọn phím", "Choose key"));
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
                            .child(cap_badge(tap_lbl.clone()))
                            .child(s_label(tap_title, 11.0, p.sub)),
                    )
                    .child(div().w(px(1.0)).h(px(34.0)).bg(p.edge))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(cap_badge(hold_lbl.clone()))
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
                // Toggle Editor (`mode == 4` toggle hold / `mode == 5` toggle auto-repeat)
                let hold_mode = cur_mode != 5;
                let own = kb.sub_keymaps[0]
                    .get(slot as usize)
                    .copied()
                    .filter(|e| *e != [0; 4])
                    .unwrap_or_else(|| default_slot_entry(kb, slot));
                let out_lbl = keymap_entry_label(own, tr_pair(lang, "Chưa gán", "Unassigned"));
                let out_title = tr_pair(lang, "Phím đầu ra", "Output key");
                let src_lbl = name.clone();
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
                            .child(cap_badge(if hold_mode {
                                format!("{} ↓", out_lbl)
                            } else {
                                format!("{} ×∞", out_lbl)
                            }))
                            .child(s_label(tr_pair(lang, "Lần bấm 1", "1st tap"), 11.0, p.sub)),
                    )
                    .child(div().w(px(1.0)).h(px(34.0)).bg(p.edge))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(cap_badge(if hold_mode {
                                format!("{} ↑", out_lbl)
                            } else {
                                tr_pair(lang, "Dừng", "Stop").to_string()
                            }))
                            .child(s_label(tr_pair(lang, "Lần bấm 2", "2nd tap"), 11.0, p.sub)),
                    )
                    .into_any_element();

                kb_section(
                    s_label(
                        tr_pair(lang, "Chế độ bật / tắt", "Toggle mode"),
                        13.0,
                        p.ink,
                    )
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                    vec![
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(s_label(out_title, 12.5, p.ink))
                            .child(
                                s_btn("v2-tgl-pick-out", format!("{}  ›", out_lbl), p)
                                    .h(px(30.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.studio.dialog =
                                            StudioDialog::ActionPicker(ActionPickerState {
                                                source_slot: slot,
                                                source_label: src_lbl.clone(),
                                                target: PickerTarget::ToggleOutput,
                                                step_label: out_title.to_string(),
                                                current: own,
                                                group: 0,
                                                query: String::new(),
                                                capture: false,
                                            });
                                        cx.notify();
                                    })),
                            )
                            .into_any_element(),
                        s_seg_track(
                            p,
                            vec![
                                s_seg_item(
                                    "v2-tgl-hold",
                                    tr_pair(lang, "Giữ liên tục", "Toggle hold"),
                                    hold_mode,
                                    p,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::KbSetToggleKey {
                                            device_id: did1.clone(),
                                            matrix_index: slot,
                                            hold_mode: true,
                                            entry: own,
                                        },
                                        cx,
                                    );
                                })),
                                s_seg_item(
                                    "v2-tgl-repeat",
                                    tr_pair(lang, "Nhấn lặp", "Auto-repeat"),
                                    !hold_mode,
                                    p,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::KbSetToggleKey {
                                            device_id: did2.clone(),
                                            matrix_index: slot,
                                            hold_mode: false,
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
                                    "Bấm 1 lần để giữ phím liên tục kể cả khi thả tay. Bấm lần nữa để nhả.",
                                    "Tap once to keep the key held down after lifting your finger. Tap again to release.",
                                )
                            } else {
                                tr_pair(
                                    lang,
                                    "Bấm 1 lần để tự động nhấn lặp phím liên tục. Bấm lần nữa để dừng.",
                                    "Tap once for continuous automatic rapid-fire presses. Tap again to stop.",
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
    pub(crate) fn v2_apply_action_picker(&mut self, entry: [u8; 4], cx: &mut Context<Self>) {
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
                    dks.triggers[idx] = if entry == [0; 4] {
                        0
                    } else {
                        dks_trigger_for_point(idx)
                    };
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
            PickerTarget::ToggleOutput => {
                let hold_mode = kb
                    .keys
                    .get(picker.source_slot as usize)
                    .is_none_or(|k| k.mode != 5);
                self.send(
                    DeviceCommand::KbSetToggleKey {
                        device_id: id,
                        matrix_index: picker.source_slot,
                        hold_mode,
                        entry,
                    },
                    cx,
                );
            }
        }
        self.studio.dialog = StudioDialog::None;
        cx.notify();
    }
}
