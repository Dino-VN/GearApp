//! Background HID polling and command-execution worker.
//!
//! Keeps all blocking USB/HID I/O off the GPUI UI thread so the interface stays
//! fluid while continuously reading battery, charging state, hardware DPI button
//! events, and live Hall Effect key travel streams.
//!
//! Dispatches all device-targeted [`DeviceCommand`] variants generically through
//! [`DeviceDriver::apply_command`] and [`CommandOutcome`], with zero provider-specific
//! branches or protocol string checks.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use hidapi::HidApi;

use crate::device::{ButtonSlot, DeviceCategory, DeviceCommand, DeviceState};
use crate::providers::hotplug::HidHotplugWatcher;
use crate::providers::{
    BlockedDevice, DeviceDriver, HardwareEvent, discover_all_devices,
    supported_hid_topology_signature,
};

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
    KeyTravel {
        device_id: String,
        depth_mm: f32,
    },
    KeyTravelMode {
        device_id: String,
        active: bool,
        sensor_attached: bool,
    },
}

enum WorkerMsg {
    Command(DeviceCommand),
    Hotplug,
    Shutdown,
}

type LatestTravelSlot = Arc<Mutex<Option<(String, f32)>>>;

pub struct HidWorker {
    cmd_tx: Sender<WorkerMsg>,
    evt_rx: Receiver<HidEvent>,
    latest_travel: LatestTravelSlot,
    tray_mode: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl HidWorker {
    pub fn start() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();
        let latest_travel: LatestTravelSlot = Arc::new(Mutex::new(None));
        let tray_mode = Arc::new(AtomicBool::new(false));

        let wake_tx = cmd_tx.clone();
        let travel_bg = latest_travel.clone();
        let tray_bg = tray_mode.clone();

        let handle = thread::Builder::new()
            .name("atk-hid-worker".into())
            .spawn(move || run_worker(cmd_rx, wake_tx, evt_tx, travel_bg, tray_bg))
            .expect("failed to spawn HID worker thread");

        Self {
            cmd_tx,
            evt_rx,
            latest_travel,
            tray_mode,
            handle: Some(handle),
        }
    }

    pub fn set_tray_mode(&self, tray: bool) {
        self.tray_mode.store(tray, Ordering::Relaxed);
    }

    pub fn send(&self, cmd: DeviceCommand) {
        let _ = self.cmd_tx.send(WorkerMsg::Command(cmd));
    }

    pub fn drain_events(&self) -> Vec<HidEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.evt_rx.try_recv() {
            out.push(ev);
        }
        if let Ok(mut slot) = self.latest_travel.lock()
            && let Some((device_id, depth_mm)) = slot.take()
        {
            out.push(HidEvent::KeyTravel {
                device_id,
                depth_mm,
            });
        }
        out
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(WorkerMsg::Shutdown);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HidWorker {
    fn drop(&mut self) {
        self.shutdown();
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
    KbAulaExtras(String),
    KbAulaDebounce(String),
    KbLowLatency(String),
    KbOptions(String),
    KbKeyBinding(String, u8),
    KbFnKeyBinding(String, u8),
    KbMagPreset(String),
    KbSleepTime(String),
    KbSideRgb(String),
    KbAdvancedKey(String, u8),
    KbMacro(String, u8),
    KbMagnetismReport(String),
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
        DeviceCommand::KbSetAulaExtras { device_id, .. } => {
            Some(CoalesceKey::KbAulaExtras(device_id.clone()))
        }
        DeviceCommand::KbSetAulaDebounce { device_id, .. } => {
            Some(CoalesceKey::KbAulaDebounce(device_id.clone()))
        }
        DeviceCommand::KbSetLowLatency { device_id, .. } => {
            Some(CoalesceKey::KbLowLatency(device_id.clone()))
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
        } => Some(CoalesceKey::KbFnKeyBinding(
            device_id.clone(),
            *matrix_index,
        )),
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
        DeviceCommand::KbSetMagnetismReport { device_id, .. } => {
            Some(CoalesceKey::KbMagnetismReport(device_id.clone()))
        }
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

struct DriverEntry {
    driver: Box<dyn DeviceDriver>,
    next_status_poll: Instant,
    offline_backoff_secs: u64,
}

impl DriverEntry {
    fn new(driver: Box<dyn DeviceDriver>, now: Instant, tray: bool) -> Self {
        let online = driver.state().online;
        let next_status_poll = now + status_poll_delay(&*driver, online, 2, tray);
        Self {
            driver,
            next_status_poll,
            offline_backoff_secs: 2,
        }
    }

    fn wants_fast_event_poll(&self) -> bool {
        if self.driver.has_active_travel_stream() {
            return true;
        }
        let st = self.driver.state();
        st.category == DeviceCategory::Mouse || !st.connection.is_wired()
    }
}

fn status_poll_delay(
    driver: &dyn DeviceDriver,
    online: bool,
    offline_backoff_secs: u64,
    tray: bool,
) -> Duration {
    if !driver.supports_passive_open_sync() {
        return Duration::from_secs(60);
    }
    if !online {
        let cap = if tray { 30 } else { 15 };
        Duration::from_secs(offline_backoff_secs.clamp(2, cap))
    } else if tray {
        Duration::from_secs(15)
    } else {
        Duration::from_secs(6)
    }
}

fn emit_snapshot(
    entries: &[DriverEntry],
    blocked: &[BlockedDevice],
    evt_tx: &Sender<HidEvent>,
    scanning: bool,
) {
    let devices = entries.iter().map(|e| e.driver.state().clone()).collect();
    let _ = evt_tx.send(HidEvent::DevicesUpdated {
        devices,
        blocked: blocked.to_vec(),
        scanning,
    });
}

fn run_worker(
    cmd_rx: Receiver<WorkerMsg>,
    wake_tx: Sender<WorkerMsg>,
    evt_tx: Sender<HidEvent>,
    latest_travel: LatestTravelSlot,
    tray_mode: Arc<AtomicBool>,
) {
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

    let hotplug = HidHotplugWatcher::start_with_wake(move || {
        let _ = wake_tx.send(WorkerMsg::Hotplug);
    });
    let mut last_topology = supported_hid_topology_signature(&api);
    let initial = discover_all_devices(&api);
    let now = Instant::now();
    let tray = tray_mode.load(Ordering::Relaxed);
    let mut entries: Vec<DriverEntry> = initial
        .drivers
        .into_iter()
        .map(|d| DriverEntry::new(d, now, tray))
        .collect();
    let mut blocked = initial.blocked;
    emit_snapshot(&entries, &blocked, &evt_tx, false);

    let mut last_topology_check = Instant::now();
    let mut last_rescan = Instant::now();
    let mut next_event_poll = Instant::now();
    let mut carried_msg: Option<WorkerMsg> = None;

    'worker: loop {
        let mut needs_rescan = false;
        let mut manual_rescan = false;
        let mut snapshot_dirty = false;
        let mut pending_write_error: Option<String> = None;
        let mut hotplug_woke = false;

        // 1. Drain & coalesce UI commands so rapid inputs only write final state.
        let mut raw_cmds = Vec::new();
        if let Some(msg) = carried_msg.take() {
            match msg {
                WorkerMsg::Command(cmd) => raw_cmds.push(cmd),
                WorkerMsg::Hotplug => hotplug_woke = true,
                WorkerMsg::Shutdown => break 'worker,
            }
        }
        while let Ok(msg) = cmd_rx.try_recv() {
            match msg {
                WorkerMsg::Command(cmd) => raw_cmds.push(cmd),
                WorkerMsg::Hotplug => hotplug_woke = true,
                WorkerMsg::Shutdown => break 'worker,
            }
        }
        for cmd in coalesce_commands(raw_cmds) {
            match cmd {
                DeviceCommand::RescanAll => {
                    manual_rescan = true;
                    needs_rescan = true;
                }
                DeviceCommand::RefreshDevice { device_id } => {
                    if let Some(entry) = entries.iter_mut().find(|e| e.driver.id() == device_id) {
                        match entry.driver.refresh_full() {
                            Ok(()) => {
                                snapshot_dirty = true;
                                let now = Instant::now();
                                let tray = tray_mode.load(Ordering::Relaxed);
                                entry.offline_backoff_secs = 2;
                                entry.next_status_poll = now
                                    + status_poll_delay(
                                        &*entry.driver,
                                        entry.driver.state().online,
                                        entry.offline_backoff_secs,
                                        tray,
                                    );
                                let _ = evt_tx.send(HidEvent::StatusNotice {
                                    text: format!("Synced {}", entry.driver.state().name),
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
                    // Only re-enumerate OS HID devices when hotplug is not event-driven or
                    // an OS hotplug event actually fired.
                    if (!hotplug.is_event_driven() || hotplug_woke)
                        && api.refresh_devices().is_ok()
                    {
                        let sig = supported_hid_topology_signature(&api);
                        if sig != last_topology {
                            last_topology = sig;
                            needs_rescan = true;
                            continue;
                        }
                    }
                    if let Some(entry) = entries.iter_mut().find(|e| e.driver.id() == device_id) {
                        if !entry.driver.supports_passive_open_sync() {
                            continue;
                        }
                        let prev = entry.driver.state().clone();
                        match entry.driver.refresh_full() {
                            Ok(()) => {
                                if prev != *entry.driver.state() {
                                    snapshot_dirty = true;
                                }
                                let now = Instant::now();
                                let tray = tray_mode.load(Ordering::Relaxed);
                                entry.offline_backoff_secs = 2;
                                entry.next_status_poll = now
                                    + status_poll_delay(
                                        &*entry.driver,
                                        entry.driver.state().online,
                                        entry.offline_backoff_secs,
                                        tray,
                                    );
                            }
                            Err(_) => {
                                needs_rescan = true;
                            }
                        }
                    } else {
                        needs_rescan = true;
                    }
                }
                other => {
                    let target_id = other.device_id().map(str::to_owned);
                    let magnetism_report = match &other {
                        DeviceCommand::KbSetMagnetismReport { enabled, .. } => Some(*enabled),
                        _ => None,
                    };
                    if let Some(dev_id) = target_id
                        && let Some(entry) = entries.iter_mut().find(|e| e.driver.id() == dev_id)
                    {
                        match entry.driver.apply_command(other) {
                            Ok(outcome) => {
                                if outcome.state_changed {
                                    snapshot_dirty = true;
                                }
                                if let Some((stage_index, dpi)) = outcome.dpi_changed {
                                    let _ = evt_tx.send(HidEvent::DpiChanged {
                                        device_name: entry.driver.state().name.clone(),
                                        stage_index,
                                        dpi,
                                        from_mouse_button: false,
                                    });
                                }
                                if let Some(text) = outcome.notice {
                                    let _ = evt_tx.send(HidEvent::StatusNotice {
                                        text,
                                        is_error: false,
                                    });
                                }
                                if let Some((active, sensor_attached)) = outcome.travel_mode {
                                    let _ = evt_tx.send(HidEvent::KeyTravelMode {
                                        device_id: dev_id,
                                        active,
                                        sensor_attached,
                                    });
                                }
                            }
                            Err(e) => {
                                if let Some(enabled) = magnetism_report {
                                    let _ = evt_tx.send(HidEvent::KeyTravelMode {
                                        device_id: dev_id,
                                        active: false,
                                        sensor_attached: false,
                                    });
                                    if enabled {
                                        pending_write_error = Some(e);
                                    }
                                } else {
                                    pending_write_error = Some(e);
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Listen for unsolicited hardware reports (physical buttons + live HE key travel).
        let now = Instant::now();
        let tray = tray_mode.load(Ordering::Relaxed);
        let streaming = entries.iter().any(|e| e.driver.has_active_travel_stream());
        let any_fast_events = entries.iter().any(DriverEntry::wants_fast_event_poll);
        if streaming || (any_fast_events && now >= next_event_poll) {
            if !streaming {
                let cadence = if tray {
                    Duration::from_millis(250)
                } else {
                    Duration::from_millis(100)
                };
                next_event_poll = now + cadence;
            }
            for entry in &mut entries {
                if !streaming && !entry.wants_fast_event_poll() {
                    continue;
                }
                // Only block briefly on the actively streaming Hall Effect sensor; all passive
                // devices drain buffered kernel HID reports non-blocking (`timeout_ms = 0`).
                let poll_ms = if streaming && entry.driver.has_active_travel_stream() {
                    6
                } else {
                    0
                };
                let prev = if entry.driver.state().category == DeviceCategory::Keyboard
                    && !entry.driver.state().connection.is_wired()
                    && !entry.driver.has_active_travel_stream()
                {
                    Some(entry.driver.state().clone())
                } else {
                    None
                };
                for ev in entry.driver.poll_events(poll_ms) {
                    match ev {
                        HardwareEvent::Dpi {
                            device_name,
                            stage_index,
                            dpi,
                        } => {
                            snapshot_dirty = true;
                            let _ = evt_tx.send(HidEvent::DpiChanged {
                                device_name,
                                stage_index,
                                dpi,
                                from_mouse_button: true,
                            });
                        }
                        HardwareEvent::PollingRate { hz } => {
                            snapshot_dirty = true;
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Polling rate changed on mouse: {hz} Hz"),
                                is_error: false,
                            });
                        }
                        HardwareEvent::Profile { profile } => {
                            snapshot_dirty = true;
                            let _ = evt_tx.send(HidEvent::StatusNotice {
                                text: format!("Profile switched on mouse: Profile {}", profile + 1),
                                is_error: false,
                            });
                        }
                        HardwareEvent::KeyTravel {
                            device_id,
                            depth_mm,
                        } => {
                            if let Ok(mut slot) = latest_travel.lock() {
                                *slot = Some((device_id, depth_mm));
                            }
                        }
                    }
                }
                if let Some(prev_state) = prev
                    && prev_state != *entry.driver.state()
                {
                    snapshot_dirty = true;
                }
            }
        }

        // 3. Per-device battery & online status poll with sleeping backoff and change detection.
        if !entries.is_empty() && !needs_rescan {
            let poll_now = Instant::now();
            for entry in &mut entries {
                if poll_now < entry.next_status_poll {
                    continue;
                }
                let prev = entry.driver.state().clone();
                match entry.driver.poll_status() {
                    Ok(()) => {
                        let online = entry.driver.state().online;
                        if prev != *entry.driver.state() {
                            snapshot_dirty = true;
                        }
                        if online {
                            entry.offline_backoff_secs = 2;
                        } else {
                            entry.offline_backoff_secs =
                                (entry.offline_backoff_secs.saturating_mul(2)).min(30);
                        }
                        entry.next_status_poll = Instant::now()
                            + status_poll_delay(
                                &*entry.driver,
                                online,
                                entry.offline_backoff_secs,
                                tray,
                            );
                    }
                    Err(_) => {
                        needs_rescan = true;
                        break;
                    }
                }
            }
        }

        // 4. Native OS USB/HID hot-plug detection (IOKit on macOS, CM_Register_Notification on Windows).
        let hotplug_triggered = hotplug.take_changed() || hotplug_woke;
        let fallback_poll_due = !hotplug.is_event_driven()
            && last_topology_check.elapsed() >= Duration::from_millis(800);
        if !needs_rescan
            && (hotplug_triggered || pending_write_error.is_some() || fallback_poll_due)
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
        if !needs_rescan && let Some(text) = pending_write_error {
            let _ = evt_tx.send(HidEvent::StatusNotice {
                text,
                is_error: true,
            });
        }

        // 5. Periodic permission retry when a device was blocked (e.g. macOS Input Monitoring newly granted).
        if !needs_rescan
            && entries.is_empty()
            && !blocked.is_empty()
            && last_rescan.elapsed() >= Duration::from_secs(4)
        {
            needs_rescan = true;
        }

        if needs_rescan {
            last_rescan = Instant::now();
            last_topology_check = Instant::now();
            if manual_rescan {
                emit_snapshot(&entries, &blocked, &evt_tx, true);
            } else {
                // Brief settle window so sibling HID interfaces on a newly plugged USB device finish enumerating.
                thread::sleep(Duration::from_millis(120));
            }
            // Drop old handles before refreshing HID device enumeration.
            entries.clear();
            blocked.clear();
            if api.refresh_devices().is_ok() {
                last_topology = supported_hid_topology_signature(&api);
                let res = discover_all_devices(&api);
                let now = Instant::now();
                let tray = tray_mode.load(Ordering::Relaxed);
                entries = res
                    .drivers
                    .into_iter()
                    .map(|d| DriverEntry::new(d, now, tray))
                    .collect();
                blocked = res.blocked;
            }
            next_event_poll = Instant::now();
            emit_snapshot(&entries, &blocked, &evt_tx, false);
        } else if snapshot_dirty {
            emit_snapshot(&entries, &blocked, &evt_tx, false);
        }

        // 6. Deadline-driven wait: 0 wakeups/sec when idle with no devices & event-driven hotplug.
        if streaming {
            continue;
        }

        let mut next_deadline: Option<Instant> = None;
        let mut push_deadline = |d: Instant| {
            next_deadline = Some(match next_deadline {
                Some(cur) => cur.min(d),
                None => d,
            });
        };

        if entries.iter().any(DriverEntry::wants_fast_event_poll) {
            push_deadline(next_event_poll);
        }
        for entry in &entries {
            push_deadline(entry.next_status_poll);
        }
        if !hotplug.is_event_driven() {
            push_deadline(last_topology_check + Duration::from_millis(800));
        }
        if entries.is_empty() && !blocked.is_empty() {
            push_deadline(last_rescan + Duration::from_secs(4));
        }

        match next_deadline {
            None => match cmd_rx.recv() {
                Ok(WorkerMsg::Shutdown) | Err(_) => break 'worker,
                Ok(msg) => carried_msg = Some(msg),
            },
            Some(deadline) => {
                let wait = deadline.saturating_duration_since(Instant::now());
                if !wait.is_zero() {
                    match cmd_rx.recv_timeout(wait) {
                        Ok(WorkerMsg::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                            break 'worker;
                        }
                        Ok(msg) => carried_msg = Some(msg),
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }
            }
        }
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
        assert!(matches!(
            &out[0],
            DeviceCommand::SetStageDpi { dpi: 400, .. }
        ));
        assert!(matches!(
            &out[1],
            DeviceCommand::SetProfile { profile: 2, .. }
        ));
        assert!(matches!(
            &out[2],
            DeviceCommand::SetStageDpi { dpi: 1600, .. }
        ));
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
