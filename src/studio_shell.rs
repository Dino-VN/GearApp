//! Unified Adaptive Pro-App Studio shell:
//! Header + Banner + 3-column Workspace (Left Device Rail | Center Stage | Right Inspector)
//! + Empty / Blocked states + Floating Toast.

use super::*;
use crate::device::KeyboardLayoutKind;
use crate::studio_state::TourTarget;
use crate::studio_state::{StudioDialog, StudioTool};
use crate::studio_theme::{
    Choice, StudioPalette, StudioStyle, card_shadow, choice_row, compact_segment, compact_track,
    s_btn, s_btn_primary, s_icon, s_icon_btn, s_label, s_scrollbar, s_vdivider,
    studio_stage_backdrop, subtle_shadow, tr_pair,
};

fn fmt_rate_short(hz: u32) -> String {
    if hz >= 1000 && hz.is_multiple_of(1000) {
        format!("{}K", hz / 1000)
    } else {
        hz.to_string()
    }
}

pub(super) fn device_live_summary(dev: &DeviceState, lang: &str) -> String {
    if let Some(kb) = &dev.keyboard {
        if kb.has_hall_effect {
            let pk = kb.primary_key();
            let ap = keyboard_ui::format_mm_compact(pk.actuation_um10);
            let rt = if kb.rapid_trigger_key_count() > 0 {
                " + RT"
            } else {
                ""
            };
            format!("{ap} mm{rt}  /  {} Hz", fmt_rate_short(kb.polling_rate_hz))
        } else if kb.rgb.mode == 14 && kb.supports_per_key_rgb {
            tr_pair(lang, "Đèn từng phím", "Per-key lighting").to_string()
        } else {
            i18n::tr(lang, keyboard_ui::rgb_mode_i18n_key_for(kb, kb.rgb.mode))
        }
    } else {
        format!(
            "{} DPI  /  {} Hz",
            fmt_num(dev.settings.active_dpi()),
            fmt_rate_short(dev.settings.polling_rate_hz)
        )
    }
}

fn device_rail_thumb(
    dev: &DeviceState,
    p: StudioPalette,
    selected_color: Option<&str>,
) -> AnyElement {
    use gpui::{Bounds, PathBuilder, Pixels, Window, canvas, point};

    if let Some(kb) = &dev.keyboard {
        let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
        let is_rk_rgb = is_rk && kb.supports_rgb_color;
        let is_fun60 = kb.layout == KeyboardLayoutKind::Layout60;
        let case_col = if is_fun60 {
            rgb(0x393f45)
        } else if is_rk {
            if is_rk_rgb {
                rgb(0x4d505b)
            } else {
                rgb(0x595e60)
            }
        } else {
            rgb(0x8e9f9b)
        };
        let is_akko = !is_fun60 && !is_rk;

        // Exact -9 deg rotated vector keyboard matching GPT's `thumb()` SVG (viewBox 0 0 60 50)
        div()
            .w(px(53.0))
            .h(px(46.0))
            .flex_none()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                        let bx = f32::from(bounds.origin.x);
                        let by = f32::from(bounds.origin.y);
                        let bw = f32::from(bounds.size.width).max(1.0);
                        let bh = f32::from(bounds.size.height).max(1.0);
                        let ang = -9.0_f32.to_radians();
                        let (sa, ca) = (ang.sin(), ang.cos());

                        let xform = |vx: f32, vy: f32| {
                            let dx = vx - 30.0;
                            let dy = vy - 25.0;
                            let rx = 30.0 + dx * ca - dy * sa;
                            let ry = 25.0 + dx * sa + dy * ca;
                            point(px(bx + rx / 60.0 * bw), px(by + ry / 50.0 * bh))
                        };

                        let fill_rot_rect =
                            |window: &mut Window, x: f32, y: f32, w: f32, h: f32, col: Rgba| {
                                let mut pb = PathBuilder::fill();
                                pb.move_to(xform(x, y));
                                pb.line_to(xform(x + w, y));
                                pb.line_to(xform(x + w, y + h));
                                pb.line_to(xform(x, y + h));
                                pb.close();
                                if let Ok(path) = pb.build() {
                                    window.paint_path(path, col);
                                }
                            };

                        // Chassis body (3, 13, 54, 24)
                        fill_rot_rect(window, 3.0, 13.0, 54.0, 24.0, case_col);

                        // 5 x 12 miniature keycaps
                        for k in 0..60usize {
                            let col_i = k % 12;
                            let row_i = k / 12;
                            let kx = 5.0 + col_i as f32 * 4.2;
                            let ky = 15.0 + row_i as f32 * 4.1;
                            let cap_col = if is_rk_rgb {
                                keyboard_ui::hsv(k as f32 / 72.0, 0.354, 0.936)
                            } else if is_fun60 {
                                if k % 11 == 0 {
                                    rgb(0xef8157)
                                } else {
                                    rgb(0xa5b5b2)
                                }
                            } else if is_akko && col_i == 0 {
                                rgb(0xf49a79)
                            } else {
                                rgb(0xeef1f0)
                            };
                            fill_rot_rect(window, kx, ky, 3.35, 3.0, cap_col);
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    } else {
        let disp = display_name(dev);
        let variants = mouse_images::color_variants(&disp);
        let swatch_hex = selected_color
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first())
            .map(|v| v.swatch)
            .unwrap_or(0x252b31);
        let shell_col = rgb(swatch_hex);
        let _ = p;

        // Exact +24 deg rotated vector mouse matching GPT's `thumb()` SVG (viewBox 0 0 60 50)
        div()
            .w(px(53.0))
            .h(px(46.0))
            .flex_none()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                        let bx = f32::from(bounds.origin.x);
                        let by = f32::from(bounds.origin.y);
                        let bw = f32::from(bounds.size.width).max(1.0);
                        let bh = f32::from(bounds.size.height).max(1.0);
                        let ang = 24.0_f32.to_radians();
                        let (sa, ca) = (ang.sin(), ang.cos());

                        let xform = |lx: f32, ly: f32| {
                            let rx = 30.0 + lx * ca - ly * sa;
                            let ry = 25.0 + lx * sa + ly * ca;
                            point(px(bx + rx / 60.0 * bw), px(by + ry / 50.0 * bh))
                        };

                        // Capsule points for mouse body: width 24 (-12..12), height 42 (-21..21), rx 12
                        let mut body_pts: Vec<(f32, f32)> = Vec::with_capacity(40);
                        let segs = 16usize;
                        // Top semicircle center (0, -9), radius 12, from PI to 2*PI
                        for i in 0..=segs {
                            let t = std::f32::consts::PI
                                + (i as f32 / segs as f32) * std::f32::consts::PI;
                            body_pts.push((12.0 * t.cos(), -9.0 + 12.0 * t.sin()));
                        }
                        // Bottom semicircle center (0, 9), radius 12, from 0 to PI
                        for i in 0..=segs {
                            let t = (i as f32 / segs as f32) * std::f32::consts::PI;
                            body_pts.push((12.0 * t.cos(), 9.0 + 12.0 * t.sin()));
                        }

                        let mut fill_pb = PathBuilder::fill();
                        let mut stroke_pb = PathBuilder::stroke(px(1.1));
                        for (idx, &(lx, ly)) in body_pts.iter().enumerate() {
                            let pt = xform(lx, ly);
                            if idx == 0 {
                                fill_pb.move_to(pt);
                                stroke_pb.move_to(pt);
                            } else {
                                fill_pb.line_to(pt);
                                stroke_pb.line_to(pt);
                            }
                        }
                        fill_pb.close();
                        stroke_pb.close();
                        if let Ok(path) = fill_pb.build() {
                            window.paint_path(path, shell_col);
                        }
                        if let Ok(path) = stroke_pb.build() {
                            window.paint_path(path, rgb(0x788584));
                        }

                        // Center split line (0, -21) -> (0, -4)
                        let mut split_pb = PathBuilder::stroke(px(0.95));
                        split_pb.move_to(xform(0.0, -21.0));
                        split_pb.line_to(xform(0.0, -4.0));
                        if let Ok(path) = split_pb.build() {
                            window.paint_path(path, rgb(0x87938f));
                        }

                        // Curved click seam (-12, -3) Q (0, -5) (12, -3)
                        let mut seam_pb = PathBuilder::stroke(px(0.95));
                        for i in 0..=10 {
                            let u = i as f32 / 10.0;
                            let inv = 1.0 - u;
                            let lx = inv * inv * (-12.0) + 2.0 * inv * u * 0.0 + u * u * 12.0;
                            let ly = inv * inv * (-3.0) + 2.0 * inv * u * (-5.0) + u * u * (-3.0);
                            if i == 0 {
                                seam_pb.move_to(xform(lx, ly));
                            } else {
                                seam_pb.line_to(xform(lx, ly));
                            }
                        }
                        if let Ok(path) = seam_pb.build() {
                            window.paint_path(path, rgb(0x87938f));
                        }

                        // Scroll wheel pill (-2..2, -16..-7)
                        let mut wheel_pb = PathBuilder::fill();
                        wheel_pb.move_to(xform(-1.9, -15.6));
                        wheel_pb.line_to(xform(1.9, -15.6));
                        wheel_pb.line_to(xform(1.9, -7.2));
                        wheel_pb.line_to(xform(-1.9, -7.2));
                        wheel_pb.close();
                        if let Ok(path) = wheel_pb.build() {
                            window.paint_path(path, rgb(0x6e7c77));
                        }

                        // Subtle rear logo mark (-3, 9) -> (3, 9) -> (-1, 15) -> (-5, 15)
                        let mut mark_pb = PathBuilder::fill();
                        mark_pb.move_to(xform(-3.0, 9.0));
                        mark_pb.line_to(xform(3.0, 9.0));
                        mark_pb.line_to(xform(-1.0, 15.0));
                        mark_pb.line_to(xform(-5.0, 15.0));
                        mark_pb.close();
                        if let Ok(path) = mark_pb.build() {
                            window.paint_path(path, rgb(0x93a39d));
                        }
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

impl GearAppView {
    pub(super) fn studio_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.studio.toast = Some((msg.into(), Instant::now()));
        cx.notify();
    }

    pub(super) fn studio_select_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.kb_rolls.reset();
        self.dpi_edit_text = None;
        self.dpi_edit_fresh = false;
        self.recording_key_slot = None;
        self.studio.changing_adv_kind = false;
        self.studio.saved_kb_group = None;
        self.studio.color_picker_stage = None;
        self.studio.switch_lab.reset();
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

    pub(super) fn studio_switch_tool(&mut self, next: StudioTool, cx: &mut Context<Self>) {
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
        self.studio.switch_lab.reset();
        cx.notify();
    }

    pub(super) fn open_help_explainer(
        &mut self,
        topic: crate::studio_state::HelpTopic,
        cx: &mut Context<Self>,
    ) {
        self.studio.dialog = StudioDialog::Explainer(topic);
        cx.notify();
    }

    pub(super) fn close_studio_dialog(&mut self, cx: &mut Context<Self>) {
        self.studio.dialog = StudioDialog::None;
        self.recording_key_slot = None;
        self.pending_left_click_warn = None;
        cx.notify();
    }

    pub(super) fn render_studio_v2(
        &mut self,
        window: &mut Window,
        snap: &Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        studio_theme::begin_labels();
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
                self.studio.switch_lab.reset();
                self.kb_selection.clear();
            }
            // Tick switch simulator animation if active
            if let Some(kb) = &dev.keyboard
                && self.studio.tool == StudioTool::Key
                && self.studio.switch_lab.sim_started.is_some()
            {
                let focus_k = self
                    .kb_selection
                    .first()
                    .and_then(|&s| kb.keys.get(s as usize).copied())
                    .unwrap_or_else(|| kb.primary_key());
                let keep = self.studio.switch_lab.tick_simulation(focus_k);
                if keep {
                    window.request_animation_frame();
                }
            }
            // Request live frames while lighting preview is shown
            if let Some(kb) = &dev.keyboard
                && self.studio.tool == StudioTool::Light
                && kb.rgb.mode != 0
                && kb.rgb.brightness > 0
                && !motion_disabled()
                && matches!(self.studio.dialog, StudioDialog::None)
            {
                window.request_animation_frame();
            }
        } else {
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
            self.studio.switch_lab.reset();
            self.studio.switch_lab.sim_started = Some(Instant::now());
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

        // Toast overlay (custom toast OR hotplug toast)
        let toast_text = self
            .studio
            .toast
            .as_ref()
            .map(|(m, _)| m.clone())
            .or_else(|| snap.hotplug_toast.as_ref().map(|(m, _)| m.clone()));
        let toast_el = toast_text.map(|msg| {
            div()
                .absolute()
                .bottom(px(20.0))
                .left(gpui::relative(0.5))
                .ml(px(-140.0))
                .w(px(280.0))
                .px(px(16.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .bg(p.toast)
                .shadow(card_shadow(p))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    s_label(msg, 12.5, p.toast_ink)
                        .font_weight(FontWeight::MEDIUM)
                        .text_center(),
                )
                .into_any_element()
        });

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

    fn v2_header(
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
                .as_ref()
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
        let mk = |id: &'static str, area: WindowControlArea, glyph: &'static str, close: bool| {
            div()
                .id(id)
                .w(px(44.0))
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
                .child(glyph)
        };
        div()
            .h_full()
            .ml(px(6.0))
            .flex()
            .flex_none()
            .items_center()
            .child(mk("v2-win-min", WindowControlArea::Min, "—", false))
            .child(mk(
                "v2-win-max",
                WindowControlArea::Max,
                if maximized { "❐" } else { "□" },
                false,
            ))
            .child(mk("v2-win-close", WindowControlArea::Close, "✕", true))
    }

    fn v2_banner(
        &self,
        snap: &Snapshot,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some((msg, true)) = &snap.status_banner {
            return Some(
                div()
                    .w_full()
                    .px(px(18.0))
                    .py(px(7.0))
                    .bg(p.pale)
                    .border_b_1()
                    .border_color(p.active_edge)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(s_icon("icons/alert.svg", 15.0, p.deep))
                    .child(
                        s_label(msg.clone(), 12.5, p.deep)
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    )
                    .child(
                        s_icon_btn("v2-err-close", "icons/close.svg", p, 15.0)
                            .size(px(26.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core
                                    .update(cx, |core, cx| core.dismiss_status_banner(cx));
                            })),
                    )
                    .into_any_element(),
            );
        }
        if let UpdateStatus::Available(release) = &snap.update_status {
            let text = i18n::tr_fmt(
                lang,
                "settings.update_banner_available",
                &[("version", &release.version)],
            );
            return Some(
                div()
                    .w_full()
                    .px(px(18.0))
                    .py(px(6.0))
                    .bg(p.pale)
                    .border_b_1()
                    .border_color(p.active_edge)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        s_label(text, 12.5, p.deep)
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate(),
                    )
                    .child(
                        s_btn(
                            "v2-banner-view-update",
                            tr_pair(lang, "Xem cập nhật", "View update"),
                            p,
                        )
                        .h(px(26.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.studio.dialog = StudioDialog::Settings { tab: 2 };
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            );
        }
        None
    }

    fn v2_empty_or_blocked(
        &self,
        blocked: Option<&BlockedDevice>,
        scanning: bool,
        p: StudioPalette,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_blocked = blocked.is_some();
        let title = if let Some(b) = blocked {
            i18n::tr_fmt(
                lang,
                "devices.permission_title",
                &[("device", &b.product_name)],
            )
        } else if scanning {
            i18n::tr(lang, "devices.empty_scanning")
        } else {
            tr_pair(lang, "Chưa có thiết bị", "No connected devices").to_string()
        };
        let desc = if let Some(b) = blocked {
            if b.is_permission_error {
                i18n::tr(lang, "devices.permission_macos_hint")
            } else {
                i18n::tr(lang, "devices.permission_hid_blocked")
            }
        } else {
            tr_pair(
                lang,
                "Kết nối chuột hoặc bàn phím qua USB-C hoặc đầu thu không dây.",
                "Connect a mouse or keyboard via USB-C or wireless receiver.",
            )
            .to_string()
        };

        div()
            .relative()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .bg(p.stage_bg)
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(studio_stage_backdrop(p))
            .child(
                div()
                    .relative()
                    .max_w(px(460.0))
                    .children(self.studio.marker(TourTarget::Connect))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.0))
                    .child(s_icon(
                        if is_blocked {
                            "icons/gear.svg"
                        } else {
                            "icons/usb.svg"
                        },
                        44.0,
                        p.sub,
                    ))
                    .child(
                        s_label(title, 20.0, p.ink)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_center(),
                    )
                    .child(s_label(desc, 13.0, p.mut_text).text_center())
                    .child(
                        div()
                            .mt(px(4.0))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .when(is_blocked, |d| {
                                d.child(
                                    s_btn_primary(
                                        "v2-grant-perm",
                                        tr_pair(lang, "Mở Cài đặt quyền", "Open Permissions"),
                                        p,
                                    )
                                    .on_click(|_, _, _| request_hid_permission_macos()),
                                )
                            })
                            .child(
                                s_btn("v2-empty-rescan", tr_pair(lang, "Quét lại", "Rescan"), p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.rescan(cx);
                                        this.studio_toast("Đang quét thiết bị…", cx);
                                    })),
                            )
                            .child(
                                s_btn(
                                    "v2-empty-demo",
                                    tr_pair(lang, "Xem thử Demo", "Try Demo"),
                                    p,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.enter_demo(cx);
                                        this.studio_toast("Đã kết nối 6 thiết bị Demo", cx);
                                    },
                                )),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn v2_workspace(
        &self,
        window: &Window,
        snap: &Snapshot,
        dev: &DeviceState,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let rail_w = if wide { 285.0 } else { 78.0 };
        let ins_w = if wide { 470.0 } else { 350.0 };

        // 1. Left Device Rail
        let rail = self.v2_device_rail(snap, dev, rail_w, style, cx);

        // 2. Center Stage (Mouse 3D/2D or Keyboard + Switch Lab + Bottom Tools)
        let stage = self.v2_center_stage(window, snap, dev, rail_w + ins_w, style, cx);

        // 3. Right Contextual Inspector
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

    fn v2_device_rail(
        &self,
        snap: &Snapshot,
        active_dev: &DeviceState,
        rail_w: f32,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let items: Vec<AnyElement> = snap
            .devices
            .iter()
            .enumerate()
            .map(|(i, dev)| {
                let is_on = dev.id == active_dev.id;
                let dev_id = dev.id.clone();
                let color_id = snap.settings.mouse_colors.get(&dev.id).map(String::as_str);
                let thumb = device_rail_thumb(dev, p, color_id);

                div()
                    .id(("v2-rail-dev", i))
                    .relative()
                    .w_full()
                    .h(px(if wide { 86.0 } else { 63.0 }))
                    .flex_none()
                    .px(px(if wide { 10.0 } else { 0.0 }))
                    .rounded(px(12.0))
                    .cursor_pointer()
                    .bg(if is_on { p.surface } else { Rgba::default() })
                    .border_1()
                    .border_color(if is_on { p.accent } else { Rgba::default() })
                    .when(is_on, |d| d.shadow(subtle_shadow(p)))
                    .when(!is_on, move |d| d.hover(move |s| s.bg(p.hover)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(wide, |d| d.justify_start().gap(px(10.0)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.studio_select_device(dev_id.clone(), cx);
                    }))
                    .when(is_on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(if wide { -15.0 } else { -9.0 }))
                                .w(px(3.0))
                                .h(px(26.0))
                                .rounded_full()
                                .bg(p.accent),
                        )
                    })
                    .child(thumb)
                    .when(wide, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    s_label(display_name(dev), 14.0, p.ink)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate(),
                                )
                                .child(
                                    s_label(device_live_summary(dev, lang), 13.0, p.mut_text)
                                        .truncate(),
                                ),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        let scan_btn = div()
            .id("v2-rail-rescan")
            .w_full()
            .h(px(36.0))
            .px(px(10.0))
            .rounded(px(9.0))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .active(move |s| s.bg(p.pressed).opacity(0.84))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .when(wide, |d| d.justify_start().gap(px(8.0)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.studio.rescan = Some(Instant::now());
                this.rescan(cx);
                this.studio_toast("Đang quét lại thiết bị…", cx);
            }))
            .child(studio_theme::RefreshIcon {
                started: self.studio.rescan,
                size: 20.,
                color: p.sub,
            })
            .when(wide, |d| {
                d.child(
                    s_label(
                        tr_pair(lang, "Quét lại thiết bị", "Rescan devices"),
                        12.5,
                        p.sub,
                    )
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
                )
            });

        div()
            .w(px(rail_w))
            .children(self.studio.marker(TourTarget::Devices))
            .flex_none()
            .h_full()
            .bg(p.rail_bg)
            .border_r_1()
            .border_color(p.edge)
            .py(px(if wide { 27.0 } else { 16.0 }))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when(wide, |d| {
                d.child(
                    div().px(px(26.0)).pb(px(12.0)).child(
                        s_label(tr_pair(lang, "Thiết bị", "Devices"), 14.0, p.ink)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
                )
            })
            .child(
                div().relative().flex_1().min_h(px(0.0)).w_full().child(
                    div()
                        .id("v2-rail-scroll")
                        .track_scroll(&self.studio.rail_scroll)
                        .px(px(if wide { 14.0 } else { 8.0 }))
                        .size_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(if wide { 12.0 } else { 9.0 }))
                        .children(items),
                ),
            )
            .child(div().px(px(if wide { 14.0 } else { 8.0 })).child(scan_btn))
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
            .then(|| dev.remaining_battery_estimate())
            .flatten()
            .map(|r| format!("~{}", format_duration_compact(r.mid_hours(), lang)));
        let summary = device_live_summary(dev, lang);

        let pad = if wide { 42.0 } else { 26.0 };
        let status_size = if wide { 15.0 } else { 13.0 };
        let connection = match dev.connection {
            device::ConnectionKind::Wireless1K
            | device::ConnectionKind::Wireless2K
            | device::ConnectionKind::Wireless4K
            | device::ConnectionKind::Wireless8K
                if dev.online =>
            {
                format!(
                    "{} {}",
                    link_label(dev, lang),
                    fmt_rate_short(dev.connection.max_polling_rate())
                )
            }
            device::ConnectionKind::Bluetooth | device::ConnectionKind::NearLink if dev.online => {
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
                                studio_theme::icon_button("v2-dev-refresh", p)
                                    .child(studio_theme::RefreshIcon {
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

    fn v2_bottom_tools(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_mouse = !dev.is_keyboard();
        let tools = StudioTool::tools_for(dev);
        let btns: Vec<_> = tools
            .iter()
            .copied()
            .enumerate()
            .map(|(i, tool)| {
                let active = self.studio.tool == tool;
                let col = if active { p.deep } else { p.sub };
                let button = div()
                    .id(("v2-tool-btn", i))
                    .flex_1()
                    .min_w(px(if wide { 132.0 } else { 85.0 }))
                    .px(px(if wide { 15.0 } else { 8.0 }))
                    .h(px(if wide { 51.0 } else { 61.0 }))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .relative()
                    .flex()
                    .when(!wide, |d| d.flex_col())
                    .items_center()
                    .justify_center()
                    .gap(px(if wide { 7.0 } else { 5.0 }))
                    .child(s_icon(tool.icon(is_mouse), 21.0, col))
                    .child(
                        s_label(
                            tool.label(is_mouse, lang),
                            if wide { 15.0 } else { 12.5 },
                            col,
                        )
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .whitespace_nowrap(),
                    );
                Choice::new(button, active)
                    .on_click(cx.listener(move |this, _, _, cx| this.studio_switch_tool(tool, cx)))
            })
            .collect();

        div()
            .max_w_full()
            .flex_none()
            .p(px(if wide { 7.0 } else { 5.0 }))
            .rounded(px(14.0))
            .bg(p.surface)
            .border_1()
            .border_color(p.ctrl_edge)
            .shadow(subtle_shadow(p))
            .flex()
            .items_center()
            .gap(px(if wide { 4.0 } else { 2.0 }))
            .child(choice_row(p, btns, if wide { 4. } else { 2. }, true))
            .children(self.studio.marker(TourTarget::Tools))
            .into_any_element()
    }

    fn v2_center_stage(
        &self,
        window: &Window,
        snap: &Snapshot,
        dev: &DeviceState,
        side_width: f32,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let stage_width = f32::from(window.viewport_size().width) - side_width;
        let content: AnyElement = if let Some(kb) = &dev.keyboard {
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

    pub(super) fn polling_segments(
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

    fn v2_right_inspector(
        &self,
        dev: &DeviceState,
        p: StudioPalette,
        wide: bool,
        ins_w: f32,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_mouse = !dev.is_keyboard();
        let is_rk = dev
            .keyboard
            .as_ref()
            .is_some_and(|kb| kb.proto == KeyboardProtocol::RoyalKludge);
        let pad_x = if wide { 32.0 } else { 22.0 };

        let right_ctrl: AnyElement = if is_rk {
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
            let profile_btns: Vec<_> = (0u8..4)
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
                        this.studio.switch_lab.reset();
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
                .w(px(130.0))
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
