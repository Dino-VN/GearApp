//! Studio header chrome: native titlebar drag/zoom handling, branding,
//! settings back button, tour/help entry, Light/Dark pill switcher, settings button,
//! and custom Windows/Linux window controls.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, Window, WindowControlArea, div,
    prelude::*, px, rgb, svg,
};

use crate::app::{GearAppView, Snapshot, display_name};
use crate::i18n;
use crate::ui::kit::{
    Choice, StudioPalette, choice_row, s_btn, s_icon, s_label, s_vdivider, tr_pair,
};
use crate::ui::state::{StudioDialog, TourTarget};

impl GearAppView {
    pub(super) fn v2_header(
        &self,
        window: &Window,
        snap: &Snapshot,
        in_settings: bool,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_fullscreen = window.is_fullscreen();
        let mac_left_pad = if cfg!(target_os = "macos") && !is_fullscreen {
            87.0
        } else {
            20.0
        };
        let dark = snap.settings.dark_mode;
        let show_welcome = !snap.settings.tour_seen;

        // Keep the native window controls and branding aligned at every window size.
        let bar = div()
            .id(if in_settings {
                "v2-header-settings"
            } else {
                "v2-header"
            })
            .w_full()
            .h(px(55.0))
            .flex_none()
            .bg(p.paper)
            .border_b_1()
            .border_color(p.edge)
            .pl(px(mac_left_pad))
            .pr(if cfg!(target_os = "macos") {
                px(18.0)
            } else {
                px(0.0)
            })
            .flex()
            .items_center()
            .gap(px(14.0));

        #[cfg(target_os = "macos")]
        let bar = bar.on_mouse_down(
            MouseButton::Left,
            cx.listener(Self::handle_titlebar_mouse_down),
        );

        let bar = bar.child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(s_icon("icons/logo.svg", 28.0, p.accent))
                .child(s_label("GearApp", 17.0, p.ink).font_weight(FontWeight::BOLD)),
        );

        if in_settings {
            let back_name = snap
                .selected
                .as_deref()
                .map(display_name)
                .unwrap_or_else(|| tr_pair(lang, "Thiết bị", "Devices").to_string());
            return bar
                .child(s_vdivider(p, 18.0))
                .child(
                    div()
                        .id("v2-settings-back")
                        .h(px(32.0))
                        .px(px(9.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.dialog = StudioDialog::None;
                            cx.notify();
                        }))
                        .child(s_icon("icons/chevron-left.svg", 16.0, p.mut_text))
                        .child(s_label(back_name, 13.5, p.ink).font_weight(FontWeight::SEMIBOLD)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(16.0))
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
                .when(!cfg!(target_os = "macos"), |d| {
                    d.child(self.v2_window_controls(window, snap.settings.run_in_background, p))
                })
                .into_any_element();
        }

        let tour_entry: AnyElement = if show_welcome {
            div()
                .h(px(30.0))
                .px(px(4.0))
                .rounded(px(8.0))
                .bg(p.soft)
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .id("v2-tour-start")
                        .h(px(26.0))
                        .px(px(8.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.tour_seen = true;
                                core.save_settings();
                                cx.notify();
                            });
                            this.studio.dialog = StudioDialog::Walkthrough { step: 0 };
                            cx.notify();
                        }))
                        .child(s_icon("icons/help.svg", 16.0, p.deep))
                        .child(
                            s_label(
                                tr_pair(lang, "Bắt đầu hướng dẫn", "Start tour"),
                                12.0,
                                p.deep,
                            )
                            .font_weight(FontWeight::MEDIUM)
                            .whitespace_nowrap(),
                        ),
                )
                .child(
                    div()
                        .id("v2-tour-dismiss")
                        .size(px(24.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.hover))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.tour_seen = true;
                                core.save_settings();
                                cx.notify();
                            });
                        }))
                        .child(s_icon("icons/close.svg", 13.0, p.mut_text)),
                )
                .into_any_element()
        } else {
            div()
                .id("v2-tour-open")
                .children(self.studio.marker(TourTarget::Help))
                .h(px(30.0))
                .px(px(9.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover))
                .flex()
                .items_center()
                .gap(px(5.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.studio.dialog = StudioDialog::HelpMenu;
                    cx.notify();
                }))
                .child(s_icon("icons/help.svg", 16.0, p.sub))
                .child(
                    s_label(tr_pair(lang, "Hướng dẫn", "Guide"), 12.0, p.sub)
                        .font_weight(FontWeight::MEDIUM)
                        .whitespace_nowrap(),
                )
                .into_any_element()
        };

        // Dual segmented Light / Dark pill switcher matching GPT's `.themeSwitch`
        let theme_items = [
            (false, "icons/sun.svg", tr_pair(lang, "Sáng", "Light")),
            (true, "icons/moon.svg", tr_pair(lang, "Tối", "Dark")),
        ]
        .into_iter()
        .map(|(target, icon, title)| {
            let selected = dark == target;
            let color = if selected { p.deep } else { p.mut_text };
            let button = div()
                .id(if target {
                    "v2-theme-dark"
                } else {
                    "v2-theme-light"
                })
                .h(px(29.))
                .px(px(10.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(s_icon(icon, 16., color))
                .child(
                    s_label(title, 12., color)
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .whitespace_nowrap(),
                );
            Choice::new(button, selected).on_click(cx.listener(move |this, _, _, cx| {
                this.core.update(cx, |core, cx| {
                    if core.settings.dark_mode != target {
                        core.settings.dark_mode = target;
                        core.save_settings();
                        cx.notify();
                    }
                });
            }))
        })
        .collect();
        let theme_btn = div()
            .p(px(3.))
            .rounded(px(10.))
            .bg(p.inset)
            .flex_none()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(choice_row(p, theme_items, 2., false));

        let settings_btn = div()
            .id("v2-settings-btn")
            .relative()
            .size(px(32.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .active(move |s| s.bg(p.pressed).opacity(0.84))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.studio.dialog = StudioDialog::Settings { tab: 0 };
                cx.notify();
            }))
            .child(s_icon("icons/gear.svg", 19.0, p.sub))
            .when(snap.has_update(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(5.0))
                        .right(px(5.0))
                        .size(px(7.0))
                        .rounded_full()
                        .bg(p.accent)
                        .border_1()
                        .border_color(p.paper),
                )
            });

        bar.when(snap.in_demo(), |d| {
            d.child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(p.soft)
                    .child(
                        s_label(i18n::tr(lang, "common.demo"), 11.5, p.mut_text)
                            .font_weight(FontWeight::MEDIUM),
                    ),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w(px(16.0))
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(tour_entry)
        .when(snap.in_demo(), |d| {
            d.child(
                div()
                    .id("v2-exit-demo")
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.exit_demo(cx);
                        this.studio_toast("Đã thoát chế độ Demo", cx);
                    }))
                    .child(s_icon("icons/exit.svg", 16.0, p.sub))
                    .child(
                        s_label(i18n::tr(lang, "common.exit_demo"), 12.0, p.ink)
                            .font_weight(FontWeight::MEDIUM)
                            .whitespace_nowrap(),
                    ),
            )
        })
        .when(is_fullscreen, |d| {
            d.child(
                s_btn("v2-exit-fs", i18n::tr(lang, "nav.exit_fullscreen"), p)
                    .h(px(28.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, _| window.toggle_fullscreen()),
            )
        })
        .child(s_vdivider(p, 18.0))
        .child(theme_btn)
        .child(settings_btn)
        .when(!cfg!(target_os = "macos"), |d| {
            d.child(self.v2_window_controls(window, snap.settings.run_in_background, p))
        })
        .into_any_element()
    }

    fn v2_window_controls(
        &self,
        window: &Window,
        run_in_bg: bool,
        p: StudioPalette,
    ) -> impl IntoElement {
        let maximized = window.is_maximized();
        let _ = run_in_bg;
        let mk = |id: &'static str, area: WindowControlArea, icon: &'static str, close: bool| {
            div()
                .id(id)
                .w(px(46.0))
                .h_full()
                .window_control_area(area)
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.5))
                .text_color(p.sub)
                .hover(move |s| {
                    if close {
                        s.bg(rgb(0xe81123)).text_color(rgb(0xffffff))
                    } else {
                        s.bg(p.hover).text_color(p.ink)
                    }
                })
                .active(move |s| {
                    if close {
                        s.bg(rgb(0xc50f1f)).text_color(rgb(0xffffff))
                    } else {
                        s.bg(p.pressed).text_color(p.ink)
                    }
                })
                .child(svg().path(icon).size(px(13.0)).flex_none())
        };
        div()
            .h_full()
            .ml(px(6.0))
            .flex()
            .flex_none()
            .items_center()
            .child(mk(
                "v2-win-min",
                WindowControlArea::Min,
                "icons/window-minimize.svg",
                false,
            ))
            .child(mk(
                "v2-win-max",
                WindowControlArea::Max,
                if maximized {
                    "icons/window-restore.svg"
                } else {
                    "icons/window-maximize.svg"
                },
                false,
            ))
            .child(mk(
                "v2-win-close",
                WindowControlArea::Close,
                "icons/window-close.svg",
                true,
            ))
    }
}
