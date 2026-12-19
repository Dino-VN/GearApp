//! Critically-damped spring and staggered reveal motion system.
//!
//! Every curve below is a critically-damped spring (ζ = 1): the fastest possible
//! settle with mathematically zero overshoot, so nothing ever wobbles, bounces
//! past its slot, or opens an edge gap.

use std::sync::OnceLock;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, ElementId, IntoElement, SpringAnimation, SpringConfig,
    SpringPlayback, Styled, px,
};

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

/// Feed the live drag position back into the spring so it can settle from
/// exactly the last drawn frame on release, even after reversing direction.
pub(super) fn follow<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    target: f32,
    dragging: bool,
    stiffness: f32,
    el: E,
    draw: impl FnOnce(E, f32) -> E + 'static,
) -> AnyElement {
    let mut spring = SpringAnimation::new(critical_spring(stiffness)).to(target);
    if dragging || motion_disabled() {
        spring = spring.playback(SpringPlayback::Completed);
    }
    el.with_spring(id, spring, draw).into_any_element()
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
