//! GearApp design system.
//!
//! Neutral matte obsidian surfaces, high-contrast typography (>= 4.5:1 for
//! secondary labels, legible disabled states), restrained macOS/Linear neutral
//! filled pills (accent blue reserved strictly for primary actions, switches,
//! and the active DPI stage), exact concentric corner radii, and clean vector SVGs.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, BoxShadow, Div, ElementId, FontWeight, Rgba,
    SharedString, SpringAnimation, SpringConfig, Stateful, div, prelude::*, pulsating_between, px,
    relative, svg,
};

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavDir {
    Forward,
    Back,
    Up,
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
pub const SELECTED_PILL: Rgba = color(0x27, 0x2c, 0x37);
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
pub const ACCENT_HOVER: Rgba = color(0x59, 0x9e, 0xff);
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
            .bg(ACCENT)
            .text_color(ON_ACCENT)
            .font_weight(FontWeight::SEMIBOLD)
            .hover(|s| s.bg(ACCENT_HOVER)),
        ButtonKind::Secondary => base
            .bg(RAISED)
            .border_1()
            .border_color(HAIRLINE_STRONG)
            .text_color(TEXT)
            .hover(|s| s.bg(HOVER)),
        ButtonKind::Ghost => base
            .text_color(TEXT_2)
            .hover(|s| s.bg(HOVER).text_color(TEXT)),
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

/// Physics-spring animated toggle switch (smooth thumb glide + track color blend).
pub fn switch(id: impl Into<ElementId>, on: bool, enabled: bool) -> AnyElement {
    let off_track = if enabled {
        color(0x30, 0x35, 0x41)
    } else {
        color(0x23, 0x27, 0x30)
    };
    let on_track = if enabled {
        ACCENT
    } else {
        color(0x23, 0x27, 0x30)
    };
    let off_thumb = if enabled {
        color(0xac, 0xb2, 0xbe)
    } else {
        TEXT_DISABLED
    };
    let on_thumb = if enabled { WHITE } else { TEXT_DISABLED };
    let target = on && enabled;

    div()
        .w(px(34.0))
        .h(px(20.0))
        .flex_none()
        .rounded_full()
        .p(px(2.0))
        .flex()
        .items_center()
        .with_spring(
            id,
            SpringAnimation::new(SpringConfig::new(420.0, 30.0, 1.0)).to(target),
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
                        .shadow(vec![
                            BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.35).into())
                                .blur_radius(px(2.0)),
                        ]),
                )
            },
        )
        .into_any_element()
}

/// Recessed segmented control with a physics-spring sliding pill indicator
/// behind `count` equal-width segments.
pub fn segmented_spring(
    id: impl Into<ElementId>,
    active_index: Option<usize>,
    count: usize,
    items: Vec<AnyElement>,
) -> Div {
    let count_f = count.max(1) as f32;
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
                    .border_color(HAIRLINE_STRONG)
                    .shadow(vec![
                        BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.35).into())
                            .blur_radius(px(2.0)),
                    ])
                    .with_spring(
                        id,
                        SpringAnimation::new(SpringConfig::new(380.0, 30.0, 1.0)).to(clamped),
                        move |pill, pos| {
                            let safe_pos = pos.clamp(-0.08, count_f - 0.92);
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
            d.text_color(TEXT_DISABLED).font_weight(FontWeight::MEDIUM)
        })
        .when(!active && enabled, |d| {
            d.text_color(TEXT_2)
                .cursor_pointer()
                .hover(|s| s.bg(WHITE.alpha(0.04)).text_color(TEXT))
        })
        .when(!active && !enabled, |d| d.text_color(TEXT_DISABLED))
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
    title: &'static str,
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

pub fn battery_glyph(level: Option<u8>, charging: bool, online: bool) -> Div {
    let c = battery_color(level, charging, online);
    let ratio = level
        .map(|b| (b as f32 / 100.0).clamp(0.08, 1.0))
        .unwrap_or(0.0);
    let frame = if online { TEXT_2 } else { TEXT_DISABLED };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(1.5))
        .child(
            div()
                .w(px(23.0))
                .h(px(12.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(frame)
                .p(px(1.5))
                .child(
                    div()
                        .h_full()
                        .w(relative(ratio))
                        .rounded(px(1.5))
                        .bg(if c == TEXT { TEXT_2 } else { c }),
                ),
        )
        .child(div().w(px(2.0)).h(px(5.0)).rounded_r(px(1.0)).bg(frame))
}

/// Logarithmic DPI position in `[0.0, 1.0]`.
pub fn dpi_bar_ratio(dpi: u32, min_dpi: u32, max_dpi: u32) -> f32 {
    let min_l = (min_dpi.max(50) as f32).ln();
    let max_l = (max_dpi.max(min_dpi + 1) as f32).ln();
    let cur_l = (dpi.clamp(min_dpi, max_dpi) as f32).ln();
    ((cur_l - min_l) / (max_l - min_l)).clamp(0.0, 1.0)
}

/// Logarithmic DPI track with physics-spring animated fill & thumb, stage-colored
/// markers along the track, and well-spaced static scale ticks.
pub fn dpi_scale_bar(
    dpi: u32,
    min_dpi: u32,
    max_dpi: u32,
    stage_markers: &[(u32, Rgba)],
) -> Div {
    let target_r = dpi_bar_ratio(dpi, min_dpi, max_dpi).clamp(0.015, 0.985);
    let mid_ticks: &[u32] = &[400, 1_600, 6_400];
    let markers: Vec<(f32, Rgba)> = stage_markers
        .iter()
        .filter(|&&(sv, _)| sv != dpi && sv >= min_dpi && sv <= max_dpi)
        .map(|&(sv, col)| (dpi_bar_ratio(sv, min_dpi, max_dpi).clamp(0.015, 0.985), col))
        .collect();

    let track = div()
        .relative()
        .w_full()
        .h(px(14.0))
        .flex()
        .items_center()
        .with_spring(
            "dpi-scale-spring",
            SpringAnimation::new(SpringConfig::new(260.0, 26.0, 1.0)).to(target_r),
            move |el, r| {
                let r = r.clamp(0.015, 0.985);
                let mut t = el.child(
                    div()
                        .w_full()
                        .h(px(5.0))
                        .rounded_full()
                        .bg(WELL)
                        .border_1()
                        .border_color(HAIRLINE)
                        .child(div().h_full().w(relative(r)).rounded_full().bg(ACCENT)),
                );
                for &(sr, col) in &markers {
                    t = t.child(
                        div()
                            .absolute()
                            .left(relative(sr))
                            .ml(px(-3.0))
                            .size(px(6.0))
                            .rounded_full()
                            .bg(col)
                            .border_1()
                            .border_color(SURFACE),
                    );
                }
                t.child(
                    div()
                        .absolute()
                        .left(relative(r))
                        .ml(px(-6.5))
                        .size(px(13.0))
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

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(track)
        .child(tick_row)
}

/// Smooth directional GPU-accelerated slide + fade transition for screen and tab navigation.
pub fn animate_enter(id: impl Into<ElementId>, dir: NavDir, el: Div) -> AnyElement {
    div()
        .w_full()
        .overflow_hidden()
        .child(
            el.relative().with_animation(
                id,
                Animation::new(Duration::from_millis(240)).with_easing(ease_out_cubic),
                move |d, t| {
                    let rem = 1.0 - t;
                    let d = d.opacity(t);
                    match dir {
                        NavDir::Forward => d.left(px(rem * 28.0)),
                        NavDir::Back => d.left(px(-rem * 28.0)),
                        NavDir::Up => d.top(px(rem * 16.0)),
                    }
                },
            ),
        )
        .into_any_element()
}

/// Smooth GPU-accelerated fade + slide when revealing inline controls.
pub fn animate_reveal(id: impl Into<ElementId>, el: Div) -> AnyElement {
    el.relative()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(210)).with_easing(ease_out_cubic),
            |d, t| d.opacity(t).left(px((1.0 - t) * 14.0)),
        )
        .into_any_element()
}

/// 4-slot DPI stage row with a physics-spring sliding active selection frame
/// gliding smoothly between stages behind the labels.
pub fn dpi_stage_row(
    spring_id: impl Into<ElementId>,
    active_index: usize,
    count: usize,
    height: f32,
    slots: Vec<AnyElement>,
) -> Div {
    let count_f = count.max(1) as f32;
    let clamped = (active_index.min(count.saturating_sub(1))) as f32;

    let bg_slots: Vec<AnyElement> = (0..count)
        .map(|_| {
            div()
                .flex_1()
                .h_full()
                .px(px(5.0))
                .child(
                    div()
                        .size_full()
                        .rounded(px(9.0))
                        .bg(WELL)
                        .border_1()
                        .border_color(HAIRLINE),
                )
                .into_any_element()
        })
        .collect();

    div()
        .relative()
        .h(px(height))
        .mx(px(-5.0))
        // Layer 0: recessed static wells
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_stretch()
                .children(bg_slots),
        )
        // Layer 1: physics-spring sliding active frame
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(1.0 / count_f))
                .px(px(5.0))
                .with_spring(
                    spring_id,
                    SpringAnimation::new(SpringConfig::new(360.0, 29.0, 1.0)).to(clamped),
                    move |frame, pos| {
                        let safe = pos.clamp(-0.08, count_f - 0.92);
                        frame.left(relative(safe / count_f))
                    },
                )
                .child(
                    div()
                        .size_full()
                        .rounded(px(9.0))
                        .bg(SELECTED_PILL)
                        .border_1()
                        .border_color(ACCENT.alpha(0.9))
                        .shadow(vec![glow(ACCENT, 0.16, 10.0, 0.0)]),
                ),
        )
        // Layer 2: interactive transparent content slots
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_stretch()
                .children(slots),
        )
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
