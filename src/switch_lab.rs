//! Deep state machine and lifecycle controller for the Hall Effect Switch Lab.
//!
//! Encapsulates interactive drag testing, animated press simulation, live
//! hardware `0x1B` analog travel telemetry, and fallback host key tracking
//! behind a small interface that emits pure [`DeviceCommand`] transitions.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{Bounds, Pixels};

use crate::device::{DeviceCommand, KeyboardState, MagneticKeyConfig};

/// Latest real-time analog travel sample forwarded from the HID worker.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveTravelSample {
    pub device_id: String,
    pub depth_mm: f32,
    pub seq: u64,
}

/// Read-only view of [`SwitchLab`] rendered by the UI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchLabSnapshot {
    pub depth_mm: f32,
    pub prev_depth: f32,
    pub active: bool,
    pub triggered: bool,
    pub extreme: f32,
    pub done_hint: bool,
    pub live_listening: bool,
    pub live_sensor_attached: bool,
    pub live_hardware_seen: bool,
    pub live_pressed_hid: Option<u8>,
}

/// Result of handling a host `KeyDown` event while the Switch Lab may be live.
#[derive(Clone, Debug)]
pub enum LiveKeyOutcome {
    /// Switch Lab is not listening; let normal shortcuts/handlers run.
    Ignored,
    /// User pressed Escape to exit live mode; dispatch the returned HID cleanup commands.
    Stopped(Vec<DeviceCommand>),
    /// Key event was consumed by live testing; optionally highlight `select_slot` on the board.
    Consumed { select_slot: Option<u8> },
}

/// Deep controller for the Hall Effect switch cross-section lab.
pub struct SwitchLab {
    depth_mm: f32,
    active: bool,
    triggered: bool,
    extreme: f32,
    prev_depth: f32,
    done_hint: bool,
    drag_origin: Option<(f32, f32)>,
    sim_started: Option<Instant>,
    /// Active live-test session target (real device ID or demo device ID).
    live_device_id: Option<String>,
    /// True if `live_device_id` is a real hardware device that accepts `0x1B` commands.
    live_is_hardware: bool,
    /// True once the HID worker confirms the vendor analog input handle is attached.
    live_sensor_attached: bool,
    /// True once at least one hardware `0x1B` sample has arrived in this live session.
    live_hardware_seen: bool,
    /// Monotonic sequence number of the last consumed [`LiveTravelSample`].
    last_travel_seq: u64,
    /// Currently held host HID usage code (used to highlight the key / fallback depth).
    live_pressed_hid: Option<u8>,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

impl Default for SwitchLab {
    fn default() -> Self {
        Self {
            depth_mm: 0.0,
            active: false,
            triggered: false,
            extreme: 0.0,
            prev_depth: 0.0,
            done_hint: false,
            drag_origin: None,
            sim_started: None,
            live_device_id: None,
            live_is_hardware: false,
            live_sensor_attached: false,
            live_hardware_seen: false,
            last_travel_seq: 0,
            live_pressed_hid: None,
            bounds: Rc::new(RefCell::new(None)),
        }
    }
}

impl SwitchLab {
    /// Physical full switch travel in millimeters for the given keyboard (`3.0..=4.5`).
    pub fn max_travel_mm(kb: &KeyboardState) -> f32 {
        (kb.max_travel_um10 as f32 / 100.0).clamp(3.0, 4.5)
    }

    pub fn is_live(&self) -> bool {
        self.live_device_id.is_some()
    }

    pub fn is_simulating(&self) -> bool {
        self.sim_started.is_some()
    }

    pub fn bounds_handle(&self) -> Rc<RefCell<Option<Bounds<Pixels>>>> {
        self.bounds.clone()
    }

    pub fn snapshot(&self) -> SwitchLabSnapshot {
        SwitchLabSnapshot {
            depth_mm: self.depth_mm,
            prev_depth: self.prev_depth,
            active: self.active,
            triggered: self.triggered,
            extreme: self.extreme,
            done_hint: self.done_hint,
            live_listening: self.live_device_id.is_some(),
            live_sensor_attached: self.live_sensor_attached,
            live_hardware_seen: self.live_hardware_seen,
            live_pressed_hid: self.live_pressed_hid,
        }
    }

    /// Reset visual travel/trigger state without changing the active live hardware session.
    pub fn reset_reading(&mut self) {
        self.depth_mm = 0.0;
        self.active = false;
        self.triggered = false;
        self.extreme = 0.0;
        self.prev_depth = 0.0;
        self.done_hint = false;
        self.drag_origin = None;
        self.sim_started = None;
        self.live_pressed_hid = None;
    }

    /// Start or stop live key testing for `device_id`, returning any HID commands
    /// required to disable the previous device stream and/or enable the new one.
    pub fn set_live(
        &mut self,
        device_id: Option<String>,
        is_hardware_device: bool,
    ) -> Vec<DeviceCommand> {
        let mut cmds = Vec::new();
        let next_hw = device_id.is_some() && is_hardware_device;
        if self.live_device_id == device_id && self.live_is_hardware == next_hw {
            return cmds;
        }
        if let Some(prev_id) = self.live_device_id.take()
            && self.live_is_hardware
        {
            cmds.push(DeviceCommand::KbSetMagnetismReport {
                device_id: prev_id,
                enabled: false,
            });
        }
        self.live_is_hardware = next_hw;
        self.live_sensor_attached = false;
        self.live_hardware_seen = false;
        self.reset_reading();

        if let Some(next_id) = device_id {
            if next_hw {
                cmds.push(DeviceCommand::KbSetMagnetismReport {
                    device_id: next_id.clone(),
                    enabled: true,
                });
            }
            self.live_device_id = Some(next_id);
        }
        cmds
    }

    /// Stop live key testing if active and emit `[0x1B, 0]` for real hardware.
    pub fn stop_live(&mut self) -> Vec<DeviceCommand> {
        self.set_live(None, false)
    }

    /// Start the automated press-and-release demo curve (stops dragging, keeps live mode untouched).
    pub fn start_simulation(&mut self) {
        self.reset_reading();
        self.sim_started = Some(Instant::now());
    }

    /// Synchronize real-time hardware analog travel telemetry from the worker snapshot.
    /// Returns `true` if a new sample updated the lab state.
    pub fn sync_hardware_stream(
        &mut self,
        device_id: &str,
        sensor_attached: bool,
        sample: Option<&LiveTravelSample>,
        key_cfg: MagneticKeyConfig,
        max_travel_mm: f32,
    ) -> bool {
        if self.live_device_id.as_deref() != Some(device_id) || !self.live_is_hardware {
            return false;
        }
        self.live_sensor_attached = sensor_attached;
        let Some(sample) = sample else {
            return false;
        };
        if sample.device_id != device_id || sample.seq <= self.last_travel_seq {
            return false;
        }
        self.last_travel_seq = sample.seq;
        self.live_hardware_seen = true;
        self.sim_started = None;
        self.drag_origin = None;
        self.move_to(sample.depth_mm, key_cfg, max_travel_mm, false);
        true
    }

    /// Process a host `KeyDown` event while live testing is active.
    #[allow(clippy::too_many_arguments)]
    pub fn on_host_key_down(
        &mut self,
        key: &str,
        modifiers_empty: bool,
        hid: Option<u8>,
        is_held: bool,
        slot: Option<u8>,
        key_cfg: MagneticKeyConfig,
        max_travel_mm: f32,
    ) -> LiveKeyOutcome {
        if !self.is_live() {
            return LiveKeyOutcome::Ignored;
        }
        if key == "escape" && modifiers_empty {
            return LiveKeyOutcome::Stopped(self.stop_live());
        }
        let Some(hid) = hid else {
            return LiveKeyOutcome::Consumed { select_slot: None };
        };
        if is_held && self.live_pressed_hid == Some(hid) {
            return LiveKeyOutcome::Consumed { select_slot: None };
        }
        let Some(slot) = slot else {
            return LiveKeyOutcome::Consumed { select_slot: None };
        };

        self.live_pressed_hid = Some(hid);
        // When the hardware analog sensor stream is active, real 0x1B reports drive
        // continuous per-mm depth; never overwrite them with a binary 0/max jump.
        if !self.uses_hardware_analog() {
            self.sim_started = None;
            self.drag_origin = None;
            self.move_to(max_travel_mm, key_cfg, max_travel_mm, false);
        }
        LiveKeyOutcome::Consumed {
            select_slot: Some(slot),
        }
    }

    /// Process a host `KeyUp` event while live testing is active.
    pub fn on_host_key_up(
        &mut self,
        hid: Option<u8>,
        key_cfg: MagneticKeyConfig,
        max_travel_mm: f32,
    ) -> bool {
        if !self.is_live() {
            return false;
        }
        let Some(hid) = hid else {
            return false;
        };
        if self.live_pressed_hid != Some(hid) {
            return false;
        }
        self.live_pressed_hid = None;
        if !self.uses_hardware_analog() {
            self.move_to(0.0, key_cfg, max_travel_mm, true);
        }
        true
    }

    pub fn begin_drag(&mut self, y: f32) {
        self.sim_started = None;
        self.drag_origin = Some((y, self.depth_mm));
    }

    pub fn update_drag(&mut self, y: f32, key_cfg: MagneticKeyConfig, max_travel_mm: f32) -> bool {
        let Some((y0, start_d)) = self.drag_origin else {
            return false;
        };
        let h = self
            .bounds
            .borrow()
            .map(|b| f32::from(b.size.height).max(40.0))
            .unwrap_or(118.0);
        let dy = y - y0;
        let next_d = start_d + dy * (max_travel_mm * 1.3) / h;
        self.move_to(next_d, key_cfg, max_travel_mm, false);
        true
    }

    pub fn end_drag(&mut self, y: f32, key_cfg: MagneticKeyConfig, max_travel_mm: f32) -> bool {
        let Some((y0, _)) = self.drag_origin.take() else {
            return false;
        };
        if (y - y0).abs() < 3.0 {
            self.start_simulation();
        } else {
            self.move_to(0.0, key_cfg, max_travel_mm, true);
        }
        true
    }

    pub fn cancel_drag(&mut self, key_cfg: MagneticKeyConfig, max_travel_mm: f32) -> bool {
        if self.drag_origin.take().is_some() {
            self.move_to(0.0, key_cfg, max_travel_mm, true);
            true
        } else {
            false
        }
    }

    pub fn tick_simulation(&mut self, key_cfg: MagneticKeyConfig, max_travel_mm: f32) -> bool {
        let Some(started) = self.sim_started else {
            return false;
        };
        let max_mm = max_travel_mm.clamp(3.0, 4.5);
        let elapsed_ms = started.elapsed().as_millis() as f32;
        let bot = (key_cfg.bottom_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let rt_up = (key_cfg.rt_release_um10 as f32 / 100.0).clamp(0.05, max_mm);
        let release_depth = (max_mm - rt_up - 0.08).min(max_mm - bot - 0.05).max(0.0);

        let frames: &[(f32, f32)] = if key_cfg.rapid_trigger {
            &[
                (0.0, 0.0),
                (850.0, max_mm),
                (1250.0, max_mm),
                (1720.0, release_depth),
                (2300.0, release_depth),
                (2750.0, max_mm),
                (3100.0, max_mm),
                (3900.0, 0.0),
            ]
        } else {
            &[
                (0.0, 0.0),
                (1100.0, max_mm),
                (1750.0, max_mm),
                (2850.0, 0.0),
            ]
        };

        if let Some(idx) = frames.iter().position(|(t, _)| *t > elapsed_ms) {
            if idx == 0 {
                self.move_to(0.0, key_cfg, max_mm, false);
            } else {
                let (t0, d0) = frames[idx - 1];
                let (t1, d1) = frames[idx];
                let frac = ((elapsed_ms - t0) / (t1 - t0).max(1.0)).clamp(0.0, 1.0);
                self.move_to(d0 + (d1 - d0) * frac, key_cfg, max_mm, false);
            }
            true
        } else {
            self.sim_started = None;
            self.move_to(0.0, key_cfg, max_mm, true);
            false
        }
    }

    fn uses_hardware_analog(&self) -> bool {
        self.live_is_hardware && (self.live_sensor_attached || self.live_hardware_seen)
    }

    /// Advance the Actuation / Rapid Trigger state machine to `raw_depth` (`0.0..=max_travel_mm`).
    fn move_to(&mut self, raw_depth: f32, k: MagneticKeyConfig, max_travel_mm: f32, done: bool) {
        let max_mm = max_travel_mm.clamp(3.0, 4.5);
        let x = (raw_depth.clamp(0.0, max_mm) * 100.0).round() / 100.0;
        let act = (k.actuation_um10 as f32 / 100.0).clamp(0.1, max_mm);
        let top = (k.top_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let bot = (k.bottom_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let rt_up = (k.rt_release_um10 as f32 / 100.0).clamp(0.01, max_mm);
        let rt_down = (k.rt_press_um10 as f32 / 100.0).clamp(0.01, max_mm);

        let t = if x <= top {
            0.0
        } else if x >= max_mm - bot {
            max_mm
        } else {
            x
        };

        if !k.rapid_trigger {
            self.active = t >= act;
            self.triggered = self.active;
            self.extreme = t;
        } else if t <= 0.0001 {
            self.active = false;
            self.triggered = false;
            self.extreme = 0.0;
        } else if !self.triggered {
            if t >= act {
                self.active = true;
                self.triggered = true;
                self.extreme = t;
            }
        } else if self.active {
            self.extreme = self.extreme.max(t);
            if self.extreme - t >= rt_up - 0.0001 {
                self.active = false;
                self.extreme = t;
            }
        } else {
            self.extreme = self.extreme.min(t);
            if t - self.extreme >= rt_down - 0.0001 {
                self.active = true;
                self.extreme = t;
            }
        }

        self.prev_depth = self.depth_mm;
        self.depth_mm = x;
        self.done_hint = done;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_key(actuation_um10: u16, rapid_trigger: bool) -> MagneticKeyConfig {
        MagneticKeyConfig {
            actuation_um10,
            rapid_trigger,
            rt_press_um10: 20,
            rt_release_um10: 20,
            bottom_deadzone_um10: 10,
            top_deadzone_um10: 10,
            ..MagneticKeyConfig::default()
        }
    }

    #[test]
    fn live_lifecycle_emits_exact_enable_disable_and_device_switch_commands() {
        let mut lab = SwitchLab::default();

        // Enable on hardware device A -> emits enable(A)
        let cmds = lab.set_live(Some("kb-a".into()), true);
        assert_eq!(cmds.len(), 1);
        assert!(matches!(
            &cmds[0],
            DeviceCommand::KbSetMagnetismReport {
                device_id,
                enabled: true
            } if device_id == "kb-a"
        ));
        assert!(lab.is_live());

        // Idempotent repeat -> emits nothing
        assert!(lab.set_live(Some("kb-a".into()), true).is_empty());

        // Switch directly to hardware device B -> disables A then enables B
        let cmds = lab.set_live(Some("kb-b".into()), true);
        assert_eq!(cmds.len(), 2);
        assert!(matches!(
            &cmds[0],
            DeviceCommand::KbSetMagnetismReport {
                device_id,
                enabled: false
            } if device_id == "kb-a"
        ));
        assert!(matches!(
            &cmds[1],
            DeviceCommand::KbSetMagnetismReport {
                device_id,
                enabled: true
            } if device_id == "kb-b"
        ));

        // Escape stops live mode and emits disable(B)
        let outcome = lab.on_host_key_down(
            "escape",
            true,
            Some(41),
            false,
            Some(0),
            sample_key(200, false),
            3.4,
        );
        match outcome {
            LiveKeyOutcome::Stopped(stop_cmds) => {
                assert_eq!(stop_cmds.len(), 1);
                assert!(matches!(
                    &stop_cmds[0],
                    DeviceCommand::KbSetMagnetismReport {
                        device_id,
                        enabled: false
                    } if device_id == "kb-b"
                ));
            }
            other => panic!("expected Stopped, got {other:?}"),
        }
        assert!(!lab.is_live());
        // Subsequent stop is a no-op
        assert!(lab.stop_live().is_empty());
    }

    #[test]
    fn hardware_analog_stream_tracks_continuous_mm_without_binary_key_snap() {
        let mut lab = SwitchLab::default();
        let cfg = sample_key(150, true); // 1.50 mm actuation, 0.20 mm RT
        let _ = lab.set_live(Some("kb-1".into()), true);

        // Press slowly below actuation point: 0.42 mm -> not active yet
        let s1 = LiveTravelSample {
            device_id: "kb-1".into(),
            depth_mm: 0.42,
            seq: 1,
        };
        assert!(lab.sync_hardware_stream("kb-1", true, Some(&s1), cfg, 3.4));
        let snap = lab.snapshot();
        assert!((snap.depth_mm - 0.42).abs() < 1e-4);
        assert!(!snap.active);
        assert!(snap.live_sensor_attached);

        // Cross actuation point at 1.65 mm -> active!
        let s2 = LiveTravelSample {
            device_id: "kb-1".into(),
            depth_mm: 1.65,
            seq: 2,
        };
        assert!(lab.sync_hardware_stream("kb-1", true, Some(&s2), cfg, 3.4));
        assert!(lab.snapshot().active);
        assert!((lab.snapshot().depth_mm - 1.65).abs() < 1e-4);

        // Host KeyDown arrives for slot 17 ('W'): selects slot 17 WITHOUT snapping depth to 3.4 mm!
        let outcome = lab.on_host_key_down("w", true, Some(26), false, Some(17), cfg, 3.4);
        assert!(matches!(
            outcome,
            LiveKeyOutcome::Consumed {
                select_slot: Some(17)
            }
        ));
        assert!((lab.snapshot().depth_mm - 1.65).abs() < 1e-4);

        // Lift 0.25 mm (to 1.40 mm) -> Rapid Trigger releases even while still below 1.50 mm
        let s3 = LiveTravelSample {
            device_id: "kb-1".into(),
            depth_mm: 1.40,
            seq: 3,
        };
        assert!(lab.sync_hardware_stream("kb-1", true, Some(&s3), cfg, 3.4));
        assert!(!lab.snapshot().active);
        assert!(lab.snapshot().triggered);

        // Host KeyUp must NOT snap depth to 0.0 mm while analog stream is live
        assert!(lab.on_host_key_up(Some(26), cfg, 3.4));
        assert!((lab.snapshot().depth_mm - 1.40).abs() < 1e-4);

        // Hardware sample returns to 0.0 mm -> full reset of trigger state
        let s4 = LiveTravelSample {
            device_id: "kb-1".into(),
            depth_mm: 0.0,
            seq: 4,
        };
        assert!(lab.sync_hardware_stream("kb-1", true, Some(&s4), cfg, 3.4));
        assert!(!lab.snapshot().active);
        assert!(!lab.snapshot().triggered);
        assert_eq!(lab.snapshot().depth_mm, 0.0);
    }

    #[test]
    fn demo_mode_fallback_reacts_to_host_keys_without_emitting_hid_commands() {
        let mut lab = SwitchLab::default();
        let cfg = sample_key(200, false);

        // Demo device -> no HID commands emitted
        assert!(lab.set_live(Some("demo-kb".into()), false).is_empty());
        let down = lab.on_host_key_down("a", true, Some(4), false, Some(30), cfg, 4.0);
        assert!(matches!(
            down,
            LiveKeyOutcome::Consumed {
                select_slot: Some(30)
            }
        ));
        assert!((lab.snapshot().depth_mm - 4.0).abs() < 1e-4);
        assert!(lab.snapshot().active);

        assert!(lab.on_host_key_up(Some(4), cfg, 4.0));
        assert_eq!(lab.snapshot().depth_mm, 0.0);
        assert!(!lab.snapshot().active);
    }
}
