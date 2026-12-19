//! Unified Adaptive Pro-App Studio — Modals & Overlays:
//! - Settings sheet (`Chung | Thông báo | Cập nhật`, with visual Light/Dark theme gallery)
//! - Device hardware details (`Thông tin phần cứng`)
//! - Disabled / remapped keys manager (`Phím đã tắt / đã đổi`)
//! - Per-topic `?` Explainer modal with GPUI vector diagrams (all 17 topics, including dynamic DKS / Mod-Tap / Toggle)
//! - Contextual Walkthrough Tour (`Hướng dẫn`)
//! - Action Picker modal (search + live `Ghi phím` + 3 categories)
//! - Confirmation & Left-click safety modals

use std::time::Instant;

use gpui::{
    AnyElement, Bounds, Div, FontWeight, MouseButton, PathBuilder, Pixels, Rgba, SharedString,
    Stateful, Window, canvas, div, point, prelude::*, px, rgb, size,
};

use super::*;
use crate::device::{DeviceCommand, DeviceState, KeyboardLayoutKind, KeyboardProtocol};
use crate::keyboard_ui as kui;
use crate::studio_keyboard::v2_dks_plot_canvas;
use crate::studio_state::{
    ActionPickerState, ConfirmAction, HelpTopic, PickerTarget, StudioDialog, StudioTool, TourTarget,
};
use crate::studio_theme::{
    StudioPalette, StudioStyle, card_shadow, s_btn, s_btn_danger, s_btn_primary, s_chip, s_icon,
    s_icon_btn, s_label, s_option, s_scrollbar, s_seg_item, s_seg_track, s_toggle, tr_pair,
};

fn v2_pref_group(
    title: &str,
    rows: Vec<AnyElement>,
    border_top: bool,
    p: StudioPalette,
) -> AnyElement {
    div()
        .w_full()
        .when(border_top, |d| {
            d.pt(px(20.0)).border_t_1().border_color(p.edge)
        })
        .pb(px(12.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            s_label(title.to_string(), 12.0, p.mut_text)
                .font_weight(FontWeight::SEMIBOLD)
                .pb(px(4.0)),
        )
        .children(rows)
        .into_any_element()
}

fn v2_pref_row(
    label_txt: impl Into<SharedString>,
    hint: Option<String>,
    control: AnyElement,
    nested: bool,
    disabled: bool,
    _border_top: bool,
    p: StudioPalette,
) -> AnyElement {
    div()
        .w_full()
        .py(px(11.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(22.0))
        .when(disabled, |d| d.opacity(0.5))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .when(nested, |d| d.pl(px(24.0)))
                .flex()
                .flex_col()
                .gap(px(2.5))
                .when(nested, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(4.0))
                            .top(px(3.0))
                            .w(px(10.0))
                            .h(px(9.0))
                            .border_l_1()
                            .border_b_1()
                            .border_color(p.tick)
                            .rounded_bl(px(4.0)),
                    )
                })
                .child(
                    s_label(label_txt, 13.5, if disabled { p.mut_text } else { p.ink })
                        .font_weight(FontWeight::MEDIUM),
                )
                .when_some(hint, |d, h| {
                    d.child(s_label(h, 12.0, p.mut_text).line_height(px(16.5)))
                }),
        )
        .child(control)
        .into_any_element()
}

/// Miniature visual Light/Dark workspace thumbnail (matching GPT's `themeGallery` + `themeSample`).
fn theme_preview_card(
    id: &'static str,
    dark_card: bool,
    selected: bool,
    label_txt: &'static str,
    wide: bool,
    p: StudioPalette,
) -> Stateful<Div> {
    let paper = if dark_card {
        rgb(0x1c2826)
    } else {
        rgb(0xfcfdfc)
    };
    let stage = if dark_card {
        rgb(0x364b45)
    } else {
        rgb(0xe5edea)
    };
    let ink = if dark_card {
        rgb(0xb6cac2)
    } else {
        rgb(0x59716a)
    };
    let accent = if dark_card {
        rgb(0xff9278)
    } else {
        rgb(0xd74c2e)
    };
    let w = if wide { 140.0 } else { 112.0 };
    let h = if wide { 72.0 } else { 58.0 };

    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .p(px(2.0))
                .rounded(px(9.0))
                .relative()
                .border_2()
                .border_color(Rgba::default())
                .child(glide(
                    "theme-border",
                    f32::from(selected),
                    760.,
                    div()
                        .absolute()
                        .inset(px(-2.))
                        .rounded(px(9.))
                        .border_2()
                        .border_color(p.accent),
                    |d, t| d.opacity(t.clamp(0., 1.)),
                ))
                .child(
                    div()
                        .w(px(w))
                        .h(px(h))
                        .rounded(px(7.0))
                        .bg(paper)
                        .border_1()
                        .border_color(p.ctrl_edge)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(11.0))
                                .w_full()
                                .border_b_1()
                                .border_color(ink.alpha(0.24))
                                .px(px(5.0))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(div().w(px(5.0)).h(px(5.0)).rounded_full().bg(accent))
                                .child(
                                    div()
                                        .w(px(18.0))
                                        .h(px(2.5))
                                        .rounded_full()
                                        .bg(ink.alpha(0.7)),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .w_full()
                                .flex()
                                .child(
                                    div()
                                        .w(px(14.0))
                                        .h_full()
                                        .bg(paper)
                                        .border_r_1()
                                        .border_color(ink.alpha(0.2))
                                        .py(px(5.0))
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div().w(px(6.0)).h(px(6.0)).rounded(px(2.0)).bg(accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded(px(2.0))
                                                .bg(ink.alpha(0.42)),
                                        )
                                        .child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded(px(2.0))
                                                .bg(ink.alpha(0.42)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h_full()
                                        .bg(stage)
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.0))
                                        .child(
                                            div()
                                                .w(px(13.0))
                                                .h(px(20.0))
                                                .rounded(px(6.5))
                                                .bg(accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(36.0))
                                                .h(px(5.0))
                                                .rounded_full()
                                                .bg(paper)
                                                .p(px(1.0))
                                                .child(
                                                    div()
                                                        .w(px(10.0))
                                                        .h_full()
                                                        .rounded_full()
                                                        .bg(accent),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(30.0))
                                        .h_full()
                                        .bg(paper)
                                        .border_l_1()
                                        .border_color(ink.alpha(0.2))
                                        .p(px(4.5))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.5))
                                        .child(
                                            div()
                                                .w(px(15.0))
                                                .h(px(2.5))
                                                .rounded_full()
                                                .bg(ink.alpha(0.65)),
                                        )
                                        .child(
                                            div().w(px(19.0)).h(px(2.0)).rounded_full().bg(accent),
                                        )
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .h(px(2.0))
                                                .rounded_full()
                                                .bg(ink.alpha(0.4)),
                                        ),
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .size(px(15.0))
                        .rounded_full()
                        .bg(if selected { p.primary } else { Rgba::default() })
                        .border_1()
                        .border_color(if selected { p.primary } else { p.tick })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(selected, |d| {
                            d.child(s_icon("icons/check.svg", 10.0, p.primary_ink))
                        }),
                )
                .child(
                    s_label(label_txt, 12.0, if selected { p.deep } else { p.sub }).font_weight(
                        if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        },
                    ),
                ),
        )
}

fn key_cap_box(text: impl Into<SharedString>, active: bool, p: StudioPalette) -> AnyElement {
    div()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .bg(if active { p.pale } else { p.surface })
        .border_1()
        .border_color(if active { p.accent } else { p.ctrl_edge })
        .child(
            s_label(text, 12.0, if active { p.deep } else { p.ink }).font_weight(FontWeight::BOLD),
        )
        .into_any_element()
}

/// Vector figure for each of the 14 non-behavior `?` Explainer topics.
fn explainer_figure_canvas(
    topic: HelpTopic,
    dev: Option<&DeviceState>,
    p: StudioPalette,
    lang: &str,
) -> AnyElement {
    let cur_hz = dev
        .map(|d| {
            d.keyboard
                .as_ref()
                .map(|k| k.polling_rate_hz)
                .unwrap_or(d.settings.polling_rate_hz)
        })
        .unwrap_or(1000);
    let cur_lod = dev
        .and_then(|d| d.settings.lod_tenths_mm(d.sensor))
        .map(|t| t as f32 / 10.0)
        .unwrap_or(1.0);
    let has_top_dz = dev
        .and_then(|d| d.keyboard.as_ref())
        .is_some_and(|k| k.supports_top_deadzone);

    let canvas_el = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width).max(1.0);
            let h = f32::from(bounds.size.height).max(1.0);
            let sx = |x: f32| px(x0 + x / 376.0 * w);
            let sy = |y: f32| px(y0 + y / 136.0 * h);
            let sw = |dx: f32| px(dx / 376.0 * w);
            let sh = |dy: f32| px(dy / 136.0 * h);

            let stroke_poly = |window: &mut Window, pts: &[(f32, f32)], col: Rgba, width: f32| {
                let mut pb = PathBuilder::stroke(px(width));
                for (i, &(x, y)) in pts.iter().enumerate() {
                    if i == 0 {
                        pb.move_to(point(sx(x), sy(y)));
                    } else {
                        pb.line_to(point(sx(x), sy(y)));
                    }
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, col);
                }
            };

            let fill_box =
                |window: &mut Window, x: f32, y: f32, bw: f32, bh: f32, bg: Rgba, bd: Rgba| {
                    window.paint_quad(
                        gpui::fill(Bounds::new(point(sx(x), sy(y)), size(sw(bw), sh(bh))), bg)
                            .border_widths(px(1.2))
                            .border_color(bd)
                            .corner_radii(px(5.0)),
                    );
                };

            match topic {
                HelpTopic::Act => {
                    // Two vertical travel bars: 0.5mm vs 2.0mm
                    fill_box(window, 62.0, 18.0, 22.0, 86.0, p.surface, p.ctrl_edge);
                    fill_box(window, 62.0, 28.0, 22.0, 6.0, p.accent, p.accent);
                    fill_box(window, 240.0, 18.0, 22.0, 86.0, p.surface, p.ctrl_edge);
                    fill_box(window, 240.0, 60.0, 22.0, 6.0, p.accent, p.accent);
                }
                HelpTopic::Rt => {
                    stroke_poly(window, &[(30.0, 96.0), (346.0, 96.0)], p.tick, 1.4);
                    stroke_poly(window, &[(30.0, 48.0), (346.0, 48.0)], p.tick, 1.4);
                    stroke_poly(
                        window,
                        &[
                            (42.0, 18.0),
                            (90.0, 96.0),
                            (124.0, 96.0),
                            (182.0, 48.0),
                            (208.0, 48.0),
                            (268.0, 96.0),
                            (330.0, 96.0),
                        ],
                        p.accent,
                        2.8,
                    );
                }
                HelpTopic::Socd => {
                    fill_box(window, 34.0, 38.0, 56.0, 38.0, p.surface, p.ctrl_edge);
                    fill_box(window, 122.0, 38.0, 56.0, 38.0, p.pale, p.accent);
                    stroke_poly(window, &[(198.0, 57.0), (242.0, 57.0)], p.accent, 2.5);
                    stroke_poly(
                        window,
                        &[(235.0, 50.0), (242.0, 57.0), (235.0, 64.0)],
                        p.accent,
                        2.5,
                    );
                    fill_box(window, 264.0, 38.0, 56.0, 38.0, p.pale, p.accent);
                }
                HelpTopic::Dead => {
                    fill_box(window, 28.0, 50.0, 320.0, 26.0, p.surface, p.ctrl_edge);
                    fill_box(window, 302.0, 50.0, 46.0, 26.0, p.pale, p.accent);
                    if has_top_dz {
                        fill_box(window, 28.0, 50.0, 36.0, 26.0, p.pale, p.accent);
                    }
                }
                HelpTopic::Preset => {
                    fill_box(window, 26.0, 36.0, 90.0, 40.0, p.surface, p.ctrl_edge);
                    fill_box(window, 136.0, 36.0, 96.0, 40.0, p.pale, p.accent);
                    fill_box(window, 250.0, 36.0, 100.0, 40.0, p.pale, p.accent);
                }
                HelpTopic::Layer => {
                    fill_box(window, 102.0, 20.0, 54.0, 36.0, p.surface, p.ctrl_edge);
                    stroke_poly(window, &[(178.0, 38.0), (228.0, 38.0)], p.accent, 2.2);
                    fill_box(window, 248.0, 20.0, 54.0, 36.0, p.surface, p.ctrl_edge);
                    fill_box(window, 26.0, 76.0, 50.0, 36.0, p.pale, p.accent);
                    fill_box(window, 102.0, 76.0, 54.0, 36.0, p.surface, p.ctrl_edge);
                    stroke_poly(window, &[(178.0, 94.0), (228.0, 94.0)], p.accent, 2.2);
                    fill_box(window, 248.0, 76.0, 96.0, 36.0, p.pale, p.accent);
                }
                HelpTopic::Dpi => {
                    stroke_poly(window, &[(115.0, 42.0), (220.0, 42.0)], p.accent, 2.8);
                    stroke_poly(
                        window,
                        &[(213.0, 35.0), (220.0, 42.0), (213.0, 49.0)],
                        p.accent,
                        2.8,
                    );
                    stroke_poly(window, &[(115.0, 96.0), (332.0, 96.0)], p.accent, 2.8);
                    stroke_poly(
                        window,
                        &[(325.0, 89.0), (332.0, 96.0), (325.0, 103.0)],
                        p.accent,
                        2.8,
                    );
                }
                HelpTopic::Hz => {
                    for j in 0..4 {
                        fill_box(
                            window,
                            118.0 + j as f32 * 58.0,
                            28.0,
                            12.0,
                            26.0,
                            p.pale,
                            p.accent,
                        );
                    }
                    for j in 0..8 {
                        fill_box(
                            window,
                            118.0 + j as f32 * 29.0,
                            82.0,
                            10.0,
                            26.0,
                            p.pale,
                            p.accent,
                        );
                    }
                }
                HelpTopic::Lod => {
                    stroke_poly(window, &[(32.0, 106.0), (344.0, 106.0)], p.tick, 2.0);
                    fill_box(window, 76.0, 24.0, 134.0, 38.0, p.surface, p.ctrl_edge);
                    stroke_poly(window, &[(142.0, 66.0), (142.0, 102.0)], p.accent, 2.5);
                    stroke_poly(
                        window,
                        &[(135.0, 73.0), (142.0, 66.0), (149.0, 73.0)],
                        p.accent,
                        2.2,
                    );
                    stroke_poly(
                        window,
                        &[(135.0, 95.0), (142.0, 102.0), (149.0, 95.0)],
                        p.accent,
                        2.2,
                    );
                }
                HelpTopic::Debounce => {
                    stroke_poly(
                        window,
                        &[
                            (28.0, 50.0),
                            (78.0, 50.0),
                            (78.0, 22.0),
                            (90.0, 22.0),
                            (90.0, 50.0),
                            (102.0, 50.0),
                            (102.0, 22.0),
                            (112.0, 22.0),
                            (112.0, 50.0),
                            (124.0, 50.0),
                            (124.0, 22.0),
                            (310.0, 22.0),
                            (310.0, 50.0),
                            (348.0, 50.0),
                        ],
                        p.tick,
                        2.0,
                    );
                    stroke_poly(
                        window,
                        &[
                            (28.0, 108.0),
                            (78.0, 108.0),
                            (78.0, 80.0),
                            (310.0, 80.0),
                            (310.0, 108.0),
                            (348.0, 108.0),
                        ],
                        p.accent,
                        2.8,
                    );
                }
                HelpTopic::Motion => {
                    stroke_poly(window, &[(96.0, 42.0), (348.0, 42.0)], p.tick, 1.6);
                    stroke_poly(window, &[(96.0, 96.0), (348.0, 96.0)], p.tick, 1.6);
                    let cols = [124.0, 192.0, 260.0, 328.0];
                    let off = [6.0, 28.0, 12.0, 24.0];
                    for (i, &cx_p) in cols.iter().enumerate() {
                        stroke_poly(
                            window,
                            &[(cx_p, 18.0), (cx_p, 118.0)],
                            p.tick.alpha(0.65),
                            1.2,
                        );
                        let r = 4.5;
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(cx_p - off[i]) - px(r), sy(42.0) - px(r)),
                                    size(px(r * 2.0), px(r * 2.0)),
                                ),
                                p.mut_text,
                            )
                            .corner_radii(px(r)),
                        );
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(cx_p - 5.0) - px(r), sy(96.0) - px(r)),
                                    size(px(r * 2.0), px(r * 2.0)),
                                ),
                                p.accent,
                            )
                            .corner_radii(px(r)),
                        );
                    }
                }
                HelpTopic::Ripple => {
                    let jitter = [
                        (94.0, 56.0),
                        (112.0, 42.0),
                        (130.0, 48.0),
                        (148.0, 32.0),
                        (166.0, 40.0),
                        (184.0, 28.0),
                        (202.0, 38.0),
                        (220.0, 29.0),
                        (238.0, 42.0),
                        (256.0, 35.0),
                        (274.0, 50.0),
                        (292.0, 42.0),
                        (310.0, 54.0),
                        (328.0, 45.0),
                        (346.0, 36.0),
                    ];
                    stroke_poly(window, &jitter, p.tick, 2.0);
                    let smooth = [
                        (94.0, 112.0),
                        (145.0, 88.0),
                        (195.0, 82.0),
                        (245.0, 96.0),
                        (295.0, 108.0),
                        (346.0, 96.0),
                    ];
                    stroke_poly(window, &smooth, p.accent, 2.8);
                }
                HelpTopic::Snap => {
                    stroke_poly(
                        window,
                        &[
                            (94.0, 42.0),
                            (134.0, 36.0),
                            (182.0, 46.0),
                            (220.0, 36.0),
                            (266.0, 48.0),
                            (314.0, 40.0),
                            (346.0, 45.0),
                        ],
                        p.tick,
                        2.0,
                    );
                    stroke_poly(window, &[(94.0, 96.0), (346.0, 96.0)], p.accent, 2.8);
                }
                HelpTopic::Range => {
                    fill_box(window, 40.0, 30.0, 42.0, 62.0, p.pale, p.accent);
                    stroke_poly(window, &[(61.0, 32.0), (61.0, 56.0)], p.accent, 1.8);
                    stroke_poly(window, &[(42.0, 56.0), (80.0, 56.0)], p.accent, 1.8);
                    // Radio waves
                    stroke_poly(
                        window,
                        &[(106.0, 46.0), (114.0, 61.0), (106.0, 76.0)],
                        p.accent,
                        2.2,
                    );
                    stroke_poly(
                        window,
                        &[(122.0, 38.0), (134.0, 61.0), (122.0, 84.0)],
                        p.accent,
                        2.2,
                    );
                    stroke_poly(
                        window,
                        &[(138.0, 30.0), (154.0, 61.0), (138.0, 92.0)],
                        p.accent,
                        2.2,
                    );
                    stroke_poly(window, &[(172.0, 61.0), (266.0, 61.0)], p.tick, 1.6);
                    fill_box(window, 278.0, 45.0, 52.0, 32.0, p.surface, p.ctrl_edge);
                    fill_box(window, 304.0, 40.0, 30.0, 42.0, p.pale, p.accent);
                }
                _ => {}
            }
        },
    )
    .size_full();

    // Crisp text annotations aligned over the vector canvas
    let overlay: Vec<AnyElement> = match topic {
        HelpTopic::Act => vec![
            div()
                .absolute()
                .left(px(94.0))
                .top(px(22.0))
                .child(s_label("0.5 mm", 11.5, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(274.0))
                .top(px(54.0))
                .child(s_label("2.0 mm", 11.5, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(46.0))
                .bottom(px(8.0))
                .child(s_label(
                    tr_pair(lang, "Chạm nhẹ", "Light touch"),
                    11.0,
                    p.sub,
                ))
                .into_any_element(),
            div()
                .absolute()
                .left(px(214.0))
                .bottom(px(8.0))
                .child(s_label(
                    tr_pair(lang, "Nhấn sâu hơn", "Deeper press"),
                    11.0,
                    p.sub,
                ))
                .into_any_element(),
        ],
        HelpTopic::Rt => vec![
            div()
                .absolute()
                .left(px(154.0))
                .top(px(24.0))
                .child(
                    s_label(
                        tr_pair(lang, "Nhả · 2.8 mm", "Release · 2.8 mm"),
                        11.0,
                        p.deep,
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
            div()
                .absolute()
                .left(px(64.0))
                .bottom(px(10.0))
                .child(s_label("3.0 mm", 11.0, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .left(px(258.0))
                .bottom(px(10.0))
                .child(
                    s_label(tr_pair(lang, "Nhận lại", "Repeat"), 11.0, p.deep)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
        ],
        HelpTopic::Socd => vec![
            div()
                .absolute()
                .left(px(55.0))
                .top(px(49.0))
                .child(s_label("A", 13.0, p.ink).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(101.0))
                .top(px(49.0))
                .child(s_label("+", 13.0, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .left(px(144.0))
                .top(px(49.0))
                .child(s_label("D", 13.0, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(286.0))
                .top(px(49.0))
                .child(s_label("D", 13.0, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(38.0))
                .bottom(px(18.0))
                .child(s_label(tr_pair(lang, "Đang giữ", "Held"), 10.5, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .left(px(124.0))
                .bottom(px(18.0))
                .child(s_label(tr_pair(lang, "Nhấn sau", "Newer"), 10.5, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .left(px(266.0))
                .bottom(px(18.0))
                .child(
                    s_label(tr_pair(lang, "Máy nhận", "Output"), 10.5, p.deep)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
        ],
        HelpTopic::Dead => vec![
            div()
                .absolute()
                .left(px(30.0))
                .top(px(24.0))
                .child(s_label(tr_pair(lang, "Đỉnh", "Top"), 11.0, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .right(px(32.0))
                .top(px(24.0))
                .child(
                    s_label(tr_pair(lang, "Đáy", "Bottom"), 11.0, p.deep)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(20.0))
                .flex()
                .justify_center()
                .child(s_label(
                    tr_pair(lang, "Hành trình hữu ích", "Usable travel"),
                    11.0,
                    p.sub,
                ))
                .into_any_element(),
        ],
        HelpTopic::Preset => vec![
            div()
                .absolute()
                .left(px(50.0))
                .top(px(48.0))
                .child(s_label("2.0 mm", 11.5, p.ink).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(164.0))
                .top(px(48.0))
                .child(s_label("0.5 mm", 11.5, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(270.0))
                .top(px(48.0))
                .child(s_label("0.5 + RT", 11.5, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(52.0))
                .bottom(px(22.0))
                .child(s_label(tr_pair(lang, "Êm ái", "Soft"), 11.0, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .left(px(168.0))
                .bottom(px(22.0))
                .child(s_label(tr_pair(lang, "Nhạy", "Fast"), 11.0, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .left(px(276.0))
                .bottom(px(22.0))
                .child(s_label("Gaming", 11.0, p.sub))
                .into_any_element(),
        ],
        HelpTopic::Layer => vec![
            div()
                .absolute()
                .left(px(120.0))
                .top(px(30.0))
                .child(s_label("F1", 12.0, p.ink).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(266.0))
                .top(px(30.0))
                .child(s_label("F1", 12.0, p.ink).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(42.0))
                .top(px(86.0))
                .child(s_label("Fn", 12.0, p.deep).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(85.0))
                .top(px(86.0))
                .child(s_label("+", 12.0, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .left(px(120.0))
                .top(px(86.0))
                .child(s_label("F1", 12.0, p.ink).font_weight(FontWeight::BOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(270.0))
                .top(px(86.0))
                .child(
                    s_label(tr_pair(lang, "Tắt âm", "Mute"), 11.5, p.deep)
                        .font_weight(FontWeight::BOLD),
                )
                .into_any_element(),
        ],
        HelpTopic::Dpi => vec![
            div()
                .absolute()
                .left(px(26.0))
                .top(px(33.0))
                .child(s_label("800 DPI", 12.0, p.sub).font_weight(FontWeight::SEMIBOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(22.0))
                .top(px(87.0))
                .child(s_label("1600 DPI", 12.0, p.deep).font_weight(FontWeight::SEMIBOLD))
                .into_any_element(),
        ],
        HelpTopic::Hz => vec![
            div()
                .absolute()
                .left(px(30.0))
                .top(px(33.0))
                .child(s_label("500 Hz", 12.0, p.sub).font_weight(FontWeight::SEMIBOLD))
                .into_any_element(),
            div()
                .absolute()
                .left(px(24.0))
                .top(px(87.0))
                .child(
                    s_label(format!("{} Hz", fmt_num(cur_hz)), 12.0, p.deep)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
        ],
        HelpTopic::Lod => vec![
            div()
                .absolute()
                .left(px(196.0))
                .top(px(74.0))
                .child(
                    s_label(format!("{:.1} mm", cur_lod), 12.5, p.deep)
                        .font_weight(FontWeight::BOLD),
                )
                .into_any_element(),
        ],
        HelpTopic::Debounce => vec![
            div()
                .absolute()
                .left(px(164.0))
                .top(px(58.0))
                .child(
                    s_label(tr_pair(lang, "Sau khi lọc", "Filtered"), 11.0, p.deep)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
        ],
        HelpTopic::Motion | HelpTopic::Ripple | HelpTopic::Snap => vec![
            div()
                .absolute()
                .left(px(36.0))
                .top(px(34.0))
                .child(
                    s_label(tr_pair(lang, "Tắt", "Off"), 12.0, p.sub)
                        .font_weight(FontWeight::MEDIUM),
                )
                .into_any_element(),
            div()
                .absolute()
                .left(px(36.0))
                .top(px(88.0))
                .child(
                    s_label(tr_pair(lang, "Bật", "On"), 12.0, p.deep)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .into_any_element(),
        ],
        HelpTopic::Range => vec![
            div()
                .absolute()
                .left(px(40.0))
                .bottom(px(10.0))
                .child(s_label(tr_pair(lang, "Chuột", "Mouse"), 11.0, p.sub))
                .into_any_element(),
            div()
                .absolute()
                .right(px(42.0))
                .bottom(px(10.0))
                .child(s_label(tr_pair(lang, "Đầu thu", "Receiver"), 11.0, p.sub))
                .into_any_element(),
        ],
        _ => Vec::new(),
    };

    div()
        .relative()
        .w_full()
        .h(px(152.0))
        .rounded(px(12.0))
        .bg(p.soft)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .relative()
                .w(px(376.))
                .h(px(136.))
                .child(canvas_el)
                .children(overlay),
        )
        .into_any_element()
}

impl GearAppView {
    pub(super) fn v2_modal_overlay(
        &self,
        _window: &Window,
        snap: &Snapshot,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Left-click remap safety dialog takes precedence when active
        if let Some((dev_id, slot, binding)) = self.pending_left_click_warn.clone() {
            return Some(self.v2_modal_shell(
                420.0,
                div()
                    .p(px(20.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(self.v2_modal_head(
                        tr_pair(lang, "Đổi chức năng chuột trái?", "Rebind left click?"),
                        p,
                        cx,
                    ))
                    .child(s_label(
                        tr_pair(
                            lang,
                            "Bạn đang thay đổi nút chuột trái. Hãy chắc chắn bạn có nút khác thay thế trước khi xác nhận.",
                            "You are changing the primary left mouse button. Make sure another button can click before confirming.",
                        ),
                        12.5,
                        p.sub,
                    ))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                s_btn("v2-lwarn-cancel", tr_pair(lang, "Hủy", "Cancel"), p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.pending_left_click_warn = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                s_btn_primary(
                                    "v2-lwarn-ok",
                                    tr_pair(lang, "Xác nhận đổi", "Confirm rebind"),
                                    p,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.pending_left_click_warn = None;
                                    this.send(
                                        DeviceCommand::SetButtonBinding {
                                            device_id: dev_id.clone(),
                                            slot,
                                            binding,
                                        },
                                        cx,
                                    );
                                })),
                            ),
                    )
                    .into_any_element(),
                p,
                cx,
            ));
        }

        match &self.studio.dialog {
            StudioDialog::None | StudioDialog::Settings { .. } => None,
            StudioDialog::HelpMenu => Some(self.v2_help_menu_modal(snap, p, lang, cx)),
            StudioDialog::Info => {
                let dev = snap.selected.as_ref()?;
                Some(self.v2_info_modal(dev, p, lang, cx))
            }
            StudioDialog::DisabledKeys => {
                let dev = snap.selected.as_ref()?;
                let kb = dev.keyboard.as_ref()?;
                Some(self.v2_disabled_keys_modal(dev, kb, p, lang, cx))
            }
            StudioDialog::Explainer(topic) => {
                Some(self.v2_explainer_modal(*topic, snap.selected.as_ref(), p, wide, lang, cx))
            }
            StudioDialog::Walkthrough { step } => {
                Some(self.v2_walkthrough_modal(snap, *step, p, wide, lang, cx))
            }
            StudioDialog::ActionPicker(st) => Some(self.v2_action_picker_modal(st, p, lang, cx)),
            StudioDialog::Confirm {
                title,
                body,
                confirm_label,
                danger,
                action,
            } => {
                let act = action.clone();
                let confirm_btn = if *danger {
                    s_btn_danger("v2-confirm-go", confirm_label.clone(), p)
                } else {
                    s_btn_primary("v2-confirm-go", confirm_label.clone(), p)
                };
                Some(
                    self.v2_modal_shell(
                        420.0,
                        div()
                            .p(px(20.0))
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(self.v2_modal_head(title.clone(), p, cx))
                            .child(s_label(body.clone(), 12.5, p.sub).line_height(px(18.0)))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.0))
                                    .child(
                                        s_btn(
                                            "v2-confirm-cancel",
                                            tr_pair(lang, "Hủy", "Cancel"),
                                            p,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.studio.dialog = StudioDialog::None;
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(confirm_btn.on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.studio.dialog = StudioDialog::None;
                                            match &act {
                                                ConfirmAction::Calibrate(id) => {
                                                    this.send(
                                                        DeviceCommand::KbCalibrateStart {
                                                            device_id: id.clone(),
                                                        },
                                                        cx,
                                                    );
                                                    this.studio_toast(
                                                        "Đã bắt đầu hiệu chuẩn cảm biến",
                                                        cx,
                                                    );
                                                }
                                                ConfirmAction::FactoryReset(id) => {
                                                    this.send(
                                                        DeviceCommand::KbFactoryReset {
                                                            device_id: id.clone(),
                                                        },
                                                        cx,
                                                    );
                                                    this.studio_toast(
                                                        "Đã khôi phục cài đặt gốc",
                                                        cx,
                                                    );
                                                }
                                                ConfirmAction::ResetMouseButtons(id) => {
                                                    for slot in ButtonSlot::ALL {
                                                        this.send(
                                                            DeviceCommand::SetButtonBinding {
                                                                device_id: id.clone(),
                                                                slot,
                                                                binding: slot.default_binding(),
                                                            },
                                                            cx,
                                                        );
                                                    }
                                                    this.studio_toast(
                                                        "Đã khôi phục nút chuột mặc định",
                                                        cx,
                                                    );
                                                }
                                            }
                                        },
                                    ))),
                            )
                            .into_any_element(),
                        p,
                        cx,
                    ),
                )
            }
        }
    }

    fn v2_modal_shell(
        &self,
        max_w: f32,
        content: AnyElement,
        p: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = div()
            .id("v2-modal-card")
            .w(px(max_w))
            .max_w_full()
            .max_h_full()
            .rounded(px(16.0))
            .bg(p.paper)
            .border_1()
            .border_color(p.ctrl_edge)
            .shadow(card_shadow(p))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(content);
        div()
            .id("v2-modal-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(p.veil)
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.studio.dialog = StudioDialog::None;
                    this.pending_left_click_warn = None;
                    cx.notify();
                }),
            )
            .child(reveal(
                "v2-modal-card-in",
                Reveal::new(0, 190).offset(0., 8.),
                card,
            ))
            .into_any_element()
    }

    fn v2_modal_head(
        &self,
        title: impl Into<SharedString>,
        p: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                s_label(title, 16.5, p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            )
            .child(
                s_icon_btn("v2-modal-close", "icons/close.svg", p, 15.0).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.studio.dialog = StudioDialog::None;
                        this.pending_left_click_warn = None;
                        cx.notify();
                    },
                )),
            )
            .into_any_element()
    }

    fn v2_help_menu_modal(
        &self,
        snap: &Snapshot,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use HelpTopic::*;
        let mut topics = Vec::new();
        if let Some(dev) = &snap.selected {
            if let Some(kb) = &dev.keyboard {
                if kb.has_hall_effect {
                    if kb.mag_preset_mode.is_some() {
                        topics.push((Preset, tr_pair(lang, "Chế độ từ", "Magnetic mode")));
                    }
                    topics.extend([
                        (Act, tr_pair(lang, "Điểm nhận", "Actuation")),
                        (Rt, "Rapid Trigger"),
                        (Socd, "SOCD / Snap Tap"),
                        (Dead, tr_pair(lang, "Vùng chết", "Dead zones")),
                        (Dks, "DKS"),
                        (ModTap, "Mod-Tap"),
                        (Toggle, "Toggle"),
                    ]);
                }
                if kb.supports_fn_layer {
                    topics.push((Layer, tr_pair(lang, "Lớp phím", "Key layers")));
                }
                if !kb.supported_polling_rates.is_empty() {
                    topics.push((Hz, tr_pair(lang, "Tần số quét", "Polling rate")));
                }
            } else {
                topics.extend([
                    (Dpi, tr_pair(lang, "Độ nhạy DPI", "DPI sensitivity")),
                    (Hz, tr_pair(lang, "Tần số gửi tín hiệu", "Polling rate")),
                    (Debounce, tr_pair(lang, "Độ trễ chống dội phím", "Debounce")),
                ]);
                if dev.settings.lod_tenths_mm(dev.sensor).is_some() {
                    topics.push((Lod, tr_pair(lang, "Độ cao nhấc chuột", "Lift-off distance")));
                }
                topics.extend([
                    (Motion, "Motion Sync"),
                    (Ripple, "Ripple Control"),
                    (Snap, "Angle Snapping"),
                ]);
                if dev.has_long_range {
                    topics.push((Range, tr_pair(lang, "Chế độ tầm xa", "Long range")));
                }
            }
        }
        let mut menu = reveal(
            "help-enter",
            Reveal::new(0, 180).offset(0., -6.),
            div()
                .id("v2-help-menu")
                .w(px(266.0))
                .p(px(7.0))
                .rounded(px(13.0))
                .bg(p.paper)
                .border_1()
                .border_color(p.edge)
                .shadow(card_shadow(p))
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("v2-help-menu-tour")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .px(px(10.0))
                        .h(px(36.0))
                        .gap(px(8.0))
                        .rounded(px(8.0))
                        .hover(move |s| s.bg(p.soft))
                        .child(s_icon("icons/play.svg", 16.0, p.deep))
                        .child(
                            s_label(
                                tr_pair(lang, "Bắt đầu hướng dẫn", "Start tour"),
                                13.0,
                                p.deep,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.dialog = StudioDialog::Walkthrough { step: 0 };
                            cx.notify();
                        })),
                )
                .when(!topics.is_empty(), |d| {
                    d.child(div().my(px(5.)).h(px(1.)).bg(p.edge)).child(
                        s_label(
                            tr_pair(lang, "Trợ giúp thiết bị", "Device help"),
                            11.5,
                            p.mut_text,
                        )
                        .px(px(10.0))
                        .py(px(5.0))
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                })
                .children(topics.into_iter().map(|(topic, label)| {
                    div()
                        .id(("v2-help-topic", topic as usize))
                        .cursor_pointer()
                        .px(px(10.))
                        .h(px(32.))
                        .rounded(px(7.))
                        .hover(move |s| s.bg(p.soft))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(s_label(label, 12.5, p.ink))
                        .child(s_icon("icons/chevron-right.svg", 14., p.mut_text))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_help_explainer(topic, cx)),
                        )
                })),
        );
        let anchor = self.studio.tour_bounds.clone();
        div()
            .id("v2-help-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_studio_dialog(cx)),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let size = menu.layout_as_root(
                            bounds.size.map(gpui::AvailableSpace::Definite),
                            window,
                            cx,
                        );
                        let button = anchor.get().unwrap_or_default();
                        let x = (button.left() - px(6.))
                            .min(bounds.right() - size.width - px(12.))
                            .max(px(12.));
                        menu.prepaint_at(point(x, button.bottom() + px(6.)), window, cx);
                        menu
                    },
                    |_, mut menu, window, cx| menu.paint(window, cx),
                )
                .size_full(),
            )
            .into_any_element()
    }

    // ── 1. Full In-App Settings View (`Chung | Thông báo | Cập nhật`) ────────

    pub(super) fn v2_settings_page(
        &self,
        snap: &Snapshot,
        tab: usize,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &snap.settings;
        let has_update = matches!(snap.update_status, UpdateStatus::Available(_));
        let nav_items: [(&str, &str); 3] = [
            ("icons/sliders.svg", tr_pair(lang, "Chung", "General")),
            (
                "icons/bell.svg",
                tr_pair(lang, "Thông báo", "Notifications"),
            ),
            ("icons/download.svg", tr_pair(lang, "Cập nhật", "Updates")),
        ];

        let nav = div()
            .w(px(if wide { 310.0 } else { 226.0 }))
            .flex_none()
            .h_full()
            .bg(p.rail_bg)
            .border_r_1()
            .border_color(p.edge)
            .px(px(if wide { 22.0 } else { 14.0 }))
            .pt(px(if wide { 40.0 } else { 26.0 }))
            .pb(px(if wide { 26.0 } else { 18.0 }))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(if wide { 7.0 } else { 5.0 }))
                    .child(
                        div().px(px(12.0)).pb(px(14.0)).child(
                            s_label(
                                tr_pair(lang, "Cài đặt", "Settings"),
                                if wide { 22.0 } else { 19.0 },
                                p.ink,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        ),
                    )
                    .children(nav_items.into_iter().enumerate().map(|(i, (ico, lbl))| {
                        let active = tab == i;
                        let col = if active { p.deep } else { p.sub };
                        div()
                            .id(("v2-set-nav", i))
                            .w_full()
                            .h(px(if wide { 48.0 } else { 42.0 }))
                            .px(px(12.0))
                            .rounded(px(9.0))
                            .cursor_pointer()
                            .bg(if active { p.pale } else { Rgba::default() })
                            .when(!active, move |d| d.hover(move |s| s.bg(p.hover)))
                            .flex()
                            .items_center()
                            .gap(px(11.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.studio.dialog = StudioDialog::Settings { tab: i };
                                cx.notify();
                            }))
                            .child(s_icon(ico, 18.0, col))
                            .child(
                                s_label(lbl, if wide { 15.0 } else { 13.5 }, col).font_weight(
                                    if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    },
                                ),
                            )
                            .when(i == 2 && has_update, |d| {
                                d.child(
                                    div()
                                        .ml_auto()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(p.accent),
                                )
                            })
                    })),
            )
            .child(
                div()
                    .pt(px(14.0))
                    .px(px(12.0))
                    .border_t_1()
                    .border_color(p.edge)
                    .child(s_label(
                        format!(
                            "GearApp v{}{}",
                            CURRENT_VERSION,
                            if snap.demo_mode { " · Demo" } else { "" }
                        ),
                        12.0,
                        p.mut_text,
                    )),
            );

        let content_body: Vec<AnyElement> = match tab {
            0 => {
                // Chung (Appearance + Language + 3D + Startup)
                let locales = i18n::available_locales();
                let lang_items: Vec<_> = locales
                    .into_iter()
                    .enumerate()
                    .map(|(i, meta)| {
                        let code = meta.code.clone();
                        let active = s.language.eq_ignore_ascii_case(&code);
                        s_seg_item(("v2-set-lang", i), meta.name, active, p).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let c = code.clone();
                                this.core.update(cx, |core, cx| core.set_language(c, cx));
                            },
                        ))
                    })
                    .collect();
                let lang_seg = div()
                    .w(px(184.0))
                    .child(s_seg_track(p, lang_items))
                    .into_any_element();

                let theme_gallery = div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        theme_preview_card(
                            "v2-set-theme-light",
                            false,
                            !s.dark_mode,
                            tr_pair(lang, "Sáng", "Light"),
                            wide,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.dark_mode = false;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(
                        theme_preview_card(
                            "v2-set-theme-dark",
                            true,
                            s.dark_mode,
                            tr_pair(lang, "Tối", "Dark"),
                            wide,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.dark_mode = true;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .into_any_element();

                vec![
                    v2_pref_group(
                        tr_pair(lang, "Giao diện", "Appearance"),
                        vec![
                            v2_pref_row(
                                tr_pair(lang, "Chủ đề", "Theme"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "GearApp ghi nhớ lựa chọn giao diện của bạn.",
                                        "GearApp remembers your theme choice.",
                                    )
                                    .into(),
                                ),
                                theme_gallery,
                                false,
                                false,
                                false,
                                p,
                            ),
                            v2_pref_row(
                                tr_pair(lang, "Ngôn ngữ", "Language"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Mở thư mục để thêm tệp dịch JSON tùy chỉnh.",
                                        "Open the folder to load custom JSON translations.",
                                    )
                                    .into(),
                                ),
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(lang_seg)
                                    .child(
                                        s_icon_btn("v2-set-loc-dir", "icons/folder.svg", p, 15.0)
                                            .on_click(|_, _, _| open_locales_folder()),
                                    )
                                    .child(
                                        studio_theme::icon_button("v2-set-loc-rel", p)
                                            .child(studio_theme::RefreshIcon {
                                                started: self.studio.locale_refresh,
                                                size: 15.,
                                                color: p.sub,
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.studio.locale_refresh = Some(Instant::now());
                                                i18n::reload();
                                                this.studio_toast("Đã tải lại ngôn ngữ", cx);
                                            })),
                                    )
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                            v2_pref_row(
                                tr_pair(lang, "Hiển thị mô hình chuột 3D", "Show 3D mouse model"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Tắt để dùng hình ảnh 2D tiết kiệm tài nguyên hơn.",
                                        "Turn off to use the lightweight 2D image.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-3d", s.show_3d_models, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core
                                            .update(cx, |core, cx| core.toggle_show_3d_models(cx));
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                        ],
                        false,
                        p,
                    ),
                    v2_pref_group(
                        tr_pair(lang, "Khởi động và chạy nền", "Startup & background"),
                        vec![
                            v2_pref_row(
                                tr_pair(lang, "Khởi chạy cùng hệ thống", "Launch at login"),
                                None,
                                s_toggle("v2-set-login", s.launch_at_login, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core
                                            .update(cx, |core, cx| core.toggle_launch_at_login(cx));
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                false,
                                p,
                            ),
                            v2_pref_row(
                                tr_pair(lang, "Khởi động ẩn", "Start hidden"),
                                Some(
                                    if s.launch_at_login {
                                        tr_pair(
                                            lang,
                                            "Mở GearApp trong khay hệ thống mà không hiện cửa sổ.",
                                            "Launch quietly into the system tray.",
                                        )
                                    } else {
                                        tr_pair(
                                            lang,
                                            "Bật khởi chạy cùng hệ thống để sử dụng.",
                                            "Enable launch at login to use this option.",
                                        )
                                    }
                                    .into(),
                                ),
                                s_toggle(
                                    "v2-set-hidden",
                                    s.start_minimized && s.launch_at_login,
                                    s.launch_at_login,
                                    p,
                                )
                                .when(s.launch_at_login, |d| {
                                    d.on_click(cx.listener(|this, _, _, cx| {
                                        this.core
                                            .update(cx, |core, cx| core.toggle_start_minimized(cx));
                                    }))
                                })
                                .into_any_element(),
                                true,
                                !s.launch_at_login,
                                true,
                                p,
                            ),
                            v2_pref_row(
                                tr_pair(lang, "Chạy nền khi đóng cửa sổ", "Keep running in tray"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "GearApp vẫn theo dõi pin và DPI trong khay hệ thống.",
                                        "GearApp continues monitoring battery and DPI in the tray.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-tray", s.run_in_background, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.toggle_run_in_background(cx)
                                        });
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                        ],
                        true,
                        p,
                    ),
                ]
            }
            1 => {
                // Thông báo (including custom low_battery_threshold selector 20/15/10/5/1%)
                let thresholds: [u8; 5] = [20, 15, 10, 5, 1];
                let thresh_items: Vec<_> = thresholds
                    .into_iter()
                    .map(|pct| {
                        s_seg_item(
                            ("v2-set-thresh", pct as usize),
                            format!("{}%", pct),
                            s.low_battery_threshold == pct,
                            p,
                        )
                        .when(s.low_battery_alert, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.low_battery_threshold = pct;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }))
                        })
                    })
                    .collect();
                let thresh_seg = div()
                    .w(px(230.0))
                    .child(s_seg_track(p, thresh_items))
                    .into_any_element();

                vec![
                    v2_pref_group(
                        tr_pair(lang, "Pin và sạc", "Battery & charging"),
                        vec![
                            v2_pref_row(
                                tr_pair(lang, "Cảnh báo pin yếu", "Low battery alert"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Nhận thông báo khi pin giảm đến ngưỡng đã chọn.",
                                        "Get notified when battery reaches your chosen level.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-lowbat", s.low_battery_alert, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.settings.low_battery_alert =
                                                !core.settings.low_battery_alert;
                                            core.save_settings();
                                            cx.notify();
                                        });
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                false,
                                p,
                            ),
                            v2_pref_row(
                                tr_pair(lang, "Ngưỡng pin", "Battery threshold"),
                                None,
                                thresh_seg,
                                true,
                                !s.low_battery_alert,
                                true,
                                p,
                            ),
                            v2_pref_row(
                                tr_pair(lang, "Trạng thái sạc", "Charging status"),
                                Some(
                                    tr_pair(
                                        lang,
                                        "Thông báo khi cắm sạc, đầy pin hoặc rút sạc.",
                                        "Notify when charging starts, completes, or disconnects.",
                                    )
                                    .into(),
                                ),
                                s_toggle("v2-set-chg", s.charging_alert, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.settings.charging_alert =
                                                !core.settings.charging_alert;
                                            core.save_settings();
                                            cx.notify();
                                        });
                                    }))
                                    .into_any_element(),
                                false,
                                false,
                                true,
                                p,
                            ),
                        ],
                        false,
                        p,
                    ),
                    v2_pref_group(
                        tr_pair(lang, "Chuột", "Mouse"),
                        vec![v2_pref_row(
                            tr_pair(lang, "Thay đổi DPI", "DPI changes"),
                            Some(
                                tr_pair(
                                    lang,
                                    "Hiện mức nhạy mới khi bạn bấm nút DPI trên chuột.",
                                    "Show the active sensitivity when pressing the mouse DPI button.",
                                )
                                .into(),
                            ),
                            s_toggle("v2-set-dpi-noti", s.dpi_change_alert, true, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.settings.dpi_change_alert =
                                            !core.settings.dpi_change_alert;
                                        core.save_settings();
                                        cx.notify();
                                    });
                                }))
                                .into_any_element(),
                            false,
                            false,
                            false,
                            p,
                        )],
                        true,
                        p,
                    ),
                    v2_pref_group(
                        tr_pair(lang, "Xem thử", "Preview"),
                        vec![v2_pref_row(
                            tr_pair(lang, "Thông báo mẫu", "Sample notification"),
                            Some(
                                tr_pair(
                                    lang,
                                    "Gửi thử một thông báo hệ thống ngay bây giờ.",
                                    "Send a test OS notification right now.",
                                )
                                .into(),
                            ),
                            s_btn("v2-set-test-noti", tr_pair(lang, "Gửi thử", "Send test"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.send_test_dpi_notification(cx);
                                    });
                                    this.studio_toast("Đã gửi thông báo mẫu", cx);
                                }))
                                .into_any_element(),
                            false,
                            false,
                            false,
                            p,
                        )],
                        true,
                        p,
                    ),
                ]
            }
            _ => {
                // Cập nhật
                let (st_text, st_col) = match &snap.update_status {
                    UpdateStatus::Idle => (
                        tr_pair(lang, "Chưa kiểm tra phiên bản mới", "Not checked yet").to_string(),
                        p.sub,
                    ),
                    UpdateStatus::Checking => (
                        tr_pair(lang, "Đang kiểm tra…", "Checking…").to_string(),
                        p.ink,
                    ),
                    UpdateStatus::UpToDate { .. } => (
                        tr_pair(
                            lang,
                            "Bạn đang dùng phiên bản mới nhất.",
                            "You’re up to date.",
                        )
                        .to_string(),
                        p.charge,
                    ),
                    UpdateStatus::Available(r) => {
                        let text = if r.asset_download_url.is_some() {
                            if lang.eq_ignore_ascii_case("en") {
                                format!("Update v{} is available", r.version)
                            } else {
                                format!("Có bản cập nhật v{}", r.version)
                            }
                        } else if lang.eq_ignore_ascii_case("en") {
                            format!(
                                "Update v{} is available, but no package for this OS yet",
                                r.version
                            )
                        } else {
                            format!(
                                "Có bản cập nhật v{}, nhưng chưa có gói cho hệ điều hành này",
                                r.version
                            )
                        };
                        (text, p.deep)
                    }
                    UpdateStatus::Downloading { version } => {
                        (format!("Đang tải v{}…", version), p.deep)
                    }
                    UpdateStatus::InstalledRestarting { version } => {
                        (format!("Đang khởi động lại lên v{}…", version), p.charge)
                    }
                    UpdateStatus::Error(err) => (err.clone(), p.danger),
                };
                let avail = match &snap.update_status {
                    UpdateStatus::Available(r) => Some(r.clone()),
                    _ => None,
                };
                let action_btn: AnyElement = if let Some(rel) = avail.clone()
                    && rel.asset_download_url.is_some()
                {
                    let ver = rel.version.clone();
                    s_btn_primary(
                        "v2-upd-install",
                        if lang.eq_ignore_ascii_case("en") {
                            format!("Install v{}", ver)
                        } else {
                            format!("Cài đặt v{}", ver)
                        },
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let r = rel.clone();
                        this.core.update(cx, |core, cx| {
                            core.trigger_update_install(r, false, cx);
                        });
                    }))
                    .into_any_element()
                } else if avail.is_some() {
                    s_label(
                        tr_pair(
                            lang,
                            "Chưa có gói cho hệ điều hành này",
                            "No package for this OS yet",
                        ),
                        12.0,
                        p.mut_text,
                    )
                    .into_any_element()
                } else {
                    s_btn(
                        "v2-upd-check",
                        tr_pair(lang, "Kiểm tra ngay", "Check now"),
                        p,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.core.update(cx, |core, cx| {
                            core.trigger_update_check(true, cx);
                        });
                    }))
                    .into_any_element()
                };

                let version_card = div()
                    .w_full()
                    .p(px(20.0))
                    .rounded(px(13.0))
                    .bg(p.soft)
                    .flex()
                    .items_center()
                    .gap(px(18.0))
                    .child(s_icon("icons/logo.svg", 46.0, p.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                s_label(format!("GearApp v{}", CURRENT_VERSION), 19.0, p.ink)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(s_label(st_text, 13.0, st_col)),
                    )
                    .child(action_btn)
                    .into_any_element();

                let intervals: [u32; 3] = [1, 6, 24];
                let int_items: Vec<_> = intervals
                    .into_iter()
                    .map(|h| {
                        let lbl = if lang.eq_ignore_ascii_case("en") {
                            format!("{} h", h)
                        } else {
                            format!("{} giờ", h)
                        };
                        s_seg_item(
                            ("v2-upd-int", h as usize),
                            lbl,
                            s.update_check_interval_hours == h,
                            p,
                        )
                        .when(s.auto_check_updates, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.update_check_interval_hours = h;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }))
                        })
                    })
                    .collect();
                let int_seg = div()
                    .w(px(192.0))
                    .child(s_seg_track(p, int_items))
                    .into_any_element();

                let mut out = vec![version_card];
                if let Some(rel) = avail
                    && !rel.notes.trim().is_empty()
                {
                    out.push(
                        div()
                            .w_full()
                            .p(px(12.0))
                            .rounded(px(10.0))
                            .bg(p.inset)
                            .border_1()
                            .border_color(p.edge)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                s_label(
                                    tr_pair(lang, "Ghi chú phát hành", "Release notes"),
                                    12.0,
                                    p.ink,
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(s_label(rel.notes, 11.5, p.sub))
                            .into_any_element(),
                    );
                }
                out.push(v2_pref_group(
                    tr_pair(lang, "Cập nhật tự động", "Automatic updates"),
                    vec![
                        v2_pref_row(
                            tr_pair(
                                lang,
                                "Tự động kiểm tra cập nhật",
                                "Check for updates automatically",
                            ),
                            Some(
                                tr_pair(
                                    lang,
                                    "Kiểm tra định kỳ khi GearApp đang chạy.",
                                    "Periodically check while GearApp is running.",
                                )
                                .into(),
                            ),
                            s_toggle("v2-upd-auto", s.auto_check_updates, true, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.settings.auto_check_updates =
                                            !core.settings.auto_check_updates;
                                        core.last_update_check = Instant::now();
                                        core.save_settings();
                                        cx.notify();
                                    });
                                }))
                                .into_any_element(),
                            false,
                            false,
                            false,
                            p,
                        ),
                        v2_pref_row(
                            tr_pair(lang, "Chu kỳ kiểm tra", "Check interval"),
                            None,
                            int_seg,
                            true,
                            !s.auto_check_updates,
                            true,
                            p,
                        ),
                        v2_pref_row(
                            tr_pair(lang, "Tự tải và cài đặt", "Auto-download and install"),
                            Some(
                                if s.auto_check_updates {
                                    tr_pair(
                                        lang,
                                        "Cài đặt phiên bản mới ngay khi tìm thấy.",
                                        "Install new versions automatically when found.",
                                    )
                                } else {
                                    tr_pair(
                                        lang,
                                        "Bật kiểm tra tự động để sử dụng.",
                                        "Enable automatic checks to use this option.",
                                    )
                                }
                                .into(),
                            ),
                            s_toggle(
                                "v2-upd-autoinst",
                                s.auto_install_updates && s.auto_check_updates,
                                s.auto_check_updates,
                                p,
                            )
                            .when(s.auto_check_updates, |d| {
                                d.on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.settings.auto_install_updates =
                                            !core.settings.auto_install_updates;
                                        core.save_settings();
                                        cx.notify();
                                    });
                                }))
                            })
                            .into_any_element(),
                            true,
                            !s.auto_check_updates,
                            true,
                            p,
                        ),
                    ],
                    false,
                    p,
                ));
                out
            }
        };

        let right_pane = div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .bg(p.paper)
            .child(
                div()
                    .id("v2-set-scroll")
                    .track_scroll(&self.studio.dialog_scroll)
                    .size_full()
                    .overflow_y_scroll()
                    .px(px(if wide { 70.0 } else { 42.0 }))
                    .py(px(if wide { 44.0 } else { 26.0 }))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(if wide { 1020.0 } else { 770.0 }))
                            .flex()
                            .flex_col()
                            .child(
                                s_label(
                                    nav_items[tab.min(2)].1,
                                    if wide { 32.0 } else { 25.0 },
                                    p.ink,
                                )
                                .font_weight(FontWeight::BOLD)
                                .pb(px(if wide {
                                    28.0
                                } else {
                                    20.0
                                })),
                            )
                            .children(content_body),
                    ),
            )
            .child(s_scrollbar(self.studio.dialog_scroll.clone(), p));

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .bg(p.paper)
            .flex()
            .items_stretch()
            .child(nav)
            .child(reveal(
                ("settings-tab", tab),
                Reveal::new(0, 200).offset(8., 0.),
                right_pane,
            ))
            .into_any_element()
    }

    // ── 2. Device Hardware Details Modal (`Thông tin phần cứng`) ─────────────

    fn v2_info_modal(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows: Vec<(String, String)> = Vec::new();
        rows.push((
            tr_pair(lang, "Kết nối", "Connection").into(),
            link_label(dev, lang),
        ));
        if let Some(kb) = &dev.keyboard {
            let proto = match kb.proto {
                KeyboardProtocol::Yc3121 => "YC3121 HE",
                KeyboardProtocol::Ry5088 => "RY5088 HE",
                KeyboardProtocol::RoyalKludge => {
                    if kb.supports_rgb_color {
                        "Royal Kludge RGB"
                    } else {
                        "Royal Kludge Single"
                    }
                }
            };
            rows.push((tr_pair(lang, "Giao thức", "Protocol").into(), proto.into()));
            let layout_s = match kb.layout {
                KeyboardLayoutKind::Layout75 => {
                    tr_pair(lang, "75% · 82 phím + núm xoay", "75% · 82 keys + knob")
                }
                KeyboardLayoutKind::Layout60 => tr_pair(lang, "60% · 61 phím", "60% · 61 keys"),
                KeyboardLayoutKind::Layout75Compact84 => {
                    tr_pair(lang, "75% · 84 phím", "75% · 84 keys")
                }
            };
            rows.push((tr_pair(lang, "Bố cục", "Layout").into(), layout_s.into()));
            if kb.has_hall_effect {
                rows.push((
                    tr_pair(lang, "Hành trình", "Travel").into(),
                    format!(
                        "{:.1}–{:.1} mm · bước {:.2} mm",
                        kb.min_travel_um10 as f32 / 100.0,
                        kb.max_travel_um10 as f32 / 100.0,
                        kb.travel_step_um10 as f32 / 100.0
                    ),
                ));
            }
            if kb.firmware_device_id != 0 {
                rows.push(("Device ID".into(), format!("{}", kb.firmware_device_id)));
            }
        } else {
            rows.push((
                tr_pair(lang, "Cảm biến", "Sensor").into(),
                dev.sensor.label().to_string(),
            ));
            if let Some(dongle_fw) = &dev.dongle_firmware {
                rows.push((
                    tr_pair(lang, "Firmware đầu thu", "Receiver firmware").into(),
                    dongle_fw.clone(),
                ));
            }
        }
        let fw = firmware_label(dev, lang);
        if !fw.is_empty() && fw != "—" {
            rows.push(("Firmware".into(), fw));
        }
        if dev.battery.is_some() {
            rows.push((tr_pair(lang, "Pin", "Battery").into(), battery_text(dev)));
        }

        let did = dev.id.clone();
        self.v2_modal_shell(
            440.0,
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(self.v2_modal_head(display_name(dev), p, cx))
                .child(
                    div()
                        .w_full()
                        .rounded(px(11.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.edge)
                        .flex()
                        .flex_col()
                        .children(rows.into_iter().enumerate().map(|(i, (k, v))| {
                            div()
                                .w_full()
                                .px(px(14.0))
                                .py(px(10.0))
                                .when(i > 0, |d| d.border_t_1().border_color(p.edge))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(s_label(k, 12.5, p.sub))
                                .child(
                                    s_label(v, 12.5, p.ink)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate(),
                                )
                        })),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            s_btn("v2-info-refresh", tr_pair(lang, "Làm mới", "Refresh"), p)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::RefreshDevice {
                                            device_id: did.clone(),
                                        },
                                        cx,
                                    );
                                    this.studio_toast("Đã yêu cầu đọc lại phần cứng", cx);
                                })),
                        )
                        .child(
                            s_btn_primary("v2-info-done", tr_pair(lang, "Đóng", "Close"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.studio.dialog = StudioDialog::None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }

    // ── 3. Disabled / Remapped Keys Modal (`Phím đã tắt / đã đổi`) ───────────

    fn v2_disabled_keys_modal(
        &self,
        dev: &DeviceState,
        kb: &crate::device::KeyboardState,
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
        let mut changed: Vec<(u8, String, [u8; 4], [u8; 4])> = Vec::new();
        for slot in kui::layout_slots(kb) {
            if let Some(cap) = kui::cap_for_slot(kb, slot) {
                let def = kui::default_entry(&cap);
                let cur = layer_map.get(slot as usize).copied().unwrap_or(def);
                if cur != def {
                    changed.push((slot, cap.legend.to_string(), cur, def));
                }
            }
        }
        let did = dev.id.clone();
        let all_restore = changed.clone();

        let list_body: AnyElement = if changed.is_empty() {
            div()
                .py(px(18.0))
                .flex()
                .justify_center()
                .child(s_label(
                    tr_pair(
                        lang,
                        "Chưa có phím nào bị thay đổi trên lớp này.",
                        "No remapped or disabled keys on this layer.",
                    ),
                    12.5,
                    p.sub,
                ))
                .into_any_element()
        } else {
            div()
                .id("v2-disabled-list")
                .w_full()
                .max_h(px(300.0))
                .overflow_y_scroll()
                .rounded(px(10.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.edge)
                .flex()
                .flex_col()
                .children(
                    changed
                        .into_iter()
                        .enumerate()
                        .map(|(i, (slot, name, cur, def))| {
                            let rhs = if cur == [0; 4] {
                                tr_pair(lang, "Vô hiệu hóa", "Disabled").to_string()
                            } else {
                                kui::keymap_entry_label(
                                    cur,
                                    tr_pair(lang, "Vô hiệu hóa", "Disabled"),
                                )
                            };
                            let did_i = did.clone();
                            div()
                                .w_full()
                                .px(px(12.0))
                                .py(px(9.0))
                                .when(i > 0, |d| d.border_t_1().border_color(p.edge))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    s_label(format!("{}  →  {}", name, rhs), 12.5, p.ink)
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .child(
                                    s_btn(
                                        ("v2-restore-one", i),
                                        tr_pair(lang, "Khôi phục", "Restore"),
                                        p,
                                    )
                                    .h(px(26.0))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let cmd = if active_layer == 1 {
                                                DeviceCommand::KbSetFnKeyBinding {
                                                    device_id: did_i.clone(),
                                                    matrix_index: slot,
                                                    entry: def,
                                                }
                                            } else {
                                                DeviceCommand::KbSetKeyBinding {
                                                    device_id: did_i.clone(),
                                                    matrix_index: slot,
                                                    entry: def,
                                                }
                                            };
                                            this.send(cmd, cx);
                                        },
                                    )),
                                )
                        }),
                )
                .into_any_element()
        };

        self.v2_modal_shell(
            440.0,
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(self.v2_modal_head(
                    tr_pair(lang, "Phím đã tắt / đã đổi", "Disabled / remapped keys"),
                    p,
                    cx,
                ))
                .child(s_label(
                    if active_layer == 1 {
                        tr_pair(lang, "Lớp Fn", "Fn layer")
                    } else {
                        tr_pair(lang, "Lớp chính (L0)", "Main layer (L0)")
                    },
                    12.0,
                    p.sub,
                ))
                .child(list_body)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(if !all_restore.is_empty() {
                            s_btn_danger(
                                "v2-restore-all",
                                tr_pair(lang, "Khôi phục tất cả", "Restore all"),
                                p,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                for &(slot, _, _, def) in &all_restore {
                                    let cmd = if active_layer == 1 {
                                        DeviceCommand::KbSetFnKeyBinding {
                                            device_id: did.clone(),
                                            matrix_index: slot,
                                            entry: def,
                                        }
                                    } else {
                                        DeviceCommand::KbSetKeyBinding {
                                            device_id: did.clone(),
                                            matrix_index: slot,
                                            entry: def,
                                        }
                                    };
                                    this.send(cmd, cx);
                                }
                                this.studio_toast("Đã khôi phục tất cả phím", cx);
                            }))
                            .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            s_btn_primary("v2-dis-close", tr_pair(lang, "Đóng", "Close"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.studio.dialog = StudioDialog::None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }

    // ── 4. Per-Topic `?` Explainer Modal (All 17 Topics) ─────────────────────

    fn v2_explainer_modal(
        &self,
        topic: HelpTopic,
        dev: Option<&DeviceState>,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Dynamic behavior explainers (DKS / Mod-Tap / Toggle) reflect the currently selected key!
        if matches!(
            topic,
            HelpTopic::Dks | HelpTopic::ModTap | HelpTopic::Toggle
        ) {
            return self.v2_behavior_explainer_modal(topic, dev, p, wide, lang, cx);
        }

        let cur_hz = dev
            .map(|d| {
                d.keyboard
                    .as_ref()
                    .map(|k| k.polling_rate_hz)
                    .unwrap_or(d.settings.polling_rate_hz)
            })
            .unwrap_or(1000)
            .max(125);
        let cycle_ms = 1000.0 / cur_hz as f32;

        let (title, desc, tip): (String, String, String) = match topic {
            HelpTopic::Act => (
                tr_pair(lang, "Khi nào máy nhận phím?", "When does a key register?").into(),
                tr_pair(
                    lang,
                    "Điểm nhận là độ sâu mà máy bắt đầu tính một lần nhấn. Vạch cam càng gần đầu hành trình, bạn càng ít phải nhấn sâu.",
                    "Actuation is the depth where a press registers. A line closer to the top takes less travel.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Thử 2.0 mm khi gõ văn bản. Nếu muốn chạm nhẹ đã nhận, thử 0.5 mm rồi bấm Nhấn thử.",
                    "Try 2.0 mm for typing. For a lighter touch, try 0.5 mm and click Simulate.",
                )
                .into(),
            ),
            HelpTopic::Rt => (
                "Rapid Trigger".into(),
                tr_pair(
                    lang,
                    "Sau lần nhận đầu tiên, cảm biến đo quãng đường bạn vừa nhấc lên hoặc nhấn xuống. Bạn không cần đưa phím về vị trí ban đầu giữa hai lần nhấn.",
                    "After the first press, the switch tracks relative lift and press distance so you can repeat without returning to the top.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Ví dụ với ngưỡng 0.2 mm: nhấn đến 3.0 mm rồi nhấc lên 2.8 mm để nhả, nhấn xuống lại 3.0 mm để nhận ngay.",
                    "At 0.2 mm: press to 3.0 mm, lift to 2.8 mm to release, then press down 0.2 mm to reactivate.",
                )
                .into(),
            ),
            HelpTopic::Socd => (
                "SOCD / Snap Tap".into(),
                tr_pair(
                    lang,
                    "Khi hai phím đối hướng cùng được giữ, chỉ phím nhấn sau có hiệu lực. Ví dụ đang đi trái bằng A rồi nhấn D, nhân vật lập tức chuyển sang phải.",
                    "When two opposing directions are held together, the most recent press wins immediately.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Chỉ bật nếu trò chơi hoặc giải đấu bạn tham gia cho phép ưu tiên hướng cuối.",
                    "Only enable this when permitted by your game or tournament rules.",
                )
                .into(),
            ),
            HelpTopic::Dead => (
                tr_pair(lang, "Vùng chết", "Dead zones").into(),
                tr_pair(
                    lang,
                    "Đoạn hành trình sát đáy hoặc sát đỉnh mà cảm biến bỏ qua. Tăng nhẹ nếu phím tự nhấp nháy khi bạn vẫn đang giữ yên.",
                    "Small ranges near the bottom or top ignored by the sensor to prevent flicker while holding steady.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Vùng chết quá lớn làm ngắn hành trình hữu ích. Nên bắt đầu từ giá trị nhỏ (0.1 mm).",
                    "Large dead zones shorten usable travel. Start with a small value like 0.1 mm.",
                )
                .into(),
            ),
            HelpTopic::Preset => (
                tr_pair(lang, "Cấu hình nhanh và chế độ từ", "Presets & magnetic modes").into(),
                tr_pair(
                    lang,
                    "Cả hai đều đặt lại điểm nhận và Rapid Trigger trên toàn bàn phím. Khi bạn chỉnh riêng từng phím, bàn phím tự chuyển sang Tùy chỉnh.",
                    "Both apply actuation and Rapid Trigger globally. Editing individual keys switches to Custom.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Êm ái (2.0 mm) phù hợp gõ chữ; Nhạy (0.5 mm) phản hồi sớm; Gaming bật thêm Rapid Trigger.",
                    "Soft (2.0 mm) suits typing; Sensitive (0.5 mm) triggers early; Gaming adds Rapid Trigger.",
                )
                .into(),
            ),
            HelpTopic::Layer => (
                tr_pair(lang, "Hai lớp phím", "Two key layers").into(),
                tr_pair(
                    lang,
                    "Lớp chính dùng khi bấm bình thường. Lớp Fn chỉ kích hoạt khi bạn giữ phím Fn, mỗi lớp lưu cách gán độc lập.",
                    "The main layer is active normally. Hold Fn to access separate assignments on the Fn layer.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Ví dụ: giữ nguyên F1 ở lớp chính và gán Tắt âm cho F1 ở lớp Fn.",
                    "Example: keep F1 on the main layer and bind Mute to Fn + F1.",
                )
                .into(),
            ),
            HelpTopic::Dpi => (
                tr_pair(lang, "DPI thay đổi điều gì?", "What does DPI change?").into(),
                tr_pair(
                    lang,
                    "Cùng một quãng rê chuột, DPI cao hơn gửi nhiều tín hiệu di chuyển hơn nên con trỏ đi xa hơn.",
                    "Higher DPI sends more movement counts for the same physical travel, moving the pointer farther.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Chọn một mức để kích hoạt ngay. Nút DPI trên chuột sẽ xoay vòng qua các mức đã bật.",
                    "Select any stage to activate it now. The mouse DPI button cycles through active stages.",
                )
                .into(),
            ),
            HelpTopic::Hz => (
                tr_pair(lang, "Tần số quét", "Polling rate").into(),
                tr_pair(
                    lang,
                    "Số lần thiết bị gửi dữ liệu trạng thái về máy tính mỗi giây. Tần số càng cao, độ trễ giữa hai gói càng nhỏ.",
                    "How many times per second the device reports to your computer. Higher rates lower input intervals.",
                )
                .into(),
                if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "At {} Hz each report cycle takes {:.3} ms. Higher rates consume more battery.",
                        fmt_num(cur_hz),
                        cycle_ms
                    )
                } else {
                    format!(
                        "Ở {} Hz, mỗi chu kỳ dài {:.3} ms. Tần số 4K–8K giúp mượt hơn nhưng tốn pin hơn.",
                        fmt_num(cur_hz),
                        cycle_ms
                    )
                },
            ),
            HelpTopic::Lod => (
                tr_pair(lang, "Nhấc chuột khỏi bàn (LOD)", "Lift-off distance (LOD)").into(),
                tr_pair(
                    lang,
                    "LOD là độ cao mà cảm biến ngừng theo dõi khi bạn nhấc chuột. LOD thấp hạn chế lệch tâm ngắm khi nhấc đặt lại chuột.",
                    "LOD is the height where tracking cuts off when lifting. Lower LOD reduces cursor drift when repositioning.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Nếu cảm biến bị mất dấu trên lót chuột của bạn, hãy tăng LOD lên từng nấc nhỏ.",
                    "If tracking skips on your mousepad, raise LOD one step at a time.",
                )
                .into(),
            ),
            HelpTopic::Debounce => (
                tr_pair(lang, "Lọc tín hiệu nhấp (Debounce)", "Debounce filter").into(),
                tr_pair(
                    lang,
                    "Công tắc chuột có thể nảy tiếp điểm khi bấm một lần. Độ trễ lọc giúp bỏ qua các xung nhiễu thừa trong vài mili giây.",
                    "Switches can bounce briefly on click. Debounce filters stray duplicate signals within a few milliseconds.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Nếu một lần bấm bị nhận thành hai (double-click), hãy tăng nhẹ Debounce rồi thử lại ở mục Kiểm tra.",
                    "If single clicks register twice, raise debounce slightly and retest in the Tester tab.",
                )
                .into(),
            ),
            HelpTopic::Motion => (
                "Motion Sync".into(),
                tr_pair(
                    lang,
                    "Chuột đọc cảm biến nhiều lần giữa hai lần gửi dữ liệu. Motion Sync căn thời điểm lấy mẫu trùng nhịp gửi USB để chuyển động đều đặn hơn.",
                    "Motion Sync aligns sensor sampling with USB polling intervals for smoother, more consistent motion timing.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Mỗi chấm tròn là một mẫu cảm biến; các vạch đứng là lúc chuột gửi báo cáo về máy.",
                    "Each dot represents a sensor sample; vertical lines mark USB report intervals.",
                )
                .into(),
            ),
            HelpTopic::Ripple => (
                tr_pair(lang, "Lọc rung (Ripple Control)", "Ripple Control").into(),
                tr_pair(
                    lang,
                    "Làm mượt các dao động siêu nhỏ trên đường rê ở DPI rất cao trong khi vẫn giữ nguyên đường cong của tay bạn.",
                    "Smooths micro-jitter at very high DPI while preserving the overall curve of your hand motion.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Bật nếu con trỏ hơi rung ở DPI cao; tắt nếu bạn muốn tín hiệu thô tuyệt đối khi ngắm bắn.",
                    "Try enabling at high DPI if tracking jitters; turn off for raw unfiltered aim.",
                )
                .into(),
            ),
            HelpTopic::Snap => (
                tr_pair(lang, "Gióng thẳng (Angle Snapping)", "Angle Snapping").into(),
                tr_pair(
                    lang,
                    "Khi bạn rê gần ngang hoặc gần dọc, cảm biến tự kéo nhẹ đường đi về trục thẳng hơn.",
                    "When moving nearly horizontally or vertically, the sensor nudges tracking toward a straight axis.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Hữu ích khi vẽ đường thẳng trong thiết kế. Nên tắt khi chơi game FPS để giữ trọn điều chỉnh nhỏ.",
                    "Helpful for drawing straight lines; keep off in FPS games to preserve micro-adjustments.",
                )
                .into(),
            ),
            HelpTopic::Range => (
                tr_pair(lang, "Chế độ tầm xa (Ultra Long Range)", "Ultra Long Range").into(),
                tr_pair(
                    lang,
                    "Tăng công suất thu phát không dây khi chuột đặt xa đầu thu 2.4 GHz hoặc có nhiều vật cản.",
                    "Boosts wireless radio stability when the mouse is farther from the 2.4 GHz receiver.",
                )
                .into(),
                tr_pair(
                    lang,
                    "Ưu tiên đặt đầu thu gần chuột hơn bằng cáp nối dài; bật chế độ này nếu vẫn cần khoảng cách xa.",
                    "Placing the receiver closer is best; turn this on when you must sit farther away.",
                )
                .into(),
            ),
            _ => (String::new(), String::new(), String::new()),
        };

        self.help_card(
            title,
            explainer_figure_canvas(topic, dev, p, lang),
            desc,
            tip,
            StudioStyle { p, wide, lang },
            cx,
        )
    }

    fn v2_behavior_explainer_modal(
        &self,
        topic: HelpTopic,
        dev: Option<&DeviceState>,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kb = dev.and_then(|d| d.keyboard.as_ref());
        let single_slot = if self.kb_selection.len() == 1 {
            Some(self.kb_selection[0])
        } else {
            None
        };
        let key_name = match (kb, single_slot) {
            (Some(k), Some(s)) => kui::cap_for_slot(k, s)
                .map(|c| c.legend.to_string())
                .unwrap_or_else(|| "K".into()),
            _ => "K".into(),
        };
        let type_name = match topic {
            HelpTopic::Dks => "DKS",
            HelpTopic::ModTap => "Mod-Tap",
            _ => "Toggle",
        };
        let title = if single_slot.is_some() {
            if lang.eq_ignore_ascii_case("en") {
                format!("{} · Key {}", type_name, key_name)
            } else {
                format!("{} · Phím {}", type_name, key_name)
            }
        } else if lang.eq_ignore_ascii_case("en") {
            format!("{} · Example with K", type_name)
        } else {
            format!("{} · Ví dụ với phím K", type_name)
        };

        let (visual, desc, tip): (AnyElement, String, String) = match topic {
            HelpTopic::Dks => {
                let (deep_um10, actions, has_any) = if let (Some(k), Some(s)) = (kb, single_slot) {
                    let cfg = k.keys.get(s as usize).copied().unwrap_or_default();
                    let sub =
                        |i: usize| k.sub_keymaps[i].get(s as usize).copied().unwrap_or([0; 4]);
                    let arr = [sub(0), sub(1), sub(2), sub(3)];
                    let any = cfg.mode == 2 && arr.iter().any(|a| *a != [0; 4]);
                    let deep = if cfg.mode == 2 {
                        cfg.dks_travel_um10
                    } else {
                        300
                    };
                    (deep, arr, any)
                } else {
                    (300, [[0; 4]; 4], false)
                };
                let deep_txt = format!("{:.1} mm", deep_um10 as f32 / 100.0);
                let stages = [
                    tr_pair(lang, "Nhấn nông", "Light press"),
                    tr_pair(lang, "Nhấn sâu", "Deep press"),
                    tr_pair(lang, "Nhả sâu", "Deep release"),
                    tr_pair(lang, "Nhả nông", "Light release"),
                ];
                let unused = tr_pair(lang, "Bỏ qua", "Skipped");
                let display_vals: [String; 4] = if has_any {
                    [0, 1, 2, 3].map(|i| {
                        if actions[i] == [0; 4] {
                            unused.into()
                        } else {
                            kui::keymap_entry_label(actions[i], unused)
                        }
                    })
                } else {
                    [
                        key_name.clone(),
                        "Shift".into(),
                        unused.into(),
                        unused.into(),
                    ]
                };

                let vis =
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .when(!has_any, |d| {
                            d.child(
                                s_label(tr_pair(lang, "Ví dụ minh họa", "Example"), 11.0, p.deep)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                        })
                        .child(v2_dks_plot_canvas(
                            deep_um10 as f32 / 100.0,
                            deep_txt.clone(),
                            lang,
                            p,
                        ))
                        .child(div().w_full().grid().grid_cols(2).gap(px(6.0)).children(
                            (0..4).map(|i| {
                                div()
                                    .p(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.edge)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(s_label(
                                        format!("{}. {}", i + 1, stages[i]),
                                        11.5,
                                        p.sub,
                                    ))
                                    .child(
                                        s_label(display_vals[i].clone(), 11.5, p.ink)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                            }),
                        ))
                        .into_any_element();

                let d_txt = if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "Press {} through points 1 and 2, then release through 3 and 4. Only assigned points emit a command.",
                        key_name
                    )
                } else {
                    format!(
                        "Nhấn {} xuống để đi qua mốc 1 rồi 2. Thả tay để đi ngược qua mốc 3 rồi 4. Mỗi mốc chỉ gửi lệnh nếu bạn đã gán phím.",
                        key_name
                    )
                };
                let t_txt = if lang.eq_ignore_ascii_case("en") && has_any {
                    format!(
                        "Release before {deep_txt} to skip the two deep actions at points 2 and 3."
                    )
                } else if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "This example sends {key_name} on a shallow press and Shift at {deep_txt}. No actions are assigned yet."
                    )
                } else if has_any {
                    format!(
                        "Nếu nhả trước khi chạm {}, bạn sẽ bỏ qua cả hai mốc sâu 2 và 3.",
                        deep_txt
                    )
                } else {
                    format!(
                        "Ví dụ trên gửi {} khi nhấn nông và Shift khi nhấn sâu đến {}. Bạn chưa gán lệnh nào.",
                        key_name, deep_txt
                    )
                };
                (vis, d_txt, t_txt)
            }
            HelpTopic::ModTap => {
                let (tap_s, hold_s, ms) = if let (Some(k), Some(s)) = (kb, single_slot) {
                    let cfg = k.keys.get(s as usize).copied().unwrap_or_default();
                    if cfg.mode == 3 {
                        let hold = k.sub_keymaps[0]
                            .get(s as usize)
                            .copied()
                            .unwrap_or([0, 0, 225, 0]);
                        let tap = k.sub_keymaps[1]
                            .get(s as usize)
                            .copied()
                            .unwrap_or([0, 0, 4, 0]);
                        (
                            kui::keymap_entry_label(tap, "A"),
                            kui::keymap_entry_label(hold, "Shift"),
                            cfg.mt_time_ms.clamp(50, 1000),
                        )
                    } else {
                        (key_name.clone(), "Shift".into(), 180)
                    }
                } else {
                    ("A".into(), "Shift".into(), 180)
                };

                let vis = div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(11.0))
                    .bg(p.inset)
                    .border_1()
                    .border_color(p.edge)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(s_label(
                                tr_pair(lang, "Ngưỡng thời gian", "Hold threshold"),
                                11.5,
                                p.sub,
                            ))
                            .child(
                                s_label(format!("{} ms", ms), 12.0, p.deep)
                                    .font_weight(FontWeight::BOLD),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                s_label(tr_pair(lang, "Bấm nhanh", "Tap"), 12.0, p.ink).w(px(74.0)),
                            )
                            .child(div().w(px(78.0)).h(px(10.0)).rounded_full().bg(p.accent))
                            .child(div().flex_1())
                            .child(key_cap_box(tap_s.clone(), true, p)),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                s_label(tr_pair(lang, "Giữ lâu", "Hold"), 12.0, p.ink).w(px(74.0)),
                            )
                            .child(div().w(px(164.0)).h(px(10.0)).rounded_full().bg(p.primary))
                            .child(div().flex_1())
                            .child(key_cap_box(hold_s.clone(), false, p)),
                    )
                    .into_any_element();

                let d_txt = format!(
                    "Thời gian bạn giữ {} quyết định máy nhận phím nào. Quá ngưỡng {} ms sẽ chuyển từ bấm nhanh sang giữ lâu.",
                    key_name, ms
                );
                let t_txt = format!(
                    "Thả trước {} ms để gửi {}. Giữ từ {} ms trở lên để gửi {}.",
                    ms, tap_s, ms, hold_s
                );
                if lang.eq_ignore_ascii_case("en") {
                    (
                        vis,
                        format!("How long you hold {key_name} determines which key is sent."),
                        format!(
                            "Release before {ms} ms to send {tap_s}. Hold for {ms} ms or longer to send {hold_s}."
                        ),
                    )
                } else {
                    (vis, d_txt, t_txt)
                }
            }
            _ => {
                let hold_mode = kb
                    .and_then(|k| single_slot.and_then(|s| k.keys.get(s as usize)))
                    .is_some_and(|c| c.mode == 4);
                let seq = if hold_mode {
                    [
                        (
                            tr_pair(lang, "Nhấn xuống", "Press"),
                            tr_pair(lang, "Đang giữ", "Held"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Giữ tay", "Keep holding"),
                            tr_pair(lang, "Đang giữ", "Held"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Thả tay", "Lift"),
                            tr_pair(lang, "Đã nhả", "Released"),
                            false,
                        ),
                    ]
                } else {
                    [
                        (
                            tr_pair(lang, "Bấm lần 1", "First press"),
                            tr_pair(lang, "Đang giữ", "Held"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Thả tay", "Lift"),
                            tr_pair(lang, "Vẫn giữ", "Still held"),
                            true,
                        ),
                        (
                            tr_pair(lang, "Bấm lần 2", "Second press"),
                            tr_pair(lang, "Đã nhả", "Released"),
                            false,
                        ),
                    ]
                };

                let vis = div()
                    .w_full()
                    .p(px(12.0))
                    .rounded(px(11.0))
                    .bg(p.inset)
                    .border_1()
                    .border_color(p.edge)
                    .grid()
                    .grid_cols(3)
                    .gap(px(8.0))
                    .children(seq.into_iter().map(|(step_l, state_l, on)| {
                        div()
                            .p(px(10.0))
                            .rounded(px(9.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(if on { p.accent.alpha(0.5) } else { p.edge })
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .child(s_label(step_l, 11.0, p.sub))
                            .child(key_cap_box(key_name.clone(), on, p))
                            .child(
                                s_label(state_l, 11.5, if on { p.deep } else { p.mut_text })
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                    }))
                    .into_any_element();

                let d_txt = if lang.eq_ignore_ascii_case("en") && hold_mode {
                    format!(
                        "{key_name} is active only while you hold it down. Lift your finger to release it."
                    )
                } else if lang.eq_ignore_ascii_case("en") {
                    format!(
                        "Press {key_name} once to keep it active after lifting your finger. Press again to release it."
                    )
                } else if hold_mode {
                    format!(
                        "Ở chế độ Nhấn giữ, máy chỉ nhận {} trong lúc bạn giữ phím. Thả tay là dừng ngay.",
                        key_name
                    )
                } else {
                    format!(
                        "Bấm {} một lần rồi thả tay: máy vẫn giữ tín hiệu {} như khi bạn đè phím. Bấm lần nữa để nhả.",
                        key_name, key_name
                    )
                };
                let t_txt = if hold_mode {
                    tr_pair(
                        lang,
                        "Nếu muốn thả tay mà vẫn giữ tín hiệu, chọn Bật / tắt.",
                        "Choose Toggle to keep the key active after lifting your finger.",
                    )
                    .into()
                } else {
                    tr_pair(
                        lang,
                        "Nếu muốn dừng ngay khi thả tay, chọn Nhấn giữ.",
                        "Choose Hold to stop as soon as you lift your finger.",
                    )
                    .into()
                };
                (vis, d_txt, t_txt)
            }
        };

        self.help_card(title, visual, desc, tip, StudioStyle { p, wide, lang }, cx)
    }

    fn help_card(
        &self,
        title: String,
        visual: AnyElement,
        desc: String,
        tip: String,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        self.v2_modal_shell(
            if wide { 512.0 } else { 446.0 },
            div()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(self.v2_modal_head(title, p, cx))
                .child(visual)
                .child(
                    s_label(desc, if wide { 15. } else { 13.5 }, p.sub).line_height(px(if wide {
                        23.
                    } else {
                        21.
                    })),
                )
                .child(
                    div()
                        .w_full()
                        .pt(px(12.))
                        .border_t_1()
                        .border_color(p.edge)
                        .child(
                            s_label(tip, if wide { 14. } else { 12.5 }, p.mut_text)
                                .line_height(px(if wide { 21. } else { 19. })),
                        ),
                )
                .child(
                    div().w_full().flex().justify_end().mt(px(3.)).child(
                        s_btn_primary("v2-help-ok", tr_pair(lang, "Đã hiểu", "Got it"), p)
                            .on_click(cx.listener(|this, _, _, cx| this.close_studio_dialog(cx))),
                    ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }

    // ── 5. Contextual Walkthrough Tour (`Hướng dẫn`) ─────────────────────────

    pub(super) fn tour_step(
        &self,
        snap: &Snapshot,
        step: usize,
        lang: &str,
    ) -> (TourTarget, &'static str, &'static str, usize, usize) {
        use TourTarget::*;
        let tr = |vi: &'static str, en: &'static str| tr_pair(lang, vi, en);
        let Some(dev) = snap.selected.as_ref() else {
            return (
                Connect,
                tr("Kết nối thiết bị", "Connect your device"),
                tr(
                    "Cắm chuột hoặc bàn phím rồi bấm Quét lại. Bạn cũng có thể chọn Xem thử Demo để khám phá sáu thiết bị mẫu.",
                    "Connect a mouse or keyboard and rescan, or try Demo to explore six sample devices.",
                ),
                0,
                1,
            );
        };
        let devices = (
            Devices,
            tr("Chọn thiết bị", "Choose a device"),
            tr(
                "Chọn chuột hoặc bàn phím bên trái. Trong Demo, bạn có thể thử các thiết lập mà không ghi vào thiết bị thật.",
                "Choose a mouse or keyboard on the left. Demo lets you try settings without writing to hardware.",
            ),
        );
        let tools = (
            Tools,
            tr("Chọn việc cần làm", "Pick a tool"),
            tr(
                "Dùng thanh dưới cùng để đổi công cụ. Bảng bên phải sẽ hiện các tùy chọn phù hợp với thiết bị.",
                "Choose a tool below to change the controls on the right.",
            ),
        );
        let inspector = (
            Inspector,
            tr("Chỉnh ngay tại đây", "Edit in place"),
            if dev
                .keyboard
                .as_ref()
                .is_some_and(|k| k.proto == KeyboardProtocol::RoyalKludge)
            {
                tr(
                    "Các tùy chọn của công cụ nằm ở đây. Bấm Thông tin để xem phiên bản phần cứng.",
                    "Adjust this tool here. Open Details for hardware information.",
                )
            } else {
                tr(
                    "Đổi hồ sơ ở trên để lưu các thiết lập khác nhau. Bấm dấu hỏi cạnh tên tính năng để xem ví dụ.",
                    "Switch profiles at the top to keep different setups. Open the question marks for examples.",
                )
            },
        );
        let steps = match self.studio.tool {
            StudioTool::Key => [
                (
                    Preview,
                    tr("Chọn phím cần chỉnh", "Choose keys"),
                    tr(
                        "Bấm một phím hoặc giữ Shift để chọn nhiều phím. Các phím màu cam sẽ cùng nhận thay đổi.",
                        "Select one key or Shift-click several. Orange keys share your edits.",
                    ),
                ),
                (
                    Actuation,
                    tr("Chọn độ sâu cần nhấn", "Set the trigger depth"),
                    tr(
                        "Sau khi chọn phím, kéo thanh sang trái để phím nhận sớm hơn. Thử 2 mm khi gõ văn bản hoặc 0,5 mm khi chơi game.",
                        "After selecting keys, drag left for a lighter touch. Try 2 mm for typing or 0.5 mm for games.",
                    ),
                ),
                (
                    Lab,
                    tr("Xem lúc máy nhận phím", "See when it registers"),
                    tr(
                        "Quan sát mũi tên đi qua vạch cam. Sau khi kết thúc hướng dẫn, bạn có thể kéo nắp phím xuống để thử mà không đổi cài đặt.",
                        "Watch the arrow cross the orange line. After the tour, drag the keycap to test without changing settings.",
                    ),
                ),
                (
                    RapidTrigger,
                    tr("Nhả nhanh để nhấn lại", "Release and repeat"),
                    tr(
                        "Rapid Trigger cho phép nhấn lại sau khi nhấc nhẹ. Bấm dấu hỏi cạnh tên để xem ví dụ.",
                        "Rapid Trigger lets you press again after a small lift. Open the question mark for an example.",
                    ),
                ),
            ],
            StudioTool::Extra => [
                (
                    Preview,
                    tr("Chọn đúng một phím", "Pick one key"),
                    tr(
                        "Chọn một phím trên sơ đồ. Mỗi thiết lập nâng cao chỉ áp dụng cho phím đó.",
                        "Choose one key on the board. Only that key will change.",
                    ),
                ),
                (
                    Inspector,
                    tr("Chọn cách hoạt động", "Choose a behavior"),
                    tr(
                        "DKS dựa vào độ sâu, Mod-Tap dựa vào thời gian giữ, Toggle dựa vào từng lần bấm. Bấm dấu hỏi để xem ví dụ.",
                        "DKS uses depth, Mod-Tap uses hold time and Toggle uses successive presses. Open a question mark for examples.",
                    ),
                ),
                (
                    SavedKeys,
                    tr("Tìm lại phím đã chỉnh", "Find configured keys"),
                    tr(
                        "Chọn một phím đã thiết lập bên dưới sơ đồ để xem lại hoặc xóa cấu hình nâng cao.",
                        "Use the shortcuts below the board to revisit configured keys.",
                    ),
                ),
                tools,
            ],
            _ => {
                let body = if !dev.is_keyboard() {
                    if snap.settings.show_3d_models && snap.mouse_models.contains_key(&dev.id) {
                        tr(
                            "Kéo để xoay, nhấp đúp để về góc ban đầu. Chọn một nút trên thân chuột để đổi chức năng.",
                            "Drag to rotate and double-click to reset. Select a mouse button to change its assignment.",
                        )
                    } else {
                        tr(
                            "Bạn đang xem ảnh 2D. Mở Gán nút bên dưới để đổi chức năng từng nút chuột.",
                            "In 2D mode, use Buttons below to change assignments.",
                        )
                    }
                } else if self.studio.tool == StudioTool::Light {
                    tr(
                        "Xem trước hiệu ứng trên bàn phím. Dùng bảng bên phải để đổi hiệu ứng và độ sáng.",
                        "Preview the lighting on the keyboard. Use the panel on the right to adjust the effect and brightness.",
                    )
                } else if self.studio.tool == StudioTool::Perf {
                    tr(
                        "Kiểm tra bố cục bàn phím ở đây. Các tùy chọn hiệu suất áp dụng cho cả bàn phím.",
                        "Check the layout here. Performance settings apply to the entire keyboard.",
                    )
                } else {
                    tr(
                        "Chọn phím trên sơ đồ rồi gán chức năng ở bảng bên phải.",
                        "Select a key on the board and assign its action in the right panel.",
                    )
                };
                let controls = if self.studio.tool == StudioTool::Dpi {
                    (
                        Dpi,
                        tr("Chỉnh độ nhạy", "Adjust sensitivity"),
                        tr(
                            "DPI càng cao, con trỏ đi càng xa với cùng một lần rê chuột. Kéo thanh hoặc nhập số để chỉnh mức đang dùng.",
                            "Higher DPI moves the pointer farther for the same motion. Drag the slider or enter a value.",
                        ),
                    )
                } else {
                    inspector
                };
                [
                    devices,
                    (Preview, tr("Thử trên mô hình", "Try the preview"), body),
                    controls,
                    tools,
                ]
            }
        };
        let cur = step.min(steps.len() - 1);
        let (target, title, body) = steps[cur];
        (target, title, body, cur, steps.len())
    }

    fn v2_walkthrough_modal(
        &self,
        snap: &Snapshot,
        step: usize,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (target, title, body, cur, total) = self.tour_step(snap, step, lang);
        let last = cur + 1 == total;
        let mut card =
            reveal(
                ("tour-enter", cur),
                Reveal::new(0, 220).offset(0., 8.),
                div()
                    .id("tour-card")
                    .w(px(if wide { 384.0 } else { 308.0 }))
                    .p(px(if wide { 23.0 } else { 18.0 }))
                    .bg(p.paper)
                    .rounded(px(17.0))
                    .shadow(card_shadow(p))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                s_label(
                                    format!(
                                        "{} {} / {}",
                                        tr_pair(lang, "Bước", "Step"),
                                        cur + 1,
                                        total
                                    ),
                                    12.0,
                                    p.deep,
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(div().flex().gap(px(4.0)).children((0..total).map(|i| {
                                div().w(px(15.0)).h(px(5.0)).rounded_full().bg(if i == cur {
                                    p.accent
                                } else {
                                    p.edge
                                })
                            }))),
                    )
                    .child(
                        s_label(title, if wide { 19.0 } else { 17.0 }, p.ink)
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(
                        s_label(body, if wide { 14.0 } else { 13.0 }, p.sub)
                            .line_height(px(if wide { 22.0 } else { 20.0 })),
                    )
                    .child(
                        div()
                            .mt(px(10.0))
                            .flex()
                            .gap(px(6.0))
                            .items_center()
                            .when(!last, |d| {
                                d.child(
                                    div()
                                        .id("v2-tour-skip")
                                        .cursor_pointer()
                                        .px(px(3.0))
                                        .py(px(7.0))
                                        .hover(move |s| s.bg(p.hover))
                                        .rounded(px(6.0))
                                        .child(s_label(
                                            tr_pair(lang, "Bỏ qua", "Skip"),
                                            12.0,
                                            p.mut_text,
                                        ))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_studio_dialog(cx)
                                        })),
                                )
                            })
                            .child(div().flex_1())
                            .when(cur > 0, |d| {
                                d.child(
                                    s_btn("v2-tour-prev", tr_pair(lang, "Quay lại", "Back"), p)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.studio.dialog =
                                                StudioDialog::Walkthrough { step: cur - 1 };
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                s_btn_primary(
                                    "v2-tour-next",
                                    if last {
                                        tr_pair(lang, "Hoàn tất", "Finish")
                                    } else {
                                        tr_pair(lang, "Tiếp theo", "Next")
                                    },
                                    p,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if last {
                                            this.close_studio_dialog(cx);
                                        } else {
                                            this.studio.dialog =
                                                StudioDialog::Walkthrough { step: cur + 1 };
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                    ),
            );
        let anchor = self.studio.tour_bounds.clone();
        let scroll = self.studio.inspector_scroll.clone();
        let overlay = canvas(
            move |bounds, window, cx| {
                let mut focus = anchor.get();
                if matches!(
                    target,
                    TourTarget::Dpi | TourTarget::Actuation | TourTarget::RapidTrigger
                ) && let Some(rect) = focus
                {
                    let panel = scroll.bounds();
                    let old = scroll.offset();
                    let y = (old.y + panel.top() + px(10.0) - rect.top())
                        .clamp(-scroll.max_offset().y, px(0.0));
                    if (y - old.y).abs() > px(0.5) {
                        scroll.set_offset(point(old.x, y));
                        window.request_animation_frame();
                    }
                    focus = Some(rect.intersect(&panel));
                }
                let focus = focus
                    .filter(|r| !r.is_empty())
                    .map(|r| r.dilate(px(4.0)).intersect(&bounds.dilate(px(-2.0))));
                let card_size = card.layout_as_root(
                    bounds.size.map(gpui::AvailableSpace::Definite),
                    window,
                    cx,
                );
                let origin = tour_position(bounds, focus, card_size);
                card.prepaint_at(origin, window, cx);
                (focus, card)
            },
            move |bounds, (focus, mut card), window, cx| {
                let shade = rgb(0x071812).alpha(0.60);
                if let Some(r) = focus {
                    for (x, y, w, h) in [
                        (
                            bounds.left(),
                            bounds.top(),
                            bounds.size.width,
                            r.top() - bounds.top(),
                        ),
                        (
                            bounds.left(),
                            r.bottom(),
                            bounds.size.width,
                            bounds.bottom() - r.bottom(),
                        ),
                        (
                            bounds.left(),
                            r.top(),
                            r.left() - bounds.left(),
                            r.size.height,
                        ),
                        (
                            r.right(),
                            r.top(),
                            bounds.right() - r.right(),
                            r.size.height,
                        ),
                    ] {
                        window.paint_quad(gpui::fill(Bounds::new(point(x, y), size(w, h)), shade));
                    }
                    window.paint_quad(
                        gpui::fill(r, Rgba::default())
                            .border_widths(px(2.))
                            .border_color(p.accent)
                            .corner_radii(px(12.)),
                    );
                } else {
                    window.paint_quad(gpui::fill(bounds, shade));
                }
                card.paint(window, cx);
            },
        )
        .size_full();
        div()
            .id("v2-tour-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_studio_dialog(cx)),
            )
            .child(overlay)
            .into_any_element()
    }

    // ── 6. Action Picker Modal (DKS / Mod-Tap Output Selector + Capture) ─────

    fn v2_action_picker_modal(
        &self,
        st: &ActionPickerState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tabs: [(usize, &str); 3] = [
            (0, tr_pair(lang, "Chữ & số", "Letters & numbers")),
            (1, tr_pair(lang, "Điều khiển", "Controls")),
            (2, tr_pair(lang, "Đa phương tiện", "Media")),
        ];

        let q = st.query.trim().to_lowercase();
        let items: Vec<(&'static str, [u8; 4])> = if q.is_empty() {
            kui::remap_options(st.group)
        } else {
            let mut all = Vec::new();
            for g in 0..3 {
                for (lbl, entry) in kui::remap_options(g) {
                    if lbl.to_lowercase().contains(&q) {
                        all.push((lbl, entry));
                    }
                }
            }
            all
        };

        let is_dks = matches!(st.target, PickerTarget::DksStep(_));
        let cols = if q.is_empty() && st.group == 0 { 7 } else { 3 };

        let grid: AnyElement = if items.is_empty() {
            div()
                .py(px(22.0))
                .flex()
                .justify_center()
                .child(s_label(
                    tr_pair(lang, "Không tìm thấy phím phù hợp.", "No matching keys."),
                    12.5,
                    p.sub,
                ))
                .into_any_element()
        } else {
            div()
                .id("v2-picker-grid-scroll")
                .w_full()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .grid()
                .grid_cols(cols)
                .gap(px(5.0))
                .children(items.into_iter().enumerate().map(|(i, (lbl, entry))| {
                    let selected = st.current == entry;
                    s_option(("v2-pick-opt", i), lbl, selected, p)
                        .h(px(32.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.v2_apply_action_picker(entry, cx);
                        }))
                }))
                .into_any_element()
        };

        let search_placeholder = tr_pair(lang, "Gõ trực tiếp để tìm phím…", "Type to search keys…");

        self.v2_modal_shell(
            520.0,
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(self.v2_modal_head(
                    format!("{} · {}", st.source_label, st.step_label),
                    p,
                    cx,
                ))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .h(px(34.0))
                                .px(px(12.0))
                                .rounded(px(8.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(if !st.query.is_empty() {
                                    p.accent
                                } else {
                                    p.ctrl_edge
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(studio_theme::static_label(
                                    if st.query.is_empty() {
                                        search_placeholder.to_string()
                                    } else {
                                        st.query.clone()
                                    },
                                    12.5,
                                    if st.query.is_empty() {
                                        p.mut_text
                                    } else {
                                        p.ink
                                    },
                                ))
                                .when(!st.query.is_empty(), |d| {
                                    d.child(
                                        s_icon_btn("v2-pick-clr-q", "icons/close.svg", p, 12.0)
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let StudioDialog::ActionPicker(ref mut ap) =
                                                    this.studio.dialog
                                                {
                                                    ap.query.clear();
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                }),
                        )
                        .child(
                            s_option(
                                "v2-pick-capture",
                                if st.capture {
                                    tr_pair(lang, "Nhấn phím bất kỳ…", "Press any key…")
                                } else {
                                    tr_pair(lang, "Ghi phím", "Capture key")
                                },
                                st.capture,
                                p,
                            )
                            .h(px(34.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let StudioDialog::ActionPicker(ref mut ap) = this.studio.dialog {
                                    ap.capture = !ap.capture;
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(px(6.0))
                        .children(tabs.into_iter().map(|(g, lbl)| {
                            s_chip(("v2-pick-tab", g), lbl, q.is_empty() && st.group == g, p)
                                .flex_1()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let StudioDialog::ActionPicker(ref mut ap) =
                                        this.studio.dialog
                                    {
                                        ap.group = g;
                                        ap.query.clear();
                                        ap.capture = false;
                                        cx.notify();
                                    }
                                }))
                        })),
                )
                .child(grid)
                .child(
                    div()
                        .w_full()
                        .pt(px(4.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(if is_dks && st.current != [0; 4] {
                            s_btn_danger("v2-pick-unassign", tr_pair(lang, "Bỏ gán", "Unassign"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.v2_apply_action_picker([0; 4], cx);
                                }))
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            s_btn("v2-pick-cancel", tr_pair(lang, "Hủy", "Cancel"), p).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.studio.dialog = StudioDialog::None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }
}

fn tour_position(
    bounds: Bounds<Pixels>,
    focus: Option<Bounds<Pixels>>,
    card: Size<Pixels>,
) -> Point<Pixels> {
    let safe = bounds.dilate(px(-14.));
    let r = focus.unwrap_or(bounds);
    let gap = px(16.);
    let mut x = r.center().x - card.width / 2.;
    let mut y = r.center().y - card.height / 2.;
    if r.right() + gap + card.width <= safe.right() {
        x = r.right() + gap;
    } else if r.left() - gap - card.width >= safe.left() {
        x = r.left() - gap - card.width;
    } else if r.top() - gap - card.height >= safe.top() {
        y = r.top() - gap - card.height;
    } else if focus.is_some() {
        y = r.bottom() + gap;
    }
    point(
        x.min(safe.right() - card.width).max(safe.left()),
        y.min(safe.bottom() - card.height).max(safe.top()),
    )
}

#[cfg(test)]
mod tour_tests {
    use super::*;

    #[test]
    fn tour_card_clears_the_active_control_in_both_layouts() {
        for (w, h, rail, inspector, card_w) in [
            (1000., 701., 78., 350., 308.),
            (1440., 900., 285., 470., 384.),
        ] {
            let window = Bounds::new(point(px(0.), px(0.)), size(px(w), px(h)));
            let card_size = size(px(card_w), px(228.));
            for (x, y, width, height) in [
                (2., 55., rail, h - 57.),
                (rail, 160., w - rail - inspector, 300.),
                (w - inspector, 55., inspector - 2., h - 57.),
                (rail + 6., h - 104., w - rail - inspector - 12., 80.),
            ] {
                let target = Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
                let card = Bounds::new(tour_position(window, Some(target), card_size), card_size);
                assert_eq!(window.intersect(&card), card);
                assert!(target.intersect(&card).is_empty());
            }
        }
    }
}
