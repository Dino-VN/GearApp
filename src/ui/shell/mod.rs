//! Adaptive Pro-App Studio shell: root layout orchestration, workspace framing,
//! stage heading, shared polling-rate control, and view-level navigation actions.

pub mod chrome;
pub mod empty;
pub mod inspector;
pub mod rail;
pub mod toast;

use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};

use crate::app::{
    GearAppView, Snapshot, battery_text, display_name, format_duration_compact, link_label,
};
use crate::device::{ConnectionKind, DeviceCommand, DeviceState};
use crate::i18n;
use crate::providers::remaining_battery_estimate;
use crate::ui::keyboard::layout::format_mm_compact;
use crate::ui::keyboard::rgb_preview::rgb_mode_i18n_key_for;
use crate::ui::kit::{
    RefreshIcon, StudioPalette, StudioStyle, begin_labels, compact_segment, compact_track, fmt_num,
    icon_button, motion_disabled, s_icon, s_icon_btn, s_label, s_vdivider, studio_stage_backdrop,
    tr_pair,
};
use crate::ui::state::{HelpTopic, StudioDialog, StudioTool, TourTarget};

pub(crate) fn fmt_rate_short(hz: u32) -> String {
    if hz >= 1000 && hz.is_multiple_of(1000) {
        format!("{}K", hz / 1000)
    } else {
        hz.to_string()
    }
}

pub(crate) fn device_live_summary(dev: &DeviceState, lang: &str) -> String {
    if let Some(kb) = &dev.keyboard {
        if kb.has_hall_effect {
            let pk = kb.primary_key();
            let ap = format_mm_compact(pk.actuation_um10);
            let rt = if kb.rapid_trigger_key_count() > 0 {
                " + RT"
            } else {
                ""
            };
            format!("{ap} mm{rt}  /  {} Hz", fmt_rate_short(kb.polling_rate_hz))
        } else {
            let light_str = if kb.is_per_key_rgb_active() {
                tr_pair(lang, "Đèn từng phím", "Per-key lighting").to_string()
            } else {
                i18n::tr(lang, rgb_mode_i18n_key_for(kb, kb.rgb.mode))
            };
            if kb.proto.is_sinowealth_bidir() {
                format!("{light_str}  /  {} Hz", fmt_rate_short(kb.polling_rate_hz))
            } else {
                light_str
            }
        }
    } else {
        format!(
            "{} DPI  /  {} Hz",
            fmt_num(dev.settings.active_dpi()),
            fmt_rate_short(dev.settings.polling_rate_hz)
        )
    }
}

impl GearAppView {
    pub(crate) fn studio_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.studio.toast = Some((msg.into(), now));
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2650))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .studio
                    .toast
                    .as_ref()
                    .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(2600))
                {
                    this.studio.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn studio_select_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.kb_rolls.reset();
        self.dpi_edit_text = None;
        self.dpi_edit_fresh = false;
        self.recording_key_slot = None;
        self.studio.changing_adv_kind = false;
        self.studio.saved_kb_group = None;
        self.studio.color_picker_stage = None;
        self.stop_switch_lab_live(cx);
        self.kb_selection.clear();
        self.kb_layer = 0;
        self.kb_remap_category = 0;
        self.kb_combo_mods = 0;

        let sync_id = device_id.clone();
        self.core.update(cx, |core, cx| {
            core.selected_device_id = Some(device_id);
            core.refresh_tray_tooltip();
            if !core.demo_mode && !core.real_devices.is_empty() {
                core.worker
                    .send(DeviceCommand::SyncDeviceOnOpen { device_id: sync_id });
            }
            cx.notify();
        });
        if let Some(dev) = self.core.read(cx).selected_device().cloned() {
            self.studio.tool = StudioTool::default_for(&dev);
            self.studio.tool_synced_device = Some(dev.id);
        }
        self.studio.inspector_scroll.scroll_to_item(0);
        cx.notify();
    }

    pub(crate) fn studio_switch_tool(&mut self, next: StudioTool, cx: &mut Context<Self>) {
        if self.studio.tool == next {
            return;
        }
        self.studio.changing_adv_kind = false;
        self.recording_key_slot = None;
        self.dpi_edit_text = None;
        self.dpi_edit_fresh = false;
        self.studio.color_picker_stage = None;

        if next == StudioTool::Extra && self.studio.tool != StudioTool::Extra {
            if self.kb_selection.len() > 1 {
                self.studio.saved_kb_group = Some(self.kb_selection.clone());
                self.kb_selection.clear();
            } else {
                self.studio.saved_kb_group = None;
            }
        } else if self.studio.tool == StudioTool::Extra
            && next != StudioTool::Extra
            && let Some(saved) = self.studio.saved_kb_group.take()
        {
            self.kb_selection = saved;
        }

        self.kb_rolls.reset();
        self.dpi_roll.settle();
        self.studio.tool = next;
        self.stop_switch_lab_live(cx);
        cx.notify();
    }

    pub(crate) fn open_help_explainer(&mut self, topic: HelpTopic, cx: &mut Context<Self>) {
        self.studio.dialog = StudioDialog::Explainer(topic);
        cx.notify();
    }

    pub(crate) fn close_studio_dialog(&mut self, cx: &mut Context<Self>) {
        self.studio.dialog = StudioDialog::None;
        self.recording_key_slot = None;
        self.pending_left_click_warn = None;
        cx.notify();
    }

    pub(crate) fn render_studio_v2(
        &mut self,
        window: &mut Window,
        snap: &Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        begin_labels();
        let lang = &snap.settings.language;
        let (p, language_opacity) =
            self.studio
                .appearance
                .frame(snap.settings.dark_mode, lang, window, cx);
        let viewport = window.viewport_size();
        let vw = f32::from(viewport.width);
        // The expanded header and inspector need room for the full switch lab.
        let wide = vw >= 1360.0
            && (matches!(self.studio.dialog, StudioDialog::Settings { .. })
                || f32::from(viewport.height) >= 800.0);

        // Auto-expire lightweight toast after 2.6s
        if let Some((_, at)) = &self.studio.toast
            && at.elapsed() >= Duration::from_millis(2600)
        {
            self.studio.toast = None;
        }

        // Sync active device tool when switching / plugging / unplugging devices.
        if let Some(dev) = &snap.selected {
            let needs_sync = self.studio.tool_synced_device.as_deref() != Some(dev.id.as_str())
                || !self.studio.tool.valid_for(dev);
            if needs_sync {
                self.kb_rolls.reset();
                self.studio.tool = StudioTool::default_for(dev);
                self.studio.tool_synced_device = Some(dev.id.clone());
                self.stop_switch_lab_live(cx);
                self.kb_selection.clear();
            }
            if let Some(kb) = &dev.keyboard
                && matches!(self.studio.tool, StudioTool::Key | StudioTool::Extra)
            {
                let focus_k = self
                    .kb_selection
                    .first()
                    .and_then(|&s| kb.keys.get(s as usize).copied())
                    .unwrap_or_else(|| kb.primary_key());
                let max_travel = crate::switch_lab::SwitchLab::max_travel_mm(kb);
                // Ingest real-time 0x1B analog travel samples while live mode is active
                if self.studio.switch_lab.is_live() {
                    self.studio.switch_lab.sync_hardware_stream(
                        &dev.id,
                        snap.live_travel_sensor_attached,
                        snap.live_travel_sample.as_ref(),
                        focus_k,
                        max_travel,
                    );
                }
                // Tick switch simulator animation if active
                if self.studio.switch_lab.is_simulating() {
                    let keep = self.studio.switch_lab.tick_simulation(focus_k, max_travel);
                    if keep {
                        window.request_animation_frame();
                    }
                }
            }
            // Drive animated keyboard RGB previews at a smooth 30 FPS (instead of 120 FPS
            // full-tree relayouts), and never animate static, per-key, off, occluded, or
            // modal-covered states.
            if let Some(kb) = &dev.keyboard
                && self.studio.tool == StudioTool::Light
                && kb.rgb.mode != 0
                && kb.rgb.mode != kb.static_rgb_mode()
                && !kb.is_per_key_rgb_active()
                && kb.rgb.brightness > 0
                && !motion_disabled()
                && matches!(self.studio.dialog, StudioDialog::None)
                && window.is_window_active()
                && !self.studio.rgb_timer_pending
            {
                self.studio.rgb_timer_pending = true;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(33))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.studio.rgb_timer_pending = false;
                        cx.notify();
                    });
                })
                .detach();
            }
        } else {
            self.release_cached_3d(window);
            self.stop_switch_lab_live(cx);
            self.studio.tool_synced_device = None;
        }

        // Sync DPI odometer roll state
        if let Some(dev) = &snap.selected {
            let stage_dpis: Vec<u32> = dev.settings.dpi_stages.iter().map(|st| st.x).collect();
            self.dpi_roll.sync(
                &dev.id,
                dev.settings.active_dpi(),
                &stage_dpis,
                dev.settings.lod_tenths_mm(dev.sensor),
            );
            if self.studio.v2_dpi_dragging && self.studio.slider_moved {
                self.dpi_roll.settle();
            }
        }

        let settings_tab = match self.studio.dialog {
            StudioDialog::Settings { tab } => Some(tab),
            _ => None,
        };

        self.studio.tour_bounds.set(None);
        let previous_target = self.studio.tour_target;
        self.studio.tour_target = match self.studio.dialog {
            StudioDialog::Walkthrough { step } => {
                self.studio
                    .tour_scroll
                    .get_or_insert_with(|| self.studio.inspector_scroll.offset());
                Some(self.tour_step(snap, step, lang).0)
            }
            StudioDialog::HelpMenu => Some(TourTarget::Help),
            _ => None,
        };
        if previous_target != self.studio.tour_target
            && self.studio.tour_target == Some(TourTarget::Lab)
            && !motion_disabled()
        {
            self.studio.switch_lab.start_simulation();
            window.request_animation_frame();
        }
        if !matches!(self.studio.dialog, StudioDialog::Walkthrough { .. })
            && let Some(offset) = self.studio.tour_scroll.take()
        {
            self.studio.inspector_scroll.set_offset(offset);
        }

        let header = self.v2_header(window, snap, settings_tab.is_some(), p, lang, cx);
        let banner = if settings_tab.is_some() {
            None
        } else {
            self.v2_banner(snap, p, lang, cx)
        };

        let main_body: AnyElement = if let Some(tab) = settings_tab {
            self.v2_settings_page(snap, tab, p, wide, lang, cx)
        } else if let Some(dev) = &snap.selected {
            self.v2_workspace(window, snap, dev, StudioStyle { p, wide, lang }, cx)
        } else if let Some(blocked) = snap.blocked.first() {
            self.v2_empty_or_blocked(Some(blocked), false, p, lang, cx)
        } else {
            self.v2_empty_or_blocked(None, snap.scanning && !snap.in_demo(), p, lang, cx)
        };

        let toast_el = self.v2_toast(snap, p);
        let modal_el = self.v2_modal_overlay(window, snap, p, wide, lang, cx);

        div()
            .relative()
            .size_full()
            .bg(p.paper)
            .flex()
            .flex_col()
            .opacity(language_opacity)
            .child(header)
            .children(banner)
            .child(main_body)
            .children(toast_el)
            .children(modal_el)
            .into_any_element()
    }

    fn v2_workspace(
        &self,
        window: &mut Window,
        snap: &Snapshot,
        dev: &DeviceState,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let rail_w = if wide { 285.0 } else { 78.0 };
        let ins_w = if wide { 470.0 } else { 350.0 };

        let rail = self.v2_device_rail(snap, dev, rail_w, style, cx);
        let stage = self.v2_center_stage(window, snap, dev, rail_w + ins_w, style, cx);
        let inspector = self.v2_right_inspector(dev, p, wide, ins_w, lang, cx);

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .items_stretch()
            .child(rail)
            .child(stage)
            .child(inspector)
            .into_any_element()
    }

    fn v2_stage_heading(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dev_id = dev.id.clone();
        let show_bat = dev.online && (!dev.is_keyboard() || dev.battery.is_some());
        let rem_str = (!dev.connection.is_wired() && !dev.charging)
            .then(|| remaining_battery_estimate(dev))
            .flatten()
            .map(|r| format!("~{}", format_duration_compact(r.mid_hours(), lang)));
        let summary = device_live_summary(dev, lang);

        let pad = if wide { 42.0 } else { 26.0 };
        let status_size = if wide { 15.0 } else { 13.0 };
        let connection = match dev.connection {
            ConnectionKind::Wireless1K
            | ConnectionKind::Wireless2K
            | ConnectionKind::Wireless4K
            | ConnectionKind::Wireless8K
                if dev.online =>
            {
                format!(
                    "{} {}",
                    link_label(dev, lang),
                    fmt_rate_short(dev.connection.max_polling_rate())
                )
            }
            ConnectionKind::Bluetooth | ConnectionKind::NearLink if dev.online => {
                dev.connection.short_label().to_string()
            }
            _ => link_label(dev, lang),
        };

        div()
            .relative()
            .w_full()
            .flex_none()
            .px(px(pad))
            .pt(px(if wide { pad } else { 23.0 }))
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        s_label(display_name(dev), if wide { 34.0 } else { 25.0 }, p.ink)
                            .font_weight(FontWeight(680.0))
                            .line_height(px(if wide { 41.0 } else { 30.0 }))
                            .truncate(),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                s_icon_btn("v2-dev-info", "icons/info.svg", p, 19.0).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.studio.dialog = StudioDialog::Info;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                icon_button("v2-dev-refresh", p)
                                    .child(RefreshIcon {
                                        started: self.studio.device_refresh,
                                        size: 19.,
                                        color: p.sub,
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.studio.device_refresh = Some(Instant::now());
                                        this.send(
                                            DeviceCommand::RefreshDevice {
                                                device_id: dev_id.clone(),
                                            },
                                            cx,
                                        );
                                        this.studio_toast("Đã làm mới dữ liệu thiết bị", cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(s_icon(
                                if dev.connection.is_wired() {
                                    "icons/studio-usb.svg"
                                } else {
                                    "icons/radio.svg"
                                },
                                16.0,
                                p.sub,
                            ))
                            .child(s_label(connection, status_size, p.sub)),
                    )
                    .when(show_bat, |d| {
                        let bat_col = if dev.charging { p.charge } else { p.sub };
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .child(s_icon(
                                    if dev.charging {
                                        "icons/bolt.svg"
                                    } else {
                                        "icons/battery.svg"
                                    },
                                    19.0,
                                    p.charge,
                                ))
                                .child(
                                    s_label(
                                        if dev.charging {
                                            format!(
                                                "{} {}",
                                                battery_text(dev),
                                                tr_pair(lang, "Đang sạc", "Charging")
                                            )
                                        } else {
                                            battery_text(dev)
                                        },
                                        status_size,
                                        bat_col,
                                    )
                                    .font_weight(FontWeight::MEDIUM),
                                )
                                .when_some(rem_str, |d, r| {
                                    d.child(s_label(r, status_size, p.mut_text))
                                }),
                        )
                    })
                    .child(s_vdivider(p, 17.0).bg(p.tick))
                    .child(
                        s_label(summary, status_size, p.ink)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    ),
            )
            .into_any_element()
    }

    fn v2_center_stage(
        &self,
        window: &mut Window,
        snap: &Snapshot,
        dev: &DeviceState,
        side_width: f32,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let stage_width = f32::from(window.viewport_size().width) - side_width;
        let content: AnyElement = if let Some(kb) = &dev.keyboard {
            self.release_cached_3d(window);
            self.v2_keyboard_stage(window, dev, kb, stage_width, style, cx)
        } else {
            self.v2_mouse_stage(window, snap, dev, style, cx)
        };

        div()
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .bg(p.stage_bg)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(studio_stage_backdrop(p))
            .child(self.v2_stage_heading(dev, p, wide, lang, cx))
            .child(content)
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .pb(px(if wide { 28.0 } else { 17.0 }))
                    .flex()
                    .justify_center()
                    .child(self.v2_bottom_tools(dev, p, wide && stage_width >= 710.0, lang, cx)),
            )
            .into_any_element()
    }

    pub(crate) fn polling_segments(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (rates, current) = if let Some(kb) = &dev.keyboard {
            (kb.supported_polling_rates.as_slice(), kb.polling_rate_hz)
        } else {
            (dev.supported_polling_rates(), dev.settings.polling_rate_hz)
        };
        let items = rates
            .iter()
            .copied()
            .filter(|&hz| dev.is_keyboard() || hz <= dev.connection.max_polling_rate())
            .map(|hz| {
                let device_id = dev.id.clone();
                compact_segment(
                    ("v2-rate", hz as usize),
                    fmt_rate_short(hz),
                    hz == current,
                    p,
                )
                .when(hz != current, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetPollingRate {
                                device_id: device_id.clone(),
                                hz,
                            },
                            cx,
                        );
                    }))
                })
            })
            .collect();
        compact_track(p, items).into_any_element()
    }
}
