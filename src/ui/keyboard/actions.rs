//! Keyboard selection scope helpers, `DeviceCommand::Kb*` dispatchers,
//! and the shared interactive keyboard slider row.

use gpui::{
    AnyElement, App, Context, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    SharedString, canvas, div, prelude::*, px,
};

use crate::app::GearAppView;
use crate::device::layout::layout_slots;
use crate::device::{
    DeviceCommand, KeyboardProtocol, KeyboardRgbState, KeyboardState, MagneticKeyConfig,
};
use crate::ui::kit::{StudioPalette, s_label, slider_track};
use crate::ui::state::KbSlider;

use super::{SliderSpec, kb_dks_config_for, kb_mt_config_for};

/// `lo..=hi` span of a parameter across the current scope.
#[derive(Clone, Copy, Debug)]
struct Span {
    lo: u16,
    hi: u16,
}

impl Span {
    fn of(v: u16) -> Self {
        Self { lo: v, hi: v }
    }
    fn add(&mut self, v: u16) {
        self.lo = self.lo.min(v);
        self.hi = self.hi.max(v);
    }
    fn mixed(self) -> bool {
        self.lo != self.hi
    }
}

/// Aggregated magnetic configuration of the keys in scope.
#[derive(Clone, Copy, Debug)]
struct ScopeStats {
    count: usize,
    rt_on: usize,
    first: MagneticKeyConfig,
    rt_first: Option<MagneticKeyConfig>,
    ap: Span,
    rtp: Span,
    rtr: Span,
    release: Span,
    dzb: Span,
    dzt: Span,
}

fn scope_stats(kb: &KeyboardState, slots: &[u8]) -> ScopeStats {
    let cfg = |s: u8| kb.keys.get(s as usize).copied().unwrap_or_default();
    let first = slots
        .first()
        .map(|&s| cfg(s))
        .unwrap_or_else(|| kb.primary_key());
    let rt_first = slots.iter().map(|&s| cfg(s)).find(|c| c.rapid_trigger);
    let rt_base = rt_first.unwrap_or(first);
    let mut st = ScopeStats {
        count: 0,
        rt_on: 0,
        first,
        rt_first,
        ap: Span::of(first.actuation_um10),
        rtp: Span::of(rt_base.rt_press_um10),
        rtr: Span::of(rt_base.rt_release_um10),
        release: Span::of(first.release_um10),
        dzb: Span::of(first.bottom_deadzone_um10),
        dzt: Span::of(first.top_deadzone_um10),
    };
    for &s in slots {
        let c = cfg(s);
        st.count += 1;
        st.ap.add(c.actuation_um10);
        st.dzb.add(c.bottom_deadzone_um10);
        st.dzt.add(c.top_deadzone_um10);
        st.release.add(c.release_um10);
        if c.rapid_trigger {
            st.rt_on += 1;
            st.rtp.add(c.rt_press_um10);
            st.rtr.add(c.rt_release_um10);
        }
    }
    st
}

impl GearAppView {
    /// Live `(device_id, KeyboardState)` of the selected device (post-optimistic).
    pub(crate) fn kb_live(&self, cx: &App) -> Option<(String, KeyboardState)> {
        let core = self.core.read(cx);
        let d = core.selected_device()?;
        d.keyboard.clone().map(|k| (d.id.clone(), k))
    }

    /// `(slots, explicit)`: the multi-selection, or every key when empty.
    pub(super) fn kb_scope_slots(&self, kb: &KeyboardState) -> (Vec<u8>, bool) {
        let all = layout_slots(kb);
        let sel: Vec<u8> = self
            .kb_selection
            .iter()
            .copied()
            // Keep an explicit board selection even when a vendor layout has
            // an unusual matrix index that is absent from the presentation
            // layout. Dropping it here silently changed a one-key edit into a
            // global write.
            .filter(|s| (*s as usize) < kb.keys.len().min(128))
            .collect();
        if sel.is_empty() {
            (all, false)
        } else {
            (sel, true)
        }
    }

    pub(super) fn kb_click_key(&mut self, slot: u8, additive: bool, cx: &mut Context<Self>) {
        if additive {
            if let Some(pos) = self.kb_selection.iter().position(|&s| s == slot) {
                self.kb_selection.remove(pos);
            } else {
                self.kb_selection.push(slot);
            }
        } else if self.kb_selection.len() == 1 && self.kb_selection[0] == slot {
            self.kb_selection.clear();
        } else {
            self.kb_selection = vec![slot];
        }
        self.kb_remap_slot = slot;
        cx.notify();
    }

    pub(super) fn kb_send_keys(
        &mut self,
        id: &str,
        kb: &KeyboardState,
        slots: &[u8],
        f: impl Fn(&mut MagneticKeyConfig),
        cx: &mut Context<Self>,
    ) {
        // Build the changed keys first. Akko/YC3121 firmware treats the
        // preset switch as a real write, so a no-op edit must not leave the
        // keyboard in Custom mode accidentally.
        let mut updates = Vec::with_capacity(slots.len());
        for &s in slots {
            let cur = kb.keys.get(s as usize).copied().unwrap_or_default();
            let mut next = cur;
            f(&mut next);
            if next != cur {
                updates.push((s, next));
            }
        }
        if updates.is_empty() {
            return;
        }

        // YC3121 preset modes are read-only profiles. Switch to Custom before
        // queueing a per-key write. Akko boards accept the packet while a
        // preset is active, but keep applying the preset values to the whole
        // board. Keep this workaround here so every per-key magnetic path
        // shares the same behavior.
        if kb.proto == KeyboardProtocol::Yc3121 && kb.mag_preset_mode != Some(3) {
            self.send(
                DeviceCommand::KbSetMagPreset {
                    device_id: id.to_string(),
                    preset: 3,
                },
                cx,
            );
        }
        for (s, next) in updates {
            self.send(
                DeviceCommand::KbSetKeyMagnetism {
                    device_id: id.to_string(),
                    matrix_index: s,
                    config: next,
                },
                cx,
            );
        }
    }

    /// Apply a travel parameter (in `0.01 mm`) to the current scope.
    pub(super) fn kb_set_param(&mut self, which: KbSlider, raw: u16, cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let step = kb.travel_step_um10.max(1) as u32;
        let snap = |v: u16| (((v as u32 + step / 2) / step) * step) as u16;
        let (slots, explicit) = self.kb_scope_slots(&kb);
        let per_key = explicit;
        let st = scope_stats(&kb, &slots);
        match which {
            KbSlider::Actuation => {
                let lo = kb.min_travel_um10.max(step as u16);
                let v = snap(raw).clamp(lo, kb.max_travel_um10.max(lo));
                if per_key {
                    self.kb_send_keys(
                        &id,
                        &kb,
                        &slots,
                        |c| {
                            let linked = c.release_um10 == c.actuation_um10;
                            c.actuation_um10 = v;
                            if linked {
                                c.release_um10 = v;
                            }
                        },
                        cx,
                    );
                } else if st.ap.mixed() || st.ap.lo != v {
                    // A separated press/release travel cannot be represented by
                    // the legacy global command. Use the per-key packet path so
                    // Akko's independent `MAG_RELEASE` values survive.
                    if st.release.mixed() || st.first.release_um10 != st.first.actuation_um10 {
                        self.kb_send_keys(
                            &id,
                            &kb,
                            &slots,
                            |c| {
                                let linked = c.release_um10 == c.actuation_um10;
                                c.actuation_um10 = v;
                                if linked {
                                    c.release_um10 = v;
                                }
                            },
                            cx,
                        );
                    } else {
                        self.send(
                            DeviceCommand::KbSetGlobalActuation {
                                device_id: id,
                                actuation_um10: v,
                            },
                            cx,
                        );
                    }
                }
            }
            KbSlider::Release => {
                let lo = kb.min_travel_um10.max(step as u16);
                let v = snap(raw).clamp(lo, kb.max_travel_um10.max(lo));
                self.kb_send_keys(
                    &id,
                    &kb,
                    &slots,
                    |c| {
                        let hi = kb
                            .max_travel_um10
                            .saturating_sub(c.bottom_deadzone_um10)
                            .max(lo);
                        c.release_um10 = v.clamp(lo, hi);
                    },
                    cx,
                );
            }
            KbSlider::RtPress | KbSlider::RtRelease => {
                if st.rt_on == 0 {
                    return;
                }
                let v = snap(raw).clamp(10u16.max(step as u16), 250);
                let linked = self.kb_rt_linked;
                let apply = move |c: &mut MagneticKeyConfig| {
                    if linked || which == KbSlider::RtPress {
                        c.rt_press_um10 = v;
                    }
                    if linked || which == KbSlider::RtRelease {
                        c.rt_release_um10 = v;
                    }
                };
                // An explicit selection is always a per-key request. Some
                // firmware revisions omit the capability bit even though the
                // single-key 0x65 packet works. Falling back here made one
                // selected key modify the entire board.
                let use_global =
                    !explicit && (!kb.per_key_magnetism_supported || st.rt_on == st.count);
                if use_global {
                    let mut f = st.rt_first.unwrap_or(st.first);
                    apply(&mut f);
                    if st.rtp.mixed()
                        || st.rtr.mixed()
                        || f.rt_press_um10 != st.rtp.lo
                        || f.rt_release_um10 != st.rtr.lo
                    {
                        self.send(
                            DeviceCommand::KbSetGlobalRapidTrigger {
                                device_id: id,
                                enabled: true,
                                press_um10: f.rt_press_um10,
                                release_um10: f.rt_release_um10,
                            },
                            cx,
                        );
                    }
                } else {
                    let rt_slots: Vec<u8> = slots
                        .iter()
                        .copied()
                        .filter(|&s| kb.keys.get(s as usize).is_some_and(|k| k.rapid_trigger))
                        .collect();
                    self.kb_send_keys(&id, &kb, &rt_slots, apply, cx);
                }
            }
            KbSlider::DzBottom | KbSlider::DzTop => {
                let v = snap(raw).min(100);
                let bottom = which == KbSlider::DzBottom;
                if per_key {
                    self.kb_send_keys(
                        &id,
                        &kb,
                        &slots,
                        |c| {
                            if bottom {
                                c.bottom_deadzone_um10 = v;
                            } else {
                                c.top_deadzone_um10 = v;
                            }
                        },
                        cx,
                    );
                } else {
                    let (b, t) = if bottom {
                        (v, st.dzt.lo)
                    } else {
                        (st.dzb.lo, v)
                    };
                    if st.dzb.mixed() || st.dzt.mixed() || b != st.dzb.lo || t != st.dzt.lo {
                        self.send(
                            DeviceCommand::KbSetGlobalDeadzone {
                                device_id: id,
                                bottom_um10: b,
                                top_um10: t,
                            },
                            cx,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn kb_set_rgb(
        &mut self,
        f: impl FnOnce(&mut KeyboardRgbState),
        cx: &mut Context<Self>,
    ) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let mut rgb = kb.rgb;
        f(&mut rgb);
        if rgb != kb.rgb {
            self.send(DeviceCommand::KbSetRgb { device_id: id, rgb }, cx);
        }
    }

    pub(super) fn kb_toggle_rt(&mut self, cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let (slots, explicit) = self.kb_scope_slots(&kb);
        let st = scope_stats(&kb, &slots);
        let target = st.rt_on < st.count;
        let floor = 10u16.max(kb.travel_step_um10);
        let base = st.rt_first.unwrap_or(st.first);
        if !explicit {
            self.send(
                DeviceCommand::KbSetGlobalRapidTrigger {
                    device_id: id,
                    enabled: target,
                    press_um10: base.rt_press_um10.max(floor),
                    release_um10: base.rt_release_um10.max(floor),
                },
                cx,
            );
        } else {
            let (p, r) = (
                base.rt_press_um10.max(floor),
                base.rt_release_um10.max(floor),
            );
            self.kb_send_keys(
                &id,
                &kb,
                &slots,
                move |c| {
                    c.rapid_trigger = target;
                    if target {
                        c.rt_press_um10 = c.rt_press_um10.max(floor).min(250);
                        c.rt_release_um10 = c.rt_release_um10.max(floor).min(250);
                        if c.rt_press_um10 == floor && p > floor {
                            c.rt_press_um10 = p;
                        }
                        if c.rt_release_um10 == floor && r > floor {
                            c.rt_release_um10 = r;
                        }
                    }
                },
                cx,
            );
        }
    }

    /// `scoped = false` always writes globally (Overview presets).
    pub(super) fn kb_apply_preset(
        &mut self,
        ap: u16,
        rt: bool,
        rt_val: u16,
        scoped: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let step = kb.travel_step_um10.max(1);
        let ap = ap.clamp(kb.min_travel_um10.max(step), kb.max_travel_um10.max(step));
        let rv = rt_val.max(step).max(10);
        let (slots, explicit) = self.kb_scope_slots(&kb);
        if scoped && explicit {
            self.kb_send_keys(
                &id,
                &kb,
                &slots,
                move |c| {
                    c.actuation_um10 = ap;
                    c.release_um10 = ap;
                    c.rapid_trigger = rt;
                    if rt {
                        c.rt_press_um10 = rv;
                        c.rt_release_um10 = rv;
                    }
                },
                cx,
            );
        } else {
            self.send(
                DeviceCommand::KbSetGlobalActuation {
                    device_id: id.clone(),
                    actuation_um10: ap,
                },
                cx,
            );
            self.send(
                DeviceCommand::KbSetGlobalRapidTrigger {
                    device_id: id,
                    enabled: rt,
                    press_um10: rv,
                    release_um10: rv,
                },
                cx,
            );
        }
    }

    /// Main (`side = false`) or side-edge (`side = true`) lighting write.
    pub(super) fn kb_set_rgb_target(
        &mut self,
        side: bool,
        f: impl FnOnce(&mut KeyboardRgbState),
        cx: &mut Context<Self>,
    ) {
        if !side {
            self.kb_set_rgb(f, cx);
            return;
        }
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let Some(cur) = kb.side_rgb else {
            return;
        };
        let mut rgb = cur;
        f(&mut rgb);
        if rgb != cur {
            self.send(DeviceCommand::KbSetSideRgb { device_id: id, rgb }, cx);
        }
    }

    // ── Shared Interactive Studio V2 Keyboard Slider ─────────────────────────

    pub(super) fn v2_kb_slider_row(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        value_txt: impl Into<SharedString>,
        spec: SliderSpec,
        p: StudioPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let SliderSpec {
            which,
            value,
            min,
            max,
            step,
        } = spec;
        let frac = ((value - min) / (max - min).max(0.0001)).clamp(0.0, 1.0);
        let bounds_cell = self.kb_slider_bounds.clone();
        let idx = which as usize;

        let apply_at = move |this: &mut Self, x: Pixels, cx: &mut Context<Self>| {
            let Some(b) = this.kb_slider_bounds.borrow()[idx] else {
                return;
            };
            let w = f32::from(b.size.width).max(1.0);
            let t = ((f32::from(x) - f32::from(b.origin.x)) / w).clamp(0.0, 1.0);
            let raw = min + t * (max - min);
            let v = ((raw / step).round() * step).clamp(min, max);
            this.v2_apply_kb_slider(which, v, cx);
        };

        // Lighting reports only a handful of levels. Glide between these even
        // during a drag, while continuous travel sliders follow the pointer directly.
        let stepped = matches!(
            which,
            KbSlider::Brightness | KbSlider::Speed | KbSlider::SideBrightness
        );
        let direct = !stepped
            && self.studio.kb_he_slider_dragging == Some(which)
            && self.studio.slider_moved;
        let bar = div()
            .id(id)
            .relative()
            .w_full()
            .h(px(22.0))
            .cursor_ew_resize()
            .flex()
            .items_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.studio.kb_he_slider_dragging = Some(which);
                    this.studio.slider_moved = false;
                    apply_at(this, ev.position.x, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if this.studio.kb_he_slider_dragging == Some(which) {
                    this.studio.slider_moved = true;
                    apply_at(this, ev.position.x, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if this.studio.kb_he_slider_dragging == Some(which) {
                        this.studio.kb_he_slider_dragging = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    if this.studio.kb_he_slider_dragging == Some(which) {
                        this.studio.kb_he_slider_dragging = None;
                        cx.notify();
                    }
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        bounds_cell.borrow_mut()[idx] = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(slider_track(id, frac, direct, 16., p));

        let v_down = (value - step).clamp(min, max);
        let v_up = (value + step).clamp(min, max);
        let value_str: SharedString = value_txt.into();

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(s_label(label, 12.5, p.ink).font_weight(FontWeight::MEDIUM))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id((id, 1usize))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(6.0))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.ctrl_edge)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.v2_apply_kb_slider(which, v_down, cx);
                                    }))
                                    .child(s_label("−", 12.0, p.ink)),
                            )
                            .child(
                                self.kb_rolls
                                    .roll_text(
                                        "v2-kb-value",
                                        which as u8,
                                        &value_str,
                                        direct,
                                        12.0,
                                        FontWeight::SEMIBOLD,
                                        p.deep,
                                    )
                                    .min_w(px(52.0))
                                    .justify_center(),
                            )
                            .child(
                                div()
                                    .id((id, 2usize))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(6.0))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.ctrl_edge)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.v2_apply_kb_slider(which, v_up, cx);
                                    }))
                                    .child(s_label("+", 12.0, p.ink)),
                            ),
                    ),
            )
            .child(bar)
            .into_any_element()
    }

    fn v2_apply_kb_slider(&mut self, which: KbSlider, v: f32, cx: &mut Context<Self>) {
        match which {
            KbSlider::DksTravel => {
                let Some((id, kb)) = self.kb_live(cx) else {
                    return;
                };
                if self.kb_selection.len() != 1 {
                    return;
                }
                let slot = self.kb_selection[0];
                let mut dks = kb_dks_config_for(&kb, slot);
                dks.dynamic_travel_um10 = v.round().max(10.0) as u16;
                self.send(
                    DeviceCommand::KbSetDks {
                        device_id: id,
                        matrix_index: slot,
                        config: dks,
                    },
                    cx,
                );
            }
            KbSlider::MtTime => {
                let Some((id, kb)) = self.kb_live(cx) else {
                    return;
                };
                if self.kb_selection.len() != 1 {
                    return;
                }
                let slot = self.kb_selection[0];
                let mut mt = kb_mt_config_for(&kb, slot);
                mt.hold_ms = (((v.round() as u16) + 5) / 10 * 10).clamp(50, 1000);
                self.send(
                    DeviceCommand::KbSetModTap {
                        device_id: id,
                        matrix_index: slot,
                        config: mt,
                    },
                    cx,
                );
            }
            KbSlider::Brightness => {
                let (max_b, static_mode) = self
                    .kb_live(cx)
                    .map(|(_, kb)| (kb.max_brightness, kb.static_rgb_mode()))
                    .unwrap_or((4, 1));
                let lv = v.round().clamp(0.0, max_b as f32) as u8;
                self.kb_set_rgb(
                    |r| {
                        r.brightness = lv;
                        if lv > 0 && r.mode == 0 {
                            r.mode = static_mode;
                        }
                    },
                    cx,
                );
            }
            KbSlider::Speed => {
                let (min_s, max_s) = self
                    .kb_live(cx)
                    .map(|(_, kb)| (kb.min_speed, kb.max_speed))
                    .unwrap_or((0, 4));
                let lv = v.round().clamp(min_s as f32, max_s as f32) as u8;
                self.kb_set_rgb(|r| r.speed = lv, cx);
            }
            KbSlider::SideBrightness => {
                let lv = v.round().clamp(0.0, 4.0) as u8;
                self.kb_set_rgb_target(true, |r| r.brightness = lv, cx);
            }
            KbSlider::Actuation
            | KbSlider::Release
            | KbSlider::RtPress
            | KbSlider::RtRelease
            | KbSlider::DzBottom
            | KbSlider::DzTop => {
                self.studio.kb_preset_idx = None;
                self.kb_set_param(which, v.round().max(0.0) as u16, cx);
            }
        }
    }
}
