//! GearApp design system.
//!
//! Neutral matte obsidian surfaces, high-contrast typography (>= 4.5:1 for
//! secondary labels, legible disabled states), restrained macOS/Linear neutral
//! filled pills (accent blue reserved strictly for primary actions, switches,
//! and the active DPI stage), exact concentric corner radii, and clean vector SVGs.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{Arc, OnceLock},
    time::Duration,
};

use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, BoxShadow, Div, ElementId, FontWeight, LineCap,
    LineJoin, ObjectFit, PathBuilder, PathStyle, Pixels, RenderImage, Rgba, ScrollHandle,
    SharedString, Size, SpringAnimation, SpringConfig, SpringPlayback, Stateful, StrokeOptions, canvas, div, img,
    point, prelude::*, pulsating_between, px, relative, svg,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavDir {
    Forward,
    Back,
    Up,
}

impl NavDir {
    /// Horizontal travel sign: content arrives from the right going forward,
    /// from the left going back, and rises vertically for top-level reveals.
    pub fn sign(self) -> f32 {
        match self {
            NavDir::Forward => 1.0,
            NavDir::Back => -1.0,
            NavDir::Up => 0.0,
        }
    }
}

const fn color(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

// ── Canvas & surfaces ────────────────────────────────────────────────────────
pub const CANVAS: Rgba = color(0x0b, 0x0c, 0x0f);
pub const CHROME: Rgba = color(0x0f, 0x11, 0x15);
pub const SURFACE: Rgba = color(0x14, 0x17, 0x1d);
pub const RAISED: Rgba = color(0x1d, 0x21, 0x2a);
pub const SELECTED_PILL: Rgba = color(0x2d, 0x34, 0x43);
pub const HOVER: Rgba = color(0x24, 0x29, 0x34);
pub const WELL: Rgba = color(0x0d, 0x0f, 0x13);

// ── Hairlines ────────────────────────────────────────────────────────────────
pub const HAIRLINE: Rgba = color(0x23, 0x27, 0x30);
pub const HAIRLINE_STRONG: Rgba = color(0x36, 0x3c, 0x49);

// ── Type (calibrated for >= 4.5:1 secondary contrast & readable disabled copy) ─
pub const TEXT: Rgba = color(0xf3, 0xf5, 0xf8);
pub const TEXT_2: Rgba = color(0xb8, 0xbe, 0xca);
pub const TEXT_3: Rgba = color(0x94, 0x9b, 0xa9);
pub const TEXT_DISABLED: Rgba = color(0x7c, 0x83, 0x91);

// ── Signal colors ────────────────────────────────────────────────────────────
pub const ACCENT: Rgba = color(0x3b, 0x8b, 0xff);
/// Deeper blue for filled primary CTA buttons so white text clears WCAG AA (>= 4.5:1).
pub const ACCENT_SOLID: Rgba = color(0x1f, 0x6f, 0xeb);
pub const ACCENT_SOLID_HOVER: Rgba = color(0x28, 0x7b, 0xf2);
pub const ON_ACCENT: Rgba = color(0xff, 0xff, 0xff);
pub const POSITIVE: Rgba = color(0x32, 0xc9, 0x7e);
pub const WARNING: Rgba = color(0xf2, 0xaa, 0x3c);
pub const CRITICAL: Rgba = color(0xff, 0x5c, 0x62);

const BLACK: Rgba = color(0, 0, 0);
const WHITE: Rgba = color(0xff, 0xff, 0xff);

/// Consistent thousands-grouped formatting for all DPI / polling values (`800`, `1,600`, `42,000`).
pub fn fmt_num(n: u32) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 2);
    for (i, &b) in bytes.iter().enumerate() {
        let rem = bytes.len() - i;
        if i > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

/// Convert raw firmware `(r, g, b)` DPI stage color into a refined, slightly
/// desaturated dark-UI swatch that remains crisp and readable.
pub fn stage_rgb((r, g, b): (u8, u8, u8)) -> Rgba {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let mix = |v: f32, target: f32, amt: f32| (v * (1.0 - amt) + target * amt).clamp(0.0, 1.0);
    let mut ro = mix(rf, 0.78, 0.22);
    let mut go = mix(gf, 0.80, 0.22);
    let mut bo = mix(bf, 0.86, 0.22);
    let lum = 0.2126 * ro + 0.7152 * go + 0.0722 * bo;
    if lum < 0.36 {
        let lift = (0.40 - lum).clamp(0.0, 0.32);
        ro = (ro + lift * 0.85).min(1.0);
        go = (go + lift * 0.95).min(1.0);
        bo = (bo + lift * 0.50).min(1.0);
    }
    Rgba {
        r: ro,
        g: go,
        b: bo,
        a: 1.0,
    }
}

pub fn glow(c: Rgba, alpha: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow::new(px(0.0), px(0.0), c.alpha(alpha).into())
        .blur_radius(px(blur))
        .spread_radius(px(spread))
}

pub fn elevation() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.35).into()).blur_radius(px(2.0)),
        BoxShadow::new(px(0.0), px(10.0), BLACK.alpha(0.32).into())
            .blur_radius(px(24.0))
            .spread_radius(px(-6.0)),
    ]
}

// ── Icons & typography ───────────────────────────────────────────────────────

pub fn icon(path: &'static str, size: f32, tint: Rgba) -> impl IntoElement {
    svg().path(path).size(px(size)).text_color(tint).flex_none()
}

pub fn label(text: impl Into<SharedString>, size: f32, c: Rgba) -> Div {
    div().text_size(px(size)).text_color(c).child(text.into())
}

pub fn section_heading(text: impl Into<SharedString>) -> Div {
    label(text, 13.5, TEXT).font_weight(FontWeight::SEMIBOLD)
}

// ── Structure ────────────────────────────────────────────────────────────────

/// Exact concentric inner corner radius for edge rows inside a [`panel`]
/// (`12.0px` outer radius − `1.0px` border = `11.0px`), preventing square hover
/// backgrounds from bleeding outside rounded panel corners.
pub const PANEL_INNER_RADIUS: f32 = 11.0;

pub fn panel() -> Div {
    div()
        .bg(SURFACE)
        .border_1()
        .border_color(HAIRLINE)
        .rounded(px(12.0))
}

pub fn divider() -> Div {
    div().w_full().h(px(1.0)).flex_none().bg(HAIRLINE)
}

pub fn vdivider(height: f32) -> Div {
    div()
        .w(px(1.0))
        .h(px(height))
        .flex_none()
        .bg(HAIRLINE_STRONG)
}

// ── Controls ─────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
}

pub fn button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    kind: ButtonKind,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .h(px(30.0))
        .px(px(12.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(7.5))
        .cursor_pointer()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into());
    match kind {
        ButtonKind::Primary => base
            .bg(ACCENT_SOLID)
            .text_color(ON_ACCENT)
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.bg(ACCENT_SOLID_HOVER)),
        ButtonKind::Secondary => base
            .bg(RAISED)
            .border_1()
            .border_color(HAIRLINE_STRONG)
            .text_color(TEXT)
            .hover(|s| s.bg(HOVER)),
        ButtonKind::Ghost => base
            .border_1()
            .border_color(HAIRLINE)
            .text_color(TEXT_2)
            .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG).text_color(TEXT)),
    }
}

/// Borderless native-style toolbar icon button (hover reveals surface).
pub fn svg_icon_button(
    id: impl Into<ElementId>,
    icon_path: &'static str,
    badge: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .size(px(32.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .cursor_pointer()
        .hover(|s| s.bg(HOVER))
        .child(icon(icon_path, 16.5, TEXT_2))
        .when(badge, |this| {
            this.child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .right(px(5.0))
                    .size(px(7.0))
                    .rounded_full()
                    .bg(ACCENT)
                    .border_1()
                    .border_color(CHROME),
            )
        })
}

/// Physics-spring animated toggle switch (critically damped: silky glide, zero wobble).
pub fn switch(id: impl Into<ElementId>, on: bool, enabled: bool) -> AnyElement {
    let off_track = if enabled {
        color(0x30, 0x35, 0x41)
    } else {
        WELL
    };
    let on_track = if enabled { ACCENT } else { WELL };
    let off_thumb = if enabled {
        color(0xac, 0xb2, 0xbe)
    } else {
        color(0x52, 0x58, 0x66)
    };
    let on_thumb = if enabled { WHITE } else { color(0x52, 0x58, 0x66) };
    let target = on && enabled;

    div()
        .w(px(34.0))
        .h(px(20.0))
        .flex_none()
        .rounded_full()
        .p(px(2.0))
        .flex()
        .items_center()
        .when(!enabled, |d| {
            d.border_1()
                .border_color(HAIRLINE)
                .cursor_not_allowed()
        })
        .with_spring(
            id,
            SpringAnimation::new(critical_spring(520.0)).to(target),
            move |el, phase| {
                let track = phase.interpolate_clamped(off_track, on_track);
                let thumb = phase.interpolate_clamped(off_thumb, on_thumb);
                let offset = phase.interpolate_clamped(0.0_f32, 14.0_f32);
                el.bg(track).child(
                    div()
                        .ml(px(offset))
                        .size(px(16.0))
                        .rounded_full()
                        .bg(thumb)
                        .when(enabled, |d| {
                            d.shadow(vec![
                                BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.35).into())
                                    .blur_radius(px(2.0)),
                            ])
                        }),
                )
            },
        )
        .into_any_element()
}

/// Recessed segmented control with a critically-damped physics-spring sliding
/// pill indicator (exact 0..N-1 clamping: zero overshoot, zero edge gap).
pub fn segmented_spring(
    id: impl Into<ElementId>,
    active_index: Option<usize>,
    count: usize,
    items: Vec<AnyElement>,
) -> Div {
    let count_f = count.max(1) as f32;
    let max_idx = (count.saturating_sub(1)) as f32;
    let inner = div()
        .relative()
        .w_full()
        .h(px(28.0))
        .when_some(active_index, |container, idx| {
            let clamped = (idx.min(count.saturating_sub(1))) as f32;
            container.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(relative(1.0 / count_f))
                    .rounded(px(6.0))
                    .bg(SELECTED_PILL)
                    .border_1()
                    .border_color(ACCENT.alpha(0.38))
                    .shadow(vec![
                        BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.35).into())
                            .blur_radius(px(2.0)),
                    ])
                    .with_spring(
                        id,
                        SpringAnimation::new(critical_spring(580.0)).to(clamped),
                        move |pill, pos| {
                            let safe_pos = pos.clamp(0.0, max_idx);
                            pill.left(relative(safe_pos / count_f))
                        },
                    ),
            )
        })
        .child(
            div()
                .relative()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .children(items),
        );

    div()
        .p(px(3.0))
        .rounded(px(9.0))
        .bg(WELL)
        .border_1()
        .border_color(HAIRLINE)
        .child(inner)
}

/// Option inside a [`segmented_spring`] track: transparent active fill so the
/// spring-animated sliding pill glides smoothly behind the label.
pub fn segment(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .h_full()
        .px(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .text_size(px(12.5))
        .when(active && enabled, |d| {
            d.text_color(TEXT).font_weight(FontWeight::SEMIBOLD)
        })
        .when(active && !enabled, |d| {
            d.text_color(TEXT_DISABLED)
                .font_weight(FontWeight::MEDIUM)
                .cursor_not_allowed()
        })
        .when(!active && enabled, |d| {
            d.text_color(TEXT_2)
                .cursor_pointer()
                .hover(|s| s.bg(WHITE.alpha(0.04)).text_color(TEXT))
        })
        .when(!active && !enabled, |d| {
            d.text_color(TEXT_DISABLED).cursor_not_allowed()
        })
        .child(text.into())
}

pub fn stage_dot(led: Rgba, size: f32, active: bool) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(led)
        .border_1()
        .border_color(WHITE.alpha(if active { 0.35 } else { 0.16 }))
}

pub fn toggle_row(
    id: &'static str,
    title: impl Into<SharedString>,
    desc: Option<SharedString>,
    on: bool,
    enabled: bool,
) -> Stateful<Div> {
    let title_color = if enabled { TEXT } else { TEXT_DISABLED };
    let desc_color = if enabled { TEXT_3 } else { TEXT_DISABLED };
    div()
        .id(id)
        .w_full()
        .px(px(16.0))
        .py(px(10.5))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(18.0))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(RAISED)))
        .when(!enabled, |d| d.cursor_not_allowed())
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(label(title, 13.0, title_color).font_weight(FontWeight::MEDIUM))
                .when_some(desc, |d, copy| d.child(label(copy, 12.0, desc_color))),
        )
        .child(switch((id, 1usize), on, enabled))
}

pub fn battery_color(level: Option<u8>, charging: bool, online: bool) -> Rgba {
    if !online {
        TEXT_DISABLED
    } else if charging {
        POSITIVE
    } else {
        match level.unwrap_or(100) {
            0..=10 => CRITICAL,
            11..=20 => WARNING,
            _ => TEXT,
        }
    }
}

/// MagSafe-style 3/4 (270°) luminous battery arc ring rendered behind the mouse.
/// Leaves a clean 90° open gap at the bottom to cradle the mouse name / readout.
pub fn magsafe_battery_ring(
    diameter: f32,
    stroke: f32,
    level: Option<u8>,
    charging: bool,
    online: bool,
) -> AnyElement {
    let pct = if online {
        level.map(|b| (b as f32 / 100.0).clamp(0.0, 1.0)).unwrap_or(0.0)
    } else {
        0.0
    };
    let ring_col = if !online {
        TEXT_DISABLED
    } else if charging {
        POSITIVE
    } else {
        match level {
            Some(0..=10) => CRITICAL,
            Some(11..=24) => WARNING,
            Some(_) => POSITIVE,
            None => TEXT_DISABLED,
        }
    };

    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5
                - stroke * 1.6)
                .max(8.0);

            // Screen coords: 0° = right, 90° = down.
            // 135° (bottom-left) clockwise (+angle) by 270° -> 405° (45°, bottom-right),
            // leaving a symmetrical 90° (1/4 circle) opening at the bottom.
            let start_deg = 135.0_f32;
            let total_sweep = 270.0_f32;

            let build_arc = |sweep_deg: f32, width: f32| {
                let steps = ((sweep_deg / 6.0).ceil() as usize).max(6);
                let mut pb = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(
                    StrokeOptions {
                        line_width: width,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    },
                ));
                for i in 0..=steps {
                    let ang = (start_deg + sweep_deg * (i as f32 / steps as f32)).to_radians();
                    let pt = point(px(cx + r * ang.cos()), px(cy + r * ang.sin()));
                    if i == 0 {
                        pb.move_to(pt);
                    } else {
                        pb.line_to(pt);
                    }
                }
                pb.build().ok()
            };

            // 1. Subtle recessed 3/4 track
            if let Some(track) = build_arc(total_sweep, stroke) {
                window.paint_path(track, WHITE.alpha(0.075));
            }

            // 2. Active luminous MagSafe battery arc (3 strokes for smooth live resize)
            if pct > 0.005 {
                let active_sweep = (total_sweep * pct).max(4.0);
                // Soft outer MagSafe glow
                if let Some(glow) = build_arc(active_sweep, stroke * 2.35) {
                    window.paint_path(glow, ring_col.alpha(0.18));
                }
                // Crisp luminous core arc
                if let Some(core) = build_arc(active_sweep, stroke) {
                    window.paint_path(core, ring_col.alpha(0.96));
                }
            }
        },
    )
    .w(px(diameter))
    .h(px(diameter))
    .flex_none()
    .into_any_element()
}

/// Logarithmic DPI position in `[0.0, 1.0]`.
pub fn dpi_bar_ratio(dpi: u32, min_dpi: u32, max_dpi: u32) -> f32 {
    let min_l = (min_dpi.max(50) as f32).ln();
    let max_l = (max_dpi.max(min_dpi + 1) as f32).ln();
    let cur_l = (dpi.clamp(min_dpi, max_dpi) as f32).ln();
    ((cur_l - min_l) / (max_l - min_l)).clamp(0.0, 1.0)
}

/// Inverse of [`dpi_bar_ratio`]: maps a `[0.0, 1.0]` slider ratio back to a
/// step-quantized DPI within `[min_dpi, max_dpi]`.
pub fn dpi_ratio_to_value(ratio: f32, min_dpi: u32, max_dpi: u32, step: u32) -> u32 {
    let min_v = min_dpi.max(50);
    let max_v = max_dpi.max(min_v);
    let min_l = (min_v as f32).ln();
    let max_l = (max_v as f32).ln();
    let raw = (min_l + ratio.clamp(0.0, 1.0) * (max_l - min_l)).exp();
    let step_f = step.max(1) as f32;
    let snapped = ((raw / step_f).round() * step_f) as u32;
    snapped.clamp(min_v, max_v)
}

/// Smooth multi-step radial spotlight backdrop behind dark 3D/2D mouse renders
/// so black shells separate cleanly from obsidian card surfaces without banding.
pub fn mouse_stage_spotlight(diameter: f32) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let max_r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.49)
                .max(12.0);
            let steps = 9usize;
            for i in 0..steps {
                let frac = 1.0 - (i as f32 / steps as f32);
                let r = max_r * frac;
                let alpha = 0.017 + 0.012 * (1.0 - frac);
                let rect = Bounds::new(
                    point(px(cx - r), px(cy - r)),
                    Size::new(px(r * 2.0), px(r * 2.0)),
                );
                window.paint_quad(
                    gpui::fill(rect, color(0x8a, 0x9e, 0xc4).alpha(alpha)).corner_radii(px(r)),
                );
            }
        },
    )
    .w(px(diameter))
    .h(px(diameter))
    .flex_none()
    .into_any_element()
}

/// Thin macOS-style overlay vertical scrollbar indicator rendered automatically
/// whenever a scrollable container's content exceeds its viewport height.
pub fn vertical_scrollbar(handle: ScrollHandle) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let max_y = f32::from(handle.max_offset().y);
            if max_y <= 1.0 {
                return;
            }
            let view_h = f32::from(bounds.size.height).max(1.0);
            let total_h = view_h + max_y;
            let track_pad = 6.0_f32;
            let track_h = (view_h - track_pad * 2.0).max(20.0);
            let thumb_h = ((view_h / total_h) * track_h).clamp(32.0, track_h);
            let scrolled = (-f32::from(handle.offset().y)).clamp(0.0, max_y);
            let ratio = (scrolled / max_y).clamp(0.0, 1.0);
            let thumb_y = f32::from(bounds.origin.y) + track_pad + ratio * (track_h - thumb_h);
            let thumb_w = 5.0_f32;
            let thumb_x =
                f32::from(bounds.origin.x) + f32::from(bounds.size.width) - thumb_w - 4.0;
            let thumb_bounds = Bounds::new(
                point(px(thumb_x), px(thumb_y)),
                Size::new(px(thumb_w), px(thumb_h)),
            );
            window.paint_quad(
                gpui::fill(thumb_bounds, WHITE.alpha(0.32)).corner_radii(px(thumb_w * 0.5)),
            );
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Interactive logarithmic DPI slider track + tick row. Caller attaches click &
/// drag handlers to the returned `track` and mounts `tick_row` below it.
pub fn dpi_scale_bar_parts(
    dpi: u32,
    min_dpi: u32,
    max_dpi: u32,
    stage_markers: &[(u32, Rgba)],
    bounds_ref: Rc<RefCell<Option<Bounds<Pixels>>>>,
) -> (Stateful<Div>, Div) {
    let target_r = dpi_bar_ratio(dpi, min_dpi, max_dpi).clamp(0.015, 0.985);
    let mid_ticks: &[u32] = &[400, 1_600, 6_400];
    let markers: Vec<(f32, Rgba)> = stage_markers
        .iter()
        .filter(|&&(sv, _)| sv != dpi && sv >= min_dpi && sv <= max_dpi)
        .map(|&(sv, col)| (dpi_bar_ratio(sv, min_dpi, max_dpi).clamp(0.015, 0.985), col))
        .collect();

    let track = div()
        .id("dpi-scale-slider")
        .relative()
        .w_full()
        .h(px(22.0))
        .cursor_pointer()
        .flex()
        .items_center()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(14.0))
                .flex()
                .items_center()
                .with_spring(
                    "dpi-scale-spring",
                    SpringAnimation::new(critical_spring(460.0)).to(target_r),
                    move |el, r| {
                        let r = r.clamp(0.015, 0.985);
                        let mut t = el
                            .child(
                                div()
                                    .w_full()
                                    .h(px(5.0))
                                    .rounded_full()
                                    .bg(WELL)
                                    .border_1()
                                    .border_color(HAIRLINE),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(5.5))
                                    .h(px(3.0))
                                    .w(relative(r))
                                    .rounded_full()
                                    .bg(ACCENT),
                            );
                        for &(sr, col) in &markers {
                            t = t.child(
                                div()
                                    .absolute()
                                    .left(relative(sr))
                                    .ml(px(-3.5))
                                    .size(px(7.0))
                                    .rounded_full()
                                    .bg(col)
                                    .border_1()
                                    .border_color(CANVAS),
                            );
                        }
                        t.child(
                            div()
                                .absolute()
                                .left(relative(r))
                                .ml(px(-7.0))
                                .size(px(14.0))
                                .rounded_full()
                                .bg(TEXT)
                                .border_2()
                                .border_color(ACCENT)
                                .shadow(vec![
                                    BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.5).into())
                                        .blur_radius(px(3.0)),
                                ]),
                        )
                    },
                ),
        )
        .child(
            canvas(
                move |bounds, _, _| {
                    *bounds_ref.borrow_mut() = Some(bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );

    let mut tick_row = div().relative().w_full().h(px(15.0));
    tick_row = tick_row.child(
        div()
            .absolute()
            .left_0()
            .top_0()
            .child(label(fmt_num(min_dpi), 11.0, TEXT_3)),
    );
    for &t in mid_ticks {
        if t > min_dpi && t < max_dpi {
            let tr = dpi_bar_ratio(t, min_dpi, max_dpi);
            tick_row = tick_row.child(
                div()
                    .absolute()
                    .left(relative(tr))
                    .top_0()
                    .w(px(52.0))
                    .ml(px(-26.0))
                    .flex()
                    .justify_center()
                    .child(label(fmt_num(t), 11.0, TEXT_3)),
            );
        }
    }
    tick_row = tick_row.child(
        div()
            .absolute()
            .right_0()
            .top_0()
            .child(label(fmt_num(max_dpi), 11.0, TEXT_3)),
    );

    (track, tick_row)
}

// ── Motion system ────────────────────────────────────────────────────────────
//
// Every curve below is a critically-damped spring (ζ = 1): the fastest possible
// settle with mathematically zero overshoot, so nothing ever wobbles, bounces
// past its slot, or opens an edge gap. Choreography is expressed as short
// per-element reveals with small stagger offsets rather than one sliding block.

/// Exactly critically-damped physics spring (`damping = 2·√(k·m)`, ζ = 1.0).
pub fn critical_spring(stiffness: f32) -> SpringConfig {
    SpringConfig::new(stiffness, 2.0 * stiffness.sqrt(), 1.0)
}

/// Shared value glide: renders `el` through `f` at a critically-damped spring
/// value chasing `target` (keyed by `id`, so position/velocity survive
/// re-renders). Used by every keyboard slider thumb/fill, the switch
/// visualizer and bar meters so they all move like the mouse DPI slider.
pub fn glide<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    target: f32,
    stiffness: f32,
    el: E,
    f: impl FnOnce(E, f32) -> E + 'static,
) -> AnyElement {
    let mut spring = SpringAnimation::new(critical_spring(stiffness)).to(target);
    if motion_disabled() {
        spring = spring.playback(SpringPlayback::Completed);
    }
    el.with_spring(id, spring, f).into_any_element()
}

/// [`glide`] for several values at once: `build` receives every spring value
/// in `targets` order (nested springs keyed `(id, index)`).
pub fn glide_n(
    id: &'static str,
    targets: Vec<f32>,
    stiffness: f32,
    build: impl FnOnce(Vec<f32>) -> AnyElement + 'static,
) -> AnyElement {
    fn step(
        id: &'static str,
        idx: usize,
        targets: Vec<f32>,
        mut acc: Vec<f32>,
        stiffness: f32,
        build: Box<dyn FnOnce(Vec<f32>) -> AnyElement>,
    ) -> AnyElement {
        let Some(&target) = targets.get(idx) else {
            return build(acc);
        };
        glide((id, idx), target, stiffness, div().flex_none(), move |el, v| {
            acc.push(v);
            el.child(step(id, idx + 1, targets, acc, stiffness, build))
        })
    }
    step(id, 0, targets, Vec::new(), stiffness, Box::new(build))
}

/// Normalized critically-damped step response `1 − (1 + kp)·e^(−kp)`, rescaled
/// so it lands exactly on `1.0` at `p = 1` (monotonic, no overshoot).
fn critical_curve(p: f32, k: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    let x = k * p;
    let end = 1.0 - (1.0 + k) * (-k).exp();
    ((1.0 - (1.0 + x) * (-x).exp()) / end).clamp(0.0, 1.0)
}

/// Spring stiffness of time-based reveals (≈90% of travel at 40% of duration).
const REVEAL_K: f32 = 8.0;

/// A one-shot animation that holds for `delay_ms`, then runs a critically
/// damped spring curve over `dur_ms` (the basis of every stagger).
pub fn motion(delay_ms: u64, dur_ms: u64) -> Animation {
    let total = (delay_ms + dur_ms).max(1);
    let hold = delay_ms as f32 / total as f32;
    Animation::new(Duration::from_millis(total)).with_easing(move |t| {
        if t <= hold {
            0.0
        } else {
            critical_curve((t - hold) / (1.0 - hold), REVEAL_K)
        }
    })
}

/// Opacity leads position slightly so content is legible before it settles.
fn fade_in(t: f32) -> f32 {
    (t * 1.3).clamp(0.0, 1.0)
}

/// One staggered entrance: wait, then fade in while travelling `(dx, dy)` → 0.
#[derive(Clone, Copy, Debug)]
pub struct Reveal {
    pub delay_ms: u64,
    pub dur_ms: u64,
    pub dx: f32,
    pub dy: f32,
}

/// Returns true when entrance animations are disabled (e.g. deterministic visual snapshots).
pub fn motion_disabled() -> bool {
    static DISABLED: OnceLock<bool> = OnceLock::new();
    *DISABLED.get_or_init(|| {
        #[cfg(debug_assertions)]
        {
            std::env::var("GEARAPP_NO_MOTION").is_ok()
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    })
}

impl Reveal {
    pub const fn new(delay_ms: u64, dur_ms: u64) -> Self {
        Self {
            delay_ms,
            dur_ms,
            dx: 0.0,
            dy: 0.0,
        }
    }

    pub const fn instant() -> Self {
        Self {
            delay_ms: 0,
            dur_ms: 0,
            dx: 0.0,
            dy: 0.0,
        }
    }

    pub const fn offset(mut self, dx: f32, dy: f32) -> Self {
        self.dx = dx;
        self.dy = dy;
        self
    }

    /// Directional arrival for page/tab content: snappy desktop glide.
    pub fn nav(dir: NavDir, delay_ms: u64) -> Self {
        let clamped_delay = delay_ms.min(60);
        match dir {
            NavDir::Up => Self::new(clamped_delay, 200).offset(0.0, 6.0),
            _ => Self::new(clamped_delay, 190).offset(8.0 * dir.sign(), 2.0),
        }
    }
}

/// Applies a [`Reveal`] to a flow element. Uses only relative offsets and
/// opacity (layout-neutral, never clips shadows or focus glows).
pub fn reveal<E>(id: impl Into<ElementId>, r: Reveal, el: E) -> AnyElement
where
    E: Styled + IntoElement + 'static,
{
    if motion_disabled() || r.dur_ms == 0 {
        return el.into_any_element();
    }
    el.with_animation(id, motion(r.delay_ms, r.dur_ms), move |el, t| {
        let rem = 1.0 - t;
        el.relative()
            .opacity(fade_in(t))
            .left(px(r.dx * rem))
            .top(px(r.dy * rem))
    })
    .into_any_element()
}

/// Card surface that settles into place: an absolutely positioned backdrop
/// whose inset contracts `inset → 0` (a layout-free scale-up) while it fades
/// in, so content resting on it (like a hero illustration) stays fully opaque.
pub fn settle_surface(
    id: impl Into<ElementId>,
    delay_ms: u64,
    dur_ms: u64,
    inset: f32,
    surface: Div,
) -> AnyElement {
    if motion_disabled() || dur_ms == 0 {
        return surface.absolute().inset_0().into_any_element();
    }
    surface
        .absolute()
        .with_animation(id, motion(delay_ms, dur_ms), move |d, t| {
            let i = px(inset * (1.0 - t));
            d.top(i).bottom(i).left(i).right(i).opacity(fade_in(t))
        })
        .into_any_element()
}

// ── Rolling odometer / NumberFlow numeric transition ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberRoll {
    pub from: u32,
    pub to: u32,
    pub epoch: usize,
}

impl NumberRoll {
    pub const fn steady(value: u32) -> Self {
        Self {
            from: value,
            to: value,
            epoch: 0,
        }
    }
}

/// Tracks previous → current DPI values for the active readout and each stage
/// so discrete changes (+ / − stepper, typing, stage switch, mouse DPI button)
/// trigger smooth per-digit rolling animations without replaying on tab switches.
#[derive(Clone, Debug, Default)]
pub struct NumberRollTracker {
    device_id: Option<String>,
    active: Option<NumberRoll>,
    stages: Vec<NumberRoll>,
    lod_tenths: Option<NumberRoll>,
}

impl NumberRollTracker {
    pub fn sync(
        &mut self,
        device_id: &str,
        active_dpi: u32,
        stage_dpis: &[u32],
        lod_tenths: Option<u16>,
    ) {
        let lod_u32 = lod_tenths.map(u32::from);
        if self.device_id.as_deref() != Some(device_id) {
            self.device_id = Some(device_id.to_string());
            self.active = Some(NumberRoll::steady(active_dpi));
            self.stages = stage_dpis.iter().copied().map(NumberRoll::steady).collect();
            self.lod_tenths = lod_u32.map(NumberRoll::steady);
            return;
        }
        match &mut self.active {
            Some(r) if r.to != active_dpi => {
                r.from = r.to;
                r.to = active_dpi;
                r.epoch = r.epoch.wrapping_add(1);
            }
            None => self.active = Some(NumberRoll::steady(active_dpi)),
            _ => {}
        }
        if self.stages.len() != stage_dpis.len() {
            self.stages = stage_dpis.iter().copied().map(NumberRoll::steady).collect();
        } else {
            for (r, &v) in self.stages.iter_mut().zip(stage_dpis.iter()) {
                if r.to != v {
                    r.from = r.to;
                    r.to = v;
                    r.epoch = r.epoch.wrapping_add(1);
                }
            }
        }
        match (&mut self.lod_tenths, lod_u32) {
            (Some(r), Some(v)) if r.to != v => {
                r.from = r.to;
                r.to = v;
                r.epoch = r.epoch.wrapping_add(1);
            }
            (None, Some(v)) => self.lod_tenths = Some(NumberRoll::steady(v)),
            (_, None) => self.lod_tenths = None,
            _ => {}
        }
    }

    pub fn settle(&mut self) {
        if let Some(r) = &mut self.active {
            r.from = r.to;
        }
        for r in &mut self.stages {
            r.from = r.to;
        }
        if let Some(r) = &mut self.lod_tenths {
            r.from = r.to;
        }
    }

    pub fn active_or(&self, fallback: u32) -> NumberRoll {
        self.active
            .filter(|r| r.to == fallback)
            .unwrap_or_else(|| NumberRoll::steady(fallback))
    }

    pub fn stage_or(&self, index: usize, fallback: u32) -> NumberRoll {
        self.stages
            .get(index)
            .copied()
            .filter(|r| r.to == fallback)
            .unwrap_or_else(|| NumberRoll::steady(fallback))
    }

    pub fn lod_or(&self, fallback_tenths: u16) -> NumberRoll {
        let fb = fallback_tenths as u32;
        self.lod_tenths
            .filter(|r| r.to == fb)
            .unwrap_or_else(|| NumberRoll::steady(fb))
    }
}

/// Format tenths of a millimeter (`7` → `"0.7"`, `10` → `"1.0"`, `17` → `"1.7"`).
fn fmt_tenths(tenths: u32) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Odometer / NumberFlow-style animated integer readout: only digits whose
/// value changed slide vertically (up when increasing, down when decreasing)
/// with a subtle right-to-left stagger and soft opacity crossfade inside a
/// clipped line box. Digits share a consistent tabular cell width so values
/// never jitter horizontally while rolling.
pub fn rolling_number(
    id_tag: &'static str,
    id_salt: usize,
    roll: NumberRoll,
    size: f32,
    weight: FontWeight,
    text_col: Rgba,
) -> Div {
    rolling_formatted(id_tag, id_salt, roll, fmt_num, size, weight, text_col)
}

/// Odometer / NumberFlow-style animated decimal readout for tenths (e.g. LOD `0.7` → `0.8` → `1.7`).
pub fn rolling_tenths(
    id_tag: &'static str,
    id_salt: usize,
    roll: NumberRoll,
    size: f32,
    weight: FontWeight,
    text_col: Rgba,
) -> Div {
    rolling_formatted(id_tag, id_salt, roll, fmt_tenths, size, weight, text_col)
}

fn rolling_formatted(
    id_tag: &'static str,
    id_salt: usize,
    roll: NumberRoll,
    fmt: fn(u32) -> String,
    size: f32,
    weight: FontWeight,
    text_col: Rgba,
) -> Div {
    let changed = roll.from != roll.to && roll.epoch != 0;
    let dir: f32 = if roll.to > roll.from { 1.0 } else { -1.0 };
    rolling_str(
        id_tag,
        id_salt,
        &fmt(roll.from),
        &fmt(roll.to),
        if changed { roll.epoch } else { 0 },
        dir,
        size,
        weight,
        text_col,
    )
}

/// Generic odometer readout between two pre-formatted strings (any units,
/// e.g. `"2.00 mm"` → `"1.95 mm"`). `epoch == 0` renders statically; `dir`
/// is `+1.0` when the value increased, `-1.0` when it decreased. Shared by
/// the mouse DPI / LOD readouts and every keyboard slider value pill.
#[allow(clippy::too_many_arguments)]
pub fn rolling_str(
    id_tag: &'static str,
    id_salt: usize,
    from: &str,
    to: &str,
    epoch: usize,
    dir: f32,
    size: f32,
    weight: FontWeight,
    text_col: Rgba,
) -> Div {
    // Non-breaking spaces keep their advance inside per-glyph cells.
    let to_str = to.replace(' ', "\u{a0}");
    let to_chars: Vec<char> = to_str.chars().collect();
    let slot_h = (size * 1.34).ceil();
    let digit_w = (size * 0.62).ceil();
    let travel = slot_h * 0.94;

    let make_glyph = move |ch: char| -> Div {
        let mut d = div()
            .h(px(slot_h))
            .line_height(px(slot_h))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(size))
            .font_weight(weight)
            .text_color(text_col);
        if ch.is_ascii_digit() {
            d = d.min_w(px(digit_w));
        }
        d.child(ch.to_string())
    };

    if from == to || epoch == 0 || motion_disabled() {
        return div()
            .relative()
            .flex()
            .items_center()
            .h(px(slot_h))
            .children(to_chars.into_iter().map(make_glyph));
    }

    let from_str = from.replace(' ', "\u{a0}");
    let from_chars: Vec<char> = from_str.chars().collect();
    let roll = NumberRoll { from: 0, to: 0, epoch };

    // Right-to-left stagger order among digits that actually changed.
    let mut stagger_order = vec![0usize; to_chars.len()];
    let mut changed_count = 0usize;
    for idx in (0..to_chars.len()).rev() {
        let place = to_chars.len() - 1 - idx;
        let old_ch = from_chars.len().checked_sub(1 + place).map(|j| from_chars[j]);
        if old_ch != Some(to_chars[idx]) {
            stagger_order[idx] = changed_count;
            changed_count += 1;
        }
    }

    let mut row = div().relative().flex().items_center().h(px(slot_h));

    // If digit count shrank (e.g. 1,000 → 950), roll the dropped leading prefix
    // out smoothly to the left without shifting horizontal centering.
    if from_chars.len() > to_chars.len() {
        let dropped: String = from_chars[..from_chars.len() - to_chars.len()]
            .iter()
            .collect();
        let anim_key = ((id_salt & 0xF) << 24) | ((roll.epoch & 0xFFFF) << 8) | 0xFE;
        let delay_ms = ((changed_count as u64) * 16).min(48);
        row = row.child(
            div()
                .absolute()
                .right(relative(1.0))
                .top_0()
                .h(px(slot_h))
                .overflow_hidden()
                .child(
                    div()
                        .relative()
                        .h(px(slot_h))
                        .line_height(px(slot_h))
                        .text_size(px(size))
                        .font_weight(weight)
                        .text_color(text_col)
                        .child(dropped)
                        .with_animation(
                            (id_tag, anim_key),
                            motion(delay_ms, 220),
                            move |el, t| {
                                el.top(px(-dir * travel * t))
                                    .opacity((1.0 - t * 1.45).clamp(0.0, 1.0))
                            },
                        ),
                ),
        );
    }

    for (idx, &new_ch) in to_chars.iter().enumerate() {
        let place = to_chars.len() - 1 - idx;
        let old_ch = from_chars.len().checked_sub(1 + place).map(|j| from_chars[j]);

        if old_ch == Some(new_ch) {
            row = row.child(make_glyph(new_ch));
            continue;
        }

        let delay_ms = ((stagger_order[idx] as u64) * 16).min(48);
        let anim_key = ((id_salt & 0xF) << 24) | ((roll.epoch & 0xFFFF) << 8) | (place & 0x7F);

        let mut sizer = div()
            .h(px(slot_h))
            .line_height(px(slot_h))
            .text_size(px(size))
            .font_weight(weight)
            .opacity(0.0)
            .child(new_ch.to_string());
        if new_ch.is_ascii_digit() {
            sizer = sizer.min_w(px(digit_w));
        }

        let slot = div()
            .relative()
            .h(px(slot_h))
            .overflow_hidden()
            .child(sizer)
            .child(div().absolute().inset_0().with_animation(
                (id_tag, anim_key),
                motion(delay_ms, 230),
                move |layer, t| {
                    let out_alpha = (1.0 - t * 1.45).clamp(0.0, 1.0);
                    let in_alpha = (t * 1.35).clamp(0.0, 1.0);
                    layer
                        .when_some(old_ch.filter(|_| out_alpha > 0.005), |d, oc| {
                            d.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(-dir * travel * t))
                                    .h(px(slot_h))
                                    .line_height(px(slot_h))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(size))
                                    .font_weight(weight)
                                    .text_color(text_col)
                                    .opacity(out_alpha)
                                    .child(oc.to_string()),
                            )
                        })
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(dir * travel * (1.0 - t)))
                                .h(px(slot_h))
                                .line_height(px(slot_h))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(size))
                                .font_weight(weight)
                                .text_color(text_col)
                                .opacity(in_alpha)
                                .child(new_ch.to_string()),
                        )
                },
            ));

        row = row.child(slot);
    }

    row
}

// ── Shared-element (hero) mouse transition ───────────────────────────────────

/// Window-space bounds of a hero slot, tagged with the viewport size they were
/// measured at (stale measurements from another window size are ignored).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeroRect {
    pub bounds: Bounds<Pixels>,
    pub viewport: Size<Pixels>,
}

/// Per-frame registry of hero slot geometry, written during prepaint.
#[derive(Clone, Default)]
pub struct HeroProbe(Rc<RefCell<HashMap<String, HeroRect>>>);

impl HeroProbe {
    pub fn get(&self, key: &str) -> Option<HeroRect> {
        self.0.borrow().get(key).copied()
    }

    fn record(&self, key: &str, rect: HeroRect) {
        let mut map = self.0.borrow_mut();
        if map.get(key) != Some(&rect) {
            map.insert(key.to_string(), rect);
        }
    }
}

/// A pending shared-element flight from `from` into the slot being rendered.
#[derive(Clone, Copy, Debug)]
pub struct HeroFlight {
    pub from: HeroRect,
    pub epoch: usize,
}

#[derive(Clone)]
pub struct MouseLook {
    pub led: Rgba,
    pub lit: bool,
    pub breathing: bool,
    pub image: Option<Arc<RenderImage>>,
}

const HERO_MS: u64 = 580;

/// Mouse illustration inside a fixed-size, self-measuring slot. With a
/// `flight`, the illustration glides (on a gently curved path) and rescales
/// from the source slot into this one on critically-damped springs, landing
/// pixel-exactly where the static layout puts it.
pub fn hero_mouse(
    probe: &HeroProbe,
    key: impl Into<String>,
    scale: f32,
    look: MouseLook,
    flight: Option<HeroFlight>,
    viewport: Size<Pixels>,
) -> Div {
    let key: String = key.into();
    let slot_w = 160.0 * scale;
    let slot_h = 240.0 * scale;
    let rec_probe = probe.clone();
    let rec_key = key.clone();
    let slot = div()
        .relative()
        .flex_none()
        .w(px(slot_w))
        .h(px(slot_h))
        .child(
            canvas(
                move |bounds, window, _| {
                    rec_probe.record(
                        &rec_key,
                        HeroRect {
                            bounds,
                            viewport: window.viewport_size(),
                        },
                    )
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );

    let Some(flight) = flight.filter(|f| !motion_disabled() && f.from.viewport == viewport) else {
        return slot.child(mouse_visual(scale, &look));
    };

    let probe = probe.clone();
    let from_scale = (f32::from(flight.from.bounds.size.width) / 160.0).max(0.1);
    let from_center = flight.from.bounds.center();
    slot.child(div().absolute().top_0().left_0().with_animation(
        ("hero-mouse", flight.epoch),
        Animation::new(Duration::from_millis(HERO_MS)),
        move |el, p| {
            let Some(target) = probe.get(&key).filter(|r| r.viewport == viewport) else {
                // Destination not laid out yet (first frame only): stay hidden.
                return el.opacity(0.0).child(mouse_visual(scale, &look));
            };
            // Vertical lags horizontal a touch → a natural arc instead of a ruler line.
            let tx = critical_curve(p, 8.6);
            let ty = critical_curve(p, 7.2);
            let s = if tx >= 1.0 {
                scale
            } else {
                from_scale + (scale - from_scale) * tx
            };
            let to_center = target.bounds.center();
            let dx = f32::from(from_center.x - to_center.x) * (1.0 - tx);
            let dy = f32::from(from_center.y - to_center.y) * (1.0 - ty);
            el.left(px((slot_w - 160.0 * s) / 2.0 + dx))
                .top(px((slot_h - 240.0 * s) / 2.0 + dy))
                .child(mouse_visual(s, &look))
        },
    ))
}

pub fn mouse_visual(scale: f32, look: &MouseLook) -> Div {
    if let Some(photo) = &look.image {
        let w = 160.0 * scale;
        let h = 240.0 * scale;
        return div()
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(photo.clone())
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Contain),
            );
    }
    mouse_art(scale, look.led, look.lit, look.breathing)
}

/// Smoothly spring-animated DPI stage card wrapper (interpolates surface fill,
/// accent border, and subtle glow per tile — zero awkward flying box across gaps).
pub fn stage_card_spring(
    spring_id: impl Into<ElementId>,
    is_active: bool,
    tile: Stateful<Div>,
) -> AnyElement {
    let active_border = ACCENT.alpha(0.88);
    tile.with_spring(
        spring_id,
        SpringAnimation::new(critical_spring(500.0)).to(is_active),
        move |el, phase| {
            let bg = phase.interpolate_clamped(WELL, SELECTED_PILL);
            let border = phase.interpolate_clamped(HAIRLINE, active_border);
            let glow_alpha = phase.interpolate_clamped(0.0_f32, 0.14_f32);
            el.bg(bg)
                .border_color(border)
                .when(glow_alpha > 0.01, |d| {
                    d.shadow(vec![glow(ACCENT, glow_alpha, 10.0, 0.0)])
                })
        },
    )
    .into_any_element()
}

// ── Clean architectural multi-layer SVG mouse illustration ───────────────────

/// Crisp top-down sculpted gaming mouse illustration — separate monochrome SVG
/// layers for realistic matte-graphite shading, recessed scroll well, machined
/// tread grooves, flush contoured side buttons, soft contact shadow, and smooth
/// optional breathing LED glow.
pub fn mouse_art(scale: f32, led: Rgba, lit: bool, breathing: bool) -> Div {
    let w = 160.0 * scale;
    let h = 240.0 * scale;
    let layer = |path: &'static str, tint: Rgba| {
        svg()
            .path(path)
            .absolute()
            .top_0()
            .left_0()
            .w(px(w))
            .h(px(h))
            .text_color(tint)
    };

    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .child(layer("mouse/shadow.svg", BLACK.alpha(0.45)))
        .child(layer("mouse/side-buttons.svg", color(0x50, 0x58, 0x67)))
        .child(layer("mouse/body.svg", color(0x25, 0x2a, 0x34)))
        .child(layer("mouse/triggers.svg", color(0x31, 0x38, 0x45)))
        .child(layer("mouse/highlight.svg", WHITE.alpha(0.08)))
        .child(layer("mouse/rim.svg", color(0x63, 0x6c, 0x7e)))
        .child(layer("mouse/wheel-well.svg", color(0x0b, 0x0d, 0x11)))
        .child(layer("mouse/wheel.svg", color(0x52, 0x5b, 0x6b)))
        .child(layer("mouse/wheel-grooves.svg", color(0x14, 0x17, 0x1d)))
        .when(lit, |d| {
            let dot = div()
                .absolute()
                .left(px(77.0 * scale))
                .top(px(76.5 * scale))
                .size(px((6.0 * scale).max(4.0)))
                .rounded_full()
                .bg(led)
                .shadow(vec![glow(led, 0.85, 7.0 * scale, 1.0)]);
            if breathing {
                d.child(dot.with_animation(
                    "mouse-led-breath",
                    Animation::new(Duration::from_millis(2200))
                        .repeat()
                        .with_easing(pulsating_between(0.32, 1.0)),
                    |el, alpha| el.opacity(alpha),
                ))
            } else {
                d.child(dot)
            }
        })
}
