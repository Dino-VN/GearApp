//! Mouse DPI sensitivity inspector: active stage readout/slider/stepper,
//! per-stage list with color swatches, and optional DPI indicator LED controls.

use gpui::{AnyElement, Context, FontWeight, MouseButton, Rgba, div, prelude::*, px};

use crate::app::GearAppView;
use crate::device::{DeviceCommand, DeviceState};
use crate::ui::kit::{
    StudioPalette, fmt_num, inspector_group, rolling_u32, s_btn, s_icon, s_label, s_seg_item,
    s_seg_track, s_slider_bar, s_toggle, stage_rgb, static_label, swatch_dot, tr_pair,
};
use crate::ui::state::{HelpTopic, TourTarget};

use super::mouse_section_head;

const DPI_STAGE_COLORS: [(u8, u8, u8); 8] = [
    (224, 90, 58),   // Coral Red
    (68, 129, 232),  // Blue
    (52, 179, 108),  // Emerald
    (232, 169, 44),  // Amber
    (168, 92, 232),  // Violet
    (36, 176, 189),  // Teal
    (235, 112, 165), // Rose
    (235, 240, 238), // Crisp White
];

fn dpi_log_ratio(dpi: u32, min_dpi: u32, max_dpi: u32) -> f32 {
    let lo = (min_dpi.max(50) as f32).ln();
    let hi = (max_dpi.max(min_dpi + 50) as f32).ln();
    let cur = (dpi.clamp(min_dpi, max_dpi).max(50) as f32).ln();
    ((cur - lo) / (hi - lo).max(0.001)).clamp(0.0, 1.0)
}

fn dpi_from_log_ratio(ratio: f32, min_dpi: u32, max_dpi: u32) -> u32 {
    let lo = (min_dpi.max(50) as f32).ln();
    let hi = (max_dpi.max(min_dpi + 50) as f32).ln();
    let raw = (lo + ratio.clamp(0.0, 1.0) * (hi - lo)).exp();
    let snapped = ((raw / 50.0).round() as u32) * 50;
    snapped.clamp(min_dpi, max_dpi)
}

impl GearAppView {
    pub(crate) fn v2_mouse_dpi_inspector(
        &self,
        wide: bool,
        dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let active_idx = s.active_dpi_index;
        let cur_dpi = s.active_dpi();
        let min_dpi = dev.sensor.min_dpi();
        let max_dpi = dev.sensor.max_dpi();
        let stage_count = s.active_stage_count();

        let id_dec = dev.id.clone();
        let id_inc = dev.id.clone();
        let id_slider = dev.id.clone();
        let id_move = dev.id.clone();
        let bounds_down = self.studio.v2_dpi_bounds.clone();
        let bounds_move = self.studio.v2_dpi_bounds.clone();
        let bounds_bar = self.studio.v2_dpi_bounds.clone();

        let dpi_text = self
            .dpi_edit_text
            .clone()
            .unwrap_or_else(|| cur_dpi.to_string());
        let editing = self.dpi_edit_text.is_some();

        let ratio = dpi_log_ratio(cur_dpi, min_dpi, max_dpi);
        let dpi_slider = s_slider_bar(
            "v2-dpi-slider",
            ratio,
            self.studio.v2_dpi_dragging && self.studio.slider_moved,
            p,
            bounds_bar,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                this.studio.v2_dpi_dragging = true;
                this.studio.slider_moved = false;
                if let Some(b) = *bounds_down.borrow() {
                    let w = f32::from(b.size.width).max(1.0);
                    let r = (f32::from(ev.position.x - b.origin.x) / w).clamp(0.0, 1.0);
                    let next = dpi_from_log_ratio(r, min_dpi, max_dpi);
                    this.dpi_edit_text = None;
                    this.send(
                        DeviceCommand::SetStageDpi {
                            device_id: id_slider.clone(),
                            stage_index: active_idx,
                            dpi: next,
                        },
                        cx,
                    );
                }
                cx.stop_propagation();
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
            if !this.studio.v2_dpi_dragging {
                return;
            }
            this.studio.slider_moved = true;
            if let Some(b) = *bounds_move.borrow() {
                let w = f32::from(b.size.width).max(1.0);
                let r = (f32::from(ev.position.x - b.origin.x) / w).clamp(0.0, 1.0);
                let next = dpi_from_log_ratio(r, min_dpi, max_dpi);
                this.send(
                    DeviceCommand::SetStageDpi {
                        device_id: id_move.clone(),
                        stage_index: active_idx,
                        dpi: next,
                    },
                    cx,
                );
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.studio.v2_dpi_dragging = false;
                cx.notify();
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.studio.v2_dpi_dragging = false;
                cx.notify();
            }),
        );

        let mut tick_vals = vec![min_dpi, 200, 800, 3200, 12800, max_dpi];
        tick_vals.sort_unstable();
        tick_vals.dedup();
        let ticks = tick_vals
            .into_iter()
            .filter(|&value| value >= min_dpi && value <= max_dpi)
            .filter(|&value| {
                value == min_dpi
                    || value == max_dpi
                    || (dpi_log_ratio(value, min_dpi, max_dpi) > 0.12
                        && dpi_log_ratio(value, min_dpi, max_dpi) < 0.87)
            })
            .map(|value| {
                let ratio = dpi_log_ratio(value, min_dpi, max_dpi);
                let label = if value >= 10_000 {
                    format!("{}K", value as f32 / 1000.0)
                } else {
                    value.to_string()
                };
                div()
                    .absolute()
                    .left(gpui::relative(ratio))
                    .ml(px(-20.0))
                    .w(px(40.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.0))
                    .child(div().w(px(1.0)).h(px(5.0)).bg(p.tick))
                    .child(s_label(label, 12.0, p.mut_text))
            });
        let max_label = if lang == "vi" {
            fmt_num(max_dpi).replace(',', ".")
        } else {
            fmt_num(max_dpi)
        };

        let active_group = inspector_group(
            vec![
                mouse_section_head(
                    format!("{} {}", tr_pair(lang, "Mức", "Stage"), active_idx + 1),
                    Some(HelpTopic::Dpi),
                    Some(format!("{min_dpi} – {max_label} DPI")),
                    p,
                    cx,
                )
                .into_any_element(),
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(5.0))
                    .gap(px(10.0))
                    .child(
                        s_btn("v2-dpi-dec", "−", p)
                            .w(px(36.0))
                            .h(px(36.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = cur_dpi.saturating_sub(50).clamp(min_dpi, max_dpi);
                                this.dpi_edit_text = None;
                                this.send(
                                    DeviceCommand::SetStageDpi {
                                        device_id: id_dec.clone(),
                                        stage_index: active_idx,
                                        dpi: next,
                                    },
                                    cx,
                                );
                            })),
                    )
                    .child(
                        div()
                            .id("v2-dpi-input")
                            .flex_1()
                            .h(px(if wide { 62.0 } else { 43.0 }))
                            .rounded(px(9.0))
                            .bg(if editing { p.surface } else { Rgba::default() })
                            .border_1()
                            .border_color(if editing { p.accent } else { Rgba::default() })
                            .cursor_text()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                                this.dpi_edit_text = Some(cur_dpi.to_string());
                                this.dpi_edit_fresh = true;
                                cx.notify();
                            }))
                            .child(if editing {
                                static_label(dpi_text, if wide { 51.0 } else { 36.0 }, p.ink)
                                    .font_weight(FontWeight(650.0))
                            } else {
                                rolling_u32(
                                    "v2-active-dpi",
                                    active_idx,
                                    self.dpi_roll.active_or(cur_dpi),
                                    if wide { 51.0 } else { 36.0 },
                                    FontWeight(650.0),
                                    p.ink,
                                )
                            }),
                    )
                    .child(
                        s_btn("v2-dpi-inc", "+", p)
                            .w(px(36.0))
                            .h(px(36.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = (cur_dpi + 50).clamp(min_dpi, max_dpi);
                                this.dpi_edit_text = None;
                                this.send(
                                    DeviceCommand::SetStageDpi {
                                        device_id: id_inc.clone(),
                                        stage_index: active_idx,
                                        dpi: next,
                                    },
                                    cx,
                                );
                            })),
                    )
                    .into_any_element(),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(dpi_slider)
                    .child(div().relative().mx(px(8.0)).h(px(23.0)).children(ticks))
                    .into_any_element(),
            ],
            p,
            true,
        );

        // Stage list
        let supports_stage_colors = dev.supports_mouse_stage_colors();
        let mut stage_rows: Vec<AnyElement> = Vec::new();
        for (i, st) in s.dpi_stages.iter().take(stage_count).enumerate() {
            let active = i == active_idx;
            let did = dev.id.clone();
            let col = stage_rgb(st.color);
            let show_palette = supports_stage_colors && self.studio.color_picker_stage == Some(i);

            let row = div()
                .id(("v2-dpi-stage", i))
                .w_full()
                .h(px(if wide { 50.0 } else { 36.0 }))
                .px(px(10.0))
                .rounded(px(9.0))
                .cursor_pointer()
                .bg(if active { p.pale } else { Rgba::default() })
                .border_1()
                .border_color(if active {
                    p.active_edge
                } else {
                    Rgba::default()
                })
                .when(!active, move |d| d.hover(move |s| s.bg(p.soft)))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.commit_dpi_edit(cx);
                    this.send(
                        DeviceCommand::SetActiveDpiStage {
                            device_id: did.clone(),
                            stage_index: i,
                        },
                        cx,
                    );
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.0))
                        .child(
                            div()
                                .id(("v2-stage-dot", i))
                                .size(px(16.0))
                                .rounded_full()
                                .bg(col)
                                .border_1()
                                .border_color(p.ctrl_edge)
                                .when(supports_stage_colors, |d| {
                                    d.cursor_pointer()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.studio.color_picker_stage =
                                                if this.studio.color_picker_stage == Some(i) {
                                                    None
                                                } else {
                                                    Some(i)
                                                };
                                            cx.notify();
                                        }))
                                }),
                        )
                        .child(
                            s_label(
                                format!("{} {}", tr_pair(lang, "Mức", "Stage"), i + 1),
                                if wide { 16.0 } else { 13.5 },
                                if active { p.deep } else { p.mut_text },
                            )
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(rolling_u32(
                                    "v2-stage-dpi",
                                    i,
                                    self.dpi_roll.stage_or(i, st.x),
                                    if wide { 16.0 } else { 13.5 },
                                    FontWeight::SEMIBOLD,
                                    if active { p.deep } else { p.ink },
                                ))
                                .child(
                                    s_label(
                                        " DPI",
                                        if wide { 16.0 } else { 13.5 },
                                        if active { p.deep } else { p.ink },
                                    )
                                    .font_weight(FontWeight::SEMIBOLD),
                                ),
                        )
                        .child(if active {
                            s_icon("icons/check.svg", 14.0, p.deep).into_any_element()
                        } else {
                            div().w(px(14.0)).into_any_element()
                        }),
                );

            stage_rows.push(row.into_any_element());

            if show_palette {
                let dots: Vec<AnyElement> = DPI_STAGE_COLORS
                    .iter()
                    .enumerate()
                    .map(|(ci, &rgb_t)| {
                        let cid_dev = dev.id.clone();
                        let sel = st.color == rgb_t;
                        let c = stage_rgb(rgb_t);
                        swatch_dot(
                            ("v2-stage-col", i * 16 + ci),
                            c,
                            22.0,
                            14.0,
                            sel,
                            p.accent,
                            p,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.studio.color_picker_stage = None;
                            this.send(
                                DeviceCommand::SetStageColor {
                                    device_id: cid_dev.clone(),
                                    stage_index: i,
                                    color: rgb_t,
                                },
                                cx,
                            );
                        }))
                        .into_any_element()
                    })
                    .collect();
                stage_rows.push(
                    div()
                        .w_full()
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(p.soft)
                        .flex()
                        .items_center()
                        .justify_between()
                        .children(dots)
                        .into_any_element(),
                );
            }
        }

        let stages_group = inspector_group(
            vec![
                mouse_section_head(
                    tr_pair(lang, "Các mức DPI", "DPI stages"),
                    None,
                    Some(format!("{stage_count}")),
                    p,
                    cx,
                )
                .into_any_element(),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(stage_rows)
                    .into_any_element(),
            ],
            p,
            false,
        );

        // Optional DPI indicator LED controls (e.g. ATK Z1 Pro / mice with DPI LED)
        let dpi_led_group =
            dev.has_dpi_led.then(|| {
                let led_on = s.dpi_led_enabled;
                let cur_mode = if s.dpi_led_mode == 2 { 2 } else { 1 };
                let cur_bright = s.dpi_led_brightness.min(2);
                let cur_speed = s.dpi_led_speed.min(2);
                let id_t = dev.id.clone();

                let mode_seg = s_seg_track(
                    p,
                    [
                        (1u8, tr_pair(lang, "Sáng tĩnh", "Static")),
                        (2u8, tr_pair(lang, "Nhịp thở", "Breathing")),
                    ]
                    .into_iter()
                    .map(|(m, lbl)| {
                        let did = dev.id.clone();
                        s_seg_item(("v2-led-mode", m as usize), lbl, cur_mode == m, p).when(
                            led_on,
                            |d| {
                                d.on_click(cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::SetDpiLed {
                                            device_id: did.clone(),
                                            enabled: true,
                                            mode: m,
                                            brightness: cur_bright,
                                            speed: cur_speed,
                                        },
                                        cx,
                                    );
                                }))
                            },
                        )
                    })
                    .collect(),
                );

                let sub_seg =
                    if cur_mode == 1 {
                        s_seg_track(
                            p,
                            [
                                (0u8, tr_pair(lang, "Thấp", "Low")),
                                (1u8, tr_pair(lang, "Vừa", "Medium")),
                                (2u8, tr_pair(lang, "Cao", "High")),
                            ]
                            .into_iter()
                            .map(|(lv, lbl)| {
                                let did = dev.id.clone();
                                s_seg_item(("v2-led-br", lv as usize), lbl, cur_bright == lv, p)
                                    .when(led_on, |d| {
                                        d.on_click(cx.listener(move |this, _, _, cx| {
                                            this.send(
                                                DeviceCommand::SetDpiLed {
                                                    device_id: did.clone(),
                                                    enabled: true,
                                                    mode: cur_mode,
                                                    brightness: lv,
                                                    speed: cur_speed,
                                                },
                                                cx,
                                            );
                                        }))
                                    })
                            })
                            .collect(),
                        )
                    } else {
                        s_seg_track(
                            p,
                            [
                                (0u8, tr_pair(lang, "Chậm", "Slow")),
                                (1u8, tr_pair(lang, "Vừa", "Medium")),
                                (2u8, tr_pair(lang, "Nhanh", "Fast")),
                            ]
                            .into_iter()
                            .map(|(sp, lbl)| {
                                let did = dev.id.clone();
                                s_seg_item(("v2-led-sp", sp as usize), lbl, cur_speed == sp, p)
                                    .when(led_on, |d| {
                                        d.on_click(cx.listener(move |this, _, _, cx| {
                                            this.send(
                                                DeviceCommand::SetDpiLed {
                                                    device_id: did.clone(),
                                                    enabled: true,
                                                    mode: cur_mode,
                                                    brightness: cur_bright,
                                                    speed: sp,
                                                },
                                                cx,
                                            );
                                        }))
                                    })
                            })
                            .collect(),
                        )
                    };

                inspector_group(
                    vec![
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                s_label(
                                    tr_pair(lang, "Đèn báo DPI", "DPI indicator LED"),
                                    13.5,
                                    p.ink,
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(s_toggle("v2-dpi-led-sw", led_on, true, p).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::SetDpiLed {
                                            device_id: id_t.clone(),
                                            enabled: !led_on,
                                            mode: cur_mode,
                                            brightness: cur_bright,
                                            speed: cur_speed,
                                        },
                                        cx,
                                    );
                                }),
                            ))
                            .into_any_element(),
                        div()
                            .w_full()
                            .when(!led_on, |d| d.opacity(0.45))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(mode_seg)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .child(s_label(
                                        if cur_mode == 1 {
                                            tr_pair(lang, "Độ sáng đèn", "LED brightness")
                                        } else {
                                            tr_pair(lang, "Tốc độ nhịp thở", "Breathing speed")
                                        },
                                        12.0,
                                        p.mut_text,
                                    ))
                                    .child(sub_seg),
                            )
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
            .child(active_group.children(self.studio.marker(TourTarget::Dpi)))
            .child(stages_group)
            .children(dpi_led_group)
            .into_any_element()
    }
}
