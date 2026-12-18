//! Adaptive Pro-App Studio theme system (Light Mist & Coral + Dark Deep Pine & Warm Coral)
//! faithfully ported from `ui-concepts/06-gpt63-cleansheet.html` for native GPUI.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, Bounds, BoxShadow, Div, ElementId, FontWeight, Pixels, Rgba, ScrollHandle,
    SharedString, Size, Stateful, canvas, div, point, prelude::*, px, relative, svg,
};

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

/// Presentation settings shared by the studio panels for the current frame.
#[derive(Clone, Copy)]
pub(super) struct StudioStyle<'a> {
    pub p: StudioPalette,
    pub wide: bool,
    pub lang: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct StudioPalette {
    pub dark: bool,
    dark_mix: f32,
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
        let disabled = crate::theme::motion_disabled() || cx.reduce_motion();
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
    use gpui::Interpolate;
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

pub fn tr_pair<'a>(lang: &str, vi: &'a str, en: &'a str) -> &'a str {
    if lang.eq_ignore_ascii_case("en") {
        en
    } else {
        vi
    }
}

pub fn s_icon(path: &'static str, size: f32, tint: Rgba) -> impl IntoElement {
    svg().path(path).size(px(size)).text_color(tint).flex_none()
}

type LabelSite = &'static std::panic::Location<'static>;
thread_local! {
    // A helper or loop may emit several labels from one source location.
    // Only counters live here. Text history stays in the owning GPUI window.
    static LABEL_COUNTS: RefCell<std::collections::HashMap<LabelSite,usize>> = RefCell::default();
}

pub fn begin_labels() {
    LABEL_COUNTS.with_borrow_mut(|counts| counts.clear());
}

pub fn static_label(text: impl Into<SharedString>, size: f32, col: Rgba) -> Div {
    div().text_size(px(size)).text_color(col).child(text.into())
}

#[track_caller]
pub fn s_label(text: impl Into<SharedString>, size: f32, col: Rgba) -> Div {
    let site = std::panic::Location::caller();
    let index = LABEL_COUNTS.with_borrow_mut(|counts| {
        let n = counts.entry(site).or_default();
        *n += 1;
        *n
    });
    div().text_size(px(size)).text_color(col).child(LiveLabel {
        site,
        index,
        text: text.into(),
        size,
    })
}

#[derive(IntoElement)]
struct LiveLabel {
    site: LabelSite,
    index: usize,
    text: SharedString,
    size: f32,
}

struct LabelHistory {
    text: SharedString,
    change: Option<(std::time::Instant, SharedString)>,
}

// Ignore punctuation within numbers, but require the same surrounding text.
// Roll the changed value only, leaving units and neighbouring readings still.
fn number_change(
    old: &str,
    new: &str,
) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>, f32)> {
    fn ranges(text: &str) -> Vec<std::ops::Range<usize>> {
        let mut result: Vec<std::ops::Range<usize>> = Vec::new();
        for (i, _) in text.match_indices(|c: char| c.is_ascii_digit()) {
            if let Some(last) = result.last_mut()
                && matches!(&text[last.end..i], "" | "." | ",")
            {
                last.end = i + 1;
            } else {
                result.push(i..i + 1);
            }
        }
        result
    }
    let a = ranges(old);
    let b = ranges(new);
    if a.len() != b.len() {
        return None;
    }
    let mut changed = None;
    let (mut i, mut j) = (0, 0);
    for (left, right) in a.into_iter().zip(b) {
        if old[i..left.start] != new[j..right.start] {
            return None;
        }
        i = left.end;
        j = right.end;
        if old[left.clone()] != new[right.clone()] {
            if changed.is_some() {
                return None;
            }
            let val = |s: &str| s.replace(',', "").parse::<f64>().unwrap_or(0.);
            let dir = if val(&old[left.clone()]) < val(&new[right.clone()]) {
                1.
            } else {
                -1.
            };
            changed = Some((left, right, dir));
        }
    }
    if old[i..] != new[j..] {
        return None;
    }
    changed
}

impl RenderOnce for LiveLabel {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        if crate::theme::motion_disabled() || cx.reduce_motion() {
            return self.text.into_any_element();
        }
        let now = std::time::Instant::now();
        let change = window.with_id(ElementId::CodeLocation(*self.site), |window| {
            window.with_global_id(self.index.into(), |id, window| {
                window.with_element_state(id, |prev: Option<LabelHistory>, _| {
                    let mut h = prev.unwrap_or_else(|| LabelHistory {
                        text: self.text.clone(),
                        change: None,
                    });
                    if h.text != self.text {
                        let old = std::mem::replace(&mut h.text, self.text.clone());
                        // A live sensor or a direct drag can change on every frame.
                        // Let the latest value remain readable during that stream.
                        h.change = Some((
                            now,
                            if h.change
                                .as_ref()
                                .is_some_and(|(at, _)| now.duration_since(*at).as_millis() < 50)
                            {
                                self.text.clone()
                            } else {
                                old
                            },
                        ));
                    }
                    if h.change
                        .as_ref()
                        .is_some_and(|(at, _)| now.duration_since(*at).as_millis() >= 180)
                    {
                        h.change = None;
                    }
                    (h.change.clone(), h)
                })
            })
        });
        let Some((start, old)) = change.filter(|(_, old)| *old != self.text) else {
            return self.text.into_any_element();
        };
        window.request_animation_frame();
        let t = 1.
            - (1. - now.duration_since(start).as_secs_f32() / 0.18)
                .clamp(0., 1.)
                .powi(3);
        if let Some((before, after, dir)) = number_change(&old, &self.text) {
            let hidden = gpui::HighlightStyle {
                fade_out: Some(1.),
                ..Default::default()
            };
            let only_value = |text: SharedString, r: std::ops::Range<usize>| {
                let n = text.len();
                gpui::StyledText::new(text).with_highlights(
                    [0..r.start, r.end..n]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .map(|s| (s, hidden)),
                )
            };
            let dy = dir * self.size;
            return div()
                .relative()
                .overflow_hidden()
                .child(
                    gpui::StyledText::new(self.text.clone())
                        .with_highlights([(after.clone(), hidden)]),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(-dy * t))
                        .whitespace_nowrap()
                        .opacity(1. - t)
                        .child(only_value(old, before)),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(dy * (1. - t)))
                        .whitespace_nowrap()
                        .opacity(t)
                        .child(only_value(self.text, after)),
                )
                .into_any_element();
        }
        div()
            .opacity(0.38 + 0.62 * t)
            .child(self.text)
            .into_any_element()
    }
}

#[derive(IntoElement)]
pub struct RefreshIcon {
    pub started: Option<std::time::Instant>,
    pub size: f32,
    pub color: Rgba,
}

impl RenderOnce for RefreshIcon {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let mut icon = svg()
            .path("icons/refresh.svg")
            .size(px(self.size))
            .text_color(self.color)
            .flex_none();
        if let Some(start) = self.started
            && !crate::theme::motion_disabled()
            && !cx.reduce_motion()
        {
            let t = start.elapsed().as_secs_f32() / 0.52;
            if t < 1. {
                window.request_animation_frame();
                let angle = std::f32::consts::TAU * t * (2. - t);
                icon = icon.with_transformation(gpui::Transformation::rotate(gpui::radians(angle)));
            }
        }
        icon
    }
}

pub fn s_vdivider(p: StudioPalette, h: f32) -> Div {
    div().w(px(1.0)).h(px(h)).flex_none().bg(p.edge)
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

pub fn s_btn(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    p: StudioPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.0))
        .px(px(11.0))
        .rounded(px(8.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.ctrl_edge)
        .cursor_pointer()
        .hover(move |s| s.bg(p.soft))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(
            s_label(text, 12.5, p.ink)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
        )
}

pub fn s_btn_primary(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    p: StudioPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.0))
        .px(px(13.0))
        .rounded(px(8.0))
        .bg(p.primary)
        .cursor_pointer()
        .hover(move |s| s.bg(p.deep))
        .active(move |s| s.bg(p.deep).opacity(0.86))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(
            s_label(text, 12.5, p.primary_ink)
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap(),
        )
}

pub fn s_btn_danger(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    p: StudioPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.0))
        .px(px(11.0))
        .rounded(px(8.0))
        .bg(p.surface)
        .border_1()
        .border_color(p.ctrl_edge)
        .cursor_pointer()
        .hover(move |s| s.bg(p.soft))
        .active(move |s| s.bg(p.pressed).opacity(0.82))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(
            s_label(text, 12.5, p.danger)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
        )
}

pub fn s_icon_btn(
    id: impl Into<ElementId>,
    icon_path: &'static str,
    p: StudioPalette,
    size: f32,
) -> Stateful<Div> {
    icon_button(id, p).child(s_icon(icon_path, size, p.sub))
}

pub fn icon_button(id: impl Into<ElementId>, p: StudioPalette) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover))
        .active(move |s| s.bg(p.pressed).opacity(0.86))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
}

pub fn s_help_btn(id: impl Into<ElementId>, p: StudioPalette) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(22.0))
        .rounded_full()
        .cursor_pointer()
        .hover(move |s| s.bg(p.pale))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(s_icon("icons/help.svg", 14.5, p.mut_text))
}

// Preview belongs to the whole track, including its originally selected cell.
// GPUI cancels the track's click on release outside its hitbox.
#[derive(Default, Clone, Copy)]
struct PointerState {
    hover: Option<usize>,
    down: Option<Pixels>,
    preview: Option<f32>,
    dragging: bool,
}

fn pointer_feedback(
    track: Stateful<Div>,
    state: gpui::Entity<PointerState>,
    locate: impl Fn(Pixels, bool) -> Option<f32> + 'static,
) -> Stateful<Div> {
    use gpui::MouseButton;
    let down = state.clone();
    let moving = state.clone();
    let locate = Rc::new(locate);
    let start = locate.clone();
    let release = move |cx: &mut gpui::App| {
        if state.read(cx).down.is_some() {
            state.update(cx, |s, cx| {
                s.down = None;
                s.preview = None;
                s.dragging = false;
                cx.notify();
            });
        }
    };
    let outside = release.clone();
    track
        .capture_any_mouse_down(move |ev, _, cx| {
            if ev.button == MouseButton::Left
                && let Some(value) = start(ev.position.x, false)
            {
                down.update(cx, |s, cx| {
                    s.down = Some(ev.position.x);
                    s.preview = Some(value);
                    s.dragging = false;
                    cx.notify();
                });
            }
        })
        .on_mouse_move(move |ev, _, cx| {
            let state = *moving.read(cx);
            if let Some(origin) = state.down
                && ev.pressed_button == Some(MouseButton::Left)
                && (state.dragging || (ev.position.x - origin).abs() >= px(3.0))
            {
                let value = locate(ev.position.x, true);
                moving.update(cx, |s, cx| {
                    s.dragging = true;
                    s.preview = value;
                    cx.notify();
                });
            }
        })
        .capture_any_mouse_up(move |ev, _, cx| {
            if ev.button == MouseButton::Left {
                release(cx);
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| outside(cx))
}

// Feed the live drag position back into the spring so it can settle from
// exactly the last drawn frame on release, even after reversing direction.
fn follow<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    target: f32,
    dragging: bool,
    stiffness: f32,
    el: E,
    draw: impl FnOnce(E, f32) -> E + 'static,
) -> AnyElement {
    use gpui::{AnimationExt, SpringAnimation, SpringPlayback};
    let mut spring = SpringAnimation::new(crate::theme::critical_spring(stiffness)).to(target);
    if dragging || crate::theme::motion_disabled() {
        spring = spring.playback(SpringPlayback::Completed);
    }
    el.with_spring(id, spring, draw).into_any_element()
}

type Action = Rc<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App)>;

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    face: ToggleFace,
}

impl Toggle {
    pub fn on_click(
        mut self,
        listener: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.face.action = Some(Rc::new(listener));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, _: &mut gpui::Window, _: &mut gpui::App) -> impl IntoElement {
        div()
            .id(self.id)
            .relative()
            .w(px(35.))
            .h(px(21.))
            .flex_none()
            .rounded_full()
            .when(self.face.enabled, |d| d.cursor_pointer())
            .when(!self.face.enabled, |d| d.opacity(0.48).cursor_not_allowed())
            .child(self.face)
    }
}

#[derive(IntoElement)]
struct ToggleFace {
    on: bool,
    enabled: bool,
    palette: StudioPalette,
    action: Option<Action>,
}

impl RenderOnce for ToggleFace {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        use gpui::Interpolate;
        let pointer = window.use_state(cx, |_, _| PointerState::default());
        let state = *pointer.read(cx);
        let p = self.palette;
        let target = state.preview.unwrap_or_else(|| {
            if self.enabled && state.hover.is_some() {
                if self.on { 0.9 } else { 0.1 }
            } else {
                f32::from(self.on)
            }
        });
        let left = Rc::new(std::cell::Cell::new(px(0.)));
        let origin = left.clone();
        let base = div()
            .id("track")
            .absolute()
            .inset_0()
            .rounded_full()
            .child(
                canvas(move |b, _, _| origin.set(b.origin.x), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .when(self.enabled, |d| {
                let hover = pointer.clone();
                let position =
                    move |x: Pixels| ((f32::from(x - left.get()) - 10.5) / 14.).clamp(0., 1.);
                let drag = position.clone();
                pointer_feedback(d, pointer, move |x, dragging| {
                    Some(if dragging {
                        drag(x)
                    } else {
                        f32::from(!self.on)
                    })
                })
                .on_hover(move |inside, _, cx| {
                    hover.update(cx, |s, cx| {
                        s.hover = inside.then_some(0);
                        cx.notify();
                    })
                })
                .on_click(move |ev, window, cx| {
                    if let gpui::ClickEvent::Mouse(m) = ev
                        && (state.dragging || (m.up.position.x - m.down.position.x).abs() >= px(3.))
                        && (position(m.up.position.x) >= 0.5) == self.on
                    {
                        return;
                    }
                    if let Some(action) = &self.action {
                        action(ev, window, cx);
                    }
                })
            });
        follow(
            "toggle-position",
            target,
            state.dragging,
            900.,
            base,
            move |d, t| {
                let t = t.clamp(0., 1.);
                d.bg(Rgba::interpolate(p.off, p.accent, t)).child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .left(px(2. + 14. * t))
                        .size(px(17.))
                        .rounded_full()
                        .bg(Rgba::interpolate(p.thumb, p.thumb_on, t))
                        .shadow(subtle_shadow(p)),
                )
            },
        )
    }
}

pub fn s_toggle(id: impl Into<ElementId>, on: bool, enabled: bool, p: StudioPalette) -> Toggle {
    Toggle {
        id: id.into(),
        face: ToggleFace {
            on,
            enabled,
            palette: p,
            action: None,
        },
    }
}

pub struct Choice {
    button: Stateful<Div>,
    selected: bool,
    action: Option<Action>,
}

impl FluentBuilder for Choice {}
impl Choice {
    pub fn new(button: Stateful<Div>, selected: bool) -> Self {
        Self {
            button,
            selected,
            action: None,
        }
    }
    pub fn on_click(
        mut self,
        listener: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> Self {
        self.button = self.button.cursor_pointer();
        self.action = Some(Rc::new(listener));
        self
    }
    pub fn style(mut self, f: impl FnOnce(Stateful<Div>) -> Stateful<Div>) -> Self {
        self.button = f(self.button);
        self
    }
}

fn cell_at(cells: &[Bounds<Pixels>], x: Pixels) -> Option<usize> {
    cells.iter().position(|b| x >= b.origin.x && x <= b.right())
}

// Map pointer coordinates to a continuous index between actual cell centers.
// The end half-cells clamp to the first/last item, including index zero.
fn drag_position(cells: &[Bounds<Pixels>], x: Pixels) -> f32 {
    for (i, pair) in cells.windows(2).enumerate() {
        let a = pair[0].center().x;
        let b = pair[1].center().x;
        if x <= b {
            return i as f32 + (f32::from(x - a) / f32::from(b - a).max(1.)).clamp(0., 1.);
        }
    }
    cells.len().saturating_sub(1) as f32
}

#[derive(IntoElement)]
struct Choices {
    items: Vec<Choice>,
    p: StudioPalette,
    gap: f32,
    tools: bool,
}

impl RenderOnce for Choices {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let p = self.p;
        let pointer = window.use_state(cx, |_, _| PointerState::default());
        let state = *pointer.read(cx);
        let selected = self.items.iter().position(|item| item.selected);
        let actions: Vec<_> = self.items.iter().map(|item| item.action.clone()).collect();
        let enabled = actions.iter().any(Option::is_some);
        let target = state.preview.or_else(|| selected.map(|i| i as f32));
        let cells = Rc::new(RefCell::new(vec![
            Bounds::<Pixels>::default();
            self.items.len()
        ]));
        let positions = cells.clone();
        let start = cells.clone();
        let release = cells.clone();
        let buttons = self
            .items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                let cells = cells.clone();
                let hover = pointer.clone();
                let hovered = state.hover == Some(i) && state.down.is_none();
                item.button
                    .relative()
                    .when_some(item.action, |d, action| {
                        d.on_click(move |ev, window, cx| {
                            if matches!(ev, gpui::ClickEvent::Keyboard(_)) {
                                action(ev, window, cx);
                            }
                        })
                        .on_hover(move |inside, _, cx| {
                            hover.update(cx, |s, cx| {
                                if *inside || s.hover == Some(i) {
                                    s.hover = inside.then_some(i);
                                    cx.notify();
                                }
                            })
                        })
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| cells.borrow_mut()[i] = bounds,
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(crate::theme::glide(
                        "hover",
                        f32::from(hovered),
                        1200.,
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(if self.tools { 10. } else { 6. }))
                            .bg(p.hover),
                        |d, t| d.opacity(t.clamp(0., 1.)),
                    ))
            })
            .collect::<Vec<_>>();
        div()
            .id("track")
            .relative()
            .flex()
            .items_center()
            .gap(px(self.gap))
            .when(enabled, |d| {
                let allowed: Vec<_> = actions
                    .iter()
                    .enumerate()
                    .map(|(i, a)| a.is_some() || Some(i) == selected)
                    .collect();
                let can_start = allowed.clone();
                pointer_feedback(d, pointer, move |x, dragging| {
                    let cells = start.borrow();
                    if dragging {
                        Some(drag_position(&cells, x))
                    } else {
                        cell_at(&cells, x)
                            .filter(|&i| can_start[i])
                            .map(|i| i as f32)
                    }
                })
                .on_click(move |ev, window, cx| {
                    if let gpui::ClickEvent::Mouse(m) = ev {
                        let cells = release.borrow();
                        if !cell_at(&cells, m.down.position.x).is_some_and(|i| allowed[i]) {
                            return;
                        }
                        let ix = cell_at(&cells, m.up.position.x).unwrap_or_else(|| {
                            drag_position(&cells, m.up.position.x).round() as usize
                        });
                        if selected == Some(ix) && m.down.position.x != m.up.position.x {
                            return;
                        }
                        if let Some(action) = &actions[ix] {
                            action(ev, window, cx);
                        }
                    }
                })
            })
            .when_some(target.filter(|_| !buttons.is_empty()), |row, index| {
                row.child(follow(
                    "position",
                    index,
                    state.dragging,
                    if self.tools { 420. } else { 720. },
                    div().absolute().inset_0(),
                    move |layer, t| {
                        layer.child(
                            canvas(
                                |_, _, _| {},
                                move |_, _, window, _| {
                                    let cells = positions.borrow();
                                    let t = t.clamp(0., (cells.len() - 1) as f32);
                                    let a = cells[t.floor() as usize];
                                    let b = cells[t.ceil() as usize];
                                    let mut rect = a;
                                    rect.origin.x += (b.origin.x - a.origin.x) * t.fract();
                                    rect.size.width += (b.size.width - a.size.width) * t.fract();
                                    let radius = px(if self.tools { 10. } else { 6. });
                                    if !self.tools {
                                        window.paint_drop_shadows(
                                            rect,
                                            radius.into(),
                                            &subtle_shadow(p),
                                        );
                                    }
                                    let color = if self.tools { p.pale } else { p.pressed };
                                    window.paint_quad(gpui::fill(rect, color).corner_radii(radius));
                                },
                            )
                            .absolute()
                            .inset_0(),
                        )
                    },
                ))
            })
            .children(buttons)
    }
}

pub fn choice_row(p: StudioPalette, items: Vec<Choice>, gap: f32, tools: bool) -> impl IntoElement {
    let id = items
        .first()
        .and_then(|item| Element::id(&item.button))
        .unwrap_or_else(|| "empty-row".into());
    div().id(id).flex().flex_col().child(Choices {
        items,
        p,
        gap,
        tools,
    })
}

pub fn compact_track(p: StudioPalette, items: Vec<Choice>) -> Div {
    div()
        .w_full()
        .p(px(2.0))
        .rounded(px(8.0))
        .flex_none()
        .bg(p.inset)
        .child(choice_row(p, items, 2.0, false))
}

pub fn compact_segment(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    p: StudioPalette,
) -> Choice {
    s_seg_item(id, text, active, p).style(|d| d.h(px(26.0)).px(px(2.0)).rounded(px(6.0)))
}

pub fn s_seg_track(p: StudioPalette, items: Vec<Choice>) -> Div {
    div()
        .w_full()
        .p(px(3.0))
        .rounded(px(9.0))
        .bg(p.inset)
        .child(choice_row(p, items, 3.0, false))
}

pub fn s_seg_item(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    p: StudioPalette,
) -> Choice {
    let button = div()
        .id(id)
        .flex_1()
        .min_w(px(0.0))
        .h(px(28.0))
        .px(px(7.0))
        .rounded(px(6.5))
        .flex()
        .items_center()
        .justify_center()
        .child(
            s_label(text, 12.0, if active { p.ink } else { p.sub })
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .truncate(),
        );
    Choice::new(button, active)
}

pub fn s_option(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    p: StudioPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(32.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(if active { p.pale } else { p.surface })
        .border_1()
        .border_color(if active { p.active_edge } else { p.ctrl_edge })
        .cursor_pointer()
        .when(!active, move |d| {
            d.hover(move |s| s.bg(p.soft))
                .active(move |s| s.bg(p.pressed).opacity(0.84))
        })
        .flex()
        .items_center()
        .justify_center()
        .child(
            s_label(text, 12.0, if active { p.deep } else { p.ink })
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .truncate(),
        )
}

pub fn s_chip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    active: bool,
    p: StudioPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(29.0))
        .px(px(10.0))
        .rounded(px(7.5))
        .bg(if active { p.pale } else { p.soft })
        .border_1()
        .border_color(if active { p.active_edge } else { p.edge })
        .cursor_pointer()
        .when(!active, move |d| {
            d.hover(move |s| s.bg(p.hover))
                .active(move |s| s.bg(p.pressed).opacity(0.84))
        })
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(
            s_label(text, 12.0, if active { p.deep } else { p.sub })
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .whitespace_nowrap(),
        )
}

pub fn s_notice(text: impl Into<SharedString>, p: StudioPalette) -> Div {
    div()
        .w_full()
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(p.warn_bg)
        .child(s_label(text, 12.0, p.warn).font_weight(FontWeight::MEDIUM))
}

pub fn slider_track(
    id: &'static str,
    ratio: f32,
    direct: bool,
    thumb: f32,
    p: StudioPalette,
) -> AnyElement {
    let r = ratio.clamp(0.0, 1.0);
    let track = div()
        .relative()
        .w_full()
        .h(px(5.0))
        .rounded_full()
        .bg(p.track);
    follow(
        (ElementId::from(id), "position"),
        r,
        direct,
        540.0,
        track,
        move |track, t| {
            track
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(relative(t.clamp(0.0, 1.0)))
                        .rounded_full()
                        .bg(p.accent),
                )
                .child(
                    div()
                        .absolute()
                        .left(relative(t.clamp(0.0, 1.0)))
                        .debug_selector(move || format!("{id}-thumb"))
                        .ml(px(-thumb / 2.))
                        .top(px((5. - thumb) / 2.))
                        .size(px(thumb))
                        .rounded_full()
                        .bg(p.thumb)
                        .border_2()
                        .border_color(p.accent)
                        .shadow(subtle_shadow(p)),
                )
        },
    )
}

/// Interactive horizontal slider with coral progress track & circular thumb.
pub fn s_slider_bar(
    id: &'static str,
    ratio: f32,
    direct: bool,
    p: StudioPalette,
    bounds_ref: Rc<RefCell<Option<Bounds<Pixels>>>>,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .w_full()
        .h(px(22.0))
        .cursor_pointer()
        .flex()
        .items_center()
        .child(slider_track(id, ratio, direct, 17., p))
        .child(
            canvas(
                move |bounds, _, _| {
                    *bounds_ref.borrow_mut() = Some(bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
}

pub fn s_scrollbar(handle: ScrollHandle, p: StudioPalette) -> AnyElement {
    let col = if p.dark {
        Rgba {
            r: 0.85,
            g: 0.94,
            b: 0.91,
            a: 0.28,
        }
    } else {
        Rgba {
            r: 0.13,
            g: 0.20,
            b: 0.18,
            a: 0.24,
        }
    };
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let max_y = f32::from(handle.max_offset().y);
            if max_y <= 1.0 {
                return;
            }
            let view_h = f32::from(bounds.size.height).max(1.0);
            let total_h = view_h + max_y;
            let pad = 6.0_f32;
            let track_h = (view_h - pad * 2.0).max(20.0);
            let thumb_h = ((view_h / total_h) * track_h).clamp(30.0, track_h);
            let scrolled = (-f32::from(handle.offset().y)).clamp(0.0, max_y);
            let ratio = (scrolled / max_y).clamp(0.0, 1.0);
            let thumb_y = f32::from(bounds.origin.y) + pad + ratio * (track_h - thumb_h);
            let thumb_w = 5.0_f32;
            let thumb_x = f32::from(bounds.origin.x) + f32::from(bounds.size.width) - thumb_w - 3.0;
            let rect = Bounds::new(
                point(px(thumb_x), px(thumb_y)),
                Size::new(px(thumb_w), px(thumb_h)),
            );
            window.paint_quad(gpui::fill(rect, col).corner_radii(px(2.5)));
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[cfg(all(test, feature = "visual-snap"))]
mod interaction_tests {
    use super::*;
    use gpui::{Context, MouseButton::Left, TestAppContext, Window};

    #[derive(Default)]
    struct Controls {
        selected: usize,
        commits: Vec<usize>,
        slider: f32,
        dragging: bool,
        on: bool,
    }

    impl Render for Controls {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            begin_labels();
            let items = (0..4usize)
                .map(|i| {
                    let active = i == self.selected;
                    compact_segment(("profile", i), format!("P{}", i + 1), active, DARK_PALETTE)
                        .when(!active, |item| {
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = i;
                                this.commits.push(i);
                                cx.notify();
                            }))
                        })
                })
                .collect();
            div()
                .w(px(164.))
                .flex()
                .flex_col()
                .child(compact_track(DARK_PALETTE, items))
                .child(
                    s_toggle("switch", self.on, true, DARK_PALETTE).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.on = !this.on;
                            cx.notify();
                        },
                    )),
                )
                .child(div().id("slider-test").w(px(160.)).child(slider_track(
                    "slider-test",
                    self.slider,
                    self.dragging,
                    16.,
                    DARK_PALETTE,
                )))
                .child(s_label(
                    format!("{} DPI  /  1K Hz", 800 << self.selected),
                    13.,
                    DARK_PALETTE.sub,
                ))
                .child(s_label(
                    if self.on { "Đang sạc" } else { "Charging" },
                    13.,
                    DARK_PALETTE.ink,
                ))
        }
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn slider_animates_then_tracks_directly(cx: &mut TestAppContext) {
        if crate::theme::motion_disabled() {
            return;
        }
        let (view, cx) = cx.add_window_view(|_, _| Controls::default());
        let x = |cx: &mut gpui::VisualTestContext| {
            f32::from(cx.debug_bounds("slider-test-thumb").unwrap().center().x)
        };
        assert_eq!(x(cx), 0.);
        view.update(cx, |v, cx| {
            v.slider = 1.;
            cx.notify();
        });
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(60));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        assert!(
            x(cx) > 0. && x(cx) < 160.,
            "expected an intermediate thumb position, got {}",
            x(cx)
        );
        view.update(cx, |v, cx| {
            v.dragging = true;
            v.slider = 0.25;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(x(cx), 40.);
        view.update(cx, |v, cx| {
            v.dragging = false;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(x(cx), 40.);
    }

    #[gpui::test]
    fn drag_commits_only_the_release_cell(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Controls::default());
        let at = |x| point(px(x), px(15.));
        let log = |cx: &gpui::VisualTestContext| view.read_with(cx, |v, _| v.commits.clone());
        cx.simulate_mouse_down(at(20.), Left, Default::default());
        cx.simulate_mouse_move(at(141.), Left, Default::default());
        assert!(log(cx).is_empty());
        cx.simulate_mouse_up(at(141.), Left, Default::default());
        assert_eq!(log(cx), [3]);
        cx.simulate_mouse_down(at(141.), Left, Default::default());
        for x in [100., 60., 20., 4.] {
            cx.simulate_mouse_move(at(x), Left, Default::default());
        }
        cx.simulate_mouse_up(at(4.), Left, Default::default());
        assert_eq!(log(cx), [3, 0]);
        cx.simulate_mouse_down(at(20.), Left, Default::default());
        cx.simulate_mouse_move(at(140.), Left, Default::default());
        cx.simulate_mouse_move(at(20.), Left, Default::default());
        cx.simulate_mouse_up(at(20.), Left, Default::default());
        cx.simulate_mouse_down(at(140.), Left, Default::default());
        cx.simulate_mouse_up(at(180.), Left, Default::default());
        assert_eq!(log(cx), [3, 0]);
        cx.simulate_click(at(60.), Default::default());
        assert_eq!(log(cx), [3, 0, 1]);
    }

    #[gpui::test]
    fn switch_drag_can_reverse_or_cancel(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Controls::default());
        let at = |x| point(px(x), px(40.));
        for (from, to, expected) in [
            (10., 26., true),
            (26., 26., true),
            (26., 50., true),
            (26., 10., false),
        ] {
            cx.simulate_mouse_down(at(from), Left, Default::default());
            cx.simulate_mouse_move(
                at(if from < 17. { 26. } else { 10. }),
                Left,
                Default::default(),
            );
            cx.simulate_mouse_move(at(to), Left, Default::default());
            cx.simulate_mouse_up(at(to), Left, Default::default());
            assert_eq!(view.read_with(cx, |v, _| v.on), expected);
        }
        cx.simulate_click(at(10.), Default::default());
        assert!(view.read_with(cx, |v, _| v.on));
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn isolates_the_changed_reading_in_status_text() {
        for (old, new, from, to, direction) in [
            (
                "800 DPI  /  1K Hz",
                "1,600 DPI  /  1K Hz",
                "800",
                "1,600",
                1.,
            ),
            ("1,600 DPI  /  8K Hz", "1,600 DPI  /  1K Hz", "8", "1", -1.),
            ("~216 giờ", "~215 giờ", "216", "215", -1.),
            ("40% Đang sạc", "41% Đang sạc", "40", "41", 1.),
            ("2.4 GHz 8K", "2.4 GHz 4K", "8", "4", -1.),
            ("Tốc độ 3/4", "Tốc độ 4/4", "3", "4", 1.),
        ] {
            let (a, b, dir) = number_change(old, new).unwrap();
            assert_eq!((&old[a], &new[b], dir), (from, to, direction));
        }
        assert!(number_change("Độ sáng", "Brightness").is_none());
        assert!(number_change("1K Hz", "1K Hz").is_none());
    }

    #[test]
    fn drag_tracks_variable_width_cells_and_clamps_to_zero() {
        let rect =
            |left, width| Bounds::new(point(px(left), px(0.)), Size::new(px(width), px(28.)));
        let cells = [rect(10., 60.), rect(73., 80.), rect(156., 72.)];
        for (x, index) in [(192., 2.), (113., 1.), (76.5, 0.5), (40., 0.), (10., 0.)] {
            assert_eq!(drag_position(&cells, px(x)), index);
        }
    }
}
