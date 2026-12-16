#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod assets;
mod autostart;
mod device;
mod drivers;
mod hid_worker;
mod models;
mod mouse_3d;
mod mouse_images;
mod settings;
mod single_instance;
mod theme;
mod tray;
mod updater;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use device::{DeviceCommand, DeviceState, demo_devices};
use drivers::{BlockedDevice, request_hid_permission_macos};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, Div, Entity, FocusHandle,
    FontWeight, Global, IntoElement, KeyBinding, KeyDownEvent, Menu, MenuItem, MouseButton,
    NavigationDirection, Pixels, Point, QuitMode, Render, Rgba, SharedString, Size,
    SystemNotification, Window, WindowBounds, WindowControlArea, WindowOptions, actions, div,
    point, prelude::*, pulsating_between, px, rgb, size,
};

actions!(
    gearapp,
    [
        Quit,
        CloseWindow,
        MinimizeWindow,
        ToggleFullScreen,
        ExitFullScreen,
        OpenSettings,
    ]
);
use gpui_platform::application;
use hid_worker::{HidEvent, HidWorker};
use mouse_3d::{MouseMesh3D, MouseModelCache, RenderedMouse3D};
use mouse_images::MouseImageCache;
use settings::AppSettings;
use theme::*;
use tray::{GearTray, TrayAction};
use updater::{CURRENT_VERSION, ReleaseInfo, UpdateStatus};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Devices,
    Studio,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StudioTab {
    Overview,
    Performance,
    Buttons,
}

impl StudioTab {
    const ALL: [Self; 3] = [Self::Overview, Self::Performance, Self::Buttons];

    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Performance => "Performance",
            Self::Buttons => "Buttons",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TestButton {
    Left = 0,
    Right = 1,
    Middle = 2,
    Back = 3,
    Forward = 4,
}

impl TestButton {
    const ALL: [Self; 5] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
    ];

    fn from_mouse_button(b: MouseButton) -> Option<Self> {
        match b {
            MouseButton::Left => Some(Self::Left),
            MouseButton::Right => Some(Self::Right),
            MouseButton::Middle => Some(Self::Middle),
            MouseButton::Navigate(NavigationDirection::Back) => Some(Self::Back),
            MouseButton::Navigate(NavigationDirection::Forward) => Some(Self::Forward),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Left => "Left click",
            Self::Right => "Right click",
            Self::Middle => "Middle click",
            Self::Back => "Back (Side 1)",
            Self::Forward => "Forward (Side 2)",
        }
    }
}

#[derive(Default)]
struct ButtonTesterState {
    pressed: [bool; 5],
    counts: [u32; 5],
    last_down: [Option<Instant>; 5],
    min_interval_ms: [Option<u32>; 5],
    chatter_hits: [u32; 5],
    scroll_up: u32,
    scroll_down: u32,
    last_scroll: Option<(i8, Instant)>,
    hovered: Option<TestButton>,
}

impl ButtonTesterState {
    fn on_down(&mut self, btn: TestButton) {
        let i = btn as usize;
        let now = Instant::now();
        if let Some(prev) = self.last_down[i] {
            let ms = now.saturating_duration_since(prev).as_millis().min(9999) as u32;
            self.min_interval_ms[i] = Some(self.min_interval_ms[i].map_or(ms, |m| m.min(ms)));
            if ms < 80 {
                self.chatter_hits[i] = self.chatter_hits[i].saturating_add(1);
            }
        }
        self.last_down[i] = Some(now);
        self.pressed[i] = true;
        self.counts[i] = self.counts[i].saturating_add(1);
    }

    fn on_up(&mut self, btn: TestButton) {
        self.pressed[btn as usize] = false;
    }

    fn on_scroll(&mut self, dy: f32) {
        if dy > 0.0 {
            self.scroll_up = self.scroll_up.saturating_add(1);
            self.last_scroll = Some((1, Instant::now()));
        } else if dy < 0.0 {
            self.scroll_down = self.scroll_down.saturating_add(1);
            self.last_scroll = Some((-1, Instant::now()));
        }
    }

    fn reset(&mut self) {
        let hovered = self.hovered;
        *self = Self::default();
        self.hovered = hovered;
    }

    fn recent_scroll_dir(&self) -> i8 {
        self.last_scroll
            .filter(|(_, at)| at.elapsed() < Duration::from_millis(320))
            .map(|(d, _)| d)
            .unwrap_or(0)
    }
}

enum UpdaterMsg {
    CheckFinished {
        result: Result<Option<ReleaseInfo>, String>,
        manual: bool,
    },
    InstallFinished(Result<String, String>),
}

struct CoreGlobal(Entity<GearCore>);
impl Global for CoreGlobal {}

pub struct GearCore {
    worker: HidWorker,
    tray: Option<GearTray>,
    settings: AppSettings,
    image_cache: MouseImageCache,
    model_cache: MouseModelCache,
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
    last_update_check: Instant,
    notified_update_version: Option<String>,
    auto_install_attempted_version: Option<String>,
    last_battery_alert: HashMap<String, u8>,
    last_charging_state: HashMap<String, (bool, Option<u8>)>,
    last_known_dpi: HashMap<String, (usize, u32)>,
    suppress_dpi_notify_until: HashMap<String, Instant>,
    last_dpi_notify_tag: Option<String>,
    notify_seq: u64,
    instance_guard: Option<single_instance::SingleInstanceGuard>,
    force_quit: bool,
}

impl GearCore {
    fn new(
        instance_guard: single_instance::SingleInstanceGuard,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut settings = AppSettings::load();
        settings.launch_at_login = autostart::is_autostart_enabled();

        let worker = HidWorker::start();
        let tray = GearTray::create().ok();
        let (updater_tx, updater_rx) = mpsc::channel();
        let auto_check = settings.auto_check_updates;

        let force_demo = {
            #[cfg(debug_assertions)]
            {
                std::env::var("GEARAPP_FORCE_DEMO").is_ok()
            }
            #[cfg(not(debug_assertions))]
            {
                false
            }
        };

        let mut core = Self {
            worker,
            tray,
            settings,
            image_cache: MouseImageCache::new(),
            model_cache: MouseModelCache::new(),
            real_devices: Vec::new(),
            blocked_devices: Vec::new(),
            demo_devices: demo_devices(),
            demo_mode: force_demo,
            scanning: true,
            selected_device_id: None,
            status_banner: None,
            update_status: UpdateStatus::Idle,
            updater_tx,
            updater_rx,
            last_update_check: Instant::now(),
            notified_update_version: None,
            auto_install_attempted_version: None,
            last_battery_alert: HashMap::new(),
            last_charging_state: HashMap::new(),
            last_known_dpi: HashMap::new(),
            suppress_dpi_notify_until: HashMap::new(),
            last_dpi_notify_tag: None,
            notify_seq: 0,
            instance_guard: Some(instance_guard),
            force_quit: false,
        };
        if core.demo_mode {
            core.selected_device_id = core.demo_devices.first().map(|d| d.id.clone());
            for dev in &core.demo_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                }
            }
        }

        if auto_check {
            core.trigger_update_check(false, cx);
        }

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
                    let now = Instant::now();
                    let mut hardware_dpi_events: Vec<(String, usize, u32)> = Vec::new();
                    for dev in &devices {
                        let col = self.settings.mouse_colors.get(&dev.id).map(String::as_str);
                        self.image_cache.ensure(&display_name(dev), col);
                        self.image_cache.ensure(&dev.name, col);
                        if self.settings.show_3d_models {
                            self.model_cache.ensure(&display_name(dev));
                            self.model_cache.ensure(&dev.name);
                        }
                        let cur = (dev.settings.active_dpi_index, dev.settings.active_dpi());
                        if let Some(&prev) = self.last_known_dpi.get(&dev.id) {
                            let suppressed = self
                                .suppress_dpi_notify_until
                                .get(&dev.id)
                                .is_some_and(|&until| now < until);
                            if dev.online && !suppressed && cur != prev {
                                hardware_dpi_events.push((display_name(dev), cur.0, cur.1));
                            }
                        }
                        if dev.online {
                            self.last_known_dpi.insert(dev.id.clone(), cur);
                        }
                    }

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
                    for (name, stage_index, dpi) in hardware_dpi_events {
                        self.notify_hardware_dpi(&name, stage_index, dpi, cx);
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
                        format!("{source}: Stage {} · {} DPI", stage_index + 1, fmt_num(dpi)),
                        false,
                    ));
                    if from_mouse_button {
                        if let Some(d) = self.real_devices.iter().find(|d| d.name == device_name) {
                            self.last_known_dpi
                                .insert(d.id.clone(), (stage_index, dpi));
                        }
                        let clean_name = if device_name.starts_with("ATK ") {
                            device_name
                        } else {
                            format!("ATK {device_name}")
                        };
                        self.notify_hardware_dpi(&clean_name, stage_index, dpi, cx);
                    }
                    self.refresh_tray_tooltip();
                }
                HidEvent::StatusNotice { text, is_error } => {
                    self.status_banner = Some((text, is_error));
                }
            }
        }

        while let Ok(msg) = self.updater_rx.try_recv() {
            changed = true;
            match msg {
                UpdaterMsg::CheckFinished {
                    result: Ok(Some(release)),
                    manual,
                } => {
                    let ver = release.version.clone();
                    let can_auto_install = self.settings.auto_check_updates
                        && self.settings.auto_install_updates
                        && release.asset_download_url.is_some()
                        && self.auto_install_attempted_version.as_deref() != Some(ver.as_str());

                    if can_auto_install {
                        self.auto_install_attempted_version = Some(ver.clone());
                        let relaunch_in_background = cx.windows().is_empty();
                        cx.show_system_notification(SystemNotification {
                            tag: "gearapp-update".into(),
                            title: format!("Updating GearApp to v{ver}").into(),
                            body: "Downloading and installing automatically…".into(),
                            actions: Vec::new(),
                        });
                        self.trigger_update_install(release, relaunch_in_background, cx);
                    } else {
                        self.update_status = UpdateStatus::Available(release);
                        if manual || self.notified_update_version.as_deref() != Some(ver.as_str()) {
                            self.notified_update_version = Some(ver.clone());
                            cx.show_system_notification(SystemNotification {
                                tag: "gearapp-update".into(),
                                title: format!("GearApp v{ver} available").into(),
                                body: "Open Settings to download and install the update.".into(),
                                actions: Vec::new(),
                            });
                        }
                    }
                }
                UpdaterMsg::CheckFinished {
                    result: Ok(None), ..
                } => {
                    self.update_status = UpdateStatus::UpToDate {
                        checked_version: CURRENT_VERSION.to_string(),
                    };
                }
                UpdaterMsg::CheckFinished {
                    result: Err(err),
                    manual,
                } => {
                    if manual {
                        self.update_status = UpdateStatus::Error(err);
                    } else if matches!(self.update_status, UpdateStatus::Checking) {
                        self.update_status = UpdateStatus::Idle;
                    }
                }
                UpdaterMsg::InstallFinished(Ok(version)) => {
                    self.update_status = UpdateStatus::InstalledRestarting {
                        version: version.clone(),
                    };
                    self.status_banner = Some((
                        format!("Installed GearApp v{version} — restarting…"),
                        false,
                    ));
                    self.force_quit = true;
                    self.instance_guard.take();
                    cx.quit();
                }
                UpdaterMsg::InstallFinished(Err(err)) => {
                    self.status_banner = Some((err.clone(), true));
                    self.update_status = UpdateStatus::Error(err);
                }
            }
        }

        if self.settings.auto_check_updates
            && !matches!(
                self.update_status,
                UpdateStatus::Checking
                    | UpdateStatus::Downloading { .. }
                    | UpdateStatus::InstalledRestarting { .. }
            )
        {
            let interval_hours = u64::from(self.settings.update_check_interval_hours.clamp(1, 168));
            if self.last_update_check.elapsed() >= Duration::from_secs(interval_hours * 3600) {
                self.trigger_update_check(false, cx);
            }
        }

        if self.image_cache.has_due_retry() {
            let pairs: Vec<(String, String, Option<String>)> = self
                .active_devices()
                .iter()
                .map(|d| {
                    (
                        display_name(d),
                        d.name.clone(),
                        self.settings.mouse_colors.get(&d.id).cloned(),
                    )
                })
                .collect();
            for (disp, raw, col) in pairs {
                self.image_cache.ensure(&disp, col.as_deref());
                self.image_cache.ensure(&raw, col.as_deref());
            }
        }
        if self.image_cache.drain_completed() {
            changed = true;
        }
        if self.settings.show_3d_models && self.model_cache.has_due_retry() {
            let names: Vec<(String, String)> = self
                .active_devices()
                .iter()
                .map(|d| (display_name(d), d.name.clone()))
                .collect();
            for (disp, raw) in names {
                self.model_cache.ensure(&disp);
                self.model_cache.ensure(&raw);
            }
        }
        if self.model_cache.drain_completed() {
            changed = true;
        }

        if let Some(tray) = &self.tray {
            for action in tray.drain_actions() {
                match action {
                    TrayAction::OpenWindow => open_or_focus_main_window(cx),
                    TrayAction::RescanDevices => {
                        self.scanning = true;
                        self.worker.send(DeviceCommand::RescanAll);
                        changed = true;
                    }
                    TrayAction::Quit => {
                        self.force_quit = true;
                        self.instance_guard.take();
                        cx.quit();
                    }
                }
            }
        }

        if self
            .instance_guard
            .as_ref()
            .is_some_and(|g| g.drain_activate_requests())
        {
            open_or_focus_main_window(cx);
        }

        if changed {
            cx.notify();
        }
    }

    fn refresh_tray_tooltip(&mut self) {
        let summary = if let Some(dev) = self.selected_device() {
            let dpi = fmt_num(dev.settings.active_dpi());
            if !dev.online {
                format!("GearApp · {} · Sleeping", dev.name)
            } else if dev.charging {
                match dev.battery {
                    Some(b) => format!("GearApp · {} · ⚡{b}% · {dpi} DPI", dev.name),
                    None => format!("GearApp · {} · Charging", dev.name),
                }
            } else {
                match dev.battery {
                    Some(b) => format!("GearApp · {} · {b}% · {dpi} DPI", dev.name),
                    None => format!("GearApp · {} · {dpi} DPI", dev.name),
                }
            }
        } else if !self.blocked_devices.is_empty() {
            "GearApp · Grant macOS Input Monitoring".to_string()
        } else {
            "GearApp · Waiting for device".to_string()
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

            if dev.charging || battery > 20 {
                self.last_battery_alert.remove(&dev.id);
                continue;
            }
            let threshold = match battery {
                0..=5 => 5,
                _ => 20,
            };
            if self.settings.low_battery_alert
                && self.last_battery_alert.get(&dev.id).copied() != Some(threshold)
            {
                let body = match threshold {
                    5 => "Battery critical (5% or less). Connect USB-C charger now.",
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
            }
            Err(err) => {
                self.status_banner = Some((err, true));
            }
        }
        cx.notify();
    }

    fn toggle_start_minimized(&mut self, cx: &mut Context<Self>) {
        if !self.settings.launch_at_login {
            return;
        }
        self.settings.start_minimized = !self.settings.start_minimized;
        if let Err(err) = autostart::apply_autostart(true, self.settings.start_minimized) {
            self.status_banner = Some((err, true));
        }
        self.save_settings();
        cx.notify();
    }

    fn toggle_run_in_background(&mut self, cx: &mut Context<Self>) {
        self.settings.run_in_background = !self.settings.run_in_background;
        self.save_settings();
        cx.notify();
    }

    fn toggle_show_3d_models(&mut self, cx: &mut Context<Self>) {
        self.settings.show_3d_models = !self.settings.show_3d_models;
        if self.settings.show_3d_models {
            let names: Vec<(String, String)> = self
                .active_devices()
                .iter()
                .map(|d| (display_name(d), d.name.clone()))
                .collect();
            for (disp, raw) in names {
                self.model_cache.ensure(&disp);
                self.model_cache.ensure(&raw);
            }
        }
        self.save_settings();
        cx.notify();
    }

    fn set_mouse_color(
        &mut self,
        device_id: String,
        model_name: String,
        color_id: String,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .mouse_colors
            .insert(device_id, color_id.clone());
        self.save_settings();
        self.image_cache.ensure(&model_name, Some(&color_id));
        cx.notify();
    }

    fn trigger_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(
            self.update_status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            return;
        }
        self.last_update_check = Instant::now();
        if manual {
            self.auto_install_attempted_version = None;
        }
        self.update_status = UpdateStatus::Checking;
        let tx = self.updater_tx.clone();
        std::thread::Builder::new()
            .name("gearapp-updater-check".into())
            .spawn(move || {
                let res = updater::check_latest_release();
                let _ = tx.send(UpdaterMsg::CheckFinished {
                    result: res,
                    manual,
                });
            })
            .ok();
        cx.notify();
    }

    fn trigger_update_install(
        &mut self,
        release: ReleaseInfo,
        relaunch_in_background: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.update_status, UpdateStatus::Downloading { .. }) {
            return;
        }
        let ver = release.version.clone();
        self.update_status = UpdateStatus::Downloading {
            version: ver.clone(),
        };
        let tx = self.updater_tx.clone();
        std::thread::Builder::new()
            .name("gearapp-updater-install".into())
            .spawn(move || {
                let res =
                    updater::download_and_install(&release, relaunch_in_background).map(|()| ver);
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

    fn notify_hardware_dpi(
        &mut self,
        device_name: &str,
        stage_index: usize,
        dpi: u32,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.dpi_change_alert {
            return;
        }
        if let Some(prev_tag) = self.last_dpi_notify_tag.take() {
            cx.dismiss_system_notification(&prev_tag).detach();
        }
        self.notify_seq = self.notify_seq.wrapping_add(1);
        let tag = format!("gearapp-dpi-{}", self.notify_seq);
        self.last_dpi_notify_tag = Some(tag.clone());
        cx.show_system_notification(SystemNotification {
            tag: tag.into(),
            title: format!("{device_name} · {} DPI", fmt_num(dpi)).into(),
            body: format!("Stage {} active", stage_index + 1).into(),
            actions: Vec::new(),
        });
    }

    fn send_test_dpi_notification(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if let Some(issue) = macos_notification_issue() {
            self.status_banner = Some((issue, true));
            cx.notify();
            return;
        }
        let (name, stage_idx, dpi) = self
            .selected_device()
            .map(|d| {
                (
                    display_name(d),
                    d.settings.active_dpi_index,
                    d.settings.active_dpi(),
                )
            })
            .unwrap_or_else(|| ("ATK X1 Ultra Max 2.0".to_string(), 1, 800));
        let prev = self.settings.dpi_change_alert;
        self.settings.dpi_change_alert = true;
        self.notify_hardware_dpi(&name, stage_idx, dpi, cx);
        self.settings.dpi_change_alert = prev;
    }

    fn apply_optimistic(&mut self, cmd: &DeviceCommand) {
        match cmd {
            DeviceCommand::SetActiveDpiStage {
                device_id,
                stage_index,
            } => {
                self.suppress_dpi_notify_until
                    .insert(device_id.clone(), Instant::now() + Duration::from_secs(2));
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.active_dpi_index = *stage_index;
                    self.last_known_dpi
                        .insert(d.id.clone(), (*stage_index, d.settings.active_dpi()));
                }
            }
            DeviceCommand::SetStageDpi {
                device_id,
                stage_index,
                dpi,
            } => {
                self.suppress_dpi_notify_until
                    .insert(device_id.clone(), Instant::now() + Duration::from_secs(2));
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    if let Some(s) = d.settings.dpi_stages.get_mut(*stage_index) {
                        s.x = *dpi;
                        s.y = *dpi;
                    }
                    self.last_known_dpi.insert(
                        d.id.clone(),
                        (d.settings.active_dpi_index, d.settings.active_dpi()),
                    );
                }
            }
            DeviceCommand::SetPollingRate { device_id, hz } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.polling_rate_hz = *hz;
                }
            }
            DeviceCommand::SetProfile { device_id, profile } => {
                self.suppress_dpi_notify_until
                    .insert(device_id.clone(), Instant::now() + Duration::from_secs(2));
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
            DeviceCommand::SetSensorMode { device_id, mode } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.sensor_mode = (*mode).min(2);
                }
            }
            DeviceCommand::SetDpiLed {
                device_id,
                enabled,
                mode,
            } => {
                if let Some(d) = self.real_devices.iter_mut().find(|d| &d.id == device_id) {
                    d.settings.dpi_led_enabled = *enabled;
                    d.settings.dpi_led_mode = *mode;
                }
            }
            DeviceCommand::RefreshDevice { .. } | DeviceCommand::RescanAll => {}
        }
    }

    fn apply_demo_command(&mut self, cmd: DeviceCommand, _cx: &mut Context<Self>) {
        if matches!(cmd, DeviceCommand::RescanAll) {
            self.scanning = true;
            self.worker.send(DeviceCommand::RescanAll);
            return;
        }

        if let Some(d) = self.selected_demo_mut() {
            match cmd {
                DeviceCommand::SetActiveDpiStage { stage_index, .. } => {
                    let max = d.settings.active_stage_count();
                    d.settings.active_dpi_index = stage_index.min(max - 1);
                }
                DeviceCommand::SetStageDpi {
                    stage_index, dpi, ..
                } => {
                    let clamped = dpi.clamp(d.sensor.min_dpi(), d.sensor.max_dpi());
                    if let Some(s) = d.settings.dpi_stages.get_mut(stage_index) {
                        s.x = clamped;
                        s.y = clamped;
                    }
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
                DeviceCommand::SetSensorMode { mode, .. } => {
                    d.settings.sensor_mode = mode.min(2);
                }
                DeviceCommand::SetDpiLed { enabled, mode, .. } => {
                    d.settings.dpi_led_enabled = enabled;
                    d.settings.dpi_led_mode = mode;
                }
                DeviceCommand::RefreshDevice { .. } | DeviceCommand::RescanAll => {}
            }
        }
    }
}

struct Snapshot {
    devices: Vec<DeviceState>,
    blocked: Vec<BlockedDevice>,
    selected: Option<DeviceState>,
    mouse_images: HashMap<String, Arc<gpui::Image>>,
    mouse_models: HashMap<String, Arc<MouseMesh3D>>,
    has_real: bool,
    demo_mode: bool,
    scanning: bool,
    settings: AppSettings,
    status_banner: Option<(String, bool)>,
    update_status: UpdateStatus,
}

impl Snapshot {
    fn capture(core: &GearCore) -> Self {
        let active = core.active_devices();
        let mut mouse_images = HashMap::with_capacity(active.len());
        let mut mouse_models = HashMap::with_capacity(active.len());
        for dev in active {
            let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
            if let Some(img) = core
                .image_cache
                .get(&display_name(dev), col)
                .or_else(|| core.image_cache.get(&dev.name, col))
            {
                mouse_images.insert(dev.id.clone(), img);
            }
            if core.settings.show_3d_models
                && let Some(mesh) = core
                    .model_cache
                    .get(&display_name(dev))
                    .or_else(|| core.model_cache.get(&dev.name))
            {
                mouse_models.insert(dev.id.clone(), mesh);
            }
        }
        Self {
            devices: active.to_vec(),
            blocked: core.blocked_devices.clone(),
            selected: core.selected_device().cloned(),
            mouse_images,
            mouse_models,
            has_real: !core.real_devices.is_empty(),
            demo_mode: core.demo_mode,
            scanning: core.scanning,
            settings: core.settings.clone(),
            status_banner: core.status_banner.clone(),
            update_status: core.update_status.clone(),
        }
    }

    fn has_update(&self) -> bool {
        matches!(self.update_status, UpdateStatus::Available(_))
    }

    fn in_demo(&self) -> bool {
        !self.has_real && self.demo_mode
    }
}

fn display_name(dev: &DeviceState) -> String {
    let clean = dev.name.strip_suffix(" (Demo)").unwrap_or(&dev.name);
    if clean.starts_with("ATK ") {
        clean.to_string()
    } else {
        format!("ATK {clean}")
    }
}

fn stage_led(dev: &DeviceState) -> Rgba {
    dev.settings
        .dpi_stages
        .get(dev.settings.active_dpi_index)
        .map(|s| stage_rgb(s.color))
        .unwrap_or(ACCENT)
}

fn link_label(dev: &DeviceState) -> &'static str {
    if !dev.online {
        "Sleeping"
    } else if dev.connection.is_wired() {
        "USB-C"
    } else {
        "2.4 GHz"
    }
}

fn link_icon_path(dev: &DeviceState) -> &'static str {
    if dev.connection.is_wired() {
        "icons/usb.svg"
    } else {
        "icons/wireless.svg"
    }
}

fn battery_text(dev: &DeviceState) -> String {
    match dev.battery {
        Some(b) => format!("{b}%"),
        None => "—".into(),
    }
}

fn firmware_label(dev: &DeviceState) -> String {
    let mouse_known = !dev.firmware.is_empty() && !dev.firmware.eq_ignore_ascii_case("unknown");
    match (mouse_known, &dev.dongle_firmware) {
        (true, Some(dfw)) => format!("{} · Dongle {dfw}", dev.firmware),
        (true, None) => dev.firmware.clone(),
        (false, Some(dfw)) => format!("Dongle {dfw}"),
        (false, None) => "—".into(),
    }
}

fn battery_warning(dev: &DeviceState) -> Option<(&'static str, Rgba)> {
    if !dev.online {
        return Some(("Mouse is sleeping — move it to wake", TEXT_2));
    }
    if dev.charging {
        return None;
    }
    match dev.battery? {
        0..=1 => Some(("Critical battery (1%) — connect USB-C now", CRITICAL)),
        2..=10 => Some(("Very low battery — charge soon", CRITICAL)),
        11..=15 => Some(("Low battery — 15% or less remaining", WARNING)),
        16..=20 => Some(("Battery getting low", WARNING)),
        _ => None,
    }
}

fn content_wrap() -> Div {
    div().w_full().max_w(px(960.0)).mx_auto().px(px(28.0))
}

/// Hero-probe key of the Overview showcase illustration slot.
const SHOWCASE_HERO_KEY: &str = "showcase";

/// Hero-probe key of a device card's illustration slot on the Devices screen.
fn card_hero_key(device_id: &str) -> String {
    format!("card:{device_id}")
}

/// A shared-element mouse flight queued for the screen being entered.
#[derive(Clone)]
struct PendingHero {
    flight: HeroFlight,
    device_id: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Render3DKey {
    mesh_ptr: usize,
    yaw_bits: u32,
    pitch_bits: u32,
    top_hex: u32,
    hovered: Option<u8>,
    pressed_mask: u8,
    size: u32,
}

struct CachedRender3D {
    key: Render3DKey,
    frame: RenderedMouse3D,
}

pub struct GearAppView {
    core: Entity<GearCore>,
    focus_handle: FocusHandle,
    screen: Screen,
    studio_tab: StudioTab,
    settings_return: Screen,
    nav_epoch: usize,
    screen_epoch: usize,
    nav_dir: NavDir,
    hero: Option<PendingHero>,
    hero_probe: HeroProbe,
    #[allow(dead_code)]
    last_titlebar_click: Option<(Instant, Point<Pixels>)>,
    dpi_edit_text: Option<String>,
    dpi_edit_fresh: bool,
    btn_test: ButtonTesterState,
    orbit_yaw: f32,
    orbit_pitch: f32,
    orbit_dragging: Option<(Point<Pixels>, f32, f32)>,
    orbit_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    cached_3d: RefCell<Option<CachedRender3D>>,
}

impl GearAppView {
    fn new(core: Entity<GearCore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        #[allow(unused_mut)]
        let (mut screen, mut studio_tab, mut settings_return) =
            (Screen::Devices, StudioTab::Overview, Screen::Devices);
        #[cfg(debug_assertions)]
        if let Ok(view) = std::env::var("GEARAPP_INITIAL_VIEW") {
            match view.as_str() {
                "overview" => {
                    screen = Screen::Studio;
                    studio_tab = StudioTab::Overview;
                }
                "performance" => {
                    screen = Screen::Studio;
                    studio_tab = StudioTab::Performance;
                }
                "buttons" => {
                    screen = Screen::Studio;
                    studio_tab = StudioTab::Buttons;
                }
                "settings" => {
                    screen = Screen::Settings;
                    settings_return = Screen::Studio;
                }
                _ => {}
            }
        }
        Self {
            core,
            focus_handle,
            screen,
            studio_tab,
            settings_return,
            nav_epoch: 0,
            screen_epoch: 0,
            nav_dir: NavDir::Up,
            hero: None,
            hero_probe: HeroProbe::default(),
            last_titlebar_click: None,
            dpi_edit_text: None,
            dpi_edit_fresh: false,
            btn_test: ButtonTesterState::default(),
            orbit_yaw: -0.46,
            orbit_pitch: 0.56,
            orbit_dragging: None,
            orbit_bounds: Rc::new(RefCell::new(None)),
            cached_3d: RefCell::new(None),
        }
    }

    /// Starts a navigation: bumps the transition epochs that key every
    /// entrance animation, and drops any stale hero flight.
    fn begin_nav(&mut self, dir: NavDir, screen_changed: bool) {
        self.nav_dir = dir;
        self.nav_epoch = self.nav_epoch.wrapping_add(1);
        if screen_changed {
            self.screen_epoch = self.screen_epoch.wrapping_add(1);
        }
        self.hero = None;
    }

    fn open_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.dpi_edit_text = None;
        let from = self.hero_probe.get(&card_hero_key(&device_id));
        let hero_device = device_id.clone();
        self.core.update(cx, |core, cx| {
            core.selected_device_id = Some(device_id);
            core.refresh_tray_tooltip();
            cx.notify();
        });
        self.screen = Screen::Studio;
        self.studio_tab = StudioTab::Overview;
        self.begin_nav(NavDir::Forward, true);
        // Shared-element flight: card illustration → Overview showcase.
        self.hero = from.map(|from| PendingHero {
            flight: HeroFlight {
                from,
                epoch: self.nav_epoch,
            },
            device_id: hero_device,
        });
        cx.notify();
    }

    fn show_devices(&mut self, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        if self.screen != Screen::Devices {
            let from_showcase =
                self.screen == Screen::Studio && self.studio_tab == StudioTab::Overview;
            let device_id = self.core.read(cx).selected_device().map(|d| d.id.clone());
            self.screen = Screen::Devices;
            self.begin_nav(NavDir::Back, true);
            // Reverse shared-element flight: showcase → the device's card.
            if from_showcase
                && let (Some(device_id), Some(from)) =
                    (device_id, self.hero_probe.get(SHOWCASE_HERO_KEY))
            {
                self.hero = Some(PendingHero {
                    flight: HeroFlight {
                        from,
                        epoch: self.nav_epoch,
                    },
                    device_id,
                });
            }
            cx.notify();
        }
    }

    fn set_studio_tab(&mut self, tab: StudioTab, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        if self.studio_tab != tab {
            let dir = if (tab as usize) > (self.studio_tab as usize) {
                NavDir::Forward
            } else {
                NavDir::Back
            };
            self.studio_tab = tab;
            self.begin_nav(dir, false);
            cx.notify();
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        if self.screen != Screen::Settings {
            self.settings_return = self.screen;
            self.screen = Screen::Settings;
            self.begin_nav(NavDir::Forward, true);
            cx.notify();
        }
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.screen = self.settings_return;
        self.begin_nav(NavDir::Back, true);
        cx.notify();
    }

    fn send(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| core.dispatch_command(cmd, cx));
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.scanning = true;
            core.image_cache.reset_failures();
            core.model_cache.reset_failures();
            for dev in &core.real_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                core.image_cache.ensure(&dev.name, col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                    core.model_cache.ensure(&dev.name);
                }
            }
            core.worker.send(DeviceCommand::RescanAll);
            cx.notify();
        });
    }

    fn enter_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = true;
            core.selected_device_id = core.demo_devices.first().map(|d| d.id.clone());
            for dev in &core.demo_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                }
            }
            core.refresh_tray_tooltip();
            cx.notify();
        });
    }

    fn exit_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = false;
            core.selected_device_id = core.real_devices.first().map(|d| d.id.clone());
            core.refresh_tray_tooltip();
            cx.notify();
        });
        self.screen = Screen::Devices;
        cx.notify();
    }

    fn adjust_dpi(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.commit_dpi_edit(cx);
        let Some(dev) = self.core.read(cx).selected_device().cloned() else {
            return;
        };
        let stage = dev.settings.active_dpi_index;
        let next = (dev.settings.active_dpi() as i32 + delta)
            .clamp(dev.sensor.min_dpi() as i32, dev.sensor.max_dpi() as i32) as u32;
        self.send(
            DeviceCommand::SetStageDpi {
                device_id: dev.id,
                stage_index: stage,
                dpi: next,
            },
            cx,
        );
    }

    fn start_dpi_edit(&mut self, active_dpi: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.dpi_edit_text = Some(active_dpi.to_string());
        self.dpi_edit_fresh = true;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn commit_dpi_edit(&mut self, cx: &mut Context<Self>) {
        let Some(raw) = self.dpi_edit_text.take() else {
            return;
        };
        self.dpi_edit_fresh = false;
        let trimmed = raw.trim();
        if let Ok(parsed) = trimmed.parse::<u32>() {
            if let Some(dev) = self.core.read(cx).selected_device().cloned() {
                let clamped = parsed.clamp(dev.sensor.min_dpi(), dev.sensor.max_dpi());
                let stage = dev.settings.active_dpi_index;
                if clamped != dev.settings.active_dpi() {
                    self.send(
                        DeviceCommand::SetStageDpi {
                            device_id: dev.id,
                            stage_index: stage,
                            dpi: clamped,
                        },
                        cx,
                    );
                }
            }
        }
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.dpi_edit_text.is_none() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        match key {
            "enter" | "numpadenter" => {
                self.commit_dpi_edit(cx);
                cx.stop_propagation();
                return;
            }
            "escape" => {
                self.dpi_edit_text = None;
                self.dpi_edit_fresh = false;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "backspace" => {
                if let Some(buf) = &mut self.dpi_edit_text {
                    if self.dpi_edit_fresh {
                        buf.clear();
                        self.dpi_edit_fresh = false;
                    } else {
                        buf.pop();
                    }
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "up" | "down" => {
                let step = if ev.keystroke.modifiers.shift { 200 } else { 50 };
                let delta = if key == "up" { step } else { -step };
                if let Some(dev) = self.core.read(cx).selected_device().cloned() {
                    let cur = self
                        .dpi_edit_text
                        .as_deref()
                        .and_then(|s| s.parse::<i32>().ok())
                        .unwrap_or(dev.settings.active_dpi() as i32);
                    let next = (cur + delta)
                        .clamp(dev.sensor.min_dpi() as i32, dev.sensor.max_dpi() as i32)
                        as u32;
                    self.dpi_edit_text = Some(next.to_string());
                    self.dpi_edit_fresh = false;
                    self.send(
                        DeviceCommand::SetStageDpi {
                            device_id: dev.id,
                            stage_index: dev.settings.active_dpi_index,
                            dpi: next,
                        },
                        cx,
                    );
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            _ => {}
        }

        if let Some(ch) = ev
            .keystroke
            .key_char
            .as_deref()
            .and_then(|s| s.chars().next())
            .or_else(|| (key.len() == 1).then(|| key.chars().next()).flatten())
        {
            if ch.is_ascii_digit() {
                if let Some(buf) = &mut self.dpi_edit_text {
                    if self.dpi_edit_fresh {
                        buf.clear();
                        self.dpi_edit_fresh = false;
                    }
                    if buf.len() < 5 {
                        buf.push(ch);
                    }
                }
                cx.stop_propagation();
                cx.notify();
            }
        }
    }

    // ── Unified 52px Native Titlebar + Toolbar (Full Drag + Double-Click Zoom) ──

    #[cfg(target_os = "macos")]
    fn handle_titlebar_mouse_down(
        &mut self,
        ev: &gpui::MouseDownEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let is_double = ev.click_count >= 2
            || self.last_titlebar_click.is_some_and(|(t, pos)| {
                now.duration_since(t) <= Duration::from_millis(450)
                    && (f32::from(ev.position.x) - f32::from(pos.x)).abs() <= 6.0
                    && (f32::from(ev.position.y) - f32::from(pos.y)).abs() <= 6.0
            });

        if is_double {
            self.last_titlebar_click = None;
            window.titlebar_double_click();
        } else {
            let origin_before = window.bounds().origin;
            window.start_window_move();
            let moved = window.bounds().origin != origin_before;
            self.last_titlebar_click = if moved { None } else { Some((now, ev.position)) };
        }
    }

    fn unified_bar(
        &self,
        window: &Window,
        snap: &Snapshot,
        left: AnyElement,
        center: Option<AnyElement>,
        right: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let run_in_bg = snap.settings.run_in_background;
        let is_fullscreen = window.is_fullscreen();
        let mac_left_pad = if cfg!(target_os = "macos") && !is_fullscreen {
            px(86.0)
        } else {
            px(20.0)
        };
        // Toolbar contents cross-fade in on screen changes (not on tab switches,
        // so the segmented control's spring pill keeps gliding uninterrupted).
        let epoch = self.screen_epoch;
        let bar_fade = move |name: &'static str, delay_ms: u64, el: Div| {
            el.with_animation((name, epoch), motion(delay_ms, 260), |d, t| d.opacity(t))
        };
        let bar = div()
            .id("unified-titlebar")
            .w_full()
            .h(px(52.0))
            .flex_none()
            .bg(CHROME)
            .border_b_1()
            .border_color(HAIRLINE);
        #[cfg(target_os = "macos")]
        let bar = bar.on_mouse_down(
            MouseButton::Left,
            cx.listener(Self::handle_titlebar_mouse_down),
        );
        bar
            .flex()
            .items_center()
            .pl(mac_left_pad)
            .pr(if cfg!(target_os = "macos") {
                px(20.0)
            } else {
                px(0.0)
            })
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .child(bar_fade(
                        "bar-left",
                        0,
                        div().flex_none().flex().items_center().child(left),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    ),
            )
            .when_some(center, |bar, c| {
                bar.child(bar_fade(
                    "bar-center",
                    40,
                    div()
                        .flex_none()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(c),
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .when(is_fullscreen, |d| {
                        d.child(
                            button("exit-fullscreen", "Exit Full Screen", ButtonKind::Ghost)
                                .h(px(28.0))
                                .px(px(10.0))
                                .mr(px(8.0))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(|_, window, _| window.toggle_fullscreen()),
                        )
                    })
                    .child(bar_fade(
                        "bar-right",
                        70,
                        div().flex_none().flex().items_center().child(right),
                    ))
                    .when(!cfg!(target_os = "macos"), |d| {
                        d.child(self.window_controls(window, run_in_bg))
                    }),
            )
            .into_any_element()
    }

    fn window_controls(&self, window: &Window, run_in_bg: bool) -> impl IntoElement {
        let maximized = window.is_maximized();
        let _ = run_in_bg;
        // On Windows, `WindowControlArea::{Min, Max, Close}` is handled natively by
        // `gpui_platform_windows` (`WM_NCHITTEST` + `WM_NCLBUTTONUP`), which properly
        // toggles `SW_MAXIMIZE` <-> `SW_NORMAL` (whereas `window.zoom_window()` only
        // calls `SW_MAXIMIZE`), enables Windows 11 Snap Layouts on hover, and posts
        // `WM_CLOSE` through `on_window_closed`. Do NOT intercept with `stop_propagation`
        // or `on_click` on Windows.
        let min_btn = div()
            .id("win-btn-min")
            .w(px(46.0))
            .h_full()
            .window_control_area(WindowControlArea::Min)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(TEXT_2)
            .hover(|s| s.bg(HOVER).text_color(TEXT))
            .child("—");
        let max_btn = div()
            .id("win-btn-max")
            .w(px(46.0))
            .h_full()
            .window_control_area(WindowControlArea::Max)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(TEXT_2)
            .hover(|s| s.bg(HOVER).text_color(TEXT))
            .child(if maximized { "❐" } else { "□" });
        let close_btn = div()
            .id("win-btn-close")
            .w(px(46.0))
            .h_full()
            .window_control_area(WindowControlArea::Close)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(TEXT_2)
            .hover(|s| s.bg(rgb(0xe81123)).text_color(ON_ACCENT))
            .child("✕");

        #[cfg(not(any(target_os = "macos", windows)))]
        let (min_btn, max_btn, close_btn) = (
            min_btn.on_click(|_, window, _| window.minimize_window()),
            max_btn.on_click(|_, window, _| window.zoom_window()),
            close_btn.on_click(move |_, window, cx| {
                window.remove_window();
                if !run_in_bg {
                    cx.quit();
                }
            }),
        );

        div()
            .h(px(52.0))
            .ml(px(8.0))
            .flex()
            .flex_none()
            .items_center()
            .child(min_btn)
            .child(max_btn)
            .child(close_btn)
    }

    fn update_banner(&self, snap: &Snapshot, cx: &mut Context<Self>) -> Option<AnyElement> {
        let UpdateStatus::Available(release) = &snap.update_status else {
            return None;
        };
        let rel_install = release.clone();
        let rel_url = release.html_url.clone();

        Some(
            div()
                .w_full()
                .flex_none()
                .bg(ACCENT.alpha(0.08))
                .border_b_1()
                .border_color(ACCENT.alpha(0.28))
                .child(
                    content_wrap()
                        .py(px(7.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().size(px(7.0)).rounded_full().bg(ACCENT))
                                .child(
                                    label(
                                        format!("GearApp v{} is available", release.version),
                                        12.5,
                                        TEXT,
                                    )
                                    .font_weight(FontWeight::MEDIUM),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    button(
                                        "banner-install-update",
                                        "Update & Restart",
                                        ButtonKind::Primary,
                                    )
                                    .h(px(26.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let r = rel_install.clone();
                                        this.core.update(cx, |core, cx| {
                                            core.trigger_update_install(r, false, cx);
                                        });
                                    })),
                                )
                                .child(
                                    button("banner-release-notes", "Notes", ButtonKind::Ghost)
                                        .h(px(26.0))
                                        .on_click(move |_, _, _| {
                                            updater::open_url_in_browser(&rel_url)
                                        }),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn error_banner(&self, snap: &Snapshot) -> Option<AnyElement> {
        let (msg, is_err) = snap.status_banner.as_ref()?;
        if !*is_err {
            return None;
        }
        Some(
            div()
                .w_full()
                .flex_none()
                .bg(CRITICAL.alpha(0.10))
                .border_b_1()
                .border_color(CRITICAL.alpha(0.30))
                .child(content_wrap().py(px(7.0)).child(label(msg.clone(), 12.0, CRITICAL)))
                .into_any_element(),
        )
    }

    // ── Screen 1: Devices (Dedicated Square-Card Gallery) ───────────────────

    fn devices_screen(
        &self,
        window: &Window,
        snap: &Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let left = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(label("GearApp", 15.0, TEXT).font_weight(FontWeight::SEMIBOLD))
            .when(snap.in_demo(), |d| {
                d.child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded_full()
                        .bg(WARNING.alpha(0.14))
                        .border_1()
                        .border_color(WARNING.alpha(0.35))
                        .child(label("Demo", 11.0, WARNING).font_weight(FontWeight::MEDIUM)),
                )
            })
            .into_any_element();

        let right = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .when(snap.in_demo(), |d| {
                d.child(
                    button("exit-demo", "Exit Demo", ButtonKind::Ghost)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| this.exit_demo(cx))),
                )
            })
            .child(
                svg_icon_button("devices-settings", "icons/gear.svg", snap.has_update())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
            )
            .into_any_element();

        let bar = self.unified_bar(window, snap, left, None, right, cx);

        let body: AnyElement = if !snap.devices.is_empty() {
            let single = snap.devices.len() == 1;
            let card_w = if single { 404.0 } else { 320.0 };
            let card_h = if single { 388.0 } else { 330.0 };
            let art_scale = if single { 0.98 } else { 0.78 };
            let viewport = window.viewport_size();
            let n = snap.devices.len() as u64;
            let cards: Vec<AnyElement> = snap
                .devices
                .iter()
                .enumerate()
                .map(|(i, dev)| {
                    self.device_square_card(
                        dev,
                        snap.mouse_images.get(&dev.id).cloned(),
                        i,
                        card_w,
                        card_h,
                        art_scale,
                        viewport,
                        cx,
                    )
                })
                .collect();

            // Safe vertical centering: `my_auto` margins center the card when
            // there is room and collapse to the padding (never negative) when
            // the window is short, so the card can never ride up into the
            // titlebar divider. The 30px spacer mirrors the Scan button below,
            // putting the card itself at the exact optical center of the body.
            div()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .my_auto()
                        .py(px(36.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(20.0))
                        .child(div().h(px(30.0)).flex_none())
                        .child(
                            content_wrap()
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .gap(px(22.0))
                                .children(cards),
                        )
                        .child(reveal(
                            ("devices-scan-in", self.nav_epoch),
                            Reveal::new(200 + 40 * n, 380).offset(0.0, 6.0),
                            button(
                                "devices-rescan",
                                if snap.scanning {
                                    "Scanning…"
                                } else {
                                    "Scan for devices"
                                },
                                ButtonKind::Secondary,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                        )),
                )
                .into_any_element()
        } else if let Some(blocked) = snap.blocked.first() {
            self.blocked_state(blocked, cx)
        } else {
            self.empty_state(snap.scanning, cx)
        };

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .child(bar)
            .children(self.update_banner(snap, cx))
            .children(self.error_banner(snap))
            .child(body)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn device_square_card(
        &self,
        dev: &DeviceState,
        image: Option<Arc<gpui::Image>>,
        index: usize,
        card_w: f32,
        card_h: f32,
        art_scale: f32,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dev_id = dev.id.clone();
        let led = stage_led(dev);
        let led_lit = dev.online && dev.has_dpi_led && dev.settings.dpi_led_enabled;
        let led_breathing = dev.settings.dpi_led_mode == 2;
        let bat_col = battery_color(dev.battery, dev.charging, dev.online);
        let epoch = self.nav_epoch;
        let anim_ix = epoch.wrapping_mul(64).wrapping_add(index);
        let hero = self
            .hero
            .as_ref()
            .filter(|h| h.device_id == dev.id)
            .map(|h| h.flight);
        let returning = self.hero.is_some();

        // The surface lives on its own absolute layer (hover via group) so it
        // can settle in independently while the hero illustration stays opaque.
        let group: SharedString = format!("device-card-{index}").into();
        let surface = div()
            .rounded(px(16.0))
            .bg(SURFACE)
            .border_1()
            .border_color(HAIRLINE)
            .shadow(elevation())
            .group_hover(group.clone(), |s| s.bg(RAISED).border_color(HAIRLINE_STRONG));

        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon(
                        link_icon_path(dev),
                        15.0,
                        if dev.online { TEXT_2 } else { TEXT_DISABLED },
                    ))
                    .child(
                        label(link_label(dev), 12.5, if dev.online { TEXT_2 } else { TEXT_3 })
                            .font_weight(FontWeight::MEDIUM),
                    ),
            )
            .when(dev.online, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .when(dev.charging, |d| d.child(icon("icons/bolt.svg", 12.0, POSITIVE)))
                        .child(
                            label(battery_text(dev), 13.0, bat_col).font_weight(FontWeight::SEMIBOLD),
                        ),
                )
            });

        let footer = div()
            .w_full()
            .pt(px(6.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        label(display_name(dev), 16.5, TEXT)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(label(
                        format!(
                            "{} DPI  ·  {} Hz",
                            fmt_num(dev.settings.active_dpi()),
                            fmt_num(dev.settings.polling_rate_hz)
                        ),
                        12.5,
                        TEXT_2,
                    )),
            )
            .child(
                button(("device-open", index), "Open", ButtonKind::Primary)
                    .h(px(32.0))
                    .px(px(16.0)),
            );

        let ring_d = (232.0 * art_scale).clamp(168.0, 236.0);
        let art = div()
            .relative()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(magsafe_battery_ring(
                        ring_d,
                        5.5,
                        dev.battery,
                        dev.charging,
                        dev.online,
                    )),
            )
            .child(hero_mouse(
                &self.hero_probe,
                card_hero_key(&dev.id),
                art_scale,
                MouseLook {
                    led,
                    lit: led_lit,
                    breathing: led_breathing,
                    image,
                },
                hero,
                viewport,
            ));

        // Border width is folded into the padding (22 + 1) so the absolute
        // surface layer covers the exact original card footprint.
        let card = div()
            .id(("device-card", index))
            .group(group)
            .relative()
            .w(px(card_w))
            .h(px(card_h))
            .flex_none()
            .p(px(23.0))
            .cursor_pointer()
            .flex()
            .flex_col()
            .justify_between()
            .on_click(cx.listener(move |this, _, _, cx| this.open_device(dev_id.clone(), cx)));

        if hero.is_some() {
            // Reverse hero destination: the card stays put (so the flight lands
            // exactly), its surface settles in around the arriving mouse, and
            // the header/footer copy floats in just behind it.
            card.child(settle_surface(("card-surface", anim_ix), 0, 460, 10.0, surface))
                .child(reveal(
                    ("card-header-in", anim_ix),
                    Reveal::new(140, 380).offset(0.0, 6.0),
                    header,
                ))
                .child(art)
                .child(reveal(
                    ("card-footer-in", anim_ix),
                    Reveal::new(190, 380).offset(0.0, 6.0),
                    footer,
                ))
                .into_any_element()
        } else {
            let entrance = if returning {
                Reveal::new(160 + 40 * index as u64, 420).offset(0.0, 10.0)
            } else {
                Reveal::nav(self.nav_dir, 45 * index as u64)
            };
            reveal(
                ("device-card-in", anim_ix),
                entrance,
                card.child(surface.absolute().inset_0())
                    .child(header)
                    .child(art)
                    .child(footer),
            )
        }
    }

    fn blocked_state(&self, blocked: &BlockedDevice, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(
                panel()
                    .w(px(480.0))
                    .p(px(28.0))
                    .shadow(elevation())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .size(px(46.0))
                            .rounded_full()
                            .bg(WARNING.alpha(0.14))
                            .border_1()
                            .border_color(WARNING.alpha(0.4))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(label("!", 19.0, WARNING).font_weight(FontWeight::BOLD)),
                    )
                    .child(
                        label(
                            format!("Permission needed for {}", blocked.product_name),
                            16.0,
                            TEXT,
                        )
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_center(),
                    )
                    .child(
                        label(
                            if blocked.is_permission_error {
                                "Enable GearApp in System Settings → Privacy & Security → Input Monitoring, then relaunch."
                            } else {
                                "The mouse was detected over USB, but the OS blocked opening its HID interface."
                            },
                            13.0,
                            TEXT_2,
                        )
                        .text_center(),
                    )
                    .child(
                        div()
                            .mt(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                button(
                                    "grant-input-monitoring",
                                    "Grant Input Monitoring",
                                    ButtonKind::Primary,
                                )
                                .on_click(cx.listener(|_, _, _, _| {
                                    request_hid_permission_macos();
                                })),
                            )
                            .child(
                                button("blocked-rescan", "Rescan", ButtonKind::Secondary)
                                    .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                            )
                            .child(
                                button("blocked-demo", "Preview Demo", ButtonKind::Ghost)
                                    .on_click(cx.listener(|this, _, _, cx| this.enter_demo(cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn empty_state(&self, scanning: bool, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(28.0))
            .child(
                panel()
                    .w(px(440.0))
                    .p(px(30.0))
                    .shadow(elevation())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(mouse_art(0.55, TEXT_DISABLED, false, false))
                    .child(
                        label(
                            if scanning {
                                "Searching for devices…"
                            } else {
                                "No device detected"
                            },
                            16.5,
                            TEXT,
                        )
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        label(
                            "Plug in your 2.4 GHz receiver or USB-C cable and move the mouse to wake it.",
                            13.0,
                            TEXT_2,
                        )
                        .text_center(),
                    )
                    .child(
                        div()
                            .mt(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                button("empty-rescan", "Rescan", ButtonKind::Primary)
                                    .on_click(cx.listener(|this, _, _, cx| this.rescan(cx))),
                            )
                            .child(
                                button("empty-demo", "Preview Demo", ButtonKind::Secondary)
                                    .on_click(cx.listener(|this, _, _, cx| this.enter_demo(cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    // ── Screen 2: Device Studio (Overview | Performance) ────────────────────

    fn studio_screen(
        &self,
        window: &Window,
        snap: &Snapshot,
        dev: &DeviceState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bat_col = battery_color(dev.battery, dev.charging, dev.online);

        let left = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .id("back-devices")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.0))
                    .hover(|s| s.bg(HOVER))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.show_devices(cx)))
                    .child(icon("icons/chevron-left.svg", 15.0, TEXT_2))
                    .child(label("Devices", 13.0, TEXT_2).font_weight(FontWeight::MEDIUM)),
            )
            .child(vdivider(16.0))
            .child(
                label(display_name(dev), 14.5, TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            )
            .into_any_element();

        let tab_items: Vec<AnyElement> = StudioTab::ALL
            .into_iter()
            .map(|tab| {
                let active = self.studio_tab == tab;
                segment(("studio-tab", tab as usize), tab.label(), active, true)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_studio_tab(tab, cx)))
                    .into_any_element()
            })
            .collect();

        let center = Some(
            segmented_spring(
                "spring-studio-tabs",
                Some(self.studio_tab as usize),
                StudioTab::ALL.len(),
                tab_items,
            )
            .w(px(300.0))
            .into_any_element(),
        );

        let right = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(icon(
                        link_icon_path(dev),
                        14.0,
                        if dev.online { TEXT_2 } else { TEXT_DISABLED },
                    ))
                    .child(label(link_label(dev), 12.5, TEXT_2)),
            )
            .when(dev.online, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .when(dev.charging, |d| d.child(icon("icons/bolt.svg", 11.5, POSITIVE)))
                        .child(
                            label(battery_text(dev), 12.5, bat_col).font_weight(FontWeight::SEMIBOLD),
                        ),
                )
            })
            .child(vdivider(16.0))
            .child(
                svg_icon_button("studio-settings", "icons/gear.svg", snap.has_update())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx))),
            )
            .into_any_element();

        let bar = self.unified_bar(window, snap, left, center, right, cx);

        let body = match self.studio_tab {
            StudioTab::Overview => self.overview_tab(
                dev,
                snap.mouse_images.get(&dev.id).cloned(),
                snap.mouse_models.get(&dev.id).cloned(),
                snap.settings.mouse_colors.get(&dev.id).map(String::as_str),
                window.viewport_size(),
                cx,
            ),
            StudioTab::Performance => self.performance_tab(dev, cx),
            StudioTab::Buttons => self.buttons_tab(
                dev,
                snap.mouse_images.get(&dev.id).cloned(),
                snap.mouse_models.get(&dev.id).cloned(),
                snap.settings.mouse_colors.get(&dev.id).map(String::as_str),
                cx,
            ),
        };

        // Choreography lives inside each tab (per-card staggered reveals and the
        // hero mouse), so the scroll content itself never slides as one block.
        // Overview & Buttons use safe centering (`my_auto`): centered when it fits,
        // top-aligned (never clipped above) when the window is short.
        let is_overview = matches!(self.studio_tab, StudioTab::Overview | StudioTab::Buttons);
        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .child(bar)
            .children(self.update_banner(snap, cx))
            .children(self.error_banner(snap))
            .child(
                div()
                    .id("studio-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_y_scroll()
                    .when(is_overview, |d| d.flex().flex_col().pb(px(18.0)))
                    .child(
                        content_wrap()
                            .py(px(22.0))
                            .when(is_overview, |d| d.my_auto())
                            .child(body),
                    ),
            )
            .into_any_element()
    }

    /// Memoized 3D raster frame + interactive 360° orbit & per-pixel button pick viewport.
    fn mouse_3d_viewport(
        &self,
        id: &'static str,
        mesh: &Arc<MouseMesh3D>,
        top_swatch_hex: u32,
        display_size: f32,
        enable_button_pick: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered_part = if enable_button_pick {
            self.btn_test.hovered.map(|b| match b {
                TestButton::Left => mouse_3d::PART_LEFT_CLICK,
                TestButton::Right => mouse_3d::PART_RIGHT_CLICK,
                TestButton::Middle => mouse_3d::PART_SCROLL_WHEEL,
                TestButton::Back => mouse_3d::PART_SIDE_BACK,
                TestButton::Forward => mouse_3d::PART_SIDE_FORWARD,
            })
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

        let render_px: u32 = 340;
        let key = Render3DKey {
            mesh_ptr: Arc::as_ptr(mesh) as usize,
            yaw_bits: self.orbit_yaw.to_bits(),
            pitch_bits: self.orbit_pitch.to_bits(),
            top_hex: top_swatch_hex,
            hovered: hovered_part,
            pressed_mask,
            size: render_px,
        };

        let frame = {
            let mut slot = self.cached_3d.borrow_mut();
            if slot.as_ref().is_none_or(|c| c.key != key) {
                let rendered = mouse_3d::render_mouse_3d(
                    mesh,
                    self.orbit_yaw,
                    self.orbit_pitch,
                    top_swatch_hex,
                    hovered_part,
                    pressed_mask,
                    render_px,
                );
                *slot = Some(CachedRender3D {
                    key,
                    frame: rendered,
                });
            }
            slot.as_ref().unwrap().frame.clone()
        };

        let bounds_ref = self.orbit_bounds.clone();
        let bounds_for_move = self.orbit_bounds.clone();
        let pick_frame = frame.clone();
        let is_dragging = self.orbit_dragging.is_some();

        div()
            .id(id)
            .relative()
            .w(px(display_size))
            .h(px(display_size))
            .flex_none()
            .cursor(if is_dragging {
                gpui::CursorStyle::ClosedHand
            } else {
                gpui::CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        this.orbit_yaw = -0.46;
                        this.orbit_pitch = 0.56;
                        this.orbit_dragging = None;
                    } else {
                        this.orbit_dragging =
                            Some((ev.position, this.orbit_yaw, this.orbit_pitch));
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                if let Some((start_pos, start_yaw, start_pitch)) = this.orbit_dragging {
                    let dx = f32::from(ev.position.x - start_pos.x);
                    let dy = f32::from(ev.position.y - start_pos.y);
                    this.orbit_yaw = start_yaw + dx * 0.013;
                    this.orbit_pitch = (start_pitch + dy * 0.012).clamp(-1.35, 1.45);
                    cx.notify();
                } else if enable_button_pick
                    && let Some(b) = *bounds_for_move.borrow()
                {
                    let bw = f32::from(b.size.width).max(1.0);
                    let bh = f32::from(b.size.height).max(1.0);
                    let u = f32::from(ev.position.x - b.origin.x) / bw;
                    let v = f32::from(ev.position.y - b.origin.y) / bh;
                    let picked = pick_frame.pick_uv(u, v).and_then(|p| match p {
                        mouse_3d::PART_LEFT_CLICK => Some(TestButton::Left),
                        mouse_3d::PART_RIGHT_CLICK => Some(TestButton::Right),
                        mouse_3d::PART_SCROLL_WHEEL => Some(TestButton::Middle),
                        mouse_3d::PART_SIDE_BACK => Some(TestButton::Back),
                        mouse_3d::PART_SIDE_FORWARD => Some(TestButton::Forward),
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
                cx.listener(|this, _, _, cx| {
                    if this.orbit_dragging.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.orbit_dragging.take().is_some() {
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

    // ── Overview: Clean Equal-Height Cockpit (Zero Duplication, Real Hardware Info) ──

    fn overview_tab(
        &self,
        dev: &DeviceState,
        image: Option<Arc<gpui::Image>>,
        mesh_3d: Option<Arc<MouseMesh3D>>,
        selected_color: Option<&str>,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let led = stage_led(dev);
        let led_lit = dev.online && dev.has_dpi_led && s.dpi_led_enabled;
        let led_breathing = s.dpi_led_mode == 2;
        let stage_count = s.active_stage_count();
        let epoch = self.nav_epoch;
        let dir = self.nav_dir;
        let hero = self
            .hero
            .as_ref()
            .filter(|h| h.device_id == dev.id)
            .map(|h| h.flight);
        let hero_mode = hero.is_some();

        // Showcase: an absolute surface layer + an opaque hero illustration.
        // Border width is folded into the padding (20 + 1) so geometry matches
        // the previous bordered panel exactly.
        let battery_chip = battery_warning(dev).map(|(msg, col)| {
            div()
                .px(px(12.0))
                .py(px(6.0))
                .rounded_full()
                .bg(col.alpha(0.10))
                .child(label(msg, 12.0, col).font_weight(FontWeight::MEDIUM))
        });

        let disp_name = display_name(dev);
        let variants = mouse_images::color_variants(&disp_name);
        let active_color_id = selected_color
            .filter(|cid| variants.iter().any(|v| v.id == *cid))
            .or_else(|| variants.first().map(|v| v.id));
        let color_picker = (variants.len() > 1).then(|| {
            let dots: Vec<AnyElement> = variants
                .iter()
                .enumerate()
                .map(|(ix, v)| {
                    let is_active = active_color_id == Some(v.id);
                    let dev_id = dev.id.clone();
                    let model_name = disp_name.clone();
                    let cid = v.id.to_string();
                    div()
                        .id(("mouse-color", ix))
                        .size(px(20.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .border_1()
                        .border_color(if is_active { ACCENT } else { Rgba::default() })
                        .hover(|s| {
                            s.border_color(if is_active { ACCENT } else { HAIRLINE_STRONG })
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.set_mouse_color(
                                    dev_id.clone(),
                                    model_name.clone(),
                                    cid.clone(),
                                    cx,
                                );
                            });
                        }))
                        .child(
                            div()
                                .size(px(13.0))
                                .rounded_full()
                                .bg(rgb(v.swatch))
                                .border_1()
                                .border_color(if v.swatch == 0x1e222b {
                                    HAIRLINE_STRONG
                                } else {
                                    rgb(0xffffff).alpha(0.18)
                                }),
                        )
                        .into_any_element()
                })
                .collect();

            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(5.0))
                .rounded_full()
                .bg(WELL)
                .border_1()
                .border_color(HAIRLINE)
                .children(dots)
        });

        let bat_col = battery_color(dev.battery, dev.charging, dev.online);
        let ring_caption = div()
            .mt(px(-22.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.0))
            .child(
                label(disp_name.clone(), 13.5, TEXT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .when(dev.charging, |d| d.child(icon("icons/bolt.svg", 11.5, POSITIVE)))
                    .child(
                        label(
                            if !dev.online {
                                "Sleeping".to_string()
                            } else if dev.charging {
                                format!("Charging · {}", battery_text(dev))
                            } else {
                                format!("{} · {}", battery_text(dev), link_label(dev))
                            },
                            11.5,
                            if dev.online { bat_col } else { TEXT_3 },
                        )
                        .font_weight(FontWeight::MEDIUM),
                    ),
            );

        let active_swatch_hex = active_color_id
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first())
            .map(|v| v.swatch)
            .unwrap_or(0x1e222b);

        let showcase_visual: AnyElement = if let Some(ref mesh) = mesh_3d {
            self.mouse_3d_viewport("ov-mouse-3d", mesh, active_swatch_hex, 232.0, false, cx)
        } else {
            hero_mouse(
                &self.hero_probe,
                SHOWCASE_HERO_KEY,
                1.08,
                MouseLook {
                    led,
                    lit: led_lit,
                    breathing: led_breathing,
                    image,
                },
                hero,
                viewport,
            )
            .into_any_element()
        };

        let showcase = div()
            .relative()
            .w(px(284.0))
            .flex_none()
            .p(px(21.0))
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap(px(12.0))
            .child(if hero_mode {
                // Settles softly (inset 10 → 0, fade) around the arriving mouse.
                settle_surface(("ov-surface", epoch), 40, 480, 10.0, panel())
            } else {
                panel().absolute().inset_0().into_any_element()
            })
            .child(
                div()
                    .relative()
                    .w(px(244.0))
                    .h(px(286.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(magsafe_battery_ring(
                                242.0,
                                6.0,
                                dev.battery,
                                dev.charging,
                                dev.online,
                            )),
                    )
                    .child(showcase_visual),
            )
            .child(if hero_mode {
                reveal(
                    ("ov-name-in", epoch),
                    Reveal::new(220, 380).offset(0.0, 6.0),
                    ring_caption,
                )
            } else {
                ring_caption.into_any_element()
            })
            .children(color_picker.map(|picker| {
                if hero_mode {
                    reveal(
                        ("ov-color-in", epoch),
                        Reveal::new(260, 380).offset(0.0, 6.0),
                        picker,
                    )
                } else {
                    picker.into_any_element()
                }
            }))
            .children(battery_chip.map(|chip| {
                if hero_mode {
                    reveal(
                        ("ov-chip-in", epoch),
                        Reveal::new(300, 380).offset(0.0, 6.0),
                        chip,
                    )
                } else {
                    chip.into_any_element()
                }
            }));
        let showcase = if hero_mode {
            showcase.into_any_element()
        } else {
            reveal(("ov-showcase-in", epoch), Reveal::nav(dir, 0), showcase)
        };

        // Right-hand cards cascade in sequentially (40ms stagger, upward float).
        let card_in = |i: u64| {
            if hero_mode {
                Reveal::new(120 + 40 * i, 440).offset(0.0, 12.0)
            } else {
                Reveal::nav(dir, 40 + 40 * i)
            }
        };

        // Onboard profile card.
        let profile_pills: Vec<AnyElement> = (0u8..4)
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
                    );
                }))
                .into_any_element()
            })
            .collect();

        let profile_card = panel()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(section_heading("Onboard profile"))
            .child(
                segmented_spring(
                    "spring-ov-profile",
                    Some((s.profile_index as usize).min(3)),
                    4,
                    profile_pills,
                )
                .w_full(),
            );

        // DPI stages card (smooth per-tile spring fill, border & glow).
        let stage_cards: Vec<AnyElement> = s
            .dpi_stages
            .iter()
            .take(stage_count)
            .enumerate()
            .map(|(i, st)| {
                let id = dev.id.clone();
                let is_active = i == s.active_dpi_index;
                let c = stage_rgb(st.color);
                let tile = div()
                    .id(("ov-stage", i))
                    .flex_1()
                    .rounded(px(9.0))
                    .px(px(14.0))
                    .py(px(12.0))
                    .cursor_pointer()
                    .border_1()
                    .when(!is_active, |d| {
                        d.hover(|st| st.bg(RAISED).border_color(HAIRLINE_STRONG))
                    })
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_dpi_edit(cx);
                        this.send(
                            DeviceCommand::SetActiveDpiStage {
                                device_id: id.clone(),
                                stage_index: i,
                            },
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(stage_dot(c, 8.0, is_active))
                            .child(label(format!("Stage {}", i + 1), 11.5, TEXT_2)),
                    )
                    .child(label(fmt_num(st.x), 21.0, TEXT).font_weight(FontWeight::SEMIBOLD));
                stage_card_spring(("spring-ov-stage", i), is_active, tile)
            })
            .collect();

        let dpi_card = panel()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(section_heading("DPI stages"))
            .child(div().w_full().flex().gap(px(10.0)).children(stage_cards));

        // Hardware details (clean user-facing specs; no raw USB hex ID or "Unknown").
        let dev_id = dev.id.clone();
        let fw = firmware_label(dev);
        let spec_cell = |k: &'static str, v: String| {
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(label(k, 12.0, TEXT_2))
                .child(
                    label(v, 13.0, TEXT)
                        .font_weight(FontWeight::MEDIUM)
                        .truncate(),
                )
        };
        let hardware_card = panel()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading("Hardware"))
                    .child(
                        button("ov-refresh-hw", "Refresh", ButtonKind::Secondary)
                            .h(px(26.0))
                            .px(px(10.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send(
                                    DeviceCommand::RefreshDevice {
                                        device_id: dev_id.clone(),
                                    },
                                    cx,
                                );
                            })),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(16.0))
                    .child(spec_cell("Sensor", dev.sensor.label().to_string()))
                    .child(spec_cell("Firmware", fw)),
            )
            .child(divider())
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(16.0))
                    .child(spec_cell("Connection", dev.connection.label().to_string()))
                    .child(spec_cell("Serial", dev.serial.clone())),
            );

        div()
            .w_full()
            .flex()
            .items_stretch()
            .gap(px(18.0))
            .child(showcase)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(px(14.0))
                    .child(reveal(("ov-profile-in", epoch), card_in(0), profile_card))
                    .child(reveal(("ov-dpi-in", epoch), card_in(1), dpi_card))
                    .child(reveal(("ov-hardware-in", epoch), card_in(2), hardware_card)),
            )
            .into_any_element()
    }

    // ── Performance: Balanced Grid, Aligned Log DPI Bar, All Real Controls ──

    fn performance_tab(&self, dev: &DeviceState, cx: &mut Context<Self>) -> AnyElement {
        let s = &dev.settings;
        let epoch = self.nav_epoch;
        let dir = self.nav_dir;
        let active_dpi = s.active_dpi();
        let min_dpi = dev.sensor.min_dpi();
        let max_dpi = dev.sensor.max_dpi();
        let stage_count = s.active_stage_count();
        let stage_markers: Vec<(u32, Rgba)> = s
            .dpi_stages
            .iter()
            .take(stage_count)
            .map(|st| (st.x, stage_rgb(st.color)))
            .collect();

        // 4 DPI Stage tiles with smooth per-tile spring fill, border & glow.
        let stage_cards: Vec<AnyElement> = s
            .dpi_stages
            .iter()
            .take(stage_count)
            .enumerate()
            .map(|(i, st)| {
                let id = dev.id.clone();
                let is_active = i == s.active_dpi_index;
                let c = stage_rgb(st.color);
                let tile = div()
                    .id(("perf-stage", i))
                    .flex_1()
                    .rounded(px(9.0))
                    .px(px(14.0))
                    .py(px(10.0))
                    .cursor_pointer()
                    .border_1()
                    .when(!is_active, |d| {
                        d.hover(|st| st.bg(RAISED).border_color(HAIRLINE_STRONG))
                    })
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.commit_dpi_edit(cx);
                        this.send(
                            DeviceCommand::SetActiveDpiStage {
                                device_id: id.clone(),
                                stage_index: i,
                            },
                            cx,
                        );
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(stage_dot(c, 8.0, is_active))
                            .child(label(format!("Stage {}", i + 1), 11.5, TEXT_2)),
                    )
                    .child(label(fmt_num(st.x), 19.0, TEXT).font_weight(FontWeight::SEMIBOLD));
                stage_card_spring(("spring-perf-stage", i), is_active, tile)
            })
            .collect();

        // Single clean joined stepper: [ − | 800 DPI (click to type) | + ] (±50 click, ±200 Shift+click).
        let is_editing_dpi = self.dpi_edit_text.is_some();
        let edit_display = self.dpi_edit_text.clone().unwrap_or_default();
        let edit_fresh = self.dpi_edit_fresh;

        let dpi_field = div()
            .id("dpi-inline-input")
            .min_w(px(102.0))
            .h_full()
            .px(px(12.0))
            .cursor_text()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .when(is_editing_dpi, |d| d.bg(ACCENT.alpha(0.12)))
            .when(!is_editing_dpi, |d| d.hover(|st| st.bg(RAISED)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.start_dpi_edit(active_dpi, window, cx);
            }))
            .when(!is_editing_dpi, |d| {
                d.child(
                    label(format!("{} DPI", fmt_num(active_dpi)), 12.5, TEXT)
                        .font_weight(FontWeight::SEMIBOLD),
                )
            })
            .when(is_editing_dpi, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .px(px(if edit_fresh { 5.0 } else { 0.0 }))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .when(edit_fresh && !edit_display.is_empty(), |s| {
                                    s.bg(ACCENT.alpha(0.32))
                                })
                                .child(
                                    label(
                                        if edit_display.is_empty() {
                                            " ".to_string()
                                        } else {
                                            edit_display.clone()
                                        },
                                        12.5,
                                        TEXT,
                                    )
                                    .font_weight(FontWeight::SEMIBOLD),
                                ),
                        )
                        .child(
                            div()
                                .w(px(1.5))
                                .h(px(14.0))
                                .rounded_full()
                                .bg(ACCENT)
                                .with_animation(
                                    "dpi-caret-blink",
                                    Animation::new(Duration::from_millis(900))
                                        .repeat()
                                        .with_easing(pulsating_between(0.15, 1.0)),
                                    |el, alpha| el.opacity(alpha),
                                ),
                        ),
                )
                .child(label("DPI", 11.5, TEXT_3).font_weight(FontWeight::MEDIUM))
            });

        // Joined stepper: concentric inner radii (7 = 8 − 1px border) on the end
        // caps so hover/press fills hug the rounded track; while typing, an
        // accent focus ring + glow (painted outside the clip mask, never cut).
        let dpi_stepper = div()
            .h(px(30.0))
            .rounded(px(8.0))
            .bg(WELL)
            .border_1()
            .border_color(if is_editing_dpi {
                ACCENT.alpha(0.8)
            } else {
                HAIRLINE_STRONG
            })
            .when(is_editing_dpi, |d| d.shadow(vec![glow(ACCENT, 0.22, 8.0, 0.0)]))
            .overflow_hidden()
            .flex()
            .items_center()
            .child(
                div()
                    .id("dpi-step-dec")
                    .w(px(32.0))
                    .h_full()
                    .rounded_l(px(7.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT_2)
                    .hover(|st| st.bg(HOVER).text_color(TEXT))
                    .active(|st| st.bg(SELECTED_PILL).text_color(TEXT))
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                        let step = if ev.modifiers().shift { -200 } else { -50 };
                        this.adjust_dpi(step, cx);
                    }))
                    .child("−"),
            )
            .child(vdivider(18.0))
            .child(dpi_field)
            .child(vdivider(18.0))
            .child(
                div()
                    .id("dpi-step-inc")
                    .w(px(32.0))
                    .h_full()
                    .rounded_r(px(7.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT_2)
                    .hover(|st| st.bg(HOVER).text_color(TEXT))
                    .active(|st| st.bg(SELECTED_PILL).text_color(TEXT))
                    .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                        let step = if ev.modifiers().shift { 200 } else { 50 };
                        this.adjust_dpi(step, cx);
                    }))
                    .child("+"),
            );

        let dpi_panel = panel()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(10.0))
                            .child(section_heading("Sensitivity"))
                            .child(label(
                                format!(
                                    "Stage {} · Profile {}",
                                    s.active_dpi_index + 1,
                                    s.profile_index + 1
                                ),
                                12.0,
                                TEXT_3,
                            )),
                    )
                    .child(dpi_stepper),
            )
            .child(div().w_full().flex().gap(px(10.0)).children(stage_cards))
            .child(dpi_scale_bar(active_dpi, min_dpi, max_dpi, &stage_markers));

        // Left column: Polling rate (Hz) + Click debounce (ms) + Lift-off distance (mm).
        // Units consistently placed in section headings across all three controls.
        let supported = dev.supported_polling_rates();
        let rates: [u32; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
        let rate_active = rates.iter().position(|&hz| hz == s.polling_rate_hz);
        let rate_pills: Vec<AnyElement> = rates
            .into_iter()
            .map(|hz| {
                let id = dev.id.clone();
                let ok = supported.contains(&hz);
                segment(
                    ("perf-rate", hz as usize),
                    fmt_num(hz),
                    s.polling_rate_hz == hz,
                    ok,
                )
                .when(ok, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetPollingRate {
                                device_id: id.clone(),
                                hz,
                            },
                            cx,
                        );
                    }))
                })
                .into_any_element()
            })
            .collect();

        let polling_panel = panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading("Polling rate (Hz)"))
                    .when(s.polling_rate_hz >= 4000, |d| {
                        d.child(label("Higher battery use", 11.5, WARNING))
                    }),
            )
            .child(segmented_spring("spring-perf-rate", rate_active, rates.len(), rate_pills).w_full());

        let debounces: [u8; 7] = [0, 1, 2, 4, 8, 15, 20];
        let debounce_active = debounces.iter().position(|&ms| ms == s.debounce_ms);
        let debounce_pills: Vec<AnyElement> = debounces
            .into_iter()
            .map(|ms| {
                let id = dev.id.clone();
                segment(
                    ("perf-debounce", ms as usize),
                    format!("{ms}"),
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
                    );
                }))
                .into_any_element()
            })
            .collect();

        let debounce_panel = panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading("Click debounce (ms)"))
                    .when(debounce_active.is_none(), |d| {
                        d.child(label(format!("{} ms", s.debounce_ms), 11.5, TEXT_2))
                    }),
            )
            .child(
                segmented_spring(
                    "spring-perf-debounce",
                    debounce_active,
                    debounces.len(),
                    debounce_pills,
                )
                .w_full(),
            );

        let active_lod = if (1..=3).contains(&s.lod_level) {
            s.lod_level
        } else {
            1
        };
        // ATK Hub v3 protocol convention across COMPX & BitMouse:
        // 3 = 0.7 mm, 1 = 1.0 mm, 2 = 2.0 mm.
        let lods: [(u8, &str); 3] = [(3, "0.7"), (1, "1.0"), (2, "2.0")];
        let lod_active = lods.iter().position(|&(lvl, _)| lvl == active_lod);
        let lod_pills: Vec<AnyElement> = lods
            .into_iter()
            .map(|(lvl, lbl)| {
                let id = dev.id.clone();
                segment(("perf-lod", lvl as usize), lbl, active_lod == lvl, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetLod {
                                device_id: id.clone(),
                                level: lvl,
                            },
                            cx,
                        );
                    }))
                    .into_any_element()
            })
            .collect();

        let lod_panel = panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(section_heading("Lift-off distance (mm)"))
            .child(segmented_spring("spring-perf-lod", lod_active, lods.len(), lod_pills).w_full());

        // Right column: Sensor sampling rate (3 modes) + Sensor tuning + Power (& optional DPI LED).
        let supports_max_fps = !matches!(
            dev.sensor,
            crate::models::SensorKind::Paw3311
                | crate::models::SensorKind::Paw3315
                | crate::models::SensorKind::Paw3395Se
                | crate::models::SensorKind::Paw3320
        );
        let max_fps_label = match dev.sensor {
            crate::models::SensorKind::Paw3950
            | crate::models::SensorKind::Paw3950Dm
            | crate::models::SensorKind::Paw3950Ultra
            | crate::models::SensorKind::Paw3955Master => "20K FPS",
            _ => "13K FPS",
        };
        let active_sensor_mode = s.sensor_mode.min(if supports_max_fps { 2 } else { 1 });
        let sampling_modes: [(u8, &str, bool); 3] = [
            (0, "Standard", true),
            (1, "Competitive", true),
            (2, max_fps_label, supports_max_fps),
        ];
        let sampling_active = sampling_modes
            .iter()
            .position(|&(m, _, _)| m == active_sensor_mode);
        let sampling_pills: Vec<AnyElement> = sampling_modes
            .into_iter()
            .map(|(mode, lbl, ok)| {
                let id = dev.id.clone();
                segment(
                    ("perf-sensor-mode", mode as usize),
                    lbl,
                    active_sensor_mode == mode,
                    ok,
                )
                .when(ok, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetSensorMode {
                                device_id: id.clone(),
                                mode,
                            },
                            cx,
                        );
                    }))
                })
                .into_any_element()
            })
            .collect();

        let sampling_panel = panel()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading("Sensor sampling rate"))
                    .when(active_sensor_mode == 2, |d| {
                        d.child(label("Higher battery use", 11.5, WARNING))
                    }),
            )
            .child(
                segmented_spring(
                    "spring-perf-sensor-mode",
                    sampling_active,
                    sampling_modes.len(),
                    sampling_pills,
                )
                .w_full(),
            );

        let id_ms = dev.id.clone();
        let id_rc = dev.id.clone();
        let id_as = dev.id.clone();
        let ms_on = s.motion_sync;
        let rc_on = s.ripple_control;
        let as_on = s.angle_snapping;

        let sensor_panel = panel()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                toggle_row(
                    "perf-motion-sync",
                    "Motion sync",
                    Some("Syncs sensor polling to USB interval".into()),
                    ms_on,
                    true,
                )
                .py(px(12.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetMotionSync {
                            device_id: id_ms.clone(),
                            enabled: !ms_on,
                        },
                        cx,
                    );
                })),
            )
            .child(divider())
            .child(
                toggle_row(
                    "perf-ripple",
                    "Ripple control",
                    Some("Smooths sensor jitter at high DPI".into()),
                    rc_on,
                    true,
                )
                .py(px(12.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetRippleControl {
                            device_id: id_rc.clone(),
                            enabled: !rc_on,
                        },
                        cx,
                    );
                })),
            )
            .child(divider())
            .child(
                toggle_row(
                    "perf-angle",
                    "Angle snapping",
                    Some("Straightens near-horizontal cursor lines".into()),
                    as_on,
                    true,
                )
                .py(px(12.5))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send(
                        DeviceCommand::SetAngleSnapping {
                            device_id: id_as.clone(),
                            enabled: !as_on,
                        },
                        cx,
                    );
                })),
            );

        let sleep_id = dev.id.clone();
        let sleep_on = s.sleep_enabled;
        let sleep_secs = s.sleep_secs;
        let sleeps: [(u16, &str); 6] = [
            (30, "30s"),
            (60, "1m"),
            (120, "2m"),
            (180, "3m"),
            (300, "5m"),
            (1200, "20m"),
        ];
        let sleep_active = sleeps.iter().position(|&(secs, _)| secs == s.sleep_secs);
        let custom_sleep_label = if sleep_on && sleep_active.is_none() && sleep_secs > 0 {
            if sleep_secs % 60 == 0 {
                Some(format!("{}m", sleep_secs / 60))
            } else {
                Some(format!("{sleep_secs}s"))
            }
        } else {
            None
        };
        let sleep_pills: Vec<AnyElement> = sleeps
            .into_iter()
            .map(|(secs, lbl)| {
                let id = dev.id.clone();
                segment(("perf-sleep", secs as usize), lbl, s.sleep_secs == secs, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetSleep {
                                device_id: id.clone(),
                                enabled: true,
                                secs,
                            },
                            cx,
                        );
                    }))
                    .into_any_element()
            })
            .collect();

        let led_id = dev.id.clone();
        let led_on = s.dpi_led_enabled;
        let cur_mode = if s.dpi_led_mode == 2 { 2 } else { 1 };
        let led_modes: [(u8, &str); 2] = [(1, "Steady"), (2, "Breathing")];
        let led_active = led_modes.iter().position(|&(m, _)| m == cur_mode);
        let led_mode_pills: Vec<AnyElement> = led_modes
            .into_iter()
            .map(|(m, lbl)| {
                let id = dev.id.clone();
                segment(("perf-led-mode", m as usize), lbl, cur_mode == m, true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send(
                            DeviceCommand::SetDpiLed {
                                device_id: id.clone(),
                                enabled: true,
                                mode: m,
                            },
                            cx,
                        );
                    }))
                    .into_any_element()
            })
            .collect();

        let power_led_panel = panel()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(56.0))
                    .px(px(16.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(label("Smart sleep", 13.0, TEXT).font_weight(FontWeight::MEDIUM))
                            .when_some(custom_sleep_label, |d, txt| {
                                d.child(label(txt, 11.5, TEXT_2))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .when(sleep_on, |d| {
                                d.child(animate_reveal(
                                    "reveal-sleep-pills",
                                    segmented_spring(
                                        "spring-perf-sleep",
                                        sleep_active,
                                        sleeps.len(),
                                        sleep_pills,
                                    )
                                    .w(px(236.0)),
                                ))
                            })
                            .child(
                                div()
                                    .id("perf-smart-sleep")
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send(
                                            DeviceCommand::SetSleep {
                                                device_id: sleep_id.clone(),
                                                enabled: !sleep_on,
                                                secs: if sleep_secs >= 30 { sleep_secs } else { 180 },
                                            },
                                            cx,
                                        );
                                    }))
                                    .child(switch("sw-smart-sleep", sleep_on, true)),
                            ),
                    ),
            )
            .when(dev.has_dpi_led, |p| {
                p.child(divider()).child(
                    div()
                        .h(px(56.0))
                        .px(px(16.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            label("DPI indicator LED", 13.0, TEXT)
                                .font_weight(FontWeight::MEDIUM),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .when(led_on, |d| {
                                    d.child(animate_reveal(
                                        "reveal-led-pills",
                                        segmented_spring(
                                            "spring-perf-led",
                                            led_active,
                                            led_modes.len(),
                                            led_mode_pills,
                                        )
                                        .w(px(156.0)),
                                    ))
                                })
                                .child(
                                    div()
                                        .id("perf-led-toggle")
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.send(
                                                DeviceCommand::SetDpiLed {
                                                    device_id: led_id.clone(),
                                                    enabled: !led_on,
                                                    mode: cur_mode,
                                                },
                                                cx,
                                            );
                                        }))
                                        .child(switch("sw-dpi-led", led_on, true)),
                                ),
                        ),
                )
            });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(reveal(("perf-dpi-in", epoch), Reveal::nav(dir, 0), dpi_panel))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(reveal(("perf-poll-in", epoch), Reveal::nav(dir, 45), polling_panel))
                            .child(reveal(
                                ("perf-debounce-in", epoch),
                                Reveal::nav(dir, 85),
                                debounce_panel,
                            ))
                            .child(reveal(("perf-lod-in", epoch), Reveal::nav(dir, 125), lod_panel)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(reveal(
                                ("perf-sampling-in", epoch),
                                Reveal::nav(dir, 55),
                                sampling_panel,
                            ))
                            .child(reveal(
                                ("perf-sensor-in", epoch),
                                Reveal::nav(dir, 95),
                                sensor_panel,
                            ))
                            .child(reveal(
                                ("perf-power-in", epoch),
                                Reveal::nav(dir, 135),
                                power_led_panel,
                            )),
                    ),
            )
            .into_any_element()
    }

    // ── Buttons Tab: Interactive Button Hotspot Map & Live Switch/Chatter Tester ──

    fn buttons_tab(
        &self,
        dev: &DeviceState,
        image: Option<Arc<gpui::Image>>,
        mesh_3d: Option<Arc<MouseMesh3D>>,
        selected_color: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &dev.settings;
        let led = stage_led(dev);
        let led_lit = dev.online && dev.has_dpi_led && s.dpi_led_enabled;
        let led_breathing = s.dpi_led_mode == 2;
        let epoch = self.nav_epoch;
        let dir = self.nav_dir;

        let disp_name = display_name(dev);
        let variants = mouse_images::color_variants(&disp_name);
        let active_swatch_hex = selected_color
            .and_then(|cid| variants.iter().find(|v| v.id == cid))
            .or_else(|| variants.first())
            .map(|v| v.swatch)
            .unwrap_or(0x1e222b);

        let scroll_dir = self.btn_test.recent_scroll_dir();
        let active_caption = self
            .btn_test
            .pressed
            .iter()
            .enumerate()
            .find_map(|(i, &p)| p.then_some(TestButton::ALL[i].label()))
            .or_else(|| self.btn_test.hovered.map(TestButton::label))
            .or_else(|| match scroll_dir {
                1 => Some("Scroll up"),
                -1 => Some("Scroll down"),
                _ => None,
            })
            .unwrap_or("Hover or click any mouse button");

        // Helper for interactive button hotspot zones overlaid cleanly on top of the mouse render
        // (`mouse_visual(1.16)` = 185.6 x 278.4 px).
        let hotspot = |btn: TestButton,
                       left: f32,
                       top: f32,
                       w: f32,
                       h: f32,
                       radius: f32| {
            let pressed = self.btn_test.pressed[btn as usize];
            let hovered = self.btn_test.hovered == Some(btn);
            let lit = pressed || hovered;
            div()
                .id(("mouse-zone", btn as usize))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .cursor_pointer()
                .bg(if pressed {
                    ACCENT.alpha(0.36)
                } else if hovered {
                    ACCENT.alpha(0.18)
                } else {
                    Rgba::default()
                })
                .border_1()
                .border_color(if pressed {
                    ACCENT
                } else if hovered {
                    ACCENT.alpha(0.75)
                } else {
                    HAIRLINE
                })
                .when(lit, |d| {
                    d.shadow(vec![
                        gpui::BoxShadow::new(px(0.0), px(0.0), ACCENT.alpha(0.35).into())
                            .blur_radius(px(12.0)),
                    ])
                })
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.btn_test.hovered = Some(btn);
                    } else if this.btn_test.hovered == Some(btn) {
                        this.btn_test.hovered = None;
                    }
                    cx.notify();
                }))
        };

        let left_visual: AnyElement = if let Some(ref mesh) = mesh_3d {
            self.mouse_3d_viewport("btn-mouse-3d", mesh, active_swatch_hex, 240.0, true, cx)
        } else {
            div()
                .relative()
                .w(px(186.0))
                .h(px(278.0))
                .flex()
                .items_center()
                .justify_center()
                .child(mouse_visual(
                    1.16,
                    &MouseLook {
                        led,
                        lit: led_lit,
                        breathing: led_breathing,
                        image,
                    },
                ))
                // Left click (LMB)
                .child(hotspot(TestButton::Left, 24.0, 12.0, 58.0, 96.0, 14.0))
                // Right click (RMB)
                .child(hotspot(TestButton::Right, 104.0, 12.0, 58.0, 96.0, 14.0))
                // Middle / Scroll wheel
                .child(hotspot(TestButton::Middle, 84.0, 32.0, 18.0, 48.0, 9.0))
                // Side Forward (upper thumb button)
                .child(hotspot(TestButton::Forward, 10.0, 94.0, 14.0, 34.0, 6.0))
                // Side Back (lower thumb button)
                .child(hotspot(TestButton::Back, 10.0, 134.0, 14.0, 34.0, 6.0))
                .into_any_element()
        };

        let left_showcase = panel()
            .w(px(284.0))
            .flex_none()
            .p(px(20.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .child(left_visual)
            .child(
                div()
                    .px(px(12.0))
                    .py(px(5.0))
                    .rounded_full()
                    .bg(WELL)
                    .border_1()
                    .border_color(HAIRLINE)
                    .child(label(active_caption, 12.0, TEXT_2).font_weight(FontWeight::MEDIUM)),
            );

        // Right side: Live click & scroll pad + switch telemetry & chatter detector.
        let total_clicks: u32 = self.btn_test.counts.iter().sum();
        let total_chatter: u32 = self.btn_test.chatter_hits.iter().sum();

        let test_pad = div()
            .id("button-test-pad")
            .w_full()
            .h(px(92.0))
            .rounded(px(10.0))
            .bg(WELL)
            .border_1()
            .border_color(if self.btn_test.pressed.iter().any(|&p| p) || scroll_dir != 0 {
                ACCENT.alpha(0.85)
            } else {
                HAIRLINE_STRONG
            })
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(20.0));
                this.btn_test.on_scroll(f32::from(delta.y));
                cx.notify();
            }))
            .child(
                label("Click or scroll here to test every switch", 13.0, TEXT)
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(label(
                if total_clicks == 0 {
                    "Tests LMB, RMB, Middle, Side Back/Forward, Scroll & <80ms chatter".to_string()
                } else if total_chatter > 0 {
                    format!(
                        "{} clicks recorded · {} double-click chatter hit(s) (<80 ms)",
                        total_clicks, total_chatter
                    )
                } else {
                    format!("{} clicks recorded · Switches clean (0 chatter)", total_clicks)
                },
                11.5,
                if total_chatter > 0 { WARNING } else { TEXT_3 },
            ));

        let rows: Vec<AnyElement> = TestButton::ALL
            .into_iter()
            .map(|btn| {
                let i = btn as usize;
                let pressed = self.btn_test.pressed[i];
                let hovered = self.btn_test.hovered == Some(btn);
                let count = self.btn_test.counts[i];
                let min_ms = self.btn_test.min_interval_ms[i];
                let chatter = self.btn_test.chatter_hits[i];

                div()
                    .w_full()
                    .h(px(36.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(if pressed {
                        SELECTED_PILL
                    } else if hovered {
                        HOVER
                    } else {
                        WELL
                    })
                    .border_1()
                    .border_color(if pressed { ACCENT.alpha(0.75) } else { HAIRLINE })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded_full()
                                    .bg(if pressed {
                                        ACCENT
                                    } else if chatter > 0 {
                                        WARNING
                                    } else if count > 0 {
                                        POSITIVE
                                    } else {
                                        TEXT_DISABLED
                                    }),
                            )
                            .child(
                                label(btn.label(), 12.5, TEXT).font_weight(FontWeight::MEDIUM),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(label(
                                min_ms.map_or("—".into(), |ms| format!("min {ms} ms")),
                                11.5,
                                if chatter > 0 { WARNING } else { TEXT_3 },
                            ))
                            .child(
                                label(format!("{count}"), 12.5, if count > 0 { TEXT } else { TEXT_3 })
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let scroll_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .h(px(34.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(if scroll_dir > 0 { SELECTED_PILL } else { WELL })
                    .border_1()
                    .border_color(if scroll_dir > 0 { ACCENT.alpha(0.75) } else { HAIRLINE })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("Scroll up", 12.0, TEXT_2).font_weight(FontWeight::MEDIUM))
                    .child(
                        label(format!("{}", self.btn_test.scroll_up), 12.5, TEXT)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(34.0))
                    .px(px(12.0))
                    .rounded(px(8.0))
                    .bg(if scroll_dir < 0 { SELECTED_PILL } else { WELL })
                    .border_1()
                    .border_color(if scroll_dir < 0 { ACCENT.alpha(0.75) } else { HAIRLINE })
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label("Scroll down", 12.0, TEXT_2).font_weight(FontWeight::MEDIUM))
                    .child(
                        label(format!("{}", self.btn_test.scroll_down), 12.5, TEXT)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            );

        let right_panel = panel()
            .flex_1()
            .min_w(px(0.0))
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading("Button & switch tester"))
                    .child(
                        button("btn-test-reset", "Reset", ButtonKind::Ghost)
                            .h(px(26.0))
                            .px(px(10.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.btn_test.reset();
                                cx.notify();
                            })),
                    ),
            )
            .child(test_pad)
            .child(div().w_full().flex().flex_col().gap(px(6.0)).children(rows))
            .child(scroll_row);

        let mut container = div()
            .w_full()
            .flex()
            .items_stretch()
            .gap(px(16.0))
            .on_any_mouse_down(cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                if let Some(btn) = TestButton::from_mouse_button(ev.button) {
                    this.btn_test.on_down(btn);
                    cx.notify();
                }
            }));

        for (mb, tb) in [
            (MouseButton::Left, TestButton::Left),
            (MouseButton::Right, TestButton::Right),
            (MouseButton::Middle, TestButton::Middle),
            (MouseButton::Navigate(NavigationDirection::Back), TestButton::Back),
            (MouseButton::Navigate(NavigationDirection::Forward), TestButton::Forward),
        ] {
            container = container
                .on_mouse_up(
                    mb,
                    cx.listener(move |this, _, _, cx| {
                        this.btn_test.on_up(tb);
                        cx.notify();
                    }),
                )
                .on_mouse_up_out(
                    mb,
                    cx.listener(move |this, _, _, cx| {
                        this.btn_test.on_up(tb);
                        cx.notify();
                    }),
                );
        }

        container
            .child(reveal(("btn-left-in", epoch), Reveal::nav(dir, 0), left_showcase))
            .child(reveal(("btn-right-in", epoch), Reveal::nav(dir, 45), right_panel))
            .into_any_element()
    }

    // ── Screen 3: Settings (Clean App-Wide macOS Inset-Grouped Page, Zero Clipping) ──

    fn settings_screen(
        &self,
        window: &Window,
        snap: &Snapshot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let left = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .id("settings-back")
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .hover(|s| s.bg(HOVER))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.close_settings(cx)))
                    .child(icon("icons/chevron-left.svg", 15.0, TEXT_2))
                    .child(label("Back", 13.0, TEXT_2).font_weight(FontWeight::MEDIUM)),
            )
            .child(vdivider(16.0))
            .child(label("Settings", 14.5, TEXT).font_weight(FontWeight::SEMIBOLD))
            .into_any_element();

        let bar = self.unified_bar(window, snap, left, None, div().into_any_element(), cx);

        let s = &snap.settings;
        let epoch = self.nav_epoch;
        let tray_noun = if cfg!(target_os = "macos") {
            "menu bar"
        } else {
            "system tray"
        };

        // 1. General
        let general_group = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_heading("General"))
            .child(
                panel()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        toggle_row(
                            "set-launch-login",
                            "Launch at login",
                            Some("Open GearApp automatically when you log in".into()),
                            s.launch_at_login,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core
                                .update(cx, |core, cx| core.toggle_launch_at_login(cx));
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-start-hidden",
                            "Start hidden",
                            Some(if s.launch_at_login {
                                format!("Open quietly in the {tray_noun} without showing the window")
                                    .into()
                            } else {
                                "Requires Launch at login to be enabled".into()
                            }),
                            s.start_minimized && s.launch_at_login,
                            s.launch_at_login,
                        )
                        .when(s.launch_at_login, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| {
                                this.core
                                    .update(cx, |core, cx| core.toggle_start_minimized(cx));
                            }))
                        }),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-run-bg",
                            "Keep running when closed",
                            Some(
                                format!("Stay in the {tray_noun} for battery and DPI alerts").into(),
                            ),
                            s.run_in_background,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core
                                .update(cx, |core, cx| core.toggle_run_in_background(cx));
                        })),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-3d-models",
                            "3D mouse models",
                            Some("Show interactive rotatable 3D models when available".into()),
                            s.show_3d_models,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core
                                .update(cx, |core, cx| core.toggle_show_3d_models(cx));
                        })),
                    ),
            );

        // 2. Notifications
        let notifications_group = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_heading("Notifications"))
                    .child(
                        button("set-test-notify", "Test", ButtonKind::Ghost)
                            .h(px(24.0))
                            .px(px(8.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.send_test_dpi_notification(cx);
                                });
                            })),
                    ),
            )
            .child(
                panel()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        toggle_row(
                            "set-low-bat",
                            "Low battery alerts",
                            Some("Notify at 20% and 5% remaining".into()),
                            s.low_battery_alert,
                            true,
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
                            "set-charging-alert",
                            "Charging status",
                            Some("Notify when plugged in, fully charged, or unplugged".into()),
                            s.charging_alert,
                            true,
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
                            "set-dpi-alert",
                            "DPI changes",
                            Some("Notify when changed via the mouse button".into()),
                            s.dpi_change_alert,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.dpi_change_alert = !core.settings.dpi_change_alert;
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    ),
            );

        // 3. Updates
        let (update_text, update_color) = match &snap.update_status {
            UpdateStatus::Idle => ("Ready to check".into(), TEXT_3),
            UpdateStatus::Checking => ("Checking GitHub Releases…".into(), TEXT_2),
            UpdateStatus::UpToDate { .. } => ("Up to date".into(), TEXT_2),
            UpdateStatus::Available(r) => (format!("v{} available", r.version), ACCENT),
            UpdateStatus::Downloading { version } => (format!("Downloading v{version}…"), ACCENT),
            UpdateStatus::InstalledRestarting { version } => {
                (format!("Installed v{version} — restarting…"), TEXT_2)
            }
            UpdateStatus::Error(err) => (err.clone(), CRITICAL),
        };
        let available = match &snap.update_status {
            UpdateStatus::Available(r) => Some(r.clone()),
            _ => None,
        };

        let updates_group = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(section_heading("Updates"))
            .child(
                panel()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        label(format!("GearApp v{CURRENT_VERSION}"), 13.5, TEXT)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(label(update_text, 12.0, update_color)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when_some(available, |d, rel| {
                                        let ver = rel.version.clone();
                                        d.child(
                                            button(
                                                "set-install-update",
                                                format!("Install v{ver}"),
                                                ButtonKind::Primary,
                                            )
                                            .on_click(cx.listener(
                                                move |this, _, _, cx| {
                                                    let r = rel.clone();
                                                    this.core.update(cx, |core, cx| {
                                                        core.trigger_update_install(r, false, cx);
                                                    });
                                                },
                                            )),
                                        )
                                    })
                                    .child(
                                        button(
                                            "set-check-updates",
                                            "Check now",
                                            ButtonKind::Secondary,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.core.update(cx, |core, cx| {
                                                core.trigger_update_check(true, cx)
                                            });
                                        })),
                                    ),
                            ),
                    )
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-auto-check",
                            "Check for updates automatically",
                            Some("On launch and on a background schedule".into()),
                            s.auto_check_updates,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.core.update(cx, |core, cx| {
                                core.settings.auto_check_updates =
                                    !core.settings.auto_check_updates;
                                core.last_update_check = Instant::now();
                                core.save_settings();
                                cx.notify();
                            });
                        })),
                    )
                    .child(divider())
                    .child({
                        let intervals = [1u32, 6, 24];
                        let active_idx = intervals
                            .iter()
                            .position(|&h| h == s.update_check_interval_hours)
                            .or(Some(1));
                        let enabled = s.auto_check_updates;
                        let seg_items: Vec<AnyElement> = intervals
                            .into_iter()
                            .map(|hrs| {
                                let active = s.update_check_interval_hours == hrs;
                                segment(
                                    ("set-update-interval", hrs as usize),
                                    format!("{hrs}h"),
                                    active,
                                    enabled,
                                )
                                .when(enabled, |d| {
                                    d.on_click(cx.listener(move |this, _, _, cx| {
                                        this.core.update(cx, |core, cx| {
                                            core.settings.update_check_interval_hours = hrs;
                                            core.save_settings();
                                            cx.notify();
                                        });
                                    }))
                                })
                                .into_any_element()
                            })
                            .collect();
                        div()
                            .px(px(16.0))
                            .py(px(10.5))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(18.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        label(
                                            "Check interval",
                                            13.0,
                                            if enabled { TEXT } else { TEXT_DISABLED },
                                        )
                                        .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(label(
                                        if enabled {
                                            "How often GearApp checks GitHub Releases"
                                        } else {
                                            "Enable automatic checks first"
                                        },
                                        12.0,
                                        if enabled { TEXT_3 } else { TEXT_DISABLED },
                                    )),
                            )
                            .child(
                                div()
                                    .w(px(168.0))
                                    .flex_none()
                                    .child(segmented_spring(
                                        "set-update-interval-pill",
                                        if enabled { active_idx } else { None },
                                        intervals.len(),
                                        seg_items,
                                    )),
                            )
                    })
                    .child(divider())
                    .child(
                        toggle_row(
                            "set-auto-install",
                            "Install updates automatically",
                            Some(
                                if s.auto_check_updates {
                                    "Download, install, and restart automatically when found"
                                } else {
                                    "Enable automatic checks first"
                                }
                                .into(),
                            ),
                            s.auto_check_updates && s.auto_install_updates,
                            s.auto_check_updates,
                        )
                        .when(s.auto_check_updates, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| {
                                this.core.update(cx, |core, cx| {
                                    core.settings.auto_install_updates =
                                        !core.settings.auto_install_updates;
                                    core.save_settings();
                                    cx.notify();
                                });
                            }))
                        }),
                    ),
            );

        div()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .flex()
            .flex_col()
            .child(bar)
            .children(self.update_banner(snap, cx))
            .children(self.error_banner(snap))
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_y_scroll()
                    // Tight macOS-style cascade: each inset group floats up 10px
                    // and fades in, 45ms apart, on a critically-damped curve.
                    .child(
                        div()
                            .w_full()
                            .max_w(px(760.0))
                            .mx_auto()
                            .px(px(28.0))
                            .py(px(18.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(reveal(
                                ("settings-general-in", epoch),
                                Reveal::new(0, 380).offset(0.0, 10.0),
                                general_group,
                            ))
                            .child(reveal(
                                ("settings-notify-in", epoch),
                                Reveal::new(45, 380).offset(0.0, 10.0),
                                notifications_group,
                            ))
                            .child(reveal(
                                ("settings-updates-in", epoch),
                                Reveal::new(90, 380).offset(0.0, 10.0),
                                updates_group,
                            )),
                    ),
            )
            .into_any_element()
    }
}

impl Render for GearAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = Snapshot::capture(self.core.read(cx));

        let body: AnyElement = match self.screen {
            Screen::Devices => self.devices_screen(window, &snap, cx),
            Screen::Studio => match &snap.selected {
                Some(dev) => self.studio_screen(window, &snap, dev, cx),
                None => self.devices_screen(window, &snap, cx),
            },
            Screen::Settings => self.settings_screen(window, &snap, cx),
        };

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.commit_dpi_edit(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.open_settings(cx);
            }))
            .on_action(|_: &CloseWindow, window, cx| {
                let core_entity = cx.global::<CoreGlobal>().0.clone();
                let run_in_bg = core_entity.read(cx).settings.run_in_background;
                window.remove_window();
                if !run_in_bg {
                    core_entity.update(cx, |core, _| {
                        core.instance_guard.take();
                    });
                    cx.quit();
                }
            })
            .on_action(|_: &MinimizeWindow, window, _| {
                window.minimize_window();
            })
            .on_action(|_: &ToggleFullScreen, window, _| {
                window.toggle_fullscreen();
            })
            .on_action(|_: &ExitFullScreen, window, _| {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            })
            .size_full()
            .bg(CANVAS)
            .flex()
            .flex_col()
            .child(body)
    }
}

#[cfg(target_os = "macos")]
static MACOS_NOTIFY_ISSUE: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
fn set_macos_notification_issue(issue: Option<String>) {
    let lock = MACOS_NOTIFY_ISSUE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = issue;
    }
}

#[cfg(target_os = "macos")]
fn macos_notification_issue() -> Option<String> {
    let lock = MACOS_NOTIFY_ISSUE.get_or_init(|| std::sync::Mutex::new(None));
    lock.lock().ok().and_then(|g| g.clone())
}

#[cfg(target_os = "macos")]
fn request_macos_notification_permission() {
    use block2::RcBlock;
    use objc2_foundation::{NSBundle, NSError};
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

    // Only touch UNUserNotificationCenter inside a real .app bundle (it aborts when unbundled).
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        set_macos_notification_issue(Some(
            "Launch GearApp.app from Applications to enable macOS notifications.".into(),
        ));
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let completion = RcBlock::new(|granted: objc2::runtime::Bool, err: *mut NSError| {
        if let Some(error) = unsafe { err.as_ref() } {
            set_macos_notification_issue(Some(format!(
                "macOS notifications error: {}",
                error.localizedDescription()
            )));
        } else if !granted.as_bool() {
            set_macos_notification_issue(Some(
                "Notifications disabled — enable GearApp in System Settings → Notifications."
                    .into(),
            ));
        } else {
            set_macos_notification_issue(None);
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &completion,
    );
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
    let bounds = Bounds::centered(None, size(px(1000.0), px(700.0)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            app_owns_titlebar_drag: true,
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("GearApp".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(19.0))),
            }),
            ..Default::default()
        },
        move |window, cx| cx.new(|cx| GearAppView::new(core.clone(), window, cx)),
    )
    .detach_and_log_err(cx);
    cx.activate(true);
}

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

    if res.drivers.is_empty() {
        let raw_atk: Vec<_> = api
            .device_list()
            .filter(|i| matches!(i.vendor_id(), 0x373B | 0x3554))
            .collect();
        if !raw_atk.is_empty() {
            println!("\nRaw ATK/VXE HID interfaces seen by OS ({}):", raw_atk.len());
            for info in raw_atk {
                println!(
                    "  - {:04X}:{:04X} if={} usage_page=0x{:04X} usage=0x{:04X} product={:?}",
                    info.vendor_id(),
                    info.product_id(),
                    info.interface_number(),
                    info.usage_page(),
                    info.usage(),
                    info.product_string().unwrap_or("")
                );
            }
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
    let relaunch = args.iter().any(|a| a == "--relaunch");

    let instance_guard = match single_instance::acquire(!start_in_background, relaunch) {
        single_instance::AcquireResult::Primary(guard) => guard,
        single_instance::AcquireResult::AlreadyRunning => return,
    };
    let mut instance_guard = Some(instance_guard);

    let app = application()
        .with_assets(assets::EmbeddedAssets)
        .with_quit_mode(QuitMode::Explicit);
    app.on_reopen(|cx| {
        open_or_focus_main_window(cx);
    });

    app.run(move |cx: &mut App| {
        cx.set_app_identity("com.dino.gearapp", "GearApp");
        cx.on_system_notification_response(|_, _| {});
        #[cfg(target_os = "macos")]
        request_macos_notification_permission();

        let guard = instance_guard
            .take()
            .expect("single-instance guard should be available at startup");
        let core = cx.new(|cx| GearCore::new(guard, cx));
        cx.set_global(CoreGlobal(core));

        cx.on_action(|_: &Quit, cx| {
            let core = cx.global::<CoreGlobal>().0.clone();
            core.update(cx, |core, _| {
                core.force_quit = true;
                core.instance_guard.take();
            });
            cx.quit();
        });

        #[cfg(target_os = "macos")]
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-w", CloseWindow, None),
            KeyBinding::new("cmd-m", MinimizeWindow, None),
            KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
            KeyBinding::new("escape", ExitFullScreen, None),
        ]);

        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("ctrl-w", CloseWindow, None),
            KeyBinding::new("f11", ToggleFullScreen, None),
            KeyBinding::new("ctrl-,", OpenSettings, None),
            KeyBinding::new("escape", ExitFullScreen, None),
        ]);

        cx.set_menus(vec![
            Menu::new("GearApp").items(vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::action("Quit GearApp", Quit),
            ]),
            Menu::new("Window").items(vec![
                MenuItem::action("Minimize", MinimizeWindow),
                MenuItem::action("Toggle Full Screen", ToggleFullScreen),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
            ]),
        ]);

        cx.on_window_closed(|cx, _| {
            let core_entity = cx.global::<CoreGlobal>().0.clone();
            let should_quit = {
                let core = core_entity.read(cx);
                core.force_quit || !core.settings.run_in_background
            };
            if should_quit && cx.windows().is_empty() {
                core_entity.update(cx, |core, _| {
                    core.instance_guard.take();
                });
                cx.quit();
            }
        })
        .detach();

        if !start_in_background {
            open_or_focus_main_window(cx);
        }
    });
}
