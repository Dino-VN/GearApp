//! Flagship Keyboard Studio — 2.5D interactive Hall Effect map with multi-select,
//! live switch cross-section, real drag sliders, Live-RGB preview and a visual
//! remapper for **Akko MOD 007 HE (75%)** and **MonsGeek FUN60 PRO (60%)**.
//!
//! Pure UI layer: every hardware change goes through the existing
//! `DeviceCommand::Kb*` pipeline (`GearAppView::send`), so HID driver logic and
//! `KeyboardState` stay untouched.

use super::*;
use crate::device::{KeyboardRgbState, MagneticKeyConfig};
use crate::keyboard_ui as kui;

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
    DksTravel = 8,
    MtTime = 9,
}

/// Painted track bounds per [`KbSlider`] (captured during prepaint).
pub type KbSliderBounds = Rc<RefCell<[Option<Bounds<Pixels>>; KbSlider::MtTime as usize + 1]>>;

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
        let s: String = t
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        s.parse().unwrap_or(0.0)
    }

    fn track(&self, key: u8, text: &str) -> KbRoll {
        let num = Self::lead_num(text);
        let mut m = self.0.borrow_mut();
        let r = m.entry(key).or_insert_with(|| KbRoll {
            from: text.into(),
            to: text.into(),
            num,
            epoch: 0,
            dir: 1.0,
        });
        if r.to != text {
            r.dir = if num >= r.num { 1.0 } else { -1.0 };
            r.from = std::mem::replace(&mut r.to, text.to_string());
            r.num = num;
            r.epoch = r.epoch.wrapping_add(1);
        }
        r.clone()
    }

    pub(super) fn slider_digits(
        &self,
        which: KbSlider,
        text: &str,
        direct: bool,
        color: Rgba,
    ) -> Div {
        let key = which as u8;
        if direct {
            self.0.borrow_mut().remove(&key);
        }
        let r = self.track(key, text);
        rolling_str(
            "v2-kb-value",
            key as usize,
            &r.from,
            &r.to,
            r.epoch,
            r.dir,
            12.0,
            FontWeight::SEMIBOLD,
            color,
        )
    }

    /// Forget history (device switch) so the next frame renders statically.
    pub fn reset(&self) {
        self.0.borrow_mut().clear();
    }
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

// ── Handlers ─────────────────────────────────────────────────────────────────

impl GearAppView {
    /// Live `(device_id, KeyboardState)` of the selected device (post-optimistic).
    pub(super) fn kb_live(&self, cx: &App) -> Option<(String, KeyboardState)> {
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
    pub(super) fn kb_set_param(&mut self, which: KbSlider, raw: u16, cx: &mut Context<Self>) {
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
                let use_global =
                    !kb.per_key_magnetism_supported || (!explicit && st.rt_on == st.count);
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
}
