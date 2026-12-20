//! Left device switcher rail (with miniature vector device thumbnails and rescan CTA)
//! and bottom contextual tool navigation dock.

use std::sync::OnceLock;
use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Context, FontWeight, PathBuilder, Pixels, Rgba, Window, canvas, div, point,
    prelude::*, px, rgb,
};

use crate::app::{GearAppView, Snapshot, display_name};
use crate::device::{DeviceState, KeyboardLayoutKind, KeyboardProtocol};
use crate::mouse_visuals::color_variants;
use crate::ui::keyboard::rgb_preview::hsv;
use crate::ui::kit::{
    Choice, RefreshIcon, StudioPalette, StudioStyle, choice_row, s_icon, s_label, subtle_shadow,
    tr_pair,
};
use crate::ui::state::{StudioTool, TourTarget};

use super::device_live_summary;

fn device_rail_thumb(
    dev: &DeviceState,
    p: StudioPalette,
    selected_color: Option<&str>,
) -> AnyElement {
    if let Some(kb) = &dev.keyboard {
        let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
        let is_rk_rgb = is_rk && kb.supports_rgb_color;
        let is_aula = kb.proto.is_aula();
        let is_aula_wide = matches!(
            kb.proto,
            KeyboardProtocol::AulaF99 | KeyboardProtocol::AulaF99Pro
        );
        let has_aula_knob = is_aula && kb.layout.has_knob();
        let is_mchose = kb.proto.is_mchose();
        let is_zuoya = kb.proto.is_zuoya();
        let is_fun60 = kb.layout == KeyboardLayoutKind::Layout60;
        let case_col = if is_fun60 {
            rgb(0x393f45)
        } else if is_aula_wide {
            rgb(0x3a495c)
        } else if is_aula {
            rgb(0x4b5c6e)
        } else if is_mchose {
            rgb(0x2f343c)
        } else if is_zuoya {
            rgb(0x333840)
        } else if is_rk {
            if is_rk_rgb {
                rgb(0x4d505b)
            } else {
                rgb(0x595e60)
            }
        } else {
            rgb(0x8e9f9b)
        };
        let is_akko = !is_fun60 && !is_rk && !is_aula && !is_mchose && !is_zuoya;

        // Exact -9 deg rotated vector keyboard matching GPT's `thumb()` SVG (viewBox 0 0 60 50)
        div()
            .w(px(53.0))
            .h(px(46.0))
            .flex_none()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                        let bx = f32::from(bounds.origin.x);
                        let by = f32::from(bounds.origin.y);
                        let bw = f32::from(bounds.size.width).max(1.0);
                        let bh = f32::from(bounds.size.height).max(1.0);
                        let ang = -9.0_f32.to_radians();
                        let (sa, ca) = (ang.sin(), ang.cos());

                        let xform = |vx: f32, vy: f32| {
                            let dx = vx - 30.0;
                            let dy = vy - 25.0;
                            let rx = 30.0 + dx * ca - dy * sa;
                            let ry = 25.0 + dx * sa + dy * ca;
                            point(px(bx + rx / 60.0 * bw), px(by + ry / 50.0 * bh))
                        };

                        let append_rot_rect =
                            |pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32| {
                                pb.move_to(xform(x, y));
                                pb.line_to(xform(x + w, y));
                                pb.line_to(xform(x + w, y + h));
                                pb.line_to(xform(x, y + h));
                                pb.close();
                            };

                        // Chassis body (3, 13, 54, 24)
                        let mut case_pb = PathBuilder::fill();
                        append_rot_rect(&mut case_pb, 3.0, 13.0, 54.0, 24.0);
                        if let Ok(path) = case_pb.build() {
                            window.paint_path(path, case_col);
                        }

                        // 5 x 12 miniature keycaps — batched by color into ~3–12 paths instead of 61.
                        let mut color_batches: Vec<(Rgba, PathBuilder)> = Vec::with_capacity(12);
                        let mut push_rect = |x: f32, y: f32, w: f32, h: f32, col: Rgba| {
                            if let Some((_, pb)) = color_batches.iter_mut().find(|(c, _)| *c == col)
                            {
                                append_rot_rect(pb, x, y, w, h);
                            } else {
                                let mut pb = PathBuilder::fill();
                                append_rot_rect(&mut pb, x, y, w, h);
                                color_batches.push((col, pb));
                            }
                        };

                        for k in 0..60usize {
                            let col_i = k % 12;
                            let row_i = k / 12;
                            let kx = 5.0 + col_i as f32 * 4.2;
                            let ky = 15.0 + row_i as f32 * 4.1;
                            if has_aula_knob && row_i == 0 && col_i == 11 {
                                // Top-right rotary knob badge
                                push_rect(kx + 0.1, ky - 0.1, 3.2, 3.2, rgb(0xd9e4ee));
                                push_rect(kx + 0.8, ky + 0.6, 1.8, 1.8, rgb(0x52a8e8));
                                continue;
                            }
                            let cap_col = if is_rk_rgb {
                                hsv(((k / 5) as f32) / 14.4, 0.354, 0.936)
                            } else if is_aula_wide {
                                if row_i == 0 && col_i == 0 {
                                    rgb(0xf08c69)
                                } else if col_i == 11 || (row_i == 4 && col_i >= 9) {
                                    rgb(0x52a8e8)
                                } else if col_i == 0 || col_i >= 9 || row_i == 0 || row_i == 4 {
                                    rgb(0x9cb9d3)
                                } else {
                                    rgb(0xf2f5f8)
                                }
                            } else if is_aula {
                                if row_i == 0 && col_i == 0 {
                                    rgb(0xf08c69)
                                } else if (row_i == 2 && col_i == 10) || (row_i == 4 && col_i >= 9)
                                {
                                    rgb(0x52a8e8)
                                } else if col_i == 0 || col_i == 11 || row_i == 0 || row_i == 4 {
                                    rgb(0xa8c7df)
                                } else {
                                    rgb(0xf2f5f8)
                                }
                            } else if is_mchose {
                                if (row_i == 0 && col_i == 0)
                                    || (row_i == 2 && col_i == 10)
                                    || (row_i == 4 && col_i >= 9)
                                {
                                    rgb(0x38c8ff)
                                } else if col_i == 0 || col_i == 11 || row_i == 0 || row_i == 4 {
                                    rgb(0x637081)
                                } else {
                                    rgb(0xebeef2)
                                }
                            } else if is_zuoya {
                                if row_i == 0 && col_i == 11 {
                                    rgb(0xd9e4ee)
                                } else if row_i == 2 && col_i == 10 {
                                    rgb(0x3898ff)
                                } else if (row_i == 0 && col_i == 0)
                                    || (row_i == 4 && col_i >= 9)
                                {
                                    rgb(0x4db6ac)
                                } else if col_i == 0 || col_i == 11 || row_i == 0 || row_i == 4 {
                                    rgb(0x5d6774)
                                } else {
                                    rgb(0xe8edf2)
                                }
                            } else if is_fun60 {
                                if k % 11 == 0 {
                                    rgb(0xef8157)
                                } else {
                                    rgb(0xa5b5b2)
                                }
                            } else if is_akko && col_i == 0 {
                                rgb(0xf49a79)
                            } else {
                                rgb(0xeef1f0)
                            };
                            push_rect(kx, ky, 3.35, 3.0, cap_col);
                        }

                        for (col, pb) in color_batches {
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, col);
                            }
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    } else {
        let disp = display_name(dev);
        let variants = color_variants(&disp);
        let swatch_hex = selected_color
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first())
            .map(|v| v.swatch)
            .unwrap_or(0x252b31);
        let shell_col = rgb(swatch_hex);
        let _ = p;

        // Exact +24 deg rotated vector mouse matching GPT's `thumb()` SVG (viewBox 0 0 60 50)
        div()
            .w(px(53.0))
            .h(px(46.0))
            .flex_none()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                        let bx = f32::from(bounds.origin.x);
                        let by = f32::from(bounds.origin.y);
                        let bw = f32::from(bounds.size.width).max(1.0);
                        let bh = f32::from(bounds.size.height).max(1.0);
                        let ang = 24.0_f32.to_radians();
                        let (sa, ca) = (ang.sin(), ang.cos());

                        let xform = |lx: f32, ly: f32| {
                            let rx = 30.0 + lx * ca - ly * sa;
                            let ry = 25.0 + lx * sa + ly * ca;
                            point(px(bx + rx / 60.0 * bw), px(by + ry / 50.0 * bh))
                        };

                        // Precomputed capsule & click-seam points for mouse body (avoids trig & Vec alloc/frame).
                        static MOUSE_BODY_PTS: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
                        static MOUSE_SEAM_PTS: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
                        let body_pts = MOUSE_BODY_PTS.get_or_init(|| {
                            let mut pts = Vec::with_capacity(34);
                            let segs = 16usize;
                            for i in 0..=segs {
                                let t = std::f32::consts::PI
                                    + (i as f32 / segs as f32) * std::f32::consts::PI;
                                pts.push((12.0 * t.cos(), -9.0 + 12.0 * t.sin()));
                            }
                            for i in 0..=segs {
                                let t = (i as f32 / segs as f32) * std::f32::consts::PI;
                                pts.push((12.0 * t.cos(), 9.0 + 12.0 * t.sin()));
                            }
                            pts
                        });
                        let seam_pts = MOUSE_SEAM_PTS.get_or_init(|| {
                            (0..=10)
                                .map(|i| {
                                    let u = i as f32 / 10.0;
                                    let inv = 1.0 - u;
                                    let lx = inv * inv * (-12.0) + u * u * 12.0;
                                    let ly = inv * inv * (-3.0)
                                        + 2.0 * inv * u * (-5.0)
                                        + u * u * (-3.0);
                                    (lx, ly)
                                })
                                .collect()
                        });

                        let mut fill_pb = PathBuilder::fill();
                        let mut stroke_pb = PathBuilder::stroke(px(1.1));
                        for (idx, &(lx, ly)) in body_pts.iter().enumerate() {
                            let pt = xform(lx, ly);
                            if idx == 0 {
                                fill_pb.move_to(pt);
                                stroke_pb.move_to(pt);
                            } else {
                                fill_pb.line_to(pt);
                                stroke_pb.line_to(pt);
                            }
                        }
                        fill_pb.close();
                        stroke_pb.close();
                        if let Ok(path) = fill_pb.build() {
                            window.paint_path(path, shell_col);
                        }
                        if let Ok(path) = stroke_pb.build() {
                            window.paint_path(path, rgb(0x788584));
                        }

                        // Center split line + curved click seam combined in one stroke path.
                        let mut seam_pb = PathBuilder::stroke(px(0.95));
                        seam_pb.move_to(xform(0.0, -21.0));
                        seam_pb.line_to(xform(0.0, -4.0));
                        for (i, &(lx, ly)) in seam_pts.iter().enumerate() {
                            if i == 0 {
                                seam_pb.move_to(xform(lx, ly));
                            } else {
                                seam_pb.line_to(xform(lx, ly));
                            }
                        }
                        if let Ok(path) = seam_pb.build() {
                            window.paint_path(path, rgb(0x87938f));
                        }

                        // Scroll wheel pill (-2..2, -16..-7)
                        let mut wheel_pb = PathBuilder::fill();
                        wheel_pb.move_to(xform(-1.9, -15.6));
                        wheel_pb.line_to(xform(1.9, -15.6));
                        wheel_pb.line_to(xform(1.9, -7.2));
                        wheel_pb.line_to(xform(-1.9, -7.2));
                        wheel_pb.close();
                        if let Ok(path) = wheel_pb.build() {
                            window.paint_path(path, rgb(0x6e7c77));
                        }

                        // Subtle rear logo mark (-3, 9) -> (3, 9) -> (-1, 15) -> (-5, 15)
                        let mut mark_pb = PathBuilder::fill();
                        mark_pb.move_to(xform(-3.0, 9.0));
                        mark_pb.line_to(xform(3.0, 9.0));
                        mark_pb.line_to(xform(-1.0, 15.0));
                        mark_pb.line_to(xform(-5.0, 15.0));
                        mark_pb.close();
                        if let Ok(path) = mark_pb.build() {
                            window.paint_path(path, rgb(0x93a39d));
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

impl GearAppView {
    pub(super) fn v2_device_rail(
        &self,
        snap: &Snapshot,
        active_dev: &DeviceState,
        rail_w: f32,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let items: Vec<AnyElement> = snap
            .devices
            .iter()
            .enumerate()
            .map(|(i, dev)| {
                let is_on = dev.id == active_dev.id;
                let dev_id = dev.id.clone();
                let color_id = snap.settings.mouse_colors.get(&dev.id).map(String::as_str);
                let thumb = device_rail_thumb(dev, p, color_id);

                div()
                    .id(("v2-rail-dev", i))
                    .relative()
                    .w_full()
                    .h(px(if wide { 86.0 } else { 63.0 }))
                    .flex_none()
                    .px(px(if wide { 10.0 } else { 0.0 }))
                    .rounded(px(12.0))
                    .cursor_pointer()
                    .bg(if is_on { p.surface } else { Rgba::default() })
                    .border_1()
                    .border_color(if is_on { p.accent } else { Rgba::default() })
                    .when(is_on, |d| d.shadow(subtle_shadow(p)))
                    .when(!is_on, move |d| d.hover(move |s| s.bg(p.hover)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(wide, |d| d.justify_start().gap(px(10.0)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.studio_select_device(dev_id.clone(), cx);
                    }))
                    .when(is_on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(if wide { -15.0 } else { -9.0 }))
                                .w(px(3.0))
                                .h(px(26.0))
                                .rounded_full()
                                .bg(p.accent),
                        )
                    })
                    .child(thumb)
                    .when(wide, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    s_label(display_name(dev), 14.0, p.ink)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate(),
                                )
                                .child(
                                    s_label(device_live_summary(dev, lang), 13.0, p.mut_text)
                                        .truncate(),
                                ),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        let scan_btn = div()
            .id("v2-rail-rescan")
            .w_full()
            .h(px(36.0))
            .px(px(10.0))
            .rounded(px(9.0))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .active(move |s| s.bg(p.pressed).opacity(0.84))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .when(wide, |d| d.justify_start().gap(px(8.0)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.studio.rescan = Some(Instant::now());
                this.rescan(cx);
                this.studio_toast("Đang quét lại thiết bị…", cx);
            }))
            .child(RefreshIcon {
                started: self.studio.rescan,
                size: 20.,
                color: p.sub,
            })
            .when(wide, |d| {
                d.child(
                    s_label(
                        tr_pair(lang, "Quét lại thiết bị", "Rescan devices"),
                        12.5,
                        p.sub,
                    )
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
                )
            });

        div()
            .w(px(rail_w))
            .children(self.studio.marker(TourTarget::Devices))
            .flex_none()
            .h_full()
            .bg(p.rail_bg)
            .border_r_1()
            .border_color(p.edge)
            .py(px(if wide { 27.0 } else { 16.0 }))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when(wide, |d| {
                d.child(
                    div().px(px(26.0)).pb(px(12.0)).child(
                        s_label(tr_pair(lang, "Thiết bị", "Devices"), 14.0, p.ink)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
                )
            })
            .child(
                div().relative().flex_1().min_h(px(0.0)).w_full().child(
                    div()
                        .id("v2-rail-scroll")
                        .track_scroll(&self.studio.rail_scroll)
                        .px(px(if wide { 14.0 } else { 8.0 }))
                        .size_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(if wide { 12.0 } else { 9.0 }))
                        .children(items),
                ),
            )
            .child(div().px(px(if wide { 14.0 } else { 8.0 })).child(scan_btn))
            .into_any_element()
    }

    pub(super) fn v2_bottom_tools(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_mouse = !dev.is_keyboard();
        let tools = StudioTool::tools_for(dev);
        let btns: Vec<_> = tools
            .iter()
            .copied()
            .enumerate()
            .map(|(i, tool)| {
                let active = self.studio.tool == tool;
                let col = if active { p.deep } else { p.sub };
                let button = div()
                    .id(("v2-tool-btn", i))
                    .flex_1()
                    .min_w(px(if wide { 132.0 } else { 85.0 }))
                    .px(px(if wide { 15.0 } else { 8.0 }))
                    .h(px(if wide { 51.0 } else { 61.0 }))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .relative()
                    .flex()
                    .when(!wide, |d| d.flex_col())
                    .items_center()
                    .justify_center()
                    .gap(px(if wide { 7.0 } else { 5.0 }))
                    .child(s_icon(tool.icon(is_mouse), 21.0, col))
                    .child(
                        s_label(
                            tool.label(is_mouse, lang),
                            if wide { 15.0 } else { 12.5 },
                            col,
                        )
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .whitespace_nowrap(),
                    );
                Choice::new(button, active)
                    .on_click(cx.listener(move |this, _, _, cx| this.studio_switch_tool(tool, cx)))
            })
            .collect();

        div()
            .max_w_full()
            .flex_none()
            .p(px(if wide { 7.0 } else { 5.0 }))
            .rounded(px(14.0))
            .bg(p.surface)
            .border_1()
            .border_color(p.ctrl_edge)
            .shadow(subtle_shadow(p))
            .flex()
            .items_center()
            .gap(px(if wide { 4.0 } else { 2.0 }))
            .child(choice_row(p, btns, if wide { 4. } else { 2. }, true))
            .children(self.studio.marker(TourTarget::Tools))
            .into_any_element()
    }
}
