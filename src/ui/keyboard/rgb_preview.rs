//! Live RGB effect catalog and per-key animation preview engine for
//! Akko/MonsGeek (RY5088/YC3121), Royal Kludge RK84, and AULA F75 keyboards.

use std::f32::consts::TAU;

use gpui::Rgba;

use crate::device::{KeyboardProtocol, KeyboardRgbState, KeyboardState};

/// Curated RGB effect modes supported across Akko MOD 007 HE & MonsGeek FUN60 PRO.
pub const KB_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (2, "kb.rgb_mode_breathing"),
    (3, "kb.rgb_mode_neon"),
    (4, "kb.rgb_mode_wave"),
    (5, "kb.rgb_mode_ripple"),
    (6, "kb.rgb_mode_raindrop"),
    (8, "kb.rgb_mode_reactive"),
    (11, "kb.rgb_mode_kaleidoscope"),
    (16, "kb.rgb_mode_dazzling"),
    (18, "kb.rgb_mode_meteor"),
    (24, "kb.rgb_mode_fireworks"),
];

/// Lighting effects for Royal Kludge RK84 Single Backlight (`258A:0057`).
/// Mode `0` sends brightness 0 (Off); `1..=21` map directly to SinoWealth `0x02 0x29`.
pub const RK_SINGLE_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (17, "kb.rgb_mode_static"),
    (18, "kb.rgb_mode_breathing"),
    (14, "kb.rk_mode_custom"),
    (4, "kb.rk_mode_sine_wave"),
    (2, "kb.rgb_mode_ripple"),
    (6, "kb.rk_mode_stars"),
    (20, "kb.rk_mode_shadow"),
    (21, "kb.rk_mode_flash_away"),
    (3, "kb.rk_mode_windmill"),
    (9, "kb.rk_mode_marquee"),
    (11, "kb.rk_mode_serpentine"),
    (12, "kb.rk_mode_snake"),
    (13, "kb.rk_mode_diagonal"),
    (7, "kb.rk_mode_layer"),
    (16, "kb.rk_mode_streamer"),
];

/// Full 21-effect catalog (+ Off) for Royal Kludge RK84 RGB (`258A:00C8`/`00F3`/`010D`/`00F4`).
pub const RK_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (17, "kb.rgb_mode_static"),
    (18, "kb.rgb_mode_breathing"),
    (14, "kb.rk_mode_custom"),
    (1, "kb.rk_mode_neon_stream"),
    (4, "kb.rk_mode_sine_wave"),
    (5, "kb.rk_mode_roulette"),
    (2, "kb.rgb_mode_ripple"),
    (6, "kb.rk_mode_stars"),
    (15, "kb.rk_mode_ambilight"),
    (19, "kb.rgb_mode_neon"),
    (20, "kb.rk_mode_shadow"),
    (21, "kb.rk_mode_flash_away"),
    (3, "kb.rk_mode_windmill"),
    (9, "kb.rk_mode_marquee"),
    (10, "kb.rk_mode_storm"),
    (11, "kb.rk_mode_serpentine"),
    (12, "kb.rk_mode_snake"),
    (13, "kb.rk_mode_diagonal"),
    (7, "kb.rk_mode_layer"),
    (8, "kb.rk_mode_rich"),
    (16, "kb.rk_mode_streamer"),
];

/// Verified RGB effect catalog (+ Off & Per-Key Custom mode 21) for AULA `BytechMechanical`
/// (`F75` / `F75 Pro`, `F87` / `F87 Pro`, `F99` / `F99 Pro`).
/// Matches `hub.aulacn.com` `VDj0r1Lm.js` `effectMode()` (14 built-in effects; modes 6, 9, 14, 18
/// are absent from BytechMechanical firmware).
pub const AULA_F75_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (2, "kb.rgb_mode_breathing"),
    (21, "kb.rk_mode_custom"),
    (3, "kb.rgb_mode_neon"),
    (4, "kb.rk_mode_flash_away"),
    (5, "kb.rgb_mode_raindrop"),
    (7, "kb.rgb_mode_ripple"),
    (8, "kb.rk_mode_stars"),
    (10, "kb.rk_mode_snake"),
    (11, "kb.rk_mode_neon_stream"),
    (12, "kb.rgb_mode_reactive"),
    (13, "kb.rk_mode_sine_wave"),
    (15, "kb.rk_mode_windmill"),
    (16, "kb.aula_mode_waterfall"),
    (17, "kb.aula_mode_blossom"),
];

/// Verified RGB effect catalog (+ Off & Per-Key Custom mode 19) for AULA F68.
/// Matches `hub.aulacn.com` `VDj0r1Lm.js` `effectMode()` for PSD `0x0600000000b6`.
pub const AULA_F68_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (2, "kb.rgb_mode_breathing"),
    (19, "kb.rk_mode_custom"),
    (3, "kb.rgb_mode_neon"),
    (4, "kb.rk_mode_flash_away"),
    (5, "kb.rgb_mode_raindrop"),
    (7, "kb.rgb_mode_ripple"),
    (8, "kb.rk_mode_stars"),
    (10, "kb.rk_mode_snake"),
    (11, "kb.rk_mode_neon_stream"),
    (12, "kb.rgb_mode_reactive"),
    (13, "kb.rk_mode_sine_wave"),
    (15, "kb.rk_mode_windmill"),
    (16, "kb.aula_mode_waterfall"),
    (17, "kb.aula_mode_blossom"),
];

/// Full 21-mode RGB effect catalog (`0..=19` + Per-Key Custom `0x80`) for **AULA S75 Pro**.
pub const AULA_S75_PRO_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (7, "kb.rgb_mode_breathing"),
    (0x80, "kb.rk_mode_custom"),
    (2, "kb.s75_mode_single_on"),
    (3, "kb.s75_mode_single_off"),
    (4, "kb.s75_mode_glittering"),
    (5, "kb.s75_mode_fluttering"),
    (6, "kb.s75_mode_colourful"),
    (8, "kb.s75_mode_spectrum"),
    (9, "kb.s75_mode_outward"),
    (10, "kb.s75_mode_scrolling"),
    (11, "kb.s75_mode_rolling"),
    (12, "kb.s75_mode_rotating"),
    (13, "kb.s75_mode_explode"),
    (14, "kb.s75_mode_launch"),
    (15, "kb.rgb_mode_ripple"),
    (16, "kb.s75_mode_flowing"),
    (17, "kb.s75_mode_pulsating"),
    (18, "kb.s75_mode_tilt"),
    (19, "kb.s75_mode_shuttle"),
];

/// Full RGB effect catalog (+ Off & Per-Key Custom mode 21) for MCHOSE RID-6 models.
pub const MCHOSE_G75_PRO_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (2, "kb.rgb_mode_breathing"),
    (21, "kb.rk_mode_custom"),
    (3, "kb.rgb_mode_neon"),
    (4, "kb.rk_mode_flash_away"),
    (5, "kb.rgb_mode_raindrop"),
    (7, "kb.rgb_mode_ripple"),
    (8, "kb.rk_mode_stars"),
    (10, "kb.mchose_mode_flowing"),
    (11, "kb.mchose_mode_tidal"),
    (12, "kb.mchose_mode_light_shadow"),
    (13, "kb.rk_mode_sine_wave"),
    (15, "kb.mchose_mode_pinwheel"),
    (16, "kb.aula_mode_waterfall"),
    (17, "kb.mchose_mode_flower_dance"),
];

/// Full RGB effect catalog for MCHOSE G75 V2 (1K, RID-6) which additionally supports Mode 6 (Rainbow Wheel).
pub const MCHOSE_G75_V2_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (2, "kb.rgb_mode_breathing"),
    (21, "kb.rk_mode_custom"),
    (3, "kb.rgb_mode_neon"),
    (4, "kb.rk_mode_flash_away"),
    (5, "kb.rgb_mode_raindrop"),
    (6, "kb.mchose_mode_rainbow_wheel"),
    (7, "kb.rgb_mode_ripple"),
    (8, "kb.rk_mode_stars"),
    (10, "kb.mchose_mode_flowing"),
    (11, "kb.mchose_mode_tidal"),
    (12, "kb.mchose_mode_light_shadow"),
    (13, "kb.rk_mode_sine_wave"),
    (15, "kb.mchose_mode_pinwheel"),
    (16, "kb.aula_mode_waterfall"),
    (17, "kb.mchose_mode_flower_dance"),
];

/// Full RGB effect catalog for MCHOSE RID-9 models (Sine Wave on Mode 14, Per-Key Custom on Mode 19).
pub const MCHOSE_RID9_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (1, "kb.rgb_mode_static"),
    (2, "kb.rgb_mode_breathing"),
    (19, "kb.rk_mode_custom"),
    (3, "kb.rgb_mode_neon"),
    (4, "kb.rk_mode_flash_away"),
    (5, "kb.rgb_mode_raindrop"),
    (7, "kb.rgb_mode_ripple"),
    (8, "kb.rk_mode_stars"),
    (10, "kb.mchose_mode_flowing"),
    (11, "kb.mchose_mode_tidal"),
    (12, "kb.mchose_mode_light_shadow"),
    (14, "kb.rk_mode_sine_wave"),
    (15, "kb.mchose_mode_pinwheel"),
    (16, "kb.aula_mode_waterfall"),
    (17, "kb.mchose_mode_flower_dance"),
];

/// Full 19-mode RGB effect catalog (`0..=18`) for Zuoya GMK87 (V0104 & V0112).
pub const GMK87_RGB_MODES: &[(u8, &str)] = &[
    (0, "kb.rgb_mode_off"),
    (6, "kb.rgb_mode_static"),
    (5, "kb.rgb_mode_breathing"),
    (1, "kb.rgb_mode_wave"),
    (2, "kb.gmk87_mode_colour_cloud"),
    (3, "kb.gmk87_mode_vortex"),
    (4, "kb.gmk87_mode_mix_colour"),
    (7, "kb.rk_mode_shadow"),
    (8, "kb.rgb_mode_ripple"),
    (9, "kb.gmk87_mode_laser"),
    (10, "kb.rk_mode_stars"),
    (11, "kb.aula_mode_blossom"),
    (12, "kb.gmk87_mode_traverse"),
    (13, "kb.rk_mode_sine_wave"),
    (14, "kb.rgb_mode_meteor"),
    (15, "kb.rgb_mode_raindrop"),
    (16, "kb.aula_mode_retinue"),
    (17, "kb.rgb_mode_reactive"),
    (18, "kb.gmk87_mode_center_spread"),
];

pub fn rgb_modes_for(kb: &KeyboardState) -> &'static [(u8, &'static str)] {
    match kb.proto {
        KeyboardProtocol::RoyalKludge => {
            if kb.supports_rgb_color {
                RK_RGB_MODES
            } else {
                RK_SINGLE_MODES
            }
        }
        KeyboardProtocol::AulaF68 => AULA_F68_RGB_MODES,
        KeyboardProtocol::AulaS75Pro => AULA_S75_PRO_RGB_MODES,
        KeyboardProtocol::AulaF75
        | KeyboardProtocol::AulaF87
        | KeyboardProtocol::AulaF99
        | KeyboardProtocol::AulaF99Pro => AULA_F75_RGB_MODES,
        KeyboardProtocol::MchoseRid9 => MCHOSE_RID9_RGB_MODES,
        KeyboardProtocol::MchoseG75Pro | KeyboardProtocol::MchoseRid6 => {
            if kb.supports_mchose_mode6 {
                MCHOSE_G75_V2_RGB_MODES
            } else {
                MCHOSE_G75_PRO_RGB_MODES
            }
        }
        KeyboardProtocol::Zuoya => GMK87_RGB_MODES,
        KeyboardProtocol::Ry5088 | KeyboardProtocol::Yc3121 => KB_RGB_MODES,
    }
}

pub fn rgb_mode_i18n_key_for(kb: &KeyboardState, mode: u8) -> &'static str {
    if mode == 0 || kb.rgb.brightness == 0 {
        return "kb.rgb_mode_off";
    }
    rgb_modes_for(kb)
        .iter()
        .find(|&&(id, _)| id == mode)
        .map(|&(_, k)| k)
        .unwrap_or("kb.rgb_mode_custom")
}

// ── Color helpers ────────────────────────────────────────────────────────────

const fn c8(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

fn wa(a: f32) -> Rgba {
    Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a,
    }
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub fn lighten(c: Rgba, amt: f32) -> Rgba {
    mix(c, Rgba { a: c.a, ..wa(1.0) }, amt)
}

fn tuple_rgb((r, g, b): (u8, u8, u8)) -> Rgba {
    c8(r, g, b)
}

pub fn hsv(h: f32, s: f32, v: f32) -> Rgba {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let i = h6.floor();
    let f = h6 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i as i32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Rgba { r, g, b, a: 1.0 }
}

fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

// ── Live RGB preview engine ──────────────────────────────────────────────────

/// Per-key lighting frame for any keyboard (RongYuan, Royal Kludge, or AULA F75).
pub fn key_rgb_for(kb: &KeyboardState, x: f32, y: f32, slot: u8) -> Option<(Rgba, f32)> {
    if kb.is_per_key_rgb_active() {
        if kb.rgb.brightness == 0 {
            return None;
        }
        let max_b = kb.max_brightness.max(1) as f32;
        let bri = 0.35 + 0.65 * (kb.rgb.brightness.min(kb.max_brightness) as f32 / max_b);
        let c = kb
            .per_key_rgb
            .get(slot as usize)
            .copied()
            .unwrap_or((0, 0, 0));
        if c == (0, 0, 0) {
            return None;
        }
        let col = if kb.supports_rgb_color {
            tuple_rgb(c)
        } else {
            c8(0xDC, 0xEE, 0xFF)
        };
        return Some((col, bri));
    }
    match kb.proto {
        KeyboardProtocol::RoyalKludge => key_rgb_rk_at(
            &kb.rgb,
            kb.supports_rgb_color,
            kb.max_brightness,
            x,
            y,
            slot,
            0.0,
        ),
        KeyboardProtocol::AulaF75
        | KeyboardProtocol::AulaF87
        | KeyboardProtocol::AulaF99
        | KeyboardProtocol::AulaF99Pro
        | KeyboardProtocol::AulaF68
        | KeyboardProtocol::MchoseG75Pro
        | KeyboardProtocol::MchoseRid6
        | KeyboardProtocol::MchoseRid9 => {
            key_rgb_sinowealth_at(kb.proto, &kb.rgb, kb.max_brightness, x, y, slot, 0.0)
        }
        KeyboardProtocol::AulaS75Pro => {
            key_rgb_aula_s75_pro_at(&kb.rgb, kb.max_brightness, x, y, slot, 0.0)
        }
        KeyboardProtocol::Zuoya => {
            key_rgb_gmk87_at(&kb.rgb, kb.max_brightness, x, y, slot, 0.0)
        }
        KeyboardProtocol::Ry5088 | KeyboardProtocol::Yc3121 => key_rgb(&kb.rgb, x, y, slot),
    }
}

/// Animated per-key lighting frame for **AULA S75 Pro** (`0..=19`) at phase `p` in `[0, 1)`.
pub fn key_rgb_aula_s75_pro_at(
    st: &KeyboardRgbState,
    max_brightness: u8,
    x: f32,
    y: f32,
    slot: u8,
    p: f32,
) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let max_b = max_brightness.max(1) as f32;
    let bri = 0.35 + 0.65 * (st.brightness.min(max_brightness) as f32 / max_b);
    let base = tuple_rgb(st.color);
    let rainbow = |h: f32| hsv(h, 0.76, 1.0);
    let fixed_rainbow = matches!(st.mode, 6 | 8);
    let pick = |h: f32| {
        if st.dazzle || fixed_rainbow {
            rainbow(h)
        } else {
            base
        }
    };
    let hash = hash32(slot as u32 + 0x9e37);
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let wave = |v: f32| 0.5 + 0.5 * (v * TAU).sin();
    let dir_coord = match st.option {
        1 => 1.0 - x,
        2 => y,
        3 => 1.0 - y,
        _ => x,
    };
    let dir_sign = if st.option == 1 { 1.0 } else { -1.0 };

    let (col, int) = match st.mode {
        1 => (pick(x * 0.85), 1.0), // Static
        2 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(slot, 39 | 56 | 57 | 58) {
                    0.30 + 0.70 * pulse
                } else {
                    0.10
                },
            )
        } // Single On
        3 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(slot, 39 | 56 | 57 | 58) {
                    0.12 + 0.25 * (1.0 - pulse)
                } else {
                    0.95
                },
            )
        } // Single Off
        4 => {
            let phase = ((hash % 1000) as f32 / 1000.0 + p).fract();
            let sparkle = (-((phase - 0.2) / 0.12).powi(2)).exp();
            (pick((hash % 360) as f32 / 360.0 + p), 0.12 + 0.88 * sparkle)
        } // Glittering
        5 => {
            let f = p * 6.0 + (hash32(slot as u32 + 0x51) % 100) as f32 / 100.0;
            let step = f.floor() as u32;
            let fr = f - f.floor();
            let h = hash32(slot as u32 + 0x9e37 + step.wrapping_mul(977));
            let lit = h.is_multiple_of(5);
            (
                pick((h % 360) as f32 / 360.0),
                if lit { 1.0 - fr * 0.85 } else { 0.12 },
            )
        } // Fluttering
        6 => (rainbow(x * 0.9 + y * 0.25 - p), 0.96), // Colourful (fixed rainbow)
        7 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (pick(x * 0.85 + p), 0.14 + 0.86 * pulse)
        } // Breath
        8 => (hsv((p + x * 0.15).fract(), 0.80, 0.98), 0.95), // Spectrum (fixed rainbow)
        9 => {
            let ring = 0.5 + 0.5 * ((dist * 2.4 - p) * TAU).cos();
            (pick(dist * 1.4 - p), 0.20 + 0.80 * ring)
        } // Outward
        10 => (
            pick(dir_coord * 1.1 - p),
            if st.dazzle {
                0.96
            } else {
                0.24 + 0.76 * wave(dir_coord * 1.4 - p)
            },
        ), // Scrolling
        11 => (
            pick(x * 1.05 + dir_sign * p),
            0.25 + 0.75 * wave(x * 1.5 + dir_sign * p),
        ), // Rolling
        12 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU + dir_sign * p;
            (
                pick(ang + dist * 0.6),
                0.24 + 0.76 * (0.5 + 0.5 * (ang * TAU * 2.0).cos()),
            )
        } // Rotating
        13 => {
            let burst = 0.5 + 0.5 * ((dist * 3.2 - p * 2.0) * TAU).cos();
            (
                pick(0.85 - dist + p * 0.5),
                0.15 + 0.85 * burst * (1.0 - dist * 0.5).clamp(0.2, 1.0),
            )
        } // Explode
        14 => {
            let beam_y = ((p * 2.0).fract() - y).abs();
            let laser = (-((beam_y) / 0.16).powi(2)).exp();
            (pick(x * 0.9 + p), 0.14 + 0.86 * laser)
        } // Launch
        15 => {
            let ring = 0.5 + 0.5 * ((dist * 3.0 - p * 2.0) * TAU).cos();
            (
                pick(dist * 1.6 - p),
                0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        } // Ripples
        16 => (
            pick(x * 1.05 + y * 0.12 + dir_sign * p),
            0.30 + 0.70 * wave((x - y * 0.15 + dir_sign * p) * 1.2),
        ), // Flowing
        17 => {
            let pulse = 0.5 + 0.5 * ((dx.abs() * 2.4 - p * 2.0) * TAU).cos();
            (pick(dx.abs() * 1.3 - p), 0.18 + 0.82 * pulse)
        } // Pulsating
        18 => {
            let t = (x + y * 0.55) * 0.9 + dir_sign * p;
            (pick(t), 0.26 + 0.74 * wave(t * 1.5))
        } // Tilt
        19 => {
            let scan_x = 0.5 - 0.48 * (p * TAU).cos();
            let beam = (-((x - scan_x) / 0.14).powi(2)).exp();
            (pick(scan_x + y * 0.2), 0.15 + 0.85 * beam)
        } // Shuttle
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Animated per-key lighting frame for Zuoya GMK87 (`0..=18`) at phase `p` in `[0, 1)`.
pub fn key_rgb_gmk87_at(
    st: &KeyboardRgbState,
    max_brightness: u8,
    x: f32,
    y: f32,
    slot: u8,
    p: f32,
) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let max_b = max_brightness.max(1) as f32;
    let bri = 0.35 + 0.65 * (st.brightness.min(max_brightness) as f32 / max_b);
    let base = tuple_rgb(st.color);
    let rainbow = |h: f32| hsv(h, 0.76, 1.0);
    let fixed_rainbow = matches!(st.mode, 4 | 11 | 12 | 18);
    let pick = |h: f32| {
        if st.dazzle || fixed_rainbow {
            rainbow(h)
        } else {
            base
        }
    };
    let hash = hash32(slot as u32 + 0x9e37);
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let wave = |v: f32| 0.5 + 0.5 * (v * TAU).sin();
    let (col, int) = match st.mode {
        1 => (
            pick(x * 1.05 + y * 0.08 - p),
            if st.dazzle {
                0.96
            } else {
                0.24 + 0.76 * wave(x * 1.4 - p)
            },
        ), // Wave
        2 => {
            let swirl = 0.5 + 0.5 * ((x * 1.5 - y * 1.1 - p) * TAU).sin();
            (pick(x * 0.7 + y * 0.5 - p), 0.30 + 0.70 * swirl)
        } // Colour cloud
        3 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU - p;
            (
                pick(ang + dist * 0.9),
                0.22 + 0.78 * (0.5 + 0.5 * ((ang * 2.0 + dist * 2.0) * TAU).cos()),
            )
        } // Vortex
        4 => (rainbow(x * 0.9 + y * 0.25 + p), 0.95), // Mix colour (fixed rainbow)
        5 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (pick(x * 0.85 + p), 0.14 + 0.86 * pulse)
        } // Breathing
        6 => (pick(x * 0.85), 1.0), // Light / Static
        7 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(slot, 32 | 46 | 47 | 48) {
                    0.14 + 0.28 * (1.0 - pulse)
                } else {
                    0.95
                },
            )
        } // Slowly off
        8 => {
            let ring = 0.5 + 0.5 * ((dist * 3.0 - p * 2.0) * TAU).cos();
            (
                pick(dist * 1.6 - p),
                0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        } // Stone / Ripple
        9 => {
            let beam_y = ((p * 3.0).fract() - y).abs();
            let laser = (-((beam_y) / 0.16).powi(2)).exp();
            (pick(x * 0.9 + p), 0.14 + 0.86 * laser)
        } // Laser
        10 => {
            let phase = ((hash % 1000) as f32 / 1000.0 + p).fract();
            let sparkle = (-((phase - 0.2) / 0.12).powi(2)).exp();
            (pick((hash % 360) as f32 / 360.0 + p), 0.12 + 0.88 * sparkle)
        } // Starry
        11 => {
            let bloom = 0.5 + 0.5 * ((dist * 2.4 - p) * TAU).cos();
            (
                rainbow(0.88 - dist * 0.9 + p * 0.5),
                0.24 + 0.76 * bloom * (1.0 - dist * 0.6).clamp(0.25, 1.0),
            )
        } // Flowers open (fixed rainbow)
        12 => {
            let t = (x + y * 0.55) * 0.9 - p;
            (rainbow(t), 0.28 + 0.72 * wave(t * 1.5))
        } // Traverse (fixed rainbow)
        13 => (pick(x * 1.15 - p), 0.22 + 0.78 * wave((x - p) * 1.6)), // Wave bar
        14 => {
            let t = x - y * 0.28;
            let c = -0.35 + p * 1.7;
            let head = (-((t - c) / 0.07).powi(2)).exp();
            let tail = if t < c {
                (1.0 - (c - t) / 0.45).clamp(0.0, 1.0) * 0.6
            } else {
                0.0
            };
            (pick(t - p), head.max(tail).max(0.08))
        } // Meteor
        15 => {
            let f = p * 6.0 + (hash32(slot as u32 + 0x51) % 100) as f32 / 100.0;
            let step = f.floor() as u32;
            let fr = f - f.floor();
            let h = hash32(slot as u32 + 0x9e37 + step.wrapping_mul(977));
            let lit = h.is_multiple_of(5);
            (
                pick((h % 360) as f32 / 360.0),
                if lit { 1.0 - fr * 0.85 } else { 0.12 },
            )
        } // Rain
        16 => {
            let scan_x = 0.5 - 0.48 * (p * TAU).cos();
            let beam = (-((x - scan_x) / 0.14).powi(2)).exp();
            (pick(scan_x + y * 0.2), 0.15 + 0.85 * beam)
        } // Scan
        17 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(slot, 32 | 46 | 47 | 48) {
                    0.25 + 0.75 * pulse
                } else {
                    0.10
                },
            )
        } // Trigger colour
        18 => {
            let spread = 0.5 + 0.5 * ((dx.abs() * 2.6 - p * 2.0) * TAU).cos();
            (rainbow(dx.abs() * 1.4 - p), 0.20 + 0.80 * spread)
        } // Center spread (fixed rainbow)
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Animated per-key lighting frame for AULA & MCHOSE Sinowealth models at phase `p` in `[0, 1)`.
pub fn key_rgb_sinowealth_at(
    proto: KeyboardProtocol,
    st: &KeyboardRgbState,
    max_brightness: u8,
    x: f32,
    y: f32,
    slot: u8,
    p: f32,
) -> Option<(Rgba, f32)> {
    let mut adj = *st;
    if proto.is_mchose_rid9() && adj.mode == 14 {
        // MCHOSE RID-9 places Sine Wave at mode 14 (instead of 13 on RID-6 / AULA).
        adj.mode = 13;
    }
    if proto.is_mchose() && matches!(adj.mode, 3 | 6 | 15 | 16 | 17) {
        adj.dazzle = true;
    }
    key_rgb_aula_at(&adj, max_brightness, x, y, slot, p)
}

/// Animated per-key lighting frame for AULA F75 / F75 Pro at phase `p` in `[0, 1)`.
pub fn key_rgb_aula_at(
    st: &KeyboardRgbState,
    max_brightness: u8,
    x: f32,
    y: f32,
    slot: u8,
    p: f32,
) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let max_b = max_brightness.max(1) as f32;
    let bri = 0.35 + 0.65 * (st.brightness.min(max_brightness) as f32 / max_b);
    let base = tuple_rgb(st.color);
    let rainbow = |h: f32| hsv(h, 0.74, 1.0);
    let pick = |h: f32| if st.dazzle { rainbow(h) } else { base };
    let hash = hash32(slot as u32 + 0x9e37);
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let wave = |v: f32| 0.5 + 0.5 * (v * TAU).sin();
    let (col, int) = match st.mode {
        1 => (pick(x * 0.85), 1.0), // Static
        2 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (pick(x * 0.85 + p), 0.14 + 0.86 * pulse)
        } // Breathing
        3 => (hsv(0.52 + x * 0.42 + y * 0.06 + p, 0.80, 1.0), 0.95), // Spectrum / Neon
        4 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(slot, 9 | 14 | 15 | 21) {
                    0.35 + 0.65 * pulse
                } else {
                    0.12
                },
            )
        } // Flash Away
        5 => {
            let f = p * 6.0 + (hash32(slot as u32 + 0x51) % 100) as f32 / 100.0;
            let step = f.floor() as u32;
            let fr = f - f.floor();
            let h = hash32(slot as u32 + 0x9e37 + step.wrapping_mul(977));
            let lit = h.is_multiple_of(5);
            (
                pick((h % 360) as f32 / 360.0),
                if lit { 1.0 - fr * 0.85 } else { 0.12 },
            )
        } // Raindrops
        6 => {
            if st.dazzle {
                (rainbow(x * 1.05 + y * 0.06 - p), 1.0)
            } else {
                (base, 0.24 + 0.76 * wave(x * 1.4 - p))
            }
        } // Rainbow Wheel / Wave
        7 => {
            let ring = 0.5 + 0.5 * ((dist * 3.0 - p * 2.0) * TAU).cos();
            (
                pick(dist * 1.6 - p),
                0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        } // Ripples Shining
        8 => {
            let phase = ((hash % 1000) as f32 / 1000.0 + p).fract();
            let sparkle = (-((phase - 0.2) / 0.12).powi(2)).exp();
            (pick((hash % 360) as f32 / 360.0 + p), 0.12 + 0.88 * sparkle)
        } // Stars Twinkle
        9 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(slot, 9 | 14 | 15 | 21) {
                    0.12 + 0.25 * (1.0 - pulse)
                } else {
                    0.95
                },
            )
        } // Shadow Disappear
        10 => {
            let band = 0.5 + 0.5 * ((x * 2.2 + y * 0.9 - p * 2.0) * TAU).sin();
            (pick(x + y * 0.4 - p), 0.20 + 0.80 * band)
        } // Retro Snake
        11 => (
            pick(x * 1.05 + y * 0.12 - p),
            0.30 + 0.70 * wave((x - y * 0.15 - p) * 1.2),
        ), // Neon Stream
        12 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(slot, 9 | 14 | 15 | 21) {
                    0.25 + 0.75 * pulse
                } else {
                    0.10
                },
            )
        } // Reaction
        13 => (pick(x * 1.1 - p), 0.22 + 0.78 * wave((x - p) * 1.5)), // Sine Wave
        14 => {
            let scan_x = 0.5 - 0.48 * (p * TAU).cos();
            let beam = (-((x - scan_x) / 0.14).powi(2)).exp();
            (pick(scan_x + y * 0.2), 0.15 + 0.85 * beam)
        } // Retinue Scanning
        15 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU - p;
            (
                pick(ang + dist * 0.5),
                0.25 + 0.75 * (0.5 + 0.5 * (ang * TAU * 2.0).cos()),
            )
        } // Rotating Windmill
        16 => (
            pick(y * 1.1 - p + x * 0.12),
            0.28 + 0.72 * wave((y - p) * 1.4),
        ), // Colorful Waterfall
        17 => {
            let bloom = 0.5 + 0.5 * ((dist * 2.4 - p) * TAU).cos();
            (
                pick(0.88 - dist * 0.9 + p * 0.5),
                0.22 + 0.78 * bloom * (1.0 - dist * 0.6).clamp(0.25, 1.0),
            )
        } // Blossoming
        18 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU - p;
            (
                pick(ang + dist * 1.1),
                0.22 + 0.78 * (0.5 + 0.5 * ((ang * 2.0 + dist * 2.0) * TAU).cos()),
            )
        } // Rotating Storm
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Animated per-key lighting frame for Royal Kludge RK84 at phase `p` in `[0, 1)`.
pub fn key_rgb_rk_at(
    st: &KeyboardRgbState,
    rgb_capable: bool,
    max_brightness: u8,
    x: f32,
    y: f32,
    slot: u8,
    p: f32,
) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let max_b = max_brightness.max(1) as f32;
    let bri = 0.35 + 0.65 * (st.brightness.min(max_brightness) as f32 / max_b);
    let single_tint = c8(0xDC, 0xEE, 0xFF);
    let base = if rgb_capable {
        tuple_rgb(st.color)
    } else {
        single_tint
    };
    let rainbow = |h: f32| {
        if rgb_capable {
            hsv(h, 0.74, 1.0)
        } else {
            single_tint
        }
    };
    let pick = |h: f32| {
        if rgb_capable && st.dazzle {
            rainbow(h)
        } else {
            base
        }
    };
    let hash = hash32(slot as u32 + 0x9e37);
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let (col, int) = match st.mode {
        17 => (pick(x * 0.85), 1.0), // Steady
        18 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (pick(x * 0.85 + p), 0.14 + 0.86 * pulse)
        } // Breathing
        1 | 15 | 16 => (
            pick(x * 1.05 + y * 0.08 - p),
            0.30 + 0.70 * (0.5 + 0.5 * ((x - y * 0.15 - p) * TAU * 1.2).sin()),
        ),
        2 => {
            let ring = 0.5 + 0.5 * ((dist * 3.0 - p * 2.0) * TAU).cos();
            (
                pick(dist * 1.6 - p),
                0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        }
        3 | 5 | 10 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU - p;
            (
                pick(ang + dist * 0.5),
                0.25 + 0.75 * (0.5 + 0.5 * (ang * TAU * 2.0).cos()),
            )
        }
        4 => (
            pick(x * 1.1 - p),
            0.22 + 0.78 * (0.5 + 0.5 * ((x - p) * TAU * 1.5).sin()),
        ),
        6 => {
            let phase = ((hash % 1000) as f32 / 1000.0 + p).fract();
            let sparkle = (-((phase - 0.2) / 0.12).powi(2)).exp();
            (pick((hash % 360) as f32 / 360.0 + p), 0.12 + 0.88 * sparkle)
        }
        7 | 8 | 19 => (
            pick(y * 0.8 + x * 0.2 - p),
            0.40 + 0.60 * (0.5 + 0.5 * ((y - p) * TAU).sin()),
        ),
        9 | 11 | 12 => {
            let band = 0.5 + 0.5 * ((x * 2.2 + y * 0.9 - p * 2.0) * TAU).sin();
            (pick(x + y * 0.4 - p), 0.20 + 0.80 * band)
        }
        13 => {
            let t = (x + y * 0.6) * 0.8 - p;
            (pick(t), 0.25 + 0.75 * (0.5 + 0.5 * (t * TAU * 1.4).sin()))
        }
        20 => (
            pick(0.55 + x * 0.2),
            if matches!(slot, 9 | 14 | 15 | 21) {
                0.12
            } else {
                0.95
            },
        ),
        21 => (
            pick(0.55 + x * 0.2),
            if matches!(slot, 9 | 14 | 15 | 21) {
                1.0
            } else {
                0.12
            },
        ),
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Per-key lighting frame for the current effect at normalized board position
/// `(x, y)` in `[0, 1]`. Returns `(color, intensity)` or `None` when unlit.
pub fn key_rgb(st: &KeyboardRgbState, x: f32, y: f32, seed: u8) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let bri = 0.40 + 0.60 * (st.brightness.min(4) as f32 / 4.0);
    let base = tuple_rgb(st.color);
    let rainbow = |h: f32| hsv(h, 0.74, 1.0);
    let pick = |h: f32| if st.dazzle { rainbow(h) } else { base };
    let hash = hash32(seed as u32 + 0x9e37);
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let (col, int) = match st.mode {
        1 => (pick(x * 0.85), 1.0),
        2 => (
            pick(x * 0.85),
            0.50 + 0.40 * (1.0 - dist * 1.7).clamp(0.0, 1.0),
        ),
        3 => (hsv(0.52 + x * 0.42 + y * 0.06, 0.80, 1.0), 0.95),
        4 => {
            if st.dazzle {
                (rainbow(x * 1.05 + y * 0.06), 1.0)
            } else {
                (base, 0.28 + 0.72 * (0.5 + 0.5 * (x * TAU * 1.4).sin()))
            }
        }
        5 => {
            let ring = 0.5 + 0.5 * (dist * TAU * 3.0).cos();
            (
                pick(dist * 1.6),
                0.16 + 0.84 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        }
        6 => (
            pick((hash % 360) as f32 / 360.0),
            if hash.is_multiple_of(5) { 1.0 } else { 0.14 },
        ),
        8 => (
            pick(0.55 + x * 0.2),
            if matches!(seed, 9 | 14 | 15 | 21) {
                1.0
            } else {
                0.10
            },
        ),
        11 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU;
            (rainbow(ang + dist * 0.6), 0.95)
        }
        16 => (rainbow((hash % 997) as f32 / 997.0), 1.0),
        18 => {
            let t = x - y * 0.30;
            let head = (-((t - 0.66) / 0.07).powi(2)).exp();
            let tail = if t < 0.66 {
                (1.0 - (0.66 - t) / 0.45).clamp(0.0, 1.0) * 0.6
            } else {
                0.0
            };
            (pick(t), head.max(tail).max(0.06))
        }
        24 => {
            let d1 = ((x - 0.27).powi(2) + ((y - 0.35) * 0.42).powi(2)).sqrt();
            let d2 = ((x - 0.72).powi(2) + ((y - 0.62) * 0.42).powi(2)).sqrt();
            let i1 = (-d1 * 9.0).exp();
            let i2 = (-d2 * 9.0).exp();
            let c = if st.dazzle {
                if i1 > i2 {
                    rainbow(0.02 + d1)
                } else {
                    rainbow(0.55 + d2)
                }
            } else {
                base
            };
            (c, i1.max(i2).max(0.05))
        }
        _ => (pick(x), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

/// Loop period of the animated RGB preview (`speed` 0..=4 → 6.0 s .. 2.0 s).
pub fn rgb_period_ms(st: &KeyboardRgbState) -> u64 {
    6000 - 1000 * st.speed.min(4) as u64
}

/// Animated per-key lighting frame at loop phase `p ∈ [0, 1)` — the live
/// counterpart of [`key_rgb`] (every mode is periodic in `p`).
pub fn key_rgb_at(st: &KeyboardRgbState, x: f32, y: f32, seed: u8, p: f32) -> Option<(Rgba, f32)> {
    if st.mode == 0 || st.brightness == 0 {
        return None;
    }
    let bri = 0.40 + 0.60 * (st.brightness.min(4) as f32 / 4.0);
    let base = tuple_rgb(st.color);
    let rainbow = |h: f32| hsv(h, 0.74, 1.0);
    let pick = |h: f32| if st.dazzle { rainbow(h) } else { base };
    let dx = x - 0.5;
    let dy = (y - 0.5) * 0.42;
    let dist = (dx * dx + dy * dy).sqrt();
    let wave = |v: f32| 0.5 + 0.5 * (v * TAU).sin();
    let (col, int) = match st.mode {
        1 => (pick(x * 0.85), 1.0),
        2 => (pick(x * 0.85), 0.12 + 0.88 * (0.5 - 0.5 * (p * TAU).cos())),
        3 => (hsv(0.52 + x * 0.42 + y * 0.06 + p, 0.80, 1.0), 0.95),
        4 => {
            if st.dazzle {
                (rainbow(x * 1.05 + y * 0.06 - p), 1.0)
            } else {
                (base, 0.22 + 0.78 * wave(x * 1.4 - p))
            }
        }
        5 => {
            let ring = 0.5 + 0.5 * ((dist * 3.0 - p) * TAU).cos();
            (
                pick(dist * 1.6 - p),
                0.12 + 0.88 * ring * (1.0 - dist).clamp(0.2, 1.0),
            )
        }
        6 => {
            let f = p * 6.0 + (hash32(seed as u32 + 0x51) % 100) as f32 / 100.0;
            let step = f.floor() as u32;
            let fr = f - f.floor();
            let h = hash32(seed as u32 + 0x9e37 + step.wrapping_mul(977));
            let lit = h.is_multiple_of(5);
            (
                pick((h % 360) as f32 / 360.0),
                if lit { 1.0 - fr * 0.85 } else { 0.12 },
            )
        }
        8 => {
            let pulse = 0.5 - 0.5 * (p * TAU).cos();
            (
                pick(0.55 + x * 0.2),
                if matches!(seed, 9 | 14 | 15 | 21) {
                    0.25 + 0.75 * pulse
                } else {
                    0.10
                },
            )
        }
        11 => {
            let ang = (y - 0.5).atan2(x - 0.5) / TAU;
            (rainbow(ang + dist * 0.6 + p), 0.95)
        }
        16 => {
            let h = hash32(seed as u32 + 0x9e37);
            let tw = wave((h % 1000) as f32 / 1000.0 + p);
            (rainbow((h % 997) as f32 / 997.0 + p), 0.45 + 0.55 * tw)
        }
        18 => {
            let t = x - y * 0.30;
            let c = -0.35 + p * 1.7;
            let head = (-((t - c) / 0.07).powi(2)).exp();
            let tail = if t < c {
                (1.0 - (c - t) / 0.45).clamp(0.0, 1.0) * 0.6
            } else {
                0.0
            };
            (pick(t - p), head.max(tail).max(0.06))
        }
        24 => {
            let burst = |cx: f32, cy: f32, ph: f32| {
                let q = (p + ph).rem_euclid(1.0);
                let d = ((x - cx).powi(2) + ((y - cy) * 0.42).powi(2)).sqrt();
                let r = q * 0.42;
                ((-((d - r) / 0.05).powi(2)).exp() * (1.0 - q), d)
            };
            let (i1, d1) = burst(0.27, 0.35, 0.0);
            let (i2, d2) = burst(0.72, 0.62, 0.5);
            let c = if st.dazzle {
                if i1 > i2 {
                    rainbow(0.02 + d1)
                } else {
                    rainbow(0.55 + d2)
                }
            } else {
                base
            };
            (c, i1.max(i2).max(0.05))
        }
        _ => (pick(x - p), 0.85),
    };
    Some((col, (int * bri).clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::KeyboardLayoutKind;

    #[test]
    fn rgb_modes_match_aula_and_mchose_protocols() {
        let aula_f75 = KeyboardState::blank(
            KeyboardLayoutKind::Layout75Knob80,
            KeyboardProtocol::AulaF75,
            0,
            false,
            false,
        );
        let f75_modes = rgb_modes_for(&aula_f75);
        assert_eq!(f75_modes.len(), 16);
        assert!(f75_modes.iter().any(|&(id, _)| id == 21));
        for unsupported in [6u8, 9, 14, 18] {
            assert!(
                !f75_modes.iter().any(|&(id, _)| id == unsupported),
                "AULA BytechMechanical must not expose unsupported mode {unsupported}"
            );
        }

        let aula_f68 = KeyboardState::blank(
            KeyboardLayoutKind::Layout65AulaF68,
            KeyboardProtocol::AulaF68,
            0,
            false,
            false,
        );
        let f68_modes = rgb_modes_for(&aula_f68);
        assert_eq!(f68_modes.len(), 16);
        assert!(f68_modes.iter().any(|&(id, _)| id == 19));
        assert!(!f68_modes.iter().any(|&(id, _)| id == 21));
        for unsupported in [6u8, 9, 14, 18] {
            assert!(
                !f68_modes.iter().any(|&(id, _)| id == unsupported),
                "AULA F68 must not expose unsupported mode {unsupported}"
            );
        }

        let aula_s75 = KeyboardState::blank(
            KeyboardLayoutKind::Layout75AulaS75Pro,
            KeyboardProtocol::AulaS75Pro,
            0,
            false,
            false,
        );
        let s75_modes = rgb_modes_for(&aula_s75);
        assert_eq!(s75_modes.len(), 21);
        for mode_id in 0..=19u8 {
            assert!(
                s75_modes.iter().any(|&(id, _)| id == mode_id),
                "AULA S75 Pro mode {mode_id} missing"
            );
        }
        assert!(s75_modes.iter().any(|&(id, _)| id == 0x80));
        assert_eq!(aula_s75.per_key_rgb_mode(), Some(0x80));

        let mchose_g75 = KeyboardState::blank(
            KeyboardLayoutKind::Layout75NoKnob82,
            KeyboardProtocol::MchoseG75Pro,
            0,
            false,
            false,
        );
        let g75_modes = rgb_modes_for(&mchose_g75);
        assert!(g75_modes.contains(&(12, "kb.mchose_mode_light_shadow")));
        assert!(g75_modes.contains(&(15, "kb.mchose_mode_pinwheel")));
        assert!(!g75_modes.iter().any(|&(id, _)| id == 6));

        let mut mchose_g75_v2 = KeyboardState::blank(
            KeyboardLayoutKind::Layout75MchoseG75V2,
            KeyboardProtocol::MchoseRid6,
            0,
            false,
            false,
        );
        mchose_g75_v2.supports_mchose_mode6 = true;
        assert!(rgb_modes_for(&mchose_g75_v2).contains(&(6, "kb.mchose_mode_rainbow_wheel")));

        let mchose_rid9 = KeyboardState::blank(
            KeyboardLayoutKind::Layout75MchoseZ75,
            KeyboardProtocol::MchoseRid9,
            0,
            false,
            false,
        );
        let r9_modes = rgb_modes_for(&mchose_rid9);
        assert!(r9_modes.contains(&(14, "kb.rk_mode_sine_wave")));
        assert!(r9_modes.contains(&(19, "kb.rk_mode_custom")));
        assert!(!r9_modes.iter().any(|&(id, _)| id == 13 || id == 21));

        let gmk87 = KeyboardState::blank(
            KeyboardLayoutKind::LayoutTklGmk87,
            KeyboardProtocol::Zuoya,
            0,
            false,
            false,
        );
        let gmk_modes = rgb_modes_for(&gmk87);
        assert_eq!(gmk_modes.len(), 19);
        for mode_id in 0..=18u8 {
            assert!(
                gmk_modes.iter().any(|&(id, _)| id == mode_id),
                "GMK87 mode {mode_id} missing from GMK87_RGB_MODES"
            );
        }
        assert_eq!(gmk87.static_rgb_mode(), 6);
    }
}
