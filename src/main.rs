#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod autostart;
mod device;
mod drivers;
mod hid_worker;
mod models;
mod settings;
mod theme;
mod tray;
mod updater;

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use device::{DeviceCommand, DeviceState, demo_devices};
use drivers::{BlockedDevice, request_hid_permission_macos};
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, FontWeight, Global, IntoElement, Render, Rgba,
    SharedString, Stateful, SystemNotification, Window, WindowBounds, WindowControlArea,
    WindowOptions, div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use hid_worker::{HidEvent, HidWorker};
use settings::AppSettings;
use theme::*;
use tray::{GearTray, TrayAction};
use updater::{CURRENT_VERSION, GITHUB_REPO, ReleaseInfo, UpdateStatus};

/// Top-level screens. GearApp opens on the device gallery; picking a device
/// card enters that device's studio; ⚙ opens Settings from either.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Devices,
    Studio,
    Settings,
}

/// Focused, purpose-built device control views.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StudioTab {
    Overview,
    Performance,
    LightingButtons,
}

impl StudioTab {
    const ALL: [Self; 3] = [Self::Overview, Self::Performance, Self::LightingButtons];

    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Performance => "Performance",
            Self::LightingButtons => "Lighting & Buttons",
        }
    }
}

/// Settings sections. `DeviceInfo` is only offered while a device is selected.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Notifications,
    Updates,
    DeviceInfo,
}

impl SettingsTab {
    fn label(self) -> &'static str {
        match self {
            Self::General => "General & Boot",
            Self::Notifications => "Notifications",
            Self::Updates => "Updates",
            Self::DeviceInfo => "Device Info & Firmware",
        }
    }

    fn blurb(self) -> &'static str {
        match self {
            Self::General => "Startup behavior and what happens when the window closes.",
            Self::Notifications => "Native system alerts for battery, charging and DPI changes.",
            Self::Updates => "Keep GearApp current with builds published on GitHub Releases.",
            Self::DeviceInfo => {
                "Live identity read over HID from the selected device and receiver."
            }
        }
    }
}

enum UpdaterMsg {
    CheckFinished(Result<Option<ReleaseInfo>, String>),
    InstallFinished(Result<String, String>),
}

/// Global handle to the long-lived application core so background mode continues
/// running HID polling, notifications, tray updates, and auto-update checks even
/// when the window is closed.
struct CoreGlobal(Entity<GearCore>);
impl Global for CoreGlobal {}

pub struct GearCore {
    worker: HidWorker,
    tray: Option<GearTray>,
    settings: AppSettings,
    real_devices: Vec<DeviceState>,
    blocked_devices: Vec<BlockedDevice>,
    demo_devices: Vec<DeviceState>,
    demo_mode: bool,
    scanning: bool,
    selected_device_id: Option<String>,
    status_banner: Option<(String, bool)>,
    update_status: UpdateStatus,
    updater_tx: Sender<UpdaterMsg>,
    updater_rx: Receiver<UpdaterMsg>,
    /// Tracks last notified low-battery threshold per device ID (20, 15, 10, 1).
    last_battery_alert: HashMap<String, u8>,
    /// Tracks previous (charging, battery) per device ID to detect charging transitions.
    last_charging_state: HashMap<String, (bool, Option<u8>)>,
    /// Set to true when the user chooses Quit from the tray menu.
    force_quit: bool,
}

impl GearCore {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut settings = AppSettings::load();
        // Sync persisted toggle with actual OS registration state on startup.
        settings.launch_at_login = autostart::is_autostart_enabled();

        let worker = HidWorker::start();
        let tray = GearTray::create().ok();
        let (updater_tx, updater_rx) = mpsc::channel();

        let auto_check = settings.auto_check_updates;

        let mut core = Self {
            worker,
            tray,
            settings,
            real_devices: Vec::new(),
            blocked_devices: Vec::new(),
            demo_devices: demo_devices(),
            demo_mode: false,
            scanning: true,
            selected_device_id: None,
            status_banner: None,
            update_status: UpdateStatus::Idle,
            updater_tx,
            updater_rx,
            last_battery_alert: HashMap::new(),
            last_charging_state: HashMap::new(),
            force_quit: false,
        };

        if auto_check {
            core.trigger_update_check(cx);
        }

        // Long-lived app-level pump (keeps running even when window is hidden in background mode).
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let keep_going = this.update(cx, |core, cx| {
                    core.tick(cx);
                });
                if keep_going.is_err() {
                    break;
                }
            }
        })
        .detach();

        core
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;

        // 1. Drain HID worker events.
        for ev in self.worker.drain_events() {
            changed = true;
            match ev {
                HidEvent::DevicesUpdated {
                    devices,
                    blocked,
                    scanning,
                } => {
                    self.scanning = scanning;
                    let had_real = !self.real_devices.is_empty();
                    self.real_devices = devices;
                    self.blocked_devices = blocked;
                    if !self.real_devices.is_empty() {
                        self.demo_mode = false;
                        if !had_real
                            || self
                                .selected_device_id
                                .as_ref()
                                .is_none_or(|id| !self.real_devices.iter().any(|d| &d.id == id))
                        {
                            self.selected_device_id =
                                self.real_devices.first().map(|d| d.id.clone());
                        }
                    }
                    self.check_all_device_notifications(cx);
                    self.refresh_tray_tooltip();
                }
                HidEvent::DpiChanged {
                    device_name,
                    stage_index,
                    dpi,
                    from_mouse_button,
                } => {
                    let source = if from_mouse_button {
                        "Mouse DPI button"
                    } else {
                        "DPI updated"
                    };
                    self.status_banner = Some((
                        format!("{source}: Stage {} · {dpi} DPI", stage_index + 1),
                        false,
                    ));
                    if self.settings.dpi_change_alert {
                        cx.show_system_notification(SystemNotification {
                            tag: format!("gearapp-dpi-{device_name}").into(),
                            title: format!("{device_name} · {dpi} DPI").into(),
                            body: format!("Stage {} active ({source})", stage_index + 1).into(),
                            actions: Vec::new(),
                        });
                    }
                    self.refresh_tray_tooltip();
                }
                HidEvent::StatusNotice { text, is_error } => {
                    self.status_banner = Some((text, is_error));
                }
            }
        }

        // 2. Drain background auto-updater messages.
        while let Ok(msg) = self.updater_rx.try_recv() {
            changed = true;
            match msg {
                UpdaterMsg::CheckFinished(Ok(Some(release))) => {
                    let ver = release.version.clone();
                    self.update_status = UpdateStatus::Available(release);
                    cx.show_system_notification(SystemNotification {
                        tag: "gearapp-update".into(),
                        title: format!("GearApp v{ver} available").into(),
                        body: "Open Settings to download and install the update.".into(),
                        actions: Vec::new(),
                    });
                }
                UpdaterMsg::CheckFinished(Ok(None)) => {
                    self.update_status = UpdateStatus::UpToDate {
                        checked_version: CURRENT_VERSION.to_string(),
                    };
                }
                UpdaterMsg::CheckFinished(Err(err)) => {
                    self.update_status = UpdateStatus::Error(err);
                }
                UpdaterMsg::InstallFinished(Ok(version)) => {
                    self.update_status = UpdateStatus::InstalledRestarting {
                        version: version.clone(),
                    };
                    self.status_banner = Some((
                        format!("Installed GearApp v{version} — restarting..."),
                        false,
                    ));
                    self.force_quit = true;
                    cx.quit();
                }
                UpdaterMsg::InstallFinished(Err(err)) => {
                    self.status_banner = Some((err.clone(), true));
                    self.update_status = UpdateStatus::Error(err);
                }
            }
        }

        // 3. Drain System Tray / Menu Bar actions.
        if let Some(tray) = &self.tray {
            let actions = tray.drain_actions();
            for action in actions {
                match action {
                    TrayAction::OpenWindow => open_or_focus_main_window(cx),
                    TrayAction::RescanDevices => {
                        self.scanning = true;
                        self.worker.send(DeviceCommand::RescanAll);
                        changed = true;
                    }
                    TrayAction::Quit => {
                        self.force_quit = true;
                        cx.quit();
                    }
                }
            }
        }

        if changed {
            cx.notify();
        }
    }

    fn refresh_tray_tooltip(&mut self) {
        let summary = if let Some(dev) = self.selected_device() {
            if !dev.online {
                format!("GearApp · {} · Sleeping", dev.name)
            } else if dev.charging {
                match dev.battery {
                    Some(b) => format!(
                        "GearApp · {} · ⚡{}% · {} DPI",
                        dev.name,
                        b,
                        dev.settings.active_dpi()
                    ),
                    None => format!("GearApp · {} · ⚡Charging", dev.name),
                }
            } else {
                match dev.battery {
                    Some(b) => format!(
                        "GearApp · {} · {}% · {} DPI",
                        dev.name,
                        b,
                        dev.settings.active_dpi()
                    ),
                    None => format!("GearApp · {} · {} DPI", dev.name, dev.settings.active_dpi()),
                }
            }
        } else if !self.blocked_devices.is_empty() {
            "GearApp · Grant macOS Input Monitoring".to_string()
        } else {
            "GearApp · Waiting for ATK mouse".to_string()
        };

        if let Some(tray) = &mut self.tray {
            tray.update_status(&summary);
        }
    }

    fn active_devices(&self) -> &[DeviceState] {
        if !self.real_devices.is_empty() {
            &self.real_devices
        } else if self.demo_mode {
            &self.demo_devices
        } else {
            &[]
        }
    }

    fn selected_device(&self) -> Option<&DeviceState> {
        let list = self.active_devices();
        if list.is_empty() {
            return None;
        }
        if let Some(id) = &self.selected_device_id {
            if let Some(found) = list.iter().find(|d| &d.id == id) {
                return Some(found);
            }
        }
        list.first()
    }

    fn selected_demo_mut(&mut self) -> Option<&mut DeviceState> {
        if !self.real_devices.is_empty() || !self.demo_mode {
            return None;
        }
        let target_id = self.selected_device_id.clone();
        if let Some(id) = target_id {
            if let Some(pos) = self.demo_devices.iter().position(|d| d.id == id) {
                return self.demo_devices.get_mut(pos);
            }
        }
        self.demo_devices.first_mut()
    }

    fn check_all_device_notifications(&mut self, cx: &mut Context<Self>) {
        let snapshot: Vec<DeviceState> = self.active_devices().to_vec();
        for dev in snapshot {
            if !dev.online {
                continue;
            }
            let Some(battery) = dev.battery else {
                continue;
            };

            // 1. Charging status transitions.
            if let Some(&(prev_charging, prev_bat)) = self.last_charging_state.get(&dev.id) {
                if self.settings.charging_alert {
                    if !prev_charging && dev.charging {
                        cx.show_system_notification(SystemNotification {
                            tag: format!("gearapp-charge-{}", dev.id).into(),
                            title: format!("{} · Charging", dev.name).into(),
                            body: format!("Connected to power · Battery at {battery}%").into(),
                            actions: Vec::new(),
                        });
                    } else if dev.charging && battery >= 100 && prev_bat.is_some_and(|b| b < 100) {
                        cx.show_system_notification(SystemNotification {
                            tag: format!("gearapp-charge-{}", dev.id).into(),
                            title: format!("{} · Fully Charged", dev.name).into(),
                            body: "Battery reached 100%. You can unplug the cable.".into(),
                            actions: Vec::new(),
                        });
                    } else if prev_charging && !dev.charging {
                        cx.show_system_notification(SystemNotification {
                            tag: format!("gearapp-charge-{}", dev.id).into(),
                            title: format!("{} · On Battery", dev.name).into(),
                            body: format!("Unplugged · {battery}% remaining").into(),
                            actions: Vec::new(),
                        });
                    }
                }
            }
            self.last_charging_state
                .insert(dev.id.clone(), (dev.charging, Some(battery)));

            // 2. Low battery thresholds: 20%, 15%, 10%, 1%.
            if dev.charging || battery > 20 {
                self.last_battery_alert.remove(&dev.id);
                continue;
            }
            let threshold = match battery {
                0..=1 => 1,
                2..=10 => 10,
                11..=15 => 15,
                _ => 20,
            };
            if self.settings.low_battery_alert
                && self.last_battery_alert.get(&dev.id).copied() != Some(threshold)
            {
                let body = match threshold {
                    1 => "Battery critical (1%). Connect USB-C charger immediately!",
                    10 => "Battery is at 10%. Charge your mouse soon.",
                    15 => "Battery is at 15%. Consider plugging in soon.",
                    _ => "Battery reached 20%. Consider charging soon.",
                };
                cx.show_system_notification(SystemNotification {
                    tag: format!("gearapp-battery-{}", dev.id).into(),
                    title: format!("{} · Low Battery ({battery}%)", dev.name).into(),
                    body: body.into(),
                    actions: Vec::new(),
                });
                self.last_battery_alert.insert(dev.id.clone(), threshold);
            }
        }
    }

    fn save_settings(&mut self) {
        if let Err(err) = self.settings.save() {
            self.status_banner = Some((err, true));
        }
    }

    fn toggle_launch_at_login(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.launch_at_login;
        match autostart::apply_autostart(next, self.settings.start_minimized) {
            Ok(()) => {
                self.settings.launch_at_login = next;
                self.save_settings();
                self.status_banner = Some((
                    if next {
                        "Enabled Launch at Boot".into()
                    } else {
                        "Disabled Launch at Boot".into()
                    },
                    false,
                ));
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    fn toggle_start_minimized(&mut self, cx: &mut Context<Self>) {
        self.settings.start_minimized = !self.settings.start_minimized;
        if self.settings.launch_at_login {
            if let Err(err) = autostart::apply_autostart(true, self.settings.start_minimized) {
                self.status_banner = Some((err, true));
            }
        }
        self.save_settings();
        cx.notify();
    }

    fn toggle_run_in_background(&mut self, cx: &mut Context<Self>) {
        self.settings.run_in_background = !self.settings.run_in_background;
        self.save_settings();
        self.status_banner = Some((
            if self.settings.run_in_background {
                "Background tray mode enabled — closing window keeps GearApp running".into()
            } else {
                "Background tray mode disabled — closing window will quit GearApp".into()
            },
            false,
        ));
        cx.notify();
    }

    fn trigger_update_check(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        self.update_status = UpdateStatus::Checking;
        let tx = self.updater_tx.clone();
        std::thread::Builder::new()
            .name("gearapp-updater-check".into())
            .spawn(move || {
                let res = updater::check_latest_release();
                let _ = tx.send(UpdaterMsg::CheckFinished(res));
            })
            .ok();
        cx.notify();
    }

    fn trigger_update_install(&mut self, release: ReleaseInfo, cx: &mut Context<Self>) {
        if matches!(self.update_status, UpdateStatus::Downloading { .. }) {
            return;
        }
        let ver = release.version.clone();
        self.update_status = UpdateStatus::Downloading {
            version: ver.clone(),
        };
        self.status_banner = Some((format!("Downloading GearApp v{ver}..."), false));
        let tx = self.updater_tx.clone();
        std::thread::Builder::new()
            .name("gearapp-updater-install".into())
            .spawn(move || {
                let res = updater::download_and_install(&release).map(|()| ver);
                let _ = tx.send(UpdaterMsg::InstallFinished(res));
            })
            .ok();
        cx.notify();
    }

    fn dispatch_command(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        if !self.real_devices.is_empty() {
            self.apply_optimistic(&cmd);
            self.worker.send(cmd);
        } else if self.demo_mode {
            self.apply_demo_command(cmd, cx);
        } else {
            self.worker.send(cmd);
        }
        self.refresh_tray_tooltip();
        cx.notify();
    }

    fn apply_optimistic(&mut self, cmd: &DeviceCommand) {
        match cmd {
            DeviceCommand::SetActiveDpiStage {
                device_id,
                stage_index,
            } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.active_dpi_index = *stage_index;
                }
            }
            DeviceCommand::SetStageDpi {
                device_id,
                stage_index,
                dpi,
            } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    if let Some(s) = d.settings.dpi_stages.get_mut(*stage_index) {
                        s.x = *dpi;
                        s.y = *dpi;
                    }
                }
            }
            DeviceCommand::SetPollingRate { device_id, hz } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.polling_rate_hz = *hz;
                }
            }
            DeviceCommand::SetProfile { device_id, profile } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.profile_index = *profile;
                }
            }
            DeviceCommand::SetMotionSync { device_id, enabled } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.motion_sync = *enabled;
                }
            }
            DeviceCommand::SetRippleControl { device_id, enabled } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.ripple_control = *enabled;
                }
            }
            DeviceCommand::SetAngleSnapping { device_id, enabled } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.angle_snapping = *enabled;
                }
            }
            DeviceCommand::SetDebounceMs { device_id, ms } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.debounce_ms = *ms;
                }
            }
            DeviceCommand::SetLod { device_id, level } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.lod_level = *level;
                }
            }
            DeviceCommand::SetSleep {
                device_id,
                enabled,
                secs,
            } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.sleep_enabled = *enabled;
                    d.settings.sleep_secs = *secs;
                }
            }
            DeviceCommand::RefreshDevice { .. } | DeviceCommand::RescanAll => {}
        }
    }

    fn apply_demo_command(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        if matches!(cmd, DeviceCommand::RescanAll) {
            self.scanning = true;
            self.worker.send(DeviceCommand::RescanAll);
            return;
        }
        let dpi_alert = self.settings.dpi_change_alert;
        let mut notify_dpi: Option<(String, usize, u32)> = None;

        if let Some(d) = self.selected_demo_mut() {
            match cmd {
                DeviceCommand::SetActiveDpiStage { stage_index, .. } => {
                    let max = d.settings.active_stage_count();
                    d.settings.active_dpi_index = stage_index.min(max - 1);
                    notify_dpi = Some((
                        d.name.clone(),
                        d.settings.active_dpi_index,
                        d.settings.active_dpi(),
                    ));
                }
                DeviceCommand::SetStageDpi {
                    stage_index, dpi, ..
                } => {
                    let clamped = dpi.clamp(d.sensor.min_dpi(), d.sensor.max_dpi());
                    if let Some(s) = d.settings.dpi_stages.get_mut(stage_index) {
                        s.x = clamped;
                        s.y = clamped;
                    }
                    notify_dpi = Some((d.name.clone(), stage_index, clamped));
                }
                DeviceCommand::SetPollingRate { hz, .. } => d.settings.polling_rate_hz = hz,
                DeviceCommand::SetProfile { profile, .. } => {
                    d.settings.profile_index = profile.min(3)
                }
                DeviceCommand::SetMotionSync { enabled, .. } => d.settings.motion_sync = enabled,
                DeviceCommand::SetRippleControl { enabled, .. } => {
                    d.settings.ripple_control = enabled
                }
                DeviceCommand::SetAngleSnapping { enabled, .. } => {
                    d.settings.angle_snapping = enabled
                }
                DeviceCommand::SetDebounceMs { ms, .. } => d.settings.debounce_ms = ms,
                DeviceCommand::SetLod { level, .. } => d.settings.lod_level = level,
                DeviceCommand::SetSleep { enabled, secs, .. } => {
                    d.settings.sleep_enabled = enabled;
                    d.settings.sleep_secs = secs;
                }
                DeviceCommand::RefreshDevice { .. } | DeviceCommand::RescanAll => {}
            }
        }

        if let Some((name, stage, dpi)) = notify_dpi {
            if dpi_alert {
                cx.show_system_notification(SystemNotification {
                    tag: format!("gearapp-dpi-{name}").into(),
                    title: format!("{name} · {dpi} DPI").into(),
                    body: format!("Stage {} active (Demo preview)", stage + 1).into(),
                    actions: Vec::new(),
                });
            }
        }
    }
}

/// Immutable per-frame copy of core state, so view builders never hold a borrow
/// of the core entity while registering click listeners.
struct Snapshot {
    devices: Vec<DeviceState>,
    selected: Option<DeviceState>,
    blocked: Vec<BlockedDevice>,
    scanning: bool,
    has_real: bool,
    demo_mode: bool,
    settings: AppSettings,
    update_status: UpdateStatus,
    status: Option<(String, bool)>,
}

impl Snapshot {
    fn capture(core: &GearCore) -> Self {
        Self {
            devices: core.active_devices().to_vec(),
            selected: core.selected_device().cloned(),
            blocked: core.blocked_devices.clone(),
            scanning: core.scanning,
            has_real: !core.real_devices.is_empty(),
            demo_mode: core.demo_mode,
            settings: core.settings.clone(),
            update_status: core.update_status.clone(),
            status: core.status_banner.clone(),
        }
    }

    fn available_release(&self) -> Option<ReleaseInfo> {
        match &self.update_status {
            UpdateStatus::Available(r) => Some(r.clone()),
            _ => None,
        }
    }

    fn in_demo(&self) -> bool {
        self.demo_mode && !self.has_real
    }
}

fn short_name(dev: &DeviceState) -> String {
    dev.name
        .strip_prefix("ATK ")
        .unwrap_or(&dev.name)
        .to_string()
}

fn stage_led(dev: &DeviceState) -> Rgba {
    dev.settings
        .dpi_stages
        .get(dev.settings.active_dpi_index)
        .map(|s| stage_rgb(s.color))
        .unwrap_or(ACCENT)
}

fn hz_label(hz: u32) -> String {
    if hz >= 1000 {
        format!("{}K", hz / 1000)
    } else {
        format!("{hz}")
    }
}

fn battery_text(dev: &DeviceState) -> String {
    if !dev.online {
        return "Asleep".into();
    }
    match (dev.battery, dev.charging) {
        (Some(b), true) => format!("⚡ {b}%"),
        (Some(b), false) => format!("{b}%"),
        (None, true) => "⚡".into(),
        (None, false) => "—".into(),
    }
}

/// Battery text tone: neutral when healthy, semantic otherwise.
fn battery_tone(dev: &DeviceState) -> Rgba {
    let c = battery_color(dev.battery, dev.charging, dev.online);
    if c == TEXT { TEXT_2 } else { c }
}

fn battery_status_line(dev: &DeviceState) -> String {
    let voltage = dev
        .voltage_mv
        .map(|mv| format!(" · {:.2} V", mv as f32 / 1000.0))
        .unwrap_or_default();
    if !dev.online {
        "Sleeping · move to wake".into()
    } else if dev.charging {
        if dev.battery == Some(100) {
            "Fully charged · USB-C".into()
        } else {
            format!("Charging{voltage}")
        }
    } else {
        match dev.battery {
            Some(b) if b <= 10 => format!("Charge now{voltage}"),
            Some(b) if b <= 20 => format!("Running low{voltage}"),
            Some(_) => format!("On battery{voltage}"),
            None => "Reading battery…".into(),
        }
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {many}")
    }
}

/// 60px screen toolbar sitting directly under the titlebar.
fn toolbar() -> Div {
    div()
        .w_full()
        .h(px(60.0))
        .flex_none()
        .px(px(28.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .border_b_1()
        .border_color(HAIRLINE)
}

/// Titled panel section used across the device studio.
fn section(title: &'static str, caption: impl Into<SharedString>) -> Div {
    panel().p(px(20.0)).flex().flex_col().gap(px(16.0)).child(
        div()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(label(title, 14.0, TEXT).font_weight(FontWeight::SEMIBOLD))
            .child(label(caption, 12.0, TEXT_3)),
    )
}

/// Label + caption on the left, control on the right.
fn field(
    title: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(20.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(label(title, 13.0, TEXT).font_weight(FontWeight::MEDIUM))
                .child(label(caption, 11.5, TEXT_3)),
        )
        .child(control)
}

/// Clickable `field` with a trailing switch.
fn switch_field(
    id: &'static str,
    title: &'static str,
    caption: &'static str,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .py(px(2.0))
        .cursor_pointer()
        .child(field(title, caption, switch(on)))
}

/// Grouped settings list (rows separated by hairlines).
fn group() -> Div {
    panel().overflow_hidden().flex().flex_col()
}

/// One cell of the overview metrics grid.
fn metric(
    title: &'static str,
    value: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    value_color: Rgba,
    lead: Option<Div>,
) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(eyebrow(title))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .when_some(lead, |d, l| d.child(l))
                .child(label(value, 22.0, value_color).font_weight(FontWeight::SEMIBOLD)),
        )
        .child(label(caption, 12.0, TEXT_3).truncate())
}

pub struct GearAppView {
    core: Entity<GearCore>,
    screen: Screen,
    studio_tab: StudioTab,
    settings_tab: SettingsTab,
    /// Where "‹ Back" leads from Settings.
    settings_return: Screen,
}

impl GearAppView {
    fn new(core: Entity<GearCore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        Self {
            core,
            screen: Screen::Devices,
            studio_tab: StudioTab::Overview,
            settings_tab: SettingsTab::General,
            settings_return: Screen::Devices,
        }
    }

    // ── Navigation ──────────────────────────────────────────────────────────

    fn open_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.selected_device_id = Some(device_id);
            core.refresh_tray_tooltip();
            cx.notify();
        });
        self.screen = Screen::Studio;
        self.studio_tab = StudioTab::Overview;
        cx.notify();
    }

    fn show_devices(&mut self, cx: &mut Context<Self>) {
        self.screen = Screen::Devices;
        cx.notify();
    }

    fn set_studio_tab(&mut self, tab: StudioTab, cx: &mut Context<Self>) {
        self.studio_tab = tab;
        cx.notify();
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        if self.screen != Screen::Settings {
            self.settings_return = self.screen;
        }
        self.screen = Screen::Settings;
        cx.notify();
    }

    fn set_settings_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.settings_tab = tab;
        cx.notify();
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.screen = self.settings_return;
        cx.notify();
    }

    // ── Actions ─────────────────────────────────────────────────────────────

    fn send(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        self.core
            .update(cx, |core, cx| core.dispatch_command(cmd, cx));
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.scanning = true;
            core.status_banner = Some(("Scanning USB / HID devices…".into(), false));
            core.worker.send(DeviceCommand::RescanAll);
            cx.notify();
        });
    }

    fn start_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = true;
            core.selected_device_id = core.demo_devices.first().map(|d| d.id.clone());
            core.status_banner =
                Some(("Demo preview — no hardware is being changed".into(), false));
            cx.notify();
        });
        self.screen = Screen::Devices;
        cx.notify();
    }

    fn exit_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = false;
            core.status_banner = None;
            cx.notify();
        });
        self.screen = Screen::Devices;
        cx.notify();
    }

    fn grant_input_monitoring(&mut self, cx: &mut Context<Self>) {
        request_hid_permission_macos();
        self.core.update(cx, |core, cx| {
            core.status_banner = Some((
                "Opened macOS Input Monitoring settings. Toggle access ON, then relaunch GearApp."
                    .into(),
                false,
            ));
            cx.notify();
        });
    }

    /// Re-read the selected real device, or rescan when nothing real is attached.
    fn refresh_selected(&mut self, cx: &mut Context<Self>) {
        let id = self.core.read(cx).selected_device().map(|d| d.id.clone());
        self.core.update(cx, |core, cx| {
            if let Some(id) = id
                && !core.real_devices.is_empty()
            {
                core.worker
                    .send(DeviceCommand::RefreshDevice { device_id: id });
                core.status_banner = Some(("Re-reading settings from device…".into(), false));
                cx.notify();
                return;
            }
            core.scanning = true;
            core.worker.send(DeviceCommand::RescanAll);
            cx.notify();
        });
    }

    fn adjust_active_dpi(&mut self, delta: i32, cx: &mut Context<Self>) {
        let dev = self.core.read(cx).selected_device().cloned();
        let Some(dev) = dev else {
            return;
        };
        let stage = dev.settings.active_dpi_index;
        let current = dev.settings.active_dpi() as i32;
        let next = (current + delta).clamp(dev.sensor.min_dpi() as i32, dev.sensor.max_dpi() as i32)
            as u32;
        self.send(
            DeviceCommand::SetStageDpi {
                device_id: dev.id,
                stage_index: stage,
                dpi: next,
            },
            cx,
        );
    }

    fn set_active_dpi_exact(&mut self, dpi: u32, cx: &mut Context<Self>) {
        let dev = self.core.read(cx).selected_device().cloned();
        let Some(dev) = dev else {
            return;
        };
        let stage = dev.settings.active_dpi_index;
        self.send(
            DeviceCommand::SetStageDpi {
                device_id: dev.id,
                stage_index: stage,
                dpi,
            },
            cx,
        );
    }

    fn battery_notice(device: &DeviceState) -> Option<(&'static str, Rgba)> {
        if !device.online {
            return Some(("Mouse is sleeping · move it to wake & sync", TEXT_2));
        }
        if device.charging {
            return None;
        }
        let battery = device.battery?;
        match battery {
            0..=1 => Some(("Critical battery (1%) · connect the charger now", CRITICAL)),
            2..=10 => Some(("Very low battery · 10% or less remaining", CRITICAL)),
            11..=15 => Some(("Low battery · 15% or less remaining", WARNING)),
            16..=20 => Some(("Battery getting low · 20% or less remaining", WARNING)),
            _ => None,
        }
    }

    // ── Window chrome ───────────────────────────────────────────────────────

    fn titlebar(
        &self,
        snap: &Snapshot,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let crumb: String = match self.screen {
            Screen::Devices => "Devices".into(),
            Screen::Studio => snap
                .selected
                .as_ref()
                .map(short_name)
                .unwrap_or_else(|| "Devices".into()),
            Screen::Settings => "Settings".into(),
        };

        div()
            .w_full()
            .h(px(38.0))
            .flex_none()
            .bg(CHROME)
            .border_b_1()
            .border_color(HAIRLINE)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .id("window-drag-region")
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .pl(if cfg!(target_os = "macos") {
                        px(80.0)
                    } else {
                        px(14.0)
                    })
                    .child(
                        div()
                            .size(px(16.0))
                            .rounded(px(4.0))
                            .bg(TEXT)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(CANVAS)
                            .child("G"),
                    )
                    .child(label("GearApp", 12.5, TEXT_2).font_weight(FontWeight::SEMIBOLD))
                    .child(label("/", 12.0, TEXT_4))
                    .child(label(crumb, 12.5, TEXT_3)),
            )
            .when(!cfg!(target_os = "macos"), |this| {
                this.child(self.window_controls(window, cx))
            })
    }

    fn window_controls(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let maximized = window.is_maximized();
        let run_in_bg = self.core.read(cx).settings.run_in_background;
        let control = |id: &'static str| {
            div()
                .id(id)
                .w(px(46.0))
                .h_full()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(TEXT_2)
        };
        div()
            .h_full()
            .flex()
            .items_center()
            .child(
                control("win-btn-min")
                    .window_control_area(WindowControlArea::Min)
                    .hover(|s| s.bg(HOVER).text_color(TEXT))
                    .on_click(|_, window, _| window.minimize_window())
                    .child("—"),
            )
            .child(
                control("win-btn-max")
                    .window_control_area(WindowControlArea::Max)
                    .hover(|s| s.bg(HOVER).text_color(TEXT))
                    .on_click(|_, window, _| window.zoom_window())
                    .child(if maximized { "❐" } else { "□" }),
            )
            .child(
                control("win-btn-close")
                    .window_control_area(WindowControlArea::Close)
                    .text_size(px(13.0))
                    .hover(|s| s.bg(rgb(0xe81123)).text_color(rgb(0xffffff)))
                    .on_click(move |_, window, cx| {
                        window.remove_window();
                        if !run_in_bg {
                            cx.quit();
                        }
                    })
                    .child("✕"),
            )
    }

    fn update_banner(&self, snap: &Snapshot, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shell = || {
            div()
                .w_full()
                .px(px(16.0))
                .py(px(12.0))
                .rounded(px(12.0))
                .bg(SURFACE)
                .border_1()
                .border_color(HAIRLINE_STRONG)
                .shadow(elevation())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.0))
        };
        let beacon = || {
            div()
                .size(px(8.0))
                .flex_none()
                .rounded_full()
                .bg(ACCENT)
                .shadow(vec![glow(ACCENT, 0.7, 8.0, 0.0)])
        };

        match &snap.update_status {
            UpdateStatus::Available(release) => {
                let rel_install = release.clone();
                let rel_url = release.html_url.clone();
                Some(
                    shell()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(beacon())
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            label(
                                                format!("GearApp v{} is available", release.version),
                                                13.0,
                                                TEXT,
                                            )
                                            .font_weight(FontWeight::SEMIBOLD),
                                        )
                                        .child(label(
                                            format!(
                                                "You're on v{CURRENT_VERSION} · downloads from GitHub Releases and restarts automatically"
                                            ),
                                            11.5,
                                            TEXT_3,
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    button("banner-open-release", "Release Notes ↗", ButtonKind::Ghost)
                                        .on_click(move |_, _, _| {
                                            updater::open_url_in_browser(&rel_url)
                                        }),
                                )
                                .child(
                                    button(
                                        "banner-install-update",
                                        "Update & Restart",
                                        ButtonKind::Primary,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let r = rel_install.clone();
                                            this.core.update(cx, |core, cx| {
                                                core.trigger_update_install(r, cx);
                                            });
                                        },
                                    )),
                                ),
                        )
                        .into_any_element(),
                )
            }
            UpdateStatus::Downloading { version } => Some(
                shell()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(beacon())
                            .child(label(
                                format!("Downloading GearApp v{version}… GearApp will restart when ready"),
                                12.5,
                                TEXT_2,
                            )),
                    )
                    .into_any_element(),
            ),
            _ => None,
        }
    }

    fn status_bar(&self, snap: &Snapshot) -> impl IntoElement {
        let (base_dot, idle_text): (Rgba, String) = if snap.has_real {
            (
                POSITIVE,
                format!(
                    "{} connected over HID",
                    plural(snap.devices.len(), "device", "devices")
                ),
            )
        } else if !snap.blocked.is_empty() {
            (
                WARNING,
                "Hardware found · Input Monitoring permission required".into(),
            )
        } else if snap.demo_mode {
            (WARNING, "Demo preview · no hardware connected".into())
        } else if snap.scanning {
            (TEXT_3, "Scanning USB & HID…".into())
        } else {
            (TEXT_4, "Waiting for hardware".into())
        };
        let (text, tone, dot) = match &snap.status {
            Some((msg, true)) => (msg.clone(), CRITICAL, CRITICAL),
            Some((msg, false)) => (msg.clone(), TEXT_2, base_dot),
            None => (idle_text, TEXT_3, base_dot),
        };

        div()
            .w_full()
            .h(px(28.0))
            .flex_none()
            .px(px(14.0))
            .bg(CHROME)
            .border_t_1()
            .border_color(HAIRLINE)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().size(px(6.0)).flex_none().rounded_full().bg(dot))
                    .child(label(text, 11.5, tone).truncate()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.0))
                    .child(label(
                        if snap.settings.run_in_background {
                            "Tray mode on"
                        } else {
                            "Tray mode off"
                        },
                        11.0,
                        TEXT_4,
                    ))
                    .child(label(format!("v{CURRENT_VERSION}"), 11.0, TEXT_4)),
            )
    }

    // ── Devices (home) ──────────────────────────────────────────────────────

    fn devices_toolbar(&self, snap: &Snapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let n = snap.devices.len();
        let caption = if snap.in_demo() {
            format!(
                "Demo preview · {}",
                plural(n, "virtual device", "virtual devices")
            )
        } else if n > 0 {
            format!(
                "{} · live HID",
                plural(n, "device connected", "devices connected")
            )
        } else if !snap.blocked.is_empty() {
            "Hardware detected · permission required".into()
        } else if snap.scanning {
            "Scanning USB & HID…".into()
        } else {
            "No devices connected".into()
        };

        toolbar()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(label("Devices", 19.0, TEXT).font_weight(FontWeight::SEMIBOLD))
                    .child(label(caption, 12.0, TEXT_3)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(snap.in_demo(), |d| {
                        d.child(status_pill("Demo preview", WARNING)).child(
                            button("exit-demo", "Exit Demo", ButtonKind::Ghost)
                                .on_click(cx.listener(|this, _, _, cx| this.exit_demo(cx))),
                        )
                    })
                    .child(
                        button(
                            "rescan-devices",
                            if snap.scanning {
                                "Scanning…"
                            } else {
                                "↻  Rescan"
                            },
                            ButtonKind::Secondary,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                    )
                    .child(
                        icon_button(
                            "open-settings-home",
                            "⚙",
                            snap.available_release().is_some(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
                    ),
            )
    }

    fn devices_screen(&self, snap: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let mut col = div().w_full().flex().flex_col().gap(px(20.0));

        if !snap.blocked.is_empty() {
            col = col.child(self.permission_card(snap, cx));
        }

        if snap.devices.is_empty() {
            if snap.blocked.is_empty() {
                col = col.child(self.empty_hero(snap, cx));
            }
            return col.into_any_element();
        }

        let cards: Vec<AnyElement> = snap
            .devices
            .iter()
            .enumerate()
            .map(|(i, dev)| self.device_card(dev, i, cx).into_any_element())
            .collect();

        col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(eyebrow(if snap.in_demo() {
                    "PREVIEW DEVICES"
                } else {
                    "CONNECTED"
                }))
                .child(label("Select a device to open its controls", 11.5, TEXT_4)),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(20.0))
                .children(cards),
        )
        .into_any_element()
    }

    fn device_card(
        &self,
        dev: &DeviceState,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = dev.id.clone();
        let led = stage_led(dev);
        let s = &dev.settings;

        div()
            .id(("device-card", index))
            .w(px(248.0))
            .h(px(248.0))
            .flex_none()
            .p(px(16.0))
            .rounded(px(16.0))
            .bg(SURFACE)
            .border_1()
            .border_color(HAIRLINE)
            .shadow(elevation())
            .cursor_pointer()
            .hover(|st| st.bg(RAISED).border_color(HAIRLINE_STRONG))
            .flex()
            .flex_col()
            .on_click(cx.listener(move |this, _, _, cx| this.open_device(id.clone(), cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(status_pill(
                        dev.connection.short_label(),
                        if dev.online { POSITIVE } else { TEXT_4 },
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                label(battery_text(dev), 11.5, battery_tone(dev))
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(battery_glyph(dev.battery, dev.charging, dev.online)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mouse_art(0.6, led, dev.online)),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                label(short_name(dev), 14.5, TEXT)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(div().size(px(6.0)).rounded_full().bg(if dev.online {
                                        led
                                    } else {
                                        TEXT_4
                                    }))
                                    .child(label(
                                        format!(
                                            "{} DPI  ·  {} Hz",
                                            s.active_dpi(),
                                            hz_label(s.polling_rate_hz)
                                        ),
                                        12.0,
                                        TEXT_2,
                                    )),
                            ),
                    )
                    .child(label("›", 20.0, TEXT_3)),
            )
    }

    fn permission_card(&self, snap: &Snapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let needs_permission = snap.blocked.iter().any(|b| b.is_permission_error);
        let chips: Vec<AnyElement> = snap
            .blocked
            .iter()
            .map(|b| {
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .bg(WELL)
                    .border_1()
                    .border_color(HAIRLINE)
                    .child(label(
                        format!(
                            "{}  ·  {} {:04X}:{:04X}",
                            b.product_name, b.protocol, b.vendor_id, b.product_id
                        ),
                        11.5,
                        TEXT_2,
                    ))
                    .into_any_element()
            })
            .collect();

        panel()
            .w_full()
            .p(px(22.0))
            .border_color(WARNING.alpha(0.35))
            .flex()
            .gap(px(18.0))
            .child(
                div()
                    .size(px(40.0))
                    .flex_none()
                    .rounded_full()
                    .bg(WARNING.alpha(0.12))
                    .border_1()
                    .border_color(WARNING.alpha(0.4))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(label("!", 18.0, WARNING).font_weight(FontWeight::BOLD)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        label(
                            if needs_permission {
                                "Input Monitoring permission needed"
                            } else {
                                "Device found, but it couldn't be opened"
                            },
                            15.0,
                            TEXT,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(label(
                        if needs_permission {
                            "macOS blocked access to the mouse's HID interface. Enable GearApp (or your terminal) in System Settings → Privacy & Security → Input Monitoring, then relaunch."
                        } else {
                            "The device is on USB, but another driver or an OS policy prevented GearApp from opening its HID interface."
                        },
                        12.5,
                        TEXT_2,
                    ))
                    .child(div().flex().flex_wrap().gap(px(6.0)).children(chips))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .pt(px(4.0))
                            .child(
                                button("grant-input-monitoring", "Grant Input Monitoring", ButtonKind::Primary)
                                    .on_click(cx.listener(|this, _, _, cx| this.grant_input_monitoring(cx))),
                            )
                            .child(
                                button("blocked-rescan", "↻  Rescan", ButtonKind::Secondary)
                                    .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                            )
                            .when(snap.devices.is_empty(), |d| {
                                d.child(
                                    button("blocked-demo", "Preview Demo", ButtonKind::Ghost)
                                        .on_click(cx.listener(|this, _, _, cx| this.start_demo(cx))),
                                )
                            }),
                    ),
            )
    }

    fn empty_hero(&self, snap: &Snapshot, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .pt(px(36.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(16.0))
            .child(div().opacity(0.75).child(mouse_art(1.0, ACCENT, false)))
            .child(
                label(
                    if snap.scanning {
                        "Looking for devices…"
                    } else {
                        "No device connected"
                    },
                    22.0,
                    TEXT,
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div().max_w(px(460.0)).text_center().child(label(
                    "Plug in the 2.4 GHz receiver or a USB-C cable, then move the mouse to wake it. On macOS, allow Input Monitoring if prompted.",
                    13.0,
                    TEXT_3,
                )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .pt(px(6.0))
                    .child(
                        button("empty-rescan", "↻  Rescan Devices", ButtonKind::Primary)
                            .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                    )
                    .child(
                        button("empty-demo", "Preview Demo", ButtonKind::Secondary)
                            .on_click(cx.listener(|this, _, _, cx| this.start_demo(cx))),
                    ),
            )
    }

    // ── Device studio ───────────────────────────────────────────────────────

    fn studio_toolbar(
        &self,
        snap: &Snapshot,
        dev: &DeviceState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        toolbar()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        button("back-devices", "‹  Devices", ButtonKind::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.show_devices(cx))),
                    )
                    .child(vdivider(20.0))
                    .child(
                        label(short_name(dev), 16.0, TEXT)
                            .min_w(px(0.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(status_pill(
                        dev.connection.short_label(),
                        if dev.online { POSITIVE } else { TEXT_4 },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.0))
                            .child(battery_glyph(dev.battery, dev.charging, dev.online))
                            .child(
                                label(battery_text(dev), 12.0, battery_tone(dev))
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    )
                    .when(snap.in_demo(), |d| d.child(status_pill("Demo", WARNING))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        button("studio-sync", "↻  Sync", ButtonKind::Secondary)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_selected(cx))),
                    )
                    .child(
                        icon_button(
                            "open-settings-studio",
                            "⚙",
                            snap.available_release().is_some(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
                    ),
            )
    }

    fn studio_tabs(&self, dev: &DeviceState, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<AnyElement> = StudioTab::ALL
            .into_iter()
            .map(|tab| {
                let active = self.studio_tab == tab;
                div()
                    .id(("studio-tab", tab as usize))
                    .h_full()
                    .flex()
                    .items_center()
                    .border_b_2()
                    .border_color(if active { ACCENT } else { CANVAS.alpha(0.0) })
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active { TEXT } else { TEXT_3 })
                    .when(!active, |d| d.hover(|s| s.text_color(TEXT_2)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_studio_tab(tab, cx)))
                    .child(tab.label())
                    .into_any_element()
            })
            .collect();

        div()
            .w_full()
            .h(px(44.0))
            .flex_none()
            .px(px(28.0))
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(HAIRLINE)
            .child(div().h_full().flex().gap(px(26.0)).children(tabs))
            .child(label(
                format!(
                    "Profile {}  ·  {}",
                    dev.settings.profile_index + 1,
                    dev.last_synced_label
                ),
                11.5,
                TEXT_3,
            ))
    }

    fn overview(&self, dev: &DeviceState, cx: &mut Context<Self>) -> AnyElement {
        let s = &dev.settings;
        let led = stage_led(dev);
        let stage_total = s.active_stage_count();
        let active = s.active_dpi_index;

        let stage_dots: Vec<AnyElement> = s
            .dpi_stages
            .iter()
            .take(stage_total)
            .enumerate()
            .map(|(i, st)| {
                let c = stage_rgb(st.color);
                div()
                    .size(px(8.0))
                    .rounded_full()
                    .bg(if i == active { c } else { c.alpha(0.22) })
                    .when(i == active, |d| d.shadow(vec![glow(c, 0.7, 6.0, 0.0)]))
                    .into_any_element()
            })
            .collect();

        let hero = panel()
            .w(px(380.0))
            .h(px(470.0))
            .flex_none()
            .overflow_hidden()
            .bg(linear_gradient(
                180.0,
                linear_color_stop(SURFACE, 0.0),
                linear_color_stop(WELL, 1.0),
            ))
            .p(px(20.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(div().size(px(6.0)).rounded_full().bg(if dev.online {
                                POSITIVE
                            } else {
                                TEXT_4
                            }))
                            .child(eyebrow(if dev.online { "CONNECTED" } else { "SLEEPING" })),
                    )
                    .child(label(dev.sensor.label(), 11.5, TEXT_3)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mouse_art(1.4, led, dev.online)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(div().flex().gap(px(8.0)).children(stage_dots))
                    .child(label(
                        format!("DPI stage {} of {}", active + 1, stage_total),
                        11.5,
                        TEXT_3,
                    )),
            );

        let chips: Vec<AnyElement> = s
            .dpi_stages
            .iter()
            .take(stage_total)
            .enumerate()
            .map(|(i, st)| {
                let id = dev.id.clone();
                stage_chip(("ov-stage", i), st.x, stage_rgb(st.color), i == active)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetActiveDpiStage {
                                device_id: id.clone(),
                                stage_index: i,
                            },
                            cx,
                        )
                    }))
                    .into_any_element()
            })
            .collect();

        let sensitivity = panel()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(eyebrow("SENSITIVITY"))
                            .child(
                                div()
                                    .flex()
                                    .items_end()
                                    .gap(px(8.0))
                                    .child(
                                        label(format!("{}", s.active_dpi()), 52.0, TEXT)
                                            .font_weight(FontWeight::BOLD)
                                            .line_height(px(56.0)),
                                    )
                                    .child(
                                        label("DPI", 14.0, TEXT_3)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .pb(px(9.0)),
                                    ),
                            ),
                    )
                    .child(
                        button("ov-fine-tune", "Fine tune  →", ButtonKind::Ghost).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.set_studio_tab(StudioTab::Performance, cx)
                            }),
                        ),
                    ),
            )
            .child(segmented().w_full().children(chips));

        let cell_divider = || div().w(px(1.0)).flex_none().bg(HAIRLINE);
        let max_rate = dev.connection.max_polling_rate();
        let metrics = panel()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .child(metric(
                        "BATTERY",
                        dev.battery
                            .map(|b| format!("{b}%"))
                            .unwrap_or_else(|| "—".into()),
                        battery_status_line(dev),
                        battery_color(dev.battery, dev.charging, dev.online),
                        Some(battery_glyph(dev.battery, dev.charging, dev.online)),
                    ))
                    .child(cell_divider())
                    .child(metric(
                        "POLLING RATE",
                        format!("{} Hz", s.polling_rate_hz),
                        format!("Up to {max_rate} Hz on this link"),
                        TEXT,
                        None,
                    )),
            )
            .child(divider())
            .child(
                div()
                    .flex()
                    .child(metric(
                        "CONNECTION",
                        dev.connection.short_label(),
                        dev.connection.label(),
                        TEXT,
                        None,
                    ))
                    .child(cell_divider())
                    .child(metric(
                        "SENSOR",
                        format!("LOD {}", s.lod_label()),
                        format!(
                            "Motion Sync {}  ·  Debounce {} ms",
                            if s.motion_sync { "on" } else { "off" },
                            s.debounce_ms
                        ),
                        TEXT,
                        None,
                    )),
            );

        let profile_segments: Vec<AnyElement> = (0..4u8)
            .map(|p| {
                let id = dev.id.clone();
                segment(
                    ("ov-profile", p as usize),
                    format!("Profile {}", p + 1),
                    s.profile_index == p,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetProfile {
                            device_id: id.clone(),
                            profile: p,
                        },
                        cx,
                    )
                }))
                .into_any_element()
            })
            .collect();

        let profiles = panel().px(px(20.0)).py(px(16.0)).child(field(
            "Onboard profile",
            "Stored on the mouse — switches instantly, no software needed",
            segmented().w(px(400.0)).children(profile_segments),
        ));

        let notice = Self::battery_notice(dev).map(|(msg, tone)| {
            div()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(10.0))
                .bg(tone.alpha(0.08))
                .border_1()
                .border_color(tone.alpha(0.28))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(div().size(px(6.0)).rounded_full().bg(tone))
                .child(label(msg, 12.5, tone))
        });

        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(18.0))
            .child(hero)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .when_some(notice, |d, n| d.child(n))
                    .child(sensitivity)
                    .child(metrics)
                    .child(profiles),
            )
            .into_any_element()
    }

    fn performance(&self, dev: &DeviceState, cx: &mut Context<Self>) -> AnyElement {
        let s = &dev.settings;
        let active = s.active_dpi_index;
        let active_dpi = s.active_dpi();
        let (min_dpi, max_dpi) = (dev.sensor.min_dpi(), dev.sensor.max_dpi());
        let ratio = active_dpi.saturating_sub(min_dpi) as f32
            / max_dpi.saturating_sub(min_dpi).max(1) as f32;
        let max_rate = dev.connection.max_polling_rate();

        // DPI stage tiles.
        let tiles: Vec<AnyElement> = s
            .dpi_stages
            .iter()
            .take(s.active_stage_count())
            .enumerate()
            .map(|(i, st)| {
                let is_active = i == active;
                let c = stage_rgb(st.color);
                let id = dev.id.clone();
                div()
                    .id(("perf-stage", i))
                    .flex_1()
                    .h(px(78.0))
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .bg(if is_active { RAISED } else { WELL })
                    .border_1()
                    .border_color(if is_active {
                        ACCENT.alpha(0.6)
                    } else {
                        HAIRLINE
                    })
                    .when(!is_active, |d| {
                        d.cursor_pointer()
                            .hover(|st| st.bg(SURFACE).border_color(HAIRLINE_STRONG))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetActiveDpiStage {
                                device_id: id.clone(),
                                stage_index: i,
                            },
                            cx,
                        )
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .child(div().size(px(7.0)).rounded_full().bg(c))
                                    .child(eyebrow(format!("STAGE {}", i + 1))),
                            )
                            .when(is_active, |d| {
                                d.child(
                                    label("ACTIVE", 10.0, ACCENT).font_weight(FontWeight::SEMIBOLD),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(5.0))
                            .child(
                                label(
                                    format!("{}", st.x),
                                    20.0,
                                    if is_active { TEXT } else { TEXT_2 },
                                )
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(label("DPI", 11.0, TEXT_3).pb(px(3.0))),
                    )
                    .into_any_element()
            })
            .collect();

        let steps: [(&'static str, i32); 4] =
            [("−200", -200), ("−50", -50), ("+50", 50), ("+200", 200)];
        let step_buttons: Vec<AnyElement> = steps
            .into_iter()
            .enumerate()
            .map(|(i, (text, delta))| {
                button(("dpi-step", i), text, ButtonKind::Secondary)
                    .on_click(cx.listener(move |this, _, _, cx| this.adjust_active_dpi(delta, cx)))
                    .into_any_element()
            })
            .collect();

        let presets: Vec<AnyElement> = [400u32, 800, 1600, 3200, 6400, 12000]
            .into_iter()
            .filter(|p| *p <= max_dpi)
            .map(|preset| {
                segment(
                    ("dpi-preset", preset as usize),
                    format!("{preset}"),
                    active_dpi == preset,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.set_active_dpi_exact(preset, cx)))
                .into_any_element()
            })
            .collect();

        let dpi_section = section(
            "DPI stages",
            "Click a stage to make it active on the mouse, then fine-tune its sensitivity",
        )
        .child(div().flex().gap(px(10.0)).children(tiles))
        .child(divider())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(28.0))
                .child(
                    div()
                        .w(px(170.0))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(eyebrow(format!("STAGE {} SENSITIVITY", active + 1)))
                        .child(
                            div()
                                .flex()
                                .items_end()
                                .gap(px(6.0))
                                .child(
                                    label(format!("{active_dpi}"), 34.0, TEXT)
                                        .font_weight(FontWeight::BOLD),
                                )
                                .child(label("DPI", 12.0, TEXT_3).pb(px(7.0))),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(meter(ratio, ACCENT))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .child(label(format!("{min_dpi}"), 11.0, TEXT_4))
                                .child(label(format!("{max_dpi} max"), 11.0, TEXT_4)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(16.0))
                                .child(div().flex().gap(px(6.0)).children(step_buttons))
                                .child(segmented().children(presets)),
                        ),
                ),
        );

        // Polling rate — every standard rate is shown; ones the current link
        // can't sustain are dimmed and inert.
        let supported = dev.supported_polling_rates();
        let rates: Vec<AnyElement> = [125u32, 250, 500, 1000, 2000, 4000, 8000]
            .into_iter()
            .map(|hz| {
                let enabled = supported.contains(&hz);
                let id = dev.id.clone();
                segment(
                    ("rate", hz as usize),
                    hz_label(hz),
                    s.polling_rate_hz == hz,
                    enabled,
                )
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetPollingRate {
                                device_id: id.clone(),
                                hz,
                            },
                            cx,
                        )
                    }))
                })
                .into_any_element()
            })
            .collect();
        let polling_section = section(
            "Polling rate",
            format!(
                "Reports per second (Hz) · {} supports up to {max_rate} Hz",
                dev.connection.short_label()
            ),
        )
        .child(segmented().w_full().children(rates));

        // Power.
        let sleep_on = s.sleep_enabled;
        let sleep_secs = s.sleep_secs;
        let sleep_opts: Vec<AnyElement> = [
            (60u16, "1 min"),
            (180, "3 min"),
            (300, "5 min"),
            (600, "10 min"),
        ]
        .into_iter()
        .map(|(secs, text)| {
            let id = dev.id.clone();
            segment(
                ("sleep", secs as usize),
                text,
                sleep_on && sleep_secs == secs,
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.send(
                    DeviceCommand::SetSleep {
                        device_id: id.clone(),
                        enabled: true,
                        secs,
                    },
                    cx,
                )
            }))
            .into_any_element()
        })
        .collect();
        let power_section = section("Power", "Battery-saving idle behavior")
            .child(
                switch_field(
                    "perf-smart-sleep",
                    "Smart sleep",
                    "Put the mouse to sleep after it has been idle",
                    sleep_on,
                )
                .on_click({
                    let id = dev.id.clone();
                    cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetSleep {
                                device_id: id.clone(),
                                enabled: !sleep_on,
                                secs: sleep_secs.max(60),
                            },
                            cx,
                        )
                    })
                }),
            )
            .child(divider())
            .child(field(
                "Sleep timeout",
                if sleep_on {
                    "Idle time before sleeping"
                } else {
                    "Pick a timeout to re-enable smart sleep"
                },
                segmented().w(px(280.0)).children(sleep_opts),
            ));

        // Sensor.
        let toggle = |id: &'static str,
                      title: &'static str,
                      caption: &'static str,
                      on: bool,
                      make: fn(String, bool) -> DeviceCommand,
                      cx: &mut Context<Self>| {
            let dev_id = dev.id.clone();
            switch_field(id, title, caption, on).on_click(
                cx.listener(move |this, _, _, cx| this.send(make(dev_id.clone(), !on), cx)),
            )
        };
        let lod_opts: Vec<AnyElement> = [(0u8, "0.7 mm"), (1, "1.0 mm"), (2, "2.0 mm")]
            .into_iter()
            .map(|(level, text)| {
                let id = dev.id.clone();
                segment(("lod", level as usize), text, s.lod_level == level, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetLod {
                                device_id: id.clone(),
                                level,
                            },
                            cx,
                        )
                    }))
                    .into_any_element()
            })
            .collect();
        let sensor_section = section("Sensor", format!("{} motion tuning", dev.sensor.label()))
            .child(toggle(
                "perf-motion-sync",
                "Motion Sync",
                "Align sensor frames with USB polling for consistent tracking",
                s.motion_sync,
                |device_id, enabled| DeviceCommand::SetMotionSync { device_id, enabled },
                cx,
            ))
            .child(divider())
            .child(toggle(
                "perf-ripple",
                "Ripple Control",
                "Smooth micro-jitter at very high DPI",
                s.ripple_control,
                |device_id, enabled| DeviceCommand::SetRippleControl { device_id, enabled },
                cx,
            ))
            .child(divider())
            .child(toggle(
                "perf-angle-snap",
                "Angle Snapping",
                "Straighten near-horizontal and vertical strokes",
                s.angle_snapping,
                |device_id, enabled| DeviceCommand::SetAngleSnapping { device_id, enabled },
                cx,
            ))
            .child(divider())
            .child(field(
                "Lift-off distance",
                "Height at which tracking stops",
                segmented().w(px(250.0)).children(lod_opts),
            ));

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(dpi_section)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(18.0))
                            .child(polling_section)
                            .child(power_section),
                    )
                    .child(div().flex_1().min_w(px(0.0)).child(sensor_section)),
            )
            .into_any_element()
    }

    fn lighting_buttons(&self, dev: &DeviceState, cx: &mut Context<Self>) -> AnyElement {
        let s = &dev.settings;
        let led = stage_led(dev);

        let mapping = [
            ("Left button", "Primary click"),
            ("Right button", "Secondary click"),
            ("Wheel click", "Middle click"),
            ("Front side button", "Forward"),
            ("Rear side button", "Back"),
            ("DPI button", "Cycle DPI stages"),
        ];
        let mut buttons = section("Buttons", "Onboard default assignments stored on the mouse");
        for (i, (key, action)) in mapping.into_iter().enumerate() {
            if i > 0 {
                buttons = buttons.child(divider());
            }
            buttons = buttons.child(info_row(key, action).py(px(9.0)));
        }

        let debounce_opts: Vec<AnyElement> = [0u8, 2, 4, 8, 12]
            .into_iter()
            .map(|ms| {
                let id = dev.id.clone();
                segment(
                    ("debounce", ms as usize),
                    format!("{ms} ms"),
                    s.debounce_ms == ms,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetDebounceMs {
                            device_id: id.clone(),
                            ms,
                        },
                        cx,
                    )
                }))
                .into_any_element()
            })
            .collect();
        let response = section(
            "Click response",
            format!(
                "Debounce is {} ms · lower feels faster, higher prevents accidental double-clicks",
                s.debounce_ms
            ),
        )
        .child(segmented().w_full().children(debounce_opts));

        let mode = match s.dpi_led_mode {
            1 => "Steady",
            2 => "Breathing",
            _ => "Custom",
        };
        let mut stages = div().flex().flex_col();
        for (i, st) in s.dpi_stages.iter().take(s.active_stage_count()).enumerate() {
            let c = stage_rgb(st.color);
            let is_active = i == s.active_dpi_index;
            let (r, g, b) = st.color;
            if i > 0 {
                stages = stages.child(divider());
            }
            stages = stages.child(
                div()
                    .py(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .size(px(14.0))
                            .rounded(px(4.0))
                            .bg(c)
                            .when(is_active, |d| d.shadow(vec![glow(c, 0.6, 8.0, 0.0)])),
                    )
                    .child(label(format!("Stage {}", i + 1), 13.0, TEXT_2))
                    .when(is_active, |d| {
                        d.child(label("ACTIVE", 10.0, ACCENT).font_weight(FontWeight::SEMIBOLD))
                    })
                    .child(div().flex_1())
                    .child(
                        label(format!("{} DPI", st.x), 13.0, TEXT).font_weight(FontWeight::MEDIUM),
                    )
                    .child(div().w(px(72.0)).flex().justify_end().child(label(
                        format!("#{r:02X}{g:02X}{b:02X}"),
                        12.0,
                        TEXT_3,
                    ))),
            );
        }

        let lighting = section(
            "DPI indicator",
            "Stage colors and LED mode read from the mouse",
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(22.0))
                .child(
                    div()
                        .w(px(120.0))
                        .h(px(140.0))
                        .flex_none()
                        .rounded(px(12.0))
                        .bg(WELL)
                        .border_1()
                        .border_color(HAIRLINE)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mouse_art(0.6, led, dev.online && s.dpi_led_enabled)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(info_row(
                            "Indicator LED",
                            if s.dpi_led_enabled { "Enabled" } else { "Off" },
                        ))
                        .child(divider())
                        .child(info_row("Mode", mode))
                        .child(divider())
                        .child(info_row(
                            "Active stage",
                            format!("Stage {} · {} DPI", s.active_dpi_index + 1, s.active_dpi()),
                        )),
                ),
        )
        .child(divider())
        .child(stages);

        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(18.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(buttons)
                    .child(response),
            )
            .child(div().flex_1().min_w(px(0.0)).child(lighting))
            .into_any_element()
    }

    // ── Settings ────────────────────────────────────────────────────────────

    fn settings_toolbar(&self, snap: &Snapshot, cx: &mut Context<Self>) -> impl IntoElement {
        let back = match (self.settings_return, &snap.selected) {
            (Screen::Studio, Some(dev)) => format!("‹  {}", short_name(dev)),
            _ => "‹  Devices".to_string(),
        };
        toolbar()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        button("settings-back", back, ButtonKind::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx))),
                    )
                    .child(vdivider(20.0))
                    .child(label("Settings", 16.0, TEXT).font_weight(FontWeight::SEMIBOLD)),
            )
            .child(label(format!("GearApp v{CURRENT_VERSION}"), 11.5, TEXT_3))
    }

    fn settings_nav_item(
        &self,
        tab: SettingsTab,
        badge: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.settings_tab == tab;
        div()
            .id(("settings-nav", tab as usize))
            .h(px(34.0))
            .pl(px(12.0))
            .pr(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(8.0))
            .cursor_pointer()
            .text_size(px(13.0))
            .when(active, |d| {
                d.bg(RAISED)
                    .text_color(TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |d| {
                d.text_color(TEXT_2)
                    .hover(|s| s.bg(SURFACE).text_color(TEXT))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.set_settings_tab(tab, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(div().w(px(3.0)).h(px(14.0)).rounded_full().bg(if active {
                        ACCENT
                    } else {
                        CANVAS.alpha(0.0)
                    }))
                    .child(tab.label()),
            )
            .when(badge, |d| {
                d.child(div().size(px(7.0)).rounded_full().bg(ACCENT))
            })
    }

    fn settings_screen(&self, snap: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.settings_tab;
        let update_badge = snap.available_release().is_some();

        let nav = div()
            .w(px(220.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(eyebrow("PREFERENCES").px(px(12.0)).pb(px(8.0)))
            .child(self.settings_nav_item(SettingsTab::General, false, cx))
            .child(self.settings_nav_item(SettingsTab::Notifications, false, cx))
            .child(self.settings_nav_item(SettingsTab::Updates, update_badge, cx))
            .when(snap.selected.is_some(), |d| {
                d.child(eyebrow("DEVICE").px(px(12.0)).pt(px(20.0)).pb(px(8.0)))
                    .child(self.settings_nav_item(SettingsTab::DeviceInfo, false, cx))
            });

        let body = match tab {
            SettingsTab::General => self.settings_general(snap, cx),
            SettingsTab::Notifications => self.settings_notifications(snap, cx),
            SettingsTab::Updates => self.settings_updates(snap, cx),
            SettingsTab::DeviceInfo => match &snap.selected {
                Some(dev) => self.settings_device_info(dev, cx),
                None => self.settings_general(snap, cx),
            },
        };

        div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(32.0))
            .child(nav)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .max_w(px(720.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .pb(px(4.0))
                            .child(label(tab.label(), 20.0, TEXT).font_weight(FontWeight::SEMIBOLD))
                            .child(label(tab.blurb(), 12.5, TEXT_3)),
                    )
                    .child(body),
            )
            .into_any_element()
    }

    fn settings_general(&self, snap: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let s = &snap.settings;
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                group()
                    .child(
                        toggle_row(
                            "settings-launch-boot",
                            "Launch GearApp at login",
                            if cfg!(target_os = "macos") {
                                "Registers a macOS LaunchAgent in ~/Library/LaunchAgents"
                            } else {
                                "Registers a Windows startup entry (HKCU\\…\\Run)"
                            },
                            s.launch_at_login,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| core.toggle_launch_at_login(cx));
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "settings-start-min",
                            "Start minimized in the tray",
                            "When launched at login, start silently with --background",
                            s.start_minimized,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| core.toggle_start_minimized(cx));
                        })),
                    ),
            )
            .child(
                group().child(
                    toggle_row(
                        "settings-run-bg",
                        "Keep running in the background",
                        "Closing the window leaves GearApp in the menu bar / system tray so battery and DPI alerts keep working",
                        s.run_in_background,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.core.update(cx, |core, cx| core.toggle_run_in_background(cx));
                    })),
                ),
            )
            .into_any_element()
    }

    fn settings_notifications(&self, snap: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let s = &snap.settings;
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                group()
                    .child(
                        toggle_row(
                            "settings-low-bat",
                            "Low battery warnings",
                            "Alerts at 20%, 15%, 10% and 1% remaining",
                            s.low_battery_alert,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.low_battery_alert = !core.settings.low_battery_alert;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "settings-charge-alert",
                            "Charging status",
                            "When plugged in, fully charged (100%) or unplugged",
                            s.charging_alert,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.charging_alert = !core.settings.charging_alert;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "settings-dpi-alert",
                            "DPI changes",
                            "Show the new DPI when changed in GearApp or with the mouse's DPI button",
                            s.dpi_change_alert,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.dpi_change_alert = !core.settings.dpi_change_alert;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    ),
            )
            .child(label(
                "Each low-battery threshold alerts once and resets after charging. Alerts keep working while GearApp runs in the tray.",
                12.0,
                TEXT_3,
            ))
            .into_any_element()
    }

    fn settings_updates(&self, snap: &Snapshot, cx: &mut Context<Self>) -> AnyElement {
        let status = &snap.update_status;
        let (summary, tone) = match status {
            UpdateStatus::Idle => ("Not checked yet".to_string(), TEXT_3),
            UpdateStatus::Checking => ("Checking GitHub Releases…".into(), TEXT_2),
            UpdateStatus::UpToDate { checked_version } => (
                format!("Up to date · v{checked_version} is the latest"),
                POSITIVE,
            ),
            UpdateStatus::Available(r) => (format!("Version {} is available", r.version), ACCENT),
            UpdateStatus::Downloading { version } => (format!("Downloading v{version}…"), TEXT_2),
            UpdateStatus::InstalledRestarting { version } => {
                (format!("Installed v{version} — restarting…"), POSITIVE)
            }
            UpdateStatus::Error(err) => (err.clone(), CRITICAL),
        };
        let checking = matches!(
            status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        );

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                group()
                    .child(
                        div()
                            .px(px(18.0))
                            .py(px(16.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(20.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        label(format!("GearApp v{CURRENT_VERSION}"), 15.0, TEXT)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(label(summary, 12.0, tone)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        button(
                                            "settings-open-github",
                                            "Releases ↗",
                                            ButtonKind::Ghost,
                                        )
                                        .on_click(
                                            |_, _, _| {
                                                updater::open_url_in_browser(&format!(
                                                    "https://github.com/{GITHUB_REPO}/releases"
                                                ));
                                            },
                                        ),
                                    )
                                    .child(
                                        button(
                                            "settings-check-update",
                                            if checking { "Checking…" } else { "Check Now" },
                                            ButtonKind::Secondary,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.core.update(cx, |core, cx| {
                                                    core.trigger_update_check(cx)
                                                });
                                            }),
                                        ),
                                    )
                                    .when_some(snap.available_release(), |d, rel| {
                                        let text = format!("Install v{}", rel.version);
                                        d.child(
                                            button(
                                                "settings-install-update",
                                                text,
                                                ButtonKind::Primary,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    let r = rel.clone();
                                                    this.core.update(cx, |core, cx| {
                                                        core.trigger_update_install(r, cx);
                                                    });
                                                }),
                                            ),
                                        )
                                    }),
                            ),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "settings-auto-update",
                            "Check for updates automatically",
                            "Look for a newer release each time GearApp starts",
                            snap.settings.auto_check_updates,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.auto_check_updates =
                                    !core.settings.auto_check_updates;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    ),
            )
            .child(
                group()
                    .child(info_row("Repository", GITHUB_REPO).px(px(18.0)))
                    .child(divider())
                    .child(info_row("Release asset", updater::platform_asset_name()).px(px(18.0))),
            )
            .into_any_element()
    }

    fn settings_device_info(&self, dev: &DeviceState, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<(&'static str, String)> = vec![
            ("Model", dev.name.clone()),
            ("USB product", dev.product_name.clone()),
            ("Sensor", dev.sensor.label().to_string()),
            (
                "DPI range",
                format!("{} – {} DPI", dev.sensor.min_dpi(), dev.sensor.max_dpi()),
            ),
            ("Mouse firmware", dev.firmware.clone()),
            (
                "Receiver firmware",
                dev.dongle_firmware
                    .clone()
                    .unwrap_or_else(|| "N/A (wired)".into()),
            ),
            ("Connection", dev.connection.label().to_string()),
            ("Protocol", dev.protocol.to_string()),
            (
                "USB VID : PID",
                format!("{:04X} : {:04X}", dev.vendor_id, dev.product_id),
            ),
            (
                "CID / MID",
                dev.cid_mid
                    .map(|(c, m)| format!("CID {c} · MID {m}"))
                    .unwrap_or_else(|| "Unknown".into()),
            ),
            ("Serial / unique ID", dev.serial.clone()),
            (
                "Battery voltage",
                dev.voltage_mv
                    .map(|mv| format!("{:.2} V", mv as f32 / 1000.0))
                    .unwrap_or_else(|| "—".into()),
            ),
        ];

        let mut table = group().child(
            div()
                .px(px(18.0))
                .py(px(14.0))
                .flex()
                .items_center()
                .gap(px(14.0))
                .child(mouse_art(0.34, stage_led(dev), dev.online))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            label(dev.name.clone(), 15.0, TEXT).font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(label(dev.model_subtitle(), 12.0, TEXT_3)),
                )
                .child(
                    button(
                        "settings-device-refresh",
                        "↻  Re-read",
                        ButtonKind::Secondary,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_selected(cx))),
                ),
        );
        for (key, value) in rows {
            table = table
                .child(divider())
                .child(info_row(key, value).px(px(18.0)));
        }
        table.into_any_element()
    }
}

impl Render for GearAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = Snapshot::capture(self.core.read(cx));

        // The studio and device-info views need a device; fall back gracefully
        // when hardware disappears or demo mode ends.
        if snap.selected.is_none() {
            if self.screen == Screen::Studio {
                self.screen = Screen::Devices;
            }
            if self.settings_return == Screen::Studio {
                self.settings_return = Screen::Devices;
            }
            if self.settings_tab == SettingsTab::DeviceInfo {
                self.settings_tab = SettingsTab::General;
            }
        }

        let (header, body): (AnyElement, AnyElement) = match (self.screen, snap.selected.clone()) {
            (Screen::Studio, Some(dev)) => {
                let header = div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .child(self.studio_toolbar(&snap, &dev, cx))
                    .child(self.studio_tabs(&dev, cx))
                    .into_any_element();
                let body = match self.studio_tab {
                    StudioTab::Overview => self.overview(&dev, cx),
                    StudioTab::Performance => self.performance(&dev, cx),
                    StudioTab::LightingButtons => self.lighting_buttons(&dev, cx),
                };
                (header, body)
            }
            (Screen::Settings, _) => (
                self.settings_toolbar(&snap, cx).into_any_element(),
                self.settings_screen(&snap, cx),
            ),
            _ => (
                self.devices_toolbar(&snap, cx).into_any_element(),
                self.devices_screen(&snap, cx),
            ),
        };

        let banner = self.update_banner(&snap, cx);

        div()
            .size_full()
            .bg(CANVAS)
            .text_color(TEXT)
            .flex()
            .flex_col()
            .child(self.titlebar(&snap, window, cx))
            .child(header)
            .child(
                div()
                    .id("content-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(1120.0))
                            .mx_auto()
                            .px(px(28.0))
                            .pt(px(22.0))
                            .pb(px(28.0))
                            .flex()
                            .flex_col()
                            .gap(px(18.0))
                            .when_some(banner, |d, b| d.child(b))
                            .child(body),
                    ),
            )
            .child(self.status_bar(&snap))
    }
}

fn open_or_focus_main_window(cx: &mut App) {
    if let Some(handle) = cx.windows().into_iter().next() {
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        });
        return;
    }

    let core = cx.global::<CoreGlobal>().0.clone();
    let bounds = Bounds::centered(None, size(px(1240.0), px(820.0)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("GearApp".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(14.0), px(12.0))),
            }),
            ..Default::default()
        },
        move |_, cx| cx.new(|cx| GearAppView::new(core.clone(), cx)),
    )
    .detach_and_log_err(cx);
    cx.activate(true);
}

/// CLI hardware probe mode (`gearapp --probe`) to inspect real connected HID mice without launching GUI.
fn run_cli_probe() {
    println!("GearApp v{CURRENT_VERSION} — Real HID Hardware Probe");
    let api = match hidapi::HidApi::new() {
        Ok(api) => api,
        Err(err) => {
            eprintln!("Failed to initialize HID API: {err}");
            std::process::exit(1);
        }
    };

    let res = drivers::discover_all_devices(&api);
    println!("\nConnected ATK mice: {}", res.drivers.len());
    for drv in &res.drivers {
        let s = drv.state();
        println!("----------------------------------------");
        println!("Name:        {}", s.name);
        println!("USB Product: {}", s.product_name);
        println!("VID:PID:     {:04X}:{:04X}", s.vendor_id, s.product_id);
        println!("CID/MID:     {:?}", s.cid_mid);
        println!("Sensor:      {}", s.sensor.label());
        println!(
            "Connection:  {} (online={})",
            s.connection.label(),
            s.online
        );
        println!(
            "Battery:     {:?}% (charging={}, voltage={:?} mV)",
            s.battery, s.charging, s.voltage_mv
        );
        println!(
            "Firmware:    mouse={}, dongle={:?}, serial={}",
            s.firmware, s.dongle_firmware, s.serial
        );
        println!(
            "Polling:     {} Hz | Profile: {} | LOD: {} | Debounce: {}ms",
            s.settings.polling_rate_hz,
            s.settings.profile_index + 1,
            s.settings.lod_label(),
            s.settings.debounce_ms
        );
        println!(
            "Tuning:      motion_sync={} ripple={} angle_snap={} sleep={} ({}s)",
            s.settings.motion_sync,
            s.settings.ripple_control,
            s.settings.angle_snapping,
            s.settings.sleep_enabled,
            s.settings.sleep_secs
        );
        println!(
            "DPI active:  Stage {}/{} = {} DPI",
            s.settings.active_dpi_index + 1,
            s.settings.active_stage_count(),
            s.settings.active_dpi()
        );
        for (i, st) in s
            .settings
            .dpi_stages
            .iter()
            .take(s.settings.active_stage_count())
            .enumerate()
        {
            println!(
                "  Stage {}: {}x{} DPI (RGB #{:02X}{:02X}{:02X})",
                i + 1,
                st.x,
                st.y,
                st.color.0,
                st.color.1,
                st.color.2
            );
        }
    }

    if !res.blocked.is_empty() {
        println!(
            "\nDetected ATK hardware blocked by OS permissions ({}):",
            res.blocked.len()
        );
        for b in &res.blocked {
            println!(
                "  - {} ({:04X}:{:04X}, {}): {}",
                b.product_name, b.vendor_id, b.product_id, b.protocol, b.reason
            );
            if b.is_permission_error {
                println!(
                    "    Fix on macOS: System Settings -> Privacy & Security -> Input Monitoring -> allow your terminal / GearApp, then re-run."
                );
            }
        }
    }
}

fn main() {
    updater::cleanup_old_binary();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--probe") {
        run_cli_probe();
        return;
    }

    let start_in_background = args.iter().any(|a| a == "--background");

    let app = application();
    app.on_reopen(|cx| {
        open_or_focus_main_window(cx);
    });

    app.run(move |cx: &mut App| {
        cx.set_app_identity("com.dino.gearapp", "GearApp");

        let core = cx.new(GearCore::new);
        cx.set_global(CoreGlobal(core));

        cx.on_window_closed(|cx, _| {
            let core = cx.global::<CoreGlobal>().0.read(cx);
            let should_quit = core.force_quit || !core.settings.run_in_background;
            if should_quit && cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        if !start_in_background {
            open_or_focus_main_window(cx);
        }
    });
}
