//! Keyboard Performance inspector (`Hiệu suất` / `Performance`):
//! polling rate segments, system toggles & RT stabilizer, AULA F75 rotary knob mode,
//! wireless sleep timers, magnetic sensor calibration, and factory reset.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::GearAppView;
use crate::device::{DeviceCommand, DeviceState, KeyboardState};
use crate::ui::kit::{
    StudioPalette, compact_segment, compact_track, fmt_num, kb_section, s_btn, s_btn_danger,
    s_label, s_seg_item, s_seg_track, s_toggle, scope_pill, toggle_row, tr_pair,
};
use crate::ui::state::{ConfirmAction, HelpTopic, StudioDialog};

use super::kb_heading_with_help;

impl GearAppView {
    // ── Inspector 5: Keyboard Performance (`Hiệu suất`) ──────────────────────

    pub(crate) fn v2_kb_perf_inspector(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut sections: Vec<AnyElement> = Vec::new();
        let did = dev.id.clone();

        // 1. Polling rate (interactive when multiple rates are selectable, read-only badge on fixed 1000 Hz boards)
        if kb.supported_polling_rates.len() > 1 {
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
        } else if kb.proto.is_aula() || kb.proto.is_mchose_rid9() || kb.proto.is_zuoya() {
            sections.push(kb_section(
                kb_heading_with_help(
                    "v2-help-kb-hz",
                    tr_pair(lang, "Tần số quét", "Polling rate"),
                    HelpTopic::Hz,
                    Some(
                        scope_pill(format!("{} Hz", fmt_num(kb.polling_rate_hz)), p)
                            .into_any_element(),
                    ),
                    p,
                    cx,
                ),
                vec![
                    s_label(
                        tr_pair(
                            lang,
                            "Cố định 1,000 Hz (firmware)",
                            "Fixed 1,000 Hz (firmware)",
                        ),
                        12.0,
                        p.sub,
                    )
                    .into_any_element(),
                ],
                p,
            ));
        }

        // 1b. AULA Key Debounce (`block[3]`, levels 0..=4, ~1–5 ms)
        if let Some(level) = kb.aula_debounce_level {
            let level = level.min(4);
            let badge = if lang.eq_ignore_ascii_case("en") {
                format!("Lv {} · ~{} ms", level, level + 1)
            } else {
                format!("Mức {} · ~{} ms", level, level + 1)
            };
            let choices: [(u8, &str); 5] =
                [(0, "1ms"), (1, "2ms"), (2, "3ms"), (3, "4ms"), (4, "5ms")];
            sections.push(kb_section(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        s_label(tr_pair(lang, "Chống dội phím", "Key debounce"), 13.5, p.ink)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(scope_pill(badge, p))
                    .into_any_element(),
                vec![
                    compact_track(
                        p,
                        choices
                            .into_iter()
                            .map(|(lv, lbl)| {
                                let did_db = did.clone();
                                compact_segment(("v2-aula-deb", lv as usize), lbl, level == lv, p)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(
                                            DeviceCommand::KbSetAulaDebounce {
                                                device_id: did_db.clone(),
                                                level: lv,
                                            },
                                            cx,
                                        );
                                    }))
                            })
                            .collect(),
                    )
                    .into_any_element(),
                    s_label(
                        tr_pair(
                            lang,
                            "Mức thấp phản hồi nhanh hơn; tăng mức nếu gặp lỗi nhấp đúp (~1–5 ms).",
                            "Lower levels feel snappier; raise if you notice chatter (~1–5 ms).",
                        ),
                        11.5,
                        p.sub,
                    )
                    .into_any_element(),
                ],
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

        let opt_toggle = |id: &'static str,
                          title: &'static str,
                          on: bool,
                          cmd: DeviceCommand,
                          cx: &mut Context<Self>| {
            toggle_row(
                title,
                None,
                None,
                s_toggle(id, on, true, p).on_click(cx.listener(move |this, _, _, cx| {
                    this.send(cmd.clone(), cx);
                })),
                p,
            )
            .into_any_element()
        };

        let mut sys_items: Vec<AnyElement> = vec![opt_toggle(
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
        )];

        if !kb.proto.is_zuoya() {
            sys_items.push(opt_toggle(
                "v2-opt-mac",
                tr_pair(lang, "Chế độ macOS", "macOS mode"),
                kb.mac_mode,
                make_opts_cmd(
                    if kb.proto.is_mchose() && !kb.mac_mode {
                        false
                    } else {
                        kb.win_key_lock
                    },
                    !kb.mac_mode,
                    kb.wasd_arrow_swap,
                    kb.anti_mistouch,
                    kb.rt_stabilizer,
                ),
                cx,
            ));
        }

        if let Some(low_lat) = kb.mchose_low_latency {
            sys_items.push(opt_toggle(
                "v2-opt-low-lat",
                tr_pair(lang, "Chế độ độ trễ thấp", "Low-latency mode"),
                low_lat,
                DeviceCommand::KbSetLowLatency {
                    device_id: did.clone(),
                    enabled: !low_lat,
                },
                cx,
            ));
        }

        if kb.has_hall_effect {
            sys_items.push(opt_toggle(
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
            ));
            sys_items.push(opt_toggle(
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
            ));
        }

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
                            .child(scope_pill(kb.rt_stabilizer.to_string(), p)),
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

        // 2b. Rotary Knob Mode (AULA F75)
        if let Some(knob_mode) = kb.aula_knob_mode {
            let side_bar_mode = kb.aula_side_bar_mode.unwrap_or(1);
            let did_k0 = did.clone();
            let did_k1 = did.clone();
            sections.push(kb_section(
                s_label(
                    tr_pair(lang, "Chế độ núm xoay", "Rotary knob mode"),
                    13.5,
                    p.ink,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
                vec![
                    s_seg_track(
                        p,
                        vec![
                            s_seg_item(
                                "v2-aula-knob-media",
                                tr_pair(lang, "Âm lượng / Tắt tiếng", "Media (Vol/Mute)"),
                                knob_mode == 0,
                                p,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::KbSetAulaExtras {
                                            device_id: did_k0.clone(),
                                            knob_mode: 0,
                                            side_bar_mode,
                                        },
                                        cx,
                                    );
                                },
                            )),
                            s_seg_item(
                                "v2-aula-knob-light",
                                tr_pair(lang, "Độ sáng / Hiệu ứng", "Lighting (Bright/Effect)"),
                                knob_mode == 1,
                                p,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::KbSetAulaExtras {
                                            device_id: did_k1.clone(),
                                            knob_mode: 1,
                                            side_bar_mode,
                                        },
                                        cx,
                                    );
                                },
                            )),
                        ],
                    )
                    .into_any_element(),
                ],
                p,
            ));
        }

        // 3. Wireless sleep timers (when supported)
        if kb.supports_sleep_time && kb.proto.is_sinowealth_bidir() {
            let sleep = kb.sleep;
            let cur = sleep.rf24_idle_secs;
            let choices: Vec<(u16, &str)> = if kb.proto.is_aula_s75_pro() {
                vec![
                    (0, tr_pair(lang, "Tắt", "Off")),
                    (60, "1m"),
                    (300, "5m"),
                    (1800, "30m"),
                ]
            } else if kb.proto.is_mchose() {
                vec![
                    (0, tr_pair(lang, "Tắt", "Off")),
                    (60, "1m"),
                    (180, "3m"),
                    (300, "5m"),
                    (600, "10m"),
                    (1200, "20m"),
                    (1800, "30m"),
                ]
            } else {
                vec![
                    (0, tr_pair(lang, "Tắt", "Off")),
                    (60, "1m"),
                    (180, "3m"),
                    (300, "5m"),
                    (600, "10m"),
                    (1200, "20m"),
                ]
            };
            let custom_lbl = (!choices.iter().any(|(secs, _)| *secs == cur)).then(|| {
                if cur.is_multiple_of(60) {
                    format!("{}m", cur / 60)
                } else {
                    format!("{}s", cur)
                }
            });
            sections.push(kb_section(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        s_label(
                            tr_pair(lang, "Thời gian ngủ không dây", "Wireless sleep"),
                            13.5,
                            p.ink,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .when_some(custom_lbl, |d, v| {
                        d.child(s_label(v, 12.0, p.sub).font_weight(FontWeight::SEMIBOLD))
                    })
                    .into_any_element(),
                vec![
                    compact_track(
                        p,
                        choices
                            .into_iter()
                            .enumerate()
                            .map(|(i, (secs, clbl))| {
                                let mut next_sleep = sleep;
                                next_sleep.rf24_idle_secs = secs;
                                next_sleep.bt_idle_secs = secs;
                                let did_s = did.clone();
                                compact_segment(("v2-aula-slp", i), clbl, cur == secs, p).on_click(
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
                    )
                    .into_any_element(),
                ],
                p,
            ));
        } else if kb.supports_sleep_time {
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

        // 4. Maintenance (Calibrate for HE + Factory Reset)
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
        let rst_body: String = if kb.has_hall_effect {
            tr_pair(
                lang,
                "Toàn bộ thiết lập phím từ, gán phím, DKS/Mod-Tap và đèn RGB sẽ trở về mặc định.",
                "All actuation, keymap, advanced keys, and RGB settings will be reset to factory defaults.",
            )
        } else {
            tr_pair(
                lang,
                "Toàn bộ thiết lập đèn RGB, gán phím và tùy chọn bàn phím sẽ trở về mặc định.",
                "All lighting, keymap, and keyboard settings will be reset to factory defaults.",
            )
        }
        .into();
        let rst_confirm: String = tr_pair(lang, "Khôi phục", "Reset").into();
        let mut maint_items: Vec<AnyElement> = Vec::new();
        if kb.has_hall_effect {
            maint_items.push(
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
            );
        }
        maint_items.push(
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
        );
        sections.push(kb_section(
            s_label(tr_pair(lang, "Bảo trì", "Maintenance"), 13.5, p.ink)
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
            maint_items,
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
