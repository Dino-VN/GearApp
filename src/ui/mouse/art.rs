//! 2D mouse product visual and multi-layer SVG fallback illustration.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, Div, ObjectFit, RenderImage, Rgba, div, img, prelude::*,
    pulsating_between, px, svg,
};

use crate::ui::kit::glow;

const fn color(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

const WHITE: Rgba = color(0xff, 0xff, 0xff);
const BLACK: Rgba = color(0x00, 0x00, 0x00);

#[derive(Clone)]
pub struct MouseLook {
    pub led: Rgba,
    pub lit: bool,
    pub breathing: bool,
    pub image: Option<Arc<RenderImage>>,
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
                d.child(
                    dot.with_animation(
                        "mouse-led-breath",
                        Animation::new(Duration::from_millis(2200))
                            .repeat()
                            .with_easing(pulsating_between(0.32, 1.0)),
                        |el, alpha| el.opacity(alpha),
                    ),
                )
            } else {
                d.child(dot)
            }
        })
}
