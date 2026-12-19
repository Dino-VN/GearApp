//! Keyboard Hall Effect inspector (`Phím từ` / `Actuation`):
//! quick presets, magnetic mode selector, per-key actuation & separate release travel,
//! Rapid Trigger press/release thresholds, and top/bottom dead zones.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::GearAppView;
use crate::device::{DeviceCommand, DeviceState, KeyboardState};
use crate::ui::kit::{
    StudioPalette, kb_section, kb_section_body, s_label, s_option, s_seg_item, s_seg_track,
    s_toggle, scope_pill, toggle_row, tr_pair,
};
use crate::ui::state::{HelpTopic, KbSlider, TourTarget};

use super::{SliderSpec, kb_heading_with_help, kb_mm_fmt, kb_slot_label};

impl GearAppView {
    // ── Inspector 1: Hall Effect (`Phím từ`) ─────────────────────────────────

    pub(crate) fn v2_kb_hall_inspector(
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
                                this.studio.switch_lab.reset_reading();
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
            sections.push(hall_section(
                TourTarget::Actuation,
                kb_heading_with_help(
                    "v2-help-act-empty",
                    tr_pair(lang, "Điểm nhận", "Actuation"),
                    HelpTopic::Act,
                    None,
                    p,
                    cx,
                ),
                vec![
                    s_label(
                        tr_pair(
                            lang,
                            "Chọn phím trên sơ đồ để chỉnh độ sâu cần nhấn. Thử mô phỏng bên trái để xem khi nào máy nhận tín hiệu.",
                            "Select keys on the board to adjust actuation depth. Try the switch simulator on the left to see when it registers.",
                        ),
                        12.0,
                        p.sub,
                    )
                    .into_any_element(),
                ],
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
                vec![
                    s_label(
                        tr_pair(
                            lang,
                            "Nhấc nhẹ để nhả rồi nhấn lại nhanh. Bấm dấu hỏi để xem ví dụ.",
                            "Lift slightly to release and press again quickly. Click ? for an example.",
                        ),
                        12.0,
                        p.sub,
                    )
                    .into_any_element(),
                ],
                p,
            ));
            sections.push(kb_section(
                kb_heading_with_help(
                    "v2-help-dead-empty",
                    tr_pair(lang, "Vùng chết", "Dead zones"),
                    HelpTopic::Dead,
                    None,
                    p,
                    cx,
                ),
                vec![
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
        let release_hi_ap = kb
            .max_travel_um10
            .saturating_sub(fk.bottom_deadzone_um10)
            .max(kb.min_travel_um10) as f32;
        let release_editable = self
            .kb_selection
            .iter()
            .all(|&s| kb.keys.get(s as usize).is_some_and(|k| !k.rapid_trigger));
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
                Some(scope_pill(scope_txt, p)),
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
                toggle_row(
                    tr_pair(
                        lang,
                        "Đặt khoảng cách nhấn và nhả riêng biệt",
                        "Set press and release travel separately",
                    ),
                    None,
                    None,
                    s_toggle(
                        "v2-release-linked",
                        fk.release_um10 != fk.actuation_um10,
                        release_editable,
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let Some((id, kb)) = this.kb_live(cx) else {
                            return;
                        };
                        let (slots, _) = this.kb_scope_slots(&kb);
                        if slots
                            .iter()
                            .any(|&s| kb.keys.get(s as usize).is_some_and(|k| k.rapid_trigger))
                        {
                            return;
                        }
                        let separate = this
                            .kb_selection
                            .first()
                            .and_then(|&s| kb.keys.get(s as usize))
                            .is_some_and(|k| k.release_um10 != k.actuation_um10);
                        if separate {
                            this.kb_send_keys(
                                &id,
                                &kb,
                                &slots,
                                |c| c.release_um10 = c.actuation_um10,
                                cx,
                            );
                        } else {
                            let step = kb.travel_step_um10.max(1);
                            this.kb_send_keys(
                                &id,
                                &kb,
                                &slots,
                                |c| {
                                    let max = kb
                                        .max_travel_um10
                                        .saturating_sub(c.bottom_deadzone_um10)
                                        .max(kb.min_travel_um10);
                                    c.release_um10 = if c.actuation_um10 < max {
                                        c.actuation_um10.saturating_add(step).min(max)
                                    } else {
                                        c.actuation_um10
                                            .saturating_sub(step)
                                            .max(kb.min_travel_um10)
                                    };
                                },
                                cx,
                            );
                        }
                    })),
                    p,
                )
                .into_any_element(),
                if fk.release_um10 != fk.actuation_um10 && release_editable {
                    self.v2_kb_slider_row(
                        "v2-sl-release",
                        tr_pair(lang, "Độ sâu nhả phím", "Release travel"),
                        kb_mm_fmt(kb, fk.release_um10),
                        SliderSpec {
                            which: KbSlider::Release,
                            value: fk.release_um10 as f32,
                            min: lo_ap,
                            max: release_hi_ap,
                            step,
                        },
                        p,
                        cx,
                    )
                } else {
                    div().into_any_element()
                },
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
                                this.studio.switch_lab.reset_reading();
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
                toggle_row(
                    tr_pair(lang, "Dùng chung hai ngưỡng", "Link press & release"),
                    None,
                    None,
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
                    p,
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
                            this.studio.switch_lab.reset_reading();
                        }))
                        .into_any_element(),
                ),
                p,
                cx,
            ),
            rt_children,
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
}
