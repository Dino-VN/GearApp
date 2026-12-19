//! Vector figure diagrams for each of the 14 non-behavior `?` Explainer topics.

use gpui::{
    AnyElement, Bounds, FontWeight, PathBuilder, Pixels, Rgba, Window, canvas, div, point,
    prelude::*, px, size,
};

use crate::device::DeviceState;
use crate::ui::kit::{StudioPalette, fmt_num, s_label, tr_pair};
use crate::ui::state::HelpTopic;

pub(super) fn explainer_figure_canvas(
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
