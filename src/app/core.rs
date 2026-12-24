//! Application core entity ([`GearCore`]): HID worker coordination, debounced write
//! dispatch, demo mode, notifications, auto-updater, tray actions, and asset caches.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui::{Context, Entity, Global, SystemNotification};

use crate::autostart;
use crate::device::{DeviceCommand, DeviceState};
use crate::i18n;
use crate::mouse_visuals::{MouseImageCache, MouseModelCache, resolve_model_slug};
use crate::providers::worker::{HidEvent, HidWorker};
use crate::providers::{BlockedDevice, demo_devices};
use crate::settings::AppSettings;
use crate::single_instance;
use crate::switch_lab;
use crate::tray::{GearTray, TrayAction};
use crate::ui::kit::fmt_num;
use crate::updater::{self, CURRENT_VERSION, ReleaseInfo, UpdateStatus};

use super::snapshot::{display_name, format_num_hz};
use super::view::open_or_focus_main_window;
use super::write_queue::{WriteQueue, apply_command_to_devices, write_key_for};

enum UpdaterMsg {
    CheckFinished {
        result: Result<Option<ReleaseInfo>, String>,
        manual: bool,
    },
    InstallFinished {
        result: Result<String, String>,
        relaunch_in_background: bool,
    },
}

pub struct CoreGlobal(pub Entity<GearCore>);
impl Global for CoreGlobal {}

#[cfg(target_os = "macos")]
fn release_unused_heap_pages() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: Passing NULL requests macOS libmalloc to release free magazine pages across all zones.
    unsafe {
        let _ = malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

#[cfg(windows)]
fn release_unused_heap_pages() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn SetProcessWorkingSetSize(
            process: *mut std::ffi::c_void,
            min_size: usize,
            max_size: usize,
        ) -> i32;
    }
    // SAFETY: Passing (SIZE_T)-1 trims unused working-set pages for the current process.
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn release_unused_heap_pages() {}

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
pub fn request_macos_notification_permission() {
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

pub struct GearCore {
    pub(crate) worker: HidWorker,
    write_queue: WriteQueue,
    tray: Option<GearTray>,
    pub(crate) settings: AppSettings,
    pub(crate) image_cache: MouseImageCache,
    pub(crate) model_cache: MouseModelCache,
    pub(crate) real_devices: Vec<DeviceState>,
    pub(crate) blocked_devices: Vec<BlockedDevice>,
    demo_devices: Option<Vec<DeviceState>>,
    devices_rev: u64,
    cached_devices_arc: RefCell<Option<(u64, Arc<[Arc<DeviceState>]>)>>,
    pub(crate) demo_mode: bool,
    pub(crate) scanning: bool,
    has_initial_scan: bool,
    pub(crate) selected_device_id: Option<String>,
    pub(crate) status_banner: Option<(String, bool, Instant)>,
    pub(crate) hotplug_toast: Option<(String, bool, Instant)>,
    pub(crate) update_status: UpdateStatus,
    updater_tx: Sender<UpdaterMsg>,
    updater_rx: Receiver<UpdaterMsg>,
    pub(crate) last_update_check: Instant,
    notified_update_version: Option<String>,
    auto_install_attempted_version: Option<String>,
    last_battery_alert: HashMap<String, u8>,
    last_charging_state: HashMap<String, (bool, Option<u8>)>,
    last_known_dpi: HashMap<String, (usize, u32)>,
    suppress_dpi_notify_until: HashMap<String, Instant>,
    last_dpi_notify_tag: Option<String>,
    notify_seq: u64,
    live_travel_device: Option<String>,
    pub(crate) live_travel_sensor_attached: bool,
    pub(crate) live_travel_sample: Option<switch_lab::LiveTravelSample>,
    live_travel_seq: u64,
    pub(crate) instance_guard: Option<single_instance::SingleInstanceGuard>,
    pub(crate) force_quit: bool,
}

impl GearCore {
    pub fn new(
        instance_guard: single_instance::SingleInstanceGuard,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut settings = AppSettings::load();
        settings.launch_at_login = autostart::is_autostart_enabled();

        let worker = HidWorker::start();
        let lang = settings.language.clone();
        let tray = GearTray::create(
            &i18n::tr(&lang, "tray.status_scanning"),
            &i18n::tr(&lang, "tray.open"),
            &i18n::tr(&lang, "tray.refresh"),
            &i18n::tr(&lang, "tray.quit"),
            &i18n::tr(&lang, "app.tooltip"),
        )
        .ok();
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
            write_queue: WriteQueue::default(),
            tray,
            settings,
            image_cache: MouseImageCache::new(),
            model_cache: MouseModelCache::new(),
            real_devices: Vec::new(),
            blocked_devices: Vec::new(),
            demo_devices: force_demo.then(demo_devices),
            devices_rev: 0,
            cached_devices_arc: RefCell::new(None),
            demo_mode: force_demo,
            scanning: !force_demo,
            has_initial_scan: force_demo,
            selected_device_id: None,
            status_banner: None,
            hotplug_toast: None,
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
            live_travel_device: None,
            live_travel_sensor_attached: false,
            live_travel_sample: None,
            live_travel_seq: 0,
            instance_guard: Some(instance_guard),
            force_quit: false,
        };
        if core.demo_mode {
            #[cfg(debug_assertions)]
            let initial_dev = std::env::var("GEARAPP_INITIAL_DEVICE").ok();
            #[cfg(not(debug_assertions))]
            let initial_dev: Option<String> = None;
            let demos = core.demo_devices.get_or_insert_with(demo_devices);
            core.selected_device_id = initial_dev
                .filter(|id| demos.iter().any(|d| &d.id == id))
                .or_else(|| demos.first().map(|d| d.id.clone()));
            core.bump_devices_rev();
            core.ensure_active_visuals();
        }

        if auto_check {
            core.trigger_update_check(false, cx);
        }

        cx.spawn(async move |this, cx| {
            loop {
                let interval = this
                    .read_with(cx, |core, cx| {
                        let tray_only = cx.windows().is_empty();
                        core.worker.set_tray_mode(tray_only);
                        if core.live_travel_device.is_some() {
                            Duration::from_millis(16)
                        } else if tray_only {
                            if core.has_active_background_work() {
                                Duration::from_millis(50)
                            } else {
                                Duration::from_millis(250)
                            }
                        } else if core.has_active_background_work() {
                            Duration::from_millis(40)
                        } else {
                            Duration::from_millis(100)
                        }
                    })
                    .unwrap_or(Duration::from_millis(100));
                cx.background_executor().timer(interval).await;
                match this.update(cx, |core, cx| core.tick(cx)) {
                    Ok(should_open_window) => {
                        if should_open_window {
                            cx.update(|cx| open_or_focus_main_window(cx));
                        }
                    }
                    Err(_) => break,
                }
            }
        })
        .detach();

        core
    }

    fn has_active_background_work(&self) -> bool {
        self.scanning
            || self.write_queue.has_pending()
            || self.status_banner.is_some()
            || self.hotplug_toast.is_some()
            || self.image_cache.has_in_flight()
            || self.model_cache.has_in_flight()
            || matches!(
                self.update_status,
                UpdateStatus::Checking | UpdateStatus::Downloading { .. }
            )
    }

    fn bump_devices_rev(&mut self) {
        self.devices_rev = self.devices_rev.wrapping_add(1);
    }

    fn ensure_device_visuals(&mut self, dev_id: &str, disp: &str, raw: &str, is_keyboard: bool) {
        if is_keyboard {
            return;
        }
        let has_3d = self.settings.show_3d_models
            && (resolve_model_slug(disp).is_some() || resolve_model_slug(raw).is_some());
        if has_3d {
            self.model_cache.ensure(disp);
            if raw != disp {
                self.model_cache.ensure(raw);
            }
        } else {
            let col = self.settings.mouse_colors.get(dev_id).map(String::as_str);
            self.image_cache.ensure(disp, col);
            if raw != disp {
                self.image_cache.ensure(raw, col);
            }
        }
    }

    pub(crate) fn ensure_active_visuals(&mut self) {
        let targets: Vec<(String, String, String, bool)> = self
            .active_devices()
            .iter()
            .map(|d| {
                (
                    d.id.clone(),
                    display_name(d),
                    d.name.clone(),
                    d.is_keyboard(),
                )
            })
            .collect();
        for (id, disp, raw, is_kb) in targets {
            self.ensure_device_visuals(&id, &disp, &raw, is_kb);
        }
    }

    pub(crate) fn enter_demo(&mut self, cx: &mut Context<Self>) {
        self.demo_mode = true;
        let demos = self.demo_devices.get_or_insert_with(demo_devices);
        self.selected_device_id = demos.first().map(|d| d.id.clone());
        self.bump_devices_rev();
        self.ensure_active_visuals();
        self.refresh_tray_tooltip();
        cx.notify();
    }

    pub(crate) fn exit_demo(&mut self, cx: &mut Context<Self>) {
        self.demo_mode = false;
        self.demo_devices = None;
        self.selected_device_id = self.real_devices.first().map(|d| d.id.clone());
        self.bump_devices_rev();
        self.refresh_tray_tooltip();
        cx.notify();
    }

    pub(crate) fn on_entered_tray(&mut self) {
        self.stop_live_travel_stream();
        self.worker.set_tray_mode(true);
        self.image_cache.clear_for_tray();
        self.model_cache.clear_for_tray();
        if !self.demo_mode {
            self.demo_devices = None;
        }
        *self.cached_devices_arc.borrow_mut() = None;
        crate::ui::kit::clear_backdrop_caches();
        crate::mouse_visuals::clear_raster_scratch();
        release_unused_heap_pages();
    }

    pub(crate) fn shutdown(&mut self) {
        self.stop_live_travel_stream();
        self.flush_all_pending_writes();
        self.worker.shutdown();
        self.force_quit = true;
        self.instance_guard.take();
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let mut should_open_window = false;
        let now = Instant::now();

        if self
            .hotplug_toast
            .as_ref()
            .is_some_and(|(_, _, expires)| now >= *expires)
        {
            self.hotplug_toast = None;
            changed = true;
        }

        if self
            .status_banner
            .as_ref()
            .is_some_and(|(_, _, expires)| now >= *expires)
        {
            self.status_banner = None;
            changed = true;
        }

        for cmd in self.write_queue.flush_due(now) {
            if let Some(key) = write_key_for(&cmd)
                && key.is_dpi_or_profile()
            {
                self.suppress_dpi_notify_until
                    .insert(key.device_id().to_string(), now + Duration::from_secs(2));
            }
            self.worker.send(cmd);
        }

        for ev in self.worker.drain_events() {
            changed = true;
            match ev {
                HidEvent::DevicesUpdated {
                    mut devices,
                    blocked,
                    scanning,
                } => {
                    self.scanning = scanning;
                    let had_real = !self.real_devices.is_empty();
                    let now = Instant::now();

                    // Diff previous vs incoming real devices for hot-plug cleanup and toasts.
                    let disconnected: Vec<(String, String)> = if !scanning {
                        self.real_devices
                            .iter()
                            .filter(|old| !devices.iter().any(|cur| cur.id == old.id))
                            .map(|old| (old.id.clone(), display_name(old)))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    let connected: Vec<String> = if !scanning {
                        devices
                            .iter()
                            .filter(|cur| !self.real_devices.iter().any(|old| old.id == cur.id))
                            .map(display_name)
                            .collect()
                    } else {
                        Vec::new()
                    };
                    for (gone_id, _) in &disconnected {
                        self.write_queue.purge_device(gone_id);
                        self.last_known_dpi.remove(gone_id);
                        self.last_battery_alert.remove(gone_id);
                        self.last_charging_state.remove(gone_id);
                        self.suppress_dpi_notify_until.remove(gone_id);
                        if self.live_travel_device.as_deref() == Some(gone_id.as_str()) {
                            self.live_travel_device = None;
                            self.live_travel_sensor_attached = false;
                            self.live_travel_sample = None;
                        }
                    }

                    self.write_queue.protect_snapshot(&mut devices, now);
                    let window_open = !cx.windows().is_empty();
                    let mut hardware_dpi_events: Vec<(String, usize, u32)> = Vec::new();
                    for dev in &devices {
                        let disp = display_name(dev);
                        if window_open {
                            self.ensure_device_visuals(
                                &dev.id,
                                &disp,
                                &dev.name,
                                dev.is_keyboard(),
                            );
                        }
                        let cur = (dev.settings.active_dpi_index, dev.settings.active_dpi());
                        if let Some(&prev) = self.last_known_dpi.get(&dev.id) {
                            let suppressed = self
                                .suppress_dpi_notify_until
                                .get(&dev.id)
                                .is_some_and(|&until| now < until)
                                || self.write_queue.has_dpi_or_profile_activity(&dev.id);
                            if dev.online && !suppressed && cur != prev {
                                hardware_dpi_events.push((disp, cur.0, cur.1));
                            }
                        }
                        if dev.online {
                            self.last_known_dpi.insert(dev.id.clone(), cur);
                        }
                    }

                    #[cfg(debug_assertions)]
                    if std::env::var("GEARAPP_FORCE_DEMO").is_ok() {
                        self.scanning = false;
                        self.has_initial_scan = true;
                        break;
                    }
                    self.real_devices = devices;
                    self.blocked_devices = blocked;
                    self.bump_devices_rev();
                    if !self.real_devices.is_empty() {
                        self.demo_mode = false;
                        self.demo_devices = None;
                        if !had_real
                            || self
                                .selected_device_id
                                .as_ref()
                                .is_none_or(|id| !self.real_devices.iter().any(|d| &d.id == id))
                        {
                            #[cfg(debug_assertions)]
                            let preferred =
                                match std::env::var("GEARAPP_INITIAL_DEVICE").ok().as_deref() {
                                    Some("keyboard") => self
                                        .real_devices
                                        .iter()
                                        .find(|d| d.is_keyboard())
                                        .map(|d| d.id.clone()),
                                    Some(id) => self
                                        .real_devices
                                        .iter()
                                        .find(|d| d.id == id)
                                        .map(|d| d.id.clone()),
                                    None => None,
                                };
                            #[cfg(not(debug_assertions))]
                            let preferred: Option<String> = None;
                            self.selected_device_id = preferred
                                .or_else(|| self.real_devices.first().map(|d| d.id.clone()));
                        }
                    } else if !self.demo_mode {
                        self.selected_device_id = None;
                        if self.status_banner.as_ref().is_some_and(|(_, err, _)| *err) {
                            self.status_banner = None;
                        }
                    }

                    if !scanning {
                        if self.has_initial_scan {
                            let lang = &self.settings.language;
                            if let Some((_, gone_name)) = disconnected.first() {
                                self.hotplug_toast = Some((
                                    i18n::tr_fmt(
                                        lang,
                                        "notify.device_disconnected",
                                        &[("device", gone_name)],
                                    ),
                                    false,
                                    now + Duration::from_millis(3500),
                                ));
                            } else if let Some(new_name) = connected.first() {
                                self.hotplug_toast = Some((
                                    i18n::tr_fmt(
                                        lang,
                                        "notify.device_connected",
                                        &[("device", new_name)],
                                    ),
                                    true,
                                    now + Duration::from_millis(3500),
                                ));
                            }
                        }
                        self.has_initial_scan = true;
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
                    let lang = self.settings.language.clone();
                    let source = if from_mouse_button {
                        i18n::tr(&lang, "notify.mouse_dpi_button")
                    } else {
                        i18n::tr(&lang, "notify.dpi_updated")
                    };
                    let stage_str = (stage_index + 1).to_string();
                    let dpi_str = fmt_num(dpi);
                    self.set_status_banner(
                        i18n::tr_fmt(
                            &lang,
                            "notify.dpi_banner",
                            &[
                                ("source", &source),
                                ("stage", &stage_str),
                                ("dpi", &dpi_str),
                            ],
                        ),
                        false,
                    );
                    if from_mouse_button {
                        if let Some(d) = self.real_devices.iter().find(|d| d.name == device_name) {
                            self.last_known_dpi.insert(d.id.clone(), (stage_index, dpi));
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
                    if is_error {
                        self.write_queue.clear_in_flight();
                    }
                    self.set_status_banner(text, is_error);
                }
                HidEvent::KeyTravel {
                    device_id,
                    depth_mm,
                } => {
                    self.live_travel_seq = self.live_travel_seq.wrapping_add(1);
                    self.live_travel_sample = Some(switch_lab::LiveTravelSample {
                        device_id,
                        depth_mm,
                        seq: self.live_travel_seq,
                    });
                }
                HidEvent::KeyTravelMode {
                    device_id,
                    active,
                    sensor_attached,
                } => {
                    if active {
                        if self.live_travel_device.as_deref() == Some(device_id.as_str()) {
                            self.live_travel_sensor_attached = sensor_attached;
                        }
                    } else if self.live_travel_device.as_deref() == Some(device_id.as_str()) {
                        self.live_travel_device = None;
                        self.live_travel_sensor_attached = false;
                        self.live_travel_sample = None;
                    }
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

                    let lang = self.settings.language.clone();
                    if can_auto_install {
                        self.auto_install_attempted_version = Some(ver.clone());
                        let relaunch_in_background = cx.windows().is_empty();
                        cx.show_system_notification(SystemNotification {
                            tag: "gearapp-update".into(),
                            title: i18n::tr_fmt(
                                &lang,
                                "notify.update_installing_title",
                                &[("version", &ver)],
                            )
                            .into(),
                            body: i18n::tr(&lang, "notify.update_installing_body").into(),
                            actions: Vec::new(),
                        });
                        self.trigger_update_install(release, relaunch_in_background, cx);
                    } else {
                        self.update_status = UpdateStatus::Available(release);
                        if manual || self.notified_update_version.as_deref() != Some(ver.as_str()) {
                            self.notified_update_version = Some(ver.clone());
                            cx.show_system_notification(SystemNotification {
                                tag: "gearapp-update".into(),
                                title: i18n::tr_fmt(
                                    &lang,
                                    "notify.update_available_title",
                                    &[("version", &ver)],
                                )
                                .into(),
                                body: i18n::tr(&lang, "notify.update_available_body").into(),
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
                UpdaterMsg::InstallFinished {
                    result: Ok(version),
                    relaunch_in_background,
                } => {
                    let lang = self.settings.language.clone();
                    self.update_status = UpdateStatus::InstalledRestarting {
                        version: version.clone(),
                    };
                    self.set_status_banner(
                        i18n::tr_fmt(
                            &lang,
                            "notify.update_installed_banner",
                            &[("version", &version)],
                        ),
                        false,
                    );
                    self.shutdown();
                    if let Err(err) = updater::relaunch_installed(relaunch_in_background) {
                        self.set_status_banner(err, true);
                    }
                    cx.quit();
                }
                UpdaterMsg::InstallFinished {
                    result: Err(err), ..
                } => {
                    self.set_status_banner(err.clone(), true);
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

        if !cx.windows().is_empty() {
            if self.image_cache.has_due_retry()
                || (self.settings.show_3d_models && self.model_cache.has_due_retry())
            {
                self.ensure_active_visuals();
            }
            if self.image_cache.drain_completed() {
                changed = true;
            }
            if self.model_cache.drain_completed() {
                changed = true;
            }
        }

        if let Some(tray) = &self.tray {
            for action in tray.drain_actions() {
                match action {
                    TrayAction::OpenWindow => should_open_window = true,
                    TrayAction::RescanDevices => {
                        self.scanning = true;
                        self.worker.send(DeviceCommand::RescanAll);
                        changed = true;
                    }
                    TrayAction::Quit => {
                        self.shutdown();
                        cx.quit();
                        return false;
                    }
                }
            }
        }

        if self
            .instance_guard
            .as_ref()
            .is_some_and(|g| g.drain_activate_requests())
        {
            should_open_window = true;
        }

        if changed {
            cx.notify();
        }
        should_open_window
    }

    pub(crate) fn refresh_tray_tooltip(&mut self) {
        let lang = self.settings.language.clone();
        let summary = if let Some(dev) = self.selected_device() {
            let name = display_name(dev);
            if let Some(kb) = &dev.keyboard {
                let rate = format_num_hz(kb.polling_rate_hz);
                if !dev.online {
                    i18n::tr_fmt(&lang, "tray.status_sleeping", &[("device", &name)])
                } else if let Some(b) = dev.battery {
                    format!("GearApp · {name} · {b}% · {rate}")
                } else {
                    format!("GearApp · {name} · {rate}")
                }
            } else {
                let dpi = fmt_num(dev.settings.active_dpi());
                if !dev.online {
                    i18n::tr_fmt(&lang, "tray.status_sleeping", &[("device", &name)])
                } else if dev.charging {
                    match dev.battery {
                        Some(b) => {
                            let bs = b.to_string();
                            i18n::tr_fmt(
                                &lang,
                                "tray.status_charging_pct",
                                &[("device", &name), ("battery", &bs), ("dpi", &dpi)],
                            )
                        }
                        None => i18n::tr_fmt(&lang, "tray.status_charging", &[("device", &name)]),
                    }
                } else {
                    match dev.battery {
                        Some(b) => {
                            let bs = b.to_string();
                            i18n::tr_fmt(
                                &lang,
                                "tray.status_online_pct",
                                &[("device", &name), ("battery", &bs), ("dpi", &dpi)],
                            )
                        }
                        None => i18n::tr_fmt(
                            &lang,
                            "tray.status_online_dpi",
                            &[("device", &name), ("dpi", &dpi)],
                        ),
                    }
                }
            }
        } else if !self.blocked_devices.is_empty() {
            i18n::tr(&lang, "tray.status_permission")
        } else {
            i18n::tr(&lang, "tray.status_waiting")
        };

        if let Some(tray) = &mut self.tray {
            tray.update_status(&summary);
        }
    }

    pub(crate) fn set_language(&mut self, code: String, cx: &mut Context<Self>) {
        if self.settings.language == code {
            return;
        }
        self.settings.language = code.clone();
        self.save_settings();
        if let Some(tray) = &mut self.tray {
            tray.set_labels(
                &i18n::tr(&code, "tray.open"),
                &i18n::tr(&code, "tray.refresh"),
                &i18n::tr(&code, "tray.quit"),
            );
        }
        self.refresh_tray_tooltip();
        cx.notify();
    }

    pub(crate) fn active_devices(&self) -> &[DeviceState] {
        if !self.real_devices.is_empty() {
            &self.real_devices
        } else if self.demo_mode {
            self.demo_devices.as_deref().unwrap_or(&[])
        } else {
            &[]
        }
    }

    pub(crate) fn active_devices_arc(&self) -> Arc<[Arc<DeviceState>]> {
        if let Some((rev, ref cached)) = *self.cached_devices_arc.borrow()
            && rev == self.devices_rev
        {
            return cached.clone();
        }
        let built: Arc<[Arc<DeviceState>]> = self
            .active_devices()
            .iter()
            .cloned()
            .map(Arc::new)
            .collect::<Vec<_>>()
            .into();
        *self.cached_devices_arc.borrow_mut() = Some((self.devices_rev, built.clone()));
        built
    }

    pub(crate) fn selected_device(&self) -> Option<&DeviceState> {
        let list = self.active_devices();
        if list.is_empty() {
            return None;
        }
        if let Some(id) = &self.selected_device_id
            && let Some(found) = list.iter().find(|d| &d.id == id)
        {
            return Some(found);
        }
        list.first()
    }

    fn selected_demo_mut(&mut self) -> Option<&mut DeviceState> {
        if !self.real_devices.is_empty() || !self.demo_mode {
            return None;
        }
        let demos = self.demo_devices.as_mut()?;
        let target_id = self.selected_device_id.clone();
        if let Some(id) = target_id
            && let Some(pos) = demos.iter().position(|d| d.id == id)
        {
            return demos.get_mut(pos);
        }
        demos.first_mut()
    }

    fn check_all_device_notifications(&mut self, cx: &mut Context<Self>) {
        // Extract only lightweight notification fields (avoids cloning full KeyboardState arrays).
        let entries: Vec<(String, String, bool, u8)> = self
            .active_devices()
            .iter()
            .filter_map(|dev| {
                if !dev.online {
                    return None;
                }
                let battery = dev.battery?;
                Some((dev.id.clone(), display_name(dev), dev.charging, battery))
            })
            .collect();
        for (dev_id, dev_name, charging, battery) in entries {
            let lang = self.settings.language.clone();
            let bat_str = battery.to_string();
            if let Some(&(prev_charging, prev_bat)) = self.last_charging_state.get(&dev_id)
                && self.settings.charging_alert
            {
                if !prev_charging && charging {
                    cx.show_system_notification(SystemNotification {
                        tag: format!("gearapp-charge-{dev_id}").into(),
                        title: i18n::tr_fmt(
                            &lang,
                            "notify.charging_title",
                            &[("device", &dev_name)],
                        )
                        .into(),
                        body: i18n::tr_fmt(&lang, "notify.charging_body", &[("battery", &bat_str)])
                            .into(),
                        actions: Vec::new(),
                    });
                } else if charging && battery >= 100 && prev_bat.is_some_and(|b| b < 100) {
                    cx.show_system_notification(SystemNotification {
                        tag: format!("gearapp-charge-{dev_id}").into(),
                        title: i18n::tr_fmt(&lang, "notify.full_title", &[("device", &dev_name)])
                            .into(),
                        body: i18n::tr(&lang, "notify.full_body").into(),
                        actions: Vec::new(),
                    });
                } else if prev_charging && !charging {
                    cx.show_system_notification(SystemNotification {
                        tag: format!("gearapp-charge-{dev_id}").into(),
                        title: i18n::tr_fmt(
                            &lang,
                            "notify.unplugged_title",
                            &[("device", &dev_name)],
                        )
                        .into(),
                        body: i18n::tr_fmt(
                            &lang,
                            "notify.unplugged_body",
                            &[("battery", &bat_str)],
                        )
                        .into(),
                        actions: Vec::new(),
                    });
                }
            }
            self.last_charging_state
                .insert(dev_id.clone(), (charging, Some(battery)));

            let user_thresh = self.settings.low_battery_threshold.clamp(1, 20);
            if charging || battery > user_thresh {
                self.last_battery_alert.remove(&dev_id);
                continue;
            }
            let threshold = if battery <= 5 && user_thresh > 5 {
                5
            } else {
                user_thresh
            };
            if self.settings.low_battery_alert
                && self.last_battery_alert.get(&dev_id).copied() != Some(threshold)
            {
                let body = match threshold {
                    5 => i18n::tr(&lang, "notify.low_battery_critical"),
                    _ => i18n::tr(&lang, "notify.low_battery_20"),
                };
                cx.show_system_notification(SystemNotification {
                    tag: format!("gearapp-battery-{dev_id}").into(),
                    title: i18n::tr_fmt(
                        &lang,
                        "notify.low_battery_title",
                        &[("device", &dev_name), ("battery", &bat_str)],
                    )
                    .into(),
                    body: body.into(),
                    actions: Vec::new(),
                });
                self.last_battery_alert.insert(dev_id, threshold);
            }
        }
    }

    fn set_status_banner(&mut self, text: String, is_error: bool) {
        let ttl = if is_error {
            Duration::from_secs(7)
        } else {
            Duration::from_secs(4)
        };
        self.status_banner = Some((text, is_error, Instant::now() + ttl));
    }

    pub(crate) fn dismiss_status_banner(&mut self, cx: &mut Context<Self>) {
        self.status_banner = None;
        cx.notify();
    }

    pub(crate) fn save_settings(&mut self) {
        if let Err(err) = self.settings.save() {
            self.set_status_banner(err, true);
        }
    }

    pub(crate) fn toggle_launch_at_login(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.launch_at_login;
        match autostart::apply_autostart(next, self.settings.start_minimized) {
            Ok(()) => {
                self.settings.launch_at_login = next;
                self.save_settings();
            }
            Err(err) => {
                self.set_status_banner(err, true);
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_start_minimized(&mut self, cx: &mut Context<Self>) {
        if !self.settings.launch_at_login {
            return;
        }
        self.settings.start_minimized = !self.settings.start_minimized;
        if let Err(err) = autostart::apply_autostart(true, self.settings.start_minimized) {
            self.set_status_banner(err, true);
        }
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn toggle_run_in_background(&mut self, cx: &mut Context<Self>) {
        self.settings.run_in_background = !self.settings.run_in_background;
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn toggle_show_3d_models(&mut self, cx: &mut Context<Self>) {
        self.settings.show_3d_models = !self.settings.show_3d_models;
        self.ensure_active_visuals();
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn set_mouse_color(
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
        if !self.settings.show_3d_models || resolve_model_slug(&model_name).is_none() {
            self.image_cache.ensure(&model_name, Some(&color_id));
        }
        cx.notify();
    }

    pub(crate) fn trigger_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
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

    pub(crate) fn trigger_update_install(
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
                let res = updater::download_and_install(&release).map(|()| ver);
                let _ = tx.send(UpdaterMsg::InstallFinished {
                    result: res,
                    relaunch_in_background,
                });
            })
            .ok();
        cx.notify();
    }

    pub(crate) fn dispatch_command(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        if let DeviceCommand::KbSetMagnetismReport {
            ref device_id,
            enabled,
        } = cmd
        {
            if enabled {
                if let Some(prev) = self.live_travel_device.replace(device_id.clone())
                    && prev != *device_id
                {
                    self.worker.send(DeviceCommand::KbSetMagnetismReport {
                        device_id: prev,
                        enabled: false,
                    });
                }
                self.live_travel_sensor_attached = false;
                self.live_travel_sample = None;
            } else if self.live_travel_device.as_deref() == Some(device_id.as_str()) {
                self.live_travel_device = None;
                self.live_travel_sensor_attached = false;
                self.live_travel_sample = None;
            }
        }
        if !self.real_devices.is_empty() {
            self.apply_optimistic(&cmd);
            for immediate in self.write_queue.enqueue(cmd, Instant::now()) {
                self.worker.send(immediate);
            }
        } else if self.demo_mode {
            self.apply_demo_command(cmd, cx);
        } else {
            self.worker.send(cmd);
        }
        self.refresh_tray_tooltip();
        cx.notify();
    }

    pub(crate) fn stop_live_travel_stream(&mut self) {
        if let Some(device_id) = self.live_travel_device.take() {
            self.live_travel_sensor_attached = false;
            self.live_travel_sample = None;
            self.worker.send(DeviceCommand::KbSetMagnetismReport {
                device_id,
                enabled: false,
            });
        }
    }

    pub(crate) fn flush_all_pending_writes(&mut self) {
        for cmd in self.write_queue.flush_all(Instant::now()) {
            self.worker.send(cmd);
        }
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
        let lang = self.settings.language.clone();
        let dpi_str = fmt_num(dpi);
        let stage_str = (stage_index + 1).to_string();
        cx.show_system_notification(SystemNotification {
            tag: tag.into(),
            title: i18n::tr_fmt(
                &lang,
                "notify.dpi_title",
                &[("device", device_name), ("dpi", &dpi_str)],
            )
            .into(),
            body: i18n::tr_fmt(&lang, "notify.dpi_body", &[("stage", &stage_str)]).into(),
            actions: Vec::new(),
        });
    }

    pub(crate) fn send_test_dpi_notification(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if let Some(issue) = macos_notification_issue() {
            self.set_status_banner(issue, true);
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
        let now = Instant::now();
        apply_command_to_devices(&mut self.real_devices, cmd);
        self.bump_devices_rev();
        match cmd {
            DeviceCommand::SetActiveDpiStage { device_id, .. }
            | DeviceCommand::SetStageDpi { device_id, .. } => {
                self.suppress_dpi_notify_until
                    .insert(device_id.clone(), now + Duration::from_secs(2));
                if let Some(d) = self.real_devices.iter().find(|d| &d.id == device_id) {
                    self.last_known_dpi.insert(
                        d.id.clone(),
                        (d.settings.active_dpi_index, d.settings.active_dpi()),
                    );
                }
            }
            DeviceCommand::SetProfile { device_id, .. } => {
                self.suppress_dpi_notify_until
                    .insert(device_id.clone(), now + Duration::from_secs(2));
            }
            _ => {}
        }
    }

    fn apply_demo_command(&mut self, cmd: DeviceCommand, _cx: &mut Context<Self>) {
        if matches!(cmd, DeviceCommand::RescanAll) {
            self.scanning = true;
            self.worker.send(DeviceCommand::RescanAll);
            return;
        }
        // Handle keyboard & shared commands directly via apply_command_to_devices.
        if matches!(
            cmd,
            DeviceCommand::KbSetGlobalActuation { .. }
                | DeviceCommand::KbSetGlobalRapidTrigger { .. }
                | DeviceCommand::KbSetGlobalDeadzone { .. }
                | DeviceCommand::KbSetKeyMagnetism { .. }
                | DeviceCommand::KbSetSocdPair { .. }
                | DeviceCommand::KbSetRgb { .. }
                | DeviceCommand::KbSetPerKeyRgb { .. }
                | DeviceCommand::KbSetRkSleep { .. }
                | DeviceCommand::KbSetAulaExtras { .. }
                | DeviceCommand::KbSetAulaDebounce { .. }
                | DeviceCommand::KbSetLowLatency { .. }
                | DeviceCommand::KbSetOptions { .. }
                | DeviceCommand::KbSetKeyBinding { .. }
                | DeviceCommand::KbSetFnKeyBinding { .. }
                | DeviceCommand::KbSetMagPreset { .. }
                | DeviceCommand::KbSetSleepTime { .. }
                | DeviceCommand::KbSetSideRgb { .. }
                | DeviceCommand::KbSetDks { .. }
                | DeviceCommand::KbSetModTap { .. }
                | DeviceCommand::KbSetToggleKey { .. }
                | DeviceCommand::KbClearAdvancedKey { .. }
                | DeviceCommand::KbWriteMacro { .. }
                | DeviceCommand::KbFactoryReset { .. }
                | DeviceCommand::KbCalibrateStart { .. }
        ) {
            if let Some(demos) = self.demo_devices.as_mut() {
                apply_command_to_devices(demos, &cmd);
                self.bump_devices_rev();
            }
            return;
        }

        if let Some(d) = self.selected_demo_mut() {
            if d.keyboard.is_some()
                && matches!(
                    cmd,
                    DeviceCommand::SetPollingRate { .. } | DeviceCommand::SetProfile { .. }
                )
            {
                if let Some(demos) = self.demo_devices.as_mut() {
                    apply_command_to_devices(demos, &cmd);
                    self.bump_devices_rev();
                }
                return;
            }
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
                DeviceCommand::SetStageColor {
                    stage_index, color, ..
                } => {
                    if let Some(s) = d.settings.dpi_stages.get_mut(stage_index) {
                        s.color = color;
                    }
                }
                DeviceCommand::SetPollingRate { hz, .. } => d.settings.polling_rate_hz = hz,
                DeviceCommand::SetProfile { profile, .. } => {
                    let max_idx = d.settings.active_profile_count().saturating_sub(1);
                    d.settings.profile_index = profile.min(max_idx);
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
                DeviceCommand::SetLongRange { enabled, .. } => {
                    d.settings.long_range_mode = enabled;
                }
                DeviceCommand::SetDpiLed {
                    enabled,
                    mode,
                    brightness,
                    speed,
                    ..
                } => {
                    d.settings.dpi_led_enabled = enabled;
                    d.settings.dpi_led_mode = mode;
                    d.settings.dpi_led_brightness = brightness.min(2);
                    d.settings.dpi_led_speed = speed.min(2);
                }
                DeviceCommand::SetButtonBinding { slot, binding, .. } => {
                    d.settings.button_bindings[slot.index()] = binding;
                }
                _ => {}
            }
            self.bump_devices_rev();
        }
    }
}
