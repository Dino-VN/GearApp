//! Interactive Hall Effect switch cross-section simulator (`v2_switch_lab`)
//! with Akko press/lift rails, Rapid Trigger dynamic band, and live DKS/Mod-Tap/Toggle/SOCD output preview.

use gpui::{
    AnyElement, Bounds, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, Pixels, Window, canvas, div, point, prelude::*, px, rgb, size,
};

use crate::app::GearAppView;
use crate::device::layout::{cap_for_slot, default_slot_entry};
use crate::device::{DeviceState, KeyboardState};
use crate::switch_lab::SwitchLab;
use crate::ui::kit::{StudioPalette, s_btn, s_chip, s_icon, s_label, static_label, tr_pair};
use crate::ui::state::TourTarget;

use super::layout::keymap_entry_label;
use super::{kb_dks_config_for, kb_mm_f32, kb_mt_config_for, kb_slot_label};

impl GearAppView {
    pub(super) fn v2_switch_lab(
        &self,
        window: &Window,
        dev: &DeviceState,
        kb: &KeyboardState,
        p: StudioPalette,
        wide: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wired = dev.connection.is_wired();
        let focus_slot = self.kb_selection.first().copied();
        let focus_key = focus_slot
            .and_then(|s| kb.keys.get(s as usize).copied())
            .unwrap_or_else(|| kb.primary_key());
        let symbol = focus_slot
            .map(|s| kb_slot_label(kb, s))
            .unwrap_or_else(|| "↓".to_string());

        // Advance simulation timer if active
        if self.studio.switch_lab.is_simulating() {
            window.request_animation_frame();
        }

        let lab = self.studio.switch_lab.snapshot();
        let max_travel = SwitchLab::max_travel_mm(kb);
        let depth_mm = lab.depth_mm;
        let active = lab.active;
        let triggered = lab.triggered;
        let extreme = lab.extreme;
        let live_listening = lab.live_listening;
        let live_sensor_attached = lab.live_sensor_attached;
        let act_mm = (focus_key.actuation_um10 as f32 / 100.0).clamp(0.1, max_travel);
        let top_mm = (focus_key.top_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let bot_mm = (focus_key.bottom_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let rt_on = focus_key.rapid_trigger;
        let rt_up = (focus_key.rt_release_um10 as f32 / 100.0).clamp(0.01, max_travel);
        let rt_down = (focus_key.rt_press_um10 as f32 / 100.0).clamp(0.01, max_travel);
        // Akko's second rail is an independent lift distance measured upward
        // from the bottom. It comes from MAG_RELEASE and must never be derived
        // from RT_RELEASE.
        let lift_mm = (focus_key.release_um10 as f32 / 100.0).clamp(0.0, max_travel);
        let separate_release = focus_key.release_um10 != focus_key.actuation_um10;

        let depth_txt = kb_mm_f32(kb, depth_mm);
        let act_txt = kb_mm_f32(kb, act_mm);
        let lift_txt = kb_mm_f32(kb, lift_mm);
        let max_lbl = if (max_travel.round() - max_travel).abs() < 0.01 {
            format!("{} mm", max_travel.round() as i32)
        } else {
            format!("{max_travel:.1} mm")
        };
        let signal_txt = if lab.done_hint {
            tr_pair(
                lang,
                "Đã nhả phím. Thử đổi điểm nhận rồi bấm lại.",
                "Released. Change the trigger point and try again.",
            )
            .to_string()
        } else if !wired && !live_listening && depth_mm <= 0.005 {
            tr_pair(
                lang,
                "Thử hành trình theo từng mm cần kết nối USB-C có dây.",
                "Millimeter travel testing requires a wired USB-C connection.",
            )
            .to_string()
        } else if live_listening && depth_mm <= 0.005 {
            if live_sensor_attached {
                tr_pair(
                    lang,
                    "Cảm biến hành trình đang bật · Nhấn chậm phím bất kỳ để xem từng mm.",
                    "Analog travel sensor live · Press any key slowly to see real-time mm.",
                )
                .to_string()
            } else {
                tr_pair(
                    lang,
                    "Đang chờ phím thật… Nhấn một phím trên bàn phím để kiểm tra.",
                    "Waiting for a real key… Press a key on your keyboard to test it.",
                )
                .to_string()
            }
        } else if depth_mm <= 0.005 {
            if lang.eq_ignore_ascii_case("en") {
                format!("The key registers at {}. You can stop there.", act_txt)
            } else {
                format!(
                    "Nhấn sâu {} để máy nhận phím. Không cần nhấn hết hành trình.",
                    act_txt
                )
            }
        } else if active {
            if rt_on {
                let up_s = kb_mm_f32(kb, rt_up);
                if lang.eq_ignore_ascii_case("en") {
                    format!("Active. Lift {} from the deepest point to release.", up_s)
                } else {
                    format!("Đã nhận. Nhấc lên {} từ điểm sâu nhất để nhả.", up_s)
                }
            } else {
                tr_pair(
                    lang,
                    "Đã nhận. Nhấc lên trên vạch cam để nhả.",
                    "Active. Lift above the orange line to release.",
                )
                .to_string()
            }
        } else if triggered {
            let dn_s = kb_mm_f32(kb, rt_down);
            if lang.eq_ignore_ascii_case("en") {
                format!("Released. Press down {} to reactivate.", dn_s)
            } else {
                format!("Đã nhả. Nhấn xuống thêm {} để nhận lại.", dn_s)
            }
        } else if depth_mm < lab.prev_depth {
            tr_pair(lang, "Đã nhả phím.", "Released.").to_string()
        } else {
            tr_pair(
                lang,
                "Chưa nhận. Nhấn xuống qua vạch cam.",
                "Not active yet. Press down past the line.",
            )
            .to_string()
        };

        // Translate the current travel state into the configured behavior output.
        // This keeps the tester useful for Advanced modes as well as Hall Effect
        // actuation, so each DKS stage and each tap/hold result is visible.
        let entry_label = |entry: [u8; 4]| {
            if entry == [0; 4] {
                tr_pair(lang, "Trống", "Empty").to_string()
            } else {
                keymap_entry_label(entry, tr_pair(lang, "Trống", "Empty"))
            }
        };
        let mut output_steps: Vec<(String, bool)> = Vec::new();
        let output_title: String;
        let output_hint: String;
        if let Some(slot) = focus_slot {
            match focus_key.mode {
                2 => {
                    let dks = kb_dks_config_for(kb, slot);
                    let act = focus_key.actuation_um10 as f32 / 100.0;
                    let deep = dks.dynamic_travel_um10 as f32 / 100.0;
                    // DKS stores four 2-bit trigger points for each output
                    // row. Interpolate live travel between the actuation and
                    // deep points, and use the last sample on release.
                    let sample_depth = if lab.done_hint {
                        lab.prev_depth
                    } else {
                        depth_mm
                    };
                    let progress = if deep > act {
                        ((sample_depth - act) / (deep - act)).clamp(0.0, 0.999)
                    } else {
                        0.0
                    };
                    let point = if sample_depth < act {
                        None
                    } else {
                        Some((progress * 4.0).floor() as usize)
                    };
                    output_title = tr_pair(lang, "Đầu ra DKS", "DKS output").to_string();
                    output_hint = tr_pair(
                        lang,
                        "Mỗi nấc hiển thị phím sẽ được gửi.",
                        "The highlighted stage is the key that will be sent.",
                    )
                    .to_string();
                    for i in 0..4 {
                        let entry = kb.sub_keymaps[i]
                            .get(slot as usize)
                            .copied()
                            .unwrap_or([0; 4]);
                        let active_at_point = point.is_some_and(|point| {
                            let mode = (dks.triggers[i] >> (point * 2)) & 0b11;
                            mode != 0
                        });
                        output_steps.push((
                            format!("{} · {}", i + 1, entry_label(entry)),
                            active_at_point,
                        ));
                    }
                }
                3 => {
                    let mt = kb_mt_config_for(kb, slot);
                    output_title = tr_pair(lang, "Đầu ra Mod-Tap", "Mod-Tap output").to_string();
                    output_hint = tr_pair(
                        lang,
                        "Nhả sớm gửi Tap, giữ qua ngưỡng gửi Hold.",
                        "Release early for Tap, hold past the threshold for Hold.",
                    )
                    .to_string();
                    output_steps.push((
                        format!("Tap · {}", entry_label(mt.tap_key)),
                        lab.done_hint && !active,
                    ));
                    output_steps.push((format!("Hold · {}", entry_label(mt.hold_key)), active));
                }
                4 | 5 => {
                    let entry = kb.sub_keymaps[0]
                        .get(slot as usize)
                        .copied()
                        .filter(|e| *e != [0; 4])
                        .unwrap_or_else(|| default_slot_entry(kb, slot));
                    output_title = tr_pair(lang, "Đầu ra Toggle", "Toggle output").to_string();
                    output_hint = if focus_key.mode == 4 {
                        tr_pair(
                            lang,
                            "Bấm 1 lần để giữ phím liên tục, bấm lại để nhả.",
                            "Tap once to hold continuously, tap again to release.",
                        )
                        .to_string()
                    } else {
                        tr_pair(
                            lang,
                            "Bấm 1 lần để nhấn lặp liên tục, bấm lại để dừng.",
                            "Tap once for continuous rapid-fire, tap again to stop.",
                        )
                        .to_string()
                    };
                    output_steps.push((
                        format!(
                            "{} · {}",
                            if active { "ON" } else { "OFF" },
                            entry_label(entry)
                        ),
                        active,
                    ));
                }
                7 => {
                    let mut pair = self.kb_selection.clone();
                    if pair.len() < 2 && focus_key.socd_partner != 0xFF {
                        pair.push(focus_key.socd_partner);
                    }
                    output_title = tr_pair(lang, "Đầu ra Snap Tap", "Snap Tap output").to_string();
                    output_hint = tr_pair(
                        lang,
                        "Phím được nhấn sau sẽ là phím đang phát.",
                        "The most recently pressed key is the active output.",
                    )
                    .to_string();
                    for pair_slot in pair.into_iter().take(2) {
                        let label = kb_slot_label(kb, pair_slot);
                        let selected = focus_slot == Some(pair_slot)
                            || lab.live_pressed_hid
                                == cap_for_slot(kb, pair_slot).map(|cap| cap.hid_code);
                        output_steps.push((label, selected && active));
                    }
                }
                _ => {
                    output_title = tr_pair(lang, "Đầu ra", "Output").to_string();
                    output_hint = tr_pair(
                        lang,
                        "Phím sẽ phát khi vượt qua điểm nhận.",
                        "The key is sent after crossing the trigger point.",
                    )
                    .to_string();
                    output_steps.push((symbol.clone(), active));
                }
            }
        } else {
            output_title = tr_pair(lang, "Đầu ra", "Output").to_string();
            output_hint = tr_pair(
                lang,
                "Chọn một phím để xem đầu ra.",
                "Select a key to see its output.",
            )
            .to_string();
        }
        let output_panel = div()
            .w_full()
            .p(px(9.0))
            .rounded(px(8.0))
            .bg(p.surface)
            .border_1()
            .border_color(p.edge)
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(s_label(output_title, 12.0, p.ink).font_weight(FontWeight::SEMIBOLD))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(5.0))
                    .children(output_steps.into_iter().enumerate().map(|(i, (label, on))| {
                        s_chip(("v2-switch-output", i), label, on, p)
                    })),
            )
            .child(s_label(output_hint, 11.0, p.mut_text));

        let bounds_paint = self.studio.switch_lab.bounds_handle();
        let cap_lbl = symbol.clone();
        let act_lbl = act_txt.clone();

        let switch_canvas = div()
            .id("v2-switch-lab-canvas")
            .relative()
            .w(px(if wide { 300.0 } else { 246.0 }))
            .h(px(if wide { 154.0 } else { 126.0 }))
            .flex_none()
            .cursor_ns_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    if !wired {
                        return;
                    }
                    this.studio.switch_lab.begin_drag(f32::from(ev.position.y));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if !wired {
                    return;
                }
                let (k, max_mm) = this.kb_focus_key_and_max(cx);
                if this
                    .studio
                    .switch_lab
                    .update_drag(f32::from(ev.position.y), k, max_mm)
                {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseUpEvent, _, cx| {
                    if !wired {
                        return;
                    }
                    let (k, max_mm) = this.kb_focus_key_and_max(cx);
                    if this
                        .studio
                        .switch_lab
                        .end_drag(f32::from(ev.position.y), k, max_mm)
                    {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if !wired {
                        return;
                    }
                    let (k, max_mm) = this.kb_focus_key_and_max(cx);
                    if this.studio.switch_lab.cancel_drag(k, max_mm) {
                        cx.notify();
                    }
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        *bounds_paint.borrow_mut() = Some(bounds);
                    },
                    move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                        let x0 = f32::from(bounds.origin.x);
                        let y0 = f32::from(bounds.origin.y);
                        let w = f32::from(bounds.size.width).max(1.0);
                        let h = f32::from(bounds.size.height).max(1.0);
                        let sx = |x: f32| px(x0 + x / 240.0 * w);
                        let sy = |y: f32| px(y0 + y / 132.0 * h);
                        let sw = |dx: f32| px(dx / 240.0 * w);
                        let sh = |dy: f32| px(dy / 132.0 * h);

                        // Switch housing outer shell
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(point(sx(20.0), sy(55.0)), size(sw(86.0), sh(60.0))),
                                p.surface,
                            )
                            .border_widths(px(1.5))
                            .border_color(p.tick)
                            .corner_radii(px(4.0)),
                        );
                        // Housing inner walls
                        window.paint_quad(gpui::fill(
                            Bounds::new(point(sx(20.0), sy(55.0)), size(sw(18.0), sh(52.0))),
                            p.tick.alpha(0.35),
                        ));
                        window.paint_quad(gpui::fill(
                            Bounds::new(point(sx(88.0), sy(55.0)), size(sw(18.0), sh(52.0))),
                            p.tick.alpha(0.35),
                        ));
                        for (x, y, width) in
                            [(16.0, 53.0, 26.0), (84.0, 53.0, 26.0), (16.0, 112.0, 94.0)]
                        {
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(point(sx(x), sy(y)), size(sw(width), sh(4.0))),
                                    p.mut_text,
                                )
                                .corner_radii(px(2.0)),
                            );
                        }
                        // Base PCB plate
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(point(sx(12.0), sy(116.0)), size(sw(102.0), sh(5.0))),
                                p.tick.alpha(0.85),
                            )
                            .corner_radii(px(2.5)),
                        );

                        // Sensor lamp (glows accent when active)
                        let lamp_col = if active { p.accent } else { p.mut_text };
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(point(sx(49.0), sy(105.0)), size(sw(28.0), sh(8.0))),
                                lamp_col,
                            )
                            .corner_radii(px(3.0)),
                        );

                        // Compressed coil spring zigzag
                        let gauge_per_mm = 100.0 / max_travel;
                        let shift = (depth_mm / max_travel) * 40.0;
                        let mut spring = PathBuilder::stroke(px(1.8));
                        for i in 0..=10 {
                            let cx_pt = if i % 2 == 1 { 74.0 } else { 52.0 };
                            let cy_pt = 58.0 + shift + (46.0 - shift) * (i as f32 / 10.0);
                            if i == 0 {
                                spring.move_to(point(sx(cx_pt), sy(cy_pt)));
                            } else {
                                spring.line_to(point(sx(cx_pt), sy(cy_pt)));
                            }
                        }
                        if let Ok(path) = spring.build() {
                            window.paint_path(path, p.mut_text);
                        }

                        // Plunger stem & magnet tip
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(53.0), sy(28.0 + shift)),
                                    size(sw(20.0), sh(29.0)),
                                ),
                                p.tick,
                            )
                            .corner_radii(px(3.0)),
                        );
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(55.0), sy(45.0 + shift)),
                                    size(sw(16.0), sh(12.0)),
                                ),
                                p.accent,
                            )
                            .corner_radii(px(2.0)),
                        );

                        // Keycap silhouette
                        let cap_point = |x, y: f32| point(sx(x), sy(y + shift));
                        let mut cap = PathBuilder::fill();
                        cap.move_to(cap_point(20.0, 14.0));
                        cap.curve_to(cap_point(28.0, 8.0), cap_point(21.0, 8.0));
                        cap.line_to(cap_point(98.0, 8.0));
                        cap.curve_to(cap_point(106.0, 14.0), cap_point(105.0, 8.0));
                        cap.line_to(cap_point(112.0, 32.0));
                        cap.curve_to(cap_point(106.0, 37.0), cap_point(113.0, 37.0));
                        cap.line_to(cap_point(20.0, 37.0));
                        cap.curve_to(cap_point(14.0, 32.0), cap_point(13.0, 37.0));
                        cap.close();
                        if let Ok(path) = cap.build() {
                            window.paint_path(
                                path,
                                if active { rgb(0xb63922) } else { rgb(0x526b62) },
                            );
                        }
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(cap_point(21.0, 7.0), size(sw(84.0), sh(23.0))),
                                rgb(0x364e46),
                            )
                            .corner_radii(px(6.0)),
                        );

                        for i in 0..=4 {
                            let mark = if i % 2 == 0 { 6.0 } else { 4.0 };
                            let y = 15.0 + 25.0 * i as f32;
                            window.paint_quad(gpui::fill(
                                Bounds::new(point(sx(145.0), sy(y)), size(sw(mark), px(1.0))),
                                p.mut_text,
                            ));
                        }
                        // Akko-style press rail (orange) and independent lift
                        // rail (blue). MAG_RELEASE is measured from the bottom,
                        // so its fill and marker run upward. It is unrelated to
                        // Rapid Trigger's relative threshold.
                        let press_x = 133.0;
                        let lift_x = 177.0;
                        let rail_top = 15.0;
                        let rail_h = 100.0;
                        let rail_w = 10.0;
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(press_x), sy(rail_top)),
                                    size(sw(rail_w), sh(rail_h)),
                                ),
                                p.track,
                            )
                            .corner_radii(px(5.0)),
                        );
                        window.paint_quad(
                            gpui::fill(
                                Bounds::new(
                                    point(sx(press_x), sy(rail_top)),
                                    size(sw(rail_w), sh(act_mm * gauge_per_mm)),
                                ),
                                p.accent,
                            )
                            .corner_radii(px(5.0)),
                        );
                        let lift_col = rgb(0x6ca6ff);
                        if separate_release {
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(
                                        point(sx(lift_x), sy(rail_top)),
                                        size(sw(rail_w), sh(rail_h)),
                                    ),
                                    p.track,
                                )
                                .corner_radii(px(5.0)),
                            );
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(
                                        point(
                                            sx(lift_x),
                                            sy(rail_top + rail_h - lift_mm * gauge_per_mm),
                                        ),
                                        size(sw(rail_w), sh(lift_mm * gauge_per_mm)),
                                    ),
                                    lift_col,
                                )
                                .corner_radii(px(5.0)),
                            );
                        }

                        // Live depth remains visible as a subtle overlay on the
                        // press rail while dragging or reading a real sensor.
                        if depth_mm > 0.01 {
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(
                                        point(sx(press_x - 1.0), sy(rail_top)),
                                        size(sw(rail_w + 2.0), sh(depth_mm * gauge_per_mm)),
                                    ),
                                    p.accent.alpha(0.35),
                                )
                                .corner_radii(px(5.0)),
                            );
                        }

                        // Deadzones (top & bottom)
                        if top_mm > 0.005 {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(sx(press_x - 1.0), sy(rail_top)),
                                    size(sw(12.0), sh(top_mm * gauge_per_mm)),
                                ),
                                p.mut_text.alpha(0.32),
                            ));
                        }
                        if bot_mm > 0.005 {
                            window.paint_quad(gpui::fill(
                                Bounds::new(
                                    point(
                                        sx(press_x - 1.0),
                                        sy(rail_top + rail_h - bot_mm * gauge_per_mm),
                                    ),
                                    size(sw(12.0), sh(bot_mm * gauge_per_mm)),
                                ),
                                p.mut_text.alpha(0.32),
                            ));
                        }

                        // Rapid Trigger dynamic band
                        if rt_on && triggered {
                            let lo = if active {
                                (extreme - rt_up).max(0.0)
                            } else {
                                extreme
                            };
                            let hi = if active {
                                extreme
                            } else {
                                (extreme + rt_down).min(max_travel)
                            };
                            if hi > lo {
                                window.paint_quad(
                                    gpui::fill(
                                        Bounds::new(
                                            point(
                                                sx(press_x - 2.0),
                                                sy(rail_top + lo * gauge_per_mm),
                                            ),
                                            size(sw(rail_w + 4.0), sh((hi - lo) * gauge_per_mm)),
                                        ),
                                        p.accent.alpha(0.36),
                                    )
                                    .corner_radii(px(2.0)),
                                );
                            }
                        }

                        // Actuation trigger line
                        let act_y = 15.0 + act_mm * gauge_per_mm;
                        let mut line = PathBuilder::stroke(px(2.0));
                        line.move_to(point(sx(press_x - 7.0), sy(act_y)));
                        line.line_to(point(sx(press_x + 17.0), sy(act_y)));
                        if let Ok(path) = line.build() {
                            window.paint_path(path, p.accent);
                        }

                        if separate_release {
                            let lift_y = rail_top + rail_h - lift_mm * gauge_per_mm;
                            let mut lift_line = PathBuilder::stroke(px(2.0));
                            lift_line.move_to(point(sx(lift_x - 7.0), sy(lift_y)));
                            lift_line.line_to(point(sx(lift_x + 17.0), sy(lift_y)));
                            if let Ok(path) = lift_line.build() {
                                window.paint_path(path, lift_col);
                            }
                        }

                        // Depth pointer arrow
                        let ptr_y = 15.0 + depth_mm * gauge_per_mm;
                        let mut ptr = PathBuilder::fill();
                        ptr.move_to(point(sx(119.0), sy(ptr_y - 4.5)));
                        ptr.line_to(point(sx(129.0), sy(ptr_y)));
                        ptr.line_to(point(sx(119.0), sy(ptr_y + 4.5)));
                        ptr.close();
                        if let Ok(path) = ptr.build() {
                            window.paint_path(path, p.ink);
                        }
                    },
                )
                .size_full(),
            )
            // Keycap symbol overlay tracking plunger depth
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(22.0 / 240.0))
                    .top(gpui::relative(
                        (11.0 + (depth_mm / max_travel) * 40.0) / 132.0,
                    ))
                    .w(gpui::relative(82.0 / 240.0))
                    .flex()
                    .justify_center()
                    .child(
                        s_label(cap_lbl, 14.0, rgb(0xffffff))
                            .font_weight(FontWeight::BOLD)
                            .truncate(),
                    ),
            )
            // Scale labels (0 mm, Trigger, max travel mm)
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(157.0 / 240.0))
                    .top(px(6.0))
                    .child(s_label("0 mm", 12.0, p.mut_text)),
            )
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(151.0 / 240.0))
                    .top(gpui::relative(
                        ((15.0 + (act_mm / max_travel) * 100.0).clamp(36.0, 82.0) - 10.0) / 132.0,
                    ))
                    .flex()
                    .flex_col()
                    .child(
                        s_label(tr_pair(lang, "Nhấn", "Press"), 11.5, p.deep)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(s_label(act_lbl, 11.5, p.deep).font_weight(FontWeight::BOLD)),
            )
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(157.0 / 240.0))
                    .bottom(px(6.0))
                    .child(s_label(max_lbl, 12.0, p.mut_text)),
            )
            .when(separate_release, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(gpui::relative(194.0 / 240.0))
                        .top(gpui::relative(
                            ((15.0 + ((max_travel - lift_mm) / max_travel) * 100.0)
                                .clamp(36.0, 82.0)
                                - 10.0)
                                / 132.0,
                        ))
                        .flex()
                        .flex_col()
                        .child(
                            s_label(tr_pair(lang, "Nâng lên", "Lift"), 11.0, rgb(0x6ca6ff))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            s_label(lift_txt.clone(), 11.0, rgb(0x6ca6ff))
                                .font_weight(FontWeight::BOLD),
                        ),
                )
            });

        let title = if focus_slot.is_some() {
            if lang.eq_ignore_ascii_case("en") {
                format!("Test key {}", symbol)
            } else {
                format!("Thử phím {}", symbol)
            }
        } else {
            tr_pair(lang, "Thử phím", "Test key").to_string()
        };

        div()
            .w_full()
            .max_w(px(if wide { 820.0 } else { 640.0 }))
            .pt(px(10.0))
            .border_t_1()
            .border_color(p.tick)
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(switch_canvas)
            .children(self.studio.marker(TourTarget::Lab))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                s_label(title, 13.5, p.ink)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                static_label(
                                    depth_txt,
                                    12.0,
                                    if active { p.deep } else { p.mut_text },
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(
                        s_label(signal_txt, 12.0, p.sub)
                            .min_h(px(34.0))
                            .line_height(px(16.0)),
                    )
                    .child(output_panel)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .mt(px(2.0))
                            .child(
                                s_btn(
                                    "v2-switch-sim-btn",
                                    if live_listening {
                                        tr_pair(lang, "Dừng thử", "Stop test")
                                    } else {
                                        tr_pair(lang, "Nhấn thử", "Test key")
                                    },
                                    p,
                                )
                                .h(px(30.0))
                                .flex_row_reverse()
                                .child(s_icon(
                                    "icons/test.svg",
                                    12.0,
                                    if wired { p.ink } else { p.mut_text },
                                ))
                                .when(wired, |d| {
                                    d.on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_switch_lab_live(window, cx);
                                    }))
                                })
                                .when(!wired, |d| d.opacity(0.55)),
                            )
                            .child(s_label(
                                if !wired {
                                    tr_pair(lang, "Cần USB-C có dây", "Wired USB-C required")
                                } else if live_listening {
                                    tr_pair(
                                        lang,
                                        "Nhấn phím thật · Esc để dừng",
                                        "Press a real key · Esc to stop",
                                    )
                                } else {
                                    tr_pair(lang, "hoặc kéo nắp phím", "or drag keycap")
                                },
                                12.0,
                                p.mut_text,
                            )),
                    ),
            )
            .into_any_element()
    }
}
