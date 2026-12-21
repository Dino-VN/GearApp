//! Right contextual inspector shell: tool heading, profile switcher / details CTA,
//! animated reveal scroll container, and static `StudioTool` dispatch to mouse & keyboard panels.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};

use crate::app::GearAppView;
use crate::device::{DeviceCommand, DeviceState};
use crate::ui::kit::{
    Reveal, StudioPalette, compact_segment, compact_track, reveal, s_btn, s_label, s_scrollbar,
    tr_pair,
};
use crate::ui::state::{StudioDialog, StudioTool, TourTarget};

impl GearAppView {
    pub(super) fn v2_right_inspector(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        wide: bool,
        ins_w: f32,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_mouse = !dev.is_keyboard();
        let hide_profiles = dev
            .keyboard
            .as_ref()
            .is_some_and(|kb| !kb.supports_profiles());
        let pad_x = if wide { 32.0 } else { 22.0 };

        let right_ctrl: AnyElement = if hide_profiles {
            s_btn("v2-ins-info", tr_pair(lang, "Thông tin", "Details"), p)
                .h(px(30.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.studio.dialog = StudioDialog::Info;
                    cx.notify();
                }))
                .into_any_element()
        } else {
            let cur_profile = dev
                .keyboard
                .as_ref()
                .map(|k| k.profile_index)
                .unwrap_or(dev.settings.profile_index);
            let profile_count = if dev.is_keyboard() {
                4u8
            } else {
                dev.mouse_profile_count()
            };
            let track_w = match profile_count {
                0..=3 => 104.0,
                4 => 130.0,
                _ => 158.0,
            };
            let profile_btns: Vec<_> = (0u8..profile_count)
                .map(|idx| {
                    let active = cur_profile == idx;
                    let did = dev.id.clone();
                    compact_segment(
                        ("v2-prof-btn", idx as usize),
                        format!("P{}", idx + 1),
                        active,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if active {
                            return;
                        }
                        this.studio.changing_adv_kind = false;
                        this.studio.switch_lab.reset_reading();
                        this.studio.kb_preset_idx = None;
                        this.studio.color_picker_stage = None;
                        this.send(
                            DeviceCommand::SetProfile {
                                device_id: did.clone(),
                                profile: idx,
                            },
                            cx,
                        );
                    }))
                })
                .collect();
            compact_track(p, profile_btns)
                .w(px(track_w))
                .into_any_element()
        };

        let body: AnyElement = if let Some(kb) = &dev.keyboard {
            match self.studio.tool {
                StudioTool::Key => self.v2_kb_hall_inspector(dev, kb, p, lang, cx),
                StudioTool::Extra => self.v2_kb_advanced_inspector(dev, kb, p, lang, cx),
                StudioTool::Map => self.v2_kb_keymap_inspector(dev, kb, p, lang, cx),
                StudioTool::Light => self.v2_kb_lighting_inspector(dev, kb, p, lang, cx),
                StudioTool::Perf => self.v2_kb_perf_inspector(dev, kb, p, lang, cx),
                _ => self.v2_kb_lighting_inspector(dev, kb, p, lang, cx),
            }
        } else {
            match self.studio.tool {
                StudioTool::Dpi => self.v2_mouse_dpi_inspector(wide, dev, p, lang, cx),
                StudioTool::Perf => self.v2_mouse_perf_inspector(dev, p, lang, cx),
                StudioTool::Map => self.v2_mouse_map_inspector(dev, p, lang, cx),
                StudioTool::Test => self.v2_mouse_test_inspector(dev, p, lang, cx),
                _ => self.v2_mouse_dpi_inspector(wide, dev, p, lang, cx),
            }
        };

        div()
            .w(px(ins_w))
            .children(self.studio.marker(TourTarget::Inspector))
            .flex_none()
            .h_full()
            .bg(p.paper)
            .border_l_1()
            .border_color(p.edge)
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .h(px(if wide { 83.0 } else { 64.0 }))
                    .flex_none()
                    .px(px(pad_x))
                    .border_b_1()
                    .border_color(p.edge)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        s_label(
                            self.studio.tool.heading(is_mouse, lang),
                            if wide { 22.0 } else { 19.0 },
                            p.ink,
                        )
                        .font_weight(FontWeight(650.0))
                        .truncate(),
                    )
                    .child(right_ctrl),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .child(reveal(
                        ("inspector-enter", self.studio.tool as usize),
                        Reveal::new(0, 210).offset(9., 0.),
                        div()
                            .id("v2-inspector-scroll")
                            .track_scroll(&self.studio.inspector_scroll)
                            .size_full()
                            .overflow_y_scroll()
                            .px(px(pad_x))
                            .pb(px(20.0))
                            .flex()
                            .flex_col()
                            .child(body),
                    ))
                    .child(s_scrollbar(self.studio.inspector_scroll.clone(), p)),
            )
            .into_any_element()
    }
}
