//! GearApp design system.
//!
//! Neutral matte obsidian surfaces, high-contrast typography (>= 4.5:1 for
//! secondary labels, legible disabled states), restrained macOS/Linear neutral
//! filled pills (accent blue reserved strictly for primary actions, switches,
//! and the active DPI stage), exact concentric corner radii, and clean vector SVGs.

use gpui::{
    Animation, AnimationExt, AnyElement, BoxShadow, Div, ElementId, FontWeight, ObjectFit,
    RenderImage, Rgba, SpringAnimation, SpringConfig, SpringPlayback, div, img, prelude::*,
    pulsating_between, px, relative, svg,
};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

const fn color(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

// ── Signal colors ────────────────────────────────────────────────────────────
pub const ACCENT: Rgba = color(0x3b, 0x8b, 0xff);

const BLACK: Rgba = color(0, 0, 0);
const WHITE: Rgba = color(0xff, 0xff, 0xff);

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

    pub const fn offset(mut self, dx: f32, dy: f32) -> Self {
        self.dx = dx;
        self.dy = dy;
        self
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
    let roll = NumberRoll {
        from: 0,
        to: 0,
        epoch,
    };

    // Right-to-left stagger order among digits that actually changed.
    let mut stagger_order = vec![0usize; to_chars.len()];
    let mut changed_count = 0usize;
    for idx in (0..to_chars.len()).rev() {
        let place = to_chars.len() - 1 - idx;
        let old_ch = from_chars
            .len()
            .checked_sub(1 + place)
            .map(|j| from_chars[j]);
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
                        .with_animation((id_tag, anim_key), motion(delay_ms, 220), move |el, t| {
                            el.top(px(-dir * travel * t))
                                .opacity((1.0 - t * 1.45).clamp(0.0, 1.0))
                        }),
                ),
        );
    }

    for (idx, &new_ch) in to_chars.iter().enumerate() {
        let place = to_chars.len() - 1 - idx;
        let old_ch = from_chars
            .len()
            .checked_sub(1 + place)
            .map(|j| from_chars[j]);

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
