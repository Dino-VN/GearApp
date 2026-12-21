//! Keyboard Keymap inspector (`Gán phím` / `Keymap`):
//! Main/Fn layer switcher, disabled/remapped keys overview button, modifier combo toggles,
//! and categorized target key grid.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::GearAppView;
use crate::device::layout::{default_slot_entry, layout_slots};
use crate::device::{DeviceCommand, DeviceState, KeyboardProtocol, KeyboardState};
use crate::ui::kit::{
    StudioPalette, kb_section, s_btn, s_btn_danger, s_chip, s_label, s_notice, s_option,
    s_seg_item, s_seg_track, scope_pill, tr_pair,
};
use crate::ui::state::{HelpTopic, StudioDialog};

use super::layout::{fn_builtin_options, is_builtin_fn_entry, keymap_entry_label, remap_options};
use super::{kb_heading_with_help, kb_slot_label};

impl GearAppView {
    // ── Inspector 3: Keymap (`Gán phím`) ─────────────────────────────────────

    pub(crate) fn v2_kb_keymap_inspector(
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

        let default_for_layer = |slot: u8| {
            if active_layer == 1 {
                [0u8; 4]
            } else {
                default_slot_entry(kb, slot)
            }
        };
        let mut changed_count = layout_slots(kb)
            .into_iter()
            .filter(|&slot| {
                let def = default_for_layer(slot);
                let cur = layer_map.get(slot as usize).copied().unwrap_or(def);
                cur != def
            })
            .count();
        if kb.proto == KeyboardProtocol::AulaF75 {
            let def = default_for_layer(84);
            let cur = layer_map.get(84).copied().unwrap_or(def);
            if cur != def {
                changed_count += 1;
            }
        }

        let mut layer_children: Vec<AnyElement> = Vec::new();
        if kb.supports_fn_layer {
            layer_children.push(
                s_seg_track(
                    p,
                    vec![
                        s_seg_item(
                            "v2-layer-0",
                            tr_pair(lang, "Lớp chính (L0)", "Main layer (L0)"),
                            active_layer == 0,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.kb_layer = 0;
                            cx.notify();
                        })),
                        s_seg_item(
                            "v2-layer-1",
                            tr_pair(lang, "Lớp Fn", "Fn layer"),
                            active_layer == 1,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.kb_layer = 1;
                            cx.notify();
                        })),
                    ],
                )
                .into_any_element(),
            );
        }
        layer_children.push(
            s_btn(
                "v2-open-disabled-keys",
                if lang.eq_ignore_ascii_case("en") {
                    format!("Disabled / remapped keys ({})", changed_count)
                } else {
                    format!("Phím đã tắt / đã đổi ({})", changed_count)
                },
                p,
            )
            .w_full()
            .on_click(cx.listener(|this, _, _, cx| {
                this.studio.dialog = StudioDialog::DisabledKeys;
                cx.notify();
            }))
            .into_any_element(),
        );

        let layer_sec = kb_section(
            kb_heading_with_help(
                "v2-help-layer",
                tr_pair(lang, "Lớp phím", "Key layers"),
                HelpTopic::Layer,
                None,
                p,
                cx,
            ),
            layer_children,
            p,
        );

        if self.kb_selection.is_empty() {
            return div()
                .w_full()
                .flex()
                .flex_col()
                .child(layer_sec)
                .child(div().py(px(16.0)).child(s_notice(
                    tr_pair(
                        lang,
                        "Chọn một hoặc nhiều phím trên sơ đồ bên trái để gán lại chức năng.",
                        "Select one or more keys on the board to remap them.",
                    ),
                    p,
                )))
                .into_any_element();
        }

        let first = self.kb_selection[0];
        let def_first = default_for_layer(first);
        let cur_entry = layer_map.get(first as usize).copied().unwrap_or(def_first);
        let cur_lbl = if active_layer == 1 {
            if cur_entry == [0; 4] {
                tr_pair(lang, "Mặc định / Trống", "Default / Empty").to_string()
            } else {
                keymap_entry_label(cur_entry, tr_pair(lang, "Trống", "Empty"))
            }
        } else if cur_entry == [0; 4] {
            tr_pair(lang, "Vô hiệu hóa", "Disabled").to_string()
        } else if cur_entry == def_first {
            format!(
                "{} ({})",
                kb_slot_label(kb, first),
                tr_pair(lang, "Mặc định", "Default")
            )
        } else {
            keymap_entry_label(cur_entry, tr_pair(lang, "Vô hiệu hóa", "Disabled"))
        };

        let sel_title = if self.kb_selection.len() == 1 {
            kb_slot_label(kb, first)
        } else if lang.eq_ignore_ascii_case("en") {
            format!("{} keys selected", self.kb_selection.len())
        } else {
            format!("{} phím đang chọn", self.kb_selection.len())
        };

        let did = dev.id.clone();
        let slots_disable = self.kb_selection.clone();
        let mod_defs: [(u8, &str); 4] = [
            (0x01, "Ctrl"),
            (0x02, "Shift"),
            (0x04, "Alt"),
            (0x08, "Win"),
        ];

        let fn_opts = fn_builtin_options(kb.proto);
        let mut cat_defs: Vec<(usize, &str)> =
            if kb.has_hall_effect || kb.proto.is_sinowealth_bidir() || kb.proto.is_zuoya() {
                vec![
                    (0, tr_pair(lang, "Chữ & Số", "Alnum")),
                    (1, tr_pair(lang, "Điều hướng", "Nav & Edit")),
                    (2, "F1–F12"),
                    (3, tr_pair(lang, "Media & Hệ thống", "Media & Sys")),
                    (4, tr_pair(lang, "Chuột", "Mouse")),
                ]
            } else {
                vec![
                    (0, tr_pair(lang, "Chữ & Số", "Alnum")),
                    (1, tr_pair(lang, "Điều hướng", "Nav & Edit")),
                    (2, "F1–F12"),
                    (3, tr_pair(lang, "Media & Hệ thống", "Media & Sys")),
                ]
            };
        if !fn_opts.is_empty() {
            cat_defs.push((5, tr_pair(lang, "Chức năng Fn", "Fn Functions")));
        }
        let active_cat = if cat_defs.iter().any(|(c, _)| *c == self.kb_remap_category) {
            self.kb_remap_category
        } else {
            0
        };
        let opts = if active_cat == 5 {
            fn_opts
        } else {
            remap_options(active_cat)
        };
        let cols = if active_cat == 0 { 6 } else { 2 };

        let is_builtin_fn = active_layer == 1 && is_builtin_fn_entry(cur_entry);
        let mut assign_items: Vec<AnyElement> = Vec::new();
        if is_builtin_fn {
            let note = if lang.eq_ignore_ascii_case("en") {
                format!(
                    "Built-in firmware Fn shortcut ({cur_lbl}) — can be reassigned anytime under \"Fn Functions\"."
                )
            } else {
                format!(
                    "Phím tắt Fn tích hợp firmware ({cur_lbl}) — có thể gán lại bất kỳ lúc nào trong mục «Chức năng Fn»."
                )
            };
            assign_items.push(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(8.0))
                    .bg(p.soft)
                    .border_1()
                    .border_color(p.edge)
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .flex_none()
                            .rounded_full()
                            .bg(p.charge),
                    )
                    .child(s_label(note, 11.5, p.sub))
                    .into_any_element(),
            );
        }
        assign_items.extend([
            s_btn_danger(
                "v2-km-disable",
                if active_layer == 1 {
                    tr_pair(lang, "Xóa gán lớp Fn", "Clear Fn binding")
                } else {
                    tr_pair(lang, "Vô hiệu hóa phím", "Disable key")
                },
                p,
            )
            .w_full()
            .on_click(cx.listener(move |this, _, _, cx| {
                for &s in &slots_disable {
                    let cmd = if active_layer == 1 {
                        DeviceCommand::KbSetFnKeyBinding {
                            device_id: did.clone(),
                            matrix_index: s,
                            entry: [0; 4],
                        }
                    } else {
                        DeviceCommand::KbSetKeyBinding {
                            device_id: did.clone(),
                            matrix_index: s,
                            entry: [0; 4],
                        }
                    };
                    this.send(cmd, cx);
                }
                this.studio_toast(
                    if active_layer == 1 {
                        "Đã xóa gán lớp Fn"
                    } else {
                        "Đã vô hiệu hóa phím"
                    },
                    cx,
                );
            }))
            .into_any_element(),
            s_label(tr_pair(lang, "Tổ hợp phím", "Modifier combo"), 12.5, p.ink)
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
            div()
                .w_full()
                .flex()
                .gap(px(5.0))
                .children(mod_defs.into_iter().map(|(bit, lbl)| {
                    let on = (self.kb_combo_mods & bit) != 0;
                    s_option(("v2-km-mod", bit as usize), lbl, on, p)
                        .flex_1()
                        .h(px(28.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.kb_combo_mods ^= bit;
                            cx.notify();
                        }))
                }))
                .into_any_element(),
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(5.0))
                .children(cat_defs.into_iter().map(|(cid, lbl)| {
                    s_chip(("v2-km-cat", cid), lbl, active_cat == cid, p).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.kb_remap_category = cid;
                            cx.notify();
                        },
                    ))
                }))
                .into_any_element(),
            div()
                .w_full()
                .grid()
                .grid_cols(cols)
                .gap(px(5.0))
                .children(opts.into_iter().enumerate().map(|(i, (lbl, base_entry))| {
                    let mut entry = base_entry;
                    if entry[0] == 0 && entry[1] == 0 && self.kb_combo_mods != 0 {
                        entry[1] = self.kb_combo_mods;
                    }
                    let is_cur = cur_entry == entry;
                    let did_o = dev.id.clone();
                    let slots = self.kb_selection.clone();
                    s_option(("v2-km-opt", active_cat * 128 + i), lbl, is_cur, p)
                        .h(px(30.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            for &s in &slots {
                                let cmd = if active_layer == 1 {
                                    DeviceCommand::KbSetFnKeyBinding {
                                        device_id: did_o.clone(),
                                        matrix_index: s,
                                        entry,
                                    }
                                } else {
                                    DeviceCommand::KbSetKeyBinding {
                                        device_id: did_o.clone(),
                                        matrix_index: s,
                                        entry,
                                    }
                                };
                                this.send(cmd, cx);
                            }
                            this.studio_toast("Đã cập nhật phím", cx);
                        }))
                }))
                .into_any_element(),
        ]);

        let assign_sec = kb_section(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(s_label(sel_title, 13.5, p.ink).font_weight(FontWeight::SEMIBOLD))
                .child(scope_pill(cur_lbl, p))
                .into_any_element(),
            assign_items,
            p,
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(layer_sec)
            .child(assign_sec)
            .into_any_element()
    }
}
