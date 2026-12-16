//! Background HID polling and command-execution worker.
//!
//! Keeps all blocking USB/HID I/O off the GPUI UI thread so the interface stays
//! fluid while continuously reading battery, charging state, and hardware DPI
//! button events.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidApi;

use crate::device::{ButtonSlot, DeviceCommand, DeviceState};
use crate::drivers::{BlockedDevice, HardwareEvent, MouseDriver, discover_all_devices};

#[derive(Clone, Debug)]
pub enum HidEvent {
    DevicesUpdated {
        devices: Vec<DeviceState>,
        blocked: Vec<BlockedDevice>,
        scanning: bool,
    },
    DpiChanged {
        device_name: String,
        stage_index: usize,
        dpi: u32,
        from_mouse_button: bool,
    },
    StatusNotice {
        text: String,
        is_error: bool,
    },
}

pub struct HidWorker {
    cmd_tx: Sender<DeviceCommand>,
    evt_rx: Receiver<HidEvent>,
}

impl HidWorker {
    pub fn start() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();

        thread::Builder::new()
            .name("atk-hid-worker".into())
            .spawn(move || run_worker(cmd_rx, evt_tx))
            .expect("failed to spawn HID worker thread");

        Self { cmd_tx, evt_rx }
    }

    pub fn send(&self, cmd: DeviceCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn drain_events(&self) -> Vec<HidEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.evt_rx.try_recv() {
            out.push(ev);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum CoalesceKey {
    ActiveDpiStage(String),
    StageDpi(String, usize),
    StageColor(String, usize),
    PollingRate(String),
    MotionSync(String),
    RippleControl(String),
    AngleSnapping(String),
    DebounceMs(String),
    Lod(String),
    Sleep(String),
    SensorMode(String),
    LongRange(String),
    DpiLed(String),
    ButtonBinding(String, ButtonSlot),
}

fn coalesce_key(cmd: &DeviceCommand) -> Option<CoalesceKey> {
    match cmd {
        DeviceCommand::SetActiveDpiStage { device_id, .. } => {
            Some(CoalesceKey::ActiveDpiStage(device_id.clone()))
        }
        DeviceCommand::SetStageDpi {
            device_id,
            stage_index,
            ..
        } => Some(CoalesceKey::StageDpi(device_id.clone(), *stage_index)),
        DeviceCommand::SetStageColor {
            device_id,
            stage_index,
            ..
        } => Some(CoalesceKey::StageColor(device_id.clone(), *stage_index)),
        DeviceCommand::SetPollingRate { device_id, .. } => {
            Some(CoalesceKey::PollingRate(device_id.clone()))
        }
        DeviceCommand::SetMotionSync { device_id, .. } => {
            Some(CoalesceKey::MotionSync(device_id.clone()))
        }
        DeviceCommand::SetRippleControl { device_id, .. } => {
            Some(CoalesceKey::RippleControl(device_id.clone()))
        }
        DeviceCommand::SetAngleSnapping { device_id, .. } => {
            Some(CoalesceKey::AngleSnapping(device_id.clone()))
        }
        DeviceCommand::SetDebounceMs { device_id, .. } => {
            Some(CoalesceKey::DebounceMs(device_id.clone()))
        }
        DeviceCommand::SetLod { device_id, .. } => Some(CoalesceKey::Lod(device_id.clone())),
        DeviceCommand::SetSleep { device_id, .. } => Some(CoalesceKey::Sleep(device_id.clone())),
        DeviceCommand::SetSensorMode { device_id, .. } => {
            Some(CoalesceKey::SensorMode(device_id.clone()))
        }
        DeviceCommand::SetLongRange { device_id, .. } => {
            Some(CoalesceKey::LongRange(device_id.clone()))
        }
        DeviceCommand::SetDpiLed { device_id, .. } => Some(CoalesceKey::DpiLed(device_id.clone())),
        DeviceCommand::SetButtonBinding {
            device_id, slot, ..
        } => Some(CoalesceKey::ButtonBinding(device_id.clone(), *slot)),
        DeviceCommand::SetProfile { .. }
        | DeviceCommand::RefreshDevice { .. }
        | DeviceCommand::RescanAll => None,
    }
}

/// Collapse queued HID writes so rapid clicks on the same setting only transmit
/// the latest target value, while keeping profile switches and scans as barriers.
fn coalesce_commands(raw: Vec<DeviceCommand>) -> Vec<DeviceCommand> {
    let mut out: Vec<DeviceCommand> = Vec::with_capacity(raw.len());
    let mut latest_slot: HashMap<CoalesceKey, usize> = HashMap::new();

    for cmd in raw {
        if let Some(key) = coalesce_key(&cmd) {
            if let Some(&idx) = latest_slot.get(&key) {
                out[idx] = cmd;
            } else {
                let idx = out.len();
                out.push(cmd);
                latest_slot.insert(key, idx);
            }
        } else {
            // Collapse consecutive identical barriers (e.g. rapid profile clicks
            // or duplicate Rescan/Refresh), and start a fresh coalescing epoch
            // after each barrier so pre-profile and post-profile edits never mix.
            let replaced = match (out.last_mut(), &cmd) {
                (
                    Some(DeviceCommand::SetProfile { device_id: a, .. }),
                    DeviceCommand::SetProfile { device_id: b, .. },
                ) if a == b => true,
                (
                    Some(DeviceCommand::RefreshDevice { device_id: a }),
                    DeviceCommand::RefreshDevice { device_id: b },
                ) if a == b => true,
                (Some(DeviceCommand::RescanAll), DeviceCommand::RescanAll) => true,
                _ => false,
            };
            if replaced {
                if let Some(last) = out.last_mut() {
                    *last = cmd;
                }
            } else {
                out.push(cmd);
            }
            latest_slot.clear();
        }
    }
    out
}

fn emit_snapshot(
    drivers: &[Box<dyn MouseDriver>],
    blocked: &[BlockedDevice],
    evt_tx: &Sender<HidEvent>,
    scanning: bool,
) {
    let devices = drivers.iter().map(|d| d.state().clone()).collect();
    let _ = evt_tx.send(HidEvent::DevicesUpdated {
        devices,
        blocked: blocked.to_vec(),
        scanning,
    });
}

fn run_worker(cmd_rx: Receiver<DeviceCommand>, evt_tx: Sender<HidEvent>) {
    let mut api = match HidApi::new() {
        Ok(api) => api,
        Err(err) => {
            let _ = evt_tx.send(HidEvent::StatusNotice {
                text: format!("HID initialization failed: {err}"),
                is_error: true,
            });
            let _ = evt_tx.send(HidEvent::DevicesUpdated {
                devices: Vec::new(),
                blocked: Vec::new(),
                scanning: false,
            });
            return;
        }
    };

    let _ = evt_tx.send(HidEvent::DevicesUpdated {
        devices: Vec::new(),
        blocked: Vec::new(),
        scanning: true,
    });

    let initial = discover_all_devices(&api);
    let mut drivers = initial.drivers;
    let mut blocked = initial.blocked;
    emit_snapshot(&drivers, &blocked, &evt_tx, false);

    let mut last_battery_poll = Instant::now();
    let mut last_rescan = Instant::now();

    loop {
        let mut needs_rescan = false;
        let mut snapshot_dirty = false;

        // 1. Drain & coalesce UI commands so rapid inputs only write final state.
        let mut raw_cmds = Vec::new();
        while let Ok(cmd) = cmd_rx.try_recv() {
            raw_cmds.push(cmd);
        }
        for cmd in coalesce_commands(raw_cmds) {
            match cmd {
                DeviceCommand::RescanAll => {
                    needs_rescan = true;
                }
                DeviceCommand::RefreshDevice { device_id } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        match drv.refresh_full() {
                            Ok(()) => {
                                snapshot_dirty = true;
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("Synced {}", drv.state().name),
                                    is_error: false,
                                });
                            }
                            Err(e) => {
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("Refresh failed: {e}"),
                                    is_error: true,
                                });
                                needs_rescan = true;
                            }
                        }
                    }
                }
                DeviceCommand::SetActiveDpiStage {
                    device_id,
                    stage_index,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        match drv.set_active_dpi_stage(stage_index) {
                            Ok(dpi) => {
                                snapshot_dirty = true;
                                let _ = evt_tx.send(HidEvent::DpiChanged {
                                    device_name: drv.state().name.clone(),
                                    stage_index,
                                    dpi,
                                    from_mouse_button: false,
                                });
                            }
                            Err(e) => {
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("DPI stage update failed: {e}"),
                                    is_error: true,
                                });
                            }
                        }
                    }
                }
                DeviceCommand::SetStageDpi {
                    device_id,
                    stage_index,
                    dpi,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        match drv.set_stage_dpi(stage_index, dpi) {
                            Ok(applied) => {
                                snapshot_dirty = true;
                                let _ = evt_tx.send(HidEvent::DpiChanged {
                                    device_name: drv.state().name.clone(),
                                    stage_index,
                                    dpi: applied,
                                    from_mouse_button: false,
                                });
                            }
                            Err(e) => {
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("DPI write failed: {e}"),
                                    is_error: true,
                                });
                            }
                        }
                    }
                }
                DeviceCommand::SetStageColor {
                    device_id,
                    stage_index,
                    color,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_stage_color(stage_index, color) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("DPI color update failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetPollingRate { device_id, hz } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        match drv.set_polling_rate(hz) {
                            Ok(()) => {
                                snapshot_dirty = true;
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("Polling rate set to {hz} Hz"),
                                    is_error: false,
                                });
                            }
                            Err(e) => {
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("Polling rate update failed: {e}"),
                                    is_error: true,
                                });
                            }
                        }
                    }
                }
                DeviceCommand::SetProfile { device_id, profile } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        match drv.set_profile(profile) {
                            Ok(()) => {
                                snapshot_dirty = true;
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("Switched to Profile {}", profile + 1),
                                    is_error: false,
                                });
                            }
                            Err(e) => {
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("Profile switch failed: {e}"),
                                    is_error: true,
                                });
                            }
                        }
                    }
                }
                DeviceCommand::SetMotionSync { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_motion_sync(enabled) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Motion Sync failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetRippleControl { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_ripple_control(enabled) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Ripple Control failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetAngleSnapping { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_angle_snapping(enabled) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Angle Snapping failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetDebounceMs { device_id, ms } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_debounce_ms(ms) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Debounce update failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetLod { device_id, level } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_lod(level) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("LOD update failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetSleep {
                    device_id,
                    enabled,
                    secs,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_sleep(enabled, secs) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Sleep setting failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetSensorMode { device_id, mode } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_sensor_mode(mode) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Sensor sampling rate failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetLongRange { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_long_range(enabled) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Ultra Long Range update failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetDpiLed {
                    device_id,
                    enabled,
                    mode,
                    brightness,
                    speed,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_dpi_led(enabled, mode, brightness, speed) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("DPI LED update failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetButtonBinding {
                    device_id,
                    slot,
                    binding,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_button_binding(slot, binding) {
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Button remap failed: {e}"),
                                is_error: true,
                            });
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
            }
        }

        // 2. Listen for unsolicited hardware reports (physical DPI / polling / profile buttons).
        for drv in &mut drivers {
            for ev in drv.poll_events(25) {
                snapshot_dirty = true;
                match ev {
                    HardwareEvent::DpiChanged {
                        device_name,
                        stage_index,
                        dpi,
                    } => {
                        let _ = evt_tx.send(HidEvent::DpiChanged {
                            device_name,
                            stage_index,
                            dpi,
                            from_mouse_button: true,
                        });
                    }
                    HardwareEvent::PollingRateChanged { hz } => {
                        let _ = evt_tx.send(HidEvent::StatusNotice {
                            text: format!("Polling rate changed on mouse: {hz} Hz"),
                            is_error: false,
                        });
                    }
                    HardwareEvent::ProfileChanged { profile } => {
                        let _ = evt_tx.send(HidEvent::StatusNotice {
                            text: format!("Profile switched on mouse: Profile {}", profile + 1),
                            is_error: false,
                        });
                    }
                }
            }
        }

        // 3. Periodic battery & online status poll (every 1.5s if a mouse is sleeping so wake is instant, else every 4s).
        let any_sleeping = drivers.iter().any(|d| !d.state().online);
        let poll_interval = if any_sleeping {
            Duration::from_millis(1500)
        } else {
            Duration::from_secs(4)
        };
        if !drivers.is_empty() && last_battery_poll.elapsed() >= poll_interval {
            last_battery_poll = Instant::now();
            for drv in &mut drivers {
                match drv.poll_status() {
                    Ok(()) => snapshot_dirty = true,
                    Err(_) => {
                        needs_rescan = true;
                    }
                }
            }
        }

        // 4. Periodic hot-plug / permission rescan when no devices are opened yet (every 4 seconds).
        if drivers.is_empty() && last_rescan.elapsed() >= Duration::from_secs(4) {
            needs_rescan = true;
        }

        if needs_rescan {
            last_rescan = Instant::now();
            last_battery_poll = Instant::now();
            emit_snapshot(&drivers, &blocked, &evt_tx, true);
            // Drop old handles before refreshing HID device enumeration.
            drivers.clear();
            blocked.clear();
            if api.refresh_devices().is_ok() {
                let res = discover_all_devices(&api);
                drivers = res.drivers;
                blocked = res.blocked;
            }
            emit_snapshot(&drivers, &blocked, &evt_tx, false);
        } else if snapshot_dirty {
            emit_snapshot(&drivers, &blocked, &evt_tx, false);
        }

        thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::ButtonBinding;

    #[test]
    fn coalesces_rapid_same_setting_writes_to_latest() {
        let cmds = vec![
            DeviceCommand::SetStageDpi {
                device_id: "m1".into(),
                stage_index: 1,
                dpi: 850,
            },
            DeviceCommand::SetStageDpi {
                device_id: "m1".into(),
                stage_index: 1,
                dpi: 900,
            },
            DeviceCommand::SetPollingRate {
                device_id: "m1".into(),
                hz: 2000,
            },
            DeviceCommand::SetStageDpi {
                device_id: "m1".into(),
                stage_index: 1,
                dpi: 1200,
            },
            DeviceCommand::SetPollingRate {
                device_id: "m1".into(),
                hz: 4000,
            },
            DeviceCommand::SetStageDpi {
                device_id: "m1".into(),
                stage_index: 2,
                dpi: 1600,
            },
        ];

        let out = coalesce_commands(cmds);
        assert_eq!(out.len(), 3);
        assert!(matches!(
            &out[0],
            DeviceCommand::SetStageDpi {
                stage_index: 1,
                dpi: 1200,
                ..
            }
        ));
        assert!(matches!(
            &out[1],
            DeviceCommand::SetPollingRate { hz: 4000, .. }
        ));
        assert!(matches!(
            &out[2],
            DeviceCommand::SetStageDpi {
                stage_index: 2,
                dpi: 1600,
                ..
            }
        ));
    }

    #[test]
    fn preserves_profile_barrier_and_collapses_consecutive_profiles() {
        let cmds = vec![
            DeviceCommand::SetStageDpi {
                device_id: "m1".into(),
                stage_index: 0,
                dpi: 400,
            },
            DeviceCommand::SetProfile {
                device_id: "m1".into(),
                profile: 1,
            },
            DeviceCommand::SetProfile {
                device_id: "m1".into(),
                profile: 2,
            },
            DeviceCommand::SetStageDpi {
                device_id: "m1".into(),
                stage_index: 0,
                dpi: 1600,
            },
            DeviceCommand::SetButtonBinding {
                device_id: "m1".into(),
                slot: ButtonSlot::Forward,
                binding: ButtonBinding::DpiCycle,
            },
            DeviceCommand::SetButtonBinding {
                device_id: "m1".into(),
                slot: ButtonSlot::Forward,
                binding: ButtonBinding::Mute,
            },
        ];

        let out = coalesce_commands(cmds);
        assert_eq!(out.len(), 4);
        assert!(matches!(&out[0], DeviceCommand::SetStageDpi { dpi: 400, .. }));
        assert!(matches!(&out[1], DeviceCommand::SetProfile { profile: 2, .. }));
        assert!(matches!(&out[2], DeviceCommand::SetStageDpi { dpi: 1600, .. }));
        assert!(matches!(
            &out[3],
            DeviceCommand::SetButtonBinding {
                slot: ButtonSlot::Forward,
                binding: ButtonBinding::Mute,
                ..
            }
        ));
    }
}
