//! Rolling odometer / NumberFlow numeric transitions shared by mouse DPI/LOD
//! readouts and keyboard slider value pills.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{AnimationExt, Div, FontWeight, Rgba, div, prelude::*, px, relative};

use super::motion::{motion, motion_disabled};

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

/// Odometer / NumberFlow-style animated integer readout (e.g. DPI values `800` → `1600`).
#[allow(dead_code)]
pub fn rolling_u32(
    id_tag: &'static str,
    id_salt: usize,
    roll: NumberRoll,
    size: f32,
    weight: FontWeight,
    text_col: Rgba,
) -> Div {
    rolling_str(
        id_tag,
        id_salt,
        &roll.from.to_string(),
        &roll.to.to_string(),
        roll.epoch,
        if roll.to > roll.from { 1. } else { -1. },
        size,
        weight,
        text_col,
    )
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
    let slot_h = (size * 1.34).ceil();

    // Fast path for static / settled readouts: render as a single text element instead of
    // splitting into N per-character child divs + heap strings every frame.
    if from == to || epoch == 0 || motion_disabled() {
        return div()
            .relative()
            .flex()
            .items_center()
            .h(px(slot_h))
            .line_height(px(slot_h))
            .text_size(px(size))
            .font_weight(weight)
            .text_color(text_col)
            .whitespace_nowrap()
            .child(to.to_string());
    }

    // Non-breaking spaces keep their advance inside per-glyph cells.
    let to_str = to.replace(' ', "\u{a0}");
    let to_chars: Vec<char> = to_str.chars().collect();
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

#[derive(Clone, Debug, Default)]
struct TextRoll {
    from: String,
    to: String,
    num: f32,
    epoch: usize,
    dir: f32,
}

/// Keyed previous → current odometer history for arbitrary unit-formatted value pills
/// (e.g. `"2.00 mm"`, `"180 ms"`, `"4/4"`).
#[derive(Default)]
#[allow(dead_code)]
pub struct TextRollMap(RefCell<HashMap<u8, TextRoll>>);

#[allow(dead_code)]
impl TextRollMap {
    /// Leading number of a pill text (`"2.00 mm"` → 2.0, `"4/4"` → 4.0).
    fn lead_num(t: &str) -> f32 {
        let s: String = t
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        s.parse().unwrap_or(0.0)
    }

    fn track(&self, key: u8, text: &str) -> TextRoll {
        let num = Self::lead_num(text);
        let mut m = self.0.borrow_mut();
        let r = m.entry(key).or_insert_with(|| TextRoll {
            from: text.into(),
            to: text.into(),
            num,
            epoch: 0,
            dir: 1.0,
        });
        if r.to != text {
            r.dir = if num >= r.num { 1.0 } else { -1.0 };
            r.from = std::mem::replace(&mut r.to, text.to_string());
            r.num = num;
            r.epoch = r.epoch.wrapping_add(1);
        }
        r.clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn roll_text(
        &self,
        id_tag: &'static str,
        key: u8,
        text: &str,
        direct: bool,
        size: f32,
        weight: FontWeight,
        color: Rgba,
    ) -> Div {
        if direct {
            self.0.borrow_mut().remove(&key);
        }
        let r = self.track(key, text);
        rolling_str(
            id_tag,
            key as usize,
            &r.from,
            &r.to,
            r.epoch,
            r.dir,
            size,
            weight,
            color,
        )
    }

    /// Forget history (e.g. device switch) so the next frame renders statically.
    pub fn reset(&self) {
        self.0.borrow_mut().clear();
    }
}
