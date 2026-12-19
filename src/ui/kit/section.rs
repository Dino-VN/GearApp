//! Reusable inspector section framing, preference rows, pills, keycap badges,
//! and toggle rows shared across mouse, keyboard, and settings panels.

use gpui::{AnyElement, Div, FontWeight, SharedString, div, prelude::*, px};

use super::controls::Toggle;
use super::label::s_label;
use super::palette::StudioPalette;

/// Section header row with semibold title, optional `?` help button, and optional
/// right-hand readout or action element.
#[allow(dead_code)]
pub fn section_head(
    title: impl Into<SharedString>,
    help_btn: Option<AnyElement>,
    right: Option<AnyElement>,
    p: StudioPalette,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(s_label(title, 13.5, p.ink).font_weight(FontWeight::SEMIBOLD))
                .when_some(help_btn, |d, btn| d.child(btn)),
        )
        .when_some(right, |d, r| d.child(r))
}

/// Mouse inspector group box: top-bordered divider after the first section,
/// consistent vertical rhythm (`py(16)`, `gap(11)`).
#[allow(dead_code)]
pub fn inspector_group(children: Vec<AnyElement>, p: StudioPalette, first: bool) -> Div {
    div()
        .w_full()
        .py(px(16.0))
        .when(!first, |d| d.border_t_1().border_color(p.edge))
        .flex()
        .flex_col()
        .gap(px(11.0))
        .children(children)
}

/// Keyboard inspector section wrapper (`py(16)`, bottom divider, `gap(10)`).
#[allow(dead_code)]
pub fn kb_section(title_el: AnyElement, children: Vec<AnyElement>, p: StudioPalette) -> AnyElement {
    kb_section_body(title_el, children, p).into_any_element()
}

/// Keyboard inspector section container returning `Div` for extra styling/hooks.
#[allow(dead_code)]
pub fn kb_section_body(title_el: AnyElement, children: Vec<AnyElement>, p: StudioPalette) -> Div {
    div()
        .w_full()
        .py(px(16.0))
        .border_b_1()
        .border_color(p.edge)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(title_el)
        .children(children)
}

/// Compact rounded pill showing scope/selection metadata (e.g. "All keys" or "Key W").
#[allow(dead_code)]
pub fn scope_pill(text: impl Into<SharedString>, p: StudioPalette) -> AnyElement {
    div()
        .px(px(8.0))
        .py(px(2.5))
        .rounded(px(999.0))
        .bg(p.inset)
        .border_1()
        .border_color(p.edge)
        .child(
            s_label(text, 11.0, p.sub)
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
        )
        .into_any_element()
}

/// Keycap badge used in keyboard inspectors and explainer diagrams.
#[allow(dead_code)]
pub fn key_badge(text: impl Into<SharedString>, active: bool, p: StudioPalette) -> AnyElement {
    div()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .bg(if active { p.pale } else { p.surface })
        .border_1()
        .border_color(if active { p.accent } else { p.ctrl_edge })
        .child(
            s_label(text, 12.0, if active { p.deep } else { p.ink }).font_weight(FontWeight::BOLD),
        )
        .into_any_element()
}

/// Label + optional help button + optional subtitle paired with a right-aligned [`Toggle`].
#[allow(dead_code)]
pub fn toggle_row(
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    help_btn: Option<AnyElement>,
    toggle: Toggle,
    p: StudioPalette,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(s_label(title, 13.0, p.ink).font_weight(FontWeight::MEDIUM))
                        .when_some(help_btn, |d, btn| d.child(btn)),
                )
                .when_some(subtitle, |d, sub| {
                    d.child(s_label(sub, 11.5, p.mut_text).line_height(px(15.5)))
                }),
        )
        .child(toggle)
}

/// Settings preference group container with muted section title and stacked rows.
#[allow(dead_code)]
pub fn pref_group(
    title: impl Into<SharedString>,
    rows: Vec<AnyElement>,
    border_top: bool,
    p: StudioPalette,
) -> AnyElement {
    div()
        .w_full()
        .when(border_top, |d| {
            d.pt(px(20.0)).border_t_1().border_color(p.edge)
        })
        .pb(px(12.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            s_label(title, 12.0, p.mut_text)
                .font_weight(FontWeight::SEMIBOLD)
                .pb(px(4.0)),
        )
        .children(rows)
        .into_any_element()
}

/// Settings preference row with optional tree-nested connector, hint text, and right control.
#[allow(dead_code)]
pub fn pref_row(
    label_txt: impl Into<SharedString>,
    hint: Option<SharedString>,
    control: AnyElement,
    nested: bool,
    disabled: bool,
    _border_top: bool,
    p: StudioPalette,
) -> AnyElement {
    div()
        .w_full()
        .py(px(11.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(22.0))
        .when(disabled, |d| d.opacity(0.5))
        .child(
            div()
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .when(nested, |d| d.pl(px(24.0)))
                .flex()
                .flex_col()
                .gap(px(2.5))
                .when(nested, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(4.0))
                            .top(px(3.0))
                            .w(px(10.0))
                            .h(px(9.0))
                            .border_l_1()
                            .border_b_1()
                            .border_color(p.tick)
                            .rounded_bl(px(4.0)),
                    )
                })
                .child(
                    s_label(label_txt, 13.5, if disabled { p.mut_text } else { p.ink })
                        .font_weight(FontWeight::MEDIUM),
                )
                .when_some(hint, |d, h| {
                    d.child(s_label(h, 12.0, p.mut_text).line_height(px(16.5)))
                }),
        )
        .child(control)
        .into_any_element()
}
