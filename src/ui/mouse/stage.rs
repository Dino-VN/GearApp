//! Mouse center stage: interactive 360° 3D orbit viewport with per-pixel part picking,
//! 2D colorway/SVG fallback, camera presets, and colorway swatch picker.

use std::sync::Arc;

use gpui::{AnyElement, Context, MouseButton, Window, div, prelude::*, px, rgb};

use crate::app::{GearAppView, Snapshot, TestButton, display_name, stage_led};
use crate::device::{ButtonSlot, DeviceState};
use crate::mouse_visuals::{
    MouseMesh3D, PART_DPI_DOWN, PART_DPI_UP, PART_LEFT_CLICK, PART_PROFILE_BTN, PART_RIGHT_CLICK,
    PART_SCROLL_WHEEL, PART_SIDE_BACK, PART_SIDE_FORWARD, PART_SNIPER, RenderedMouse3D, SIDE,
    THREE_QUARTER, TOP, color_variants, render_mouse_3d_quality, x1,
};
use crate::ui::kit::{StudioStyle, choice_row, s_label, s_seg_item, swatch_dot, tr_pair};
use crate::ui::state::{StudioTool, TourTarget};

use super::art::{MouseLook, mouse_visual};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Render3DKey {
    mesh_ptr: usize,
    yaw_bits: u32,
    pitch_bits: u32,
    top_hex: u32,
    hovered: Option<u8>,
    pressed_mask: u8,
    size: u32,
    high_quality: bool,
}

pub(crate) struct CachedRender3D {
    key: Render3DKey,
    frame: RenderedMouse3D,
}

impl GearAppView {
    /// Release the cached 3D GPU texture from the window's sprite atlas immediately.
    pub(crate) fn release_cached_3d(&self, window: &mut Window) {
        if let Some(old) = self.cached_3d.borrow_mut().take() {
            let _ = window.drop_image(old.frame.image);
        }
    }

    /// Memoized 3D raster frame + interactive 360° orbit & per-pixel button pick viewport.
    /// In `Buttons` Remap mode, highlights the active `selected_part` directly on the 3D shell
    /// and allows clicking any part on the mesh to select its [`ButtonSlot`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn mouse_3d_viewport(
        &self,
        window: &mut Window,
        id: &'static str,
        mesh: &Arc<MouseMesh3D>,
        top_swatch_hex: u32,
        display_size: f32,
        enable_button_pick: bool,
        selected_part: Option<u8>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered_part = if enable_button_pick {
            self.btn_test
                .hovered
                .map(|b| match b {
                    TestButton::Left => PART_LEFT_CLICK,
                    TestButton::Right => PART_RIGHT_CLICK,
                    TestButton::Middle => PART_SCROLL_WHEEL,
                    TestButton::Back => PART_SIDE_BACK,
                    TestButton::Forward => PART_SIDE_FORWARD,
                })
                .or(selected_part)
        } else {
            None
        };
        let mut pressed_mask = 0u8;
        if enable_button_pick {
            for (i, &p) in self.btn_test.pressed.iter().enumerate() {
                if p {
                    pressed_mask |= 1 << i;
                }
            }
            if self.btn_test.recent_scroll_dir() != 0 {
                pressed_mask |= 1 << 2;
            }
        }

        // Use fast interactive 1× LOD at 320px while actively orbiting so 3D rotation stays
        // silky-smooth at 60–120 FPS, then snap immediately to crisp 480px 2× SSAA on release.
        let is_actively_orbiting = self.orbit_dragging.is_some() && self.orbit_drag_moved;
        let high_quality = !is_actively_orbiting;
        let render_px: u32 = if high_quality { 480 } else { 320 };
        let key = Render3DKey {
            mesh_ptr: Arc::as_ptr(mesh) as usize,
            yaw_bits: self.orbit_yaw.to_bits(),
            pitch_bits: self.orbit_pitch.to_bits(),
            top_hex: top_swatch_hex,
            hovered: hovered_part,
            pressed_mask,
            size: render_px,
            high_quality,
        };

        let frame = {
            let mut slot = self.cached_3d.borrow_mut();
            if slot.as_ref().is_none_or(|c| c.key != key) {
                let rendered = render_mouse_3d_quality(
                    mesh,
                    self.orbit_yaw,
                    self.orbit_pitch,
                    top_swatch_hex,
                    hovered_part,
                    pressed_mask,
                    render_px,
                    high_quality,
                );
                if let Some(old) = slot.replace(CachedRender3D {
                    key,
                    frame: rendered,
                }) {
                    let _ = window.drop_image(old.frame.image);
                }
            }
            slot.as_ref().unwrap().frame.clone()
        };

        let bounds_ref = self.orbit_bounds.clone();
        let bounds_for_move = self.orbit_bounds.clone();
        let bounds_for_up = self.orbit_bounds.clone();
        let pick_frame_move = frame.clone();
        let pick_frame_up = frame.clone();
        let is_dragging = self.orbit_dragging.is_some();

        div()
            .id(id)
            .relative()
            .w(px(display_size))
            .h(px(display_size))
            .flex_none()
            .cursor(if is_dragging {
                gpui::CursorStyle::ClosedHand
            } else if enable_button_pick {
                gpui::CursorStyle::PointingHand
            } else {
                gpui::CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        (this.orbit_yaw, this.orbit_pitch) = THREE_QUARTER;
                        this.orbit_dragging = None;
                        this.orbit_drag_moved = false;
                    } else {
                        this.orbit_dragging = Some((ev.position, this.orbit_yaw, this.orbit_pitch));
                        this.orbit_drag_moved = false;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                if let Some((start_pos, start_yaw, start_pitch)) = this.orbit_dragging {
                    let dx = f32::from(ev.position.x - start_pos.x);
                    let dy = f32::from(ev.position.y - start_pos.y);
                    if dx.abs() > 3.5 || dy.abs() > 3.5 {
                        this.orbit_drag_moved = true;
                    }
                    if this.orbit_drag_moved {
                        this.orbit_yaw = start_yaw + dx * 0.013;
                        this.orbit_pitch =
                            (start_pitch + dy * 0.012).clamp(-1.35, std::f32::consts::FRAC_PI_2);
                        cx.notify();
                    }
                } else if enable_button_pick && let Some(b) = *bounds_for_move.borrow() {
                    let bw = f32::from(b.size.width).max(1.0);
                    let bh = f32::from(b.size.height).max(1.0);
                    let u = f32::from(ev.position.x - b.origin.x) / bw;
                    let v = f32::from(ev.position.y - b.origin.y) / bh;
                    let picked = pick_frame_move.pick_uv(u, v).and_then(|p| match p {
                        PART_LEFT_CLICK => Some(TestButton::Left),
                        PART_RIGHT_CLICK => Some(TestButton::Right),
                        PART_SCROLL_WHEEL => Some(TestButton::Middle),
                        PART_SIDE_BACK => Some(TestButton::Back),
                        PART_SIDE_FORWARD => Some(TestButton::Forward),
                        _ => None,
                    });
                    if this.btn_test.hovered != picked {
                        this.btn_test.hovered = picked;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseUpEvent, _, cx| {
                    let was_click = this.orbit_dragging.take().is_some() && !this.orbit_drag_moved;
                    this.orbit_drag_moved = false;
                    if was_click
                        && enable_button_pick
                        && let Some(b) = *bounds_for_up.borrow()
                    {
                        let bw = f32::from(b.size.width).max(1.0);
                        let bh = f32::from(b.size.height).max(1.0);
                        let u = f32::from(ev.position.x - b.origin.x) / bw;
                        let v = f32::from(ev.position.y - b.origin.y) / bh;
                        if let Some(slot) = pick_frame_up.pick_uv(u, v).and_then(|p| match p {
                            PART_LEFT_CLICK => Some(ButtonSlot::Left),
                            PART_RIGHT_CLICK => Some(ButtonSlot::Right),
                            PART_SCROLL_WHEEL => Some(ButtonSlot::Middle),
                            PART_SIDE_BACK => Some(ButtonSlot::Back),
                            PART_SIDE_FORWARD => Some(ButtonSlot::Forward),
                            PART_SNIPER => Some(ButtonSlot::Dpi),
                            PART_DPI_DOWN => Some(ButtonSlot::DpiDown),
                            PART_DPI_UP => Some(ButtonSlot::DpiUp),
                            PART_PROFILE_BTN => Some(ButtonSlot::Profile),
                            _ => None,
                        }) {
                            this.selected_button_slot = slot;
                            this.recording_key_slot = None;
                            this.pending_left_click_warn = None;
                            this.studio.tool = StudioTool::Map;
                        }
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.orbit_dragging.take().is_some() {
                        this.orbit_drag_moved = false;
                        cx.notify();
                    }
                }),
            )
            .child(
                gpui::img(frame.image)
                    .w(px(display_size))
                    .h(px(display_size))
                    .object_fit(gpui::ObjectFit::Contain),
            )
            .child(
                gpui::canvas(
                    move |bounds, _, _| {
                        *bounds_ref.borrow_mut() = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    pub(crate) fn v2_mouse_stage(
        &self,
        window: &mut Window,
        snap: &Snapshot,
        dev: &DeviceState,
        style: StudioStyle<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StudioStyle { p, lang, wide } = style;
        let s = &dev.settings;
        let disp_name = display_name(dev);
        let variants = color_variants(&disp_name);
        let selected_color = snap.settings.mouse_colors.get(&dev.id).map(String::as_str);
        let active_color_id = selected_color
            .filter(|cid| variants.iter().any(|v| v.id == *cid))
            .or_else(|| variants.first().map(|v| v.id));
        let active_swatch_hex = active_color_id
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first())
            .map(|v| v.swatch)
            .unwrap_or(x1::BLACK);

        let mesh_3d = if snap.settings.show_3d_models {
            snap.mouse_models.get(&dev.id).cloned()
        } else {
            None
        };
        let image_2d = snap.mouse_images.get(&dev.id).cloned();

        let vh = f32::from(window.viewport_size().height);
        let model_sz = if wide {
            (vh - 440.0).clamp(250.0, 500.0)
        } else {
            (vh - 332.0).clamp(245.0, 460.0)
        };

        let selected_part = if self.studio.tool == StudioTool::Map {
            match self.selected_button_slot {
                ButtonSlot::Left => Some(PART_LEFT_CLICK),
                ButtonSlot::Right => Some(PART_RIGHT_CLICK),
                ButtonSlot::Middle | ButtonSlot::ScrollLeft | ButtonSlot::ScrollRight => {
                    Some(PART_SCROLL_WHEEL)
                }
                ButtonSlot::Back => Some(PART_SIDE_BACK),
                ButtonSlot::Forward => Some(PART_SIDE_FORWARD),
                ButtonSlot::Dpi if dev.is_logitech() => Some(PART_SNIPER),
                ButtonSlot::Dpi => None,
                ButtonSlot::DpiDown => Some(PART_DPI_DOWN),
                ButtonSlot::DpiUp => Some(PART_DPI_UP),
                ButtonSlot::Profile => Some(PART_PROFILE_BTN),
            }
        } else {
            None
        };

        let has_3d = mesh_3d.is_some();
        let visual: AnyElement = if let Some(mesh) = mesh_3d {
            // Keep real interactive 3D mouse model; enable click-to-select button on the 3D body!
            self.mouse_3d_viewport(
                window,
                "v2-mouse-3d",
                &mesh,
                active_swatch_hex,
                model_sz,
                true,
                selected_part,
                cx,
            )
        } else {
            self.release_cached_3d(window);
            let led = stage_led(dev);
            let led_lit = dev.online && dev.has_dpi_led && s.dpi_led_enabled;
            let led_breathing = s.dpi_led_mode == 2 && window.is_window_active();
            let scale = if wide { 1.38 } else { 1.12 };
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(mouse_visual(
                    scale,
                    &MouseLook {
                        led,
                        lit: led_lit,
                        breathing: led_breathing,
                        image: image_2d,
                    },
                ))
                .into_any_element()
        };

        // Camera presets (3/4, Top, Side) when 3D is active
        let cam_presets: Option<AnyElement> = has_3d.then(|| {
            let presets = [
                (tr_pair(lang, "Góc 3/4", "3/4 View"), THREE_QUARTER),
                (tr_pair(lang, "Mặt trên", "Top"), TOP),
                (tr_pair(lang, "Cạnh hông", "Side"), SIDE),
            ];
            let items: Vec<_> = presets
                .into_iter()
                .enumerate()
                .map(|(ix, (lbl, (yaw, pitch)))| {
                    let dyaw = ((self.orbit_yaw - yaw + std::f32::consts::PI)
                        .rem_euclid(std::f32::consts::TAU)
                        - std::f32::consts::PI)
                        .abs();
                    let active = dyaw < 0.22 && (self.orbit_pitch - pitch).abs() < 0.22;
                    s_seg_item(("v2-cam-preset", ix), lbl, active, p)
                        .style(|d| d.flex_none().px(px(8.0)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.orbit_yaw = yaw;
                            this.orbit_pitch = pitch;
                            this.orbit_dragging = None;
                            this.studio.mouse_view_preset = Some(ix);
                            cx.notify();
                        }))
                })
                .collect();
            div()
                .p(px(3.0))
                .rounded(px(9.0))
                .bg(p.view_bg)
                .flex()
                .items_center()
                .gap(px(3.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(choice_row(p, items, 3.0, false))
                .into_any_element()
        });

        // Colorway swatch selector
        let color_swatches: Option<AnyElement> = (variants.len() > 1).then(|| {
            let outer = if wide { 33.0 } else { 28.0 };
            let inner = if wide { 25.0 } else { 20.0 };
            let dots: Vec<AnyElement> = variants
                .iter()
                .enumerate()
                .map(|(ix, v)| {
                    let active = active_color_id == Some(v.id);
                    let dev_id = dev.id.clone();
                    let model_name = disp_name.clone();
                    let cid = v.id.to_string();
                    swatch_dot(
                        ("v2-mcol", ix),
                        rgb(v.swatch),
                        outer,
                        inner,
                        active,
                        p.ink,
                        p,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = dev_id.clone();
                        let mn = model_name.clone();
                        let c = cid.clone();
                        this.core.update(cx, |core, cx| {
                            core.set_mouse_color(id, mn, c, cx);
                        });
                    }))
                    .into_any_element()
                })
                .collect();
            div()
                .flex()
                .items_center()
                .children(dots)
                .into_any_element()
        });

        let hint = if has_3d {
            tr_pair(
                lang,
                "Kéo để xoay 360° · Nhấp đúp để đặt lại · Chọn nút để gán",
                "Drag to rotate · Double-click to reset · Select a button to assign",
            )
        } else if snap.settings.show_3d_models {
            tr_pair(lang, "Xem trước 2D", "2D preview")
        } else {
            tr_pair(
                lang,
                "Mô hình 3D đang tắt trong Cài đặt · Đang hiển thị xem trước 2D",
                "3D model disabled in Settings · Showing 2D preview",
            )
        };

        let gap = if wide { 24.0 } else { 14.0 };
        div()
            .relative()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .items_center()
            .pb(px(gap))
            .gap(px(gap))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(visual)
                    .children(self.studio.marker(TourTarget::Preview)),
            )
            .child(
                s_label(
                    hint,
                    if wide { 14.0 } else { 12.0 },
                    if p.dark { p.sub } else { p.mut_text },
                )
                .text_center()
                .flex_none(),
            )
            .when(cam_presets.is_some() || color_swatches.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .gap(px(if wide { 25.0 } else { 10.0 }))
                        .children(cam_presets)
                        .children(color_swatches),
                )
            })
            .into_any_element()
    }
}
