//! Logitech G502 HID++ 2.0 [`DeviceDriver`] implementation.
//!
//! Synchronizes battery (`0x1004` / `0x1000` / `0x1001`), onboard profiles (`0x8100`)
//! with lossless 256-byte Read-Modify-Write flash commits, plus direct `0x2201` / `0x8060`
//! fallbacks for active DPI and polling rate.
//!
//! Layer 1 module: zero `gpui` imports.

use crate::device::{
    ConnectionKind, DeviceCategory, DeviceCommand, DeviceState, DpiStage, MouseSettings,
};
use crate::providers::{CommandOutcome, DeviceDriver, HardwareEvent};

use super::catalog::LogitechMouseSpec;
use super::protocol::{
    BatteryReading, FEAT_ADJUSTABLE_DPI, FEAT_ADJUSTABLE_REPORT_RATE, FEAT_BATTERY_LEVEL_STATUS,
    FEAT_BATTERY_VOLTAGE, FEAT_ONBOARD_PROFILES, FEAT_UNIFIED_BATTERY, LOGITECH_STAGE_COLORS,
    ONBOARD_MODE_ONBOARD, OnboardProfileSector, OnboardProfilesDesc, PROFILE_SECTOR_SIZE,
    ROM_PROFILES_SECTOR_BASE, USER_PROFILES_SECTOR, encode_profile_directory, hz_to_rate_ms,
    parse_adjustable_dpi, parse_battery_level_status, parse_battery_voltage,
    parse_profile_directory, parse_unified_battery, rate_ms_to_hz,
};
use super::transport::{HidppError, HidppTransport};

struct OnboardCache {
    desc: OnboardProfilesDesc,
    profiles: Vec<OnboardProfileSector>,
    /// True if sector `0x0000` had invalid CRC (factory ROM fallback) and must be initialized on first write.
    directory_dirty: bool,
}

pub struct LogitechMouseDriver {
    transport: HidppTransport,
    spec: &'static LogitechMouseSpec,
    base_connection: ConnectionKind,
    state: DeviceState,
    onboard: Option<OnboardCache>,
}

impl LogitechMouseDriver {
    pub fn new(
        transport: HidppTransport,
        spec: &'static LogitechMouseSpec,
        product_name: String,
        vendor_id: u16,
        product_id: u16,
        serial: String,
        base_connection: ConnectionKind,
    ) -> Result<Self, String> {
        let id = format!(
            "logi-{:04x}-{:04x}-idx{:02x}-{}",
            vendor_id,
            product_id,
            transport.device_index(),
            if serial.is_empty() { "0" } else { &serial }
        );
        let default_stages = vec![
            DpiStage::new(400, LOGITECH_STAGE_COLORS[0]),
            DpiStage::new(800, LOGITECH_STAGE_COLORS[1]),
            DpiStage::new(1600, LOGITECH_STAGE_COLORS[2]),
            DpiStage::new(3200, LOGITECH_STAGE_COLORS[3]),
            DpiStage::new(6400, LOGITECH_STAGE_COLORS[4]),
        ];
        let state = DeviceState {
            id,
            name: spec.display_name.to_string(),
            product_name,
            vendor_id,
            product_id,
            protocol: "Logitech HID++ 2.0",
            category: DeviceCategory::Mouse,
            sensor: spec.sensor,
            cid_mid: None,
            connection: base_connection,
            online: true,
            battery: None,
            charging: false,
            voltage_mv: None,
            firmware: "—".into(),
            dongle_firmware: None,
            serial,
            has_dpi_led: false,
            has_long_range: false,
            is_demo: false,
            settings: MouseSettings {
                polling_rate_hz: 1000,
                dpi_stages: default_stages,
                active_dpi_index: 1,
                max_dpi_stages: 5,
                profile_index: 0,
                profile_count: spec.default_profiles,
                angle_snapping: false,
                sleep_enabled: !base_connection.is_wired(),
                sleep_secs: 300,
                ..MouseSettings::default()
            },
            keyboard: None,
            last_synced_label: "Connected".into(),
        };

        let mut driver = Self {
            transport,
            spec,
            base_connection,
            state,
            onboard: None,
        };
        driver.refresh_full()?;
        Ok(driver)
    }

    fn read_battery(&mut self) -> Result<Option<BatteryReading>, HidppError> {
        if self
            .transport
            .feature_index(FEAT_UNIFIED_BATTERY)?
            .is_some()
        {
            let p = self
                .transport
                .request_feature(FEAT_UNIFIED_BATTERY, 0x01, &[], 300)?;
            return Ok(Some(parse_unified_battery(&p)));
        }
        if self
            .transport
            .feature_index(FEAT_BATTERY_LEVEL_STATUS)?
            .is_some()
        {
            let p = self
                .transport
                .request_feature(FEAT_BATTERY_LEVEL_STATUS, 0x00, &[], 300)?;
            return Ok(Some(parse_battery_level_status(&p)));
        }
        if self
            .transport
            .feature_index(FEAT_BATTERY_VOLTAGE)?
            .is_some()
        {
            let p = self
                .transport
                .request_feature(FEAT_BATTERY_VOLTAGE, 0x00, &[], 300)?;
            return Ok(Some(parse_battery_voltage(&p)));
        }
        Ok(None)
    }

    fn apply_battery(&mut self, reading: BatteryReading) {
        self.state.battery = reading.percent;
        self.state.charging = reading.charging;
        self.state.voltage_mv = reading.voltage_mv;
    }

    fn read_onboard_sector(
        &mut self,
        sector: u16,
        sector_size: usize,
    ) -> Result<Vec<u8>, HidppError> {
        let mut data = vec![0u8; sector_size];
        let mut offset = 0usize;
        while offset < sector_size {
            let read_off = if sector_size - offset < 16 {
                sector_size - 16
            } else {
                offset
            };
            let s_be = sector.to_be_bytes();
            let o_be = (read_off as u16).to_be_bytes();
            let chunk = self.transport.request_feature(
                FEAT_ONBOARD_PROFILES,
                0x05,
                &[s_be[0], s_be[1], o_be[0], o_be[1]],
                450,
            )?;
            data[read_off..read_off + 16].copy_from_slice(&chunk);
            offset += 16;
        }
        Ok(data)
    }

    fn write_onboard_sector(&mut self, sector: u16, data: &[u8]) -> Result<(), HidppError> {
        let count = data.len() as u16;
        let s_be = sector.to_be_bytes();
        let c_be = count.to_be_bytes();
        self.transport.request_feature(
            FEAT_ONBOARD_PROFILES,
            0x06,
            &[s_be[0], s_be[1], 0x00, 0x00, c_be[0], c_be[1]],
            500,
        )?;
        for chunk in data.chunks(16) {
            let mut block = [0xFFu8; 16];
            block[..chunk.len()].copy_from_slice(chunk);
            self.transport
                .request_feature(FEAT_ONBOARD_PROFILES, 0x07, &block, 500)?;
        }
        self.transport
            .request_feature(FEAT_ONBOARD_PROFILES, 0x08, &[], 800)?;
        Ok(())
    }

    fn read_current_profile_index(&mut self, profile_count: u8) -> Result<u8, HidppError> {
        let p = self
            .transport
            .request_feature(FEAT_ONBOARD_PROFILES, 0x04, &[], 350)?;
        let mut idx = p[1];
        if self.spec.index_offset_quirk && idx > 0 {
            idx -= 1;
        }
        Ok(idx.min(profile_count.saturating_sub(1)))
    }

    fn read_current_dpi_index(&mut self) -> Result<usize, HidppError> {
        let p = self
            .transport
            .request_feature(FEAT_ONBOARD_PROFILES, 0x0B, &[], 350)?;
        Ok(usize::from(p[0]).min(4))
    }

    fn sync_onboard_profiles(&mut self) -> Result<bool, HidppError> {
        if self
            .transport
            .feature_index(FEAT_ONBOARD_PROFILES)?
            .is_none()
        {
            return Ok(false);
        }

        let desc_raw = self
            .transport
            .request_feature(FEAT_ONBOARD_PROFILES, 0x00, &[], 400)?;
        let desc = OnboardProfilesDesc::parse(&desc_raw);
        if !desc.is_supported() {
            return Ok(false);
        }

        // Ensure onboard memory mode (0x01) so profiles & DPI stages are active in hardware.
        let mode_raw = self
            .transport
            .request_feature(FEAT_ONBOARD_PROFILES, 0x02, &[], 350)?;
        if mode_raw[0] != ONBOARD_MODE_ONBOARD {
            self.transport.request_feature(
                FEAT_ONBOARD_PROFILES,
                0x01,
                &[ONBOARD_MODE_ONBOARD],
                450,
            )?;
        }

        let active_profile = self.read_current_profile_index(desc.profile_count)?;
        let sector_size = usize::from(desc.sector_size);
        let profile_count = usize::from(desc.profile_count.min(5));

        let dir_raw = self.read_onboard_sector(USER_PROFILES_SECTOR, sector_size)?;
        let parsed_dir = parse_profile_directory(&dir_raw, profile_count);
        let directory_dirty = parsed_dir.is_none();

        let mut profiles = Vec::with_capacity(profile_count);
        for i in 0..profile_count {
            let mut loaded: Option<OnboardProfileSector> = None;
            if let Some(entries) = parsed_dir.as_ref()
                && let Some(entry) = entries.get(i)
                && entry.sector_addr != 0
                && entry.sector_addr != 0xFFFF
                && let Ok(bytes) = self.read_onboard_sector(entry.sector_addr, sector_size)
                && let Some(sec) = OnboardProfileSector::from_bytes(&bytes, entry.enabled, false)
                && sec.is_crc_valid()
            {
                loaded = Some(sec);
            }

            if loaded.is_none() {
                let rom_idx = if (i + 1) as u8 > desc.rom_profile_count.max(1) {
                    1u16
                } else {
                    (i + 1) as u16
                };
                let rom_sector = ROM_PROFILES_SECTOR_BASE + rom_idx;
                let rom_bytes = self.read_onboard_sector(rom_sector, sector_size)?;
                let enabled = i == usize::from(active_profile) || i == 0;
                if let Some(sec) = OnboardProfileSector::from_bytes(&rom_bytes, enabled, true) {
                    loaded = Some(sec);
                }
            }

            if let Some(sec) = loaded {
                profiles.push(sec);
            }
        }

        if profiles.is_empty() {
            return Ok(false);
        }

        let current_dpi_idx = self.read_current_dpi_index().unwrap_or_else(|_| {
            profiles[usize::from(active_profile).min(profiles.len() - 1)].default_dpi_index()
        });

        self.onboard = Some(OnboardCache {
            desc,
            profiles,
            directory_dirty,
        });
        self.apply_cached_profile_to_state(active_profile, Some(current_dpi_idx));
        Ok(true)
    }

    fn apply_cached_profile_to_state(&mut self, profile_index: u8, live_dpi_index: Option<usize>) {
        let Some(cache) = self.onboard.as_ref() else {
            return;
        };
        let count = cache.profiles.len().clamp(1, 5);
        let idx = usize::from(profile_index).min(count - 1);
        let sec = &cache.profiles[idx];
        let min_dpi = self.spec.sensor.min_dpi();
        let max_dpi = self.spec.sensor.max_dpi();
        let (dpi_stages, max_stages) = sec.dpi_stages(min_dpi, max_dpi);
        let active_dpi = live_dpi_index
            .unwrap_or_else(|| sec.default_dpi_index())
            .min(max_stages.saturating_sub(1));
        let (sleep_enabled, sleep_secs) = sec.sleep_config();

        self.state.settings.profile_count = count as u8;
        self.state.settings.profile_index = idx as u8;
        self.state.settings.polling_rate_hz = sec.report_rate_hz();
        self.state.settings.dpi_stages = dpi_stages;
        self.state.settings.max_dpi_stages = max_stages;
        self.state.settings.active_dpi_index = active_dpi;
        self.state.settings.angle_snapping = sec.angle_snapping();
        if !self.base_connection.is_wired() {
            self.state.settings.sleep_enabled = sleep_enabled;
            self.state.settings.sleep_secs = sleep_secs;
        }
        self.state.settings.button_bindings = sec.button_bindings();
    }

    /// Commit `profile_index` to onboard flash. If the directory sector was factory-fresh (ROM
    /// fallback) or the target profile wasn't enabled yet, writes the directory sector `0x0000`
    /// and any needed RAM sectors first.
    fn commit_profile_sector(&mut self, profile_index: usize) -> Result<(), String> {
        let (needs_full_init, sector_size, sectors_to_write, dir_payload) = {
            let cache = self
                .onboard
                .as_mut()
                .ok_or_else(|| "Onboard profiles unavailable on this Logitech mouse".to_string())?;
            if profile_index >= cache.profiles.len() {
                return Err(format!("Profile {} out of range", profile_index + 1));
            }
            let was_enabled = cache.profiles[profile_index].enabled;
            let was_rom = cache.profiles[profile_index].from_rom;
            cache.profiles[profile_index].enabled = true;
            cache.profiles[profile_index].from_rom = false;
            cache.profiles[profile_index].finalize_crc();

            let needs_dir = cache.directory_dirty || !was_enabled || was_rom;
            let sector_size = usize::from(cache.desc.sector_size).max(PROFILE_SECTOR_SIZE);
            let mut writes: Vec<(u16, [u8; PROFILE_SECTOR_SIZE])> = Vec::new();

            if cache.directory_dirty {
                for (i, sec) in cache.profiles.iter_mut().enumerate() {
                    if sec.enabled {
                        sec.from_rom = false;
                        sec.finalize_crc();
                        writes.push(((i + 1) as u16, sec.raw));
                    }
                }
            } else {
                writes.push((
                    (profile_index + 1) as u16,
                    cache.profiles[profile_index].raw,
                ));
            }

            let dir_payload = if needs_dir {
                let flags: Vec<bool> = cache.profiles.iter().map(|s| s.enabled).collect();
                Some(encode_profile_directory(&flags, sector_size))
            } else {
                None
            };
            (needs_dir, sector_size, writes, dir_payload)
        };

        for (sector_addr, raw) in sectors_to_write {
            self.write_onboard_sector(sector_addr, &raw[..sector_size])
                .map_err(|e| {
                    format!("Failed writing Logitech onboard profile sector {sector_addr}: {e}")
                })?;
        }
        if let Some(dir_bytes) = dir_payload {
            self.write_onboard_sector(USER_PROFILES_SECTOR, &dir_bytes)
                .map_err(|e| format!("Failed writing Logitech onboard profile directory: {e}"))?;
        }
        if needs_full_init && let Some(cache) = self.onboard.as_mut() {
            cache.directory_dirty = false;
        }
        Ok(())
    }

    fn sync_fallback_direct_features(&mut self) -> Result<(), HidppError> {
        if self.transport.feature_index(FEAT_ADJUSTABLE_DPI)?.is_some()
            && let Ok(p) = self
                .transport
                .request_feature(FEAT_ADJUSTABLE_DPI, 0x02, &[0x00], 300)
        {
            let (cur, _def) = parse_adjustable_dpi(&p);
            if cur >= self.spec.sensor.min_dpi() && cur <= self.spec.sensor.max_dpi() {
                let idx = self.state.settings.active_dpi_index;
                if let Some(st) = self.state.settings.dpi_stages.get_mut(idx) {
                    st.x = cur;
                    st.y = cur;
                }
            }
        }
        if self
            .transport
            .feature_index(FEAT_ADJUSTABLE_REPORT_RATE)?
            .is_some()
            && let Ok(p) =
                self.transport
                    .request_feature(FEAT_ADJUSTABLE_REPORT_RATE, 0x01, &[], 300)
        {
            self.state.settings.polling_rate_hz = rate_ms_to_hz(p[0]);
        }
        Ok(())
    }

    fn mark_online(&mut self) {
        self.state.online = true;
        self.state.connection = self.base_connection;
        self.state.last_synced_label = "Synced".into();
    }

    fn mark_sleeping(&mut self) {
        self.state.online = false;
        if !self.base_connection.is_wired() {
            self.state.connection = ConnectionKind::Sleeping;
        }
        self.state.last_synced_label = "Sleeping".into();
    }
}

impl DeviceDriver for LogitechMouseDriver {
    fn id(&self) -> &str {
        &self.state.id
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn poll_status(&mut self) -> Result<(), String> {
        let was_offline = !self.state.online;
        if self.transport.is_receiver_slot() {
            match self.transport.ping_protocol_version(180) {
                Ok(_) => {
                    if was_offline {
                        self.transport.clear_feature_cache();
                        return self.refresh_full();
                    }
                    self.mark_online();
                }
                Err(HidppError::Offline | HidppError::Timeout) => {
                    self.mark_sleeping();
                    return Ok(());
                }
                Err(e) => return Err(e.to_string()),
            }
        }

        if let Ok(Some(bat)) = self.read_battery() {
            self.apply_battery(bat);
        }

        if let Some(cache_count) = self.onboard.as_ref().map(|c| c.profiles.len() as u8) {
            if let Ok(cur_profile) = self.read_current_profile_index(cache_count) {
                let live_dpi = self.read_current_dpi_index().ok();
                if cur_profile != self.state.settings.profile_index {
                    self.apply_cached_profile_to_state(cur_profile, live_dpi);
                } else if let Some(dpi_idx) = live_dpi {
                    let max_idx = self.state.settings.active_stage_count().saturating_sub(1);
                    self.state.settings.active_dpi_index = dpi_idx.min(max_idx);
                }
            }
        }
        Ok(())
    }

    fn poll_events(&mut self, timeout_ms: i32) -> Vec<HardwareEvent> {
        let mut events = Vec::new();
        let Some(onboard_feat_idx) = self.transport.cached_feature_index(FEAT_ONBOARD_PROFILES)
        else {
            return events;
        };
        let mut wait = timeout_ms.max(0);
        for _ in 0..4 {
            let Some((feat_idx, func_id, params)) = self.transport.poll_notification(wait) else {
                break;
            };
            wait = 0;
            if feat_idx != onboard_feat_idx {
                continue;
            }
            match func_id {
                // Event 0x00: current profile changed on hardware
                0x00 => {
                    let count = self.state.settings.active_profile_count();
                    let mut idx = params[1];
                    if self.spec.index_offset_quirk && idx > 0 {
                        idx -= 1;
                    }
                    let clamped = idx.min(count.saturating_sub(1));
                    if clamped != self.state.settings.profile_index {
                        self.apply_cached_profile_to_state(clamped, None);
                        events.push(HardwareEvent::Profile { profile: clamped });
                    }
                }
                // Event 0x01: current DPI index changed on hardware
                0x01 => {
                    let max_idx = self.state.settings.active_stage_count().saturating_sub(1);
                    let dpi_idx = usize::from(params[0]).min(max_idx);
                    if dpi_idx != self.state.settings.active_dpi_index {
                        self.state.settings.active_dpi_index = dpi_idx;
                        let dpi = self.state.settings.active_dpi();
                        events.push(HardwareEvent::Dpi {
                            device_name: self.state.name.clone(),
                            stage_index: dpi_idx,
                            dpi,
                        });
                    }
                }
                _ => {}
            }
        }
        events
    }

    fn refresh_full(&mut self) -> Result<(), String> {
        if let Err(e) = self.transport.ping_protocol_version(350) {
            if matches!(e, HidppError::Offline | HidppError::Timeout) {
                self.mark_sleeping();
                return Ok(());
            }
            return Err(e.to_string());
        }
        self.mark_online();

        if let Ok(ids) = self.transport.read_device_ids() {
            let serial = ids.serial_hex();
            if serial != "00000000" {
                self.state.serial = serial;
            }
            if let Ok((main_fw, extra_fw)) = self.transport.read_firmware_versions(ids.entity_count)
            {
                if let Some(fw) = main_fw {
                    self.state.firmware = fw;
                }
                if let Some(dfw) = extra_fw {
                    self.state.dongle_firmware = Some(dfw);
                }
            }
        }

        if let Ok(Some(bat)) = self.read_battery() {
            self.apply_battery(bat);
        }

        let used_onboard = self.sync_onboard_profiles().map_err(|e| e.to_string())?;
        if !used_onboard {
            self.sync_fallback_direct_features()
                .map_err(|e| e.to_string())?;
        }
        self.state.last_synced_label = "Synced".into();
        Ok(())
    }

    fn apply_command(&mut self, cmd: DeviceCommand) -> Result<CommandOutcome, String> {
        match cmd {
            DeviceCommand::SetActiveDpiStage { stage_index, .. } => {
                let max_idx = self.state.settings.active_stage_count().saturating_sub(1);
                let idx = stage_index.min(max_idx);
                if self.onboard.is_some() {
                    self.transport
                        .request_feature(FEAT_ONBOARD_PROFILES, 0x0C, &[idx as u8], 400)
                        .map_err(|e| format!("Failed switching Logitech DPI stage: {e}"))?;
                } else if let Some(st) = self.state.settings.dpi_stages.get(idx) {
                    let be = (st.x as u16).to_be_bytes();
                    self.transport
                        .request_feature(FEAT_ADJUSTABLE_DPI, 0x03, &[0x00, be[0], be[1]], 400)
                        .map_err(|e| format!("Failed setting Logitech DPI: {e}"))?;
                }
                self.state.settings.active_dpi_index = idx;
                let dpi = self.state.settings.active_dpi();
                Ok(CommandOutcome::dpi_changed(idx, dpi))
            }

            DeviceCommand::SetStageDpi {
                stage_index, dpi, ..
            } => {
                let min_dpi = self.spec.sensor.min_dpi();
                let max_dpi = self.spec.sensor.max_dpi();
                let snapped = (((dpi + 25) / 50) * 50).clamp(min_dpi, max_dpi);
                let max_idx = self.state.settings.active_stage_count().saturating_sub(1);
                let idx = stage_index.min(max_idx);

                if let Some(cache) = self.onboard.as_mut() {
                    let prof_idx = usize::from(self.state.settings.profile_index)
                        .min(cache.profiles.len().saturating_sub(1));
                    let prev_raw = cache.profiles[prof_idx].raw;
                    cache.profiles[prof_idx].set_stage_dpi(idx, snapped);
                    if let Err(e) = self.commit_profile_sector(prof_idx) {
                        if let Some(c) = self.onboard.as_mut() {
                            c.profiles[prof_idx].raw = prev_raw;
                        }
                        return Err(e);
                    }
                    // Re-select current DPI stage so the mouse applies the new DPI immediately.
                    if idx == self.state.settings.active_dpi_index {
                        let _ = self.transport.request_feature(
                            FEAT_ONBOARD_PROFILES,
                            0x0C,
                            &[idx as u8],
                            350,
                        );
                    }
                } else {
                    let be = (snapped as u16).to_be_bytes();
                    self.transport
                        .request_feature(FEAT_ADJUSTABLE_DPI, 0x03, &[0x00, be[0], be[1]], 400)
                        .map_err(|e| format!("Failed setting Logitech DPI: {e}"))?;
                }

                if let Some(st) = self.state.settings.dpi_stages.get_mut(idx) {
                    st.x = snapped;
                    st.y = snapped;
                }
                Ok(CommandOutcome::dpi_changed(idx, snapped))
            }

            DeviceCommand::SetPollingRate { hz, .. } => {
                let rate_ms = hz_to_rate_ms(hz);
                let applied_hz = rate_ms_to_hz(rate_ms);
                if let Some(cache) = self.onboard.as_mut() {
                    let prof_idx = usize::from(self.state.settings.profile_index)
                        .min(cache.profiles.len().saturating_sub(1));
                    let prev_raw = cache.profiles[prof_idx].raw;
                    cache.profiles[prof_idx].set_report_rate_hz(applied_hz);
                    if let Err(e) = self.commit_profile_sector(prof_idx) {
                        if let Some(c) = self.onboard.as_mut() {
                            c.profiles[prof_idx].raw = prev_raw;
                        }
                        return Err(e);
                    }
                }
                if self
                    .transport
                    .feature_index(FEAT_ADJUSTABLE_REPORT_RATE)
                    .ok()
                    .flatten()
                    .is_some()
                {
                    let _ = self.transport.request_feature(
                        FEAT_ADJUSTABLE_REPORT_RATE,
                        0x02,
                        &[rate_ms],
                        350,
                    );
                }
                self.state.settings.polling_rate_hz = applied_hz;
                Ok(CommandOutcome::dirty())
            }

            DeviceCommand::SetProfile { profile, .. } => {
                let count = self.state.settings.active_profile_count();
                let target = profile.min(count.saturating_sub(1));
                if let Some(cache) = self.onboard.as_ref() {
                    let needs_enable = cache
                        .profiles
                        .get(usize::from(target))
                        .is_some_and(|s| !s.enabled || s.from_rom);
                    if needs_enable {
                        self.commit_profile_sector(usize::from(target))?;
                    }
                    // `setCurrentProfile` takes 1-indexed profile in parameter byte 1.
                    self.transport
                        .request_feature(FEAT_ONBOARD_PROFILES, 0x03, &[0x00, target + 1], 450)
                        .map_err(|e| format!("Failed switching Logitech profile: {e}"))?;
                    let live_dpi = self.read_current_dpi_index().ok();
                    self.apply_cached_profile_to_state(target, live_dpi);
                    Ok(CommandOutcome::dirty())
                } else {
                    Err("Onboard profile switching is not supported on this Logitech device".into())
                }
            }

            DeviceCommand::SetAngleSnapping { enabled, .. } => {
                if let Some(cache) = self.onboard.as_mut() {
                    let prof_idx = usize::from(self.state.settings.profile_index)
                        .min(cache.profiles.len().saturating_sub(1));
                    let prev_raw = cache.profiles[prof_idx].raw;
                    cache.profiles[prof_idx].set_angle_snapping(enabled);
                    if let Err(e) = self.commit_profile_sector(prof_idx) {
                        if let Some(c) = self.onboard.as_mut() {
                            c.profiles[prof_idx].raw = prev_raw;
                        }
                        return Err(e);
                    }
                    self.state.settings.angle_snapping = enabled;
                    Ok(CommandOutcome::dirty())
                } else {
                    Err("Angle snapping requires Logitech onboard profiles (0x8100)".into())
                }
            }

            DeviceCommand::SetSleep { enabled, secs, .. } => {
                if self.base_connection.is_wired() {
                    return Err("Wired Logitech mice do not have wireless sleep settings".into());
                }
                if let Some(cache) = self.onboard.as_mut() {
                    let prof_idx = usize::from(self.state.settings.profile_index)
                        .min(cache.profiles.len().saturating_sub(1));
                    let prev_raw = cache.profiles[prof_idx].raw;
                    cache.profiles[prof_idx].set_sleep_config(enabled, secs);
                    if let Err(e) = self.commit_profile_sector(prof_idx) {
                        if let Some(c) = self.onboard.as_mut() {
                            c.profiles[prof_idx].raw = prev_raw;
                        }
                        return Err(e);
                    }
                    self.state.settings.sleep_enabled = enabled;
                    self.state.settings.sleep_secs = secs;
                    Ok(CommandOutcome::dirty())
                } else {
                    Err("Sleep timer requires Logitech onboard profiles (0x8100)".into())
                }
            }

            DeviceCommand::SetButtonBinding { slot, binding, .. } => {
                if let Some(cache) = self.onboard.as_mut() {
                    let prof_idx = usize::from(self.state.settings.profile_index)
                        .min(cache.profiles.len().saturating_sub(1));
                    let prev_raw = cache.profiles[prof_idx].raw;
                    cache.profiles[prof_idx].set_button_binding(slot, binding)?;
                    if let Err(e) = self.commit_profile_sector(prof_idx) {
                        if let Some(c) = self.onboard.as_mut() {
                            c.profiles[prof_idx].raw = prev_raw;
                        }
                        return Err(e);
                    }
                    self.state.settings.button_bindings[slot.index()] = binding;
                    Ok(CommandOutcome::dirty())
                } else {
                    Err("Button remapping requires Logitech onboard profiles (0x8100)".into())
                }
            }

            DeviceCommand::RefreshDevice { .. } | DeviceCommand::SyncDeviceOnOpen { .. } => {
                self.refresh_full()?;
                Ok(CommandOutcome::dirty())
            }

            DeviceCommand::SetDebounceMs { .. }
            | DeviceCommand::SetLod { .. }
            | DeviceCommand::SetMotionSync { .. }
            | DeviceCommand::SetRippleControl { .. }
            | DeviceCommand::SetSensorMode { .. }
            | DeviceCommand::SetLongRange { .. }
            | DeviceCommand::SetDpiLed { .. }
            | DeviceCommand::SetStageColor { .. } => Err(format!(
                "Setting not supported over Logitech HID++ on {}",
                self.state.name
            )),

            _ => Ok(CommandOutcome::unchanged()),
        }
    }
}
