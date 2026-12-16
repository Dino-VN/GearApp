//! Flagship Keyboard Studio — 2.5D interactive Hall Effect map with multi-select,
//! live switch cross-section, real drag sliders, Live-RGB preview and a visual
//! remapper for **Akko MOD 007 HE (75%)** and **MonsGeek FUN60 PRO (60%)**.
//!
//! Pure UI layer: every hardware change goes through the existing
//! `DeviceCommand::Kb*` pipeline (`GearAppView::send`), so HID driver logic and
//! `KeyboardState` stay untouched.

use super::*;
use gpui::{
    Background, BoxShadow, ClickEvent, ElementId, MouseDownEvent, MouseMoveEvent, Stateful, canvas, linear_color_stop,
    linear_gradient, relative,
};

use crate::device::{KeyboardLayoutKind, KeyboardRgbState, MagneticKeyConfig};
use crate::keyboard_ui::{self as kui, KeyCapDef, SwitchViz, ba, wa};

// ── UI state types ───────────────────────────────────────────────────────────

/// Every draggable slider in the keyboard studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KbSlider {
    Actuation = 0,
    RtPress = 1,
    RtRelease = 2,
    DzBottom = 3,
    DzTop = 4,
    Brightness = 5,
    Speed = 6,
    SideBrightness = 7,
    SideSpeed = 8,
    DksTravel = 9,
    MtTime = 10,
}

/// Active slider drag (value domain + snapping step).
#[derive(Clone, Copy, Debug)]
pub struct KbDrag {
    which: KbSlider,
    min: f32,
    max: f32,
    step: f32,
}

/// Painted track bounds per [`KbSlider`] (captured during prepaint).
pub type KbSliderBounds = Rc<RefCell<[Option<Bounds<Pixels>>; 11]>>;

/// One odometer readout: previous → current text of a value pill.
#[derive(Clone, Debug, Default)]
struct KbRoll {
    from: String,
    to: String,
    num: f32,
    epoch: usize,
    dir: f32,
}

/// Previous → current value of every keyboard slider pill, so +/− clicks
/// and drags roll digits exactly like the mouse DPI readout.
#[derive(Default)]
pub struct KbRolls(RefCell<std::collections::HashMap<u8, KbRoll>>);

impl KbRolls {
    /// Leading number of a pill text (`"2.00 mm"` → 2.0, `"4/4"` → 4.0).
    fn lead_num(t: &str) -> f32 {
        let s: String = t.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        s.parse().unwrap_or(0.0)
    }

    fn track(&self, key: u8, text: &str) -> KbRoll {
        let num = Self::lead_num(text);
        let mut m = self.0.borrow_mut();
        let r = m.entry(key).or_insert_with(|| KbRoll { from: text.into(), to: text.into(), num, epoch: 0, dir: 1.0 });
        if r.to != text {
            r.dir = if num >= r.num { 1.0 } else { -1.0 };
            r.from = std::mem::replace(&mut r.to, text.to_string());
            r.num = num;
            r.epoch = r.epoch.wrapping_add(1);
        }
        r.clone()
    }

    /// Forget history (device switch) so the next frame renders statically.
    pub fn reset(&self) {
        self.0.borrow_mut().clear();
    }
}

/// [`value_pill`] whose text rolls digit-by-digit on change (shared odometer).
fn value_pill_roll(salt: usize, r: &KbRoll, tint: Rgba) -> Div {
    div()
        .flex_none()
        .h(px(23.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .rounded(px(6.0))
        .bg(tint.alpha(0.12))
        .border_1()
        .border_color(tint.alpha(0.32))
        .child(rolling_str(
            "kb-pill-roll",
            salt,
            &r.from,
            &r.to,
            r.epoch,
            r.dir,
            12.0,
            FontWeight::SEMIBOLD,
            kui::lighten(tint, 0.35),
        ))
}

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
    fn band(self) -> Option<(f32, f32)> {
        self.mixed().then_some((self.lo as f32, self.hi as f32))
    }
    fn text(self) -> String {
        kui::format_mm_range(self.lo, self.hi)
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
    dzb: Span,
    dzt: Span,
}

fn scope_stats(kb: &KeyboardState, slots: &[u8]) -> ScopeStats {
    let cfg = |s: u8| kb.keys.get(s as usize).copied().unwrap_or_default();
    let first = slots.first().map(|&s| cfg(s)).unwrap_or_else(|| kb.primary_key());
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
        dzb: Span::of(first.bottom_deadzone_um10),
        dzt: Span::of(first.top_deadzone_um10),
    };
    for &s in slots {
        let c = cfg(s);
        st.count += 1;
        st.ap.add(c.actuation_um10);
        st.dzb.add(c.bottom_deadzone_um10);
        st.dzt.add(c.top_deadzone_um10);
        if c.rapid_trigger {
            st.rt_on += 1;
            st.rtp.add(c.rt_press_um10);
            st.rtr.add(c.rt_release_um10);
        }
    }
    st
}

/// Board rendering flavour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoardMode {
    /// Hall Effect map: heat bars, travel numbers, RT / SOCD markers, multi-select.
    Travel,
    /// Live-RGB frame (non-interactive, pure lighting preview).
    Lighting,
    /// Neutral caps showing the active layer's bindings, single-key selection.
    Keymap,
    /// Non-interactive heatmap thumbnail (Overview).
    Mini,
}

/// Quick-select chip groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuickSel {
    All,
    Wasd,
    Digits,
    Arrows,
}

const ORANGE: Rgba = Rgba {
    r: 0xf5 as f32 / 255.0,
    g: 0x9e as f32 / 255.0,
    b: 0x0b as f32 / 255.0,
    a: 1.0,
};

fn quick_slots(kb: &KeyboardState, q: QuickSel) -> Vec<u8> {
    match q {
        QuickSel::All => Vec::new(),
        QuickSel::Wasd => kui::slots_for_hid(kb, &[26, 4, 22, 7]),
        QuickSel::Digits => kui::slots_for_hid(kb, &[30, 31, 32, 33, 34]),
        QuickSel::Arrows => kui::slots_for_hid(kb, &[82, 80, 81, 79]),
    }
}

fn same_set(a: &[u8], b: &[u8]) -> bool {
    let mut x = a.to_vec();
    let mut y = b.to_vec();
    x.sort_unstable();
    y.sort_unstable();
    x == y
}

fn mm1(um10: f32) -> String {
    format!("{:.1}", um10 / 100.0)
}

// ── Small presentational helpers ─────────────────────────────────────────────

fn chip(id: impl Into<ElementId>, text: impl Into<SharedString>, active: bool) -> Stateful<Div> {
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

fn value_pill(text: impl Into<SharedString>, tint: Rgba) -> Div {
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

fn card_title(title: impl Into<SharedString>, sub: Option<String>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .min_w(px(0.0))
        .child(section_heading(title))
        .when_some(sub, |d, s| d.child(label(s, 11.5, TEXT_3)))
}

fn legend_item(swatch: Div, text: String) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .child(swatch)
        .child(label(text, 11.0, TEXT_3).whitespace_nowrap())
}

fn vrule() -> Div {
    div().w(px(1.0)).flex_none().self_stretch().bg(HAIRLINE)
}

// ── Handlers ─────────────────────────────────────────────────────────────────

impl GearAppView {
    /// Live `(device_id, KeyboardState)` of the selected device (post-optimistic).
    fn kb_live(&self, cx: &App) -> Option<(String, KeyboardState)> {
        let core = self.core.read(cx);
        let d = core.selected_device()?;
        d.keyboard.clone().map(|k| (d.id.clone(), k))
    }

    /// `(slots, explicit)`: the multi-selection, or every key when empty.
    fn kb_scope_slots(&self, kb: &KeyboardState) -> (Vec<u8>, bool) {
        let all = kui::layout_slots(kb);
        let sel: Vec<u8> = self
            .kb_selection
            .iter()
            .copied()
            .filter(|s| all.contains(s))
            .collect();
        if sel.is_empty() { (all, false) } else { (sel, true) }
    }

    fn kb_click_key(&mut self, slot: u8, additive: bool, cx: &mut Context<Self>) {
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

    fn kb_send_keys(
        &mut self,
        id: &str,
        kb: &KeyboardState,
        slots: &[u8],
        f: impl Fn(&mut MagneticKeyConfig),
        cx: &mut Context<Self>,
    ) {
        for &s in slots {
            let cur = kb.keys.get(s as usize).copied().unwrap_or_default();
            let mut next = cur;
            f(&mut next);
            if next != cur {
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
    }

    /// Apply a travel parameter (in `0.01 mm`) to the current scope.
    fn kb_set_param(&mut self, which: KbSlider, raw: u16, cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let step = kb.travel_step_um10.max(1) as u32;
        let snap = |v: u16| (((v as u32 + step / 2) / step) * step) as u16;
        let (slots, explicit) = self.kb_scope_slots(&kb);
        let per_key = explicit && kb.per_key_magnetism_supported;
        let st = scope_stats(&kb, &slots);
        match which {
            KbSlider::Actuation => {
                let lo = kb.min_travel_um10.max(step as u16);
                let v = snap(raw).clamp(lo, kb.max_travel_um10.max(lo));
                if per_key {
                    self.kb_send_keys(&id, &kb, &slots, |c| c.actuation_um10 = v, cx);
                } else if st.ap.mixed() || st.ap.lo != v {
                    self.send(
                        DeviceCommand::KbSetGlobalActuation {
                            device_id: id,
                            actuation_um10: v,
                        },
                        cx,
                    );
                }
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
                let use_global = !kb.per_key_magnetism_supported || (!explicit && st.rt_on == st.count);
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
                    let (b, t) = if bottom { (v, st.dzt.lo) } else { (st.dzb.lo, v) };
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

    fn kb_set_rgb(&mut self, f: impl FnOnce(&mut KeyboardRgbState), cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let mut rgb = kb.rgb;
        f(&mut rgb);
        if rgb != kb.rgb {
            self.send(DeviceCommand::KbSetRgb { device_id: id, rgb }, cx);
        }
    }

    fn kb_apply_slider(&mut self, which: KbSlider, v: f32, cx: &mut Context<Self>) {
        match which {
            KbSlider::Brightness => {
                let (max_b, is_rk) = self
                    .kb_live(cx)
                    .map(|(_, kb)| (kb.max_brightness, kb.proto == KeyboardProtocol::RoyalKludge))
                    .unwrap_or((4, false));
                let lv = v.round().clamp(0.0, max_b as f32) as u8;
                self.kb_set_rgb(
                    |r| {
                        r.brightness = lv;
                        if is_rk && lv > 0 && r.mode == 0 {
                            r.mode = 17; // Steady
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
            KbSlider::SideSpeed => {
                let lv = v.round().clamp(0.0, 4.0) as u8;
                self.kb_set_rgb_target(true, |r| r.speed = lv, cx);
            }
            KbSlider::DksTravel => {
                let tv = v.round().max(0.0) as u16;
                self.kb_adv_update(|d| d.dks.dynamic_travel_um10 = tv, cx);
            }
            KbSlider::MtTime => {
                let ms = ((v.round().max(0.0) as u16 + 5) / 10) * 10;
                self.kb_adv_update(|d| d.mt.hold_ms = ms, cx);
            }
            _ => self.kb_set_param(which, v.round().max(0.0) as u16, cx),
        }
    }

    fn kb_slider_at(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(d) = self.kb_slider_drag else {
            return;
        };
        let bounds = self.kb_slider_bounds.borrow()[d.which as usize];
        let Some(b) = bounds else {
            return;
        };
        let w = f32::from(b.size.width).max(1.0);
        let t = ((f32::from(x) - f32::from(b.origin.x)) / w).clamp(0.0, 1.0);
        let raw = d.min + t * (d.max - d.min);
        let v = ((raw / d.step).round() * d.step).clamp(d.min, d.max);
        self.kb_apply_slider(d.which, v, cx);
    }

    fn kb_toggle_rt(&mut self, cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let (slots, explicit) = self.kb_scope_slots(&kb);
        let st = scope_stats(&kb, &slots);
        let target = st.rt_on < st.count;
        let floor = 10u16.max(kb.travel_step_um10);
        let base = st.rt_first.unwrap_or(st.first);
        if !explicit || !kb.per_key_magnetism_supported {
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
            let (p, r) = (base.rt_press_um10.max(floor), base.rt_release_um10.max(floor));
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
    fn kb_apply_preset(&mut self, ap: u16, rt: bool, rt_val: u16, scoped: bool, cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let step = kb.travel_step_um10.max(1);
        let ap = ap.clamp(kb.min_travel_um10.max(step), kb.max_travel_um10.max(step));
        let rv = rt_val.max(step).max(10);
        let (slots, explicit) = self.kb_scope_slots(&kb);
        if scoped && explicit && kb.per_key_magnetism_supported {
            self.kb_send_keys(
                &id,
                &kb,
                &slots,
                move |c| {
                    c.actuation_um10 = ap;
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

    /// Tab root that keeps slider drags alive while the pointer roams the page.
    fn kb_drag_root(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .w_full()
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.kb_slider_drag.is_some() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.kb_slider_at(ev.position.x, cx);
                    } else {
                        this.kb_slider_drag = None;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.kb_slider_drag.take().is_some() {
                        cx.notify();
                    }
                }),
            )
    }

    // ── Slider ───────────────────────────────────────────────────────────────

    /// Real drag slider: recessed rail with ticks, glowing fill, optional mixed
    /// range band, glowing thumb and −/+ steppers (Shift = ×5).
    #[allow(clippy::too_many_arguments)]
    fn kb_slider(
        &self,
        which: KbSlider,
        value: f32,
        band: Option<(f32, f32)>,
        (min, max, step, nudge): (f32, f32, f32, f32),
        ticks: &[f32],
        enabled: bool,
        tint: Rgba,
        cx: &mut Context<Self>,
    ) -> Div {
        let span = (max - min).max(0.0001);
        let t = ((value - min) / span).clamp(0.0, 1.0);
        let ix = which as usize;
        let dragging = enabled && self.kb_slider_drag.is_some_and(|d| d.which == which);
        let tint = if enabled { tint } else { TEXT_DISABLED };
        let bounds_ref = self.kb_slider_bounds.clone();
        let tick_ts: Vec<f32> = ticks.iter().map(|&tv| ((tv - min) / span).clamp(0.0, 1.0)).collect();
        let knob = if enabled { rgb(0xf4f7fb) } else { rgb(0x5a606c) };
        let thumb = if dragging { 18.0 } else { 16.0 };
        let mut track = div()
            .id(("kb-slider", ix))
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h(px(22.0))
            .child(
                canvas(
                    move |b, _, _| {
                        bounds_ref.borrow_mut()[ix] = Some(b);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(8.5))
                    .h(px(5.0))
                    .rounded_full()
                    .bg(kui::PLATE)
                    .border_1()
                    .border_color(wa(0.06)),
            )
            .when_some(band, |d, (lo, hi)| {
                let a = ((lo - min) / span).clamp(0.0, 1.0);
                let b = ((hi - min) / span).clamp(0.0, 1.0);
                d.child(
                    div()
                        .absolute()
                        .top(px(5.0))
                        .h(px(12.0))
                        .left(relative(a))
                        .w(relative((b - a).max(0.01)))
                        .rounded(px(4.0))
                        .bg(tint.alpha(0.16))
                        .border_1()
                        .border_color(tint.alpha(0.40)),
                )
            })
            // Fill, ticks and thumb glide on a critically-damped spring (stiff
            // while dragging so the thumb tracks the cursor, softer on +/−,
            // presets and chips) — same feel as the mouse DPI slider.
            .child(glide(
                ("kb-slider-glide", ix),
                t,
                if dragging { 2400.0 } else { 420.0 },
                div().absolute().inset_0(),
                move |el, p| {
                    let p = p.clamp(0.0, 1.0);
                    el.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(8.5))
                            .h(px(5.0))
                            .w(relative(p))
                            .rounded_full()
                            .bg(linear_gradient(
                                90.0,
                                linear_color_stop(tint.alpha(0.45), 0.0),
                                linear_color_stop(tint, 1.0),
                            ))
                            .shadow(vec![
                                BoxShadow::new(px(0.0), px(0.0), tint.alpha(0.45).into()).blur_radius(px(6.0)),
                            ]),
                    )
                    .children(tick_ts.into_iter().map(|tt| {
                        div()
                            .absolute()
                            .top(px(5.0))
                            .h(px(12.0))
                            .left(relative(tt))
                            .w(px(1.0))
                            .bg(wa(if tt <= p + 0.001 { 0.30 } else { 0.13 }))
                    }))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(relative(p))
                            .w(px(0.0))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(-thumb * 0.5))
                                    .top(px(11.0 - thumb * 0.5))
                                    .size(px(thumb))
                                    .rounded_full()
                                    .bg(knob)
                                    .border_2()
                                    .border_color(tint)
                                    .shadow(vec![
                                        BoxShadow::new(px(0.0), px(1.0), ba(0.55).into()).blur_radius(px(3.0)),
                                        BoxShadow::new(
                                            px(0.0),
                                            px(0.0),
                                            tint.alpha(if dragging { 0.75 } else { 0.45 }).into(),
                                        )
                                        .blur_radius(px(if dragging { 16.0 } else { 9.0 })),
                                    ]),
                            ),
                    )
                },
            ));
        if enabled {
            track = track
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        this.kb_slider_drag = Some(KbDrag { which, min, max, step });
                        this.kb_slider_at(ev.position.x, cx);
                        cx.notify();
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                    if this.kb_slider_drag.is_some() && ev.pressed_button == Some(MouseButton::Left) {
                        this.kb_slider_at(ev.position.x, cx);
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        if this.kb_slider_drag.take().is_some() {
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        if this.kb_slider_drag.take().is_some() {
                            cx.notify();
                        }
                    }),
                );
        }
        let stepper = |sid: &'static str, glyph: &'static str, delta: f32| {
            let mut el = div()
                .id((sid, ix))
                .size(px(22.0))
                .flex_none()
                .rounded(px(6.0))
                .bg(WELL)
                .border_1()
                .border_color(HAIRLINE)
                .flex()
                .items_center()
                .justify_center()
                .child(label(glyph, 13.0, if enabled { TEXT_2 } else { TEXT_DISABLED }));
            if enabled {
                el = el
                    .cursor_pointer()
                    .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        let mult = if ev.modifiers().shift { 5.0 } else { 1.0 };
                        let nv = (value + delta * mult).clamp(min, max);
                        this.kb_apply_slider(which, nv, cx);
                    }));
            }
            el
        };
        let dec = stepper("kb-slider-dec", "−", -nudge);
        let inc = stepper("kb-slider-inc", "+", nudge);
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(dec)
            .child(track)
            .child(inc)
    }

    /// Title row (`title` · rolling value pill) above a slider.
    fn kb_slider_block(
        &self,
        which: KbSlider,
        title: String,
        value_text: String,
        tint: Rgba,
        slider: Div,
        right: Option<AnyElement>,
    ) -> Div {
        let roll = self.kb_rolls.track(which as u8, &value_text);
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
                    .gap(px(8.0))
                    .child(label(title, 12.0, TEXT_2).font_weight(FontWeight::MEDIUM).truncate())
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.0))
                            .when_some(right, |d, r| d.child(r))
                            .child(value_pill_roll(which as usize, &roll, tint)),
                    ),
            )
            .child(slider)
    }
}

// ── 2.5D interactive board ───────────────────────────────────────────────────

impl GearAppView {
    /// CNC-cased 2.5D keyboard with two-tone sculpted caps. `outer_w` is the
    /// full chassis width; the 1U size is solved so every row spans flush.
    #[allow(clippy::too_many_arguments)]
    fn kb_board(
        &self,
        kb: &KeyboardState,
        mode: BoardMode,
        outer_w: f32,
        key_ratio: f32,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = kui::layout_rows(kb);
        let is_75 = kb.layout == KeyboardLayoutKind::Layout75;
        let s = (outer_w / 820.0).clamp(0.3, 1.6);
        let case_pad = (10.0 * s).max(5.0);
        let plate_pad = (6.0 * s).max(3.0);
        let lip = (4.0 * s).max(2.5);
        let gap = (4.0 * s).clamp(1.5, 5.5);
        let inner = outer_w - 2.0 * (case_pad + plate_pad) - 2.0;
        let m = kui::board_metrics(rows, inner, gap, key_ratio);
        let n_rows = (rows.len().max(2) - 1) as f32;
        let travel_max = kb.max_travel_um10.max(100) as f32;
        let disabled_lbl = i18n::tr(lang, "buttons.bind_disabled");
        let legend_sz = (m.unit * 0.25).clamp(7.0, 14.0);
        let num_sz = (m.unit * 0.205).clamp(7.0, 11.5);
        let show_text = m.unit >= 22.0;
        let show_num = mode == BoardMode::Travel && m.unit >= 30.0;
        let radius = (m.unit * 0.13).clamp(2.0, 7.5);
        let lip_k = (m.key_h * 0.12).max(2.0);
        let inset = (m.unit * 0.07).max(1.2);
        let per_key_paint = mode == BoardMode::Lighting && kb.supports_per_key_rgb && kb.rgb.mode == 14;
        let interactive = matches!(mode, BoardMode::Travel | BoardMode::Keymap) || per_key_paint;

        let mut row_els: Vec<AnyElement> = Vec::with_capacity(rows.len());
        for (r_ix, row) in rows.iter().enumerate() {
            let mut row_div = div()
                .w(px(m.board_w))
                .flex()
                .items_center()
                .gap(px(gap));
            let mut x = 0.0_f32;
            for cap in row.iter() {
                x += cap.gap_before_u * m.unit;
                let kw = kui::key_width(cap, &m);
                let xf = (x + kw * 0.5) / m.board_w.max(1.0);
                x += kw + gap;
                let key = self.kb_board_key(
                    kb,
                    cap,
                    mode,
                    (kw, m.key_h),
                    (xf, r_ix as f32 / n_rows),
                    KeyDims {
                        s,
                        radius,
                        lip_k,
                        inset,
                        legend_sz,
                        num_sz,
                        show_text,
                        show_num,
                        travel_max,
                    },
                    &disabled_lbl,
                );
                let key = key.when(cap.gap_before_u > 0.0, |d| d.ml(px(cap.gap_before_u * m.unit)));
                if interactive {
                    let slot = cap.slot;
                    let prefix = match mode {
                        BoardMode::Travel => "kb-he-key",
                        BoardMode::Lighting => "kb-pk-key",
                        _ => "kb-km-key",
                    };
                    row_div = row_div.child(
                        key.id((prefix, slot as usize)).cursor_pointer().on_click(cx.listener(
                            move |this, ev: &ClickEvent, _, cx| {
                                if mode == BoardMode::Travel {
                                    let md = ev.modifiers();
                                    this.kb_click_key(slot, md.shift || md.platform || md.control, cx);
                                } else if mode == BoardMode::Lighting {
                                    this.kb_toggle_per_key(slot, cx);
                                } else {
                                    this.kb_remap_slot = slot;
                                    cx.notify();
                                }
                            },
                        )),
                    );
                } else {
                    row_div = row_div.child(key);
                }
            }
            if is_75 && r_ix == 0 {
                row_div = row_div.child(div().flex_1()).child(kui::rotary_knob(m.key_h));
            }
            row_els.push(row_div.into_any_element());
        }

        let ambient = kui::rgb_ambient_for(kb);
        let amb_k = if mode == BoardMode::Lighting { 0.30 } else if mode == BoardMode::Keymap { 0.05 } else { 0.12 };
        let plate_bg: Background = match ambient {
            Some((tint, ti)) => linear_gradient(
                180.0,
                linear_color_stop(kui::PLATE, 0.0),
                linear_color_stop(kui::mix(kui::PLATE, tint, amb_k * ti), 1.0),
            ),
            None => kui::PLATE.into(),
        };
        let plate = div()
            .w(px(m.board_w + 2.0 * plate_pad))
            .p(px(plate_pad))
            .rounded(px(6.0 * s.max(0.6)))
            .bg(plate_bg)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(2.0 * s), ba(0.92).into())
                    .blur_radius(px(5.0 * s))
                    .inset(),
            ])
            .flex()
            .flex_col()
            .gap(px(gap))
            .children(row_els);

        let case = div()
            .relative()
            .p(px(case_pad))
            .rounded(px(12.0 * s.max(0.5)))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(kui::CASE_TOP, 0.0),
                linear_color_stop(kui::CASE_BOTTOM, 1.0),
            ))
            .border_1()
            .border_color(wa(0.06))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(14.0 * s))
                    .right(px(14.0 * s))
                    .h(px(1.0))
                    .bg(wa(0.14)),
            )
            .child(plate);

        let mut shadows = vec![
            BoxShadow::new(px(0.0), px(16.0 * s), ba(0.60).into())
                .blur_radius(px(30.0 * s))
                .spread_radius(px(-8.0 * s)),
            BoxShadow::new(px(0.0), px(3.0 * s), ba(0.55).into()).blur_radius(px(7.0 * s)),
        ];
        if let Some((tint, ti)) = ambient {
            let k = if mode == BoardMode::Lighting { 0.30 } else { 0.12 };
            shadows.push(
                BoxShadow::new(px(0.0), px(10.0 * s), tint.alpha(k * ti).into())
                    .blur_radius(px(40.0 * s))
                    .spread_radius(px(-6.0 * s)),
            );
        }
        div()
            .relative()
            .flex_none()
            .pb(px(lip))
            .rounded(px(13.0 * s.max(0.5)))
            .bg(kui::CASE_LIP)
            .shadow(shadows)
            .child(case)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn kb_board_key(
        &self,
        kb: &KeyboardState,
        cap: &KeyCapDef,
        mode: BoardMode,
        (kw, kh): (f32, f32),
        (xf, yf): (f32, f32),
        d: KeyDims,
        disabled_lbl: &str,
    ) -> Div {
        let slot = cap.slot;
        let cfg = kb.keys.get(slot as usize).copied().unwrap_or_default();
        let (face, skirt, legend_c) = kui::keycap_palette(cap);
        let mut face_top = kui::lighten(face, 0.07);
        let mut face_bot = face;
        let mut legend = legend_c.alpha(0.92);
        let mut border = wa(0.05);
        let mut shadows = vec![
            BoxShadow::new(px(0.0), px((1.3 * d.s).max(0.6)), ba(0.70).into())
                .blur_radius(px((2.6 * d.s).max(1.0))),
        ];
        let mut text = cap.legend.to_string();
        let mut sub: Option<String> = None;
        let mut sub_col = TEXT_3;
        let mut corner: Option<String> = None;
        let mut corner_col = TEXT_3;
        let adv_tag = match cfg.mode {
            2 => Some("DKS"),
            3 => Some("MT"),
            4 | 5 => Some("TG"),
            _ => None,
        };
        let mut text_col_override: Option<Rgba> = None;
        let mut live_rgb: Option<(KeyboardRgbState, f32, f32)> = None;
        let selected;
        let is_socd = cfg.mode == 7;
        match mode {
            BoardMode::Travel | BoardMode::Mini => {
                selected = mode == BoardMode::Travel && self.kb_selection.contains(&slot);
                let is_default = cfg.actuation_um10 >= 200;
                if d.show_num {
                    sub = Some(kui::format_mm_compact(cfg.actuation_um10));
                    sub_col = if is_default {
                        TEXT_3.alpha(0.55)
                    } else {
                        kui::heat_color(cfg.actuation_um10)
                    };
                }
                if is_socd && !selected {
                    border = ORANGE.alpha(0.70);
                }
                if mode == BoardMode::Travel
                    && let Some(tag) = adv_tag
                {
                    corner = Some(tag.to_string());
                    corner_col = ADV_AMBER;
                    if !selected && !is_socd {
                        border = ADV_AMBER.alpha(0.50);
                    }
                }
            }
            BoardMode::Lighting => {
                selected = false;
                let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
                let is_static = if is_rk {
                    matches!(kb.rgb.mode, 0 | 14 | 17 | 20 | 21)
                } else {
                    matches!(kb.rgb.mode, 0 | 1 | 14)
                };
                let animated = !motion_disabled() && !is_static && kb.rgb.brightness > 0;
                if let Some((c, i)) = kui::key_rgb_for(kb, xf, yf, slot) {
                    if animated {
                        // Live overlay supplies the moving colour; keep a soft static glow.
                        legend = kui::mix(legend_c, kui::lighten(c, 0.35), 0.30 * i);
                        shadows.push(
                            BoxShadow::new(px(0.0), px(1.6 * d.s), c.alpha(0.30 * i).into())
                                .blur_radius(px(7.0 * d.s)),
                        );
                    } else {
                        face_top = kui::mix(face_top, c, 0.12 * i);
                        face_bot = kui::mix(face, c, 0.34 * i);
                        legend = kui::mix(legend_c, kui::lighten(c, 0.35), 0.55 * i);
                        shadows.push(
                            BoxShadow::new(px(0.0), px(1.6 * d.s), c.alpha(0.60 * i).into())
                                .blur_radius(px(7.0 * d.s)),
                        );
                    }
                }
                if animated {
                    live_rgb = Some((kb.rgb, xf, yf));
                }
            }
            BoardMode::Keymap => {
                selected = self.kb_remap_slot == slot;
                let def = layer_default(cap, self.kb_layer);
                let bound = layer_entry(kb, cap, self.kb_layer);
                if self.kb_layer == 1 {
                    if bound != [0, 0, 0, 0] {
                        text = kui::keymap_entry_label(bound, disabled_lbl);
                        text_col_override = Some(FN_VIOLET);
                        corner = Some(cap.legend.to_string());
                        if !selected {
                            border = FN_VIOLET.alpha(0.60);
                        }
                    } else {
                        legend = legend_c.alpha(0.38);
                    }
                } else if let Some(tag) = adv_tag {
                    // Advanced key (DKS / Mod-Tap / Toggle): the L0 entry mirrors
                    // its first action, so it is not shown as a plain remap.
                    corner = Some(tag.to_string());
                    corner_col = ADV_AMBER;
                    if !selected {
                        border = ADV_AMBER.alpha(0.55);
                    }
                } else if bound != def {
                    let is_off = bound == [0, 0, 0, 0];
                    text = if is_off {
                        "OFF".to_string()
                    } else {
                        kui::keymap_entry_label(bound, disabled_lbl)
                    };
                    text_col_override = Some(if is_off { CRITICAL } else { POSITIVE });
                    corner = Some(cap.legend.to_string());
                    if !selected {
                        border = if is_off { CRITICAL.alpha(0.55) } else { POSITIVE.alpha(0.55) };
                    }
                }
            }
        }
        if selected {
            border = ACCENT;
            face_top = kui::mix(face_top, ACCENT, 0.10);
            face_bot = kui::mix(face_bot, ACCENT, 0.18);
            shadows.push(
                BoxShadow::new(px(0.0), px(0.0), ACCENT.alpha(0.60).into())
                    .blur_radius(px(12.0 * d.s))
                    .spread_radius(px(0.5)),
            );
            legend = TEXT;
        }
        let chars = text.chars().count();
        let size = if chars > 5 {
            d.legend_sz * 0.62
        } else if chars > 3 {
            d.legend_sz * 0.78
        } else {
            d.legend_sz
        };
        let face_el = div()
            .absolute()
            .top(px(d.inset * 0.5))
            .left(px(d.inset))
            .right(px(d.inset))
            .bottom(px(d.lip_k))
            .rounded(px(d.radius * 0.8))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(face_top, 0.0),
                linear_color_stop(face_bot, 1.0),
            ))
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(0.0))
            .when_some(live_rgb, |el, (st, lx, ly)| {
                let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
                let rgb_cap = kb.supports_rgb_color;
                let max_b = kb.max_brightness;
                el.child(div().absolute().inset_0().with_animation(
                    ("kb-rgb-live", slot as usize),
                    Animation::new(Duration::from_millis(kui::rgb_period_ms(&st))).repeat(),
                    move |layer, p| {
                        let frame = if is_rk {
                            kui::key_rgb_rk_at(&st, rgb_cap, max_b, lx, ly, slot, p)
                        } else {
                            kui::key_rgb_at(&st, lx, ly, slot, p)
                        };
                        match frame {
                            Some((c, i)) => layer.bg(linear_gradient(
                                180.0,
                                linear_color_stop(c.alpha(0.12 * i), 0.0),
                                linear_color_stop(c.alpha(0.46 * i), 1.0),
                            )),
                            None => layer,
                        }
                    },
                ))
            })
            .when(d.show_text, |el| {
                el.child(
                    label(text, size, text_col_override.unwrap_or(legend))
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_nowrap()
                        .line_height(px(size * 1.15)),
                )
            })
            .when_some(sub, |el, t| {
                el.child(
                    label(t, d.num_sz, sub_col)
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(px(d.num_sz * 1.2)),
                )
            })
            .when(matches!(mode, BoardMode::Travel | BoardMode::Mini), |el| {
                let heat = kui::heat_color(cfg.actuation_um10);
                let sens = (1.0 - cfg.actuation_um10 as f32 / d.travel_max).clamp(0.08, 1.0);
                let a = if cfg.actuation_um10 >= 200 { 0.45 } else { 0.95 };
                el.child(
                    div()
                        .absolute()
                        .left(px(4.0 * d.s.max(0.6)))
                        .right(px(4.0 * d.s.max(0.6)))
                        .bottom(px((2.5 * d.s).max(1.2)))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(wa(0.05))
                        .child(
                            div()
                                .h_full()
                                .w(relative(sens))
                                .rounded_full()
                                .bg(heat.alpha(a))
                                .when(cfg.actuation_um10 < 200, |b| {
                                    b.shadow(vec![
                                        BoxShadow::new(px(0.0), px(0.0), heat.alpha(0.55).into())
                                            .blur_radius(px(4.0)),
                                    ])
                                }),
                        ),
                )
            });
        let dot = (5.0 * d.s).clamp(3.0, 6.5);
        div()
            .relative()
            .flex_none()
            .w(px(kw))
            .h(px(kh))
            .rounded(px(d.radius))
            .bg(skirt)
            .shadow(shadows)
            .child(face_el)
            .when(matches!(mode, BoardMode::Travel | BoardMode::Mini) && cfg.rapid_trigger, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(d.inset + 2.5 * d.s))
                        .right(px(d.inset + 2.5 * d.s))
                        .size(px(dot))
                        .rounded_full()
                        .bg(kui::RT_CYAN)
                        .shadow(vec![
                            BoxShadow::new(px(0.0), px(0.0), kui::RT_CYAN.alpha(0.8).into())
                                .blur_radius(px(5.0)),
                        ]),
                )
            })
            .when(matches!(mode, BoardMode::Travel | BoardMode::Mini) && is_socd, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(d.inset + 2.0 * d.s))
                        .left(px(d.inset + 2.5 * d.s))
                        .px(px(2.5 * d.s))
                        .h(px((9.0 * d.s).max(5.0)))
                        .rounded(px(2.0))
                        .bg(ORANGE)
                        .flex()
                        .items_center()
                        .when(d.s >= 0.9, |b| {
                            b.child(
                                label("S", (7.0 * d.s).min(9.0), rgb(0x1a1206))
                                    .font_weight(FontWeight::BOLD)
                                    .line_height(px(8.0 * d.s)),
                            )
                        }),
                )
            })
            .when_some(corner.filter(|_| d.show_text), |el, c| {
                el.child(
                    div()
                        .absolute()
                        .top(px(d.inset + 1.0))
                        .left(px(d.inset + 3.0))
                        .child(label(c, (d.num_sz * 0.85).max(7.0), corner_col).line_height(px(d.num_sz))),
                )
            })
    }

    // ── Map header, chips & legend ───────────────────────────────────────────

    fn kb_quick_chips(&self, kb: &KeyboardState, lang: &str, cx: &mut Context<Self>) -> Div {
        let mut items = vec![
            (QuickSel::All, i18n::tr(lang, "kb.sel_all")),
            (QuickSel::Wasd, "WASD".to_string()),
            (QuickSel::Digits, "1–5".to_string()),
        ];
        if kb.layout == KeyboardLayoutKind::Layout75 {
            items.push((QuickSel::Arrows, i18n::tr(lang, "kb.sel_arrows")));
        }
        let all_slots = kui::layout_slots(kb);
        let cur: Vec<u8> = self
            .kb_selection
            .iter()
            .copied()
            .filter(|s| all_slots.contains(s))
            .collect();
        let chips: Vec<AnyElement> = items
            .into_iter()
            .enumerate()
            .map(|(i, (q, text))| {
                let target = quick_slots(kb, q);
                let active = if q == QuickSel::All {
                    cur.is_empty()
                } else {
                    !cur.is_empty() && same_set(&cur, &target)
                };
                chip(("kb-quick-sel", i), text, active)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kb_selection = target.clone();
                        if let Some(&f) = target.first() {
                            this.kb_remap_slot = f;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        div().flex().items_center().gap(px(5.0)).children(chips)
    }

    fn kb_mag_preset_seg(&self, dev: &DeviceState, kb: &KeyboardState, w: f32, lang: &str, cx: &mut Context<Self>) -> Option<Div> {
        let cur = kb.mag_preset_mode?;
        let keys = [
            "kb.mag_short_comfort",
            "kb.mag_short_sensitive",
            "kb.mag_short_gaming",
            "kb.mag_short_custom",
        ];
        let pills: Vec<AnyElement> = keys
            .iter()
            .enumerate()
            .map(|(ix, k)| {
                let did = dev.id.clone();
                segment(("kb-yc-mag", ix), i18n::tr(lang, k), cur as usize == ix, true)
                    .text_size(px(11.5))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::KbSetMagPreset {
                                device_id: did.clone(),
                                preset: ix as u8,
                            },
                            cx,
                        );
                    }))
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.0))
                .child(label(i18n::tr(lang, "kb.mag_mode_short"), 11.5, TEXT_3).whitespace_nowrap())
                .child(
                    segmented_spring("spring-kb-yc-mag", Some((cur as usize).min(3)), 4, pills)
                        .w(px(w))
                        .flex_none(),
                ),
        )
    }

    fn kb_he_legend(&self, kb: &KeyboardState, lang: &str) -> Div {
        let hint = if kb.per_key_magnetism_supported {
            i18n::tr(lang, "kb.sel_hint")
        } else {
            i18n::tr(lang, "kb.mag_mode_fw_hint")
        };
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child(legend_item(
                        div()
                            .size(px(7.0))
                            .rounded_full()
                            .bg(kui::RT_CYAN)
                            .shadow(vec![
                                BoxShadow::new(px(0.0), px(0.0), kui::RT_CYAN.alpha(0.7).into())
                                    .blur_radius(px(4.0)),
                            ]),
                        i18n::tr(lang, "kb.legend_rt"),
                    ))
                    .child(legend_item(
                        div().w(px(9.0)).h(px(8.0)).rounded(px(2.0)).bg(ORANGE),
                        i18n::tr(lang, "kb.legend_socd"),
                    ))
                    .child(legend_item(
                        div().w(px(34.0)).h(px(3.0)).rounded_full().bg(linear_gradient(
                            90.0,
                            linear_color_stop(kui::RT_CYAN, 0.0),
                            linear_color_stop(kui::HEAT_DEFAULT, 1.0),
                        )),
                        i18n::tr(lang, "kb.legend_heat"),
                    ))
                    .child(legend_item(
                        div()
                            .size(px(10.0))
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(ACCENT)
                            .shadow(vec![
                                BoxShadow::new(px(0.0), px(0.0), ACCENT.alpha(0.6).into())
                                    .blur_radius(px(5.0)),
                            ]),
                        i18n::tr(lang, "kb.legend_selected"),
                    )),
            )
            .child(label(hint, 11.0, TEXT_3).truncate())
    }

    /// Hall Effect map card: scope header + chips + YC preset, 2.5D board, legend.
    fn kb_he_map_panel(&self, dev: &DeviceState, kb: &KeyboardState, geo: &MapGeo, lang: &str, cx: &mut Context<Self>) -> Div {
        let compact = geo.compact;
        let (slots, explicit) = self.kb_scope_slots(kb);
        let badge = if explicit {
            self.kb_pill(32, i18n::tr_fmt(lang, "kb.sel_count", &[("count", &slots.len().to_string())]), ACCENT)
        } else {
            self.kb_pill(32, i18n::tr_fmt(lang, "kb.sel_all_count", &[("count", &slots.len().to_string())]), TEXT_3)
        };
        let seg_w = if compact { 280.0 } else { 340.0 };
        let preset = self.kb_mag_preset_seg(dev, kb, seg_w, lang, cx);
        kb_map_shell(
            geo,
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w(px(0.0))
                            .child(section_heading(i18n::tr(lang, "kb.target_scope")).whitespace_nowrap())
                            .child(badge)
                            .child(div().w(px(1.0)).h(px(16.0)).bg(HAIRLINE))
                            .child(self.kb_quick_chips(kb, lang, cx)),
                    )
                    .when_some(preset, |d, p| d.child(p)),
            self.kb_board(kb, BoardMode::Travel, geo.bw, geo.k, lang, cx),
            self.kb_he_legend(kb, lang),
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct KeyDims {
    s: f32,
    radius: f32,
    lip_k: f32,
    inset: f32,
    legend_sz: f32,
    num_sz: f32,
    show_text: bool,
    show_num: bool,
    travel_max: f32,
}

// ── Hall Effect inspector ────────────────────────────────────────────────────

/// `(i18n key, actuation, rapid trigger, rt sensitivity)` quick presets.
const KB_PRESETS: [(&str, u16, bool, u16); 3] = [
    ("kb.preset_fps", 20, true, 10),
    ("kb.preset_gaming", 50, true, 30),
    ("kb.preset_typing", 200, false, 30),
];

fn preset_spec((_, ap, rt, _): (&str, u16, bool, u16)) -> String {
    if rt {
        format!("{}mm · RT", mm1(ap as f32))
    } else {
        format!("{}mm", mm1(ap as f32))
    }
}

fn preset_matches(st: &ScopeStats, (_, ap, rt, rv): (&str, u16, bool, u16)) -> bool {
    !st.ap.mixed()
        && st.ap.lo == ap
        && if rt {
            st.rt_on == st.count && !st.rtp.mixed() && st.rtp.lo == rv
        } else {
            st.rt_on == 0
        }
}

/// Fit the board inside `max_w × max_h`: prefer `k_pref` key ratio, then
/// flatten caps (down to 0.66) and finally narrow the chassis.
fn fit_board(kb: &KeyboardState, max_w: f32, max_h: f32, k_pref: f32) -> (f32, f32) {
    let height = |w: f32, k: f32| board_height(kb, w, k);
    let mut k = k_pref;
    while k > 0.66 && height(max_w, k) > max_h {
        k -= 0.01;
    }
    let mut w = max_w;
    while w > 420.0 && height(w, k) > max_h {
        w -= 8.0;
    }
    (w, k)
}

/// Rendered chassis height of [`GearAppView::kb_board`] at `w × k`.
fn board_height(kb: &KeyboardState, w: f32, k: f32) -> f32 {
    let rows = kui::layout_rows(kb);
    let n = rows.len() as f32;
    let s = (w / 820.0).clamp(0.3, 1.6);
    let gap = (4.0 * s).clamp(1.5, 5.5);
    let inner = w - 2.0 * ((10.0 * s).max(5.0) + (6.0 * s).max(3.0)) - 2.0;
    let m = kui::board_metrics(rows, inner, gap, k);
    n * m.key_h + (n - 1.0) * gap + 2.0 * ((10.0 * s).max(5.0) + (6.0 * s).max(3.0)) + (4.0 * s).max(2.5) + 2.0
}

/// Fixed chrome rows of every keyboard map card (header / legend).
const MAP_HEAD_H: f32 = 34.0;
const MAP_LEGEND_H: f32 = 18.0;
/// Compact inspector-dock content height (shared by Phím từ / Gán phím / Đèn RGB).
const KB_DOCK_CONTENT_H: f32 = 188.0;
/// Stage bottom-row height reserved below the map row.
const KB_STAGE_BOTTOM_H: f32 = 404.0;

/// Shared map geometry so the board has the exact same size and position on
/// every keyboard tab (Phím từ / Gán phím / Đèn RGB).
#[derive(Clone, Copy, Debug)]
struct MapGeo {
    compact: bool,
    gap: f32,
    avail_h: f32,
    /// Map card width (Stage: left column; Compact: full content width).
    map_w: f32,
    bw: f32,
    k: f32,
    /// Map card / top-row height.
    top_h: f32,
}

fn kb_map_geo(kb: &KeyboardState, viewport: Size<Pixels>) -> MapGeo {
    let compact = LayoutTier::from_viewport(viewport) == LayoutTier::Compact;
    let (content_w, avail_h) = kb_content_box(viewport);
    if compact {
        let chrome = 24.0 + MAP_HEAD_H + MAP_LEGEND_H + 18.0 + 2.0 + 4.0;
        let dock_h = 24.0 + 28.0 + 10.0 + KB_DOCK_CONTENT_H;
        let (bw, k) = fit_board(kb, (content_w - 24.0).min(820.0), avail_h - dock_h - 12.0 - chrome, 0.80);
        MapGeo { compact, gap: 12.0, avail_h, map_w: content_w, bw, k, top_h: (board_height(kb, bw, k) + chrome).ceil() }
    } else {
        let gap = 14.0;
        let side_w = ((content_w - gap) * 0.26).max(340.0);
        let map_w = content_w - gap - side_w;
        let chrome = 32.0 + MAP_HEAD_H + MAP_LEGEND_H + 24.0 + 2.0 + 4.0;
        let (bw, k) = fit_board(
            kb,
            (map_w - 32.0).min(1120.0),
            (avail_h - KB_STAGE_BOTTOM_H - gap - chrome).max(240.0),
            0.80,
        );
        MapGeo { compact, gap, avail_h, map_w, bw, k, top_h: (board_height(kb, bw, k) + chrome).ceil() }
    }
}

/// Common map card shell: fixed header row, board, fixed legend row.
fn kb_map_shell(geo: &MapGeo, head: Div, board: AnyElement, legend: Div) -> Div {
    panel()
        .p(px(if geo.compact { 12.0 } else { 16.0 }))
        .h(px(geo.top_h))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .overflow_hidden()
        .child(head.w_full().h(px(MAP_HEAD_H)).flex_none())
        .child(div().flex_none().child(board))
        .child(legend.w_full().h(px(MAP_LEGEND_H)).flex_none())
}

impl MapGeo {
    /// Stage bottom-row height: everything below the map row (fixed, so the
    /// page never scrolls; tall columns scroll internally).
    fn bottom_h(&self) -> f32 {
        (self.avail_h - self.top_h - self.gap).max(KB_STAGE_BOTTOM_H - 40.0).floor()
    }
}

/// Stage bottom-row card: scrolls internally instead of growing the page.
fn stage_col(id: &'static str) -> Stateful<Div> {
    panel()
        .id(id)
        .min_w(px(0.0))
        .min_h(px(0.0))
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .overflow_y_scroll()
}

impl GearAppView {
    fn kb_focus(&self, kb: &KeyboardState) -> (MagneticKeyConfig, String) {
        let (slots, explicit) = self.kb_scope_slots(kb);
        let slot = if explicit {
            slots[0]
        } else {
            kui::slots_for_hid(kb, &[26]).first().copied().unwrap_or(14)
        };
        let cfg = kb.keys.get(slot as usize).copied().unwrap_or_else(|| kb.primary_key());
        let name = kui::cap_for_slot(kb, slot)
            .map(|c| c.legend.to_string())
            .unwrap_or_else(|| format!("#{slot}"));
        (cfg, name)
    }

    /// Switch cross-section whose keycap/stem, actuation marker, RT bands and
    /// deadzones glide to new values (RT bands grow/shrink when toggled).
    fn kb_viz(&self, kb: &KeyboardState, focus: MagneticKeyConfig, w: f32, h: f32) -> AnyElement {
        let travel_max = kb.max_travel_um10.max(100);
        let rt = focus.rapid_trigger;
        let targets = vec![
            focus.actuation_um10 as f32,
            if rt { focus.rt_press_um10 as f32 } else { 0.0 },
            if rt { focus.rt_release_um10 as f32 } else { 0.0 },
            focus.bottom_deadzone_um10 as f32,
            focus.top_deadzone_um10 as f32,
        ];
        let um = |v: f32| v.round().max(0.0) as u16;
        glide_n("kb-viz-glide", targets, 320.0, move |v| {
            kui::switch_visualizer(
                SwitchViz {
                    travel_max,
                    actuation: um(v[0]),
                    rt_on: rt || v[1] >= 1.0 || v[2] >= 1.0,
                    rt_press: um(v[1]),
                    rt_release: um(v[2]),
                    dz_bottom: um(v[3]),
                    dz_top: um(v[4]),
                },
                w,
                h,
            )
        })
    }

    fn kb_travel_range(kb: &KeyboardState) -> (f32, f32, f32) {
        let step = kb.travel_step_um10.max(1);
        let lo = kb.min_travel_um10.max(step);
        let hi = kb.max_travel_um10.max(lo + step);
        (lo as f32, hi as f32, step as f32)
    }

    fn kb_actuation_section(
        &self,
        kb: &KeyboardState,
        st: &ScopeStats,
        focus: MagneticKeyConfig,
        compact: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let (lo, hi, step) = Self::kb_travel_range(kb);
        let ticks: Vec<f32> = (1..8).map(|i| i as f32 * 50.0).filter(|&t| t > lo && t < hi).collect();
        let value = if st.ap.mixed() { focus.actuation_um10 } else { st.ap.lo } as f32;
        let slider = self.kb_slider(
            KbSlider::Actuation,
            value,
            st.ap.band(),
            (lo, hi, step, step.max(5.0)),
            &ticks,
            true,
            ACCENT,
            cx,
        );
        let block_title = if compact {
            i18n::tr(lang, "kb.actuation_title")
        } else if self.kb_selection.is_empty() {
            i18n::tr_fmt(lang, "kb.sel_all_count", &[("count", &st.count.to_string())])
        } else {
            i18n::tr_fmt(lang, "kb.sel_count", &[("count", &st.count.to_string())])
        };
        let block = self.kb_slider_block(KbSlider::Actuation, block_title, st.ap.text(), ACCENT, slider, None);
        let dist = (!compact).then(|| {
            let slots = kui::layout_slots(kb);
            let total = slots.len().max(1) as f32;
            let mut buckets = [0usize; 4];
            for &s in &slots {
                let ap = kb.keys.get(s as usize).copied().unwrap_or_default().actuation_um10;
                let i = match ap {
                    0..=40 => 0,
                    41..=100 => 1,
                    101..=199 => 2,
                    _ => 3,
                };
                buckets[i] += 1;
            }
            let rows = [("kb.dist_ultra", 20u16), ("kb.dist_fast", 80), ("kb.dist_mid", 150), ("kb.dist_default", 200)];
            div()
                .w_full()
                .mt(px(4.0))
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(WELL)
                .border_1()
                .border_color(HAIRLINE)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(label(i18n::tr(lang, "kb.dist_title"), 11.5, TEXT_3))
                .children(rows.iter().enumerate().map(|(i, &(key, sample))| {
                    let c = if sample >= 200 { rgb(0x5b6475) } else { kui::heat_color(sample) };
                    let frac = (buckets[i] as f32 / total).clamp(0.0, 1.0);
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(div().w(px(112.0)).flex_none().child(label(i18n::tr(lang, key), 11.0, TEXT_2).truncate()))
                        .child(
                            div()
                                .flex_1()
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(rgb(0x1a1e26))
                                .child(glide(
                                    ("kb-dist-glide", i),
                                    frac,
                                    300.0,
                                    div().h_full().rounded(px(3.0)).bg(c),
                                    |el, p| el.w(relative(p.clamp(0.0, 1.0))),
                                )),
                        )
                        .child(
                            div()
                                .w(px(28.0))
                                .flex_none()
                                .flex()
                                .justify_end()
                                .child(label(buckets[i].to_string(), 11.0, if buckets[i] > 0 { TEXT } else { TEXT_3 })),
                        )
                }))
        });
        let quick: Vec<AnyElement> = [10u16, 20, 40, 100, 200]
            .iter()
            .enumerate()
            .map(|(i, &v)| {
                let v = v.clamp(lo as u16, hi as u16);
                chip(("kb-ap-quick", i), kui::format_mm_compact(v), !st.ap.mixed() && st.ap.lo == v)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kb_set_param(KbSlider::Actuation, v, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(if compact { 8.0 } else { 10.0 }))
            .when(!compact, |d| {
                d.child(card_title(
                    i18n::tr(lang, "kb.actuation_title"),
                    Some(i18n::tr(lang, "kb.actuation_desc")),
                ))
            })
            .child(block)
            .child(
                div()
                    .w_full()
                    .px(px(30.0))
                    .flex()
                    .justify_between()
                    .child(label(format!("{} mm", mm1(lo)), 10.0, TEXT_3))
                    .child(label(format!("{} mm", mm1(hi)), 10.0, TEXT_3)),
            )
            .child(div().flex().flex_wrap().gap(px(5.0)).children(quick))
            .children(dist)
    }

    fn kb_rt_section(
        &self,
        kb: &KeyboardState,
        st: &ScopeStats,
        focus: MagneticKeyConfig,
        compact: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let any = st.rt_on > 0;
        let all = st.rt_on == st.count && st.count > 0;
        let step = kb.travel_step_um10.max(1) as f32;
        let lo = 10f32.max(step);
        let ticks = [50.0, 100.0, 150.0, 200.0];
        let base = if focus.rapid_trigger { focus } else { st.rt_first.unwrap_or(focus) };
        let press = self.kb_slider(
            KbSlider::RtPress,
            base.rt_press_um10 as f32,
            st.rtp.band(),
            (lo, 250.0, step, step.max(5.0)),
            &ticks,
            any,
            kui::RT_CYAN,
            cx,
        );
        let release = self.kb_slider(
            KbSlider::RtRelease,
            base.rt_release_um10 as f32,
            st.rtr.band(),
            (lo, 250.0, step, step.max(5.0)),
            &ticks,
            any,
            kui::RT_CYAN,
            cx,
        );
        let dash = "—".to_string();
        let linked = self.kb_rt_linked;
        let link = chip("kb-rt-link", i18n::tr(lang, "kb.rt_link"), linked).on_click(cx.listener(
            |this, _, _, cx| {
                this.kb_rt_linked = !this.kb_rt_linked;
                cx.notify();
            },
        ));
        let toggle = div()
            .id("kb-rt-toggle")
            .flex_none()
            .cursor_pointer()
            // Mixed scope (some keys RT): "on" but dimmed = indeterminate.
            .when(any && !all, |d| d.opacity(0.55))
            .child(switch(("kb-rt-switch", 0usize), any, true))
            .on_click(cx.listener(|this, _, _, cx| this.kb_toggle_rt(cx)));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(if compact { 8.0 } else { 10.0 }))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w(px(0.0))
                            .child(
                                section_heading(i18n::tr(lang, if compact { "kb.legend_rt" } else { "kb.rt_title" }))
                                    .whitespace_nowrap(),
                            )
                            .child(self.kb_pill(
                                33,
                                format!("{}/{}", st.rt_on, st.count),
                                if any { kui::RT_CYAN } else { TEXT_3 },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(link)
                            .child(toggle),
                    ),
            )
            .when(!compact, |d| d.child(label(i18n::tr(lang, "kb.rt_desc"), 11.5, TEXT_3)))
            .child(self.kb_slider_block(KbSlider::RtPress, 
                format!("↓ {}", i18n::tr(lang, "kb.rt_press_short")),
                if any { st.rtp.text() } else { dash.clone() },
                kui::RT_CYAN,
                press,
                None,
            ))
            .child(self.kb_slider_block(KbSlider::RtRelease, 
                format!("↑ {}", i18n::tr(lang, "kb.rt_release_short")),
                if any { st.rtr.text() } else { dash },
                kui::RT_CYAN,
                release,
                None,
            ))
            .when(!any, |d| d.child(label(i18n::tr(lang, "kb.rt_off_hint"), 11.0, TEXT_3)))
    }

    fn kb_socd_pair(
        &self,
        dev: &DeviceState,
        id: &'static str,
        (a, b): (&'static str, &'static str),
        (sa, sb): (u8, u8),
        on: bool,
        text: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let did = dev.id.clone();
        let ring = on.then_some(ORANGE);
        let legend = if on { rgb(0xffd9a0) } else { TEXT_2 };
        div()
            .id(id)
            .w_full()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(9.0))
            .bg(if on { ORANGE.alpha(0.07) } else { WELL })
            .border_1()
            .border_color(if on { ORANGE.alpha(0.40) } else { HAIRLINE })
            .cursor_pointer()
            .hover(|s| s.border_color(HAIRLINE_STRONG))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(kui::ui_keycap(a, 30.0, 28.0, 12.0, legend, ring))
                    .child(label("⇄", 14.0, if on { ORANGE } else { TEXT_3 }))
                    .child(kui::ui_keycap(b, 30.0, 28.0, 12.0, legend, ring))
                    .child(label(text, 12.0, TEXT_2).ml(px(4.0)).truncate()),
            )
            .child(switch((id, 1usize), on, true))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.send(
                    DeviceCommand::KbSetSocdPair {
                        device_id: did.clone(),
                        key_a: sa,
                        key_b: sb,
                        enabled: !on,
                    },
                    cx,
                );
            }))
    }

    fn kb_socd_section(&self, dev: &DeviceState, kb: &KeyboardState, compact: bool, lang: &str, cx: &mut Context<Self>) -> Div {
        let ad = kb.is_ad_socd_enabled();
        let ws = kb.is_ws_socd_enabled();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(card_title(
                i18n::tr(lang, "kb.socd_title"),
                (!compact).then(|| i18n::tr(lang, "kb.socd_desc")),
            ))
            .child(self.kb_socd_pair(dev, "kb-socd-ad", ("A", "D"), (9, 21), ad, i18n::tr(lang, "kb.socd_ad_short"), cx))
            .child(self.kb_socd_pair(dev, "kb-socd-ws", ("W", "S"), (14, 15), ws, i18n::tr(lang, "kb.socd_ws_short"), cx))
    }

    fn kb_deadzone_section(
        &self,
        kb: &KeyboardState,
        st: &ScopeStats,
        focus: MagneticKeyConfig,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let step = kb.travel_step_um10.max(1) as f32;
        let ticks = [25.0, 50.0, 75.0];
        let vb = if st.dzb.mixed() { focus.bottom_deadzone_um10 } else { st.dzb.lo } as f32;
        let bottom = self.kb_slider(
            KbSlider::DzBottom,
            vb,
            st.dzb.band(),
            (0.0, 100.0, step, step.max(5.0)),
            &ticks,
            true,
            rgb(0x9aa3b5),
            cx,
        );
        let top = kb.supports_top_deadzone.then(|| {
            let vt = if st.dzt.mixed() { focus.top_deadzone_um10 } else { st.dzt.lo } as f32;
            self.kb_slider(
                KbSlider::DzTop,
                vt,
                st.dzt.band(),
                (0.0, 100.0, step, step.max(5.0)),
                &ticks,
                true,
                rgb(0x9aa3b5),
                cx,
            )
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(self.kb_slider_block(KbSlider::DzBottom, 
                i18n::tr(lang, "kb.deadzone_bottom"),
                st.dzb.text(),
                rgb(0x9aa3b5),
                bottom,
                None,
            ))
            .when_some(top, |d, t| {
                d.child(self.kb_slider_block(KbSlider::DzTop, 
                    i18n::tr(lang, "kb.deadzone_top"),
                    st.dzt.text(),
                    rgb(0x9aa3b5),
                    t,
                    None,
                ))
            })
    }

    fn kb_polling_section(&self, dev: &DeviceState, kb: &KeyboardState, lang: &str, cx: &mut Context<Self>) -> Div {
        let rates = &kb.supported_polling_rates;
        let active = rates.iter().position(|&r| r == kb.polling_rate_hz);
        let pills: Vec<AnyElement> = rates
            .iter()
            .enumerate()
            .map(|(ix, &hz)| {
                let did = dev.id.clone();
                let short = if hz >= 1000 && hz % 1000 == 0 {
                    format!("{}K", hz / 1000)
                } else {
                    hz.to_string()
                };
                segment(("kb-poll", ix), short, kb.polling_rate_hz == hz, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetPollingRate {
                                device_id: did.clone(),
                                hz,
                            },
                            cx,
                        );
                    }))
                    .into_any_element()
            })
            .collect();
        div()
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
                    .child(section_heading(i18n::tr(lang, "perf.polling_rate")))
                    .child(self.kb_pill(34, format_num_hz(kb.polling_rate_hz).to_string(), ACCENT)),
            )
            .child(segmented_spring("spring-kb-poll", active, rates.len().max(1), pills).w_full())
    }

    fn kb_toggle(&self, id: &'static str, title: String, desc: Option<String>, on: bool) -> Stateful<Div> {
        div()
            .id(id)
            .w_full()
            .py(px(6.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .cursor_pointer()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(label(title, 12.5, TEXT).font_weight(FontWeight::MEDIUM).truncate())
                    .when_some(desc, |d, s| d.child(label(s, 11.0, TEXT_3).truncate())),
            )
            .child(switch((id, 1usize), on, true))
    }

    fn kb_system_toggles(&self, dev: &DeviceState, kb: &KeyboardState, with_desc: bool, lang: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (win_l, mac_m, wasd_s, anti_m, rt_st) =
            (kb.win_key_lock, kb.mac_mode, kb.wasd_arrow_swap, kb.anti_mistouch, kb.rt_stabilizer);
        let is_ry = kb.proto == KeyboardProtocol::Ry5088;
        let mk = |which: u8| {
            let did = dev.id.clone();
            move |this: &mut GearAppView, _: &ClickEvent, _: &mut Window, cx: &mut Context<GearAppView>| {
                this.send(
                    DeviceCommand::KbSetOptions {
                        device_id: did.clone(),
                        win_lock: win_l ^ (which == 0),
                        mac_mode: mac_m ^ (which == 1),
                        wasd_swap: wasd_s ^ (which == 2),
                        anti_mistouch: anti_m ^ (which == 3),
                        rt_stabilizer: rt_st,
                    },
                    cx,
                );
            }
        };
        let desc = |k: &str| with_desc.then(|| i18n::tr(lang, k));
        let mut out: Vec<AnyElement> = vec![
            self.kb_toggle("kb-opt-wasd", i18n::tr(lang, "kb.opt_wasd_swap"), desc("kb.opt_wasd_swap_desc"), wasd_s)
                .on_click(cx.listener(mk(2)))
                .into_any_element(),
        ];
        if is_ry {
            out.push(
                self.kb_toggle(
                    "kb-opt-anti",
                    i18n::tr(lang, "kb.opt_anti_mistouch"),
                    desc("kb.opt_anti_mistouch_desc"),
                    anti_m,
                )
                .on_click(cx.listener(mk(3)))
                .into_any_element(),
            );
        } else {
            out.push(
                self.kb_toggle("kb-opt-win", i18n::tr(lang, "kb.opt_win_lock"), desc("kb.opt_win_lock_desc"), win_l)
                    .on_click(cx.listener(mk(0)))
                    .into_any_element(),
            );
            out.push(
                self.kb_toggle("kb-opt-mac", i18n::tr(lang, "kb.opt_mac_mode"), desc("kb.opt_mac_mode_desc"), mac_m)
                    .on_click(cx.listener(mk(1)))
                    .into_any_element(),
            );
        }
        out
    }

    fn kb_calibrate_row(&self, dev: &DeviceState, lang: &str, cx: &mut Context<Self>) -> Div {
        let did = dev.id.clone();
        div()
            .w_full()
            .p(px(10.0))
            .rounded(px(9.0))
            .bg(WELL)
            .border_1()
            .border_color(HAIRLINE)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(label(i18n::tr(lang, "kb.calibrate_hint"), 11.0, TEXT_3).flex_1().min_w(px(0.0)))
            .child(
                button("kb-calibrate-btn", i18n::tr(lang, "kb.calibrate"), ButtonKind::Secondary)
                    .child(icon("icons/refresh.svg", 12.0, TEXT_2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(DeviceCommand::KbCalibrateStart { device_id: did.clone() }, cx);
                    })),
            )
    }

    fn kb_preset_card(
        &self,
        ix: usize,
        p: (&'static str, u16, bool, u16),
        active: bool,
        scoped: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (key, ap, rt, rv) = p;
        div()
            .id(("kb-preset", ix + if scoped { 10 } else { 0 }))
            .flex_1()
            .min_w(px(0.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(9.0))
            .bg(if active { ACCENT.alpha(0.14) } else { WELL })
            .border_1()
            .border_color(if active { ACCENT.alpha(0.65) } else { HAIRLINE })
            .cursor_pointer()
            .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .on_click(cx.listener(move |this, _, _, cx| this.kb_apply_preset(ap, rt, rv, scoped, cx)))
            .child(
                label(i18n::tr(lang, key), 12.0, if active { TEXT } else { TEXT_2 })
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            )
            .child(
                label(preset_spec(p), 11.0, if rt { kui::RT_CYAN } else { TEXT_3 })
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap(),
            )
    }

    /// Telemetry row whose value rolls digit-by-digit on change (`key` ≥ 48).
    fn kb_stat_row(&self, key: u8, k: String, v: String, tint: Rgba) -> Div {
        let r = self.kb_rolls.track(key, &v);
        div()
            .w_full()
            .py(px(5.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(label(k, 11.5, TEXT_3).truncate())
            .child(div().flex_none().child(rolling_str(
                "kb-stat-roll",
                key as usize,
                &r.from,
                &r.to,
                r.epoch,
                r.dir,
                12.5,
                FontWeight::SEMIBOLD,
                tint,
            )))
    }

    /// [`value_pill`] that rolls on change; `key` must be unique per pill (≥ 32).
    fn kb_pill(&self, key: u8, text: String, tint: Rgba) -> Div {
        value_pill_roll(key as usize, &self.kb_rolls.track(key, &text), tint)
    }

    /// Stage-only "Live Switch Visualizer & Telemetry" card.
    #[allow(clippy::too_many_arguments)]
    fn kb_telemetry_card(
        &self,
        kb: &KeyboardState,
        st: &ScopeStats,
        all: &ScopeStats,
        focus: (MagneticKeyConfig, String),
        viz_h: f32,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let (f, name) = focus;
        let socd = match (kb.is_ad_socd_enabled(), kb.is_ws_socd_enabled()) {
            (true, true) => "A↔D · W↔S".to_string(),
            (true, false) => "A↔D".to_string(),
            (false, true) => "W↔S".to_string(),
            _ => i18n::tr(lang, "perf.smart_sleep.off"),
        };
        let presets: Vec<AnyElement> = KB_PRESETS
            .iter()
            .enumerate()
            .map(|(i, &p)| self.kb_preset_card(i, p, preset_matches(st, p), true, lang, cx).into_any_element())
            .collect();
        let rt_txt = |v: u16| if f.rapid_trigger { kui::format_mm(v) } else { "—".to_string() };
        panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(8.0))
                    .child(card_title(
                        i18n::tr(lang, "kb.viz_title"),
                        Some(i18n::tr_fmt(lang, "kb.viz_focus", &[("key", &name)])),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(5.0))
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded_full()
                            .bg(POSITIVE.alpha(0.12))
                            .child(div().size(px(6.0)).rounded_full().bg(POSITIVE))
                            .child(label(i18n::tr(lang, "kb.viz_live"), 10.5, POSITIVE).font_weight(FontWeight::SEMIBOLD)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_none()
                            .rounded(px(10.0))
                            .bg(WELL)
                            .border_1()
                            .border_color(HAIRLINE)
                            .child(self.kb_viz(kb, f, 150.0, viz_h)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(self.kb_stat_row(48, i18n::tr(lang, "kb.kpi_actuation"), kui::format_mm(f.actuation_um10), ACCENT))
                            .child(divider())
                            .child(self.kb_stat_row(49, format!("↓ {}", i18n::tr(lang, "kb.rt_press_short")), rt_txt(f.rt_press_um10), kui::RT_CYAN))
                            .child(divider())
                            .child(self.kb_stat_row(50, format!("↑ {}", i18n::tr(lang, "kb.rt_release_short")), rt_txt(f.rt_release_um10), kui::RT_CYAN))
                            .child(divider())
                            .child(self.kb_stat_row(51, i18n::tr(lang, "kb.deadzone_bottom"), kui::format_mm(f.bottom_deadzone_um10), TEXT_2))
                            .child(divider())
                            .child(self.kb_stat_row(
                                52,
                                i18n::tr(lang, "kb.kpi_rt"),
                                i18n::tr_fmt(lang, "kb.kpi_rt_keys", &[("count", &all.rt_on.to_string())]),
                                TEXT,
                            ))
                            .child(divider())
                            .child(self.kb_stat_row(53, i18n::tr(lang, "kb.socd_pairs"), socd, ORANGE)),
                    ),
            )
            .child(label(i18n::tr(lang, "kb.quick_presets"), 11.5, TEXT_3))
            .child(div().w_full().flex().gap(px(6.0)).children(presets))
    }

    pub(super) fn keyboard_hall_effect_tab(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tier = LayoutTier::from_viewport(viewport);
        let compact = tier == LayoutTier::Compact;
        let (_, avail_h) = kb_content_box(viewport);
        let (slots, _) = self.kb_scope_slots(kb);
        let st = scope_stats(kb, &slots);
        let all = scope_stats(kb, &kui::layout_slots(kb));
        let focus = self.kb_focus(kb);
        let f = focus.0;

        if compact {
            // Map on top + Inspector Dock (5 sub-tabs) — fits 1000×701 without scrolling.
            let geo = kb_map_geo(kb, viewport);
            let dock_content_h = KB_DOCK_CONTENT_H;
            let map = self.kb_he_map_panel(dev, kb, &geo, lang, cx);
            let tab = self.kb_inspector_tab.min(4);
            let tab_keys = ["kb.insp_travel", "kb.insp_socd", "kb.insp_advanced", "kb.insp_options", "kb.insp_power"];
            let pills: Vec<AnyElement> = tab_keys
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    segment(("kb-insp-tab", i), i18n::tr(lang, k), tab == i, true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.kb_inspector_tab = i;
                            this.kb_slider_drag = None;
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect();
            let content: AnyElement = match tab {
                0 => div()
                    .size_full()
                    .flex()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex_none()
                            .rounded(px(10.0))
                            .bg(WELL)
                            .border_1()
                            .border_color(HAIRLINE)
                            .child(self.kb_viz(kb, f, 138.0, dock_content_h - 2.0)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(self.kb_actuation_section(kb, &st, f, true, lang, cx)),
                    )
                    .child(vrule())
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(self.kb_rt_section(kb, &st, f, true, lang, cx)),
                    )
                    .into_any_element(),
                1 => div()
                    .size_full()
                    .flex()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(self.kb_socd_section(dev, kb, true, lang, cx)),
                    )
                    .child(vrule())
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(card_title(i18n::tr(lang, "kb.deadzone_title"), None))
                            .child(self.kb_deadzone_section(kb, &st, f, lang, cx))
                            .child(label(i18n::tr(lang, "kb.deadzone_desc"), 11.0, TEXT_3)),
                    )
                    .into_any_element(),
                2 => self.kb_advanced_section(dev, kb, true, lang, cx).size_full().into_any_element(),
                3 => div()
                    .size_full()
                    .flex()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(self.kb_polling_section(dev, kb, lang, cx)),
                    )
                    .child(vrule())
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .children(self.kb_system_toggles(dev, kb, true, lang, cx)),
                    )
                    .into_any_element(),
                _ => div()
                    .size_full()
                    .flex()
                    .gap(px(18.0))
                    .child(div().flex_1().min_w(px(0.0)).child(self.kb_sleep_section(kb, lang, cx)))
                    .child(vrule())
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(self.kb_calibrate_row(dev, lang, cx))
                            .child(self.kb_reset_row(dev, lang, cx)),
                    )
                    .into_any_element(),
            };
            let dock = panel()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(segmented_spring("spring-kb-insp", Some(tab), 5, pills).w(px(640.0)).flex_none())
                        .child(
                            label(
                                i18n::tr_fmt(
                                    lang,
                                    "kb.viz_focus",
                                    &[("key", &focus.1)],
                                ),
                                11.5,
                                TEXT_3,
                            )
                            .truncate(),
                        ),
                )
                .child(div().w_full().h(px(dock_content_h)).child(content));
            return self
                .kb_drag_root("kb-he-root", cx)
                .flex()
                .flex_col()
                .gap(px(geo.gap))
                .child(self.nav_in("kb-he-map-in", 0, map))
                .child(self.nav_in("kb-he-dock-in", 30, dock))
                .into_any_element();
        }

        // Stage / Wide: map (~74%) + telemetry (~26%), then 4 equal columns.
        let geo = kb_map_geo(kb, viewport);
        let gap = geo.gap;
        let map = self.kb_he_map_panel(dev, kb, &geo, lang, cx);
        let viz_h = (geo.top_h - 236.0).clamp(200.0, 300.0);
        let tele = self.kb_telemetry_card(kb, &st, &all, focus.clone(), viz_h, lang, cx);
        let col = |id: &'static str, content: Div| stage_col(id).flex_1().child(content);
        let col1 = col("kb-he-c1", self.kb_actuation_section(kb, &st, f, false, lang, cx));
        let col2 = col(
            "kb-he-c2",
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(self.kb_rt_section(kb, &st, f, true, lang, cx))
                .child(divider())
                .child(self.kb_socd_section(dev, kb, true, lang, cx))
                .child(divider())
                .child(self.kb_deadzone_section(kb, &st, f, lang, cx)),
        );
        let col3 = col("kb-he-c3", self.kb_advanced_section(dev, kb, false, lang, cx));
        let col4 = col(
            "kb-he-c4",
            div()
                .w_full()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(self.kb_polling_section(dev, kb, lang, cx))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .children(self.kb_system_toggles(dev, kb, false, lang, cx)),
                )
                .child(divider())
                .child(self.kb_sleep_section(kb, lang, cx))
                .child(div().flex_1())
                .child(self.kb_stage_maintenance_row(dev, lang, cx)),
        );
        self.kb_drag_root("kb-he-root", cx)
            .min_h(px(avail_h))
            .flex()
            .flex_col()
            .gap(px(gap))
            .child(
                div()
                    .w_full()
                    .h(px(geo.top_h))
                    .flex_none()
                    .flex()
                    .items_stretch()
                    .gap(px(gap))
                    .child(self.nav_in("kb-he-map-in", 0, map.w(px(geo.map_w)).flex_none()))
                    .child(self.nav_in("kb-he-side-in", 20, tele.flex_1().min_w(px(0.0)).overflow_hidden())),
            )
            .child(
                div()
                    .w_full()
                    .h(px(geo.bottom_h()))
                    .flex_none()
                    .flex()
                    .items_stretch()
                    .gap(px(gap))
                    .child(self.nav_in("kb-he-c1-in", 30, col1))
                    .child(self.nav_in("kb-he-c2-in", 40, col2))
                    .child(self.nav_in("kb-he-c3-in", 50, col3))
                    .child(self.nav_in("kb-he-c4-in", 60, col4)),
            )
            .into_any_element()
    }
}

/// `(content width, content height)` available inside the studio scroll area.
fn kb_content_box(viewport: Size<Pixels>) -> (f32, f32) {
    let vw = f32::from(viewport.width);
    let vh = f32::from(viewport.height);
    let max_w = if vw <= 1040.0 { 960.0 } else { (vw * 0.84).clamp(960.0, 1560.0) };
    let tier = LayoutTier::from_viewport(viewport);
    let (top, bot) = match tier {
        LayoutTier::Stage => (30.0, 32.0),
        LayoutTier::Wide => (22.0, 32.0),
        LayoutTier::Compact => (16.0, 20.0),
    };
    (vw.min(max_w) - 56.0, vh - 52.0 - top - bot)
}

// ── Lighting & Keys ──────────────────────────────────────────────────────────

impl GearAppView {
    fn kb_rgb_effects(&self, kb: &KeyboardState, cols: usize, card_h: f32, lang: &str, cx: &mut Context<Self>) -> Div {
        let modes = kui::rgb_modes_for(kb);
        let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
        let cards: Vec<(usize, AnyElement)> = modes
            .iter()
            .enumerate()
            .map(|(i, &(mode, key))| {
                let active = if mode == 0 {
                    kb.rgb.mode == 0 || kb.rgb.brightness == 0
                } else {
                    kb.rgb.mode == mode && kb.rgb.brightness > 0
                };
                let strip: Vec<AnyElement> = kui::effect_strip_for(kb, mode)
                    .into_iter()
                    .map(|c| {
                        div()
                            .flex_1()
                            .h_full()
                            .bg(if mode == 0 { rgb(0x2a2f39) } else { c })
                            .into_any_element()
                    })
                    .collect();
                let el = div()
                    .id(("kb-rgb-mode", i))
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(card_h))
                    .px(px(9.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(if active { SELECTED_PILL } else { WELL })
                    .border_1()
                    .border_color(if active { ACCENT.alpha(0.65) } else { HAIRLINE })
                    .when(active, |d| {
                        d.shadow(vec![
                            BoxShadow::new(px(0.0), px(0.0), ACCENT.alpha(0.25).into()).blur_radius(px(10.0)),
                        ])
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kb_set_rgb(
                            |r| {
                                r.mode = mode;
                                if is_rk {
                                    if mode == 0 {
                                        r.brightness = 0;
                                    } else if r.brightness == 0 {
                                        r.brightness = 4;
                                    }
                                }
                            },
                            cx,
                        )
                    }))
                    .child(
                        label(i18n::tr(lang, key), 11.5, if active { TEXT } else { TEXT_2 })
                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                            .truncate(),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(3.0))
                            .rounded_full()
                            .overflow_hidden()
                            .flex()
                            .children(strip),
                    )
                    .into_any_element();
                (i, el)
            })
            .collect();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut cur: Vec<AnyElement> = Vec::new();
        for (i, el) in cards {
            cur.push(el);
            if cur.len() == cols || i + 1 == modes.len() {
                while cur.len() < cols {
                    cur.push(div().flex_1().into_any_element());
                }
                rows.push(div().w_full().flex().gap(px(6.0)).children(std::mem::take(&mut cur)).into_any_element());
            }
        }
        div().w_full().flex().flex_col().gap(px(6.0)).children(rows)
    }

    fn kb_rgb_sliders(&self, kb: &KeyboardState, lang: &str, cx: &mut Context<Self>) -> Div {
        let on = kb.rgb.mode != 0 && kb.rgb.brightness > 0;
        let max_b = kb.max_brightness.max(1);
        let min_s = kb.min_speed;
        let max_s = kb.max_speed.max(min_s + 1);
        let b_ticks: Vec<f32> = (1..max_b).map(|t| t as f32).collect();
        let s_ticks: Vec<f32> = ((min_s + 1)..max_s).map(|t| t as f32).collect();
        let bri_val = kb.rgb.brightness.min(max_b);
        let spd_val = kb.rgb.speed.clamp(min_s, max_s);
        let bri_pct = (bri_val as u32 * 100) / max_b as u32;
        let bri = self.kb_slider(
            KbSlider::Brightness,
            bri_val as f32,
            None,
            (0.0, max_b as f32, 1.0, 1.0),
            &b_ticks,
            true,
            ACCENT,
            cx,
        );
        let spd = self.kb_slider(
            KbSlider::Speed,
            spd_val as f32,
            None,
            (min_s as f32, max_s as f32, 1.0, 1.0),
            &s_ticks,
            on,
            rgb(0xa78bfa),
            cx,
        );
        div()
            .w_full()
            .flex()
            .gap(px(16.0))
            .child(div().flex_1().min_w(px(0.0)).child(self.kb_slider_block(KbSlider::Brightness, 
                i18n::tr(lang, "kb.rgb_brightness"),
                format!("{bri_pct}%"),
                ACCENT,
                bri,
                None,
            )))
            .child(div().flex_1().min_w(px(0.0)).child(self.kb_slider_block(KbSlider::Speed, 
                i18n::tr(lang, "kb.rgb_speed"),
                format!("{spd_val}/{max_s}"),
                rgb(0xa78bfa),
                spd,
                None,
            )))
    }

    fn kb_rgb_colors(&self, st: KeyboardRgbState, side: bool, lang: &str, cx: &mut Context<Self>) -> Div {
        let dazzle = st.dazzle;
        let id_off = if side { 100 } else { 0 };
        let swatches: Vec<AnyElement> = kui::KB_RGB_SWATCHES
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let active = !dazzle && st.color == c;
                let col = kui::tuple_rgb(c);
                div()
                    .id(("kb-rgb-swatch", i + id_off))
                    .size(px(22.0))
                    .flex_none()
                    .rounded_full()
                    .bg(col)
                    .border_2()
                    .border_color(if active { rgb(0xffffff) } else { ba(0.35) })
                    .when(active, |d| {
                        d.shadow(vec![BoxShadow::new(px(0.0), px(0.0), col.alpha(0.7).into()).blur_radius(px(9.0))])
                    })
                    .when(dazzle, |d| d.opacity(0.32))
                    .cursor_pointer()
                    .hover(|s| s.border_color(wa(0.7)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kb_set_rgb_target(
                            side,
                            |r| {
                                r.color = c;
                                r.dazzle = false;
                            },
                            cx,
                        )
                    }))
                    .into_any_element()
            })
            .collect();
        let rainbow = div()
            .size(px(12.0))
            .rounded_full()
            .bg(linear_gradient(
                90.0,
                linear_color_stop(rgb(0xff3b30), 0.0),
                linear_color_stop(rgb(0x3898ff), 1.0),
            ));
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(label(i18n::tr(lang, "kb.rgb_color"), 12.0, TEXT_2).font_weight(FontWeight::MEDIUM))
            .child(div().flex().flex_wrap().items_center().gap(px(7.0)).children(swatches))
            .child(div().flex_1())
            .child(
                div()
                    .id(("kb-rgb-dazzle", id_off))
                    .h(px(26.0))
                    .px(px(10.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(7.0))
                    .bg(if dazzle { ACCENT.alpha(0.16) } else { WELL })
                    .border_1()
                    .border_color(if dazzle { ACCENT.alpha(0.6) } else { HAIRLINE })
                    .cursor_pointer()
                    .hover(|s| s.border_color(HAIRLINE_STRONG))
                    .on_click(cx.listener(move |this, _, _, cx| this.kb_set_rgb_target(side, |r| r.dazzle = !dazzle, cx)))
                    .child(rainbow)
                    .child(label(i18n::tr(lang, "kb.rgb_dazzle"), 11.5, if dazzle { TEXT } else { TEXT_2 }).whitespace_nowrap()),
            )
    }
}

// ── Overview ─────────────────────────────────────────────────────────────────

impl GearAppView {
    pub(super) fn keyboard_overview_tab(
        &self,
        dev: &DeviceState,
        kb: &KeyboardState,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tier = LayoutTier::from_viewport(viewport);
        let compact = tier == LayoutTier::Compact;
        let (content_w, avail_h) = kb_content_box(viewport);
        let all = scope_stats(kb, &kui::layout_slots(kb));
        let card_pad = if compact { 14.0 } else { 18.0 };
        let gap = if compact { 12.0 } else { 16.0 };
        let showcase_w = if compact { 372.0 } else { (content_w * 0.40).clamp(420.0, 620.0) };
        let body_u = if matches!(
            kb.layout,
            KeyboardLayoutKind::Layout75 | KeyboardLayoutKind::Layout75Compact84
        ) {
            216.0
        } else {
            196.0
        };
        let preview_scale = (showcase_w - 40.0) / body_u;
        let key_count = kui::layout_slots(kb).len();

        // ── Hero stage ──
        let (glow_tint, glow_i) = kui::rgb_ambient_for(kb).unwrap_or((rgb(0x8c9ec0), 0.35));
        let hero_footer: AnyElement = if kb.has_hall_effect {
            let presets: Vec<AnyElement> = KB_PRESETS
                .iter()
                .enumerate()
                .map(|(i, &p)| self.kb_preset_card(i, p, preset_matches(&all, p), false, lang, cx).into_any_element())
                .collect();
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(label(i18n::tr(lang, "kb.quick_presets"), 11.5, TEXT_3))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .when(!compact, |d| d.flex_col())
                        .gap(px(if compact { 6.0 } else { 8.0 }))
                        .children(presets),
                )
                .into_any_element()
        } else {
            let is_on = kb.rgb.mode != 0 && kb.rgb.brightness > 0;
            let quick_modes: [(u8, &str); 3] = [
                (0, "kb.rgb_mode_off"),
                (17, "kb.rgb_mode_static"),
                (18, "kb.rgb_mode_breathing"),
            ];
            let pills: Vec<AnyElement> = quick_modes
                .iter()
                .enumerate()
                .map(|(i, &(m, key))| {
                    let active = if m == 0 { !is_on } else { is_on && kb.rgb.mode == m };
                    div()
                        .id(("kb-rk-ov-quick", i))
                        .flex_1()
                        .min_w(px(0.0))
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(9.0))
                        .bg(if active { ACCENT.alpha(0.14) } else { WELL })
                        .border_1()
                        .border_color(if active { ACCENT.alpha(0.65) } else { HAIRLINE })
                        .cursor_pointer()
                        .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.kb_set_rgb(
                                |r| {
                                    r.mode = m;
                                    if m == 0 {
                                        r.brightness = 0;
                                    } else if r.brightness == 0 {
                                        r.brightness = 4;
                                    }
                                },
                                cx,
                            );
                        }))
                        .child(
                            label(i18n::tr(lang, key), 12.0, if active { TEXT } else { TEXT_2 })
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        )
                        .into_any_element()
                })
                .collect();
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(7.0))
                .child(label(i18n::tr(lang, "kb.rk_quick_light"), 11.5, TEXT_3))
                .child(div().w_full().flex().gap(px(6.0)).children(pills))
                .into_any_element()
        };
        let showcase = panel()
            .w(px(showcase_w))
            .flex_none()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .overflow_hidden()
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h(px(if compact { 200.0 } else { 300.0 }))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(if compact { 18.0 } else { 26.0 }))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom(px(-showcase_w * 0.05))
                                    .flex()
                                    .justify_center()
                                    .child(kui::floor_glow(
                                        showcase_w * 0.74,
                                        showcase_w * 0.08,
                                        glow_tint,
                                        0.12 + 0.18 * glow_i,
                                    )),
                            )
                            .child(kui::keyboard_chassis_preview(kb, preview_scale)),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                label(display_name(dev), if compact { 15.5 } else { 18.0 }, TEXT)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(label(
                                format!(
                                    "{} · {}",
                                    kb.layout.short_label(),
                                    i18n::tr_fmt(lang, "kb.kpi_rt_keys", &[("count", &key_count.to_string())])
                                ),
                                12.0,
                                TEXT_3,
                            )),
                    ),
            )
            .child(hero_footer);

        // ── Profiles (Hall Effect boards only) ──
        let profile_card = kb.has_hall_effect.then(|| {
            let profile_pills: Vec<AnyElement> = (0u8..4)
                .map(|p| {
                    let id = dev.id.clone();
                    let n_str = (p + 1).to_string();
                    segment(
                        ("kb-ov-profile", p as usize),
                        i18n::tr_fmt(lang, "overview.profile_n", &[("n", &n_str)]),
                        kb.profile_index == p,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kb_adv = None;
                        this.send(DeviceCommand::SetProfile { device_id: id.clone(), profile: p }, cx);
                    }))
                    .into_any_element()
                })
                .collect();
            let profile_seg = segmented_spring("spring-kb-profile", Some((kb.profile_index as usize).min(3)), 4, profile_pills);
            panel()
                .px(px(card_pad))
                .py(px(if compact { 12.0 } else { 14.0 }))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
                .child(section_heading(i18n::tr(lang, "overview.onboard_profile")).whitespace_nowrap())
                .child(profile_seg.flex_1().max_w(px(520.0)))
        });

        // ── KPI tiles ──
        let kpi_tile = |ix: usize, k: String, v: String, tint: Rgba, target: StudioTab| {
            div()
                .id(("kb-ov-kpi", ix))
                .flex_1()
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(if compact { 9.0 } else { 11.0 }))
                .rounded(px(9.0))
                .bg(WELL)
                .border_1()
                .border_color(HAIRLINE)
                .cursor_pointer()
                .hover(|st| st.bg(RAISED).border_color(HAIRLINE_STRONG))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .on_click(cx.listener(move |this, _, _, cx| this.set_studio_tab(target, cx)))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(label(k, 10.5, TEXT_3).truncate())
                        .child(icon("icons/chevron-right.svg", 11.5, TEXT_3)),
                )
                .child(label(v, 14.0, tint).font_weight(FontWeight::SEMIBOLD).truncate())
                .into_any_element()
        };
        let tiles = if kb.has_hall_effect {
            let rt_val = if all.rt_on > 0 {
                i18n::tr_fmt(lang, "kb.kpi_rt_keys", &[("count", &all.rt_on.to_string())])
            } else {
                i18n::tr(lang, "perf.smart_sleep.off")
            };
            let ap_val = if all.ap.mixed() {
                format!("{}–{} mm", kui::format_mm_compact(all.ap.lo), kui::format_mm_compact(all.ap.hi))
            } else {
                format!("{} mm", kui::format_mm_compact(all.ap.lo))
            };
            vec![
                kpi_tile(0, i18n::tr(lang, "kb.kpi_actuation"), ap_val, TEXT, StudioTab::Performance),
                kpi_tile(
                    1,
                    i18n::tr(lang, "kb.kpi_rt"),
                    rt_val,
                    if all.rt_on > 0 { kui::RT_CYAN } else { TEXT },
                    StudioTab::Performance,
                ),
                kpi_tile(2, i18n::tr(lang, "overview.kpi_polling"), format_num_hz(kb.polling_rate_hz), TEXT, StudioTab::Performance),
                kpi_tile(
                    3,
                    i18n::tr(lang, "kb.kpi_rgb"),
                    i18n::tr(lang, kui::rgb_mode_i18n_key_for(kb, kb.rgb.mode)),
                    TEXT,
                    StudioTab::Lighting,
                ),
            ]
        } else {
            let max_b = kb.max_brightness.max(1);
            let bri_pct = (kb.rgb.brightness.min(max_b) as u32 * 100) / max_b as u32;
            let sleep_lbl = super::keyboard_rk84::rk_sleep_label(kb.rk_sleep_code.unwrap_or(1), lang);
            let led_lbl = i18n::tr(lang, if kb.supports_rgb_color { "kb.rk_led_rgb" } else { "kb.rk_led_single" });
            vec![
                kpi_tile(
                    0,
                    i18n::tr(lang, "kb.kpi_rgb"),
                    i18n::tr(lang, kui::rgb_mode_i18n_key_for(kb, kb.rgb.mode)),
                    TEXT,
                    StudioTab::Lighting,
                ),
                kpi_tile(
                    1,
                    i18n::tr(lang, "kb.rgb_brightness"),
                    format!("{bri_pct}%"),
                    if kb.rgb.brightness > 0 && kb.rgb.mode != 0 { ACCENT } else { TEXT_2 },
                    StudioTab::Lighting,
                ),
                kpi_tile(2, i18n::tr(lang, "kb.rk_sleep_title"), sleep_lbl, TEXT, StudioTab::Lighting),
                kpi_tile(
                    3,
                    i18n::tr(lang, "kb.rk_led_type"),
                    led_lbl,
                    TEXT,
                    if kb.supports_keymap { StudioTab::Buttons } else { StudioTab::Lighting },
                ),
            ]
        };
        let kpi_card = panel()
            .p(px(card_pad))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(section_heading(i18n::tr(lang, "overview.quick_config")))
            .child(div().w_full().flex().gap(px(8.0)).children(tiles));

        // ── Hardware ──
        let spec_cell = |k: String, v: String| {
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(label(k, 11.5, TEXT_3))
                .child(label(v, 13.0, TEXT).font_weight(FontWeight::MEDIUM).truncate())
        };
        let dev_id = dev.id.clone();
        let right_spec = if kb.has_hall_effect {
            let travel = format!(
                "{} · {}",
                kui::format_mm_range(kb.min_travel_um10, kb.max_travel_um10),
                i18n::tr_fmt(lang, "kb.hw_step", &[("step", &kui::format_mm(kb.travel_step_um10.max(1)))])
            );
            spec_cell(i18n::tr(lang, "kb.hw_travel"), travel)
        } else {
            spec_cell(
                i18n::tr(lang, "kb.layout"),
                format!(
                    "{} · {}",
                    kb.layout.short_label(),
                    i18n::tr_fmt(lang, "kb.kpi_rt_keys", &[("count", &key_count.to_string())])
                ),
            )
        };
        let proto_val = if kb.proto == KeyboardProtocol::RoyalKludge {
            format!("{} (PID {:04X})", kb.proto.label(), dev.product_id)
        } else {
            format!("{} (ID {})", kb.proto.label(), kb.firmware_device_id)
        };
        let hardware_card = panel()
            .p(px(card_pad))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading(i18n::tr(lang, "overview.hardware")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .when(!kb.has_hall_effect, |d| {
                                let did_reset = dev.id.clone();
                                d.child(
                                    button("kb-ov-reset-rk", i18n::tr(lang, "kb.factory_reset"), ButtonKind::Ghost)
                                        .h(px(26.0))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.kb_reset_confirm = Some(did_reset.clone());
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                button("kb-ov-refresh-hw", i18n::tr(lang, "common.refresh"), ButtonKind::Ghost)
                                    .h(px(26.0))
                                    .child(icon("icons/refresh.svg", 12.0, TEXT_2))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(DeviceCommand::RefreshDevice { device_id: dev_id.clone() }, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(16.0))
                    .child(spec_cell(i18n::tr(lang, "kb.mcu_protocol"), proto_val))
                    .child(spec_cell(i18n::tr(lang, "overview.firmware"), firmware_label(dev, lang))),
            )
            .child(divider())
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(16.0))
                    .child(spec_cell(i18n::tr(lang, "overview.connection"), connection_label(dev.connection, lang)))
                    .child(right_spec),
            );

        // ── Heatmap or Live Lighting thumbnail (fills remaining height) ──
        let right_w = content_w - showcase_w - gap;
        let profile_h = if kb.has_hall_effect { (if compact { 62.0 } else { 66.0 }) + gap } else { 0.0 };
        let fixed_h = profile_h + if compact { 128.0 + 174.0 } else { 112.0 + 168.0 } + 2.0 * gap;
        let heat_chrome = 2.0 * card_pad + 26.0 + 10.0;
        let (bw, k) = fit_board(
            kb,
            (right_w - 2.0 * card_pad).min(940.0),
            (avail_h - fixed_h - heat_chrome).max(120.0),
            0.80,
        );
        let preview_target = if kb.has_hall_effect { StudioTab::Performance } else { StudioTab::Lighting };
        let preview_title = if kb.has_hall_effect {
            i18n::tr(lang, "kb.heatmap_title")
        } else {
            i18n::tr(lang, "kb.light_live_title")
        };
        let preview_pill = if kb.has_hall_effect {
            all.ap.text()
        } else {
            i18n::tr(lang, kui::rgb_mode_i18n_key_for(kb, kb.rgb.mode))
        };
        let preview_open = i18n::tr(lang, if kb.has_hall_effect { "kb.heatmap_open" } else { "kb.rk_live_preview_open" });
        let preview_mode = if kb.has_hall_effect { BoardMode::Mini } else { BoardMode::Lighting };
        let heat_card = panel()
            .id("kb-ov-heatmap")
            .flex_1()
            .p(px(card_pad))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .cursor_pointer()
            .hover(|s| s.border_color(HAIRLINE_STRONG))
            .on_click(cx.listener(move |this, _, _, cx| this.set_studio_tab(preview_target, cx)))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(section_heading(preview_title))
                            .child(value_pill(preview_pill, ACCENT)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(label(preview_open, 11.5, TEXT_3))
                            .child(icon("icons/chevron-right.svg", 11.5, TEXT_3)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.kb_board(kb, preview_mode, bw, k, lang, cx)),
            );

        div()
            .w_full()
            .min_h(px(avail_h))
            .flex()
            .items_stretch()
            .gap(px(gap))
            .child(self.nav_in("kb-ov-showcase-in", 0, showcase))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(gap))
                    .when_some(profile_card, |d, c| d.child(self.nav_in("kb-ov-profile-in", 20, c)))
                    .child(self.nav_in("kb-ov-kpi-in", 35, kpi_card))
                    .child(self.nav_in("kb-ov-heat-in", 50, heat_card.flex_1()))
                    .child(self.nav_in("kb-ov-hw-in", 60, hardware_card)),
            )
            .into_any_element()
    }
}

// ══ v3: Keymap (L0 / Fn) · Macros · Lighting + side LEDs · Advanced HE · Power ══

use crate::device::{DksConfig, ModTapConfig};

/// Fn-layer accent (violet-400).
const FN_VIOLET: Rgba = Rgba { r: 0.655, g: 0.545, b: 0.980, a: 1.0 };
/// Advanced-key accent (amber-400).
const ADV_AMBER: Rgba = Rgba { r: 0.984, g: 0.749, b: 0.141, a: 1.0 };
/// `(seconds, label)` light-sleep presets (2.4G & Bluetooth).
const SLEEP_IDLE: [(u16, &str); 5] = [(30, "30s"), (60, "1m"), (120, "2m"), (300, "5m"), (600, "10m")];
/// `(seconds, label)` deep-sleep presets (2.4G & Bluetooth).
const SLEEP_DEEP: [(u16, &str); 4] = [(600, "10m"), (1200, "20m"), (1680, "28m"), (3600, "60m")];
/// Mod-Tap "hold" targets.
const MT_HOLDS: [(&str, [u8; 4]); 5] = [
    ("Ctrl", [0, 0, 224, 0]),
    ("Shift", [0, 0, 225, 0]),
    ("Alt", [0, 0, 226, 0]),
    ("Win", [0, 0, 227, 0]),
    ("Fn", [10, 1, 0, 0]),
];
const ADV_MODES: [&str; 4] = ["kb.adv_normal", "kb.adv_dks", "kb.adv_mt", "kb.adv_toggle"];
const ADV_DESCS: [&str; 4] = ["kb.adv_normal_desc", "kb.adv_dks_desc", "kb.adv_mt_desc", "kb.adv_toggle_desc"];

/// Factory entry of a key on `layer` (`1 = Fn`: unbound / transparent).
fn layer_default(cap: &KeyCapDef, layer: u8) -> [u8; 4] {
    if layer == 1 { [0; 4] } else { kui::default_entry(cap) }
}

/// Live entry of a key on `layer` (`0 = L0`, `1 = Fn`).
fn layer_entry(kb: &KeyboardState, cap: &KeyCapDef, layer: u8) -> [u8; 4] {
    let i = cap.slot as usize;
    if layer == 1 {
        kb.fn_keymap.get(i).copied().unwrap_or([0; 4])
    } else {
        kb.keymap.get(i).copied().unwrap_or_else(|| kui::default_entry(cap))
    }
}

/// Factory L0 entry of a matrix slot.
fn own_entry(kb: &KeyboardState, slot: u8) -> [u8; 4] {
    kui::cap_for_slot(kb, slot).map(|c| kui::default_entry(&c)).unwrap_or([0; 4])
}

fn key_name(kb: &KeyboardState, slot: u8) -> String {
    kui::cap_for_slot(kb, slot)
        .map(|c| c.legend.to_string())
        .unwrap_or_else(|| format!("#{slot}"))
}

fn entry_text(e: [u8; 4]) -> String {
    if e == [0; 4] { "—".to_string() } else { kui::keymap_entry_label(e, "—") }
}

/// Click-to-cycle candidates for DKS / Mod-Tap key slots (deduplicated so
/// every entry — including "—" / clear — stays reachable).
fn dks_candidates(own: [u8; 4]) -> Vec<[u8; 4]> {
    let mut c = vec![own];
    for e in [[0, 0, 225, 0], [0, 0, 224, 0], [0, 0, 226, 0], [0, 0, 44, 0], [0, 0, 41, 0], [0, 0, 43, 0], [0; 4]] {
        if !c.contains(&e) {
            c.push(e);
        }
    }
    c
}

fn next_candidate(own: [u8; 4], cur: [u8; 4]) -> [u8; 4] {
    let c = dks_candidates(own);
    let ix = c.iter().position(|e| *e == cur).map(|p| p + 1).unwrap_or(0);
    c[ix % c.len()]
}

fn adv_edit_of(mode: u8) -> usize {
    match mode {
        2 => 1,
        3 => 2,
        4 | 5 => 3,
        _ => 0,
    }
}

fn danger_button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.0))
        .px(px(12.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(7.5))
        .bg(CRITICAL.alpha(0.14))
        .border_1()
        .border_color(CRITICAL.alpha(0.55))
        .cursor_pointer()
        .hover(|s| s.bg(CRITICAL.alpha(0.24)))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(kui::lighten(CRITICAL, 0.25))
        .child(text.into())
}

/// Small sculpted remap tile.
fn key_tile(id: impl Into<ElementId>, text: impl Into<SharedString>, active: bool, tint: Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(24.0))
        .min_w(px(38.0))
        .px(px(7.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .bg(if active { tint.alpha(0.20) } else { kui::MOD_FACE })
        .border_1()
        .border_color(if active { tint.alpha(0.75) } else { wa(0.07) })
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), ba(0.5).into()).blur_radius(px(1.5))])
        .cursor_pointer()
        .hover(|s| s.bg(HOVER).border_color(HAIRLINE_STRONG))
        .child(
            label(text, 11.0, if active { TEXT } else { TEXT_2 })
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap(),
        )
}

fn disabled_btn(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    button(id, text, ButtonKind::Ghost).opacity(0.45).cursor_not_allowed()
}

/// Editable advanced-key draft for the focused key (DKS / Mod-Tap / Toggle).
#[derive(Clone, Copy, Debug)]
pub struct KbAdvDraft {
    slot: u8,
    /// Onboard profile the draft was started on (drafts never leak across profiles).
    profile: u8,
    /// `0 Normal, 1 DKS, 2 Mod-Tap, 3 Toggle`.
    edit: usize,
    dks: DksConfig,
    mt: ModTapConfig,
    toggle_hold: bool,
}

impl KbAdvDraft {
    fn from_device(kb: &KeyboardState, slot: u8) -> Self {
        let cfg = kb.keys.get(slot as usize).copied().unwrap_or_default();
        let own = own_entry(kb, slot);
        let sub = |i: usize| kb.sub_keymaps[i].get(slot as usize).copied().unwrap_or([0; 4]);
        let (lo, hi, _) = GearAppView::kb_travel_range(kb);
        let (lo, hi) = (lo as u16, hi as u16);
        let dks = if cfg.mode == 2 {
            DksConfig {
                dynamic_travel_um10: cfg.dks_travel_um10.clamp(lo, hi),
                keys: [sub(0), sub(1), sub(2), sub(3)],
                triggers: cfg.dks_triggers,
            }
        } else {
            DksConfig {
                dynamic_travel_um10: 150u16.clamp(lo, hi),
                keys: [own, [0; 4], [0; 4], [0; 4]],
                triggers: [0b1001, 0, 0, 0],
            }
        };
        let mt = if cfg.mode == 3 {
            ModTapConfig {
                hold_key: sub(0),
                tap_key: sub(1),
                hold_ms: cfg.mt_time_ms.clamp(100, 1000),
            }
        } else {
            ModTapConfig {
                hold_key: [0, 0, 224, 0],
                tap_key: own,
                hold_ms: 200,
            }
        };
        Self {
            slot,
            profile: kb.profile_index,
            edit: adv_edit_of(cfg.mode),
            dks,
            mt,
            toggle_hold: cfg.mode != 5,
        }
    }
}

impl GearAppView {
    /// Main (`side = false`) or side-edge (`side = true`) lighting write.
    fn kb_set_rgb_target(&mut self, side: bool, f: impl FnOnce(&mut KeyboardRgbState), cx: &mut Context<Self>) {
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

    /// Advanced-key target: first selected key, else `W`.
    fn kb_focus_slot(&self, kb: &KeyboardState) -> u8 {
        let (slots, explicit) = self.kb_scope_slots(kb);
        if explicit {
            slots[0]
        } else {
            kui::slots_for_hid(kb, &[26]).first().copied().unwrap_or(14)
        }
    }

    fn kb_adv_view(&self, kb: &KeyboardState) -> KbAdvDraft {
        let slot = self.kb_focus_slot(kb);
        #[cfg(debug_assertions)]
        if self.kb_adv.is_none()
            && let Some(e) = std::env::var("GEARAPP_KB_ADV").ok().and_then(|v| v.parse::<usize>().ok())
        {
            let mut d = KbAdvDraft::from_device(kb, slot);
            d.edit = e.min(3);
            return d;
        }
        match self.kb_adv {
            Some(d) if d.slot == slot && d.profile == kb.profile_index => d,
            _ => KbAdvDraft::from_device(kb, slot),
        }
    }

    fn kb_adv_update(&mut self, f: impl FnOnce(&mut KbAdvDraft), cx: &mut Context<Self>) {
        let Some((_, kb)) = self.kb_live(cx) else {
            return;
        };
        let mut d = self.kb_adv_view(&kb);
        f(&mut d);
        self.kb_adv = Some(d);
        cx.notify();
    }

    fn kb_adv_apply(&mut self, cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let d = self.kb_adv_view(&kb);
        let cur_mode = kb.keys.get(d.slot as usize).map(|k| k.mode).unwrap_or(0);
        let own = own_entry(&kb, d.slot);
        // Toggle keeps the user's current L0 binding (factory key only when the
        // L0 entry currently mirrors a DKS / Mod-Tap action).
        let l0 = if matches!(cur_mode, 2 | 3) {
            own
        } else {
            kb.keymap.get(d.slot as usize).copied().filter(|e| *e != [0; 4]).unwrap_or(own)
        };
        // An advanced mode replaces SOCD (mode 7): release the partner cleanly first.
        if d.edit != 0 && cur_mode == 7 {
            let partner = kb.keys.get(d.slot as usize).map(|k| k.socd_partner).unwrap_or(0xFF);
            if partner != 0xFF {
                self.send(
                    DeviceCommand::KbSetSocdPair {
                        device_id: id.clone(),
                        key_a: d.slot,
                        key_b: partner,
                        enabled: false,
                    },
                    cx,
                );
            }
        }
        match d.edit {
            1 => self.send(
                DeviceCommand::KbSetDks {
                    device_id: id,
                    matrix_index: d.slot,
                    config: d.dks,
                },
                cx,
            ),
            2 => self.send(
                DeviceCommand::KbSetModTap {
                    device_id: id,
                    matrix_index: d.slot,
                    config: d.mt,
                },
                cx,
            ),
            3 => self.send(
                DeviceCommand::KbSetToggleKey {
                    device_id: id,
                    matrix_index: d.slot,
                    hold_mode: d.toggle_hold,
                    entry: l0,
                },
                cx,
            ),
            _ => {
                if (2..=5).contains(&cur_mode) {
                    self.send(
                        DeviceCommand::KbClearAdvancedKey {
                            device_id: id.clone(),
                            matrix_index: d.slot,
                        },
                        cx,
                    );
                    if matches!(cur_mode, 2 | 3) {
                        self.send(
                            DeviceCommand::KbSetKeyBinding {
                                device_id: id,
                                matrix_index: d.slot,
                                entry: own,
                            },
                            cx,
                        );
                    }
                }
            }
        }
        self.kb_adv = None;
        cx.notify();
    }

    /// Layer-aware binding write (`kb_layer == 1` → Fn layer).
    fn kb_bind(&mut self, slot: u8, entry: [u8; 4], cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let cmd = if self.kb_layer == 1 && kb.supports_fn_layer {
            DeviceCommand::KbSetFnKeyBinding {
                device_id: id,
                matrix_index: slot,
                entry,
            }
        } else {
            DeviceCommand::KbSetKeyBinding {
                device_id: id,
                matrix_index: slot,
                entry,
            }
        };
        self.send(cmd, cx);
    }

    /// Factory-reset confirmation dialog (keyboard studio).
    pub(super) fn kb_factory_reset_modal(&self, lang: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let did = self.kb_reset_confirm.clone()?;
        let dialog = panel()
            .id("kb-reset-modal-card")
            .w(px(420.0))
            .p(px(22.0))
            .border_color(CRITICAL.alpha(0.35))
            .shadow(elevation())
            .flex()
            .flex_col()
            .gap(px(14.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .size(px(30.0))
                            .flex_none()
                            .rounded_full()
                            .bg(CRITICAL.alpha(0.16))
                            .border_1()
                            .border_color(CRITICAL.alpha(0.45))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("icons/alert.svg", 15.0, CRITICAL)),
                    )
                    .child(
                        label(i18n::tr(lang, "kb.factory_reset_title"), 14.5, TEXT).font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(label(i18n::tr(lang, "kb.factory_reset_body"), 12.5, TEXT_2))
            .child(
                div()
                    .mt(px(4.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        button("kb-reset-cancel", i18n::tr(lang, "buttons.warn_cancel"), ButtonKind::Secondary)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.kb_reset_confirm = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        danger_button("kb-reset-confirm", i18n::tr(lang, "kb.factory_reset_yes"))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.kb_reset_confirm = None;
                                this.kb_adv = None;
                                this.send(DeviceCommand::KbFactoryReset { device_id: did.clone() }, cx);
                                cx.notify();
                            })),
                    ),
            );
        Some(
            div()
                .id("kb-reset-modal-backdrop")
                .absolute()
                .inset_0()
                .bg(rgb(0x000000).alpha(0.58))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.kb_reset_confirm = None;
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(reveal("kb-reset-modal-in", Reveal::new(0, 180).offset(0.0, 8.0), dialog))
                .into_any_element(),
        )
    }
}

// ── Advanced keys · Sleep · Maintenance ─────────────────────────────────────

impl GearAppView {
    fn kb_advanced_section(
        &self,
        _dev: &DeviceState,
        kb: &KeyboardState,
        compact: bool,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let d = self.kb_adv_view(kb);
        let supported = kb.supports_advanced_he;
        let cfg = kb.keys.get(d.slot as usize).copied().unwrap_or_default();
        let cur_edit = adv_edit_of(cfg.mode);
        let name = key_name(kb, d.slot);
        let pills: Vec<AnyElement> = ADV_MODES
            .iter()
            .enumerate()
            .map(|(i, k)| {
                segment(("kb-adv-mode", i), i18n::tr(lang, k), d.edit == i, supported)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.kb_live(cx).is_some_and(|(_, kb)| kb.supports_advanced_he) {
                            this.kb_adv_update(|x| x.edit = i, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w(px(0.0))
                    .child(section_heading(i18n::tr(lang, "kb.adv_title")).whitespace_nowrap())
                    .child(value_pill(name.clone(), ADV_AMBER)),
            )
            .child(
                label(
                    i18n::tr_fmt(lang, "kb.adv_current", &[("mode", &i18n::tr(lang, ADV_MODES[cur_edit]))]),
                    11.0,
                    if cur_edit == 0 { TEXT_3 } else { kui::lighten(ADV_AMBER, 0.2) },
                )
                .truncate(),
            );
        let seg = segmented_spring("spring-kb-adv", Some(d.edit), 4, pills).w_full();
        let desc = label(
            if supported { i18n::tr(lang, ADV_DESCS[d.edit]) } else { i18n::tr(lang, "kb.adv_unsupported") },
            11.0,
            TEXT_3,
        );
        let can_apply = supported && (d.edit != 0 || cur_edit != 0);
        let apply_text = i18n::tr_fmt(lang, "kb.adv_apply", &[("key", &name)]);
        let apply = if can_apply {
            button("kb-adv-apply", apply_text, ButtonKind::Primary)
                .on_click(cx.listener(|this, _, _, cx| this.kb_adv_apply(cx)))
        } else {
            disabled_btn("kb-adv-apply", apply_text)
        };
        let actions = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(apply.flex_1())
            .when(cur_edit != 0 && supported, |row| {
                row.child(
                    button("kb-adv-clear", i18n::tr(lang, "kb.adv_clear"), ButtonKind::Ghost).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.kb_adv_update(|x| x.edit = 0, cx);
                            this.kb_adv_apply(cx);
                        },
                    )),
                )
            });
        let editor = self.kb_adv_editor(kb, &d, compact, lang, cx);
        if compact {
            return div()
                .w_full()
                .flex()
                .gap(px(16.0))
                .child(
                    div()
                        .w(px(300.0))
                        .flex_none()
                        .h_full()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(header)
                        .child(seg)
                        .child(desc)
                        .child(div().flex_1())
                        .child(actions),
                )
                .child(vrule())
                .child(div().flex_1().min_w(px(0.0)).h_full().child(editor));
        }
        div()
            .w_full()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(header)
            .child(seg)
            .child(desc)
            .child(divider())
            .child(editor)
            .child(div().flex_1())
            .child(actions)
    }

    fn kb_adv_editor(&self, kb: &KeyboardState, d: &KbAdvDraft, compact: bool, lang: &str, cx: &mut Context<Self>) -> Div {
        let supported = kb.supports_advanced_he;
        let own = own_entry(kb, d.slot);
        match d.edit {
            1 => {
                let (lo, hi, step) = Self::kb_travel_range(kb);
                let tv = (d.dks.dynamic_travel_um10 as f32).clamp(lo, hi);
                let slider = self.kb_slider(KbSlider::DksTravel, tv, None, (lo, hi, step, step.max(5.0)), &[], supported, ADV_AMBER, cx);
                let block = self.kb_slider_block(KbSlider::DksTravel, 
                    i18n::tr(lang, "kb.adv_dks_travel"),
                    kui::format_mm(tv.round() as u16),
                    ADV_AMBER,
                    slider,
                    None,
                );
                let key_w = 84.0;
                let dot_w = 34.0;
                let hdr = div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().w(px(key_w)).flex_none())
                    .children(["↓1", "↓2", "↑2", "↑1"].iter().map(|h| {
                        div()
                            .w(px(dot_w))
                            .flex()
                            .flex_none()
                            .justify_center()
                            .child(label(*h, 10.0, TEXT_3).font_weight(FontWeight::MEDIUM))
                    }));
                let rows: Vec<AnyElement> = (0..4usize)
                    .map(|r| {
                        let e = d.dks.keys[r];
                        let empty = e == [0; 4];
                        let cap = div()
                            .id(("kb-dks-key", r))
                            .w(px(key_w))
                            .h(px(24.0))
                            .flex_none()
                            .px(px(6.0))
                            .rounded(px(6.0))
                            .bg(kui::MOD_FACE)
                            .border_1()
                            .border_color(if empty { HAIRLINE } else { ADV_AMBER.alpha(0.5) })
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.border_color(HAIRLINE_STRONG))
                            .child(label(entry_text(e), 11.0, if empty { TEXT_3 } else { TEXT }).truncate())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let next = next_candidate(own, e);
                                this.kb_adv_update(move |x| x.dks.keys[r] = next, cx);
                            }));
                        let dots: Vec<AnyElement> = (0..4usize)
                            .map(|p| {
                                let on = d.dks.triggers[r] & (1u8 << p) != 0;
                                div()
                                    .id(("kb-dks-dot", r * 4 + p))
                                    .w(px(dot_w))
                                    .h(px(24.0))
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .rounded(px(6.0))
                                    .hover(|s| s.bg(HOVER))
                                    .child(
                                        div()
                                            .size(px(12.0))
                                            .rounded_full()
                                            .bg(if on { ADV_AMBER } else { WELL })
                                            .border_1()
                                            .border_color(if on { ADV_AMBER } else { HAIRLINE_STRONG })
                                            .when(on, |el| {
                                                el.shadow(vec![
                                                    BoxShadow::new(px(0.0), px(0.0), ADV_AMBER.alpha(0.55).into())
                                                        .blur_radius(px(6.0)),
                                                ])
                                            }),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.kb_adv_update(move |x| x.dks.triggers[r] ^= 1u8 << p, cx);
                                    }))
                                    .into_any_element()
                            })
                            .collect();
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(cap)
                            .children(dots)
                            .into_any_element()
                    })
                    .collect();
                let grid = div().flex().flex_none().flex_col().gap(px(4.0)).child(hdr).children(rows);
                if compact {
                    div()
                        .size_full()
                        .flex()
                        .gap(px(16.0))
                        .child(grid)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(block)
                                .child(label(i18n::tr(lang, "kb.adv_dks_hint"), 11.0, TEXT_3)),
                        )
                } else {
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(block)
                        .child(grid)
                        .child(label(i18n::tr(lang, "kb.adv_dks_hint"), 11.0, TEXT_3))
                }
            }
            2 => {
                let tap = d.mt.tap_key;
                let tap_cap = div()
                    .id("kb-mt-tap")
                    .h(px(26.0))
                    .min_w(px(72.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .bg(kui::MOD_FACE)
                    .border_1()
                    .border_color(ACCENT.alpha(0.5))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.border_color(HAIRLINE_STRONG))
                    .child(label(entry_text(tap), 11.5, TEXT).font_weight(FontWeight::MEDIUM))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = next_candidate(own, tap);
                        this.kb_adv_update(move |x| x.mt.tap_key = next, cx);
                    }));
                let holds: Vec<AnyElement> = MT_HOLDS
                    .iter()
                    .enumerate()
                    .map(|(i, &(t, e))| {
                        chip(("kb-mt-hold", i), t, d.mt.hold_key == e)
                            .on_click(cx.listener(move |this, _, _, cx| this.kb_adv_update(move |x| x.mt.hold_key = e, cx)))
                            .into_any_element()
                    })
                    .collect();
                let ms = d.mt.hold_ms.clamp(100, 1000) as f32;
                let slider = self.kb_slider(
                    KbSlider::MtTime,
                    ms,
                    None,
                    (100.0, 1000.0, 10.0, 10.0),
                    &[200.0, 500.0],
                    supported,
                    ACCENT,
                    cx,
                );
                let block = self.kb_slider_block(KbSlider::MtTime, i18n::tr(lang, "kb.adv_mt_time"), format!("{} ms", ms as u32), ACCENT, slider, None);
                let row = |t: String, el: AnyElement| {
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(label(t, 12.0, TEXT_2).font_weight(FontWeight::MEDIUM).w(px(72.0)).flex_none())
                        .child(el)
                };
                let keys = div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(row(i18n::tr(lang, "kb.adv_mt_tap"), tap_cap.into_any_element()))
                    .child(row(
                        i18n::tr(lang, "kb.adv_mt_hold"),
                        div().flex().flex_wrap().gap(px(5.0)).children(holds).into_any_element(),
                    ));
                if compact {
                    div()
                        .size_full()
                        .flex()
                        .gap(px(16.0))
                        .child(keys.flex_1().min_w(px(0.0)))
                        .child(div().flex_1().min_w(px(0.0)).child(block))
                } else {
                    div().w_full().flex().flex_col().gap(px(12.0)).child(keys).child(block)
                }
            }
            3 => {
                let opts = [("kb.adv_toggle_hold", true), ("kb.adv_toggle_tap", false)];
                let pills: Vec<AnyElement> = opts
                    .iter()
                    .enumerate()
                    .map(|(i, &(k, hold))| {
                        segment(("kb-tg-mode", i), i18n::tr(lang, k), d.toggle_hold == hold, supported)
                            .on_click(cx.listener(move |this, _, _, cx| this.kb_adv_update(move |x| x.toggle_hold = hold, cx)))
                            .into_any_element()
                    })
                    .collect();
                let active = if d.toggle_hold { 0 } else { 1 };
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(segmented_spring("spring-kb-tg", Some(active), 2, pills).w_full())
                    .child(label(
                        i18n::tr(lang, if d.toggle_hold { "kb.adv_toggle_hold_desc" } else { "kb.adv_toggle_tap_desc" }),
                        11.0,
                        TEXT_3,
                    ))
            }
            _ => {
                let all = kui::layout_slots(kb);
                let count = |f: &dyn Fn(u8) -> bool| {
                    all.iter()
                        .filter(|&&s| kb.keys.get(s as usize).is_some_and(|k| f(k.mode)))
                        .count()
                };
                let n_dks = count(&|m| m == 2);
                let n_mt = count(&|m| m == 3);
                let n_tg = count(&|m| m == 4 || m == 5);
                let stat = |t: &str, n: usize| {
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .p(px(10.0))
                        .rounded(px(9.0))
                        .bg(WELL)
                        .border_1()
                        .border_color(if n > 0 { ADV_AMBER.alpha(0.35) } else { HAIRLINE })
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            label(n.to_string(), 18.0, if n > 0 { kui::lighten(ADV_AMBER, 0.2) } else { TEXT_2 })
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(label(t.to_string(), 11.0, TEXT_3).truncate())
                };
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(8.0))
                            .child(stat("DKS", n_dks))
                            .child(stat("Mod-Tap", n_mt))
                            .child(stat("Toggle", n_tg)),
                    )
                    .child(label(i18n::tr(lang, "kb.adv_pick_hint"), 11.0, TEXT_3))
            }
        }
    }

    fn kb_set_sleep(&mut self, deep: bool, v: u16, cx: &mut Context<Self>) {
        let Some((id, kb)) = self.kb_live(cx) else {
            return;
        };
        let mut s = kb.sleep;
        if deep {
            s.bt_deep_secs = v;
            s.rf24_deep_secs = v;
        } else {
            s.bt_idle_secs = v;
            s.rf24_idle_secs = v;
        }
        if s != kb.sleep {
            self.send(DeviceCommand::KbSetSleepTime { device_id: id, sleep: s }, cx);
        }
    }

    fn kb_sleep_row(
        &self,
        id: &'static str,
        title: String,
        opts: &[(u16, &'static str)],
        cur: u16,
        deep: bool,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = opts.iter().position(|&(v, _)| v == cur);
        let pills: Vec<AnyElement> = opts
            .iter()
            .enumerate()
            .map(|(i, &(v, t))| {
                segment((id, i), t, active == Some(i), enabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if enabled {
                            this.kb_set_sleep(deep, v, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(label(title, 12.0, TEXT_2).font_weight(FontWeight::MEDIUM).w(px(78.0)).flex_none().truncate())
            .child(segmented_spring(id, active, opts.len(), pills).flex_1().min_w(px(0.0)))
    }

    fn kb_sleep_section(&self, kb: &KeyboardState, lang: &str, cx: &mut Context<Self>) -> Div {
        let on = kb.supports_sleep_time;
        let fmt = |s: u16| if s >= 60 { format!("{}m", s / 60) } else { format!("{s}s") };
        div()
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
                    .child(section_heading(i18n::tr(lang, "kb.sleep_title")).truncate())
                    .child(self.kb_pill(
                        35,
                        if on {
                            format!("{} · {}", fmt(kb.sleep.rf24_idle_secs), fmt(kb.sleep.rf24_deep_secs))
                        } else {
                            "—".to_string()
                        },
                        if on { POSITIVE } else { TEXT_3 },
                    )),
            )
            .child(self.kb_sleep_row("spring-kb-sleep-idle", i18n::tr(lang, "kb.sleep_idle"), &SLEEP_IDLE, kb.sleep.rf24_idle_secs, false, on, cx))
            .child(self.kb_sleep_row("spring-kb-sleep-deep", i18n::tr(lang, "kb.sleep_deep"), &SLEEP_DEEP, kb.sleep.rf24_deep_secs, true, on, cx))
            .when(!on, |d| d.child(label(i18n::tr(lang, "kb.sleep_unsupported"), 11.0, TEXT_3)))
    }

    fn kb_reset_row(&self, dev: &DeviceState, lang: &str, cx: &mut Context<Self>) -> Div {
        let did = dev.id.clone();
        div()
            .w_full()
            .p(px(10.0))
            .rounded(px(9.0))
            .bg(CRITICAL.alpha(0.05))
            .border_1()
            .border_color(CRITICAL.alpha(0.22))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(label(i18n::tr(lang, "kb.factory_reset_desc"), 11.0, TEXT_3).flex_1().min_w(px(0.0)))
            .child(
                danger_button("kb-reset-btn", i18n::tr(lang, "kb.factory_reset")).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.kb_reset_confirm = Some(did.clone());
                        cx.notify();
                    },
                )),
            )
    }

    fn kb_stage_maintenance_row(&self, dev: &DeviceState, lang: &str, cx: &mut Context<Self>) -> Div {
        let did = dev.id.clone();
        let did2 = dev.id.clone();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                button("kb-calibrate-btn", i18n::tr(lang, "kb.calibrate"), ButtonKind::Secondary)
                    .flex_1()
                    .child(icon("icons/refresh.svg", 12.0, TEXT_2))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(DeviceCommand::KbCalibrateStart { device_id: did.clone() }, cx);
                    })),
            )
            .child(
                danger_button("kb-reset-btn", i18n::tr(lang, "kb.factory_reset"))
                    .flex_1()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kb_reset_confirm = Some(did2.clone());
                        cx.notify();
                    })),
            )
    }
}

// ── Keymap tab (L0 / Fn · combos · disabled) ───────────────────────

impl GearAppView {
    fn kb_keymap_slot(&self, kb: &KeyboardState) -> u8 {
        let all = kui::layout_slots(kb);
        if all.contains(&self.kb_remap_slot) {
            self.kb_remap_slot
        } else {
            kui::slots_for_hid(kb, &[26]).first().copied().or(all.first().copied()).unwrap_or(0)
        }
    }

    /// `(remapped, disabled, fn_bound)` counts over the physical layout.
    fn kb_keymap_counts(kb: &KeyboardState) -> (usize, usize, usize) {
        let rows = kui::layout_rows(kb);
        let (mut re, mut off, mut fnb) = (0, 0, 0);
        for cap in rows.iter().flat_map(|r| r.iter()) {
            let adv = kb.keys.get(cap.slot as usize).is_some_and(|k| matches!(k.mode, 2..=5));
            let e = layer_entry(kb, cap, 0);
            if adv {
                // Advanced keys are configured in Phím từ, not counted as remaps.
            } else if e == [0; 4] {
                off += 1;
            } else if e != kui::default_entry(cap) {
                re += 1;
            }
            if layer_entry(kb, cap, 1) != [0; 4] {
                fnb += 1;
            }
        }
        (re, off, fnb)
    }

    fn kb_layer_switch(&self, kb: &KeyboardState, w: f32, lang: &str, cx: &mut Context<Self>) -> Div {
        let fn_ok = kb.supports_fn_layer;
        let items = [("kb.layer_base", true), ("kb.layer_fn", fn_ok)];
        let pills: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(i, &(k, en))| {
                segment(("kb-layer", i), i18n::tr(lang, k), self.kb_layer as usize == i, en)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if en {
                            this.kb_layer = i as u8;
                            cx.notify();
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        segmented_spring("spring-kb-layer", Some(self.kb_layer as usize), 2, pills)
            .w(px(w))
            .flex_none()
            .when(self.kb_layer == 1, |d| d.border_color(FN_VIOLET.alpha(0.55)))
    }

    fn kb_keymap_map_panel(&self, kb: &KeyboardState, geo: &MapGeo, lang: &str, cx: &mut Context<Self>) -> Div {
        let compact = geo.compact;
        let (re, off, fnb) = Self::kb_keymap_counts(kb);
        let fn_layer = self.kb_layer == 1;
        let pills = if fn_layer {
            div().flex().gap(px(6.0)).child(self.kb_pill(
                36,
                i18n::tr_fmt(lang, "kb.fn_count", &[("count", &fnb.to_string())]),
                FN_VIOLET,
            ))
        } else {
            div()
                .flex()
                .gap(px(6.0))
                .child(self.kb_pill(37, i18n::tr_fmt(lang, "kb.remapped", &[("count", &re.to_string())]), POSITIVE))
                .when(off > 0, |d| {
                    d.child(self.kb_pill(
                        38,
                        i18n::tr_fmt(lang, "kb.dock_disabled", &[("count", &off.to_string())]),
                        CRITICAL,
                    ))
                })
        };
        let sw = |c: Rgba| div().size(px(9.0)).rounded(px(2.5)).bg(c.alpha(0.25)).border_1().border_color(c);
        let legend = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(14.0))
            .child(legend_item(sw(ACCENT), i18n::tr(lang, "kb.legend_selected")))
            .when(!fn_layer, |d| {
                d.child(legend_item(sw(POSITIVE), i18n::tr(lang, "kb.legend_remapped")))
                    .child(legend_item(sw(CRITICAL), i18n::tr(lang, "kb.legend_disabled")))
            })
            .when(fn_layer, |d| d.child(legend_item(sw(FN_VIOLET), i18n::tr(lang, "kb.legend_fn"))))
            .child(div().flex_1())
            .child(
                label(i18n::tr(lang, if fn_layer { "kb.fn_hint" } else { "kb.remap_hint" }), 11.0, TEXT_3).truncate(),
            );
        kb_map_shell(
            geo,
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .min_w(px(0.0))
                        .child(section_heading(i18n::tr(lang, "kb.keymap_title")).whitespace_nowrap())
                        .child(self.kb_layer_switch(kb, if compact { 240.0 } else { 280.0 }, lang, cx)),
                )
                .child(pills),
            self.kb_board(kb, BoardMode::Keymap, geo.bw, geo.k, lang, cx),
            legend,
        )
        .when(fn_layer, |d| d.border_color(FN_VIOLET.alpha(0.30)))
    }

    /// Original → new keycap diagram with layer-aware actions.
    fn kb_remap_diagram(&self, kb: &KeyboardState, slot: u8, compact: bool, lang: &str, cx: &mut Context<Self>) -> Div {
        let fn_layer = self.kb_layer == 1;
        let tint = if fn_layer { FN_VIOLET } else { ACCENT };
        let cap = kui::cap_for_slot(kb, slot);
        let legend = cap.as_ref().map(|c| c.legend.to_string()).unwrap_or_else(|| format!("#{slot}"));
        let (cur, def) = match cap.as_ref() {
            Some(c) => (layer_entry(kb, c, self.kb_layer), layer_default(c, self.kb_layer)),
            None => ([0; 4], [0; 4]),
        };
        let off_lbl = i18n::tr(lang, "buttons.bind_disabled");
        let new_txt = if fn_layer && cur == [0; 4] { "—".to_string() } else { kui::keymap_entry_label(cur, &off_lbl) };
        let new_col = if !fn_layer && cur == [0; 4] {
            CRITICAL
        } else if cur != def {
            if fn_layer { FN_VIOLET } else { POSITIVE }
        } else {
            TEXT
        };
        let kc = |t: String, col: Rgba, ring: Option<Rgba>, cap_lbl: String| {
            let size = if t.chars().count() > 5 { 10.5 } else { 13.0 };
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(kui::ui_keycap(t, 64.0, 46.0, size, col, ring))
                .child(label(cap_lbl, 10.5, TEXT_3))
        };
        let caps = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(kc(legend.clone(), TEXT_2, None, i18n::tr(lang, "kb.remap_original")))
            .child(label("→", 16.0, tint).mb(px(14.0)))
            .child(kc(new_txt, new_col, Some(tint), i18n::tr(lang, "kb.remap_new")));
        let mut actions = div().flex().flex_col().gap(px(6.0)).w_full();
        if fn_layer {
            actions = actions.child(
                button("kb-fn-clear", i18n::tr(lang, "kb.fn_clear"), ButtonKind::Ghost)
                    .w_full()
                    .on_click(cx.listener(move |this, _, _, cx| this.kb_bind(slot, [0; 4], cx))),
            );
        } else {
            actions = actions
                .child(
                    button("kb-remap-disable", i18n::tr(lang, "kb.remap_disable"), ButtonKind::Ghost)
                        .w_full()
                        .on_click(cx.listener(move |this, _, _, cx| this.kb_bind(slot, [0; 4], cx))),
                )
                .child(
                    button("kb-remap-restore", i18n::tr(lang, "kb.remap_restore_key"), ButtonKind::Secondary)
                        .w_full()
                        .on_click(cx.listener(move |this, _, _, cx| this.kb_bind(slot, def, cx))),
                );
        }
        let title = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                section_heading(if compact {
                    i18n::tr(lang, "kb.remap_short")
                } else {
                    i18n::tr_fmt(lang, "kb.remap_selected_short", &[("key", &legend)])
                })
                .truncate(),
            )
            .child(value_pill(i18n::tr(lang, if fn_layer { "kb.layer_fn" } else { "kb.layer_base" }), tint));
        if compact {
            div().w_full().h_full().flex().flex_col().gap(px(8.0)).child(title).child(caps).child(div().flex_1()).child(actions)
        } else {
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(title)
                .child(div().w_full().flex().items_center().gap(px(16.0)).child(caps).child(div().flex_1().min_w(px(0.0)).child(actions)))
        }
    }

    fn kb_remap_options(&self, kb: &KeyboardState, slot: u8, lang: &str, cx: &mut Context<Self>) -> Div {
        let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
        let cats: &[&str] = if is_rk {
            &["kb.remap_cat_alnum", "kb.remap_cat_nav", "kb.remap_cat_fn", "kb.remap_cat_system"]
        } else {
            &["kb.remap_cat_alnum", "kb.remap_cat_nav", "kb.remap_cat_fn", "kb.remap_cat_system", "kb.remap_cat_mouse"]
        };
        let cat = self.kb_remap_category.min(cats.len() - 1);
        let pills: Vec<AnyElement> = cats
            .iter()
            .enumerate()
            .map(|(i, k)| {
                segment(("kb-remap-cat", i), i18n::tr(lang, k), cat == i, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kb_remap_category = i;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let cur = kui::cap_for_slot(kb, slot).map(|c| layer_entry(kb, &c, self.kb_layer)).unwrap_or([0; 4]);
        let tint = if self.kb_layer == 1 { FN_VIOLET } else { ACCENT };
        let tiles: Vec<AnyElement> = kui::remap_options(cat)
            .into_iter()
            .enumerate()
            .map(|(i, (t, e))| {
                key_tile(("kb-remap-opt", i), t, cur == e, tint)
                    .on_click(cx.listener(move |this, _, _, cx| this.kb_bind(slot, e, cx)))
                    .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(segmented_spring("spring-kb-remap-cat", Some(cat), cats.len(), pills).w_full())
            .child(
                div()
                    .id("kb-remap-grid")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(div().w_full().flex().flex_wrap().gap(px(4.0)).children(tiles)),
            )
    }

    fn kb_combo_builder(&self, kb: &KeyboardState, slot: u8, compact: bool, lang: &str, cx: &mut Context<Self>) -> Div {
        let mods = self.kb_combo_mods;
        let names = [("Ctrl", 0x01u8), ("Shift", 0x02), ("Alt", 0x04), ("Win", 0x08)];
        let chips: Vec<AnyElement> = names
            .iter()
            .enumerate()
            .map(|(i, &(t, bit))| {
                chip(("kb-combo-mod", i), t, mods & bit != 0)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next = this.kb_combo_mods ^ bit;
                        if next != 0 {
                            this.kb_combo_mods = next;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let cur = kui::cap_for_slot(kb, slot).map(|c| layer_entry(kb, &c, self.kb_layer)).unwrap_or([0; 4]);
        let tint = if self.kb_layer == 1 { FN_VIOLET } else { ACCENT };
        let preview = kui::keymap_entry_label([0, mods, 0, 0], "—") + "+…";
        let tiles: Vec<AnyElement> = kui::remap_options(0)
            .into_iter()
            .chain(kui::remap_options(2))
            .enumerate()
            .map(|(i, (t, e))| {
                let entry = [0, mods, e[2], 0];
                key_tile(("kb-combo-key", i), t, cur == entry, tint)
                    .on_click(cx.listener(move |this, _, _, cx| this.kb_bind(slot, entry, cx)))
                    .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .children(chips)
                    .child(div().w(px(6.0)))
                    .child(value_pill(preview, tint))
                    .child(div().flex_1())
                    .when(compact, |d| d.child(label(i18n::tr(lang, "kb.combo_hint"), 11.0, TEXT_3).truncate())),
            )
            .child(
                div()
                    .id("kb-combo-grid")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(div().w_full().flex().flex_wrap().gap(px(4.0)).children(tiles)),
            )
    }

    fn kb_disabled_list(&self, kb: &KeyboardState, lang: &str, cx: &mut Context<Self>) -> Div {
        let rows = kui::layout_rows(kb);
        let off: Vec<(u8, &'static str, [u8; 4])> = rows
            .iter()
            .flat_map(|r| r.iter())
            .filter(|c| layer_entry(kb, c, 0) == [0; 4])
            .map(|c| (c.slot, c.legend, kui::default_entry(c)))
            .collect();
        let restore_all: Vec<(u8, [u8; 4])> = off.iter().map(|&(s, _, e)| (s, e)).collect();
        let chips: Vec<AnyElement> = off
            .iter()
            .map(|&(s, lg, e)| {
                div()
                    .id(("kb-off-key", s as usize))
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(6.5))
                    .bg(CRITICAL.alpha(0.10))
                    .border_1()
                    .border_color(CRITICAL.alpha(0.40))
                    .cursor_pointer()
                    .hover(|st| st.bg(HOVER).border_color(HAIRLINE_STRONG))
                    .child(label(lg, 11.5, TEXT).font_weight(FontWeight::MEDIUM))
                    .child(icon("icons/reset.svg", 11.0, TEXT_3))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some((id, _)) = this.kb_live(cx) {
                            this.send(DeviceCommand::KbSetKeyBinding { device_id: id, matrix_index: s, entry: e }, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        let empty = off.is_empty();
        div()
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
                    .child(section_heading(i18n::tr(lang, "kb.disabled_title")).truncate())
                    .when(!empty, |d| {
                        d.child(
                            button("kb-off-restore-all", i18n::tr(lang, "kb.disabled_restore_all"), ButtonKind::Ghost)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some((id, _)) = this.kb_live(cx) {
                                        for &(s, e) in restore_all.iter() {
                                            this.send(
                                                DeviceCommand::KbSetKeyBinding { device_id: id.clone(), matrix_index: s, entry: e },
                                                cx,
                                            );
                                        }
                                    }
                                })),
                        )
                    }),
            )
            .when(empty, |d| {
                d.child(
                    div()
                        .w_full()
                        .py(px(14.0))
                        .rounded(px(9.0))
                        .bg(WELL)
                        .border_1()
                        .border_color(HAIRLINE)
                        .flex()
                        .justify_center()
                        .child(label(i18n::tr(lang, "kb.disabled_empty"), 11.5, TEXT_3)),
                )
            })
            .when(!empty, |d| d.child(div().w_full().flex().flex_wrap().gap(px(6.0)).children(chips)))
    }

    pub(super) fn keyboard_keymap_tab(
        &self,
        _dev: &DeviceState,
        kb: &KeyboardState,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tier = LayoutTier::from_viewport(viewport);
        let compact = tier == LayoutTier::Compact;
        let geo = kb_map_geo(kb, viewport);
        let slot = self.kb_keymap_slot(kb);
        let (_, off, _) = Self::kb_keymap_counts(kb);

        if compact {
            let dock_content_h = KB_DOCK_CONTENT_H;
            let map = self.kb_keymap_map_panel(kb, &geo, lang, cx);
            let tab = self.kb_keymap_dock.min(2);
            let names = [
                i18n::tr(lang, "kb.dock_functions"),
                i18n::tr(lang, "kb.dock_combo"),
                i18n::tr_fmt(lang, "kb.dock_disabled", &[("count", &off.to_string())]),
            ];
            let pills: Vec<AnyElement> = names
                .into_iter()
                .enumerate()
                .map(|(i, t)| {
                    segment(("kb-km-tab", i), t, tab == i, true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.kb_keymap_dock = i;
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect();
            let with_diagram = |right: Div, this: &Self, cx: &mut Context<Self>| {
                div()
                    .size_full()
                    .flex()
                    .gap(px(16.0))
                    .child(div().w(px(232.0)).flex_none().h_full().child(this.kb_remap_diagram(kb, slot, true, lang, cx)))
                    .child(vrule())
                    .child(right.flex_1().min_w(px(0.0)))
                    .into_any_element()
            };
            let content: AnyElement = match tab {
                0 => {
                    let r = self.kb_remap_options(kb, slot, lang, cx);
                    with_diagram(r, self, cx)
                }
                1 => {
                    let r = self.kb_combo_builder(kb, slot, true, lang, cx);
                    with_diagram(r, self, cx)
                }
                _ => div()
                    .id("kb-off-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .child(self.kb_disabled_list(kb, lang, cx))
                    .into_any_element(),
            };
            let dock = panel()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(segmented_spring("spring-kb-km", Some(tab), 3, pills).w(px(440.0)).flex_none())
                        .child(
                            label(
                                i18n::tr_fmt(lang, "kb.remap_selected_short", &[("key", &key_name(kb, slot))]),
                                11.5,
                                TEXT_3,
                            )
                            .truncate(),
                        ),
                )
                .child(div().w_full().h(px(dock_content_h)).child(content));
            return self
                .kb_drag_root("kb-km-root", cx)
                .flex()
                .flex_col()
                .gap(px(geo.gap))
                .child(self.nav_in("kb-km-map-in", 0, map))
                .child(self.nav_in("kb-km-dock-in", 30, dock))
                .into_any_element();
        }

        // Stage / Wide: map + selected-key card (same geometry as Phím từ),
        // then functions | combo.
        let gap = geo.gap;
        let map = self.kb_keymap_map_panel(kb, &geo, lang, cx);
        let side = panel()
            .flex_1()
            .min_w(px(0.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .overflow_hidden()
            .child(self.kb_remap_diagram(kb, slot, false, lang, cx))
            .child(divider())
            .child(
                div()
                    .id("kb-off-scroll-stage")
                    .w_full()
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(self.kb_disabled_list(kb, lang, cx)),
            );
        let col1 = stage_col("kb-km-c1")
            .flex_1()
            .child(card_title(i18n::tr(lang, "kb.dock_functions"), None))
            .child(div().w_full().flex_1().min_h(px(160.0)).child(self.kb_remap_options(kb, slot, lang, cx)));
        let col2 = stage_col("kb-km-c2")
            .flex_1()
            .child(card_title(i18n::tr(lang, "kb.dock_combo"), Some(i18n::tr(lang, "kb.combo_hint"))))
            .child(div().w_full().flex_1().min_h(px(120.0)).child(self.kb_combo_builder(kb, slot, false, lang, cx)));
        self.kb_drag_root("kb-km-root", cx)
            .min_h(px(geo.avail_h))
            .flex()
            .flex_col()
            .gap(px(gap))
            .child(
                div()
                    .w_full()
                    .h(px(geo.top_h))
                    .flex_none()
                    .flex()
                    .items_stretch()
                    .gap(px(gap))
                    .child(self.nav_in("kb-km-map-in", 0, map.w(px(geo.map_w)).flex_none()))
                    .child(self.nav_in("kb-km-side-in", 20, side)),
            )
            .child(
                div()
                    .w_full()
                    .h(px(geo.bottom_h()))
                    .flex_none()
                    .flex()
                    .items_stretch()
                    .gap(px(gap))
                    .child(self.nav_in("kb-km-c1-in", 30, col1))
                    .child(self.nav_in("kb-km-c2-in", 45, col2)),
            )
            .into_any_element()
    }
}

// ── RGB lighting tab (live map · effects · side LEDs) ───────────────────────

impl GearAppView {
    fn kb_light_map_panel(&self, kb: &KeyboardState, geo: &MapGeo, lang: &str, cx: &mut Context<Self>) -> Div {
        let mode_key = kui::rgb_mode_i18n_key_for(kb, kb.rgb.mode);
        let on = kb.rgb.mode != 0 && kb.rgb.brightness > 0;
        let max_b = kb.max_brightness.max(1);
        let max_s = kb.max_speed.max(1);
        let bri_pct = (kb.rgb.brightness.min(max_b) as u32 * 100) / max_b as u32;
        let strip: Vec<AnyElement> = kui::effect_strip_for(kb, kb.rgb.mode)
            .into_iter()
            .map(|c| div().flex_1().h_full().bg(if on { c } else { rgb(0x2a2f39) }).into_any_element())
            .collect();
        let hint_key = if !on {
            "kb.rgb_off_hint"
        } else if kb.supports_per_key_rgb && kb.rgb.mode == 14 {
            "kb.rk_per_key_hint"
        } else {
            "kb.rgb_live_hint"
        };
        kb_map_shell(
            geo,
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .min_w(px(0.0))
                        .child(section_heading(i18n::tr(lang, "kb.light_live_title")).whitespace_nowrap())
                        .child(value_pill(i18n::tr(lang, mode_key), if on { ACCENT } else { TEXT_3 })),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(px(6.0))
                        .child(self.kb_pill(
                            39,
                            format!("☀ {bri_pct}%"),
                            if on { ACCENT } else { TEXT_3 },
                        ))
                        .child(self.kb_pill(
                            40,
                            format!("» {}/{max_s}", kb.rgb.speed.clamp(kb.min_speed, max_s)),
                            if on { FN_VIOLET } else { TEXT_3 },
                        ))
                        .when_some(kb.side_rgb, |d, s| {
                            d.child(value_pill(
                                i18n::tr(lang, if s.mode != 0 { "kb.side_on" } else { "kb.side_off" }),
                                if s.mode != 0 { POSITIVE } else { TEXT_3 },
                            ))
                        }),
                ),
            self.kb_board(kb, BoardMode::Lighting, geo.bw, geo.k, lang, cx),
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(div().w(px(180.0)).h(px(5.0)).flex_none().rounded_full().overflow_hidden().flex().children(strip))
                .child(label(i18n::tr(lang, hint_key), 11.0, TEXT_3).truncate()),
        )
    }

    fn kb_side_content(&self, kb: &KeyboardState, compact: bool, lang: &str, cx: &mut Context<Self>) -> Div {
        let has = kb.side_rgb.is_some();
        let st = kb.side_rgb.unwrap_or(kb.rgb);
        let on = has && st.mode != 0;
        let modes: Vec<AnyElement> = kui::KB_RGB_MODES
            .iter()
            .take(5)
            .enumerate()
            .map(|(i, &(m, key))| {
                chip(("kb-side-mode", i), i18n::tr(lang, key), st.mode == m)
                    .on_click(cx.listener(move |this, _, _, cx| this.kb_set_rgb_target(true, |r| r.mode = m, cx)))
                    .into_any_element()
            })
            .collect();
        let bri = self.kb_slider(
            KbSlider::SideBrightness,
            st.brightness.min(4) as f32,
            None,
            (0.0, 4.0, 1.0, 1.0),
            &[1.0, 2.0, 3.0],
            on,
            ACCENT,
            cx,
        );
        let spd = self.kb_slider(
            KbSlider::SideSpeed,
            st.speed.min(4) as f32,
            None,
            (0.0, 4.0, 1.0, 1.0),
            &[1.0, 2.0, 3.0],
            on,
            FN_VIOLET,
            cx,
        );
        let bri = self.kb_slider_block(KbSlider::SideBrightness, 
            i18n::tr(lang, "kb.rgb_brightness"),
            format!("{}%", st.brightness.min(4) as u32 * 25),
            ACCENT,
            bri,
            None,
        );
        let spd = self.kb_slider_block(KbSlider::SideSpeed, i18n::tr(lang, "kb.rgb_speed"), format!("{}/4", st.speed.min(4)), FN_VIOLET, spd, None);
        let sliders = if compact {
            div()
                .w_full()
                .flex()
                .gap(px(16.0))
                .child(div().flex_1().min_w(px(0.0)).child(bri))
                .child(div().flex_1().min_w(px(0.0)).child(spd))
        } else {
            div().w_full().flex().flex_col().gap(px(10.0)).child(bri).child(spd)
        };
        let notice = (!has).then(|| {
            div()
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(8.0))
                .bg(WELL)
                .border_1()
                .border_color(HAIRLINE_STRONG)
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon("icons/alert.svg", 13.0, TEXT_3))
                .child(label(i18n::tr(lang, "kb.side_unsupported"), 11.5, TEXT_2).truncate())
        });
        let controls = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(if compact { 10.0 } else { 12.0 }))
            .when(!has, |d| d.opacity(0.42))
            .child(div().w_full().flex().flex_wrap().gap(px(5.0)).children(modes))
            .child(sliders)
            .child(self.kb_rgb_colors(st, true, lang, cx));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .when(!compact, |d| {
                d.child(card_title(i18n::tr(lang, "kb.light_side_title"), Some(i18n::tr(lang, "kb.side_desc"))))
            })
            .when_some(notice, |d, n| d.child(n))
            .child(controls)
    }

    pub(super) fn keyboard_lighting_tab(
        &self,
        _dev: &DeviceState,
        kb: &KeyboardState,
        viewport: Size<Pixels>,
        lang: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tier = LayoutTier::from_viewport(viewport);
        let compact = tier == LayoutTier::Compact;
        let geo = kb_map_geo(kb, viewport);
        let has_side = kb.side_rgb.is_some();
        let is_rk = kb.proto == KeyboardProtocol::RoyalKludge;
        let single_led = !kb.supports_rgb_color;
        let has_second = has_side || is_rk;

        if compact {
            let dock_content_h = KB_DOCK_CONTENT_H;
            let map = self.kb_light_map_panel(kb, &geo, lang, cx);
            let tab = if has_second { self.kb_light_dock.min(1) } else { 0 };
            let names = [
                i18n::tr(lang, if single_led { "kb.tab_backlight" } else { "kb.rgb_title" }),
                i18n::tr(lang, if is_rk { "kb.rk_sleep_title" } else { "kb.light_side_title" }),
            ];
            let pills: Vec<AnyElement> = names
                .into_iter()
                .enumerate()
                .map(|(i, t)| {
                    segment(("kb-light-tab", i), t, tab == i, true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.kb_light_dock = i;
                            this.kb_slider_drag = None;
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect();
            let content: AnyElement = if tab == 0 {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("kb-rgb-effects-scroll-c")
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .child(self.kb_rgb_effects(kb, 6, 38.0, lang, cx)),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_end()
                            .gap(px(18.0))
                            .child(div().flex_1().min_w(px(0.0)).child(self.kb_rgb_sliders(kb, lang, cx))),
                    )
                    .when(kb.supports_rgb_color, |d| d.child(self.kb_rgb_colors(kb.rgb, false, lang, cx)))
                    .when(single_led, |d| {
                        d.child(label(i18n::tr(lang, "kb.rk_single_note"), 11.0, TEXT_3).truncate())
                    })
                    .into_any_element()
            } else if is_rk {
                self.kb_rk_sleep_and_per_key(kb, true, lang, cx).into_any_element()
            } else {
                self.kb_side_content(kb, true, lang, cx).into_any_element()
            };
            let dock = panel()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .map(|d| {
                            if has_second {
                                d.child(segmented_spring("spring-kb-light", Some(tab), 2, pills).w(px(340.0)).flex_none())
                            } else {
                                drop(pills);
                                d.child(section_heading(i18n::tr(lang, "kb.rgb_title")).whitespace_nowrap())
                            }
                        })
                        .child(
                            label(
                                i18n::tr(
                                    lang,
                                    if tab == 0 {
                                        "kb.rgb_tune_hint"
                                    } else if is_rk {
                                        "kb.rk_sleep_desc"
                                    } else {
                                        "kb.side_desc"
                                    },
                                ),
                                11.5,
                                TEXT_3,
                            )
                            .truncate(),
                        ),
                )
                .child(div().w_full().h(px(dock_content_h)).child(content));
            return self
                .kb_drag_root("kb-light-root", cx)
                .flex()
                .flex_col()
                .gap(px(geo.gap))
                .child(self.nav_in("kb-light-map-in", 0, map))
                .child(self.nav_in("kb-light-dock-in", 30, dock))
                .into_any_element();
        }

        // Stage / Wide: live map + effects card (same geometry as Phím từ),
        // then tune | side lighting (or RK84 sleep + per-key controls).
        let gap = geo.gap;
        let map = self.kb_light_map_panel(kb, &geo, lang, cx);
        let card_h = if is_rk {
            40.0
        } else {
            ((geo.top_h - 2.0 - 32.0 - 30.0 - 5.0 * 6.0) / 6.0).clamp(36.0, 56.0).floor()
        };
        let effects = panel()
            .flex_1()
            .min_w(px(0.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .overflow_hidden()
            .child(card_title(i18n::tr(lang, "kb.rgb_effects_title"), None))
            .child(
                div()
                    .id("kb-rgb-effects-scroll-s")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(self.kb_rgb_effects(kb, 2, card_h, lang, cx)),
            );
        let tune_title = i18n::tr(lang, if single_led { "kb.rgb_brightness" } else { "kb.rgb_tune_title" });
        let tune = stage_col("kb-light-c1")
            .flex_1()
            .child(card_title(tune_title, Some(i18n::tr(lang, "kb.rgb_tune_hint"))))
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(20.0))
                    .child(div().flex_1().min_w(px(0.0)).child(self.kb_rgb_sliders_stacked(kb, lang, cx)))
                    .when(kb.supports_rgb_color, |d| {
                        d.child(vrule())
                            .child(div().flex_1().min_w(px(0.0)).child(self.kb_rgb_colors(kb.rgb, false, lang, cx)))
                    })
                    .when(single_led, |d| {
                        d.child(vrule())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .items_center()
                                    .child(label(i18n::tr(lang, "kb.rk_single_note"), 12.0, TEXT_3)),
                            )
                    }),
            );
        let side = if is_rk {
            Some(stage_col("kb-light-c2").flex_1().child(self.kb_rk_sleep_and_per_key(kb, false, lang, cx)))
        } else if has_side {
            Some(stage_col("kb-light-c2").flex_1().child(self.kb_side_content(kb, false, lang, cx)))
        } else {
            None
        };
        self.kb_drag_root("kb-light-root", cx)
            .min_h(px(geo.avail_h))
            .flex()
            .flex_col()
            .gap(px(gap))
            .child(
                div()
                    .w_full()
                    .h(px(geo.top_h))
                    .flex_none()
                    .flex()
                    .items_stretch()
                    .gap(px(gap))
                    .child(self.nav_in("kb-light-map-in", 0, map.w(px(geo.map_w)).flex_none()))
                    .child(self.nav_in("kb-light-side-in", 20, effects)),
            )
            .child(
                div()
                    .w_full()
                    .h(px(geo.bottom_h()))
                    .flex_none()
                    .flex()
                    .items_stretch()
                    .gap(px(gap))
                    .child(self.nav_in("kb-light-c1-in", 30, tune))
                    .when_some(side, |d, s| d.child(self.nav_in("kb-light-c2-in", 45, s))),
            )
            .into_any_element()
    }

    /// Brightness / speed stacked vertically (Stage tune column).
    fn kb_rgb_sliders_stacked(&self, kb: &KeyboardState, lang: &str, cx: &mut Context<Self>) -> Div {
        let on = kb.rgb.mode != 0 && kb.rgb.brightness > 0;
        let max_b = kb.max_brightness.max(1);
        let min_s = kb.min_speed;
        let max_s = kb.max_speed.max(min_s + 1);
        let b_ticks: Vec<f32> = (1..max_b).map(|t| t as f32).collect();
        let s_ticks: Vec<f32> = ((min_s + 1)..max_s).map(|t| t as f32).collect();
        let bri_val = kb.rgb.brightness.min(max_b);
        let spd_val = kb.rgb.speed.clamp(min_s, max_s);
        let bri_pct = (bri_val as u32 * 100) / max_b as u32;
        let bri = self.kb_slider(KbSlider::Brightness, bri_val as f32, None, (0.0, max_b as f32, 1.0, 1.0), &b_ticks, true, ACCENT, cx);
        let spd = self.kb_slider(KbSlider::Speed, spd_val as f32, None, (min_s as f32, max_s as f32, 1.0, 1.0), &s_ticks, on, FN_VIOLET, cx);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.kb_slider_block(KbSlider::Brightness, 
                i18n::tr(lang, "kb.rgb_brightness"),
                format!("{bri_pct}%"),
                ACCENT,
                bri,
                None,
            ))
            .child(self.kb_slider_block(KbSlider::Speed, i18n::tr(lang, "kb.rgb_speed"), format!("{spd_val}/{max_s}"), FN_VIOLET, spd, None))
    }
}
