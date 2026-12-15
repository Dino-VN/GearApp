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
    App, Bounds, Context, Entity, FontWeight, Global, IntoElement, Render, SharedString,
    SystemNotification, Window, WindowBounds, WindowControlArea, WindowOptions, div, point,
    prelude::*, px, rgb, size,
};
use gpui_platform::application;
use hid_worker::{HidEvent, HidWorker};
use settings::AppSettings;
use theme::*;
use tray::{GearTray, TrayAction};
use updater::{CURRENT_VERSION, GITHUB_REPO, ReleaseInfo, UpdateStatus};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Performance,
    Controls,
    Lighting,
    Firmware,
    Settings,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Performance => "Performance",
            Self::Controls => "Controls",
            Self::Lighting => "Lighting",
            Self::Firmware => "Firmware",
            Self::Settings => "Settings",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => "Live hardware status, battery & quick controls",
            Self::Performance => "Tune DPI stages, polling rate, LOD and sensor behavior",
            Self::Controls => "Onboard button layout & debounce configuration",
            Self::Lighting => "DPI stage indicator colors & illumination status",
            Self::Firmware => "Live device identity, receiver & firmware details",
            Self::Settings => "Boot startup, background tray mode, notifications & auto-update",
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
                    } else if dev.charging
                        && battery >= 100
                        && prev_bat.is_some_and(|b| b < 100)
                    {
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

pub struct GearAppView {
    core: Entity<GearCore>,
    page: Page,
}

impl GearAppView {
    fn new(core: Entity<GearCore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        Self {
            core,
            page: Page::Overview,
        }
    }

    fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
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
        self.core.update(cx, |core, cx| {
            core.dispatch_command(
                DeviceCommand::SetStageDpi {
                    device_id: dev.id,
                    stage_index: stage,
                    dpi: next,
                },
                cx,
            );
        });
    }

    fn set_active_dpi_exact(&mut self, dpi: u32, cx: &mut Context<Self>) {
        let dev = self.core.read(cx).selected_device().cloned();
        let Some(dev) = dev else {
            return;
        };
        let stage = dev.settings.active_dpi_index;
        self.core.update(cx, |core, cx| {
            core.dispatch_command(
                DeviceCommand::SetStageDpi {
                    device_id: dev.id,
                    stage_index: stage,
                    dpi,
                },
                cx,
            );
        });
    }

    fn battery_notice(device: &DeviceState) -> Option<(&'static str, gpui::Rgba)> {
        if !device.online {
            return Some(("Mouse is sleeping · move mouse to wake & sync", MUTED));
        }
        if device.charging {
            return None;
        }
        let battery = device.battery?;
        match battery {
            0..=1 => Some(("Critical battery (1%) · connect charger now", RED)),
            2..=10 => Some(("Very low battery · ≤10% remaining", RED)),
            11..=15 => Some(("Low battery · ≤15% remaining", ORANGE)),
            16..=20 => Some(("Battery getting low · ≤20% remaining", ORANGE)),
            _ => None,
        }
    }

    fn titlebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let device_title = self
            .core
            .read(cx)
            .selected_device()
            .map(|d| format!("GearApp  ·  {}", d.name))
            .unwrap_or_else(|| "GearApp".to_string());

        div()
            .w_full()
            .h(px(38.0))
            .bg(PANEL)
            .border_b_1()
            .border_color(BORDER)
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
                        px(78.0)
                    } else {
                        px(14.0)
                    })
                    .child(
                        div()
                            .size(px(18.0))
                            .rounded(px(5.0))
                            .bg(ACCENT)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(BG)
                            .child("G"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(MUTED)
                            .child(device_title),
                    ),
            )
            .when(!cfg!(target_os = "macos"), |this| {
                this.child(self.window_controls(window, cx))
            })
    }

    fn window_controls(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let maximized = window.is_maximized();
        let run_in_bg = self.core.read(cx).settings.run_in_background;
        div()
            .h_full()
            .flex()
            .items_center()
            .child(
                div()
                    .id("win-btn-min")
                    .w(px(46.0))
                    .h_full()
                    .window_control_area(WindowControlArea::Min)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(MUTED)
                    .hover(|s| s.bg(PANEL_HOVER).text_color(TEXT))
                    .on_click(|_, window, _| window.minimize_window())
                    .child("—"),
            )
            .child(
                div()
                    .id("win-btn-max")
                    .w(px(46.0))
                    .h_full()
                    .window_control_area(WindowControlArea::Max)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(MUTED)
                    .hover(|s| s.bg(PANEL_HOVER).text_color(TEXT))
                    .on_click(|_, window, _| window.zoom_window())
                    .child(if maximized { "❐" } else { "□" }),
            )
            .child(
                div()
                    .id("win-btn-close")
                    .w(px(46.0))
                    .h_full()
                    .window_control_area(WindowControlArea::Close)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(MUTED)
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

    fn nav_button(
        &self,
        label: &'static str,
        page: Page,
        icon: &'static str,
        badge: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.page == page;
        div()
            .id(SharedString::from(format!("nav-{label}")))
            .w_full()
            .h(px(38.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded_md()
            .cursor_pointer()
            .when(active, |this| this.bg(ACCENT_DARK))
            .when(!active, |this| this.hover(|s| s.bg(PANEL_HOVER)))
            .on_click(cx.listener(move |this, _, _, cx| this.set_page(page, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(11.0))
                    .child(
                        div()
                            .w(px(18.0))
                            .text_base()
                            .text_color(if active { ACCENT } else { MUTED })
                            .child(icon),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active { TEXT } else { MUTED })
                            .child(label),
                    ),
            )
            .when_some(badge, |this, text| {
                this.child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded_full()
                        .bg(ACCENT)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(BG)
                        .child(text),
                )
            })
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let core = self.core.read(cx);
        let devices = core.active_devices().to_vec();
        let blocked = core.blocked_devices.clone();
        let scanning = core.scanning;
        let has_real = !core.real_devices.is_empty();
        let demo_mode = core.demo_mode;
        let selected_id = core.selected_device().map(|d| d.id.clone());
        let has_update = matches!(core.update_status, UpdateStatus::Available(_));
        let bg_enabled = core.settings.run_in_background;

        div()
            .w(px(268.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(PANEL)
            .border_r_1()
            .border_color(BORDER)
            .p(px(18.0))
            .gap(px(6.0))
            .child(
                div()
                    .h(px(46.0))
                    .flex()
                    .items_center()
                    .gap(px(11.0))
                    .mb(px(12.0))
                    .child(
                        div()
                            .size(px(34.0))
                            .rounded_lg()
                            .bg(ACCENT)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_color(BG)
                                    .font_weight(FontWeight::BOLD)
                                    .child("G"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(TEXT)
                                    .child("GearApp"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(DIM)
                                    .child(format!("v{CURRENT_VERSION} · GEAR HUB")),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(4.0))
                    .mb(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(DIM)
                            .child("MY DEVICES"),
                    )
                    .child(
                        div()
                            .id("rescan-sidebar")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded_md()
                            .bg(PANEL_RAISED)
                            .border_1()
                            .border_color(BORDER)
                            .cursor_pointer()
                            .hover(|s| s.bg(PANEL_HOVER))
                            .text_xs()
                            .text_color(ACCENT)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.scanning = true;
                                    core.status_banner =
                                        Some(("Scanning USB / HID devices...".into(), false));
                                    core.worker.send(DeviceCommand::RescanAll);
                                    cx.notify();
                                });
                            }))
                            .child(if scanning { "Scanning..." } else { "↻ Rescan" }),
                    ),
            )
            .child(self.device_square_grid(&devices, &blocked, selected_id.as_deref(), scanning, cx))
            .child(div().h(px(12.0)))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(DIM)
                    .px(px(4.0))
                    .mb(px(3.0))
                    .child("DEVICE & APP"),
            )
            .child(self.nav_button("Overview", Page::Overview, "⌂", None, cx))
            .child(self.nav_button("Performance", Page::Performance, "◈", None, cx))
            .child(self.nav_button("Controls", Page::Controls, "⌘", None, cx))
            .child(self.nav_button("Lighting", Page::Lighting, "✦", None, cx))
            .child(self.nav_button("Firmware", Page::Firmware, "↻", None, cx))
            .child(self.nav_button(
                "Settings",
                Page::Settings,
                "⚙",
                if has_update { Some("NEW") } else { None },
                cx,
            ))
            .child(div().flex_1())
            .child(
                div()
                    .w_full()
                    .rounded_lg()
                    .bg(BG)
                    .border_1()
                    .border_color(BORDER)
                    .p(px(11.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if has_real {
                                ACCENT
                            } else if !blocked.is_empty() || demo_mode {
                                ORANGE
                            } else {
                                MUTED
                            })
                            .child(if has_real {
                                "● Real HID Connected"
                            } else if !blocked.is_empty() {
                                "⚠ Hardware Found · Grant HID"
                            } else if demo_mode {
                                "● Demo Preview Active"
                            } else {
                                "○ Waiting for Hardware"
                            }),
                    )
                    .child(div().text_xs().text_color(DIM).child(if bg_enabled {
                        "Tray background mode: ON"
                    } else {
                        "Tray background mode: OFF"
                    })),
            )
    }

    /// Square tile device selector grid (Logitech G HUB style).
    fn device_square_grid(
        &self,
        devices: &[DeviceState],
        blocked: &[BlockedDevice],
        selected_id: Option<&str>,
        scanning: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if devices.is_empty() && !blocked.is_empty() {
            let tiles: Vec<_> = blocked
                .iter()
                .enumerate()
                .map(|(idx, b)| {
                    div()
                        .id(SharedString::from(format!("blocked-tile-{idx}")))
                        .h(px(108.0))
                        .rounded_xl()
                        .bg(ORANGE.alpha(0.10))
                        .border_1()
                        .border_color(ORANGE.alpha(0.5))
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .size(px(28.0))
                                        .rounded_lg()
                                        .bg(ORANGE.alpha(0.18))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_sm()
                                        .text_color(ORANGE)
                                        .child("⚠"),
                                )
                                .child(div().text_xs().text_color(ORANGE).child("HID")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(TEXT)
                                        .child(b.product_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(ORANGE)
                                        .child("Grant access"),
                                ),
                        )
                        .into_any_element()
                })
                .collect();

            return div()
                .grid()
                .grid_cols(2)
                .gap(px(8.0))
                .children(tiles)
                .into_any_element();
        }

        if devices.is_empty() {
            return div()
                .w_full()
                .h(px(104.0))
                .rounded_xl()
                .bg(BG)
                .border_1()
                .border_color(BORDER)
                .p(px(12.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .child(div().text_lg().text_color(DIM).child("⌁"))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(MUTED)
                        .child(if scanning {
                            "Scanning devices..."
                        } else {
                            "No mouse connected"
                        }),
                )
                .into_any_element();
        }

        let tiles: Vec<_> = devices
            .iter()
            .enumerate()
            .map(|(i, dev)| {
                let active = selected_id == Some(dev.id.as_str());
                self.device_square_tile(dev, i, active, cx).into_any_element()
            })
            .collect();

        div()
            .grid()
            .grid_cols(2)
            .gap(px(8.0))
            .children(tiles)
            .into_any_element()
    }

    fn device_square_tile(
        &self,
        dev: &DeviceState,
        index: usize,
        active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dev_id = dev.id.clone();

        let bat_badge = if !dev.online {
            "☾".to_string()
        } else if dev.charging {
            match dev.battery {
                Some(b) => format!("⚡{b}%"),
                None => "⚡".to_string(),
            }
        } else {
            match dev.battery {
                Some(b) => format!("{b}%"),
                None => "●".to_string(),
            }
        };

        let badge_color = if !dev.online {
            DIM
        } else if dev.charging {
            ACCENT
        } else if dev.battery.is_some_and(|b| b <= 10) {
            RED
        } else if dev.battery.is_some_and(|b| b <= 20) {
            ORANGE
        } else {
            ACCENT
        };

        let short_name = dev
            .name
            .strip_prefix("ATK ")
            .unwrap_or(&dev.name)
            .to_string();

        let stage_color = dev
            .settings
            .dpi_stages
            .get(dev.settings.active_dpi_index)
            .map(|s| {
                let (r, g, b) = s.color;
                gpui::Rgba {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                }
            })
            .unwrap_or(ACCENT);

        div()
            .id(SharedString::from(format!("device-tile-{index}")))
            .h(px(110.0))
            .rounded_xl()
            .p(px(10.0))
            .cursor_pointer()
            .border_1()
            .border_color(if active { ACCENT } else { BORDER })
            .bg(if active { ACCENT_DARK } else { PANEL_RAISED })
            .when(!active, |this| this.hover(|s| s.bg(PANEL_HOVER)))
            .flex()
            .flex_col()
            .justify_between()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.core.update(cx, |core, cx| {
                    core.selected_device_id = Some(dev_id.clone());
                    core.refresh_tray_tooltip();
                    cx.notify();
                });
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .size(px(28.0))
                            .rounded_lg()
                            .bg(if active { BG } else { rgb(0x202630) })
                            .border_1()
                            .border_color(if active { ACCENT.alpha(0.5) } else { BORDER })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .w(px(10.0))
                                    .h(px(15.0))
                                    .rounded(px(5.0))
                                    .bg(rgb(0x2c3442))
                                    .border_1()
                                    .border_color(if dev.online { stage_color } else { DIM }),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(badge_color)
                            .child(bat_badge),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(TEXT)
                            .child(short_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if active { ACCENT } else { MUTED })
                            .child(dev.connection.short_label()),
                    ),
            )
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let core = self.core.read(cx);
        let sync_label = core
            .selected_device()
            .map(|d| d.last_synced_label.clone())
            .unwrap_or_else(|| {
                if core.scanning {
                    "Scanning HID...".into()
                } else {
                    "No device".into()
                }
            });
        let active_id = core.selected_device().map(|d| d.id.clone());
        let is_real = !core.real_devices.is_empty();

        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .pb(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(TEXT)
                            .child(self.page.title()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(MUTED)
                            .child(self.page.subtitle()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded_full()
                            .bg(PANEL)
                            .border_1()
                            .border_color(BORDER)
                            .text_xs()
                            .text_color(if is_real { ACCENT } else { MUTED })
                            .child(sync_label),
                    )
                    .child(
                        div()
                            .id("header-sync")
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded_md()
                            .bg(PANEL_RAISED)
                            .border_1()
                            .border_color(BORDER)
                            .cursor_pointer()
                            .hover(|s| s.bg(PANEL_HOVER))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(TEXT)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    if let Some(id) = &active_id {
                                        if !core.real_devices.is_empty() {
                                            core.worker.send(DeviceCommand::RefreshDevice {
                                                device_id: id.clone(),
                                            });
                                            return;
                                        }
                                    }
                                    core.scanning = true;
                                    core.worker.send(DeviceCommand::RescanAll);
                                    cx.notify();
                                });
                            }))
                            .child("↻ Sync"),
                    ),
            )
    }

    fn update_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let release = match &self.core.read(cx).update_status {
            UpdateStatus::Available(r) => Some(r.clone()),
            _ => None,
        };

        let Some(release) = release else {
            return div().h(px(0.0)).into_any_element();
        };

        let rel_install = release.clone();
        let rel_url = release.html_url.clone();

        div()
            .w_full()
            .mb(px(12.0))
            .rounded_lg()
            .bg(ACCENT.alpha(0.10))
            .border_1()
            .border_color(ACCENT.alpha(0.45))
            .px(px(14.0))
            .py(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(ACCENT)
                            .child(format!(
                                "Update available: GearApp v{} (current v{CURRENT_VERSION})",
                                release.version
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(MUTED)
                            .child("Download & install automatically from GitHub Releases."),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("banner-install-update")
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded_md()
                            .bg(ACCENT)
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(BG)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let r = rel_install.clone();
                                this.core.update(cx, |core, cx| {
                                    core.trigger_update_install(r, cx);
                                });
                            }))
                            .child("Update & Restart"),
                    )
                    .child(
                        div()
                            .id("banner-open-release")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded_md()
                            .bg(PANEL_RAISED)
                            .border_1()
                            .border_color(BORDER)
                            .cursor_pointer()
                            .text_xs()
                            .text_color(TEXT)
                            .on_click(move |_, _, _| updater::open_url_in_browser(&rel_url))
                            .child("Release Notes ↗"),
                    ),
            )
            .into_any_element()
    }

    fn status_toast(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.core.read(cx).status_banner {
            Some((msg, is_error)) => {
                let color = if *is_error { RED } else { ACCENT };
                div()
                    .w_full()
                    .mb(px(12.0))
                    .rounded_lg()
                    .bg(color.alpha(0.10))
                    .border_1()
                    .border_color(color.alpha(0.35))
                    .px(px(14.0))
                    .py(px(8.0))
                    .text_xs()
                    .text_color(color)
                    .child(msg.clone())
                    .into_any_element()
            }
            None => div().h(px(0.0)).into_any_element(),
        }
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (blocked_first, scanning) = {
            let core = self.core.read(cx);
            (core.blocked_devices.first().cloned(), core.scanning)
        };

        if let Some(blocked) = blocked_first {
            return div()
                .w_full()
                .rounded_xl()
                .bg(PANEL)
                .border_1()
                .border_color(ORANGE.alpha(0.45))
                .p(px(32.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.0))
                .child(
                    div()
                        .size(px(64.0))
                        .rounded_full()
                        .bg(ORANGE.alpha(0.14))
                        .border_1()
                        .border_color(ORANGE.alpha(0.5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_2xl()
                        .text_color(ORANGE)
                        .child("⚠"),
                )
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(TEXT)
                        .child(format!("Detected: {}", blocked.product_name)),
                )
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(PANEL_RAISED)
                        .border_1()
                        .border_color(BORDER)
                        .text_xs()
                        .text_color(ACCENT)
                        .child(format!(
                            "{} · VID {:04X} : PID {:04X}",
                            blocked.protocol, blocked.vendor_id, blocked.product_id
                        )),
                )
                .child(
                    div()
                        .max_w(px(520.0))
                        .text_center()
                        .text_sm()
                        .text_color(MUTED)
                        .child(if blocked.is_permission_error {
                            "macOS blocked opening the mouse HID interface (Input Monitoring permission required). Enable GearApp or Terminal in System Settings → Privacy & Security → Input Monitoring, then relaunch."
                        } else {
                            "The mouse was found on USB, but another driver or OS policy prevented opening the HID interface."
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(12.0))
                        .mt(px(8.0))
                        .child(
                            div()
                                .id("grant-input-monitoring")
                                .px(px(18.0))
                                .py(px(10.0))
                                .rounded_lg()
                                .bg(ACCENT)
                                .cursor_pointer()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(BG)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    request_hid_permission_macos();
                                    this.core.update(cx, |core, cx| {
                                        core.status_banner = Some((
                                            "Opened macOS Input Monitoring settings. Toggle access ON, then relaunch GearApp."
                                                .into(),
                                            false,
                                        ));
                                        cx.notify();
                                    });
                                }))
                                .child("Grant Input Monitoring"),
                        )
                        .child(
                            div()
                                .id("blocked-rescan")
                                .px(px(18.0))
                                .py(px(10.0))
                                .rounded_lg()
                                .bg(PANEL_RAISED)
                                .border_1()
                                .border_color(BORDER)
                                .cursor_pointer()
                                .hover(|s| s.bg(PANEL_HOVER))
                                .text_sm()
                                .text_color(TEXT)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.scanning = true;
                                        core.worker.send(DeviceCommand::RescanAll);
                                        cx.notify();
                                    });
                                }))
                                .child("↻ Rescan HID"),
                        )
                        .child(
                            div()
                                .id("blocked-demo")
                                .px(px(18.0))
                                .py(px(10.0))
                                .rounded_lg()
                                .bg(PANEL_RAISED)
                                .border_1()
                                .border_color(BORDER)
                                .cursor_pointer()
                                .hover(|s| s.bg(PANEL_HOVER))
                                .text_sm()
                                .text_color(MUTED)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.core.update(cx, |core, cx| {
                                        core.demo_mode = true;
                                        core.selected_device_id =
                                            core.demo_devices.first().map(|d| d.id.clone());
                                        cx.notify();
                                    });
                                }))
                                .child("Preview Demo UI"),
                        ),
                );
        }

        div()
            .w_full()
            .rounded_xl()
            .bg(PANEL)
            .border_1()
            .border_color(BORDER)
            .p(px(36.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.0))
            .child(
                div()
                    .size(px(64.0))
                    .rounded_full()
                    .bg(PANEL_RAISED)
                    .border_1()
                    .border_color(BORDER)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_2xl()
                    .text_color(ACCENT)
                    .child("⌁"),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .text_color(TEXT)
                    .child(if scanning {
                        "Scanning for ATK mice..."
                    } else {
                        "No ATK / VXE mouse detected"
                    }),
            )
            .child(
                div()
                    .max_w(px(460.0))
                    .text_center()
                    .text_sm()
                    .text_color(MUTED)
                    .child("Connect your ATK 2.4 GHz dongle or USB-C cable and move the mouse to wake it. On macOS, grant Input Monitoring permission if prompted."),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .mt(px(8.0))
                    .child(
                        div()
                            .id("empty-rescan")
                            .px(px(18.0))
                            .py(px(10.0))
                            .rounded_lg()
                            .bg(ACCENT)
                            .cursor_pointer()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(BG)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.scanning = true;
                                    core.worker.send(DeviceCommand::RescanAll);
                                    cx.notify();
                                });
                            }))
                            .child("↻ Rescan HID Devices"),
                    )
                    .child(
                        div()
                            .id("empty-demo")
                            .px(px(18.0))
                            .py(px(10.0))
                            .rounded_lg()
                            .bg(PANEL_RAISED)
                            .border_1()
                            .border_color(BORDER)
                            .cursor_pointer()
                            .hover(|s| s.bg(PANEL_HOVER))
                            .text_sm()
                            .text_color(TEXT)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.demo_mode = true;
                                    core.selected_device_id =
                                        core.demo_devices.first().map(|d| d.id.clone());
                                    cx.notify();
                                });
                            }))
                            .child("Preview Demo UI"),
                    ),
            )
    }

    fn card(&self, title: &'static str, body: impl IntoElement) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .rounded_xl()
            .bg(PANEL)
            .border_1()
            .border_color(BORDER)
            .p(px(18.0))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(TEXT)
                    .child(title),
            )
            .child(body)
    }

    fn battery_card(&self, device: &DeviceState) -> impl IntoElement {
        let battery = device.battery;
        let charging = device.charging;
        let ring_color = if !device.online {
            DIM
        } else if charging {
            ACCENT
        } else {
            match battery.unwrap_or(100) {
                0..=10 => RED,
                11..=20 => ORANGE,
                _ => ACCENT,
            }
        };

        let percent_label = match battery {
            Some(b) => format!("{b}%"),
            None => "—".into(),
        };

        let voltage_text = device
            .voltage_mv
            .map(|mv| format!(" · {:.2} V", mv as f32 / 1000.0))
            .unwrap_or_default();

        let primary_status = if !device.online {
            "Mouse is sleeping".to_string()
        } else if charging {
            if battery == Some(100) {
                "Fully charged · USB-C power".to_string()
            } else {
                format!("Charging now{voltage_text}")
            }
        } else {
            match battery {
                Some(b) if b <= 10 => format!("Charge immediately{voltage_text}"),
                Some(b) if b <= 20 => format!("Battery low{voltage_text}"),
                Some(_) => format!("On battery{voltage_text}"),
                None => "Reading battery...".to_string(),
            }
        };

        let notice = match Self::battery_notice(device) {
            Some((message, color)) => div()
                .w_full()
                .rounded_md()
                .bg(color.alpha(0.12))
                .px(px(10.0))
                .py(px(7.0))
                .text_xs()
                .text_color(color)
                .child(format!("⚠  {message}"))
                .into_any_element(),
            None => div().h(px(0.0)).into_any_element(),
        };

        self.card(
            "Battery",
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(18.0))
                        .child(
                            div()
                                .size(px(68.0))
                                .rounded_full()
                                .border_3()
                                .border_color(ring_color)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(TEXT)
                                        .child(percent_label),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(TEXT)
                                        .child(primary_status),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(MUTED)
                                        .child(device.connection.label()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if charging { ACCENT } else { ring_color })
                                        .child(if charging {
                                            "⚡ USB-C charging active"
                                        } else if device.online {
                                            "● Live telemetry"
                                        } else {
                                            "☾ Wake mouse to update"
                                        }),
                                ),
                        ),
                )
                .child(notice)
                .child(
                    div()
                        .text_xs()
                        .text_color(DIM)
                        .child("Auto alerts: 20% · 15% · 10% · 1% · Charging state"),
                ),
        )
    }

    fn mouse_card(&self, device: &DeviceState) -> impl IntoElement {
        let stage_color = device
            .settings
            .dpi_stages
            .get(device.settings.active_dpi_index)
            .map(|s| {
                let (r, g, b) = s.color;
                gpui::Rgba {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                }
            })
            .unwrap_or(ACCENT);

        let fw_line = match &device.dongle_firmware {
            Some(dfw) => format!("Mouse FW {} · Dongle FW {}", device.firmware, dfw),
            None => format!("Firmware {}", device.firmware),
        };

        div()
            .h_full()
            .min_h(px(236.0))
            .rounded_xl()
            .bg(PANEL)
            .border_1()
            .border_color(BORDER)
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(TEXT)
                            .child(device.name.clone()),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded_full()
                            .bg(if device.online {
                                ACCENT_DARK
                            } else {
                                PANEL_RAISED
                            })
                            .text_xs()
                            .text_color(if device.online { ACCENT } else { MUTED })
                            .child(device.connection.short_label()),
                    ),
            )
            .child(
                div().flex_1().flex().items_center().justify_center().child(
                    div()
                        .w(px(116.0))
                        .h(px(154.0))
                        .rounded(px(56.0))
                        .bg(rgb(0x222832))
                        .border_2()
                        .border_color(if device.online {
                            rgb(0x3a4351)
                        } else {
                            BORDER
                        })
                        .flex()
                        .flex_col()
                        .items_center()
                        .pt(px(14.0))
                        .gap(px(10.0))
                        .child(
                            div()
                                .w(px(10.0))
                                .h(px(30.0))
                                .rounded_full()
                                .bg(rgb(0x141820))
                                .border_1()
                                .border_color(stage_color),
                        )
                        .child(
                            div()
                                .size(px(8.0))
                                .rounded_full()
                                .bg(if device.online { stage_color } else { DIM }),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(MUTED)
                            .child(device.model_subtitle()),
                    )
                    .child(div().text_xs().text_color(DIM).child(fw_line)),
            )
    }

    fn stat_card(
        &self,
        id: &'static str,
        title: &'static str,
        value: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        color: gpui::Rgba,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .rounded_xl()
            .bg(PANEL)
            .border_1()
            .border_color(BORDER)
            .p(px(18.0))
            .cursor_pointer()
            .hover(|s| s.bg(PANEL_RAISED))
            .on_click(cx.listener(|this, _, _, cx| this.set_page(Page::Performance, cx)))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(TEXT)
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .child(value.into()),
                    )
                    .child(div().text_xs().text_color(MUTED).child(hint.into())),
            )
    }

    fn overview(&self, device: &DeviceState, cx: &mut Context<Self>) -> impl IntoElement {
        let stage_num = device.settings.active_dpi_index + 1;
        let stage_total = device.settings.active_stage_count();

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap(px(16.0))
                    .child(self.mouse_card(device))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(self.battery_card(device))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(16.0))
                                    .child(self.stat_card(
                                        "stat-dpi",
                                        "DPI",
                                        format!("{}", device.settings.active_dpi()),
                                        format!("Stage {stage_num}/{stage_total} · Click to tune"),
                                        ACCENT,
                                        cx,
                                    ))
                                    .child(self.stat_card(
                                        "stat-polling",
                                        "Polling rate",
                                        format!("{} Hz", device.settings.polling_rate_hz),
                                        format!(
                                            "LOD {} · {} ms debounce",
                                            device.settings.lod_label(),
                                            device.settings.debounce_ms
                                        ),
                                        BLUE,
                                        cx,
                                    )),
                            ),
                    ),
            )
            .child(self.profile_strip(device, cx))
            .child(self.quick_settings(device, cx))
    }

    fn profile_strip(&self, device: &DeviceState, cx: &mut Context<Self>) -> impl IntoElement {
        let labels = ["Profile 1", "Profile 2", "Profile 3", "Profile 4"];
        let dev_id = device.id.clone();
        let active_profile = device.settings.profile_index;

        div()
            .rounded_xl()
            .bg(PANEL)
            .border_1()
            .border_color(BORDER)
            .p(px(18.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(TEXT)
                            .child("Onboard Profiles"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(DIM)
                            .child("Stored directly in mouse EEPROM"),
                    ),
            )
            .child(div().flex_1())
            .children(labels.into_iter().enumerate().map(|(idx, label)| {
                let active = active_profile as usize == idx;
                let id_for_click = dev_id.clone();
                div()
                    .id(SharedString::from(format!("profile-{idx}")))
                    .px(px(13.0))
                    .py(px(8.0))
                    .rounded_md()
                    .cursor_pointer()
                    .when(active, |this| this.bg(ACCENT_DARK))
                    .when(!active, |this| this.hover(|s| s.bg(PANEL_HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = id_for_click.clone();
                        this.core.update(cx, |core, cx| {
                            core.dispatch_command(
                                DeviceCommand::SetProfile {
                                    device_id: id,
                                    profile: idx as u8,
                                },
                                cx,
                            );
                        });
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active { ACCENT } else { MUTED })
                            .child(label),
                    )
            }))
    }

    fn quick_settings(&self, device: &DeviceState, cx: &mut Context<Self>) -> impl IntoElement {
        let dev_id = device.id.clone();
        let sleep_enabled = device.settings.sleep_enabled;
        let sleep_secs = device.settings.sleep_secs;
        let settings = self.core.read(cx).settings.clone();

        self.card(
            "Quick settings & notifications",
            div()
                .flex()
                .gap(px(24.0))
                .child(self.toggle_row(
                    "Smart sleep",
                    if sleep_enabled {
                        format!("Idle after {} min", (sleep_secs / 60).max(1))
                    } else {
                        "Disabled".into()
                    },
                    sleep_enabled,
                    "toggle-sleep",
                    cx.listener(move |this, _, _, cx| {
                        let id = dev_id.clone();
                        this.core.update(cx, |core, cx| {
                            core.dispatch_command(
                                DeviceCommand::SetSleep {
                                    device_id: id,
                                    enabled: !sleep_enabled,
                                    secs: sleep_secs.max(60),
                                },
                                cx,
                            );
                        });
                    }),
                ))
                .child(self.toggle_row(
                    "Battery & charge alerts",
                    "Notify at 20/15/10/1% & plug".into(),
                    settings.low_battery_alert && settings.charging_alert,
                    "toggle-battery-alert",
                    cx.listener(|this, _, _, cx| {
                        this.core.update(cx, |core, cx| {
                            let next = !(core.settings.low_battery_alert
                                && core.settings.charging_alert);
                            core.settings.low_battery_alert = next;
                            core.settings.charging_alert = next;
                            core.save_settings();
                            cx.notify();
                        });
                    }),
                ))
                .child(self.toggle_row(
                    "DPI change alerts",
                    "Notify on app or mouse button".into(),
                    settings.dpi_change_alert,
                    "toggle-dpi-alert",
                    cx.listener(|this, _, _, cx| {
                        this.core.update(cx, |core, cx| {
                            core.settings.dpi_change_alert = !core.settings.dpi_change_alert;
                            core.save_settings();
                            cx.notify();
                        });
                    }),
                )),
        )
    }

    fn toggle_row(
        &self,
        title: &'static str,
        hint: String,
        value: bool,
        id: &'static str,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(div().text_sm().text_color(TEXT).child(title))
                    .child(div().text_xs().text_color(MUTED).child(hint)),
            )
            .child(
                div()
                    .id(id)
                    .w(px(38.0))
                    .h(px(22.0))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if value { ACCENT } else { rgb(0x303641) })
                    .flex()
                    .items_center()
                    .when(value, |this| this.justify_end())
                    .when(!value, |this| this.justify_start())
                    .px(px(3.0))
                    .on_click(on_click)
                    .child(
                        div()
                            .size(px(16.0))
                            .rounded_full()
                            .bg(if value { BG } else { MUTED }),
                    ),
            )
    }

    fn settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (settings, update_status) = {
            let core = self.core.read(cx);
            (core.settings.clone(), core.update_status.clone())
        };

        let update_summary = match &update_status {
            UpdateStatus::Idle => format!("Current version v{CURRENT_VERSION} · Ready to check"),
            UpdateStatus::Checking => "Checking GitHub Releases...".into(),
            UpdateStatus::UpToDate { checked_version } => {
                format!("Up to date (v{checked_version})")
            }
            UpdateStatus::Available(r) => format!("New version available: v{}", r.version),
            UpdateStatus::Downloading { version } => format!("Downloading v{version}..."),
            UpdateStatus::InstalledRestarting { version } => {
                format!("Installed v{version} — restarting...")
            }
            UpdateStatus::Error(err) => format!("Update check error: {err}"),
        };

        let update_summary_color = match &update_status {
            UpdateStatus::Available(_) | UpdateStatus::InstalledRestarting { .. } => ACCENT,
            UpdateStatus::Error(_) => RED,
            _ => MUTED,
        };

        let available_release = match &update_status {
            UpdateStatus::Available(r) => Some(r.clone()),
            _ => None,
        };

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                self.card(
                    "Startup & Background Mode",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(self.toggle_row(
                            "Launch GearApp at boot",
                            if cfg!(target_os = "macos") {
                                "Registers macOS LaunchAgent (~/.config / ~/Library/LaunchAgents)"
                                    .into()
                            } else {
                                "Registers Windows startup entry (HKCU\\...\\Run)".into()
                            },
                            settings.launch_at_login,
                            "settings-launch-boot",
                            cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.toggle_launch_at_login(cx);
                                });
                            }),
                        ))
                        .child(div().w_full().h(px(1.0)).bg(BORDER))
                        .child(self.toggle_row(
                            "Run in background when window is closed",
                            "Keep Menu Bar / System Tray icon & battery/DPI alerts active when clicking ✕"
                                .into(),
                            settings.run_in_background,
                            "settings-run-bg",
                            cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.toggle_run_in_background(cx);
                                });
                            }),
                        ))
                        .child(div().w_full().h(px(1.0)).bg(BORDER))
                        .child(self.toggle_row(
                            "Start minimized in tray on boot",
                            "Launch silently in the background with --background when OS starts"
                                .into(),
                            settings.start_minimized,
                            "settings-start-min",
                            cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.toggle_start_minimized(cx);
                                });
                            }),
                        )),
                ),
            )
            .child(
                self.card(
                    "Notifications",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(self.toggle_row(
                            "Low battery warnings",
                            "Automatic OS notifications at 20%, 15%, 10% and 1%".into(),
                            settings.low_battery_alert,
                            "settings-low-bat",
                            cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.low_battery_alert =
                                        !core.settings.low_battery_alert;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }),
                        ))
                        .child(div().w_full().h(px(1.0)).bg(BORDER))
                        .child(self.toggle_row(
                            "Charging status notifications",
                            "Notify when plugged in, fully charged (100%), or unplugged".into(),
                            settings.charging_alert,
                            "settings-charge-alert",
                            cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.charging_alert = !core.settings.charging_alert;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }),
                        ))
                        .child(div().w_full().h(px(1.0)).bg(BORDER))
                        .child(self.toggle_row(
                            "DPI change notifications",
                            "Show current DPI when changed in GearApp or via mouse DPI button"
                                .into(),
                            settings.dpi_change_alert,
                            "settings-dpi-alert",
                            cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.dpi_change_alert =
                                        !core.settings.dpi_change_alert;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }),
                        )),
                ),
            )
            .child(
                self.card(
                    "Auto-Update (GitHub Releases)",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(self.toggle_row(
                            "Auto-check for updates on startup",
                            format!(
                                "Repository: {GITHUB_REPO} · Asset: {}",
                                updater::platform_asset_name()
                            ),
                            settings.auto_check_updates,
                            "settings-auto-update",
                            cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.auto_check_updates =
                                        !core.settings.auto_check_updates;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }),
                        ))
                        .child(div().w_full().h(px(1.0)).bg(BORDER))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(TEXT)
                                                .child(format!("GearApp v{CURRENT_VERSION}")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(update_summary_color)
                                                .child(update_summary),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .when_some(available_release, |this, rel| {
                                            let ver = rel.version.clone();
                                            this.child(
                                                div()
                                                    .id("settings-install-update")
                                                    .px(px(14.0))
                                                    .py(px(8.0))
                                                    .rounded_md()
                                                    .bg(ACCENT)
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(BG)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let r = rel.clone();
                                                        this.core.update(cx, |core, cx| {
                                                            core.trigger_update_install(r, cx);
                                                        });
                                                    }))
                                                    .child(format!("Install v{ver}")),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("settings-check-update")
                                                .px(px(14.0))
                                                .py(px(8.0))
                                                .rounded_md()
                                                .bg(PANEL_RAISED)
                                                .border_1()
                                                .border_color(BORDER)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(PANEL_HOVER))
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(TEXT)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.core.update(cx, |core, cx| {
                                                        core.trigger_update_check(cx);
                                                    });
                                                }))
                                                .child("Check for Updates"),
                                        )
                                        .child(
                                            div()
                                                .id("settings-open-github")
                                                .px(px(12.0))
                                                .py(px(8.0))
                                                .rounded_md()
                                                .bg(PANEL_RAISED)
                                                .border_1()
                                                .border_color(BORDER)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(PANEL_HOVER))
                                                .text_xs()
                                                .text_color(MUTED)
                                                .on_click(|_, _, _| {
                                                    updater::open_url_in_browser(&format!(
                                                        "https://github.com/{GITHUB_REPO}/releases"
                                                    ));
                                                })
                                                .child("GitHub ↗"),
                                        ),
                                ),
                        ),
                ),
            )
    }

    fn performance(&self, device: &DeviceState, cx: &mut Context<Self>) -> impl IntoElement {
        let dev_id = device.id.clone();
        let active_stage = device.settings.active_dpi_index;
        let active_dpi = device.settings.active_dpi();
        let max_dpi = device.sensor.max_dpi();
        let stage_count = device.settings.active_stage_count();
        let fill_ratio = (active_dpi as f32 / max_dpi as f32).clamp(0.03, 1.0);
        let supported_rates = device.supported_polling_rates();

        let presets: &[u32] = &[400, 800, 1600, 3200, 6400, 12000];

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                self.card(
                    "DPI Stages (Click a stage to activate on mouse)",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(
                            div().flex().gap(px(10.0)).children(
                                device
                                    .settings
                                    .dpi_stages
                                    .iter()
                                    .take(stage_count)
                                    .enumerate()
                                    .map(|(idx, stage)| {
                                        let is_active = idx == active_stage;
                                        let (r, g, b) = stage.color;
                                        let dot_color = gpui::Rgba {
                                            r: r as f32 / 255.0,
                                            g: g as f32 / 255.0,
                                            b: b as f32 / 255.0,
                                            a: 1.0,
                                        };
                                        let id_click = dev_id.clone();
                                        div()
                                            .id(SharedString::from(format!("dpi-stage-{idx}")))
                                            .flex_1()
                                            .rounded_lg()
                                            .p(px(12.0))
                                            .border_1()
                                            .border_color(if is_active { ACCENT } else { BORDER })
                                            .bg(if is_active { ACCENT_DARK } else { PANEL_RAISED })
                                            .cursor_pointer()
                                            .hover(|s| s.bg(PANEL_HOVER))
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let id = id_click.clone();
                                                this.core.update(cx, |core, cx| {
                                                    core.dispatch_command(
                                                        DeviceCommand::SetActiveDpiStage {
                                                            device_id: id,
                                                            stage_index: idx,
                                                        },
                                                        cx,
                                                    );
                                                });
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(if is_active {
                                                                ACCENT
                                                            } else {
                                                                MUTED
                                                            })
                                                            .child(format!("Stage {}", idx + 1)),
                                                    )
                                                    .child(
                                                        div()
                                                            .size(px(10.0))
                                                            .rounded_full()
                                                            .bg(dot_color),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(TEXT)
                                                    .child(format!("{}", stage.x)),
                                            )
                                    }),
                            ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(TEXT)
                                                .child(format!("Stage {} Sensitivity", active_stage + 1)),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(ACCENT)
                                                .child(format!("{active_dpi} DPI")),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(8.0))
                                        .rounded_full()
                                        .bg(rgb(0x2b313c))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(fill_ratio))
                                                .rounded_full()
                                                .bg(ACCENT),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(self.dpi_step_btn("−200", -200, cx))
                                                .child(self.dpi_step_btn("−50", -50, cx))
                                                .child(self.dpi_step_btn("+50", 50, cx))
                                                .child(self.dpi_step_btn("+200", 200, cx)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .children(presets.iter().copied().filter(|p| *p <= max_dpi).map(|preset| {
                                                    let is_cur = active_dpi == preset;
                                                    div()
                                                        .id(SharedString::from(format!("dpi-preset-{preset}")))
                                                        .px(px(9.0))
                                                        .py(px(5.0))
                                                        .rounded_md()
                                                        .bg(if is_cur { ACCENT_DARK } else { PANEL_RAISED })
                                                        .border_1()
                                                        .border_color(if is_cur { ACCENT } else { BORDER })
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(PANEL_HOVER))
                                                        .text_xs()
                                                        .text_color(if is_cur { ACCENT } else { MUTED })
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.set_active_dpi_exact(preset, cx);
                                                        }))
                                                        .child(format!("{preset}"))
                                                })),
                                        ),
                                ),
                        ),
                ),
            )
            .child(
                self.card(
                    "Polling Rate",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .children(supported_rates.iter().copied().map(|hz| {
                            let active = device.settings.polling_rate_hz == hz;
                            let id_click = dev_id.clone();
                            div()
                                .id(SharedString::from(format!("rate-{hz}")))
                                .flex_1()
                                .py(px(10.0))
                                .rounded_lg()
                                .bg(if active { ACCENT_DARK } else { PANEL_RAISED })
                                .border_1()
                                .border_color(if active { ACCENT } else { BORDER })
                                .cursor_pointer()
                                .hover(|s| s.bg(PANEL_HOVER))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let id = id_click.clone();
                                    this.core.update(cx, |core, cx| {
                                        core.dispatch_command(
                                            DeviceCommand::SetPollingRate { device_id: id, hz },
                                            cx,
                                        );
                                    });
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(if active {
                                            FontWeight::BOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if active { ACCENT } else { TEXT })
                                        .child(if hz >= 1000 {
                                            format!("{}K Hz", hz / 1000)
                                        } else {
                                            format!("{hz} Hz")
                                        }),
                                )
                        })),
                ),
            )
            .child(
                self.card(
                    "Motion Tuning & Sensor",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(
                            div()
                                .flex()
                                .gap(px(14.0))
                                .child(self.option_card(
                                    "opt-motion",
                                    "Motion Sync",
                                    "Sync sensor reads to USB polling",
                                    device.settings.motion_sync,
                                    {
                                        let id_click = dev_id.clone();
                                        let next = !device.settings.motion_sync;
                                        cx.listener(move |this, _, _, cx| {
                                            let id = id_click.clone();
                                            this.core.update(cx, |core, cx| {
                                                core.dispatch_command(
                                                    DeviceCommand::SetMotionSync {
                                                        device_id: id,
                                                        enabled: next,
                                                    },
                                                    cx,
                                                );
                                            });
                                        })
                                    },
                                ))
                                .child(self.option_card(
                                    "opt-ripple",
                                    "Ripple Control",
                                    "Smooth jitter at high DPI",
                                    device.settings.ripple_control,
                                    {
                                        let id_click = dev_id.clone();
                                        let next = !device.settings.ripple_control;
                                        cx.listener(move |this, _, _, cx| {
                                            let id = id_click.clone();
                                            this.core.update(cx, |core, cx| {
                                                core.dispatch_command(
                                                    DeviceCommand::SetRippleControl {
                                                        device_id: id,
                                                        enabled: next,
                                                    },
                                                    cx,
                                                );
                                            });
                                        })
                                    },
                                ))
                                .child(self.option_card(
                                    "opt-angle",
                                    "Angle Snapping",
                                    "Straight-line cursor assistance",
                                    device.settings.angle_snapping,
                                    {
                                        let id_click = dev_id.clone();
                                        let next = !device.settings.angle_snapping;
                                        cx.listener(move |this, _, _, cx| {
                                            let id = id_click.clone();
                                            this.core.update(cx, |core, cx| {
                                                core.dispatch_command(
                                                    DeviceCommand::SetAngleSnapping {
                                                        device_id: id,
                                                        enabled: next,
                                                    },
                                                    cx,
                                                );
                                            });
                                        })
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(16.0))
                                .child(self.pill_selector(
                                    "Lift-off Distance (LOD)",
                                    &[(0, "0.7 mm"), (1, "1.0 mm"), (2, "2.0 mm")],
                                    device.settings.lod_level as u32,
                                    "lod",
                                    dev_id.clone(),
                                    |device_id, val| DeviceCommand::SetLod {
                                        device_id,
                                        level: val as u8,
                                    },
                                    cx,
                                ))
                                .child(self.pill_selector(
                                    "Key Debounce",
                                    &[(0, "0ms"), (2, "2ms"), (4, "4ms"), (8, "8ms"), (12, "12ms")],
                                    device.settings.debounce_ms as u32,
                                    "debounce",
                                    dev_id.clone(),
                                    |device_id, val| DeviceCommand::SetDebounceMs {
                                        device_id,
                                        ms: val as u8,
                                    },
                                    cx,
                                ))
                                .child(self.pill_selector(
                                    "Sleep Timeout",
                                    &[(60, "1m"), (180, "3m"), (300, "5m"), (600, "10m")],
                                    device.settings.sleep_secs as u32,
                                    "sleep-time",
                                    dev_id,
                                    |device_id, val| DeviceCommand::SetSleep {
                                        device_id,
                                        enabled: true,
                                        secs: val as u16,
                                    },
                                    cx,
                                )),
                        ),
                ),
            )
    }

    fn dpi_step_btn(
        &self,
        label: &'static str,
        delta: i32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("dpi-step-{delta}")))
            .px(px(10.0))
            .py(px(5.0))
            .rounded_md()
            .bg(PANEL_RAISED)
            .border_1()
            .border_color(BORDER)
            .cursor_pointer()
            .hover(|s| s.bg(PANEL_HOVER))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.adjust_active_dpi(delta, cx);
            }))
            .child(label)
    }

    #[allow(clippy::too_many_arguments)]
    fn pill_selector(
        &self,
        title: &'static str,
        options: &'static [(u32, &'static str)],
        current: u32,
        id_prefix: &'static str,
        dev_id: String,
        make_cmd: fn(String, u32) -> DeviceCommand,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .rounded_lg()
            .bg(PANEL_RAISED)
            .border_1()
            .border_color(BORDER)
            .p(px(12.0))
            .child(div().text_xs().text_color(MUTED).child(title))
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .children(options.iter().map(|&(val, label)| {
                        let active = current == val;
                        let id_click = dev_id.clone();
                        div()
                            .id(SharedString::from(format!("{id_prefix}-{val}")))
                            .flex_1()
                            .py(px(6.0))
                            .rounded_md()
                            .bg(if active { ACCENT_DARK } else { PANEL })
                            .border_1()
                            .border_color(if active { ACCENT } else { BORDER })
                            .cursor_pointer()
                            .hover(|s| s.bg(PANEL_HOVER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let id = id_click.clone();
                                this.core.update(cx, |core, cx| {
                                    core.dispatch_command(make_cmd(id, val), cx);
                                });
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if active { ACCENT } else { TEXT })
                                    .child(label),
                            )
                    })),
            )
    }

    fn option_card(
        &self,
        id: &'static str,
        title: &'static str,
        hint: &'static str,
        enabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex_1()
            .min_h(px(92.0))
            .rounded_lg()
            .border_1()
            .border_color(if enabled { ACCENT_DARK } else { BORDER })
            .bg(if enabled { rgb(0x162115) } else { PANEL_RAISED })
            .p(px(14.0))
            .cursor_pointer()
            .hover(|s| s.border_color(if enabled { ACCENT } else { MUTED }))
            .flex()
            .flex_col()
            .justify_between()
            .on_click(on_click)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT)
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_end()
                    .gap(px(8.0))
                    .child(div().text_xs().text_color(MUTED).child(hint))
                    .child(
                        div()
                            .size(px(20.0))
                            .rounded_full()
                            .bg(if enabled { ACCENT } else { rgb(0x303641) })
                            .child(
                                div()
                                    .size(px(12.0))
                                    .m(px(4.0))
                                    .rounded_full()
                                    .bg(if enabled { BG } else { MUTED }),
                            ),
                    ),
            )
    }

    fn info_page(
        &self,
        title: &'static str,
        description: &'static str,
        rows: Vec<(String, String)>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(self.card(title, div().text_sm().text_color(MUTED).child(description)))
            .child(
                self.card(
                    "Live Device Details",
                    div().flex().flex_col().children(rows.into_iter().enumerate().map(
                        move |(i, (name, value))| {
                            div()
                                .w_full()
                                .py(px(12.0))
                                .border_b_1()
                                .border_color(BORDER)
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_sm().text_color(TEXT).child(name))
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(if i == 0 { ACCENT } else { MUTED })
                                        .child(value),
                                )
                        },
                    )),
                ),
            )
    }
}

impl Render for GearAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.core.read(cx).selected_device().cloned();

        let content = if self.page == Page::Settings {
            self.settings_page(cx).into_any_element()
        } else {
            match selected {
                None => self.empty_state(cx).into_any_element(),
                Some(device) => match self.page {
                    Page::Overview => self.overview(&device, cx).into_any_element(),
                    Page::Performance => self.performance(&device, cx).into_any_element(),
                    Page::Controls => self
                        .info_page(
                            "Button Mapping & Debounce",
                            "Default onboard button assignments and active key stabilization timing.",
                            vec![
                                (
                                    "Key Debounce Time".into(),
                                    format!("{} ms", device.settings.debounce_ms),
                                ),
                                (
                                    "Active Profile".into(),
                                    format!("Profile {}", device.settings.profile_index + 1),
                                ),
                                ("Left Click".into(), "Primary Click".into()),
                                ("Right Click".into(), "Secondary Click".into()),
                                ("Middle Click".into(), "Wheel Click".into()),
                                ("Side Button 1 / 2".into(), "Back / Forward".into()),
                            ],
                        )
                        .into_any_element(),
                    Page::Lighting => {
                        let mut rows = vec![
                            (
                                "DPI Indicator LED".into(),
                                if device.settings.dpi_led_enabled {
                                    "Enabled".into()
                                } else {
                                    "Off".into()
                                },
                            ),
                            (
                                "Indicator Mode".into(),
                                match device.settings.dpi_led_mode {
                                    1 => "Steady On".into(),
                                    2 => "Breathing".into(),
                                    _ => "Custom".into(),
                                },
                            ),
                        ];
                        for (i, st) in device
                            .settings
                            .dpi_stages
                            .iter()
                            .take(device.settings.active_stage_count())
                            .enumerate()
                        {
                            let (r, g, b) = st.color;
                            rows.push((
                                format!("Stage {} ({} DPI)", i + 1, st.x),
                                format!("#{r:02X}{g:02X}{b:02X}"),
                            ));
                        }
                        self.info_page(
                            "Lighting & DPI Indicator",
                            "Live indicator LED settings read directly from mouse EEPROM.",
                            rows,
                        )
                        .into_any_element()
                    }
                    Page::Firmware => {
                        let cid_mid = device
                            .cid_mid
                            .map(|(c, m)| format!("CID {c}, MID {m}"))
                            .unwrap_or_else(|| "Unknown".into());
                        let dongle = device
                            .dongle_firmware
                            .clone()
                            .unwrap_or_else(|| "N/A (Wired)".into());
                        self.info_page(
                            "Hardware & Firmware Identity",
                            "Live metadata queried over HID from your connected mouse & receiver.",
                            vec![
                                ("Detected Model".into(), device.name.clone()),
                                ("Sensor".into(), device.sensor.label().into()),
                                ("Mouse Firmware".into(), device.firmware.clone()),
                                ("Receiver Firmware".into(), dongle),
                                ("Connection".into(), device.connection.label().into()),
                                ("Protocol".into(), device.protocol.into()),
                                (
                                    "USB VID / PID".into(),
                                    format!("{:04X} : {:04X}", device.vendor_id, device.product_id),
                                ),
                                ("CID / MID".into(), cid_mid),
                                ("Unique ID / Serial".into(), device.serial.clone()),
                            ],
                        )
                        .into_any_element()
                    }
                    Page::Settings => unreachable!(),
                },
            }
        };

        div()
            .size_full()
            .bg(BG)
            .flex()
            .flex_col()
            .child(self.titlebar(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .flex()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .overflow_hidden()
                            .p(px(26.0))
                            .child(
                                div()
                                    .max_w(px(980.0))
                                    .mx_auto()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(self.header(cx))
                                            .child(self.update_banner(cx))
                                            .child(self.status_toast(cx))
                                            .child(content),
                                    ),
                            ),
                    ),
            )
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
        println!("Connection:  {} (online={})", s.connection.label(), s.online);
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
