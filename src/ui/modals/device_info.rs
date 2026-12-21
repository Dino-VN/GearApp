//! Device hardware details modal (`Thông tin phần cứng`) and disabled/remapped keys manager.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::{GearAppView, battery_text, display_name, firmware_label, link_label};
use crate::device::layout::{cap_for_slot, default_slot_entry, layout_slots};
use crate::device::{
    DeviceCommand, DeviceState, KeyboardLayoutKind, KeyboardProtocol, KeyboardState,
};
use crate::ui::keyboard::layout as kui;
use crate::ui::kit::{
    StudioPalette, fmt_num, s_btn, s_btn_danger, s_btn_primary, s_label, tr_pair,
};
use crate::ui::state::StudioDialog;

impl GearAppView {
    pub(super) fn v2_info_modal(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows: Vec<(String, String)> = Vec::new();
        rows.push((
            tr_pair(lang, "Kết nối", "Connection").into(),
            link_label(dev, lang),
        ));
        if let Some(kb) = &dev.keyboard {
            let proto = match kb.proto {
                KeyboardProtocol::RoyalKludge => {
                    if kb.supports_rgb_color {
                        "Royal Kludge RGB"
                    } else {
                        "Royal Kludge Single"
                    }
                }
                other => other.label(),
            };
            rows.push((tr_pair(lang, "Giao thức", "Protocol").into(), proto.into()));
            let layout_s = match kb.layout {
                KeyboardLayoutKind::Layout75 => {
                    tr_pair(lang, "75% · 82 phím + núm xoay", "75% · 82 keys + knob")
                }
                KeyboardLayoutKind::Layout60 => tr_pair(lang, "60% · 61 phím", "60% · 61 keys"),
                KeyboardLayoutKind::Layout75Compact84 => {
                    tr_pair(lang, "75% · 84 phím", "75% · 84 keys")
                }
                KeyboardLayoutKind::Layout75Knob80 => {
                    tr_pair(lang, "75% · 80 phím + núm xoay", "75% · 80 keys + knob")
                }
                KeyboardLayoutKind::LayoutTklAulaF87 => {
                    tr_pair(lang, "TKL · 87 phím", "TKL · 87 keys")
                }
                KeyboardLayoutKind::Layout96F99 => tr_pair(lang, "96% · 99 phím", "96% · 99 keys"),
                KeyboardLayoutKind::Layout96AulaF99Pro => {
                    tr_pair(lang, "96% · 100 phím + núm xoay", "96% · 100 keys + knob")
                }
                KeyboardLayoutKind::Layout65AulaF68 => {
                    tr_pair(lang, "65% · 67 phím", "65% · 67 keys")
                }
                KeyboardLayoutKind::Layout75AulaS75Pro => tr_pair(
                    lang,
                    "75% · 80 phím + núm xoay + TFT",
                    "75% · 80 keys + knob + TFT",
                ),
                KeyboardLayoutKind::Layout75NoKnob82 => {
                    tr_pair(lang, "75% · 82 phím", "75% · 82 keys")
                }
                KeyboardLayoutKind::Layout75MchoseG75V2 => {
                    tr_pair(lang, "75% · 81 phím", "75% · 81 keys")
                }
                KeyboardLayoutKind::LayoutTklMchoseG87
                | KeyboardLayoutKind::LayoutTklMchoseG87V2 => {
                    tr_pair(lang, "TKL · 88 phím + con lăn", "TKL · 88 keys + roller")
                }
                KeyboardLayoutKind::Layout98MchoseG98
                | KeyboardLayoutKind::Layout98MchoseG98Pro => {
                    tr_pair(lang, "98% · 99 phím", "98% · 99 keys")
                }
                KeyboardLayoutKind::Layout98MchoseG98V2 => {
                    tr_pair(lang, "98% · 101 phím + con lăn", "98% · 101 keys + roller")
                }
                KeyboardLayoutKind::LayoutTklMchoseGX87 => {
                    tr_pair(lang, "TKL Nhôm · 88 phím", "TKL Aluminum · 88 keys")
                }
                KeyboardLayoutKind::LayoutTklMchoseK87 => {
                    tr_pair(lang, "TKL · 87 phím", "TKL · 87 keys")
                }
                KeyboardLayoutKind::Layout75MchoseKX75 => {
                    tr_pair(lang, "75% · 81 phím", "75% · 81 keys")
                }
                KeyboardLayoutKind::Layout75MchoseX75 => {
                    tr_pair(lang, "75% · 82 phím", "75% · 82 keys")
                }
                KeyboardLayoutKind::Layout75MchoseX75V2 => {
                    tr_pair(lang, "75% · 83 phím", "75% · 83 keys")
                }
                KeyboardLayoutKind::Layout75MchoseZ75 => {
                    tr_pair(lang, "75% · 80 phím", "75% · 80 keys")
                }
                KeyboardLayoutKind::LayoutTklGmk87 => tr_pair(
                    lang,
                    "TKL · 87 phím + núm xoay + LCD",
                    "TKL · 87 keys + knob + LCD",
                ),
            };
            rows.push((tr_pair(lang, "Bố cục", "Layout").into(), layout_s.into()));
            if kb.has_hall_effect || kb.proto.is_sinowealth_bidir() || kb.proto.is_zuoya() {
                rows.push((
                    tr_pair(lang, "Tần số quét", "Polling rate").into(),
                    format!("{} Hz", fmt_num(kb.polling_rate_hz)),
                ));
            }
            if kb.has_hall_effect {
                rows.push((
                    tr_pair(lang, "Hành trình", "Travel").into(),
                    format!(
                        "{:.1}–{:.1} mm · bước {:.2} mm",
                        kb.min_travel_um10 as f32 / 100.0,
                        kb.max_travel_um10 as f32 / 100.0,
                        kb.travel_step_um10 as f32 / 100.0
                    ),
                ));
            }
            if kb.firmware_device_id != 0 {
                rows.push(("Device ID".into(), format!("{}", kb.firmware_device_id)));
            }
        } else {
            rows.push((
                tr_pair(lang, "Cảm biến", "Sensor").into(),
                dev.sensor.label().to_string(),
            ));
            if let Some(dongle_fw) = &dev.dongle_firmware {
                rows.push((
                    tr_pair(lang, "Firmware đầu thu", "Receiver firmware").into(),
                    dongle_fw.clone(),
                ));
            }
        }
        let fw = firmware_label(dev, lang);
        if !fw.is_empty() && fw != "—" {
            rows.push(("Firmware".into(), fw));
        }
        if dev.battery.is_some() {
            rows.push((tr_pair(lang, "Pin", "Battery").into(), battery_text(dev)));
        }

        let did = dev.id.clone();
        self.modal_shell(
            440.0,
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(self.modal_head(display_name(dev), p, cx))
                .child(
                    div()
                        .w_full()
                        .rounded(px(11.0))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.edge)
                        .flex()
                        .flex_col()
                        .children(rows.into_iter().enumerate().map(|(i, (k, v))| {
                            div()
                                .w_full()
                                .px(px(14.0))
                                .py(px(10.0))
                                .when(i > 0, |d| d.border_t_1().border_color(p.edge))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(s_label(k, 12.5, p.sub))
                                .child(
                                    s_label(v, 12.5, p.ink)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate(),
                                )
                        })),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            s_btn("v2-info-refresh", tr_pair(lang, "Làm mới", "Refresh"), p)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send(
                                        DeviceCommand::RefreshDevice {
                                            device_id: did.clone(),
                                        },
                                        cx,
                                    );
                                    this.studio_toast("Đã yêu cầu đọc lại phần cứng", cx);
                                })),
                        )
                        .child(
                            s_btn_primary("v2-info-done", tr_pair(lang, "Đóng", "Close"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.studio.dialog = StudioDialog::None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }

    pub(super) fn v2_disabled_keys_modal(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_layer = if kb.supports_fn_layer {
            self.kb_layer
        } else {
            0
        };
        let layer_map = if active_layer == 1 {
            &kb.fn_keymap
        } else {
            &kb.keymap
        };
        let mut changed: Vec<(u8, String, [u8; 4], [u8; 4])> = Vec::new();
        for slot in layout_slots(kb) {
            if let Some(cap) = cap_for_slot(kb, slot) {
                let def = if active_layer == 1 {
                    [0u8; 4]
                } else {
                    default_slot_entry(kb, cap.slot)
                };
                let cur = layer_map.get(slot as usize).copied().unwrap_or(def);
                if cur != def {
                    changed.push((slot, cap.legend.to_string(), cur, def));
                }
            }
        }
        if kb.proto == KeyboardProtocol::AulaF75 {
            let def = if active_layer == 1 {
                [0u8; 4]
            } else {
                [3, 0, 226, 0]
            };
            let cur = layer_map.get(84).copied().unwrap_or(def);
            if cur != def {
                changed.push((84, "Knob".to_string(), cur, def));
            }
        }
        let did = dev.id.clone();
        let all_restore = changed.clone();

        let list_body: AnyElement = if changed.is_empty() {
            div()
                .py(px(18.0))
                .flex()
                .justify_center()
                .child(s_label(
                    tr_pair(
                        lang,
                        "Chưa có phím nào bị thay đổi trên lớp này.",
                        "No remapped or disabled keys on this layer.",
                    ),
                    12.5,
                    p.sub,
                ))
                .into_any_element()
        } else {
            div()
                .id("v2-disabled-list")
                .w_full()
                .max_h(px(300.0))
                .overflow_y_scroll()
                .rounded(px(10.0))
                .bg(p.surface)
                .border_1()
                .border_color(p.edge)
                .flex()
                .flex_col()
                .children(
                    changed
                        .into_iter()
                        .enumerate()
                        .map(|(i, (slot, name, cur, def))| {
                            let rhs = if cur == [0; 4] {
                                tr_pair(lang, "Vô hiệu hóa", "Disabled").to_string()
                            } else {
                                kui::keymap_entry_label(
                                    cur,
                                    tr_pair(lang, "Vô hiệu hóa", "Disabled"),
                                )
                            };
                            let did_i = did.clone();
                            div()
                                .w_full()
                                .px(px(12.0))
                                .py(px(9.0))
                                .when(i > 0, |d| d.border_t_1().border_color(p.edge))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    s_label(format!("{}  →  {}", name, rhs), 12.5, p.ink)
                                        .font_weight(FontWeight::MEDIUM),
                                )
                                .child(
                                    s_btn(
                                        ("v2-restore-one", i),
                                        tr_pair(lang, "Khôi phục", "Restore"),
                                        p,
                                    )
                                    .h(px(26.0))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let cmd = if active_layer == 1 {
                                                DeviceCommand::KbSetFnKeyBinding {
                                                    device_id: did_i.clone(),
                                                    matrix_index: slot,
                                                    entry: def,
                                                }
                                            } else {
                                                DeviceCommand::KbSetKeyBinding {
                                                    device_id: did_i.clone(),
                                                    matrix_index: slot,
                                                    entry: def,
                                                }
                                            };
                                            this.send(cmd, cx);
                                        },
                                    )),
                                )
                        }),
                )
                .into_any_element()
        };

        self.modal_shell(
            440.0,
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(self.modal_head(
                    tr_pair(lang, "Phím đã tắt / đã đổi", "Disabled / remapped keys"),
                    p,
                    cx,
                ))
                .child(s_label(
                    if active_layer == 1 {
                        tr_pair(lang, "Lớp Fn", "Fn layer")
                    } else {
                        tr_pair(lang, "Lớp chính (L0)", "Main layer (L0)")
                    },
                    12.0,
                    p.sub,
                ))
                .child(list_body)
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(if !all_restore.is_empty() {
                            s_btn_danger(
                                "v2-restore-all",
                                tr_pair(lang, "Khôi phục tất cả", "Restore all"),
                                p,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                for &(slot, _, _, def) in &all_restore {
                                    let cmd = if active_layer == 1 {
                                        DeviceCommand::KbSetFnKeyBinding {
                                            device_id: did.clone(),
                                            matrix_index: slot,
                                            entry: def,
                                        }
                                    } else {
                                        DeviceCommand::KbSetKeyBinding {
                                            device_id: did.clone(),
                                            matrix_index: slot,
                                            entry: def,
                                        }
                                    };
                                    this.send(cmd, cx);
                                }
                                this.studio_toast("Đã khôi phục tất cả phím", cx);
                            }))
                            .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(
                            s_btn_primary("v2-dis-close", tr_pair(lang, "Đóng", "Close"), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.studio.dialog = StudioDialog::None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
            p,
            cx,
        )
    }
}
