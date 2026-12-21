//! Studio modals and overlays:
//! - Settings sheet (`settings`)
//! - Device hardware info & remapped/disabled keys manager (`device_info`)
//! - Contextual `?` feature explainers (`explainers`, `explainer_figures`)
//! - Interactive walkthrough tour (`walkthrough`)
//! - DKS / Mod-Tap / Toggle action picker (`action_picker`)
//! - Help dropdown menu, left-click safety warning, and confirmation dialogs

pub mod action_picker;
pub mod device_info;
pub mod explainer_figures;
pub mod explainers;
pub mod settings;
pub mod walkthrough;

use gpui::{
    AnyElement, Context, FontWeight, MouseButton, SharedString, Window, canvas, div, point,
    prelude::*, px,
};

use crate::app::{GearAppView, Snapshot};
use crate::device::{ButtonSlot, DeviceCommand};
use crate::ui::kit::{
    self, Reveal, StudioPalette, card_shadow, confirm_dialog_body, reveal, s_icon, s_label, tr_pair,
};
use crate::ui::state::{ConfirmAction, HelpTopic, StudioDialog};

impl GearAppView {
    pub(crate) fn v2_modal_overlay(
        &self,
        _window: &Window,
        snap: &Snapshot,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Left-click remap safety dialog takes precedence when active
        if let Some((dev_id, slot, binding)) = self.pending_left_click_warn.clone() {
            return Some(
                self.modal_shell(
                    420.0,
                    confirm_dialog_body(
                        tr_pair(lang, "Đổi chức năng chuột trái?", "Rebind left click?"),
                        tr_pair(
                            lang,
                            "Bạn đang thay đổi nút chuột trái. Hãy chắc chắn bạn có nút khác thay thế trước khi xác nhận.",
                            "You are changing the primary left mouse button. Make sure another button can click before confirming.",
                        ),
                        "v2-lwarn-cancel",
                        tr_pair(lang, "Hủy", "Cancel"),
                        "v2-lwarn-ok",
                        tr_pair(lang, "Xác nhận đổi", "Confirm rebind"),
                        false,
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.pending_left_click_warn = None;
                            cx.notify();
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.pending_left_click_warn = None;
                            this.send(
                                DeviceCommand::SetButtonBinding {
                                    device_id: dev_id.clone(),
                                    slot,
                                    binding,
                                },
                                cx,
                            );
                        }),
                    ),
                    p,
                    cx,
                ),
            );
        }

        match &self.studio.dialog {
            StudioDialog::None | StudioDialog::Settings { .. } => None,
            StudioDialog::HelpMenu => Some(self.v2_help_menu_modal(snap, p, lang, cx)),
            StudioDialog::Info => {
                let dev = snap.selected.as_ref()?;
                Some(self.v2_info_modal(dev, p, lang, cx))
            }
            StudioDialog::DisabledKeys => {
                let dev = snap.selected.as_ref()?;
                let kb = dev.keyboard.as_ref()?;
                Some(self.v2_disabled_keys_modal(dev, kb, p, lang, cx))
            }
            StudioDialog::Explainer(topic) => {
                Some(self.v2_explainer_modal(*topic, snap.selected.as_deref(), p, wide, lang, cx))
            }
            StudioDialog::Walkthrough { step } => {
                Some(self.v2_walkthrough_modal(snap, *step, p, wide, lang, cx))
            }
            StudioDialog::ActionPicker(st) => Some(self.v2_action_picker_modal(st, p, lang, cx)),
            StudioDialog::Confirm {
                title,
                body,
                confirm_label,
                danger,
                action,
            } => {
                let act = action.clone();
                Some(self.modal_shell(
                    420.0,
                    confirm_dialog_body(
                        title.clone(),
                        body.clone(),
                        "v2-confirm-cancel",
                        tr_pair(lang, "Hủy", "Cancel"),
                        "v2-confirm-go",
                        confirm_label.clone(),
                        *danger,
                        p,
                        cx.listener(|this, _, _, cx| {
                            this.studio.dialog = StudioDialog::None;
                            cx.notify();
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.studio.dialog = StudioDialog::None;
                            match &act {
                                ConfirmAction::Calibrate(id) => {
                                    this.send(
                                        DeviceCommand::KbCalibrateStart {
                                            device_id: id.clone(),
                                        },
                                        cx,
                                    );
                                    this.studio_toast("Đã bắt đầu hiệu chuẩn cảm biến", cx);
                                }
                                ConfirmAction::FactoryReset(id) => {
                                    this.send(
                                        DeviceCommand::KbFactoryReset {
                                            device_id: id.clone(),
                                        },
                                        cx,
                                    );
                                    this.studio_toast("Đã khôi phục cài đặt gốc", cx);
                                }
                                ConfirmAction::ResetMouseButtons(id) => {
                                    let is_logitech = this
                                        .core
                                        .read(cx)
                                        .selected_device()
                                        .filter(|d| d.id == *id)
                                        .is_some_and(|d| d.is_logitech());
                                    let slots: &[ButtonSlot] = if is_logitech {
                                        &ButtonSlot::LOGITECH_G502
                                    } else {
                                        &ButtonSlot::ALL
                                    };
                                    for &slot in slots {
                                        this.send(
                                            DeviceCommand::SetButtonBinding {
                                                device_id: id.clone(),
                                                slot,
                                                binding: slot.default_binding_for(is_logitech),
                                            },
                                            cx,
                                        );
                                    }
                                    this.studio_toast("Đã khôi phục nút chuột mặc định", cx);
                                }
                            }
                        }),
                    ),
                    p,
                    cx,
                ))
            }
        }
    }

    pub(super) fn modal_shell(
        &self,
        max_w: f32,
        content: AnyElement,
        p: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        kit::modal_shell(
            max_w,
            content,
            p,
            cx.listener(|this, _, _, cx| {
                this.studio.dialog = StudioDialog::None;
                this.pending_left_click_warn = None;
                cx.notify();
            }),
        )
    }

    pub(super) fn modal_head(
        &self,
        title: impl Into<SharedString>,
        p: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        kit::modal_head(
            title,
            p,
            cx.listener(|this, _, _, cx| {
                this.studio.dialog = StudioDialog::None;
                this.pending_left_click_warn = None;
                cx.notify();
            }),
        )
    }

    fn v2_help_menu_modal(
        &self,
        snap: &Snapshot,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use HelpTopic::*;
        let mut topics = Vec::new();
        if let Some(dev) = &snap.selected {
            if let Some(kb) = &dev.keyboard {
                if kb.has_hall_effect {
                    if kb.mag_preset_mode.is_some() {
                        topics.push((Preset, tr_pair(lang, "Chế độ từ", "Magnetic mode")));
                    }
                    topics.extend([
                        (Act, tr_pair(lang, "Điểm nhận", "Actuation")),
                        (Rt, "Rapid Trigger"),
                        (Socd, "SOCD / Snap Tap"),
                        (Dead, tr_pair(lang, "Vùng chết", "Dead zones")),
                        (Dks, "DKS"),
                        (ModTap, "Mod-Tap"),
                        (Toggle, "Toggle"),
                    ]);
                }
                if kb.supports_fn_layer {
                    topics.push((Layer, tr_pair(lang, "Lớp phím", "Key layers")));
                }
                if !kb.supported_polling_rates.is_empty() {
                    topics.push((Hz, tr_pair(lang, "Tần số quét", "Polling rate")));
                }
            } else {
                topics.extend([
                    (Dpi, tr_pair(lang, "Độ nhạy DPI", "DPI sensitivity")),
                    (Hz, tr_pair(lang, "Tần số gửi tín hiệu", "Polling rate")),
                    (Debounce, tr_pair(lang, "Độ trễ chống dội phím", "Debounce")),
                ]);
                if dev.settings.lod_tenths_mm(dev.sensor).is_some() {
                    topics.push((Lod, tr_pair(lang, "Độ cao nhấc chuột", "Lift-off distance")));
                }
                topics.extend([
                    (Motion, "Motion Sync"),
                    (Ripple, "Ripple Control"),
                    (Snap, "Angle Snapping"),
                ]);
                if dev.has_long_range {
                    topics.push((Range, tr_pair(lang, "Chế độ tầm xa", "Long range")));
                }
            }
        }
        let mut menu = reveal(
            "help-enter",
            Reveal::new(0, 180).offset(0., -6.),
            div()
                .id("v2-help-menu")
                .w(px(266.0))
                .p(px(7.0))
                .rounded(px(13.0))
                .bg(p.paper)
                .border_1()
                .border_color(p.edge)
                .shadow(card_shadow(p))
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("v2-help-menu-tour")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .px(px(10.0))
                        .h(px(36.0))
                        .gap(px(8.0))
                        .rounded(px(8.0))
                        .hover(move |s| s.bg(p.soft))
                        .child(s_icon("icons/play.svg", 16.0, p.deep))
                        .child(
                            s_label(
                                tr_pair(lang, "Bắt đầu hướng dẫn", "Start tour"),
                                13.0,
                                p.deep,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.dialog = StudioDialog::Walkthrough { step: 0 };
                            cx.notify();
                        })),
                )
                .when(!topics.is_empty(), |d| {
                    d.child(div().my(px(5.)).h(px(1.)).bg(p.edge)).child(
                        s_label(
                            tr_pair(lang, "Trợ giúp thiết bị", "Device help"),
                            11.5,
                            p.mut_text,
                        )
                        .px(px(10.0))
                        .py(px(5.0))
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                })
                .children(topics.into_iter().map(|(topic, label)| {
                    div()
                        .id(("v2-help-topic", topic as usize))
                        .cursor_pointer()
                        .px(px(10.))
                        .h(px(32.))
                        .rounded(px(7.))
                        .hover(move |s| s.bg(p.soft))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(s_label(label, 12.5, p.ink))
                        .child(s_icon("icons/chevron-right.svg", 14., p.mut_text))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_help_explainer(topic, cx)),
                        )
                })),
        );
        let anchor = self.studio.tour_bounds.clone();
        div()
            .id("v2-help-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_studio_dialog(cx)),
            )
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let size = menu.layout_as_root(
                            bounds.size.map(gpui::AvailableSpace::Definite),
                            window,
                            cx,
                        );
                        let button = anchor.get().unwrap_or_default();
                        let x = (button.left() - px(6.))
                            .min(bounds.right() - size.width - px(12.))
                            .max(px(12.));
                        menu.prepaint_at(point(x, button.bottom() + px(6.)), window, cx);
                        menu
                    },
                    |_, mut menu, window, cx| menu.paint(window, cx),
                )
                .size_full(),
            )
            .into_any_element()
    }
}
