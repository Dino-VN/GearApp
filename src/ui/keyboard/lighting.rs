//! Keyboard Lighting inspector (`Đèn nền` / `Lighting`):
//! quick mode controls, brightness/speed sliders, RGB swatches & rainbow toggle,
//! per-key paint shortcuts, full effects catalog, side light bar / side RGB, and RK84 reset.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};

use crate::app::GearAppView;
use crate::device::layout::{layout_slots, slots_for_hid};
use crate::device::{DeviceCommand, DeviceState, KeyboardProtocol, KeyboardState};
use crate::ui::kit::{
    StudioPalette, kb_section, s_btn_danger, s_chip, s_label, s_option, s_toggle, swatch_dot,
    toggle_row, tr_pair,
};
use crate::ui::state::{ConfirmAction, KbSlider, StudioDialog};

use super::rgb_preview::rgb_modes_for;
use super::{KB_SWATCHES, SliderSpec};

impl GearAppView {
    // ── Inspector 4: Lighting (`Đèn nền`) ────────────────────────────────────

    pub(crate) fn v2_kb_lighting_inspector(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
        let is_aula = kb.proto.is_aula();
        let is_s75_pro = kb.proto.is_aula_s75_pro();
        let is_aula_bytech = is_aula && !is_s75_pro;
        let is_mchose = kb.proto.is_mchose();
        let is_zuoya = kb.proto.is_zuoya();
        let mono = !kb.supports_rgb_color;
        let per_key_mode_id = kb.per_key_rgb_mode();
        let is_pk = kb.is_per_key_rgb_active();
        let default_on_bri = if is_aula || is_mchose || is_zuoya {
            kb.max_brightness.max(1)
        } else {
            kb.max_brightness.clamp(1, 4)
        };
        let mut sections: Vec<AnyElement> = Vec::new();

        // 1. Quick controls (RK84 + backlight timer, or AULA F75 quick presets)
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
                                            r.brightness = default_on_bri;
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
        } else if is_aula {
            let pk_id = per_key_mode_id.unwrap_or(21);
            let quick: [(u8, &str); 4] = if is_s75_pro {
                [
                    (0, tr_pair(lang, "Tắt", "Off")),
                    (1, tr_pair(lang, "Tĩnh", "Static")),
                    (10, tr_pair(lang, "Cuộn sóng", "Scrolling")),
                    (pk_id, tr_pair(lang, "Từng phím", "Custom")),
                ]
            } else {
                [
                    (0, tr_pair(lang, "Tắt", "Off")),
                    (1, tr_pair(lang, "Tĩnh", "Static")),
                    (11, tr_pair(lang, "Dải sáng", "Stream")),
                    (pk_id, tr_pair(lang, "Từng phím", "Custom")),
                ]
            };
            sections.push(kb_section(
                s_label(tr_pair(lang, "Chỉnh nhanh", "Quick controls"), 13.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                vec![
                    div()
                        .w_full()
                        .flex()
                        .gap(px(5.0))
                        .children(quick.into_iter().map(|(m_id, lbl)| {
                            s_option(
                                ("v2-aula-quick", m_id as usize),
                                lbl,
                                kb.rgb.mode == m_id,
                                p,
                            )
                            .flex_1()
                            .h(px(30.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.kb_set_rgb(
                                        |r| {
                                            r.mode = m_id;
                                            if m_id != 0 && r.brightness == 0 {
                                                r.brightness = default_on_bri;
                                            }
                                        },
                                        cx,
                                    );
                                },
                            ))
                        }))
                        .into_any_element(),
                ],
                p,
            ));
        } else if is_mchose {
            let pk_id = per_key_mode_id.unwrap_or(21);
            let quick: [(u8, &str); 4] = [
                (0, tr_pair(lang, "Tắt", "Off")),
                (1, tr_pair(lang, "Tĩnh", "Static")),
                (11, tr_pair(lang, "Thủy triều", "Tidal")),
                (pk_id, tr_pair(lang, "Từng phím", "Custom")),
            ];
            sections.push(kb_section(
                s_label(tr_pair(lang, "Chỉnh nhanh", "Quick controls"), 13.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                vec![
                    div()
                        .w_full()
                        .flex()
                        .gap(px(5.0))
                        .children(quick.into_iter().map(|(m_id, lbl)| {
                            s_option(
                                ("v2-mchose-quick", m_id as usize),
                                lbl,
                                kb.rgb.mode == m_id,
                                p,
                            )
                            .flex_1()
                            .h(px(30.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.kb_set_rgb(
                                        |r| {
                                            r.mode = m_id;
                                            if m_id != 0 && r.brightness == 0 {
                                                r.brightness = default_on_bri;
                                            }
                                        },
                                        cx,
                                    );
                                },
                            ))
                        }))
                        .into_any_element(),
                ],
                p,
            ));
        } else if is_zuoya {
            let quick: [(u8, &str); 4] = [
                (0, tr_pair(lang, "Tắt", "Off")),
                (6, tr_pair(lang, "Tĩnh", "Static")),
                (1, tr_pair(lang, "Sóng", "Wave")),
                (5, tr_pair(lang, "Nhịp thở", "Breathing")),
            ];
            sections.push(kb_section(
                s_label(tr_pair(lang, "Chỉnh nhanh", "Quick controls"), 13.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .into_any_element(),
                vec![
                    div()
                        .w_full()
                        .flex()
                        .gap(px(5.0))
                        .children(quick.into_iter().map(|(m_id, lbl)| {
                            s_option(
                                ("v2-zuoya-quick", m_id as usize),
                                lbl,
                                kb.rgb.mode == m_id,
                                p,
                            )
                            .flex_1()
                            .h(px(30.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.kb_set_rgb(
                                        |r| {
                                            r.mode = m_id;
                                            if m_id != 0 && r.brightness == 0 {
                                                r.brightness = default_on_bri;
                                            }
                                        },
                                        cx,
                                    );
                                },
                            ))
                        }))
                        .into_any_element(),
                ],
                p,
            ));
        }

        // 2. Brightness, Speed, Color Swatches & Rainbow/Dazzle
        // Match MCHOSE firmware capability matrix (SPEC §5.3):
        // - Brightness disabled on Pinwheel (15), Flower Dance (17), Custom
        // - Speed disabled on Static (1), Pinwheel (15), Flower Dance (17), Custom
        // - Color & Rainbow disabled on Dream Rainbow (3), Rainbow Wheel (6),
        //   Pinwheel (15), Waterfall (16), Flower Dance (17)
        // Match Zuoya GMK87 firmware capability matrix:
        // - Speed disabled on Off (0) and Light/Static (6)
        // - Color & Rainbow disabled on fixed-rainbow modes (4, 11, 12, 18)
        let hide_bri = is_mchose && (matches!(kb.rgb.mode, 15 | 17) || is_pk);
        let hide_spd = (is_mchose && (matches!(kb.rgb.mode, 1 | 15 | 17) || is_pk))
            || (is_aula_bytech && (matches!(kb.rgb.mode, 0 | 1) || is_pk))
            || (is_s75_pro && (matches!(kb.rgb.mode, 0 | 1) || is_pk))
            || (is_zuoya && matches!(kb.rgb.mode, 0 | 6));
        let hide_color = (is_mchose && matches!(kb.rgb.mode, 3 | 6 | 15 | 16 | 17))
            || (is_aula_bytech && matches!(kb.rgb.mode, 0 | 3 | 15 | 16 | 17))
            || (is_s75_pro && matches!(kb.rgb.mode, 0 | 6 | 8))
            || (is_zuoya && matches!(kb.rgb.mode, 4 | 11 | 12 | 18));
        let hide_rainbow = is_pk || hide_color;

        let max_b = kb.max_brightness.max(1);
        let bri_pct = ((kb.rgb.brightness as f32 / max_b as f32) * 100.0).round() as u32;
        let mut light_items: Vec<AnyElement> = Vec::new();
        if !hide_bri {
            light_items.push(self.v2_kb_slider_row(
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
            ));
        }
        if !hide_spd {
            light_items.push(self.v2_kb_slider_row(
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
            ));
        }

        if !mono && !hide_color {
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
                        swatch_dot(("v2-rgb-sw", i), bg, 24.0, 18.0, active, p.accent, p).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.kb_set_rgb(
                                    |r| {
                                        r.color = col;
                                        r.dazzle = false;
                                    },
                                    cx,
                                );
                            }),
                        )
                    }))
                    .into_any_element(),
            );
            if !hide_rainbow {
                light_items.push(
                    toggle_row(
                        if is_rk || is_aula || is_mchose || is_zuoya {
                            tr_pair(lang, "Cầu vồng", "Rainbow")
                        } else {
                            tr_pair(lang, "Cầu vồng / Dazzle", "Rainbow / Dazzle")
                        },
                        None,
                        None,
                        s_toggle("v2-rgb-dazzle", kb.rgb.dazzle, true, p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.kb_set_rgb(|r| r.dazzle = !r.dazzle, cx);
                            },
                        )),
                        p,
                    )
                    .into_any_element(),
                );
            }
        }
        if is_s75_pro && matches!(kb.rgb.mode, 10 | 11 | 12 | 16 | 18) {
            let dirs: &[(u8, &str)] = if kb.rgb.mode == 10 {
                &[
                    (0, tr_pair(lang, "Trái", "Left")),
                    (1, tr_pair(lang, "Phải", "Right")),
                    (2, tr_pair(lang, "Lên", "Up")),
                    (3, tr_pair(lang, "Xuống", "Down")),
                ]
            } else {
                &[
                    (0, tr_pair(lang, "Trái", "Left")),
                    (1, tr_pair(lang, "Phải", "Right")),
                ]
            };
            light_items.push(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        s_label(tr_pair(lang, "Hướng hiệu ứng", "Direction"), 12.0, p.sub)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(5.0))
                            .children(dirs.iter().map(|&(d_id, lbl)| {
                                s_option(
                                    ("v2-s75-dir", d_id as usize),
                                    lbl,
                                    kb.rgb.option == d_id,
                                    p,
                                )
                                .flex_1()
                                .h(px(28.0))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.kb_set_rgb(|r| r.option = d_id, cx);
                                    },
                                ))
                            })),
                    )
                    .into_any_element(),
            );
        }
        if light_items.is_empty() {
            light_items.push(
                s_label(
                    tr_pair(
                        lang,
                        "Hiệu ứng này sử dụng thông số màu và tốc độ cố định từ firmware.",
                        "This effect uses fixed firmware color, brightness, and speed.",
                    ),
                    12.0,
                    p.sub,
                )
                .into_any_element(),
            );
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

        // 3. Per-Key Custom Lighting (RK84 / AULA F75)
        if kb.supports_per_key_rgb
            && let Some(pk_mode) = per_key_mode_id
        {
            let did = dev.id.clone();
            let all_slots = layout_slots(kb);
            let wasd_slots = slots_for_hid(kb, &[26, 4, 22, 7]);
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.kb_set_rgb(
                                    |r| {
                                        r.mode = pk_mode;
                                        if r.brightness == 0 {
                                            r.brightness = default_on_bri;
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
                                    this.kb_set_rgb(
                                        |r| {
                                            r.mode = pk_mode;
                                            if r.brightness == 0 {
                                                r.brightness = default_on_bri;
                                            }
                                        },
                                        cx,
                                    );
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
                                    this.kb_set_rgb(
                                        |r| {
                                            r.mode = pk_mode;
                                            if r.brightness == 0 {
                                                r.brightness = default_on_bri;
                                            }
                                        },
                                        cx,
                                    );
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
                                    this.kb_set_rgb(|r| r.mode = pk_mode, cx);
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
        let modes = rgb_modes_for(kb);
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
                    .children(modes.iter().enumerate().map(|(i, &(m_id, key))| {
                        let lbl = crate::i18n::tr(lang, key);
                        s_option(("v2-rgb-eff", i), lbl, kb.rgb.mode == m_id, p)
                            .h(px(30.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.kb_set_rgb(
                                    |r| {
                                        r.mode = m_id;
                                        if m_id != 0 && r.brightness == 0 {
                                            r.brightness = default_on_bri;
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

        // 4b. Optional AULA Side Light Bar mode
        if let Some(side_bar_mode) = kb.aula_side_bar_mode {
            let did = dev.id.clone();
            let knob_mode = kb.aula_knob_mode.unwrap_or(0);
            let bar_modes: Vec<(u8, &str)> = if is_s75_pro {
                vec![
                    (0, tr_pair(lang, "Tắt", "Off")),
                    (1, tr_pair(lang, "Bật", "On")),
                ]
            } else {
                vec![
                    (0, tr_pair(lang, "Tắt", "Off")),
                    (1, tr_pair(lang, "Dải sáng", "Stream")),
                    (2, tr_pair(lang, "Nhịp thở", "Breathing")),
                    (3, tr_pair(lang, "Sáng tĩnh", "Static")),
                ]
            };
            sections.push(kb_section(
                s_label(
                    if is_s75_pro {
                        tr_pair(lang, "Đèn viền cạnh", "Side lights")
                    } else {
                        tr_pair(lang, "Đèn thanh trạng thái", "Side light bar")
                    },
                    13.5,
                    p.ink,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
                vec![
                    div()
                        .w_full()
                        .flex()
                        .gap(px(5.0))
                        .children(bar_modes.into_iter().map(|(m_id, lbl)| {
                            let did_b = did.clone();
                            s_option(
                                ("v2-aula-sidebar", m_id as usize),
                                lbl,
                                if is_s75_pro {
                                    (side_bar_mode != 0) == (m_id != 0)
                                } else {
                                    side_bar_mode == m_id
                                },
                                p,
                            )
                            .flex_1()
                            .h(px(28.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::KbSetAulaExtras {
                                            device_id: did_b.clone(),
                                            knob_mode,
                                            side_bar_mode: m_id,
                                        },
                                        cx,
                                    );
                                },
                            ))
                        }))
                        .into_any_element(),
                ],
                p,
            ));
        }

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
                                    this.kb_set_rgb_target(
                                        true,
                                        |r| {
                                            r.mode = m_id;
                                            if m_id != 0 && r.brightness == 0 {
                                                r.brightness = 4;
                                            }
                                        },
                                        cx,
                                    );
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
}
