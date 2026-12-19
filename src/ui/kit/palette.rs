//! Adaptive Pro-App Studio theme palettes (Light Mist & Coral + Dark Deep Pine & Warm Coral),
//! animated appearance interpolation, shadows, and formatting helpers.

use gpui::{BoxShadow, Interpolate, Rgba, px};

use super::motion::motion_disabled;

const fn c(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

const fn ca(r: u8, g: u8, b: u8, a: f32) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

// ── Signal colors & numeric/color formatters ─────────────────────────────────

pub const ACCENT: Rgba = c(0x3b, 0x8b, 0xff);

/// Consistent thousands-grouped formatting for all DPI / polling values (`800`, `1,600`, `42,000`).
pub fn fmt_num(n: u32) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 2);
    for (i, &b) in bytes.iter().enumerate() {
        let rem = bytes.len() - i;
        if i > 0 && rem.is_multiple_of(3) {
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

pub fn tr_pair<'a>(lang: &str, vi: &'a str, en: &'a str) -> &'a str {
    if lang.eq_ignore_ascii_case("en") {
        en
    } else {
        vi
    }
}

// ── Studio Palette ───────────────────────────────────────────────────────────

/// Presentation settings shared by the studio panels for the current frame.
#[derive(Clone, Copy)]
pub struct StudioStyle<'a> {
    pub p: StudioPalette,
    pub wide: bool,
    pub lang: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct StudioPalette {
    pub dark: bool,
    pub(super) dark_mix: f32,
    pub ink: Rgba,
    pub mut_text: Rgba,
    pub sub: Rgba,
    pub edge: Rgba,
    pub ctrl_edge: Rgba,
    pub soft: Rgba,
    pub paper: Rgba,
    pub rail_bg: Rgba,
    pub surface: Rgba,
    pub inset: Rgba,
    pub view_bg: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub stage_bg: Rgba,
    pub stage_glow: Rgba,
    pub grid_dot: Rgba,
    pub charge: Rgba,
    pub accent: Rgba,
    pub pale: Rgba,
    pub deep: Rgba,
    pub active_edge: Rgba,
    pub primary: Rgba,
    pub primary_ink: Rgba,
    pub danger: Rgba,
    pub track: Rgba,
    pub tick: Rgba,
    pub off: Rgba,
    pub thumb: Rgba,
    pub thumb_on: Rgba,
    pub warn_bg: Rgba,
    pub warn: Rgba,
    pub veil: Rgba,
    pub toast: Rgba,
    pub toast_ink: Rgba,
    pub key_face: Rgba,
    pub key_skirt: Rgba,
    pub key_text: Rgba,
    pub key_sel_bg: Rgba,
    pub key_sel_skirt: Rgba,
    pub board_case: Rgba,
    pub board_shadow: Rgba,
}

pub const LIGHT_PALETTE: StudioPalette = StudioPalette {
    dark: false,
    dark_mix: 0.,
    ink: c(0x20, 0x33, 0x2f),
    mut_text: c(0x53, 0x68, 0x63),
    sub: c(0x40, 0x58, 0x53),
    edge: c(0xdc, 0xe4, 0xe1),
    ctrl_edge: c(0xd2, 0xdd, 0xd8),
    soft: c(0xef, 0xf4, 0xf2),
    paper: c(0xfc, 0xfd, 0xfc),
    rail_bg: c(0xf7, 0xfa, 0xf9),
    surface: c(0xff, 0xff, 0xff),
    inset: c(0xe7, 0xed, 0xea),
    view_bg: c(0xdb, 0xe5, 0xe1),
    hover: ca(0x20, 0x33, 0x2f, 0.055),
    pressed: c(0xff, 0xff, 0xff),
    stage_bg: c(0xe1, 0xea, 0xe7),
    stage_glow: c(0xf9, 0xfb, 0xfa),
    grid_dot: ca(0x68, 0x84, 0x7d, 0.24),
    charge: c(0x28, 0x70, 0x5b),
    accent: c(0xd7, 0x4c, 0x2e),
    pale: c(0xff, 0xed, 0xe7),
    deep: c(0xa9, 0x36, 0x1e),
    active_edge: c(0xf2, 0xc4, 0xb3),
    primary: c(0xbf, 0x3e, 0x24),
    primary_ink: c(0xff, 0xff, 0xff),
    danger: c(0xb3, 0x31, 0x20),
    track: c(0xda, 0xe4, 0xe0),
    tick: c(0xac, 0xbd, 0xb6),
    off: c(0x9a, 0xad, 0xa6),
    thumb: c(0xff, 0xff, 0xff),
    thumb_on: c(0xff, 0xff, 0xff),
    warn_bg: c(0xff, 0xf3, 0xdc),
    warn: c(0x80, 0x45, 0x06),
    veil: ca(0x11, 0x2b, 0x25, 0.32),
    toast: c(0x20, 0x33, 0x2f),
    toast_ink: c(0xff, 0xff, 0xff),
    key_face: c(0xf5, 0xf7, 0xf5),
    key_skirt: c(0xac, 0xb8, 0xb4),
    key_text: c(0x27, 0x39, 0x32),
    key_sel_bg: c(0xbe, 0x40, 0x26),
    key_sel_skirt: c(0x92, 0x2d, 0x19),
    board_case: c(0x3a, 0x4b, 0x47),
    board_shadow: c(0x25, 0x37, 0x32),
};

pub const DARK_PALETTE: StudioPalette = StudioPalette {
    dark: true,
    dark_mix: 1.,
    ink: c(0xed, 0xf3, 0xf1),
    mut_text: c(0xb0, 0xc2, 0xbc),
    sub: c(0xcc, 0xdb, 0xd6),
    edge: c(0x36, 0x46, 0x40),
    ctrl_edge: c(0x45, 0x58, 0x51),
    soft: c(0x29, 0x39, 0x35),
    paper: c(0x1c, 0x28, 0x26),
    rail_bg: c(0x19, 0x24, 0x21),
    surface: c(0x27, 0x36, 0x31),
    inset: c(0x15, 0x21, 0x1e),
    view_bg: c(0x1a, 0x28, 0x25),
    hover: ca(0xdc, 0xef, 0xe9, 0.08),
    pressed: c(0x3b, 0x50, 0x4a),
    stage_bg: c(0x21, 0x30, 0x2d),
    stage_glow: c(0x43, 0x59, 0x52),
    grid_dot: ca(0xc0, 0xd9, 0xd2, 0.18),
    charge: c(0x8c, 0xde, 0xc4),
    accent: c(0xff, 0x88, 0x6c),
    pale: c(0x49, 0x2e, 0x27),
    deep: c(0xff, 0xac, 0x96),
    active_edge: c(0x92, 0x55, 0x48),
    primary: c(0xff, 0x92, 0x78),
    primary_ink: c(0x2d, 0x16, 0x10),
    danger: c(0xff, 0x9d, 0x91),
    track: c(0x46, 0x5b, 0x54),
    tick: c(0x7c, 0x94, 0x8c),
    off: c(0x52, 0x68, 0x60),
    thumb: c(0xf8, 0xfc, 0xfa),
    thumb_on: c(0x3c, 0x21, 0x1a),
    warn_bg: c(0x43, 0x34, 0x21),
    warn: c(0xff, 0xd7, 0x99),
    veil: ca(0x06, 0x0c, 0x0b, 0.65),
    toast: c(0xe6, 0xef, 0xeb),
    toast_ink: c(0x16, 0x22, 0x1e),
    key_face: c(0x3c, 0x4d, 0x47),
    key_skirt: c(0x25, 0x34, 0x2f),
    key_text: c(0xef, 0xf6, 0xf2),
    key_sel_bg: c(0xcf, 0x4f, 0x33),
    key_sel_skirt: c(0x94, 0x31, 0x1c),
    board_case: c(0x2e, 0x3f, 0x3b),
    board_shadow: c(0x15, 0x24, 0x20),
};

pub fn palette(dark: bool) -> StudioPalette {
    if dark { DARK_PALETTE } else { LIGHT_PALETTE }
}

// Keep the root element and control IDs stable while changing appearance.
// Changing a parent animation ID would discard every child spring and scroll state.
#[derive(Default)]
pub struct Appearance {
    dark: Option<bool>,
    mix: f32,
    from: f32,
    theme_start: Option<std::time::Instant>,
    language: String,
    language_start: Option<std::time::Instant>,
}

impl Appearance {
    pub fn frame(
        &mut self,
        dark: bool,
        language: &str,
        window: &mut gpui::Window,
        cx: &gpui::App,
    ) -> (StudioPalette, f32) {
        let now = std::time::Instant::now();
        if self.dark != Some(dark) {
            self.from = self.mix;
            self.theme_start = self.dark.is_some().then_some(now);
            self.dark = Some(dark);
        }
        if self.language != language {
            self.language_start = (!self.language.is_empty()).then_some(now);
            language.clone_into(&mut self.language);
        }
        let disabled = motion_disabled() || cx.reduce_motion();
        let progress = |start: &mut Option<std::time::Instant>, duration: f32| {
            if let Some(at) = *start {
                let t = now.duration_since(at).as_secs_f32() / duration;
                if !disabled && t < 1.0 {
                    window.request_animation_frame();
                    return t * t * (3. - 2. * t);
                }
                *start = None;
            }
            1.
        };
        let t = progress(&mut self.theme_start, 0.20);
        self.mix = if t == 1. {
            f32::from(dark)
        } else {
            self.from + (f32::from(dark) - self.from) * t
        };
        let language_fade = progress(&mut self.language_start, 0.16);
        (mixed_palette(dark, self.mix), 0.64 + 0.36 * language_fade)
    }
}

fn mixed_palette(dark: bool, t: f32) -> StudioPalette {
    if t == f32::from(dark) {
        return palette(dark);
    }
    macro_rules! mix {
        ($($field:ident),+ $(,)?) => {
            StudioPalette {
                dark, dark_mix:t,
                $($field: Rgba::interpolate(LIGHT_PALETTE.$field, DARK_PALETTE.$field,t),)+
            }
        }
    }
    mix!(
        ink,
        mut_text,
        sub,
        edge,
        ctrl_edge,
        soft,
        paper,
        rail_bg,
        surface,
        inset,
        view_bg,
        hover,
        pressed,
        stage_bg,
        stage_glow,
        grid_dot,
        charge,
        accent,
        pale,
        deep,
        active_edge,
        primary,
        primary_ink,
        danger,
        track,
        tick,
        off,
        thumb,
        thumb_on,
        warn_bg,
        warn,
        veil,
        toast,
        toast_ink,
        key_face,
        key_skirt,
        key_text,
        key_sel_bg,
        key_sel_skirt,
        board_case,
        board_shadow
    )
}

pub fn card_shadow(p: StudioPalette) -> Vec<BoxShadow> {
    let a = 0.14 + 0.28 * p.dark_mix;
    vec![
        BoxShadow::new(
            px(0.0),
            px(12.0),
            Rgba {
                r: 0.05,
                g: 0.12,
                b: 0.10,
                a,
            }
            .into(),
        )
        .blur_radius(px(32.0))
        .spread_radius(px(-6.0)),
    ]
}

pub fn subtle_shadow(p: StudioPalette) -> Vec<BoxShadow> {
    let a = 0.08 + 0.17 * p.dark_mix;
    vec![
        BoxShadow::new(
            px(0.0),
            px(2.0),
            Rgba {
                r: 0.08,
                g: 0.18,
                b: 0.14,
                a,
            }
            .into(),
        )
        .blur_radius(px(6.0)),
    ]
}
