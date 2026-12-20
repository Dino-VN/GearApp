//! Studio stage backdrop — cached radial glow texture with sub-level dithering
//! and subtle mid-band architectural dot grid, evictable when hidden in tray.

use std::sync::{Arc, Mutex};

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

#[derive(Clone)]
struct DotTiles {
    top: Arc<gpui::RenderImage>,
    mid: Arc<gpui::RenderImage>,
    bot: Arc<gpui::RenderImage>,
}

#[derive(Default)]
struct BackdropCache {
    glow_light: Option<Arc<gpui::RenderImage>>,
    glow_dark: Option<Arc<gpui::RenderImage>>,
    dots_light: Option<DotTiles>,
    dots_dark: Option<DotTiles>,
}

static BACKDROP_CACHE: Mutex<BackdropCache> = Mutex::new(BackdropCache {
    glow_light: None,
    glow_dark: None,
    dots_light: None,
    dots_dark: None,
});

/// Release cached backdrop textures when the last window closes to tray.
pub fn clear_backdrop_caches() {
    if let Ok(mut cache) = BACKDROP_CACHE.lock() {
        cache.glow_light = None;
        cache.glow_dark = None;
        cache.dots_light = None;
        cache.dots_dark = None;
    }
}

/// The reference uses an ellipse sized to the farthest corner. Normalized
/// coordinates let every window size reuse one `256×256` texture per theme
/// (bilinearly upscaled cleanly by the GPU at 1/9th the RAM of `768×768`).
fn stage_glow(p: StudioPalette) -> Arc<gpui::RenderImage> {
    let mut cache = BACKDROP_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let slot = if p.dark {
        &mut cache.glow_dark
    } else {
        &mut cache.glow_light
    };
    if let Some(existing) = slot {
        return existing.clone();
    }
    const N: u32 = 256;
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
    let img = Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)]));
    *slot = Some(img.clone());
    img
}

/// Pre-baked 2× Retina tileable architectural dot-grid strips at exact 18pt pitch
/// (zero stretching horizontally or vertically). Replaces 1,250–5,600 per-frame
/// `paint_quad` calls with ~12–20 crisp tiled `paint_image` draws.
const DOT_STEP: u32 = 18;
const DOT_SCALE: u32 = 2;
const DOT_TILE_COLS: u32 = 8;
const DOT_MID_ROWS: u32 = 8;
const DOT_CAP_ROWS: u32 = 7;
const DOT_TILE_W_PT: f32 = (DOT_TILE_COLS * DOT_STEP) as f32;
const DOT_MID_H_PT: f32 = (DOT_MID_ROWS * DOT_STEP) as f32;
const DOT_CAP_H_PT: f32 = (DOT_CAP_ROWS * DOT_STEP) as f32;

fn bake_dot_tile(dot: Rgba, rows: u32, row_fade: impl Fn(u32) -> f32) -> Arc<gpui::RenderImage> {
    let w_px = DOT_TILE_COLS * DOT_STEP * DOT_SCALE;
    let h_px = rows * DOT_STEP * DOT_SCALE;
    let b = (dot.b * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (dot.g * 255.0).round().clamp(0.0, 255.0) as u8;
    let r = (dot.r * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut pixels = image::RgbaImage::from_pixel(w_px, h_px, image::Rgba([0, 0, 0, 0]));
    let step_px = DOT_STEP * DOT_SCALE;
    let half_step = step_px / 2;

    // 4×4 physical px (= 2×2 logical pt) rounded dot coverage kernel matching corner_radii(1px).
    const KERNEL: [[f32; 4]; 4] = [
        [0.45, 0.95, 0.95, 0.45],
        [0.95, 1.00, 1.00, 0.95],
        [0.95, 1.00, 1.00, 0.95],
        [0.45, 0.95, 0.95, 0.45],
    ];

    for row in 0..rows {
        let fade = row_fade(row).clamp(0.0, 1.0);
        if fade <= 0.05 {
            continue;
        }
        let cy = row * step_px + half_step;
        let base_a = dot.a * fade * 255.0;
        for col in 0..DOT_TILE_COLS {
            let cx = col * step_px + half_step;
            for (dy, krow) in KERNEL.iter().enumerate() {
                for (dx, &cov) in krow.iter().enumerate() {
                    let a = (base_a * cov).round().clamp(0.0, 255.0) as u8;
                    if a > 0 {
                        pixels.put_pixel(
                            cx - 2 + dx as u32,
                            cy - 2 + dy as u32,
                            image::Rgba([b, g, r, a]),
                        );
                    }
                }
            }
        }
    }
    Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)]))
}

fn stage_dot_tiles(dark: bool) -> DotTiles {
    let mut cache = BACKDROP_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let slot = if dark {
        &mut cache.dots_dark
    } else {
        &mut cache.dots_light
    };
    if let Some(existing) = slot {
        return existing.clone();
    }
    let dot = palette(dark).grid_dot;
    let top = bake_dot_tile(dot, DOT_CAP_ROWS, |row| {
        (row as f32 + 0.5) / DOT_CAP_ROWS as f32
    });
    let mid = bake_dot_tile(dot, DOT_MID_ROWS, |_| 1.0);
    let bot = bake_dot_tile(dot, DOT_CAP_ROWS, |row| {
        (DOT_CAP_ROWS as f32 - row as f32 - 0.5) / DOT_CAP_ROWS as f32
    });
    let tiles = DotTiles { top, mid, bot };
    *slot = Some(tiles.clone());
    tiles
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
    let dot_tiles = stage_dot_tiles(p.dark);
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

                    let step = DOT_STEP as f32;
                    let gy0 = y0 + h * 0.12;
                    let gy1 = y0 + h * 0.83;
                    let band_rows = ((gy1 - gy0) / step).floor().max(0.0) as u32;
                    if band_rows == 0 {
                        return;
                    }
                    let band_h = band_rows as f32 * step;
                    let band_y0 = (gy0 + ((gy1 - gy0) - band_h) * 0.5).round();
                    let band_y1 = band_y0 + band_h;

                    // Align horizontal tile origin so every dot centers on the exact 18pt grid.
                    let mut start_x = (x0 + (w % step) * 0.5 - step * 0.5).round();
                    if start_x > x0 {
                        start_x -= step;
                    }

                    let paint_row_strip =
                        |window: &mut gpui::Window,
                         clip_y0: f32,
                         clip_h: f32,
                         img_y0: f32,
                         img_h: f32,
                         img: &Arc<gpui::RenderImage>| {
                            if clip_h <= 0.0 {
                                return;
                            }
                            let clip = Bounds::new(
                                point(px(x0), px(clip_y0)),
                                Size::new(px(w), px(clip_h)),
                            );
                            let mut x = start_x;
                            while x < x0 + w {
                                let tile_bounds = Bounds::new(
                                    point(px(x), px(img_y0)),
                                    Size::new(px(DOT_TILE_W_PT), px(img_h)),
                                );
                                // Arg 1 = visible clip rect, Arg 2 = unstretched target image rect.
                                let _ = window.paint_image(
                                    clip,
                                    tile_bounds,
                                    Default::default(),
                                    img.clone(),
                                    0,
                                    false,
                                );
                                x += DOT_TILE_W_PT;
                            }
                        };

                    let cap_rows = (band_rows / 2).min(DOT_CAP_ROWS);
                    let top_h = cap_rows as f32 * step;
                    let bot_h = cap_rows as f32 * step;
                    paint_row_strip(
                        window,
                        band_y0,
                        top_h,
                        band_y0,
                        DOT_CAP_H_PT,
                        &dot_tiles.top,
                    );

                    let mid_y0 = band_y0 + top_h;
                    let mid_y1 = band_y1 - bot_h;
                    let mut y = mid_y0;
                    while y < mid_y1 {
                        let remaining = (mid_y1 - y).min(DOT_MID_H_PT);
                        paint_row_strip(window, y, remaining, y, DOT_MID_H_PT, &dot_tiles.mid);
                        y += DOT_MID_H_PT;
                    }

                    let bot_clip_y0 = band_y1 - bot_h;
                    let bot_img_y0 = band_y1 - DOT_CAP_H_PT;
                    paint_row_strip(
                        window,
                        bot_clip_y0,
                        bot_h,
                        bot_img_y0,
                        DOT_CAP_H_PT,
                        &dot_tiles.bot,
                    );
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}
