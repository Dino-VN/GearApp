//! Studio stage backdrop — cached radial glow texture with sub-level dithering
//! and subtle mid-band architectural dot grid.

use std::sync::{Arc, OnceLock};

use gpui::{AnyElement, Bounds, Rgba, Size, canvas, div, point, prelude::*, px};

use super::palette::{StudioPalette, palette};

const fn c(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

/// The reference uses an ellipse sized to the farthest corner. Normalized
/// coordinates let every window size reuse one texture per theme.
fn stage_glow(p: StudioPalette) -> Arc<gpui::RenderImage> {
    static LIGHT: OnceLock<Arc<gpui::RenderImage>> = OnceLock::new();
    static DARK: OnceLock<Arc<gpui::RenderImage>> = OnceLock::new();
    let cache = if p.dark { &DARK } else { &LIGHT };
    cache
        .get_or_init(|| {
            const N: u32 = 768;
            let cy = if p.dark { 0.42 } else { 0.39 };
            let middle = if p.dark {
                c(0x29, 0x3b, 0x37)
            } else {
                c(0xea, 0xf0, 0xee)
            };
            let mut seed = 0x4a67_u32;
            let pixels = image::RgbaImage::from_fn(N, N, |x, y| {
                let dx = ((x as f32 + 0.5) / N as f32 - 0.47) / 0.53;
                let dy = ((y as f32 + 0.5) / N as f32 - cy) / (1.0 - cy);
                let r = ((dx * dx + dy * dy) * 0.5).sqrt().min(1.0);
                let (a, b, t) = if r < 0.6 {
                    (p.stage_glow, middle, r / 0.6)
                } else {
                    (middle, p.stage_bg, (r - 0.6) / 0.4)
                };
                // Stable sub-level dithering before 8-bit BGRA quantization.
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let dither = (seed >> 16) as f32 / 65536.0;
                let mix = |a: f32, b: f32| ((a + (b - a) * t) * 255.0 + dither) as u8;
                image::Rgba([mix(a.b, b.b), mix(a.g, b.g), mix(a.r, b.r), 255])
            });
            Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)]))
        })
        .clone()
}

pub fn studio_stage_backdrop(p: StudioPalette) -> AnyElement {
    let layer = |dark: bool, opacity: f32| {
        // Cache only the two endpoint images, never an intermediate palette.
        let glow = stage_glow(palette(dark));
        div().absolute().inset_0().opacity(opacity).child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let _ = window.paint_image(bounds, bounds, Default::default(), glow, 0, false);
                },
            )
            .size_full(),
        )
    };
    div()
        .absolute()
        .inset_0()
        // The upper image already attenuates the lower one via source-over blending.
        .when(p.dark_mix < 1., |d| d.child(layer(false, 1.)))
        .when(p.dark_mix > 0., |d| d.child(layer(true, p.dark_mix)))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let x0 = f32::from(bounds.origin.x);
                    let y0 = f32::from(bounds.origin.y);
                    let w = f32::from(bounds.size.width).max(1.0);
                    let h = f32::from(bounds.size.height).max(1.0);
                    // Subtle dot grid inside vertical mid-band (12%..84%)
                    let step = 18.0_f32;
                    let gy0 = y0 + h * 0.12;
                    let gy1 = y0 + h * 0.83;
                    let mut y = (gy0 + ((gy1 - gy0) % step) * 0.5).round();
                    while y <= gy1 {
                        let fy = ((y - gy0) / (gy1 - gy0).max(1.0)).clamp(0.0, 1.0);
                        let fade = (fy * 4.0).min(1.0).min(((1.0 - fy) * 4.0).min(1.0));
                        if fade > 0.05 {
                            let dot_col = p.grid_dot.alpha(p.grid_dot.a * fade);
                            let mut x = (x0 + (w % step) * 0.5).round();
                            while x < x0 + w {
                                let rect =
                                    Bounds::new(point(px(x), px(y)), Size::new(px(2.0), px(2.0)));
                                window.paint_quad(gpui::fill(rect, dot_col).corner_radii(px(1.0)));
                                x += step;
                            }
                        }
                        y += step;
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}
