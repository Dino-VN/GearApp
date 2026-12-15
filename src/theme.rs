//! GearApp design system.
//!
//! A restrained industrial palette (matte obsidian canvas, slate surfaces, hairline
//! borders) plus the handful of primitives every screen is composed from. The
//! signature accent is reserved for *active* indicators and primary actions only;
//! everything else is carried by neutral tone, spacing and type hierarchy.

use gpui::{
    BoxShadow, Div, ElementId, FontWeight, Rgba, SharedString, Stateful, div, linear_color_stop,
    linear_gradient, prelude::*, px, relative,
};

const fn color(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

// ── Canvas & surfaces ────────────────────────────────────────────────────────
/// Window canvas: deep neutral matte obsidian.
pub const CANVAS: Rgba = color(0x0a, 0x0b, 0x0d);
/// Titlebar / toolbar / status bar chrome (a hair above canvas).
pub const CHROME: Rgba = color(0x0e, 0x0f, 0x12);
/// Primary elevated surface (panels, device cards).
pub const SURFACE: Rgba = color(0x13, 0x14, 0x18);
/// Raised controls sitting on a surface (segment thumbs, secondary buttons).
pub const RAISED: Rgba = color(0x1b, 0x1d, 0x22);
/// Hover state for interactive surfaces.
pub const HOVER: Rgba = color(0x21, 0x23, 0x29);
/// Recessed wells: segmented tracks, meters, sliders.
pub const WELL: Rgba = color(0x0c, 0x0d, 0x10);

// ── Hairlines ────────────────────────────────────────────────────────────────
pub const HAIRLINE: Rgba = color(0x22, 0x24, 0x2a);
pub const HAIRLINE_STRONG: Rgba = color(0x2f, 0x32, 0x39);

// ── Type ─────────────────────────────────────────────────────────────────────
pub const TEXT: Rgba = color(0xec, 0xed, 0xef);
pub const TEXT_2: Rgba = color(0xa0, 0xa4, 0xab);
pub const TEXT_3: Rgba = color(0x6c, 0x70, 0x78);
pub const TEXT_4: Rgba = color(0x45, 0x49, 0x50);

// ── Signal colors ────────────────────────────────────────────────────────────
/// Signature accent — active indicators & primary actions only.
pub const ACCENT: Rgba = color(0x3e, 0x8b, 0xff);
pub const ACCENT_HOVER: Rgba = color(0x5a, 0x9d, 0xff);
pub const ON_ACCENT: Rgba = color(0xff, 0xff, 0xff);
/// Charging / healthy / connected.
pub const POSITIVE: Rgba = color(0x31, 0xc7, 0x7c);
/// Low battery / attention.
pub const WARNING: Rgba = color(0xf2, 0xa9, 0x3b);
/// Critical battery / errors / destructive.
pub const CRITICAL: Rgba = color(0xff, 0x5b, 0x5f);

const BLACK: Rgba = color(0, 0, 0);
const WHITE: Rgba = color(0xff, 0xff, 0xff);

/// Convert a hardware `(r, g, b)` DPI stage color into a GPUI color.
pub fn stage_rgb((r, g, b): (u8, u8, u8)) -> Rgba {
    color(r, g, b)
}

/// Soft colored halo (LEDs, focus glows).
pub fn glow(c: Rgba, alpha: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow::new(px(0.0), px(0.0), c.alpha(alpha).into())
        .blur_radius(px(blur))
        .spread_radius(px(spread))
}

/// Ambient drop shadow for floating, elevated surfaces.
pub fn elevation() -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.35).into()).blur_radius(px(1.0)),
        BoxShadow::new(px(0.0), px(12.0), BLACK.alpha(0.35).into())
            .blur_radius(px(28.0))
            .spread_radius(px(-8.0)),
    ]
}

// ── Typography helpers ───────────────────────────────────────────────────────

/// A text run with an explicit size & color.
pub fn label(text: impl Into<SharedString>, size: f32, c: Rgba) -> Div {
    div().text_size(px(size)).text_color(c).child(text.into())
}

/// Small uppercase section marker ("SENSITIVITY", "POWER").
pub fn eyebrow(text: impl Into<SharedString>) -> Div {
    label(text, 10.5, TEXT_3).font_weight(FontWeight::SEMIBOLD)
}

// ── Structure ────────────────────────────────────────────────────────────────

/// Elevated surface with a single hairline.
pub fn panel() -> Div {
    div()
        .bg(SURFACE)
        .border_1()
        .border_color(HAIRLINE)
        .rounded(px(14.0))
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
    /// Accent-filled primary action.
    Primary,
    /// Neutral raised button with hairline.
    Secondary,
    /// Text-only quiet action (hover reveals surface).
    Ghost,
}

pub fn button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    kind: ButtonKind,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .h(px(32.0))
        .px(px(14.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(8.0))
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

/// Square glyph button (⚙, ↻). Optional dot badge for pending attention.
pub fn icon_button(id: impl Into<ElementId>, glyph: &'static str, badge: bool) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .size(px(32.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(HAIRLINE)
        .bg(SURFACE)
        .cursor_pointer()
        .text_size(px(15.0))
        .text_color(TEXT_2)
        .hover(|s| s.bg(HOVER).text_color(TEXT).border_color(HAIRLINE_STRONG))
        .child(glyph)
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
                    .border_color(SURFACE),
            )
        })
}

/// macOS-style switch (visual only — the parent row owns the click).
pub fn switch(on: bool) -> Div {
    div()
        .w(px(34.0))
        .h(px(20.0))
        .flex_none()
        .rounded_full()
        .p(px(2.0))
        .flex()
        .items_center()
        .bg(if on { ACCENT } else { color(0x2a, 0x2d, 0x33) })
        .when(on, |d| d.justify_end())
        .when(!on, |d| d.justify_start())
        .child(
            div()
                .size(px(16.0))
                .rounded_full()
                .bg(if on { WHITE } else { color(0x8a, 0x8f, 0x98) })
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.4).into()).blur_radius(px(2.0)),
                ]),
        )
}

/// Recessed track hosting `segment`s.
pub fn segmented() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .p(px(3.0))
        .rounded(px(10.0))
        .bg(WELL)
        .border_1()
        .border_color(HAIRLINE)
}

/// One option inside a `segmented` track. The active option becomes a raised
/// neutral thumb (no accent flood); disabled options are dimmed & inert.
pub fn segment(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .h(px(30.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .text_size(px(12.5))
        .when(active, |d| {
            d.bg(HOVER)
                .border_1()
                .border_color(HAIRLINE_STRONG)
                .text_color(TEXT)
                .font_weight(FontWeight::SEMIBOLD)
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.45).into()).blur_radius(px(2.0)),
                ])
        })
        .when(!active && enabled, |d| {
            d.text_color(TEXT_2)
                .cursor_pointer()
                .hover(|s| s.bg(RAISED).text_color(TEXT))
        })
        .when(!enabled, |d| d.text_color(TEXT_4))
        .child(text.into())
}

/// DPI stage chip for a `segmented` track: LED dot + DPI value.
pub fn stage_chip(id: impl Into<ElementId>, dpi: u32, led: Rgba, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .h(px(38.0))
        .px(px(12.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .rounded(px(7.0))
        .child(
            div()
                .size(px(8.0))
                .rounded_full()
                .bg(led)
                .when(active, |d| d.shadow(vec![glow(led, 0.7, 6.0, 0.0)])),
        )
        .child(
            label(format!("{dpi}"), 13.5, if active { TEXT } else { TEXT_2 }).font_weight(
                if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                },
            ),
        )
        .when(active, |d| {
            d.bg(HOVER)
                .border_1()
                .border_color(HAIRLINE_STRONG)
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(1.0), BLACK.alpha(0.45).into()).blur_radius(px(2.0)),
                ])
        })
        .when(!active, |d| d.cursor_pointer().hover(|s| s.bg(RAISED)))
}

/// Full-width settings row: title, description and trailing switch. The whole
/// row is the hit target.
pub fn toggle_row(
    id: impl Into<ElementId>,
    title: &'static str,
    desc: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .px(px(18.0))
        .py(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.0))
        .cursor_pointer()
        .hover(|s| s.bg(RAISED))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(label(title, 13.5, TEXT).font_weight(FontWeight::MEDIUM))
                .child(label(desc, 12.0, TEXT_3)),
        )
        .child(switch(on))
}

/// Key / value line for identity & info tables.
pub fn info_row(key: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .py(px(11.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.0))
        .child(label(key, 13.0, TEXT_2))
        .child(label(value, 13.0, TEXT).font_weight(FontWeight::MEDIUM))
}

/// Compact status capsule with a colored status dot.
pub fn status_pill(text: impl Into<SharedString>, dot: Rgba) -> Div {
    div()
        .h(px(22.0))
        .px(px(9.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .rounded_full()
        .bg(RAISED)
        .border_1()
        .border_color(HAIRLINE)
        .child(div().size(px(6.0)).rounded_full().bg(dot))
        .child(label(text, 11.0, TEXT_2).font_weight(FontWeight::MEDIUM))
}

/// Semantic battery color: charging → positive, ≤10% critical, ≤20% warning.
pub fn battery_color(level: Option<u8>, charging: bool, online: bool) -> Rgba {
    if !online {
        TEXT_4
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

/// Horizontal battery glyph with proportional fill.
pub fn battery_glyph(level: Option<u8>, charging: bool, online: bool) -> Div {
    let c = battery_color(level, charging, online);
    let ratio = level
        .map(|b| (b as f32 / 100.0).clamp(0.06, 1.0))
        .unwrap_or(0.0);
    let frame = if online { TEXT_3 } else { TEXT_4 };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(1.5))
        .child(
            div()
                .w(px(22.0))
                .h(px(11.0))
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
        .child(div().w(px(2.0)).h(px(4.0)).rounded_r(px(1.0)).bg(frame))
}

/// Horizontal proportional meter (DPI range, etc.).
pub fn meter(ratio: f32, fill: Rgba) -> Div {
    div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .bg(WELL)
        .border_1()
        .border_color(HAIRLINE)
        .child(
            div()
                .h_full()
                .w(relative(ratio.clamp(0.02, 1.0)))
                .rounded_full()
                .bg(fill)
                .shadow(vec![glow(fill, 0.35, 8.0, 0.0)]),
        )
}

// ── Hardware illustration ────────────────────────────────────────────────────

/// Layered top-down mouse silhouette built from GPUI primitives:
/// split L/R buttons, recessed scroll wheel with DPI-stage LED halo, DPI
/// button + status LED, protruding thumb buttons, palm contour highlight and a
/// soft floor shadow. `scale = 1.0` renders roughly 124 × 200 px.
pub fn mouse_art(scale: f32, led: Rgba, lit: bool) -> Div {
    const W: f32 = 112.0;
    const H: f32 = 184.0;
    const BTN_H: f32 = 82.0;
    let p = |v: f32| px(v * scale);
    let led_on = if lit { led } else { TEXT_4 };
    let mid = W / 2.0;

    let thumb = |top: f32| {
        div()
            .absolute()
            .left(p(0.0))
            .top(p(top))
            .w(p(9.0))
            .h(p(25.0))
            .rounded(p(4.0))
            .border_1()
            .border_color(color(0x4a, 0x4e, 0x56))
            .bg(linear_gradient(
                90.0,
                linear_color_stop(color(0x3d, 0x40, 0x47), 0.0),
                linear_color_stop(color(0x26, 0x28, 0x2d), 1.0),
            ))
    };

    let button_half = |left_side: bool| {
        let d = div()
            .absolute()
            .top(p(0.0))
            .w(p(mid - 1.0))
            .h(p(BTN_H))
            .border_b_1()
            .border_color(BLACK.alpha(0.55))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(color(0x35, 0x38, 0x3f), 0.0),
                linear_color_stop(color(0x23, 0x25, 0x2a), 1.0),
            ));
        if left_side {
            d.left(p(0.0)).rounded_tl(p(56.0)).rounded_bl(p(4.0))
        } else {
            d.right(p(0.0)).rounded_tr(p(56.0)).rounded_br(p(4.0))
        }
    };

    let ridge = |top: f32| {
        div()
            .absolute()
            .left(p(2.0))
            .top(p(top))
            .w(p(6.0))
            .h(p(1.2))
            .rounded_full()
            .bg(BLACK.alpha(0.55))
    };

    let shell = div()
        .absolute()
        .left(p(6.0))
        .top(p(0.0))
        .w(p(W))
        .h(p(H))
        .rounded_t(p(56.0))
        .rounded_b(p(52.0))
        .border_1()
        .border_color(color(0x3a, 0x3d, 0x44))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(color(0x2c, 0x2f, 0x35), 0.0),
            linear_color_stop(color(0x13, 0x14, 0x17), 1.0),
        ))
        .shadow(vec![
            BoxShadow::new(px(0.0), p(14.0), BLACK.alpha(0.55).into()).blur_radius(p(26.0)),
        ])
        // Split primary buttons + center seam.
        .child(button_half(true))
        .child(button_half(false))
        .child(
            div()
                .absolute()
                .left(p(mid - 1.5))
                .top(p(0.0))
                .w(p(2.0))
                .h(p(BTN_H))
                .bg(CANVAS),
        )
        // Palm contour highlight.
        .child(
            div()
                .absolute()
                .left(p(14.0))
                .top(p(BTN_H + 12.0))
                .w(p(W - 30.0))
                .h(p(70.0))
                .rounded_t(p(22.0))
                .rounded_b(p(40.0))
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(WHITE.alpha(0.05), 0.0),
                    linear_color_stop(WHITE.alpha(0.0), 1.0),
                )),
        )
        // Left-edge specular.
        .child(
            div()
                .absolute()
                .left(p(5.0))
                .top(p(34.0))
                .w(p(1.5))
                .h(p(108.0))
                .rounded_full()
                .bg(WHITE.alpha(0.07)),
        )
        // Scroll wheel well with LED halo.
        .child(
            div()
                .absolute()
                .left(p(mid - 9.0))
                .top(p(16.0))
                .w(p(18.0))
                .h(p(42.0))
                .rounded(p(9.0))
                .bg(color(0x08, 0x09, 0x0b))
                .border_1()
                .border_color(if lit {
                    led.alpha(0.65)
                } else {
                    HAIRLINE_STRONG
                })
                .when(lit, |d| d.shadow(vec![glow(led, 0.45, 14.0 * scale, 1.0)]))
                .child(
                    div()
                        .absolute()
                        .left(p(3.0))
                        .top(p(5.0))
                        .w(p(10.0))
                        .h(p(30.0))
                        .rounded(p(5.0))
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(color(0x2a, 0x2c, 0x31), 0.0),
                            linear_color_stop(color(0x46, 0x49, 0x50), 1.0),
                        ))
                        .child(ridge(6.0))
                        .child(ridge(11.0))
                        .child(ridge(16.0))
                        .child(ridge(21.0)),
                ),
        )
        // DPI button.
        .child(
            div()
                .absolute()
                .left(p(mid - 5.5))
                .top(p(64.0))
                .w(p(11.0))
                .h(p(13.0))
                .rounded(p(3.0))
                .bg(color(0x1c, 0x1e, 0x22))
                .border_1()
                .border_color(color(0x3a, 0x3d, 0x44)),
        )
        // DPI stage status LED.
        .child(
            div()
                .absolute()
                .left(p(mid - 3.0))
                .top(p(BTN_H + 9.0))
                .size(p(6.0))
                .rounded_full()
                .bg(led_on)
                .when(lit, |d| d.shadow(vec![glow(led, 0.8, 8.0 * scale, 0.5)])),
        )
        // Rear light strip.
        .child(
            div()
                .absolute()
                .left(p(mid - 10.0))
                .bottom(p(20.0))
                .w(p(20.0))
                .h(p(2.0))
                .rounded_full()
                .bg(if lit {
                    led.alpha(0.55)
                } else {
                    TEXT_4.alpha(0.6)
                }),
        );

    div()
        .relative()
        .flex_none()
        .w(p(W + 12.0))
        .h(p(H + 16.0))
        // Floor shadow.
        .child(
            div()
                .absolute()
                .left(p(22.0))
                .bottom(p(2.0))
                .w(p(W - 20.0))
                .h(p(10.0))
                .rounded_full()
                .bg(BLACK.alpha(0.6))
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), BLACK.alpha(0.7).into()).blur_radius(p(12.0)),
                ]),
        )
        // Ambient LED bloom behind the shell.
        .when(lit, |d| {
            d.child(
                div()
                    .absolute()
                    .left(p(6.0 + mid - 28.0))
                    .top(p(8.0))
                    .size(p(56.0))
                    .rounded_full()
                    .bg(led.alpha(0.05))
                    .shadow(vec![glow(led, 0.16, 46.0 * scale, 6.0 * scale)]),
            )
        })
        // Thumb buttons peek out from under the left flank.
        .child(thumb(92.0))
        .child(thumb(121.0))
        .child(shell)
}
