//! Mouse performance inspector: polling rate with battery-life estimate,
//! debounce time, sensor sampling mode, lift-off distance (LOD), motion
//! processing toggles, and smart sleep timer.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::{GearAppView, format_duration_compact, format_hours_number};
use crate::device::{DeviceCommand, DeviceState, LodMode, SensorKind};
use crate::providers::{battery_life_estimate, remaining_battery_estimate};
use crate::ui::kit::{
    StudioPalette, compact_segment, compact_track, fmt_num, inspector_group, rolling_tenths,
    s_help_btn, s_label, s_notice, s_seg_item, s_seg_track, s_toggle, toggle_row, tr_pair,
};
use crate::ui::state::HelpTopic;

use super::mouse_section_head;

impl GearAppView {
    pub(crate) fn v2_mouse_perf_inspector(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let ms = 1000.0 / (s.polling_rate_hz.max(125) as f32);
        let cycle_str = if ms >= 1.0 {
            format!("{:.1} ms", ms)
        } else {
            format!("{:.3} ms", ms)
        };
        let bat_note = battery_life_estimate(dev).map(|est| {
            if !dev.connection.is_wired()
                && let Some(rem) = remaining_battery_estimate(dev)
            {
                format!(
                    "{} · {} ~{}",
                    cycle_str,
                    tr_pair(lang, "Pin ước tính", "Est. battery"),
                    format_duration_compact(rem.mid_hours(), lang)
                )
            } else {
                let (lo, hi) = est.full_charge_hours_for_polling(s.polling_rate_hz);
                format!(
                    "{} · {} ~{}h",
                    cycle_str,
                    tr_pair(lang, "Pin đầy", "Full charge"),
                    format_hours_number((lo + hi) * 0.5)
                )
            }
        });

        let polling_group = inspector_group(
            vec![
                mouse_section_head(
                    tr_pair(lang, "Tần số gửi tín hiệu", "Polling rate"),
                    Some(HelpTopic::Hz),
                    Some(format!("{} Hz", fmt_num(s.polling_rate_hz))),
                    p,
                    cx,
                )
                .into_any_element(),
                self.polling_segments(dev, p, cx),
                s_label(
                    bat_note.unwrap_or_else(|| {
                        format!("{} {cycle_str}", tr_pair(lang, "Chu kỳ:", "Interval:"))
                    }),
                    12.0,
                    p.mut_text,
                )
                .into_any_element(),
            ],
            p,
            true,
        )
        .when(
            s.polling_rate_hz >= 4000 && !dev.connection.is_wired(),
            |d| {
                d.child(s_notice(
                    tr_pair(
                        lang,
                        "4K–8K không dây tiêu thụ pin nhanh hơn đáng kể so với 1K Hz.",
                        "4K–8K wireless consumes battery significantly faster than 1K Hz.",
                    ),
                    p,
                ))
            },
        );

        // Debounce (ATK / COMPX / BitMouse)
        let debounce_group: Option<AnyElement> = dev.supports_mouse_debounce().then(|| {
            let deb_chips: Vec<_> = [0u8, 1, 2, 4, 8, 15]
                .into_iter()
                .map(|ms| {
                    let did = dev.id.clone();
                    compact_segment(
                        ("v2-mdeb", ms as usize),
                        ms.to_string(),
                        s.debounce_ms == ms,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetDebounceMs {
                                device_id: did.clone(),
                                ms,
                            },
                            cx,
                        );
                    }))
                })
                .collect();
            inspector_group(
                vec![
                    mouse_section_head(
                        tr_pair(lang, "Độ trễ chống dội phím", "Debounce time"),
                        Some(HelpTopic::Debounce),
                        Some(format!("{} ms", s.debounce_ms)),
                        p,
                        cx,
                    )
                    .into_any_element(),
                    compact_track(p, deb_chips).into_any_element(),
                ],
                p,
                false,
            )
            .into_any_element()
        });

        // Sensor sampling mode + LOD
        let supports_max_fps = !matches!(
            dev.sensor,
            SensorKind::Paw3311 | SensorKind::Paw3315 | SensorKind::Paw3395Se | SensorKind::Paw3320
        );
        let max_fps_lbl = match dev.sensor {
            SensorKind::Paw3950
            | SensorKind::Paw3950Dm
            | SensorKind::Paw3950Ultra
            | SensorKind::Paw3955Master => tr_pair(lang, "Tối đa 20K", "Max 20K"),
            _ => tr_pair(lang, "Tối đa 13K", "Max 13K"),
        };
        let active_sm = s.sensor_mode.min(if supports_max_fps { 2 } else { 1 });
        let mut sm_items = vec![
            (0u8, tr_pair(lang, "Tiêu chuẩn", "Standard")),
            (1u8, tr_pair(lang, "Thi đấu", "Competitive")),
        ];
        if supports_max_fps {
            sm_items.push((2u8, max_fps_lbl));
        }
        let sensor_seg = s_seg_track(
            p,
            sm_items
                .into_iter()
                .map(|(m, lbl)| {
                    let did = dev.id.clone();
                    s_seg_item(("v2-sm", m as usize), lbl, active_sm == m, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.send(
                                DeviceCommand::SetSensorMode {
                                    device_id: did.clone(),
                                    mode: m,
                                },
                                cx,
                            );
                        },
                    ))
                })
                .collect(),
        );

        let lod_mode = dev.sensor.lod_mode();
        let lod_section: Option<AnyElement> = match lod_mode {
            LodMode::None => None,
            LodMode::ElevenStep => {
                let levels = lod_mode.ordered_levels();
                let active_lvl = if levels.iter().any(|&(l, _)| l == s.lod_level) {
                    s.lod_level
                } else {
                    4
                };
                let active_idx = levels
                    .iter()
                    .position(|&(l, _)| l == active_lvl)
                    .unwrap_or(3);
                let active_t = levels[active_idx].1;
                let notches: Vec<AnyElement> = levels
                    .iter()
                    .enumerate()
                    .map(|(i, &(lvl, _))| {
                        let did = dev.id.clone();
                        let sel = lvl == active_lvl;
                        let fill = i <= active_idx;
                        div()
                            .id(("v2-lod-n", lvl as usize))
                            .flex_1()
                            .h(px(22.0))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::SetLod {
                                        device_id: did.clone(),
                                        level: lvl,
                                    },
                                    cx,
                                );
                            }))
                            .child(
                                div()
                                    .w_full()
                                    .h(px(if sel { 9.0 } else { 6.0 }))
                                    .rounded_full()
                                    .bg(if sel {
                                        p.accent
                                    } else if fill {
                                        p.accent.alpha(0.45)
                                    } else {
                                        p.track
                                    }),
                            )
                            .into_any_element()
                    })
                    .collect();
                Some(
                    div()
                        .w_full()
                        .mt(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            mouse_section_head(
                                tr_pair(lang, "Độ cao nhấc chuột (LOD)", "Lift-off distance (LOD)"),
                                Some(HelpTopic::Lod),
                                None,
                                p,
                                cx,
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .child(rolling_tenths(
                                        "v2-lod",
                                        0,
                                        self.dpi_roll.lod_or(active_t),
                                        12.5,
                                        FontWeight::SEMIBOLD,
                                        p.sub,
                                    ))
                                    .child(
                                        s_label(" mm", 12.5, p.sub)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    ),
                            ),
                        )
                        .child(div().w_full().flex().gap(px(4.0)).children(notches))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .justify_between()
                                .child(s_label("0.7", 10.5, p.mut_text))
                                .child(s_label("1.0", 10.5, p.mut_text))
                                .child(s_label("1.4", 10.5, p.mut_text))
                                .child(s_label("1.7 mm", 10.5, p.mut_text)),
                        )
                        .into_any_element(),
                )
            }
            LodMode::TwoStep | LodMode::ThreeStep => {
                let levels = lod_mode.ordered_levels();
                let active_lvl = if levels.iter().any(|&(l, _)| l == s.lod_level) {
                    s.lod_level
                } else {
                    1
                };
                let seg = s_seg_track(
                    p,
                    levels
                        .iter()
                        .map(|&(lvl, tenths)| {
                            let did = dev.id.clone();
                            s_seg_item(
                                ("v2-lod-s", lvl as usize),
                                format!("{}.{} mm", tenths / 10, tenths % 10),
                                active_lvl == lvl,
                                p,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::SetLod {
                                            device_id: did.clone(),
                                            level: lvl,
                                        },
                                        cx,
                                    );
                                },
                            ))
                        })
                        .collect(),
                );
                Some(
                    div()
                        .w_full()
                        .mt(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(mouse_section_head(
                            tr_pair(lang, "Độ cao nhấc chuột (LOD)", "Lift-off distance (LOD)"),
                            Some(HelpTopic::Lod),
                            Some(s.lod_label_for(dev.sensor)),
                            p,
                            cx,
                        ))
                        .child(seg)
                        .into_any_element(),
                )
            }
        };

        let mut sensor_children = vec![
            mouse_section_head(
                tr_pair(lang, "Cảm biến", "Sensor"),
                None,
                Some(dev.sensor.label().to_string()),
                p,
                cx,
            )
            .into_any_element(),
        ];
        if dev.supports_mouse_sensor_mode() {
            sensor_children.push(sensor_seg.into_any_element());
        }
        if let Some(lod_el) = lod_section {
            sensor_children.push(lod_el);
        }
        let sensor_group = inspector_group(sensor_children, p, false);

        // Motion processing toggles — EACH with its own dedicated `?` explainer!
        type MotionToggle = Box<dyn Fn(&mut GearAppView, &mut Context<GearAppView>)>;
        let make_motion_row = |id: &'static str,
                               title: &'static str,
                               desc: &'static str,
                               topic: HelpTopic,
                               on: bool,
                               on_toggle: MotionToggle,
                               cx: &mut Context<GearAppView>|
         -> AnyElement {
            let help = s_help_btn(("v2-mhelp", topic as usize), p)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_help_explainer(topic, cx);
                }))
                .into_any_element();
            let toggle = s_toggle(id, on, true, p).on_click(cx.listener(move |this, _, _, cx| {
                on_toggle(this, cx);
            }));
            toggle_row(title, Some(desc.into()), Some(help), toggle, p).into_any_element()
        };

        let id_ms = dev.id.clone();
        let val_ms = s.motion_sync;
        let id_rp = dev.id.clone();
        let val_rp = s.ripple_control;
        let id_as = dev.id.clone();
        let val_as = s.angle_snapping;
        let id_lr = dev.id.clone();
        let val_lr = s.long_range_mode;

        let mut motion_rows: Vec<AnyElement> = vec![
            mouse_section_head(
                tr_pair(lang, "Xử lý chuyển động", "Motion processing"),
                None,
                None,
                p,
                cx,
            )
            .into_any_element(),
        ];
        if dev.supports_mouse_motion_sync() {
            motion_rows.push(make_motion_row(
                "v2-sw-ms",
                "Motion Sync",
                tr_pair(
                    lang,
                    "Đồng bộ tín hiệu cảm biến theo chu kỳ USB",
                    "Sync sensor reads to USB polling ticks",
                ),
                HelpTopic::Motion,
                val_ms,
                Box::new(move |this, cx| {
                    this.send(
                        DeviceCommand::SetMotionSync {
                            device_id: id_ms.clone(),
                            enabled: !val_ms,
                        },
                        cx,
                    );
                }),
                cx,
            ));
        }
        if dev.supports_mouse_ripple_control() {
            motion_rows.push(make_motion_row(
                "v2-sw-rp",
                tr_pair(lang, "Lọc rung (Ripple Control)", "Ripple Control"),
                tr_pair(
                    lang,
                    "Giảm rung li ti ở mức DPI rất cao",
                    "Smooth micro-jitter at high DPI",
                ),
                HelpTopic::Ripple,
                val_rp,
                Box::new(move |this, cx| {
                    this.send(
                        DeviceCommand::SetRippleControl {
                            device_id: id_rp.clone(),
                            enabled: !val_rp,
                        },
                        cx,
                    );
                }),
                cx,
            ));
        }
        motion_rows.push(make_motion_row(
            "v2-sw-as",
            tr_pair(lang, "Gióng thẳng (Angle Snapping)", "Angle Snapping"),
            tr_pair(
                lang,
                "Làm thẳng đường rê ngang/dọc khi vẽ",
                "Straighten horizontal/vertical sweeps",
            ),
            HelpTopic::Snap,
            val_as,
            Box::new(move |this, cx| {
                this.send(
                    DeviceCommand::SetAngleSnapping {
                        device_id: id_as.clone(),
                        enabled: !val_as,
                    },
                    cx,
                );
            }),
            cx,
        ));
        if dev.has_long_range {
            motion_rows.push(make_motion_row(
                "v2-sw-lr",
                tr_pair(lang, "Chế độ tầm xa", "Long Range Mode"),
                tr_pair(
                    lang,
                    "Tăng công suất sóng 2.4 GHz khi nhiều nhiễu",
                    "Boost 2.4 GHz radio stability",
                ),
                HelpTopic::Range,
                val_lr,
                Box::new(move |this, cx| {
                    this.send(
                        DeviceCommand::SetLongRange {
                            device_id: id_lr.clone(),
                            enabled: !val_lr,
                        },
                        cx,
                    );
                }),
                cx,
            ));
        }
        let motion_group = inspector_group(motion_rows, p, false);

        // Smart sleep
        let sleep_on = s.sleep_enabled;
        let sleep_secs = s.sleep_secs;
        let id_sleep_sw = dev.id.clone();
        let sleep_opts: [(u16, &str); 6] = [
            (30, "30s"),
            (60, "1m"),
            (120, "2m"),
            (180, "3m"),
            (300, "5m"),
            (1200, "20m"),
        ];
        let sleep_chips: Vec<_> = sleep_opts
            .into_iter()
            .map(|(sec, lbl)| {
                let did = dev.id.clone();
                compact_segment(
                    ("v2-msleep", sec as usize),
                    lbl,
                    sleep_on && sleep_secs == sec,
                    p,
                )
                .when(sleep_on, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetSleep {
                                device_id: did.clone(),
                                enabled: true,
                                secs: sec,
                            },
                            cx,
                        );
                    }))
                })
            })
            .collect();

        let sleep_group: Option<AnyElement> = dev.supports_mouse_sleep().then(|| {
            inspector_group(
                vec![
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            s_label(tr_pair(lang, "Ngủ thông minh", "Smart sleep"), 13.5, p.ink)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            s_toggle("v2-sw-sleep", sleep_on, true, p).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::SetSleep {
                                            device_id: id_sleep_sw.clone(),
                                            enabled: !sleep_on,
                                            secs: if sleep_secs >= 30 { sleep_secs } else { 180 },
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                        .into_any_element(),
                    compact_track(p, sleep_chips)
                        .when(!sleep_on, |d| d.opacity(0.45))
                        .into_any_element(),
                ],
                p,
                false,
            )
            .into_any_element()
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(polling_group)
            .children(debounce_group)
            .child(sensor_group)
            .child(motion_group)
            .children(sleep_group)
            .into_any_element()
    }
}
