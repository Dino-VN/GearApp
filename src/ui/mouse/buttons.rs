//! Mouse button remapping inspector and interactive switch/chatter tester inspector.

use gpui::{AnyElement, Context, FontWeight, MouseButton, div, prelude::*, px};

use crate::app::{GearAppView, TestButton, button_binding_label, button_slot_label_for};
use crate::device::{ButtonBinding, DeviceState};
use crate::ui::kit::{
    StudioPalette, inspector_group, s_btn, s_btn_danger, s_label, s_notice, s_option, s_seg_item,
    s_seg_track, tr_pair,
};
use crate::ui::state::{ConfirmAction, StudioDialog};

use super::mouse_section_head;

impl GearAppView {
    pub(crate) fn v2_mouse_map_inspector(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let slots = dev.button_slots();
        let is_logitech = dev.is_logitech();
        let sel_slot = if slots.contains(&self.selected_button_slot) {
            self.selected_button_slot
        } else {
            slots[0]
        };
        let cur_bind = s.button_bindings[sel_slot.index()];
        let is_recording = self.recording_key_slot == Some(sel_slot);

        let slot_rows: Vec<AnyElement> = slots
            .iter()
            .copied()
            .map(|slot| {
                let active = slot == sel_slot;
                let bound = s.button_bindings[slot.index()];
                let is_def = bound == slot.default_binding_for(is_logitech);
                div()
                    .id(("v2-mb-slot", slot.index()))
                    .w_full()
                    .h(px(36.0))
                    .px(px(11.0))
                    .rounded(px(9.0))
                    .cursor_pointer()
                    .bg(if active { p.pale } else { p.surface })
                    .border_1()
                    .border_color(if active { p.active_edge } else { p.edge })
                    .when(!active, move |d| d.hover(move |s| s.bg(p.soft)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_button_slot = slot;
                        this.recording_key_slot = None;
                        cx.notify();
                    }))
                    .child(
                        s_label(
                            button_slot_label_for(slot, is_logitech, lang),
                            12.5,
                            if active { p.deep } else { p.ink },
                        )
                        .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        s_label(
                            button_binding_label(bound, lang),
                            12.0,
                            if !is_def { p.deep } else { p.mut_text },
                        )
                        .font_weight(if !is_def {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .truncate(),
                    )
                    .into_any_element()
            })
            .collect();

        let slots_group = inspector_group(
            vec![
                mouse_section_head(
                    tr_pair(lang, "Chọn nút trên chuột", "Select mouse button"),
                    None,
                    None,
                    p,
                    cx,
                )
                .into_any_element(),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .children(slot_rows)
                    .into_any_element(),
            ],
            p,
            true,
        );

        let cat_labels = [
            tr_pair(lang, "Chuột", "Mouse"),
            tr_pair(lang, "DPI & Hồ sơ", "DPI & Profile"),
            tr_pair(lang, "Media", "Media"),
            tr_pair(lang, "Phím", "Keys"),
        ];
        let active_cat = self.remap_category.min(3);
        let cat_seg = s_seg_track(
            p,
            cat_labels
                .into_iter()
                .enumerate()
                .map(|(ix, lbl)| {
                    s_seg_item(("v2-mb-cat", ix), lbl, active_cat == ix, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.remap_category = ix;
                            this.recording_key_slot = None;
                            cx.notify();
                        },
                    ))
                })
                .collect(),
        );

        let supports_polling = dev.supports_polling_rate_bind();
        let supports_double_click = dev.supports_double_click_bind();
        let supports_tilt = dev.supports_tilt_scroll_bind();
        let supports_dpi_shift = dev.supports_dpi_shift_bind();
        let options: Vec<(ButtonBinding, bool)> = match active_cat {
            0 => {
                let mut opts = vec![
                    (ButtonBinding::LeftClick, true),
                    (ButtonBinding::RightClick, true),
                    (ButtonBinding::MiddleClick, true),
                    (ButtonBinding::SideBack, true),
                    (ButtonBinding::SideForward, true),
                    (ButtonBinding::DoubleClick, supports_double_click),
                    (ButtonBinding::ScrollUp, true),
                    (ButtonBinding::ScrollDown, true),
                ];
                if supports_tilt {
                    opts.push((ButtonBinding::ScrollLeft, true));
                    opts.push((ButtonBinding::ScrollRight, true));
                }
                opts.push((ButtonBinding::Disabled, true));
                opts
            }
            1 => {
                let mut opts = vec![
                    (ButtonBinding::DpiCycle, true),
                    (ButtonBinding::DpiUp, true),
                    (ButtonBinding::DpiDown, true),
                    (ButtonBinding::PollingRateCycle, supports_polling),
                    (ButtonBinding::ProfileCycle, true),
                ];
                if supports_dpi_shift {
                    opts.push((ButtonBinding::DpiShift, true));
                    opts.push((ButtonBinding::GShift, true));
                }
                opts
            }
            2 => vec![
                (ButtonBinding::PlayPause, true),
                (ButtonBinding::NextTrack, true),
                (ButtonBinding::PrevTrack, true),
                (ButtonBinding::VolumeUp, true),
                (ButtonBinding::VolumeDown, true),
                (ButtonBinding::Mute, true),
            ],
            _ => vec![
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x28,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x29,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x2C,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0,
                        keycode: 0x2A,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x01,
                        keycode: 0x06,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x01,
                        keycode: 0x19,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x04,
                        keycode: 0x2B,
                    },
                    true,
                ),
                (
                    ButtonBinding::KeyCombo {
                        modifiers: 0x08,
                        keycode: 0x07,
                    },
                    true,
                ),
            ],
        };

        let mut opt_rows: Vec<AnyElement> = Vec::new();
        for (rix, chunk) in options.chunks(2).enumerate() {
            let mut row = div().w_full().flex().gap(px(6.0));
            for (cix, &(binding, enabled)) in chunk.iter().enumerate() {
                let did = dev.id.clone();
                let active = cur_bind == binding;
                row = row.child(
                    s_option(
                        ("v2-mb-opt", active_cat * 32 + rix * 2 + cix),
                        button_binding_label(binding, lang),
                        active,
                        p,
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .when(!enabled, |d| d.opacity(0.4).cursor_not_allowed())
                    .when(enabled, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.request_button_binding(did.clone(), sel_slot, binding, cx);
                        }))
                    }),
                );
            }
            if chunk.len() == 1 {
                row = row.child(div().flex_1());
            }
            opt_rows.push(row.into_any_element());
        }

        let mut assign_children: Vec<AnyElement> = vec![
            mouse_section_head(
                format!(
                    "{} {}",
                    tr_pair(lang, "Gán cho", "Assign to"),
                    button_slot_label_for(sel_slot, is_logitech, lang)
                ),
                None,
                None,
                p,
                cx,
            )
            .into_any_element(),
            cat_seg.into_any_element(),
        ];
        if active_cat == 3 {
            assign_children.push(
                div()
                    .id("v2-mb-record")
                    .w_full()
                    .h(px(36.0))
                    .px(px(12.0))
                    .rounded(px(9.0))
                    .cursor_pointer()
                    .bg(if is_recording { p.pale } else { p.surface })
                    .border_1()
                    .border_color(if is_recording { p.accent } else { p.ctrl_edge })
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.recording_key_slot = if is_recording { None } else { Some(sel_slot) };
                        cx.notify();
                    }))
                    .child(
                        s_label(
                            if is_recording {
                                tr_pair(
                                    lang,
                                    "Đang chờ nhấn phím hoặc tổ hợp… (Esc để hủy)",
                                    "Press any key or shortcut… (Esc to cancel)",
                                )
                            } else {
                                tr_pair(
                                    lang,
                                    "Ghi phím hoặc tổ hợp bất kỳ",
                                    "Record key or shortcut",
                                )
                            },
                            12.5,
                            if is_recording { p.deep } else { p.ink },
                        )
                        .font_weight(FontWeight::MEDIUM),
                    )
                    .into_any_element(),
            );
        }
        assign_children.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(opt_rows)
                .into_any_element(),
        );

        let assign_group = inspector_group(assign_children, p, false);

        let reset_did = dev.id.clone();
        let reset_title = tr_pair(
            lang,
            "Đặt lại tất cả nút chuột?",
            "Reset all mouse buttons?",
        )
        .to_string();
        let slot_count = slots.len();
        let reset_body = if lang == "vi" {
            format!("Toàn bộ {slot_count} nút chuột của hồ sơ hiện tại sẽ trở về chức năng gốc.")
        } else {
            format!(
                "All {slot_count} buttons on the current profile will return to factory defaults."
            )
        };
        let reset_lbl = tr_pair(lang, "Đặt lại", "Reset").to_string();
        let reset_group = inspector_group(
            vec![
                s_btn_danger(
                    "v2-mb-reset-all",
                    tr_pair(
                        lang,
                        "Đặt lại mặc định tất cả nút",
                        "Reset all buttons to default",
                    ),
                    p,
                )
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.studio.dialog = StudioDialog::Confirm {
                        title: reset_title.clone(),
                        body: reset_body.clone(),
                        confirm_label: reset_lbl.clone(),
                        danger: true,
                        action: ConfirmAction::ResetMouseButtons(reset_did.clone()),
                    };
                    cx.notify();
                }))
                .into_any_element(),
            ],
            p,
            false,
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(slots_group)
            .child(assign_group)
            .child(reset_group)
            .into_any_element()
    }

    pub(crate) fn v2_mouse_test_inspector(
        &self,
        _dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let total_clicks: u32 = self.btn_test.counts.iter().sum();
        let total_chatter: u32 = self.btn_test.chatter_hits.iter().sum();
        let any_down = self.btn_test.pressed.iter().any(|&d| d);

        let test_pad = div()
            .id("v2-test-pad")
            .w_full()
            .h(px(140.0))
            .rounded(px(12.0))
            .bg(if any_down { p.pale } else { p.soft })
            .border_1()
            .border_color(if any_down { p.accent } else { p.ctrl_edge })
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(16.0));
                this.btn_test.on_scroll(f32::from(delta.y));
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Left);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Left);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Right);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Right);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Middle);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Middle);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Back);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Back);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_down(TestButton::Forward);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| {
                    this.btn_test.on_up(TestButton::Forward);
                    cx.notify();
                }),
            )
            .child(
                s_label(
                    tr_pair(
                        lang,
                        "Nhấn hoặc cuộn tại đây để kiểm tra",
                        "Click or scroll here to test",
                    ),
                    13.0,
                    p.ink,
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(s_label(
                format!(
                    "{}: {}  ·  {} ↑{} / ↓{}",
                    tr_pair(lang, "Tổng nhấn", "Total clicks"),
                    total_clicks,
                    tr_pair(lang, "Cuộn", "Scroll"),
                    self.btn_test.scroll_up,
                    self.btn_test.scroll_down,
                ),
                12.0,
                p.mut_text,
            ));

        let rows: Vec<AnyElement> = TestButton::ALL
            .into_iter()
            .enumerate()
            .map(|(i, btn)| {
                let pressed = self.btn_test.pressed[i];
                let cnt = self.btn_test.counts[i];
                let min_ms = self.btn_test.min_interval_ms[i];
                let chatter = self.btn_test.chatter_hits[i];
                div()
                    .w_full()
                    .h(px(34.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(if pressed { p.pale } else { p.surface })
                    .border_1()
                    .border_color(if chatter > 0 {
                        p.danger
                    } else if pressed {
                        p.accent
                    } else {
                        p.edge
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(s_label(btn.label(lang), 12.5, p.ink).font_weight(FontWeight::MEDIUM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .when_some(min_ms, |d, ms| {
                                d.child(s_label(
                                    format!("min {ms} ms"),
                                    11.5,
                                    if ms < 80 { p.danger } else { p.mut_text },
                                ))
                            })
                            .child(
                                s_label(cnt.to_string(), 13.0, p.ink)
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let mut children: Vec<AnyElement> = vec![
            mouse_section_head(
                tr_pair(
                    lang,
                    "Kiểm tra switch & double-click",
                    "Switch & chatter test",
                ),
                None,
                None,
                p,
                cx,
            )
            .into_any_element(),
            test_pad.into_any_element(),
        ];
        if total_chatter > 0 {
            children.push(
                s_notice(
                    format!(
                        "{} ({total_chatter})",
                        tr_pair(
                            lang,
                            "Phát hiện xung double-click bất thường (<80 ms). Hãy thử tăng độ trễ chống dội phím.",
                            "Double-click chatter detected (<80 ms). Try increasing debounce time.",
                        )
                    ),
                    p,
                )
                .into_any_element(),
            );
        }
        children.push(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .children(rows)
                .into_any_element(),
        );
        children.push(
            s_btn(
                "v2-test-reset",
                tr_pair(lang, "Đặt lại bộ đếm", "Reset counters"),
                p,
            )
            .w_full()
            .on_click(cx.listener(|this, _, _, cx| {
                this.btn_test.reset();
                cx.notify();
            }))
            .into_any_element(),
        );

        inspector_group(children, p, true).into_any_element()
    }
}
