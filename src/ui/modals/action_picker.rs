//! Action Picker modal for selecting DKS, Mod-Tap, and Toggle output actions
//! with live search, keyboard capture (`Ghi phím`), and category tabs.

use gpui::{AnyElement, Context, div, prelude::*, px};

use crate::app::GearAppView;
use crate::ui::keyboard::layout as kui;
use crate::ui::kit::{
    StudioPalette, s_btn, s_btn_danger, s_chip, s_icon_btn, s_label, s_option, static_label,
    tr_pair,
};
use crate::ui::state::{ActionPickerState, PickerTarget, StudioDialog};

impl GearAppView {
    pub(super) fn v2_action_picker_modal(
        &self,
        st: &ActionPickerState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tabs: [(usize, &str); 3] = [
            (0, tr_pair(lang, "Chữ & số", "Letters & numbers")),
            (1, tr_pair(lang, "Điều khiển", "Controls")),
            (2, tr_pair(lang, "Đa phương tiện", "Media")),
        ];

        let q = st.query.trim().to_lowercase();
        let items: Vec<(&'static str, [u8; 4])> = if q.is_empty() {
            kui::remap_options(st.group)
        } else {
            let mut all = Vec::new();
            for g in 0..3 {
                for (lbl, entry) in kui::remap_options(g) {
                    if lbl.to_lowercase().contains(&q) {
                        all.push((lbl, entry));
                    }
                }
            }
            all
        };

        let is_dks = matches!(st.target, PickerTarget::DksStep(_));
        let cols = if q.is_empty() && st.group == 0 { 7 } else { 3 };

        let grid: AnyElement = if items.is_empty() {
            div()
                .py(px(22.0))
                .flex()
                .justify_center()
                .child(s_label(
                    tr_pair(lang, "Không tìm thấy phím phù hợp.", "No matching keys."),
                    12.5,
                    p.sub,
                ))
                .into_any_element()
        } else {
            div()
                .id("v2-picker-grid-scroll")
                .w_full()
                .max_h(px(260.0))
                .overflow_y_scroll()
                .grid()
                .grid_cols(cols)
                .gap(px(5.0))
                .children(items.into_iter().enumerate().map(|(i, (lbl, entry))| {
                    let selected = st.current == entry;
                    s_option(("v2-pick-opt", i), lbl, selected, p)
                        .h(px(32.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.v2_apply_action_picker(entry, cx);
                        }))
                }))
                .into_any_element()
        };

        let search_placeholder = tr_pair(lang, "Gõ trực tiếp để tìm phím…", "Type to search keys…");

        self.modal_shell(
            520.0,
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(self.modal_head(
                    format!("{} · {}", st.source_label, st.step_label),
                    p,
                    cx,
                ))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .h(px(34.0))
                                .px(px(12.0))
                                .rounded(px(8.0))
                                .bg(p.surface)
                                .border_1()
                                .border_color(if !st.query.is_empty() {
                                    p.accent
                                } else {
                                    p.ctrl_edge
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(static_label(
                                    if st.query.is_empty() {
                                        search_placeholder.to_string()
                                    } else {
                                        st.query.clone()
                                    },
                                    12.5,
                                    if st.query.is_empty() {
                                        p.mut_text
                                    } else {
                                        p.ink
                                    },
                                ))
                                .when(!st.query.is_empty(), |d| {
                                    d.child(
                                        s_icon_btn("v2-pick-clr-q", "icons/close.svg", p, 12.0)
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let StudioDialog::ActionPicker(ref mut ap) =
                                                    this.studio.dialog
                                                {
                                                    ap.query.clear();
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                }),
                        )
                        .child(
                            s_option(
                                "v2-pick-capture",
                                if st.capture {
                                    tr_pair(lang, "Nhấn phím bất kỳ…", "Press any key…")
                                } else {
                                    tr_pair(lang, "Ghi phím", "Capture key")
                                },
                                st.capture,
                                p,
                            )
                            .h(px(34.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let StudioDialog::ActionPicker(ref mut ap) = this.studio.dialog {
                                    ap.capture = !ap.capture;
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(px(6.0))
                        .children(tabs.into_iter().map(|(g, lbl)| {
                            s_chip(("v2-pick-tab", g), lbl, q.is_empty() && st.group == g, p)
                                .flex_1()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let StudioDialog::ActionPicker(ref mut ap) =
                                        this.studio.dialog
                                    {
                                        ap.group = g;
                                        ap.query.clear();
                                        ap.capture = false;
                                        cx.notify();
                                    }
                                }))
                        })),
                )
                .child(grid)
                .child(
                    div()
                        .w_full()
                        .pt(px(4.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(if is_dks && st.current != [0; 4] {
                            s_btn_danger("v2-pick-unassign", tr_pair(lang, "Bỏ gán", "Unassign"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.v2_apply_action_picker([0; 4], cx);
                                }))
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            s_btn("v2-pick-cancel", tr_pair(lang, "Hủy", "Cancel"), p).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.studio.dialog = StudioDialog::None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }
}
