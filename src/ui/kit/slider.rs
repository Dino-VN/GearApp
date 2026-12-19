//! Spring-driven horizontal slider track and interactive slider bar.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Div, ElementId, Pixels, Stateful, canvas, div, prelude::*, px, relative,
};

use super::motion::follow;
use super::palette::{StudioPalette, subtle_shadow};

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
