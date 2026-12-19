//! Core interactive controls: buttons, icon/help buttons, color swatches,
//! spring-tracked toggle switches, drag-capable segmented choice tracks,
//! selectable option cards, chips, notices, and overlay scrollbars.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Div, Element, ElementId, FontWeight, Pixels, Rgba, ScrollHandle,
    SharedString, Size, Stateful, canvas, div, point, prelude::*, px,
};

use super::label::{s_icon, s_label};
use super::motion::{follow, glide};
use super::palette::{StudioPalette, subtle_shadow};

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

/// Circular color swatch with an outer active ring and an inner colored dot.
/// Used across mouse colorway pickers, DPI stage colors, and keyboard RGB swatches.
#[allow(dead_code)]
pub fn swatch_dot(
    id: impl Into<ElementId>,
    color: Rgba,
    outer_size: f32,
    inner_size: f32,
    active: bool,
    ring_color: Rgba,
    p: StudioPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(outer_size))
        .rounded_full()
        .cursor_pointer()
        .border_2()
        .border_color(if active { ring_color } else { Rgba::default() })
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(inner_size))
                .rounded_full()
                .bg(color)
                .border_1()
                .border_color(p.ctrl_edge),
        )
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
                    .child(glide(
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
    use super::super::label::begin_labels;
    use super::super::motion::motion_disabled;
    use super::super::palette::DARK_PALETTE;
    use super::super::slider::slider_track;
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
        if motion_disabled() {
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
mod control_tests {
    use super::*;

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
