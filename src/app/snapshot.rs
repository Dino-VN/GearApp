//! Immutable per-frame [`Snapshot`] view-model seam and device display formatters.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::Rgba;

use crate::device::DeviceState;
use crate::i18n;
use crate::mouse_visuals::MouseMesh3D;
use crate::providers::BlockedDevice;
use crate::settings::AppSettings;
use crate::switch_lab;
use crate::ui::kit::{ACCENT, stage_rgb};
use crate::updater::UpdateStatus;

use super::core::GearCore;

#[derive(Clone)]
pub struct Snapshot {
    pub(crate) devices: Arc<[Arc<DeviceState>]>,
    pub(crate) blocked: Vec<BlockedDevice>,
    pub(crate) selected: Option<Arc<DeviceState>>,
    pub(crate) mouse_images: HashMap<String, Arc<gpui::RenderImage>>,
    pub(crate) mouse_models: HashMap<String, Arc<MouseMesh3D>>,
    pub(crate) has_real: bool,
    pub(crate) demo_mode: bool,
    pub(crate) scanning: bool,
    pub(crate) settings: AppSettings,
    pub(crate) status_banner: Option<(String, bool)>,
    pub(crate) hotplug_toast: Option<(String, bool)>,
    pub(crate) update_status: UpdateStatus,
    pub(crate) live_travel_sensor_attached: bool,
    pub(crate) live_travel_sample: Option<switch_lab::LiveTravelSample>,
}

impl Snapshot {
    pub fn capture(core: &GearCore) -> Self {
        let devices = core.active_devices_arc();
        let selected = if devices.is_empty() {
            None
        } else {
            core.selected_device_id
                .as_ref()
                .and_then(|id| devices.iter().find(|d| &d.id == id))
                .or_else(|| devices.first())
                .cloned()
        };

        let mut mouse_images = HashMap::new();
        let mut mouse_models = HashMap::new();
        for dev in devices.iter() {
            if dev.is_keyboard() {
                continue;
            }
            let disp = display_name(dev);
            let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
            if let Some(img) = core.image_cache.get(&disp, col).or_else(|| {
                (disp != dev.name)
                    .then(|| core.image_cache.get(&dev.name, col))
                    .flatten()
            }) {
                mouse_images.insert(dev.id.clone(), img);
            }
            if core.settings.show_3d_models
                && let Some(mesh) = core.model_cache.get(&disp).or_else(|| {
                    (disp != dev.name)
                        .then(|| core.model_cache.get(&dev.name))
                        .flatten()
                })
            {
                mouse_models.insert(dev.id.clone(), mesh);
            }
        }
        Self {
            devices,
            blocked: core.blocked_devices.clone(),
            selected,
            mouse_images,
            mouse_models,
            has_real: !core.real_devices.is_empty(),
            demo_mode: core.demo_mode,
            scanning: core.scanning,
            settings: core.settings.clone(),
            status_banner: core
                .status_banner
                .as_ref()
                .map(|(text, err, _)| (text.clone(), *err)),
            hotplug_toast: core
                .hotplug_toast
                .as_ref()
                .map(|(msg, connected, _)| (msg.clone(), *connected)),
            update_status: core.update_status.clone(),
            live_travel_sensor_attached: core.live_travel_sensor_attached,
            live_travel_sample: core.live_travel_sample.clone(),
        }
    }

    pub fn has_update(&self) -> bool {
        matches!(self.update_status, UpdateStatus::Available(_))
    }

    pub fn in_demo(&self) -> bool {
        !self.has_real && self.demo_mode
    }
}

pub fn format_num_hz(hz: u32) -> String {
    if hz >= 1000 && hz.is_multiple_of(1000) {
        format!("{}K Hz", hz / 1000)
    } else {
        format!("{hz} Hz")
    }
}

pub fn display_name(dev: &DeviceState) -> String {
    let clean = dev.name.strip_suffix(" (Demo)").unwrap_or(&dev.name);
    if dev.is_keyboard()
        || clean.starts_with("ATK ")
        || clean.starts_with("VXE ")
        || clean.starts_with("Akko ")
        || clean.starts_with("MonsGeek ")
        || clean.starts_with("Logitech ")
    {
        clean.to_string()
    } else {
        format!("ATK {clean}")
    }
}

pub fn stage_led(dev: &DeviceState) -> Rgba {
    dev.settings
        .dpi_stages
        .get(dev.settings.active_dpi_index)
        .map(|s| stage_rgb(s.color))
        .unwrap_or(ACCENT)
}

pub fn link_label(dev: &DeviceState, lang: &str) -> String {
    if !dev.online {
        i18n::tr(lang, "connection.short_sleeping")
    } else if dev.connection.is_wired() {
        i18n::tr(lang, "connection.short_usb")
    } else {
        i18n::tr(lang, "connection.short_wireless")
    }
}

pub fn battery_text(dev: &DeviceState) -> String {
    match dev.battery {
        Some(b) => format!("{b}%"),
        None => "—".into(),
    }
}

pub fn format_hours_number(hours: f32) -> String {
    if hours >= 10.0 {
        (hours.round() as u32).to_string()
    } else {
        let tenths = (hours * 10.0).round() as u32;
        if tenths.is_multiple_of(10) {
            (tenths / 10).to_string()
        } else {
            format!("{}.{}", tenths / 10, tenths % 10)
        }
    }
}

pub fn format_duration_compact(hours: f32, lang: &str) -> String {
    if hours < 1.0 {
        let mins = if hours <= 0.01 {
            0u32
        } else {
            (hours * 60.0).round().max(1.0) as u32
        };
        i18n::tr_fmt(
            lang,
            "perf.battery_life_mins_unit",
            &[("mins", &mins.to_string())],
        )
    } else {
        let h_str = format_hours_number(hours);
        i18n::tr_fmt(lang, "perf.battery_life_hours_unit", &[("hours", &h_str)])
    }
}

pub fn firmware_label(dev: &DeviceState, lang: &str) -> String {
    let mouse_known = !dev.firmware.is_empty() && !dev.firmware.eq_ignore_ascii_case("unknown");
    match (mouse_known, &dev.dongle_firmware) {
        (true, Some(dfw)) => i18n::tr_fmt(
            lang,
            "overview.firmware_with_dongle",
            &[("fw", &dev.firmware), ("dongle", dfw)],
        ),
        (true, None) => dev.firmware.clone(),
        (false, Some(dfw)) => {
            i18n::tr_fmt(lang, "overview.firmware_dongle_only", &[("dongle", dfw)])
        }
        (false, None) => "—".into(),
    }
}

pub fn open_locales_folder() {
    let Some(dir) = i18n::locales_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
}
