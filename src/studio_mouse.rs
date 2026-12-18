//! Adaptive Pro-App Studio — Mouse Stage (real 3D rotatable model + 2D fallback)
//! and 4 contextual inspectors: DPI Sensitivity, Performance, Button Remap, Switch Tester.

use super::*;
use crate::studio_state::TourTarget;
use crate::studio_state::{ConfirmAction, HelpTopic, StudioDialog, StudioTool};
use crate::studio_theme::{
    StudioPalette, StudioStyle, compact_segment, compact_track, s_btn, s_btn_danger, s_help_btn,
    s_icon, s_label, s_notice, s_option, s_seg_item, s_seg_track, s_slider_bar, s_toggle, tr_pair,
};
fn dpi_digits(
    tag: &'static str,
    index: usize,
    roll: NumberRoll,
    size: f32,
    weight: FontWeight,
    color: Rgba,
) -> Div {
    rolling_str(
        tag,
        index,
        &roll.from.to_string(),
        &roll.to.to_string(),
        roll.epoch,
        if roll.to > roll.from { 1. } else { -1. },
        size,
        weight,
        color,
    )
}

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

fn v2_section_head(
    title: impl Into<SharedString>,
    topic: Option<HelpTopic>,
    right_text: Option<String>,
    p: StudioPalette,
    _id_salt: &'static str,
    cx: &mut Context<GearAppView>,
) -> Div {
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
                .gap(px(5.0))
                .child(s_label(title, 13.5, p.ink).font_weight(FontWeight::SEMIBOLD))
                .when_some(topic, |d, t| {
                    d.child(s_help_btn(("v2-help", t as usize), p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.open_help_explainer(t, cx);
                        },
                    )))
                }),
        )
        .when_some(right_text, |d, txt| {
            d.child(s_label(txt, 12.5, p.sub).font_weight(FontWeight::SEMIBOLD))
        })
}

fn v2_group_box(children: Vec<AnyElement>, p: StudioPalette, first: bool) -> Div {
    div()
        .w_full()
        .py(px(16.0))
        .when(!first, |d| d.border_t_1().border_color(p.edge))
        .flex()
        .flex_col()
        .gap(px(11.0))
        .children(children)
}

impl GearAppView {
    pub(super) fn v2_mouse_stage(
        &self,
        window: &Window,
        snap: &Snapshot,
        dev: &DeviceState,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let s = &dev.settings;
        let disp_name = display_name(dev);
        let variants = mouse_images::color_variants(&disp_name);
        let selected_color = snap.settings.mouse_colors.get(&dev.id).map(String::as_str);
        let active_color_id = selected_color
            .filter(|cid| variants.iter().any(|v| v.id == *cid))
            .or_else(|| variants.first().map(|v| v.id));
        let active_swatch_hex = active_color_id
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first())
            .map(|v| v.swatch)
            .unwrap_or(mouse_images::x1::BLACK);

        let mesh_3d = if snap.settings.show_3d_models {
            snap.mouse_models.get(&dev.id).cloned()
        } else {
            None
        };
        let image_2d = snap.mouse_images.get(&dev.id).cloned();

        let vh = f32::from(window.viewport_size().height);
        let model_sz = if wide {
            (vh - 440.0).clamp(250.0, 500.0)
        } else {
            (vh - 332.0).clamp(245.0, 460.0)
        };

        let selected_part = if self.studio.tool == StudioTool::Map {
            match self.selected_button_slot {
                ButtonSlot::Left => Some(mouse_3d::PART_LEFT_CLICK),
                ButtonSlot::Right => Some(mouse_3d::PART_RIGHT_CLICK),
                ButtonSlot::Middle => Some(mouse_3d::PART_SCROLL_WHEEL),
                ButtonSlot::Back => Some(mouse_3d::PART_SIDE_BACK),
                ButtonSlot::Forward => Some(mouse_3d::PART_SIDE_FORWARD),
                ButtonSlot::Dpi => None,
            }
        } else {
            None
        };

        let has_3d = mesh_3d.is_some();
        let visual: AnyElement = if let Some(mesh) = mesh_3d {
            // Keep real interactive 3D mouse model; enable click-to-select button on the 3D body!
            self.mouse_3d_viewport(
                "v2-mouse-3d",
                &mesh,
                active_swatch_hex,
                model_sz,
                true,
                selected_part,
                cx,
            )
        } else {
            let led = stage_led(dev);
            let led_lit = dev.online && dev.has_dpi_led && s.dpi_led_enabled;
            let led_breathing = s.dpi_led_mode == 2;
            let scale = if wide { 1.38 } else { 1.12 };
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(mouse_visual(
                    scale,
                    &MouseLook {
                        led,
                        lit: led_lit,
                        breathing: led_breathing,
                        image: image_2d,
                    },
                ))
                .into_any_element()
        };

        // Camera presets (3/4, Top, Side) when 3D is active
        let cam_presets: Option<AnyElement> = has_3d.then(|| {
            let presets = [
                (
                    tr_pair(lang, "Góc 3/4", "3/4 View"),
                    mouse_3d::THREE_QUARTER,
                ),
                (tr_pair(lang, "Mặt trên", "Top"), mouse_3d::TOP),
                (tr_pair(lang, "Cạnh hông", "Side"), mouse_3d::SIDE),
            ];
            let items: Vec<_> = presets
                .into_iter()
                .enumerate()
                .map(|(ix, (lbl, (yaw, pitch)))| {
                    let dyaw = ((self.orbit_yaw - yaw + std::f32::consts::PI)
                        .rem_euclid(std::f32::consts::TAU)
                        - std::f32::consts::PI)
                        .abs();
                    let active = dyaw < 0.22 && (self.orbit_pitch - pitch).abs() < 0.22;
                    s_seg_item(("v2-cam-preset", ix), lbl, active, p)
                        .style(|d| d.flex_none().px(px(8.0)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.orbit_yaw = yaw;
                            this.orbit_pitch = pitch;
                            this.orbit_dragging = None;
                            this.studio.mouse_view_preset = Some(ix);
                            cx.notify();
                        }))
                })
                .collect();
            div()
                .p(px(3.0))
                .rounded(px(9.0))
                .bg(p.view_bg)
                .flex()
                .items_center()
                .gap(px(3.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(studio_theme::choice_row(p, items, 3.0, false))
                .into_any_element()
        });

        // Colorway swatch selector
        let color_swatches: Option<AnyElement> = (variants.len() > 1).then(|| {
            let dots: Vec<AnyElement> = variants
                .iter()
                .enumerate()
                .map(|(ix, v)| {
                    let active = active_color_id == Some(v.id);
                    let dev_id = dev.id.clone();
                    let model_name = disp_name.clone();
                    let cid = v.id.to_string();
                    div()
                        .id(("v2-mcol", ix))
                        .size(px(if wide { 33.0 } else { 28.0 }))
                        .rounded_full()
                        .cursor_pointer()
                        .border_2()
                        .border_color(if active { p.ink } else { Rgba::default() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = dev_id.clone();
                            let mn = model_name.clone();
                            let c = cid.clone();
                            this.core.update(cx, |core, cx| {
                                core.set_mouse_color(id, mn, c, cx);
                            });
                        }))
                        .child(
                            div()
                                .size(px(if wide { 25.0 } else { 20.0 }))
                                .rounded_full()
                                .bg(rgb(v.swatch))
                                .border_1()
                                .border_color(p.ctrl_edge),
                        )
                        .into_any_element()
                })
                .collect();
            div()
                .flex()
                .items_center()
                .children(dots)
                .into_any_element()
        });

        let hint = if has_3d {
            tr_pair(
                lang,
                "Kéo để xoay 360° · Nhấp đúp để đặt lại · Chọn nút để gán",
                "Drag to rotate · Double-click to reset · Select a button to assign",
            )
        } else if snap.settings.show_3d_models {
            tr_pair(lang, "Xem trước 2D", "2D preview")
        } else {
            tr_pair(
                lang,
                "Mô hình 3D đang tắt trong Cài đặt · Đang hiển thị xem trước 2D",
                "3D model disabled in Settings · Showing 2D preview",
            )
        };

        let gap = if wide { 24.0 } else { 14.0 };
        div()
            .relative()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .items_center()
            .pb(px(gap))
            .gap(px(gap))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(visual)
                    .children(self.studio.marker(TourTarget::Preview)),
            )
            .child(
                s_label(
                    hint,
                    if wide { 14.0 } else { 12.0 },
                    if p.dark { p.sub } else { p.mut_text },
                )
                .text_center()
                .flex_none(),
            )
            .when(cam_presets.is_some() || color_swatches.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .gap(px(if wide { 25.0 } else { 10.0 }))
                        .children(cam_presets)
                        .children(color_swatches),
                )
            })
            .into_any_element()
    }

    pub(super) fn v2_mouse_dpi_inspector(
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

        let ticks = [min_dpi, 200, 800, 3200, 12800, max_dpi]
            .into_iter()
            .filter(|&value| value == max_dpi || dpi_log_ratio(value, min_dpi, max_dpi) < 0.87)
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

        let active_group = v2_group_box(
            vec![
                v2_section_head(
                    format!("{} {}", tr_pair(lang, "Mức", "Stage"), active_idx + 1),
                    Some(HelpTopic::Dpi),
                    Some(format!("{min_dpi} – {max_label} DPI")),
                    p,
                    "dpi",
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
                                studio_theme::static_label(
                                    dpi_text,
                                    if wide { 51.0 } else { 36.0 },
                                    p.ink,
                                )
                                .font_weight(FontWeight(650.0))
                            } else {
                                dpi_digits(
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
        let mut stage_rows: Vec<AnyElement> = Vec::new();
        for (i, st) in s.dpi_stages.iter().take(stage_count).enumerate() {
            let active = i == active_idx;
            let did = dev.id.clone();
            let col = stage_rgb(st.color);
            let show_palette = self.studio.color_picker_stage == Some(i);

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
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.studio.color_picker_stage =
                                        if this.studio.color_picker_stage == Some(i) {
                                            None
                                        } else {
                                            Some(i)
                                        };
                                    cx.notify();
                                })),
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
                                .child(dpi_digits(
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
                        div()
                            .id(("v2-stage-col", i * 16 + ci))
                            .size(px(22.0))
                            .rounded_full()
                            .cursor_pointer()
                            .border_2()
                            .border_color(if sel { p.accent } else { Rgba::default() })
                            .flex()
                            .items_center()
                            .justify_center()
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
                            .child(
                                div()
                                    .size(px(14.0))
                                    .rounded_full()
                                    .bg(c)
                                    .border_1()
                                    .border_color(p.ctrl_edge),
                            )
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

        let stages_group = v2_group_box(
            vec![
                v2_section_head(
                    tr_pair(lang, "Các mức DPI", "DPI stages"),
                    None,
                    Some(format!("{stage_count}")),
                    p,
                    "dpi-stages",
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

                v2_group_box(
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

    pub(super) fn v2_mouse_perf_inspector(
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
        let bat_note = dev.battery_life_estimate().map(|est| {
            if !dev.connection.is_wired()
                && let Some(rem) = dev.remaining_battery_estimate()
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

        let polling_group = v2_group_box(
            vec![
                v2_section_head(
                    tr_pair(lang, "Tần số gửi tín hiệu", "Polling rate"),
                    Some(HelpTopic::Hz),
                    Some(format!("{} Hz", fmt_num(s.polling_rate_hz))),
                    p,
                    "mhz",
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

        // Debounce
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
        let debounce_group = v2_group_box(
            vec![
                v2_section_head(
                    tr_pair(lang, "Độ trễ chống dội phím", "Debounce time"),
                    Some(HelpTopic::Debounce),
                    Some(format!("{} ms", s.debounce_ms)),
                    p,
                    "debounce",
                    cx,
                )
                .into_any_element(),
                compact_track(p, deb_chips).into_any_element(),
            ],
            p,
            false,
        );

        // Sensor sampling mode + LOD
        let supports_max_fps = !matches!(
            dev.sensor,
            models::SensorKind::Paw3311
                | models::SensorKind::Paw3315
                | models::SensorKind::Paw3395Se
                | models::SensorKind::Paw3320
        );
        let max_fps_lbl = match dev.sensor {
            models::SensorKind::Paw3950
            | models::SensorKind::Paw3950Dm
            | models::SensorKind::Paw3950Ultra
            | models::SensorKind::Paw3955Master => tr_pair(lang, "Tối đa 20K", "Max 20K"),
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
            models::LodMode::None => None,
            models::LodMode::ElevenStep => {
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
                            v2_section_head(
                                tr_pair(lang, "Độ cao nhấc chuột (LOD)", "Lift-off distance (LOD)"),
                                Some(HelpTopic::Lod),
                                None,
                                p,
                                "lod",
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
            models::LodMode::TwoStep | models::LodMode::ThreeStep => {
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
                        .child(v2_section_head(
                            tr_pair(lang, "Độ cao nhấc chuột (LOD)", "Lift-off distance (LOD)"),
                            Some(HelpTopic::Lod),
                            Some(s.lod_label_for(dev.sensor)),
                            p,
                            "lod2",
                            cx,
                        ))
                        .child(seg)
                        .into_any_element(),
                )
            }
        };

        let mut sensor_children = vec![
            v2_section_head(
                tr_pair(lang, "Cảm biến", "Sensor"),
                None,
                Some(dev.sensor.label().to_string()),
                p,
                "sensor",
                cx,
            )
            .into_any_element(),
            sensor_seg.into_any_element(),
        ];
        if let Some(lod_el) = lod_section {
            sensor_children.push(lod_el);
        }
        let sensor_group = v2_group_box(sensor_children, p, false);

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
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(s_label(title, 13.0, p.ink).font_weight(FontWeight::MEDIUM))
                                .child(s_help_btn(("v2-mhelp", topic as usize), p).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.open_help_explainer(topic, cx);
                                    }),
                                )),
                        )
                        .child(s_label(desc, 11.5, p.mut_text)),
                )
                .child(
                    s_toggle(id, on, true, p).on_click(cx.listener(move |this, _, _, cx| {
                        on_toggle(this, cx);
                    })),
                )
                .into_any_element()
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
            v2_section_head(
                tr_pair(lang, "Xử lý chuyển động", "Motion processing"),
                None,
                None,
                p,
                "motion-sec",
                cx,
            )
            .into_any_element(),
            make_motion_row(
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
            ),
            make_motion_row(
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
            ),
            make_motion_row(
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
            ),
        ];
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
        let motion_group = v2_group_box(motion_rows, p, false);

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

        let sleep_group = v2_group_box(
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
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(polling_group)
            .child(debounce_group)
            .child(sensor_group)
            .child(motion_group)
            .child(sleep_group)
            .into_any_element()
    }

    pub(super) fn v2_mouse_map_inspector(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let sel_slot = self.selected_button_slot;
        let cur_bind = s.button_bindings[sel_slot.index()];
        let is_recording = self.recording_key_slot == Some(sel_slot);

        let slot_rows: Vec<AnyElement> = ButtonSlot::ALL
            .into_iter()
            .map(|slot| {
                let active = slot == sel_slot;
                let bound = s.button_bindings[slot.index()];
                let is_def = bound == slot.default_binding();
                div()
                    .id(("v2-mb-slot", slot.index()))
                    .w_full()
                    .h(px(36.0))
                    .px(px(11.0))
                    .rounded(px(9.0))
                    .cursor_pointer()
                    .bg(if active { p.pale } else { p.surface })
                    .border_1()
                    .border_color(if active { p.active_edge } else { p.edge })
                    .when(!active, move |d| d.hover(move |s| s.bg(p.soft)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_button_slot = slot;
                        this.recording_key_slot = None;
                        cx.notify();
                    }))
                    .child(
                        s_label(
                            button_slot_label(slot, lang),
                            12.5,
                            if active { p.deep } else { p.ink },
                        )
                        .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        s_label(
                            button_binding_label(bound, lang),
                            12.0,
                            if !is_def { p.deep } else { p.mut_text },
                        )
                        .font_weight(if !is_def {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .truncate(),
                    )
                    .into_any_element()
            })
            .collect();

        let slots_group = v2_group_box(
            vec![
                v2_section_head(
                    tr_pair(lang, "Chọn nút trên chuột", "Select mouse button"),
                    None,
                    None,
                    p,
                    "m-slots",
                    cx,
                )
                .into_any_element(),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .children(slot_rows)
                    .into_any_element(),
            ],
            p,
            true,
        );

        let cat_labels = [
            tr_pair(lang, "Chuột", "Mouse"),
            tr_pair(lang, "DPI & Hồ sơ", "DPI & Profile"),
            tr_pair(lang, "Media", "Media"),
            tr_pair(lang, "Phím", "Keys"),
        ];
        let active_cat = self.remap_category.min(3);
        let cat_seg = s_seg_track(
            p,
            cat_labels
                .into_iter()
                .enumerate()
                .map(|(ix, lbl)| {
                    s_seg_item(("v2-mb-cat", ix), lbl, active_cat == ix, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.remap_category = ix;
                            this.recording_key_slot = None;
                            cx.notify();
                        },
                    ))
                })
                .collect(),
        );

        let supports_polling = dev.supports_polling_rate_bind();
        let options: Vec<(ButtonBinding, bool)> = match active_cat {
            0 => vec![
                (ButtonBinding::LeftClick, true),
                (ButtonBinding::RightClick, true),
                (ButtonBinding::MiddleClick, true),
                (ButtonBinding::SideBack, true),
                (ButtonBinding::SideForward, true),
                (ButtonBinding::DoubleClick, true),
                (ButtonBinding::ScrollUp, true),
                (ButtonBinding::ScrollDown, true),
                (ButtonBinding::Disabled, true),
            ],
            1 => vec![
                (ButtonBinding::DpiCycle, true),
                (ButtonBinding::DpiUp, true),
                (ButtonBinding::DpiDown, true),
                (ButtonBinding::PollingRateCycle, supports_polling),
                (ButtonBinding::ProfileCycle, true),
            ],
            2 => vec![
                (ButtonBinding::PlayPause, true),
                (ButtonBinding::NextTrack, true),
                (ButtonBinding::PrevTrack, true),
                (ButtonBinding::VolumeUp, true),
                (ButtonBinding::VolumeDown, true),
                (ButtonBinding::Mute, true),
            ],
            _ => vec![
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x28,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x29,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x2C,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x2A,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x01,
                        keycode: 0x06,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x01,
                        keycode: 0x19,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x04,
                        keycode: 0x2B,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x08,
                        keycode: 0x07,
                    },
                    true,
                ),
            ],
        };

        let mut opt_rows: Vec<AnyElement> = Vec::new();
        for (rix, chunk) in options.chunks(2).enumerate() {
            let mut row = div().w_full().flex().gap(px(6.0));
            for (cix, &(binding, enabled)) in chunk.iter().enumerate() {
                let did = dev.id.clone();
                let active = cur_bind == binding;
                row = row.child(
                    s_option(
                        ("v2-mb-opt", active_cat * 32 + rix * 2 + cix),
                        button_binding_label(binding, lang),
                        active,
                        p,
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .when(!enabled, |d| d.opacity(0.4).cursor_not_allowed())
                    .when(enabled, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.request_button_binding(did.clone(), sel_slot, binding, cx);
                        }))
                    }),
                );
            }
            if chunk.len() == 1 {
                row = row.child(div().flex_1());
            }
            opt_rows.push(row.into_any_element());
        }

        let mut assign_children: Vec<AnyElement> = vec![
            v2_section_head(
                format!(
                    "{} {}",
                    tr_pair(lang, "Gán cho", "Assign to"),
                    button_slot_label(sel_slot, lang)
                ),
                None,
                None,
                p,
                "m-assign",
                cx,
            )
            .into_any_element(),
            cat_seg.into_any_element(),
        ];
        if active_cat == 3 {
            assign_children.push(
                div()
                    .id("v2-mb-record")
                    .w_full()
                    .h(px(36.0))
                    .px(px(12.0))
                    .rounded(px(9.0))
                    .cursor_pointer()
                    .bg(if is_recording { p.pale } else { p.surface })
                    .border_1()
                    .border_color(if is_recording { p.accent } else { p.ctrl_edge })
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.recording_key_slot = if is_recording { None } else { Some(sel_slot) };
                        cx.notify();
                    }))
                    .child(
                        s_label(
                            if is_recording {
                                tr_pair(
                                    lang,
                                    "Đang chờ nhấn phím hoặc tổ hợp… (Esc để hủy)",
                                    "Press any key or shortcut… (Esc to cancel)",
                                )
                            } else {
                                tr_pair(
                                    lang,
                                    "Ghi phím hoặc tổ hợp bất kỳ",
                                    "Record key or shortcut",
                                )
                            },
                            12.5,
                            if is_recording { p.deep } else { p.ink },
                        )
                        .font_weight(FontWeight::MEDIUM),
                    )
                    .into_any_element(),
            );
        }
        assign_children.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(opt_rows)
                .into_any_element(),
        );

        let assign_group = v2_group_box(assign_children, p, false);

        let reset_did = dev.id.clone();
        let reset_title = tr_pair(
            lang,
            "Đặt lại tất cả nút chuột?",
            "Reset all mouse buttons?",
        )
        .to_string();
        let reset_body = tr_pair(
            lang,
            "Toàn bộ 6 nút chuột của hồ sơ hiện tại sẽ trở về chức năng gốc.",
            "All 6 buttons on the current profile will return to factory defaults.",
        )
        .to_string();
        let reset_lbl = tr_pair(lang, "Đặt lại", "Reset").to_string();
        let reset_group = v2_group_box(
            vec![
                s_btn_danger(
                    "v2-mb-reset-all",
                    tr_pair(
                        lang,
                        "Đặt lại mặc định tất cả nút",
                        "Reset all buttons to default",
                    ),
                    p,
                )
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.studio.dialog = StudioDialog::Confirm {
                        title: reset_title.clone(),
                        body: reset_body.clone(),
                        confirm_label: reset_lbl.clone(),
                        danger: true,
                        action: ConfirmAction::ResetMouseButtons(reset_did.clone()),
                    };
                    cx.notify();
                }))
                .into_any_element(),
            ],
            p,
            false,
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(slots_group)
            .child(assign_group)
            .child(reset_group)
            .into_any_element()
    }

    pub(super) fn v2_mouse_test_inspector(
        &self,
        _dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let total_clicks: u32 = self.btn_test.counts.iter().sum();
        let total_chatter: u32 = self.btn_test.chatter_hits.iter().sum();
        let any_down = self.btn_test.pressed.iter().any(|&d| d);

        let test_pad = div()
            .id("v2-test-pad")
            .w_full()
            .h(px(140.0))
            .rounded(px(12.0))
            .bg(if any_down { p.pale } else { p.soft })
            .border_1()
            .border_color(if any_down { p.accent } else { p.ctrl_edge })
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(16.0));
                this.btn_test.on_scroll(f32::from(delta.y));
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Left);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Left);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Right);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Right);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Middle);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Middle);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Back);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Back);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Forward);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Forward);
                    cx.notify();
                }),
            )
            .child(
                s_label(
                    tr_pair(
                        lang,
                        "Nhấn hoặc cuộn tại đây để kiểm tra",
                        "Click or scroll here to test",
                    ),
                    13.0,
                    p.ink,
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(s_label(
                format!(
                    "{}: {}  ·  {} ↑{} / ↓{}",
                    tr_pair(lang, "Tổng nhấn", "Total clicks"),
                    total_clicks,
                    tr_pair(lang, "Cuộn", "Scroll"),
                    self.btn_test.scroll_up,
                    self.btn_test.scroll_down,
                ),
                12.0,
                p.mut_text,
            ));

        let rows: Vec<AnyElement> = TestButton::ALL
            .into_iter()
            .enumerate()
            .map(|(i, btn)| {
                let pressed = self.btn_test.pressed[i];
                let cnt = self.btn_test.counts[i];
                let min_ms = self.btn_test.min_interval_ms[i];
                let chatter = self.btn_test.chatter_hits[i];
                div()
                    .w_full()
                    .h(px(34.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(if pressed { p.pale } else { p.surface })
                    .border_1()
                    .border_color(if chatter > 0 {
                        p.danger
                    } else if pressed {
                        p.accent
                    } else {
                        p.edge
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(s_label(btn.label(lang), 12.5, p.ink).font_weight(FontWeight::MEDIUM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .when_some(min_ms, |d, ms| {
                                d.child(s_label(
                                    format!("min {ms} ms"),
                                    11.5,
                                    if ms < 80 { p.danger } else { p.mut_text },
                                ))
                            })
                            .child(
                                s_label(cnt.to_string(), 13.0, p.ink)
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let mut children: Vec<AnyElement> = vec![
            v2_section_head(
                tr_pair(
                    lang,
                    "Kiểm tra switch & double-click",
                    "Switch & chatter test",
                ),
                None,
                None,
                p,
                "m-test",
                cx,
            )
            .into_any_element(),
            test_pad.into_any_element(),
        ];
        if total_chatter > 0 {
            children.push(
                s_notice(
                    format!(
                        "{} ({total_chatter})",
                        tr_pair(
                            lang,
                            "Phát hiện xung double-click bất thường (<80 ms). Hãy thử tăng độ trễ chống dội phím.",
                            "Double-click chatter detected (<80 ms). Try increasing debounce time.",
                        )
                    ),
                    p,
                )
                .into_any_element(),
            );
        }
        children.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .children(rows)
                .into_any_element(),
        );
        children.push(
            s_btn(
                "v2-test-reset",
                tr_pair(lang, "Đặt lại bộ đếm", "Reset counters"),
                p,
            )
            .w_full()
            .on_click(cx.listener(|this, _, _, cx| {
                this.btn_test.reset();
                cx.notify();
            }))
            .into_any_element(),
        );

        v2_group_box(children, p, true).into_any_element()
    }
}
