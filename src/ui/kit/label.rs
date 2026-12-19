//! Animated live text labels, static labels, icons, refresh spinner, and dividers.

use std::cell::RefCell;

use gpui::{Div, ElementId, IntoElement, RenderOnce, Rgba, SharedString, div, prelude::*, px, svg};

use super::motion::motion_disabled;
use super::palette::StudioPalette;

pub fn s_icon(path: &'static str, size: f32, tint: Rgba) -> impl IntoElement {
    svg().path(path).size(px(size)).text_color(tint).flex_none()
}

type LabelSite = &'static std::panic::Location<'static>;
thread_local! {
    // A helper or loop may emit several labels from one source location.
    // Only counters live here. Text history stays in the owning GPUI window.
    static LABEL_COUNTS: RefCell<std::collections::HashMap<LabelSite, usize>> = RefCell::default();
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
        if motion_disabled() || cx.reduce_motion() {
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
            && !motion_disabled()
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
}
