//! Stateless modal overlay chrome: backdrop occlusion, animated card container,
//! standard close header, and confirmation dialog body.

use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, FontWeight, MouseButton, MouseDownEvent, SharedString, Window, div,
    prelude::*, px,
};

use super::controls::{s_btn, s_btn_danger, s_btn_primary, s_icon_btn};
use super::label::s_label;
use super::motion::{Reveal, reveal};
use super::palette::{StudioPalette, card_shadow};

/// Full-window occluded modal backdrop with a click-isolated, entrance-animated card.
/// Preserves GPUI element IDs `"v2-modal-backdrop"`, `"v2-modal-card"`, and `"v2-modal-card-in"`.
#[allow(dead_code)]
pub fn modal_shell(
    max_w: f32,
    content: AnyElement,
    p: StudioPalette,
    on_close: impl Fn(&MouseDownEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let card = div()
        .id("v2-modal-card")
        .w(px(max_w))
        .max_w_full()
        .max_h_full()
        .rounded(px(16.0))
        .bg(p.paper)
        .border_1()
        .border_color(p.ctrl_edge)
        .shadow(card_shadow(p))
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(content);
    div()
        .id("v2-modal-backdrop")
        .occlude()
        .absolute()
        .inset_0()
        .bg(p.veil)
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .on_mouse_down(MouseButton::Left, on_close)
        .child(reveal(
            "v2-modal-card-in",
            Reveal::new(0, 190).offset(0., 8.),
            card,
        ))
        .into_any_element()
}

/// Standard modal header bar with truncated title and `"v2-modal-close"` button.
#[allow(dead_code)]
pub fn modal_head(
    title: impl Into<SharedString>,
    p: StudioPalette,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            s_label(title, 16.5, p.ink)
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .child(s_icon_btn("v2-modal-close", "icons/close.svg", p, 15.0).on_click(on_close))
        .into_any_element()
}

/// Standard confirmation dialog body with header, message copy, cancel button, and
/// primary or danger confirm button.
#[allow(dead_code)]
#[allow(clippy::too_many_arguments)]
pub fn confirm_dialog_body(
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    cancel_id: &'static str,
    cancel_label: impl Into<SharedString>,
    confirm_id: &'static str,
    confirm_label: impl Into<SharedString>,
    danger: bool,
    p: StudioPalette,
    on_cancel: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_confirm: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let cancel_rc = Rc::new(on_cancel);
    let head_close = cancel_rc.clone();
    let confirm_btn = if danger {
        s_btn_danger(confirm_id, confirm_label, p)
    } else {
        s_btn_primary(confirm_id, confirm_label, p)
    };
    div()
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(modal_head(title, p, move |ev, window, cx| {
            head_close(ev, window, cx)
        }))
        .child(s_label(body, 12.5, p.sub).line_height(px(18.0)))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(
                    s_btn(cancel_id, cancel_label, p)
                        .on_click(move |ev, window, cx| cancel_rc(ev, window, cx)),
                )
                .child(confirm_btn.on_click(on_confirm)),
        )
        .into_any_element()
}
