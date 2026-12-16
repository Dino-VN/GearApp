//! Extensible HID device driver architecture.
//!
//! To support a new hardware family (e.g. BitMouse, Hechi, Holtek, keyboards,
//! or headsets), implement `MouseDriver` and register its discovery function in
//! `discover_all_devices`.

pub mod bitmouse;
pub mod compx;
pub mod rongyuan;
pub mod royalkludge;

use crate::device::{
    ButtonBinding, ButtonSlot, DeviceCategory, DeviceState, DksConfig, KeyboardMacro,
    KeyboardRgbState, KeyboardSleepConfig, MagneticKeyConfig, ModTapConfig,
};
use hidapi::HidApi;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedDevice {
    pub product_name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub protocol: &'static str,
    pub reason: String,
    pub is_permission_error: bool,
}

pub struct DiscoveryResult {
    pub drivers: Vec<Box<dyn MouseDriver>>,
    pub blocked: Vec<BlockedDevice>,
}

#[derive(Clone, Debug)]
pub enum HardwareEvent {
    DpiChanged {
        device_name: String,
        stage_index: usize,
        dpi: u32,
    },
    PollingRateChanged {
        hz: u32,
    },
    ProfileChanged {
        profile: u8,
    },
}

pub trait MouseDriver: Send {
    fn id(&self) -> &str;
    fn state(&self) -> &DeviceState;

    /// Poll live battery, charging, online status, and refresh settings if mouse woke up.
    fn poll_status(&mut self) -> Result<(), String>;

    /// Non-blocking / short-timeout check for unsolicited hardware events (e.g. physical DPI button).
    fn poll_events(&mut self, timeout_ms: i32) -> Vec<HardwareEvent>;

    /// Re-read full EEPROM settings from the mouse.
    fn refresh_full(&mut self) -> Result<(), String>;

    fn set_active_dpi_stage(&mut self, stage_index: usize) -> Result<u32, String>;
    fn set_stage_dpi(&mut self, stage_index: usize, dpi: u32) -> Result<u32, String>;
    fn set_stage_color(&mut self, stage_index: usize, color: (u8, u8, u8)) -> Result<(), String>;
    fn set_polling_rate(&mut self, hz: u32) -> Result<(), String>;
    fn set_profile(&mut self, profile: u8) -> Result<(), String>;
    fn set_motion_sync(&mut self, enabled: bool) -> Result<(), String>;
    fn set_ripple_control(&mut self, enabled: bool) -> Result<(), String>;
    fn set_angle_snapping(&mut self, enabled: bool) -> Result<(), String>;
    fn set_debounce_ms(&mut self, ms: u8) -> Result<(), String>;
    fn set_lod(&mut self, level: u8) -> Result<(), String>;
    fn set_sleep(&mut self, enabled: bool, secs: u16) -> Result<(), String>;
    fn set_sensor_mode(&mut self, mode: u8) -> Result<(), String>;
    fn set_long_range(&mut self, enabled: bool) -> Result<(), String>;
    fn set_dpi_led(
        &mut self,
        enabled: bool,
        mode: u8,
        brightness: u8,
        speed: u8,
    ) -> Result<(), String>;
    fn set_button_binding(&mut self, slot: ButtonSlot, binding: ButtonBinding) -> Result<(), String>;

    // ── Optional Keyboard Hall Effect / RGB / Keymap methods ──────────────────
    fn kb_set_global_actuation(&mut self, _actuation_um10: u16) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_global_rapid_trigger(
        &mut self,
        _enabled: bool,
        _press_um10: u16,
        _release_um10: u16,
    ) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_global_deadzone(&mut self, _bottom_um10: u16, _top_um10: u16) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_key_magnetism(
        &mut self,
        _matrix_index: u8,
        _config: MagneticKeyConfig,
    ) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_socd_pair(&mut self, _key_a: u8, _key_b: u8, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_rgb(&mut self, _rgb: KeyboardRgbState) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_per_key_rgb(&mut self, _colors: Vec<(u8, (u8, u8, u8))>) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_rk_sleep(&mut self, _sleep_code: u8) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_options(
        &mut self,
        _win_lock: bool,
        _mac_mode: bool,
        _wasd_swap: bool,
        _anti_mistouch: bool,
        _rt_stabilizer: u8,
    ) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_key_binding(&mut self, _matrix_index: u8, _entry: [u8; 4]) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_fn_key_binding(&mut self, _matrix_index: u8, _entry: [u8; 4]) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_mag_preset(&mut self, _preset: u8) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_sleep_time(&mut self, _sleep: KeyboardSleepConfig) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_side_rgb(&mut self, _rgb: KeyboardRgbState) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_dks(&mut self, _matrix_index: u8, _config: DksConfig) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_mod_tap(&mut self, _matrix_index: u8, _config: ModTapConfig) -> Result<(), String> {
        Ok(())
    }
    fn kb_set_toggle_key(
        &mut self,
        _matrix_index: u8,
        _hold_mode: bool,
        _entry: [u8; 4],
    ) -> Result<(), String> {
        Ok(())
    }
    fn kb_clear_advanced_key(&mut self, _matrix_index: u8) -> Result<(), String> {
        Ok(())
    }
    fn kb_write_macro(&mut self, _macro_slot: u8, _macro_data: KeyboardMacro) -> Result<(), String> {
        Ok(())
    }
    fn kb_factory_reset(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn kb_calibrate_start(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// USB Vendor IDs currently supported across registered protocol drivers.
pub const SUPPORTED_VIDS: &[u16] = &[0x373B, 0x3554, 0x3151, 0x38EE, 0x39AB, 0x258A];

/// Lightweight sorted fingerprint of all currently enumerated HID interfaces
/// belonging to [`SUPPORTED_VIDS`]. Calling this after `HidApi::refresh_devices`
/// opens zero handles and sends zero USB packets, making ~1 Hz hot-plug
/// detection virtually free while ignoring unrelated USB peripherals.
pub fn supported_hid_topology_signature(api: &HidApi) -> Vec<(u16, u16, u16, u16, String)> {
    let mut sig: Vec<(u16, u16, u16, u16, String)> = api
        .device_list()
        .filter(|info| SUPPORTED_VIDS.contains(&info.vendor_id()))
        .map(|info| {
            (
                info.vendor_id(),
                info.product_id(),
                info.usage_page(),
                info.usage(),
                info.path().to_string_lossy().into_owned(),
            )
        })
        .collect();
    sig.sort();
    sig
}

/// Discover all supported real HID devices using registered protocol drivers.
pub fn discover_all_devices(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<Box<dyn MouseDriver>> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();

    let bitmouse_res = bitmouse::discover_bitmouse_devices(api);
    for drv in bitmouse_res.drivers {
        drivers.push(Box::new(drv));
    }
    blocked.extend(bitmouse_res.blocked);

    let compx_res = compx::discover_compx_devices(api);
    for drv in compx_res.drivers {
        drivers.push(Box::new(drv));
    }
    blocked.extend(compx_res.blocked);

    let rongyuan_res = rongyuan::discover_rongyuan_devices(api);
    for drv in rongyuan_res.drivers {
        drivers.push(Box::new(drv));
    }
    blocked.extend(rongyuan_res.blocked);

    let rk_res = royalkludge::discover_royalkludge_devices(api);
    for drv in rk_res.drivers {
        drivers.push(Box::new(drv));
    }
    blocked.extend(rk_res.blocked);

    // Auto-merge dual-connected USB-C + 2.4GHz mice: when the same mouse is plugged
    // into USB-C while its 2.4G dongle stays plugged in, keep the single active link
    // (preferring online wired USB-C when both respond, or the online link if one sleeps).
    deduplicate_dual_link_mice(&mut drivers);

    // Drop blocked entries if another protocol driver opened the same (vid, pid) cleanly.
    blocked.retain(|b| {
        !drivers
            .iter()
            .any(|d| d.state().vendor_id == b.vendor_id && d.state().product_id == b.product_id)
    });

    // Future drivers (Hechi, Holtek, VIA keyboards, TTGK headsets, etc.)
    // plug in right here without touching the UI or worker loop.
    DiscoveryResult { drivers, blocked }
}

/// Canonical identity key for matching a wired mouse with its paired 2.4GHz dongle.
fn mouse_merge_key(s: &DeviceState) -> Option<String> {
    if s.category != DeviceCategory::Mouse {
        return None;
    }
    if let Some((cid, mid)) = s.cid_mid {
        return Some(format!("cid:{cid}:{mid}"));
    }
    let clean = s.name.trim().to_ascii_lowercase();
    if !clean.is_empty() && clean != "atk gaming mouse" {
        return Some(format!("name:{clean}"));
    }
    None
}

/// Return true if candidate `a` should supersede `b` when both represent the same
/// physical mouse plugged in via USB-C and 2.4GHz simultaneously.
pub(crate) fn mouse_link_rank(online: bool, is_wired: bool) -> u8 {
    match (online, is_wired) {
        (true, true) => 3,
        (true, false) => 2,
        (false, true) => 1,
        (false, false) => 0,
    }
}

fn deduplicate_dual_link_mice(drivers: &mut Vec<Box<dyn MouseDriver>>) {
    let mut best_rank_by_key: std::collections::HashMap<String, (u8, usize)> =
        std::collections::HashMap::new();
    for (idx, drv) in drivers.iter().enumerate() {
        let st = drv.state();
        if let Some(key) = mouse_merge_key(st) {
            let rank = mouse_link_rank(st.online, st.connection.is_wired());
            best_rank_by_key
                .entry(key)
                .and_modify(|cur| {
                    if rank > cur.0 {
                        *cur = (rank, idx);
                    }
                })
                .or_insert((rank, idx));
        }
    }
    let mut keep_idx = 0usize;
    drivers.retain(|drv| {
        let idx = keep_idx;
        keep_idx += 1;
        let st = drv.state();
        match mouse_merge_key(st) {
            Some(key) => best_rank_by_key
                .get(&key)
                .is_none_or(|&(_, winner)| winner == idx),
            None => true,
        }
    });
}

/// Request macOS Input Monitoring permission via the official IOKit API and open
/// System Settings → Privacy & Security → Input Monitoring.
#[cfg(target_os = "macos")]
pub fn request_hid_permission_macos() {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOHIDRequestAccess(request_type: u32) -> bool;
    }
    // kIOHIDRequestTypeListenEvent = 1
    unsafe {
        let _ = IOHIDRequestAccess(1);
    }
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
        .spawn();
}

#[cfg(not(target_os = "macos"))]
pub fn request_hid_permission_macos() {}
