//! Royal Kludge RK84 UI helpers (per-key LED toggle/presets + backlight sleep timer).
//!
//! Kept in a dedicated module so `keyboard_studio.rs` stays focused on shared
//! layout and Hall Effect controls.

use super::*;
use crate::keyboard_ui as kui;
use gpui::ElementId;

pub(super) fn rk_sleep_label(code: u8, lang: &str) -> String {
    match code {
        1 => "5m".into(),
        2 => "10m".into(),
        3 => "20m".into(),
        4 => "30m".into(),
        _ => i18n::tr(lang, "perf.smart_sleep.off"),
    }
}

fn rk_chip(id: impl Into<ElementId>, text: impl Into<SharedString>, active: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(24.0))
        .px(px(9.0))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(6.5))
        .cursor_pointer()
        .bg(if active { ACCENT.alpha(0.18) } else { WELL })
        .border_1()
        .border_color(if active { ACCENT.alpha(0.62) } else { HAIRLINE })
        .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
        .child(
            label(text, 11.5, if active { TEXT } else { TEXT_2 })
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
        )
}

fn rk_pill(text: impl Into<SharedString>, tint: Rgba) -> Div {
    div()
        .flex_none()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(6.0))
        .bg(tint.alpha(0.12))
        .border_1()
        .border_color(tint.alpha(0.32))
        .child(
            label(text, 12.0, kui::lighten(tint, 0.35))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap(),
        )
}

impl GearAppView {
    pub(super) fn kb_toggle_per_key(&mut self, slot: u8, cx: &mut Context<Self>) {
        let Some((id, kb)) = ({
            let core = self.core.read(cx);
            core.selected_device()
                .and_then(|d| d.keyboard.clone().map(|k| (d.id.clone(), k)))
        }) else {
            return;
        };
        let cur = kb.per_key_rgb.get(slot as usize).copied().unwrap_or((0, 0, 0));
        let next = if kb.supports_rgb_color {
            let paint = kb.rgb.color;
            if cur == paint { (0, 0, 0) } else { paint }
        } else if cur == (0, 0, 0) {
            (0xFF, 0xFF, 0xFF)
        } else {
            (0, 0, 0)
        };
        self.send(
            DeviceCommand::KbSetPerKeyRgb {
                device_id: id,
                colors: vec![(slot, next)],
            },
            cx,
        );
    }

    pub(super) fn kb_set_per_key_preset(&mut self, mode: u8, cx: &mut Context<Self>) {
        let Some((id, kb)) = ({
            let core = self.core.read(cx);
            core.selected_device()
                .and_then(|d| d.keyboard.clone().map(|k| (d.id.clone(), k)))
        }) else {
            return;
        };
        let all = kui::layout_slots(&kb);
        let wasd = kui::slots_for_hid(&kb, &[26, 4, 22, 7]);
        let on_col = if kb.supports_rgb_color {
            kb.rgb.color
        } else {
            (0xFF, 0xFF, 0xFF)
        };
        let colors: Vec<(u8, (u8, u8, u8))> = all
            .into_iter()
            .map(|s| {
                let col = match mode {
                    0 => on_col,
                    1 => (0, 0, 0),
                    _ => {
                        if wasd.contains(&s) {
                            on_col
                        } else {
                            (0, 0, 0)
                        }
                    }
                };
                (s, col)
            })
            .collect();
        self.send(
            DeviceCommand::KbSetPerKeyRgb {
                device_id: id,
                colors,
            },
            cx,
        );
    }

    pub(super) fn kb_rk_sleep_and_per_key(
        &self,
        kb: &KeyboardState,
        compact: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let cur = kb.rk_sleep_code.unwrap_or(1).clamp(1, 5);
        let sleep_opts: [(u8, String); 5] = [
            (1, "5m".into()),
            (2, "10m".into()),
            (3, "20m".into()),
            (4, "30m".into()),
            (5, i18n::tr(lang, "perf.smart_sleep.off")),
        ];
        let pills: Vec<AnyElement> = sleep_opts
            .iter()
            .enumerate()
            .map(|(i, (code, txt))| {
                let code = *code;
                segment(("kb-rk-sleep", i), txt.clone(), cur == code, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = {
                            let core = this.core.read(cx);
                            core.selected_device().map(|d| d.id.clone())
                        };
                        if let Some(device_id) = id {
                            this.send(
                                DeviceCommand::KbSetRkSleep {
                                    device_id,
                                    sleep_code: code,
                                },
                                cx,
                            );
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        let sleep_block = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(section_heading(i18n::tr(lang, "kb.rk_sleep_title")).truncate())
                    .child(rk_pill(rk_sleep_label(cur, lang), POSITIVE)),
            )
            .child(segmented_spring("spring-kb-rk-sleep", Some((cur - 1) as usize), 5, pills).w_full())
            .when(!compact, |d| {
                d.child(label(i18n::tr(lang, "kb.rk_sleep_desc"), 11.0, TEXT_3))
            });

        let pk_active = kb.rgb.mode == 14 && kb.rgb.brightness > 0;
        let per_key_block = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(section_heading(i18n::tr(lang, "kb.rk_per_key_title")).truncate())
                    .child(rk_pill(
                        i18n::tr(
                            lang,
                            if pk_active {
                                "kb.rk_mode_custom"
                            } else {
                                "kb.rk_toggle_off"
                            },
                        ),
                        if pk_active { ACCENT } else { TEXT_3 },
                    )),
            )
            .child(label(i18n::tr(lang, "kb.rk_per_key_hint"), 11.0, TEXT_3))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(
                        rk_chip("kb-rk-pk-all", i18n::tr(lang, "kb.rk_per_key_all_on"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.kb_set_per_key_preset(0, cx))),
                    )
                    .child(
                        rk_chip("kb-rk-pk-wasd", i18n::tr(lang, "kb.rk_per_key_wasd"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.kb_set_per_key_preset(2, cx))),
                    )
                    .child(
                        rk_chip("kb-rk-pk-off", i18n::tr(lang, "kb.rk_per_key_all_off"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.kb_set_per_key_preset(1, cx))),
                    ),
            );

        if compact {
            div()
                .size_full()
                .flex()
                .gap(px(18.0))
                .child(div().flex_1().min_w(px(0.0)).child(sleep_block))
                .child(div().w(px(1.0)).flex_none().self_stretch().bg(HAIRLINE))
                .child(div().flex_1().min_w(px(0.0)).child(per_key_block))
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(sleep_block)
                .child(divider())
                .child(per_key_block)
        }
    }
}
