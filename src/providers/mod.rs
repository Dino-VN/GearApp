//! Hardware provider seam: registry, compact [`DeviceDriver`] trait, and cross-provider
//! discovery / dual-link deduplication.
//!
//! Layer 1 module: depends ONLY on `crate::device`, `hidapi`, `serde`, and `crate::settings`.
//! Zero `gpui` or UI imports.
//!
//! Adding a new hardware vendor requires:
//! 1. Adding a provider module under `src/providers/<vendor>/` implementing [`DeviceDriver`]
//!    and exposing `pub const PROVIDER: ProviderSpec`.
//! 2. Adding that `PROVIDER` entry to [`REGISTERED_PROVIDERS`].

pub mod akko;
pub mod atk;
pub mod aula;
pub mod hid;
pub mod hotplug;
pub mod logitech;
pub mod mchose;
pub mod royalkludge;
pub mod worker;
pub mod zuoya;

pub use hid::request_hid_permission_macos;

use std::collections::HashMap;

use hidapi::HidApi;

use crate::device::{
    BatteryLifeEstimate, DeviceCategory, DeviceCommand, DeviceState, KeyboardLayoutKind,
    KeyboardProtocol, KeyboardState, RemainingBatteryEstimate,
};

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
    pub drivers: Vec<Box<dyn DeviceDriver>>,
    pub blocked: Vec<BlockedDevice>,
}

#[derive(Clone, Debug)]
pub enum HardwareEvent {
    Dpi {
        device_name: String,
        stage_index: usize,
        dpi: u32,
    },
    PollingRate {
        hz: u32,
    },
    Profile {
        profile: u8,
    },
    KeyTravel {
        device_id: String,
        depth_mm: f32,
    },
}

/// Structured side-effect summary returned by [`DeviceDriver::apply_command`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandOutcome {
    /// Whether the driver's [`DeviceState`] changed and a UI snapshot should be emitted.
    pub state_changed: bool,
    /// Optional non-error status toast to display in the UI.
    pub notice: Option<String>,
    /// Optional `(stage_index, applied_dpi)` emitted by DPI write commands.
    pub dpi_changed: Option<(usize, u32)>,
    /// Optional `(active, sensor_attached)` emitted by `DeviceCommand::KbSetMagnetismReport`.
    pub travel_mode: Option<(bool, bool)>,
}

impl CommandOutcome {
    pub fn unchanged() -> Self {
        Self::default()
    }

    pub fn dirty() -> Self {
        Self {
            state_changed: true,
            ..Self::default()
        }
    }

    pub fn dirty_with_notice(notice: impl Into<String>) -> Self {
        Self {
            state_changed: true,
            notice: Some(notice.into()),
            ..Self::default()
        }
    }

    pub fn dpi_changed(stage_index: usize, dpi: u32) -> Self {
        Self {
            state_changed: true,
            dpi_changed: Some((stage_index, dpi)),
            ..Self::default()
        }
    }

    pub fn travel_mode(active: bool, sensor_attached: bool) -> Self {
        Self {
            travel_mode: Some((active, sensor_attached)),
            ..Self::default()
        }
    }
}

/// Deep hardware driver seam implemented by every provider adapter (ATK COMPX, ATK BitMouse,
/// Akko/MonsGeek RongYuan, Royal Kludge, AULA F75, etc.).
pub trait DeviceDriver: Send {
    fn id(&self) -> &str;
    fn state(&self) -> &DeviceState;

    /// Whether opening the device card may trigger a passive [`DeviceDriver::refresh_full`].
    /// Write-only protocols (such as Royal Kludge RK84) override this to `false` so opening
    /// the card never transmits unsolicited LED writes.
    fn supports_passive_open_sync(&self) -> bool {
        true
    }

    /// Returns `true` while this driver is actively streaming real-time analog key travel.
    fn has_active_travel_stream(&self) -> bool {
        false
    }

    /// Poll live battery, charging, online status, and refresh settings if a wireless device woke up.
    fn poll_status(&mut self) -> Result<(), String>;

    /// Non-blocking / short-timeout check for unsolicited hardware events (e.g. physical DPI button
    /// or live Hall Effect travel packets).
    fn poll_events(&mut self, timeout_ms: i32) -> Vec<HardwareEvent>;

    /// Re-read full device configuration from hardware (or re-sync local state).
    fn refresh_full(&mut self) -> Result<(), String>;

    /// Execute a device-targeted [`DeviceCommand`] and return its [`CommandOutcome`].
    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String>;
}

/// Registration entry for a single hardware provider in [`REGISTERED_PROVIDERS`].
#[derive(Clone, Copy)]
pub struct ProviderSpec {
    #[allow(dead_code)]
    pub id: &'static str,
    pub vids: &'static [u16],
    pub discover: fn(&HidApi) -> DiscoveryResult,
    pub demo_devices: fn() -> Vec<DeviceState>,
}

/// Single source of truth for all active hardware providers.
pub const REGISTERED_PROVIDERS: &[ProviderSpec] = &[
    atk::PROVIDER,
    logitech::PROVIDER,
    akko::PROVIDER,
    royalkludge::PROVIDER,
    aula::PROVIDER,
    mchose::PROVIDER,
    zuoya::PROVIDER,
];

/// Return `true` if `vid` is claimed by at least one registered hardware provider.
pub fn is_supported_vid(vid: u16) -> bool {
    REGISTERED_PROVIDERS
        .iter()
        .any(|provider| provider.vids.contains(&vid))
}

/// Lightweight sorted fingerprint of all currently enumerated HID interfaces belonging to
/// registered providers. Opens zero handles and sends zero USB packets.
pub fn supported_hid_topology_signature(api: &HidApi) -> Vec<(u16, u16, u16, u16, String)> {
    hid::hid_topology_signature(api, is_supported_vid)
}

/// Discover all connected real HID devices across [`REGISTERED_PROVIDERS`], deduplicate
/// dual-connected USB-C + 2.4GHz mice, and suppress blocked entries for cleanly opened devices.
pub fn discover_all_devices(api: &HidApi) -> DiscoveryResult {
    let mut drivers: Vec<Box<dyn DeviceDriver>> = Vec::new();
    let mut blocked: Vec<BlockedDevice> = Vec::new();

    for provider in REGISTERED_PROVIDERS {
        let res = (provider.discover)(api);
        drivers.extend(res.drivers);
        blocked.extend(res.blocked);
    }

    // Auto-merge dual-connected USB-C + 2.4GHz mice: when the same mouse is plugged
    // into USB-C while its 2.4G dongle stays plugged in, keep the single active link
    // (preferring online wired USB-C when both respond, or the online link if one sleeps).
    deduplicate_dual_link_mice(&mut drivers);

    // Drop blocked entries if another protocol driver opened the same (vid, pid) cleanly.
    let opened_vid_pids: Vec<(u16, u16)> = drivers
        .iter()
        .map(|d| {
            let st = d.state();
            (st.vendor_id, st.product_id)
        })
        .collect();
    hid::retain_unopened_blocked(&mut blocked, &opened_vid_pids);

    DiscoveryResult { drivers, blocked }
}

/// Optional preview devices aggregated across all registered providers.
/// Only shown when the user explicitly enters Demo Preview mode.
pub fn demo_devices() -> Vec<DeviceState> {
    REGISTERED_PROVIDERS
        .iter()
        .flat_map(|provider| (provider.demo_devices)())
        .collect()
}

/// Build provider-specific factory default [`KeyboardState`] (e.g. for `KbFactoryReset`
/// optimistic updates and Demo/fallback paths).
pub fn default_keyboard_state(
    layout: KeyboardLayoutKind,
    proto: KeyboardProtocol,
    firmware_device_id: u32,
    is_dongle: bool,
) -> KeyboardState {
    if proto == KeyboardProtocol::RoyalKludge || layout == KeyboardLayoutKind::Layout75Compact84 {
        return royalkludge::default_rk84_state(firmware_device_id as u16);
    }
    if proto.is_aula() {
        return aula::default_aula_state(layout, proto, is_dongle);
    }
    if proto.is_mchose() {
        return mchose::default_mchose_state(layout, proto, is_dongle);
    }
    if proto.is_zuoya() {
        return zuoya::default_zuoya_state(layout, is_dongle);
    }
    akko::default_keyboard_state(layout, proto, firmware_device_id, is_dongle)
}

/// Look up provider-specific full-charge battery life endurance estimate for `dev`.
pub fn battery_life_estimate(dev: &DeviceState) -> Option<BatteryLifeEstimate> {
    logitech::battery_life_estimate(dev).or_else(|| atk::battery_life_estimate(dev))
}

/// Compute remaining battery runtime for `dev` at its current charge percentage & polling rate.
pub fn remaining_battery_estimate(dev: &DeviceState) -> Option<RemainingBatteryEstimate> {
    logitech::remaining_battery_estimate(dev).or_else(|| atk::remaining_battery_estimate(dev))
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

/// Link precedence when both wired USB-C and 2.4GHz interfaces represent the same
/// physical mouse simultaneously.
pub(crate) fn mouse_link_rank(online: bool, is_wired: bool) -> u8 {
    match (online, is_wired) {
        (true, true) => 3,
        (true, false) => 2,
        (false, true) => 1,
        (false, false) => 0,
    }
}

/// Collapse dual-connected USB-C + 2.4GHz mouse instances down to the highest-ranked link.
pub fn deduplicate_dual_link_mice(drivers: &mut Vec<Box<dyn DeviceDriver>>) {
    let mut best_rank_by_key: HashMap<String, (u8, usize)> = HashMap::new();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{ConnectionKind, MouseSettings, SensorKind};

    struct StubDriver {
        state: DeviceState,
    }

    impl DeviceDriver for StubDriver {
        fn id(&self) -> &str {
            &self.state.id
        }
        fn state(&self) -> &DeviceState {
            &self.state
        }
        fn poll_status(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn poll_events(&mut self, _timeout_ms: i32) -> Vec<HardwareEvent> {
            Vec::new()
        }
        fn refresh_full(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn apply_command(&mut self, _cmd: DeviceCommand) -> Result<CommandOutcome, String> {
            Ok(CommandOutcome::unchanged())
        }
    }

    fn make_mouse(
        id: &str,
        cid_mid: (u8, u8),
        connection: ConnectionKind,
        online: bool,
    ) -> Box<dyn DeviceDriver> {
        Box::new(StubDriver {
            state: DeviceState {
                id: id.into(),
                name: "ATK F1 Ultimate".into(),
                product_name: "ATK Mouse".into(),
                vendor_id: 0x373B,
                product_id: 0x11E4,
                protocol: "ATK COMPX HID",
                category: DeviceCategory::Mouse,
                sensor: SensorKind::Paw3950Ultra,
                cid_mid: Some(cid_mid),
                connection,
                online,
                battery: Some(80),
                charging: false,
                voltage_mv: None,
                firmware: "1.00".into(),
                dongle_firmware: None,
                serial: "TEST".into(),
                has_dpi_led: false,
                has_long_range: true,
                is_demo: false,
                settings: MouseSettings::default(),
                keyboard: None,
                last_synced_label: "Test".into(),
            },
        })
    }

    #[test]
    fn mouse_link_rank_prefers_online_wired_over_wireless_over_offline() {
        assert!(mouse_link_rank(true, true) > mouse_link_rank(true, false));
        assert!(mouse_link_rank(true, false) > mouse_link_rank(false, true));
        assert!(mouse_link_rank(false, true) > mouse_link_rank(false, false));
    }

    #[test]
    fn deduplicate_dual_link_mice_keeps_highest_ranked_link() {
        let mut drivers = vec![
            make_mouse("dongle", (1, 8), ConnectionKind::Wireless8K, true),
            make_mouse("wired", (1, 8), ConnectionKind::Wired8K, true),
            make_mouse("other", (2, 40), ConnectionKind::Wireless4K, true),
        ];
        deduplicate_dual_link_mice(&mut drivers);
        let ids: Vec<&str> = drivers.iter().map(|d| d.id()).collect();
        assert_eq!(ids, vec!["wired", "other"]);
    }

    #[test]
    fn command_outcome_builders_set_expected_flags() {
        assert!(!CommandOutcome::unchanged().state_changed);
        assert!(CommandOutcome::dirty().state_changed);
        let with_notice = CommandOutcome::dirty_with_notice("Saved");
        assert!(with_notice.state_changed);
        assert_eq!(with_notice.notice.as_deref(), Some("Saved"));
        let dpi = CommandOutcome::dpi_changed(2, 1600);
        assert!(dpi.state_changed);
        assert_eq!(dpi.dpi_changed, Some((2, 1600)));
        let travel = CommandOutcome::travel_mode(true, true);
        assert!(!travel.state_changed);
        assert_eq!(travel.travel_mode, Some((true, true)));
    }
}
