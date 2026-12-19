#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod assets;
mod autostart;
mod device;
mod i18n;
mod mouse_visuals;
mod providers;
mod settings;
mod single_instance;
mod switch_lab;
mod tray;
mod ui;
mod updater;

use app::{
    CloseWindow, CoreGlobal, ExitFullScreen, GearCore, MinimizeWindow, OpenSettings, Quit,
    ToggleFullScreen, open_or_focus_main_window,
};
#[cfg(target_os = "macos")]
use app::request_macos_notification_permission;
use gpui::{App, KeyBinding, Menu, MenuItem, QuitMode, prelude::*};
use gpui_platform::application;
use ui::keyboard::layout::format_mm;
use updater::CURRENT_VERSION;

fn run_cli_probe() {
    println!("GearApp v{CURRENT_VERSION} — Real HID Hardware Probe");
    let api = match hidapi::HidApi::new() {
        Ok(api) => api,
        Err(err) => {
            eprintln!("Failed to initialize HID API: {err}");
            std::process::exit(1);
        }
    };

    let res = providers::discover_all_devices(&api);
    println!("\nConnected devices: {}", res.drivers.len());
    for drv in &res.drivers {
        let s = drv.state();
        println!("----------------------------------------");
        println!("Name:        {}", s.name);
        println!("USB Product: {}", s.product_name);
        println!("VID:PID:     {:04X}:{:04X}", s.vendor_id, s.product_id);
        println!(
            "Connection:  {} (online={})",
            s.connection.label(),
            s.online
        );
        println!(
            "Battery:     {:?}% (charging={}, voltage={:?} mV)",
            s.battery, s.charging, s.voltage_mv
        );
        if let Some(kb) = &s.keyboard {
            let pk = kb.primary_key();
            println!(
                "Firmware:    usb={}, rf={:?}, serial={}",
                s.firmware, s.dongle_firmware, s.serial
            );
            let preset_str = match kb.mag_preset_mode {
                Some(0) => " · Preset: Comfort (2.0mm)",
                Some(1) => " · Preset: Sensitive (0.5mm)",
                Some(2) => " · Preset: Gaming (0.5mm + RT)",
                Some(3) => " · Preset: Custom",
                _ => "",
            };
            println!(
                "Keyboard:    {} · {} · FW device_id={} · Profile {}{}",
                kb.layout.short_label(),
                kb.proto.label(),
                kb.firmware_device_id,
                kb.profile_index + 1,
                preset_str,
            );
            if kb.has_hall_effect {
                println!(
                    "Polling:     {} Hz | Actuation: {} | RT: {} ({} / {}) | DZ: {} | SOCD A↔D: {}",
                    kb.polling_rate_hz,
                    format_mm(pk.actuation_um10),
                    if pk.rapid_trigger { "ON" } else { "OFF" },
                    format_mm(pk.rt_press_um10),
                    format_mm(pk.rt_release_um10),
                    format_mm(pk.bottom_deadzone_um10),
                    if kb.is_ad_socd_enabled() { "ON" } else { "OFF" },
                );
                println!(
                    "RGB:         mode={} bright={}/{} speed={}/{} dazzle={} color=#{:02X}{:02X}{:02X} | Sleep: 2.4G={}s/{}m BT={}s/{}m{}",
                    kb.rgb.mode,
                    kb.rgb.brightness,
                    kb.max_brightness,
                    kb.rgb.speed,
                    kb.max_speed,
                    kb.rgb.dazzle,
                    kb.rgb.color.0,
                    kb.rgb.color.1,
                    kb.rgb.color.2,
                    kb.sleep.rf24_idle_secs,
                    kb.sleep.rf24_deep_secs / 60,
                    kb.sleep.bt_idle_secs,
                    kb.sleep.bt_deep_secs / 60,
                    if kb.dual_link_merged {
                        " · Dual USB-C+2.4G merged"
                    } else {
                        ""
                    },
                );
            } else {
                println!(
                    "Backlight:   {} | mode={} bright={}/{} speed={}/{} color=#{:02X}{:02X}{:02X} | Sleep code: {:?} | Keymap: {}",
                    if kb.supports_rgb_color {
                        "RGB"
                    } else {
                        "Single-LED"
                    },
                    kb.rgb.mode,
                    kb.rgb.brightness,
                    kb.max_brightness,
                    kb.rgb.speed,
                    kb.max_speed,
                    kb.rgb.color.0,
                    kb.rgb.color.1,
                    kb.rgb.color.2,
                    kb.rk_sleep_code,
                    kb.supports_keymap,
                );
            }
        } else {
            println!("CID/MID:     {:?}", s.cid_mid);
            println!("Sensor:      {}", s.sensor.label());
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
    }

    if res.drivers.is_empty() {
        let raw_supported: Vec<_> = api
            .device_list()
            .filter(|i| providers::is_supported_vid(i.vendor_id()))
            .collect();
        if !raw_supported.is_empty() {
            println!(
                "\nRaw supported HID interfaces seen by OS ({}):",
                raw_supported.len()
            );
            for info in raw_supported {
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
            "\nDetected hardware blocked by OS permissions ({}):",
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

// Finder uses the icon catalog in the packaged app. A bare cargo run has no bundle.
#[cfg(target_os = "macos")]
fn set_unbundled_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{NSBundle, NSData};

    if NSBundle::mainBundle().bundleIdentifier().is_some() {
        return;
    }
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../assets/icons/GearApp.icns"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        // SAFETY: AppKit receives a non-null NSImage on the main thread.
        unsafe {
            NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&image))
        };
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
        {
            set_unbundled_dock_icon();
            request_macos_notification_permission();
        }

        let guard = instance_guard
            .take()
            .expect("single-instance guard should be available at startup");
        let core = cx.new(|cx| GearCore::new(guard, cx));
        cx.set_global(CoreGlobal(core));

        cx.on_action(|_: &Quit, cx| {
            let core = cx.global::<CoreGlobal>().0.clone();
            core.update(cx, |core, _| {
                core.stop_live_travel_stream();
                core.flush_all_pending_writes();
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
            if cx.windows().is_empty() {
                core_entity.update(cx, |core, _| {
                    core.stop_live_travel_stream();
                });
            }
            let should_quit = {
                let core = core_entity.read(cx);
                core.force_quit || !core.settings.run_in_background
            };
            if should_quit && cx.windows().is_empty() {
                core_entity.update(cx, |core, _| {
                    core.flush_all_pending_writes();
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
