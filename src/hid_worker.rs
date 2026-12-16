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
use crate::drivers::{
    BlockedDevice, HardwareEvent, MouseDriver, discover_all_devices,
    supported_hid_topology_signature,
};
use crate::hotplug::HidHotplugWatcher;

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
    KbGlobalActuation(String),
    KbGlobalRapidTrigger(String),
    KbGlobalDeadzone(String),
    KbKeyMagnetism(String, u8),
    KbSocdPair(String, u8, u8),
    KbRgb(String),
    KbPerKeyRgb(String),
    KbRkSleep(String),
    KbOptions(String),
    KbKeyBinding(String, u8),
    KbFnKeyBinding(String, u8),
    KbMagPreset(String),
    KbSleepTime(String),
    KbSideRgb(String),
    KbAdvancedKey(String, u8),
    KbMacro(String, u8),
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
        DeviceCommand::KbSetGlobalActuation { device_id, .. } => {
            Some(CoalesceKey::KbGlobalActuation(device_id.clone()))
        }
        DeviceCommand::KbSetGlobalRapidTrigger { device_id, .. } => {
            Some(CoalesceKey::KbGlobalRapidTrigger(device_id.clone()))
        }
        DeviceCommand::KbSetGlobalDeadzone { device_id, .. } => {
            Some(CoalesceKey::KbGlobalDeadzone(device_id.clone()))
        }
        DeviceCommand::KbSetKeyMagnetism {
            device_id,
            matrix_index,
            ..
        } => Some(CoalesceKey::KbKeyMagnetism(
            device_id.clone(),
            *matrix_index,
        )),
        DeviceCommand::KbSetSocdPair {
            device_id,
            key_a,
            key_b,
            ..
        } => Some(CoalesceKey::KbSocdPair(
            device_id.clone(),
            (*key_a).min(*key_b),
            (*key_a).max(*key_b),
        )),
        DeviceCommand::KbSetRgb { device_id, .. } => Some(CoalesceKey::KbRgb(device_id.clone())),
        DeviceCommand::KbSetPerKeyRgb { device_id, .. } => {
            Some(CoalesceKey::KbPerKeyRgb(device_id.clone()))
        }
        DeviceCommand::KbSetRkSleep { device_id, .. } => {
            Some(CoalesceKey::KbRkSleep(device_id.clone()))
        }
        DeviceCommand::KbSetOptions { device_id, .. } => {
            Some(CoalesceKey::KbOptions(device_id.clone()))
        }
        DeviceCommand::KbSetKeyBinding {
            device_id,
            matrix_index,
            ..
        } => Some(CoalesceKey::KbKeyBinding(device_id.clone(), *matrix_index)),
        DeviceCommand::KbSetFnKeyBinding {
            device_id,
            matrix_index,
            ..
        } => Some(CoalesceKey::KbFnKeyBinding(device_id.clone(), *matrix_index)),
        DeviceCommand::KbSetMagPreset { device_id, .. } => {
            Some(CoalesceKey::KbMagPreset(device_id.clone()))
        }
        DeviceCommand::KbSetSleepTime { device_id, .. } => {
            Some(CoalesceKey::KbSleepTime(device_id.clone()))
        }
        DeviceCommand::KbSetSideRgb { device_id, .. } => {
            Some(CoalesceKey::KbSideRgb(device_id.clone()))
        }
        DeviceCommand::KbSetDks {
            device_id,
            matrix_index,
            ..
        }
        | DeviceCommand::KbSetModTap {
            device_id,
            matrix_index,
            ..
        }
        | DeviceCommand::KbSetToggleKey {
            device_id,
            matrix_index,
            ..
        }
        | DeviceCommand::KbClearAdvancedKey {
            device_id,
            matrix_index,
        } => Some(CoalesceKey::KbAdvancedKey(device_id.clone(), *matrix_index)),
        DeviceCommand::KbWriteMacro {
            device_id,
            macro_slot,
            ..
        } => Some(CoalesceKey::KbMacro(device_id.clone(), *macro_slot)),
        DeviceCommand::KbFactoryReset { .. }
        | DeviceCommand::KbCalibrateStart { .. }
        | DeviceCommand::SetProfile { .. }
        | DeviceCommand::RefreshDevice { .. }
        | DeviceCommand::SyncDeviceOnOpen { .. }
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
                (
                    Some(DeviceCommand::SyncDeviceOnOpen { device_id: a }),
                    DeviceCommand::SyncDeviceOnOpen { device_id: b },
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

    let hotplug = HidHotplugWatcher::start();
    let mut last_topology = supported_hid_topology_signature(&api);
    let initial = discover_all_devices(&api);
    let mut drivers = initial.drivers;
    let mut blocked = initial.blocked;
    emit_snapshot(&drivers, &blocked, &evt_tx, false);

    let mut last_battery_poll = Instant::now();
    let mut last_topology_check = Instant::now();
    let mut last_rescan = Instant::now();

    loop {
        let mut needs_rescan = false;
        let mut manual_rescan = false;
        let mut snapshot_dirty = false;
        let mut pending_write_error: Option<String> = None;

        // 1. Drain & coalesce UI commands so rapid inputs only write final state.
        let mut raw_cmds = Vec::new();
        while let Ok(cmd) = cmd_rx.try_recv() {
            raw_cmds.push(cmd);
        }
        for cmd in coalesce_commands(raw_cmds) {
            match cmd {
                DeviceCommand::RescanAll => {
                    manual_rescan = true;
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
                                pending_write_error = Some(format!("Refresh failed: {e}"));
                                needs_rescan = true;
                            }
                        }
                    }
                }
                DeviceCommand::SyncDeviceOnOpen { device_id } => {
                    // Check if USB topology changed right before opening; if so, full rescan.
                    if api.refresh_devices().is_ok() {
                        let sig = supported_hid_topology_signature(&api);
                        if sig != last_topology {
                            last_topology = sig;
                            needs_rescan = true;
                            continue;
                        }
                    }
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        // Skip write-only protocols (e.g. Royal Kludge RK84) on passive open
                        // so opening the card never sends unsolicited LED writes.
                        if drv.state().protocol == "Royal Kludge HID" {
                            continue;
                        }
                        match drv.refresh_full() {
                            Ok(()) => {
                                snapshot_dirty = true;
                                last_battery_poll = Instant::now();
                            }
                            Err(_) => {
                                needs_rescan = true;
                            }
                        }
                    } else {
                        needs_rescan = true;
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
                                pending_write_error = Some(format!("DPI stage update failed: {e}"));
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
                                pending_write_error = Some(format!("DPI write failed: {e}"));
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
                            pending_write_error = Some(format!("DPI color update failed: {e}"));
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
                                pending_write_error =
                                    Some(format!("Polling rate update failed: {e}"));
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
                                pending_write_error = Some(format!("Profile switch failed: {e}"));
                            }
                        }
                    }
                }
                DeviceCommand::SetMotionSync { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_motion_sync(enabled) {
                            pending_write_error = Some(format!("Motion Sync failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetRippleControl { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_ripple_control(enabled) {
                            pending_write_error = Some(format!("Ripple Control failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetAngleSnapping { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_angle_snapping(enabled) {
                            pending_write_error = Some(format!("Angle Snapping failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetDebounceMs { device_id, ms } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_debounce_ms(ms) {
                            pending_write_error = Some(format!("Debounce update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetLod { device_id, level } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_lod(level) {
                            pending_write_error = Some(format!("LOD update failed: {e}"));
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
                            pending_write_error = Some(format!("Sleep setting failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetSensorMode { device_id, mode } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_sensor_mode(mode) {
                            pending_write_error =
                                Some(format!("Sensor sampling rate failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::SetLongRange { device_id, enabled } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.set_long_range(enabled) {
                            pending_write_error =
                                Some(format!("Ultra Long Range update failed: {e}"));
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
                            pending_write_error = Some(format!("DPI LED update failed: {e}"));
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
                            pending_write_error = Some(format!("Button remap failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetGlobalActuation {
                    device_id,
                    actuation_um10,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_global_actuation(actuation_um10) {
                            pending_write_error = Some(format!("Actuation update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetGlobalRapidTrigger {
                    device_id,
                    enabled,
                    press_um10,
                    release_um10,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) =
                            drv.kb_set_global_rapid_trigger(enabled, press_um10, release_um10)
                        {
                            pending_write_error =
                                Some(format!("Rapid Trigger update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetGlobalDeadzone {
                    device_id,
                    bottom_um10,
                    top_um10,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_global_deadzone(bottom_um10, top_um10) {
                            pending_write_error = Some(format!("Deadzone update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetKeyMagnetism {
                    device_id,
                    matrix_index,
                    config,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_key_magnetism(matrix_index, config) {
                            pending_write_error = Some(format!("Key magnetic update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetSocdPair {
                    device_id,
                    key_a,
                    key_b,
                    enabled,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_socd_pair(key_a, key_b, enabled) {
                            pending_write_error = Some(format!("SOCD update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetRgb { device_id, rgb } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_rgb(rgb) {
                            pending_write_error = Some(format!("RGB update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetPerKeyRgb { device_id, colors } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_per_key_rgb(colors) {
                            pending_write_error = Some(format!("Per-key LED update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetRkSleep {
                    device_id,
                    sleep_code,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_rk_sleep(sleep_code) {
                            pending_write_error = Some(format!("Sleep timer update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetOptions {
                    device_id,
                    win_lock,
                    mac_mode,
                    wasd_swap,
                    anti_mistouch,
                    rt_stabilizer,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_options(
                            win_lock,
                            mac_mode,
                            wasd_swap,
                            anti_mistouch,
                            rt_stabilizer,
                        ) {
                            pending_write_error =
                                Some(format!("Keyboard options update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetKeyBinding {
                    device_id,
                    matrix_index,
                    entry,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_key_binding(matrix_index, entry) {
                            pending_write_error = Some(format!("Key remap failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetFnKeyBinding {
                    device_id,
                    matrix_index,
                    entry,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_fn_key_binding(matrix_index, entry) {
                            pending_write_error = Some(format!("Fn key remap failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetMagPreset { device_id, preset } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_mag_preset(preset) {
                            pending_write_error = Some(format!("Magnetic mode update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetSleepTime { device_id, sleep } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_sleep_time(sleep) {
                            pending_write_error = Some(format!("Sleep timer update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetSideRgb { device_id, rgb } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_side_rgb(rgb) {
                            pending_write_error = Some(format!("Side RGB update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetDks {
                    device_id,
                    matrix_index,
                    config,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_dks(matrix_index, config) {
                            pending_write_error = Some(format!("DKS update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetModTap {
                    device_id,
                    matrix_index,
                    config,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_mod_tap(matrix_index, config) {
                            pending_write_error = Some(format!("Mod-Tap update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbSetToggleKey {
                    device_id,
                    matrix_index,
                    hold_mode,
                    entry,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_set_toggle_key(matrix_index, hold_mode, entry) {
                            pending_write_error = Some(format!("Toggle key update failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbClearAdvancedKey {
                    device_id,
                    matrix_index,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_clear_advanced_key(matrix_index) {
                            pending_write_error = Some(format!("Clear key mode failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbWriteMacro {
                    device_id,
                    macro_slot,
                    macro_data,
                } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_write_macro(macro_slot, macro_data) {
                            pending_write_error = Some(format!("Macro write failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                        }
                    }
                }
                DeviceCommand::KbFactoryReset { device_id } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_factory_reset() {
                            pending_write_error = Some(format!("Factory reset failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: "Factory reset complete".into(),
                                is_error: false,
                            });
                        }
                    }
                }
                DeviceCommand::KbCalibrateStart { device_id } => {
                    if let Some(drv) = drivers.iter_mut().find(|d| d.id() == device_id) {
                        if let Err(e) = drv.kb_calibrate_start() {
                            pending_write_error = Some(format!("Calibration failed: {e}"));
                        } else {
                            snapshot_dirty = true;
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: "Calibration complete".into(),
                                is_error: false,
                            });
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

        // 3. Periodic battery & online status poll (every 2s if a device is sleeping so wake is quick, else every 6s).
        let any_sleeping = drivers.iter().any(|d| !d.state().online);
        let poll_interval = if any_sleeping {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(6)
        };
        if !drivers.is_empty() && !needs_rescan && last_battery_poll.elapsed() >= poll_interval {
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

        // 4. Native OS USB/HID hot-plug detection (IOKit on macOS, CM_Register_Notification on Windows).
        // Zero periodic scanning when event-driven; falls back to 800 ms polling on unsupported OSes,
        // and always re-checks topology immediately after a write error.
        let hotplug_triggered = hotplug.take_changed();
        let fallback_poll_due = !hotplug.is_event_driven()
            && last_topology_check.elapsed() >= Duration::from_millis(800);
        if !needs_rescan && (hotplug_triggered || pending_write_error.is_some() || fallback_poll_due)
        {
            if hotplug_triggered {
                // Brief settle delay so sibling HID interfaces finish enumerating before diffing.
                thread::sleep(Duration::from_millis(120));
                let _ = hotplug.take_changed();
            }
            last_topology_check = Instant::now();
            if api.refresh_devices().is_ok() {
                let sig = supported_hid_topology_signature(&api);
                if sig != last_topology {
                    last_topology = sig;
                    needs_rescan = true;
                }
            }
        }
        // Only surface a write error banner if the device is still connected; if it was
        // unplugged mid-write, the hot-plug rescan + disconnected toast handles it cleanly.
        if !needs_rescan
            && let Some(text) = pending_write_error
        {
            let _ = evt_tx.send(HidEvent::StatusNotice {
                text,
                is_error: true,
            });
        }

        // 5. Periodic permission retry when a mouse was blocked (e.g. macOS Input Monitoring newly granted).
        if !needs_rescan
            && drivers.is_empty()
            && !blocked.is_empty()
            && last_rescan.elapsed() >= Duration::from_secs(4)
        {
            needs_rescan = true;
        }

        if needs_rescan {
            last_rescan = Instant::now();
            last_topology_check = Instant::now();
            last_battery_poll = Instant::now();
            if manual_rescan {
                emit_snapshot(&drivers, &blocked, &evt_tx, true);
            } else {
                // Brief settle window so sibling HID interfaces on a newly plugged USB device finish enumerating.
                thread::sleep(Duration::from_millis(120));
            }
            // Drop old handles before refreshing HID device enumeration.
            drivers.clear();
            blocked.clear();
            if api.refresh_devices().is_ok() {
                last_topology = supported_hid_topology_signature(&api);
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
