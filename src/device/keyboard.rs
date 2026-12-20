//! Pure keyboard domain types: layouts, protocols, Hall Effect magnetic switch
//! configuration, RGB state, macros, and keyboard state queries.
//!
//! Layer 0 module: zero `hidapi`, zero `gpui`, zero provider/protocol dependencies.
//! Provider-specific factory defaults (e.g. Akko, Royal Kludge, AULA) live in
//! `src/providers/<vendor>/` and construct `KeyboardState` via `KeyboardState::blank`.

use super::layout::default_keymap_for_rows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardLayoutKind {
    /// 75% compact layout (82 keys + volume/brightness knob) — Akko MOD 007 HE family.
    Layout75,
    /// 60% compact layout (61 keys) — MonsGeek FUN60 PRO / MAX / Ultra family.
    Layout60,
    /// 75% compact 84-key layout (no cluster gaps, no knob) — Royal Kludge RK84 family.
    Layout75Compact84,
    /// 75% ANSI 80-key layout with top-right rotary knob — AULA F75 / F75 Pro family.
    Layout75Knob80,
    /// TKL 87-key ANSI layout — AULA F87 / F87 Pro.
    LayoutTklAulaF87,
    /// 96% (1800-compact) ANSI 99-key layout with numpad, no knob — AULA F99 family.
    Layout96F99,
    /// 96% ANSI 100-key layout with numpad + rotary knob — AULA F99 Pro.
    Layout96AulaF99Pro,
    /// 65% ANSI 67-key layout — AULA F68.
    Layout65AulaF68,
    /// 75% ANSI 80-key layout + rotary knob + 135x240 TFT screen — AULA S75 Pro.
    Layout75AulaS75Pro,
    /// 75% ANSI 82-key layout without knob (Ins/Del top-right, no RAlt) — MCHOSE G75 Pro.
    Layout75NoKnob82,
    /// 75% ANSI 81-key layout — MCHOSE G75 V2 (1K).
    Layout75MchoseG75V2,
    /// TKL 88-key ANSI layout + volume roller — MCHOSE G87 (RID-6).
    LayoutTklMchoseG87,
    /// TKL 88-key ANSI layout + volume roller — MCHOSE G87 V2 (1K, RID-9).
    LayoutTklMchoseG87V2,
    /// 98% ANSI 99-key layout — MCHOSE G98 / K99 / K99 V2 (RID-6).
    Layout98MchoseG98,
    /// 98% ANSI 99-key layout — MCHOSE G98 Pro (RID-9).
    Layout98MchoseG98Pro,
    /// 98% ANSI 101-key layout + calc/volume roller — MCHOSE G98 V2 / UT98 (RID-9).
    Layout98MchoseG98V2,
    /// TKL 88-key Aluminum ANSI layout — MCHOSE GX87 / GX87 V2.
    LayoutTklMchoseGX87,
    /// TKL 87-key ANSI layout — MCHOSE K87.
    LayoutTklMchoseK87,
    /// 75% ANSI 81-key layout — MCHOSE KX75.
    Layout75MchoseKX75,
    /// 75% ANSI 82-key layout — MCHOSE X75.
    Layout75MchoseX75,
    /// 75% ANSI 83-key layout — MCHOSE X75 V2.
    Layout75MchoseX75V2,
    /// 75% ANSI 80-key layout — MCHOSE Z75 / Z75S (RID-9).
    Layout75MchoseZ75,
    /// TKL 87-key ANSI layout + rotary knob & TFT LCD — Zuoya GMK87 (85 keys + 3 encoder slots).
    LayoutTklGmk87,
}

impl KeyboardLayoutKind {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Layout75 => "75% Hall Effect",
            Self::Layout60 => "60% Hall Effect",
            Self::Layout75Compact84 => "75% Compact (84)",
            Self::Layout75Knob80 => "75% Mechanical · Knob",
            Self::LayoutTklAulaF87 => "TKL Mechanical (87)",
            Self::Layout96F99 => "96% Mechanical (99)",
            Self::Layout96AulaF99Pro => "96% Mechanical · Knob",
            Self::Layout65AulaF68 => "65% Mechanical (67)",
            Self::Layout75AulaS75Pro => "75% Mechanical · Knob & TFT",
            Self::Layout75NoKnob82 => "75% Mechanical (82)",
            Self::Layout75MchoseG75V2 => "75% Mechanical (81)",
            Self::LayoutTklMchoseG87 | Self::LayoutTklMchoseG87V2 => "TKL Mechanical (88)",
            Self::Layout98MchoseG98 | Self::Layout98MchoseG98Pro => "98% Mechanical (99)",
            Self::Layout98MchoseG98V2 => "98% Mechanical (101)",
            Self::LayoutTklMchoseGX87 => "TKL Aluminum (88)",
            Self::LayoutTklMchoseK87 => "TKL Mechanical (87)",
            Self::Layout75MchoseKX75 => "75% Mechanical (81)",
            Self::Layout75MchoseX75 => "75% Mechanical (82)",
            Self::Layout75MchoseX75V2 => "75% Mechanical (83)",
            Self::Layout75MchoseZ75 => "75% Mechanical (80)",
            Self::LayoutTklGmk87 => "TKL Mechanical · Knob & LCD",
        }
    }

    pub fn has_knob(self) -> bool {
        matches!(
            self,
            Self::Layout75
                | Self::Layout75Knob80
                | Self::Layout96AulaF99Pro
                | Self::Layout75AulaS75Pro
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardProtocol {
    /// Newer RongYuan RY5088 MCU (0.01/0.005mm 2-byte LE travel, 8K Hz, `0xE6` feature list).
    /// Used by ALL MonsGeek FUN60 variants & newer Akko MOD007 V3/V5/PC HE.
    Ry5088,
    /// Legacy RongYuan YC3121 MCU (0.1mm 1-byte travel, inverted deadzone, profile×4).
    /// Used by Akko MOD007B HE / MOD007B V3 HE / MOD007S HE / MOD007PC-CX.
    Yc3121,
    /// SinoWealth / Royal Kludge USB-C HID Feature Report (`0x0A` chunked 65B, write-only).
    /// Used by Royal Kludge RK84 Single (`258A:0057`) & RK84 RGB (`00C8`/`00F3`/`010D`/`00F4`).
    RoyalKludge,
    /// AULA F75 / F75 Pro bidirectional HID (Wired `258A:010C` 520B `0x06` + 2.4G `3554:FA09` 20B `0x13`).
    AulaF75,
    /// AULA F87 / F87 Pro bidirectional HID (Wired `258A:010C` 520B `0x06` + 2.4G `3554:FA09` 20B `0x13`).
    AulaF87,
    /// AULA F99 bidirectional HID (Wired `258A:010C` 520B `0x06` + 2.4G `3554:FA09` 20B `0x13`).
    AulaF99,
    /// AULA F99 Pro bidirectional HID (Wired `258A:010C` 520B `0x06` + 2.4G `3554:FA09` 20B `0x13`).
    AulaF99Pro,
    /// AULA F68 bidirectional HID (Wired `258A:019D` 520B `0x06` + 2.4G `258A:0150` 20B `0x13`, custom mode `0x113`).
    AulaF68,
    /// AULA S75 Pro (`aula04` Sonix HID: Wired `0C45:800A` 64B Feature + 2.4G `05AC:024F` 32B Output/Input, custom mode `0x80`).
    AulaS75Pro,
    /// MCHOSE G75 Pro bidirectional HID (RID-6, brightness `0..9`, 250/500/1000 Hz).
    MchoseG75Pro,
    /// MCHOSE Sinowealth RID-6 family (`G75 V2`, `G87`, `G98`, `GX87`, `GX87 V2`, `K87`, `K99`, `K99 V2`, `KX75`, `X75`, `X75 V2`).
    MchoseRid6,
    /// MCHOSE Sinowealth RID-9 family (`G87 V2 (1K)`, `G98 Pro`, `G98 V2`, `UT98`, `Z75`, `Z75S`, custom mode `19`, fixed 1000 Hz).
    MchoseRid9,
    /// Zuoya dual-interface HID: VIA Raw HID (`0xFF60`/`0x61`, v2/v3) + Vendor Config (`0xFF1C`, 48B/64B RMW).
    Zuoya,
}

impl KeyboardProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ry5088 => "RY5088 HE",
            Self::Yc3121 => "YC3121 HE",
            Self::RoyalKludge => "Royal Kludge HID",
            Self::AulaF75 => "AULA F75 HID",
            Self::AulaF87 => "AULA F87 HID",
            Self::AulaF99 => "AULA F99 HID",
            Self::AulaF99Pro => "AULA F99 Pro HID",
            Self::AulaF68 => "AULA F68 HID",
            Self::AulaS75Pro => "AULA S75 Pro HID",
            Self::MchoseG75Pro => "MCHOSE G75 Pro HID",
            Self::MchoseRid6 => "MCHOSE Sinowealth HID",
            Self::MchoseRid9 => "MCHOSE Sinowealth R9 HID",
            Self::Zuoya => "Zuoya VIA HID",
        }
    }

    pub fn is_aula(self) -> bool {
        matches!(
            self,
            Self::AulaF75
                | Self::AulaF87
                | Self::AulaF99
                | Self::AulaF99Pro
                | Self::AulaF68
                | Self::AulaS75Pro
        )
    }

    pub fn is_aula_s75_pro(self) -> bool {
        self == Self::AulaS75Pro
    }

    pub fn is_mchose(self) -> bool {
        matches!(
            self,
            Self::MchoseG75Pro | Self::MchoseRid6 | Self::MchoseRid9
        )
    }

    pub fn is_mchose_rid9(self) -> bool {
        self == Self::MchoseRid9
    }

    pub fn is_sinowealth_bidir(self) -> bool {
        self.is_aula() || self.is_mchose()
    }

    pub fn is_zuoya(self) -> bool {
        self == Self::Zuoya
    }
}

/// Per-key Hall Effect magnetic switch parameters (all travel values in `0.01 mm` units,
/// e.g. `200` = `2.00 mm`, `10` = `0.10 mm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MagneticKeyConfig {
    pub actuation_um10: u16,
    /// Lift distance measured upward from the bottom of the switch. This is
    /// the Akko/RongYuan `MAG_RELEASE` value and is independent from Rapid
    /// Trigger's relative release threshold (`rt_release_um10`).
    pub release_um10: u16,
    pub rapid_trigger: bool,
    pub rt_press_um10: u16,
    pub rt_release_um10: u16,
    pub bottom_deadzone_um10: u16,
    pub top_deadzone_um10: u16,
    /// `0` = Normal, `2` = DKS, `3` = Mod-Tap, `4` = Toggle Hold, `5` = Toggle Tap, `7` = SOCD / Snap Key.
    pub mode: u8,
    /// Partner matrix index (`0..127`) when `mode == 7` (SOCD / Snap Key), or `0xFF` if unpaired.
    pub socd_partner: u8,
    /// DKS deep-press actuation point (`0.01 mm` units, e.g. `320` = `3.20 mm`).
    #[allow(dead_code)]
    pub dks_travel_um10: u16,
    /// DKS 4-action trigger bitmasks (one byte per sub-key slot `0..4`).
    #[allow(dead_code)]
    pub dks_triggers: [u8; 4],
    /// Mod-Tap hold threshold in milliseconds (e.g. `200` ms, step `10` ms).
    #[allow(dead_code)]
    pub mt_time_ms: u16,
}

impl Default for MagneticKeyConfig {
    fn default() -> Self {
        Self {
            actuation_um10: 200,
            release_um10: 200,
            rapid_trigger: false,
            rt_press_um10: 30,
            rt_release_um10: 30,
            bottom_deadzone_um10: 30,
            top_deadzone_um10: 0,
            mode: 0,
            socd_partner: 0xFF,
            dks_travel_um10: 320,
            dks_triggers: [0; 4],
            mt_time_ms: 200,
        }
    }
}

/// Wireless keyboard idle & deep sleep timers in seconds (`0x11`/`0x91` RY5088, `0x12`/`0x92` YC3121).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardSleepConfig {
    pub bt_idle_secs: u16,
    pub rf24_idle_secs: u16,
    pub bt_deep_secs: u16,
    pub rf24_deep_secs: u16,
}

impl Default for KeyboardSleepConfig {
    fn default() -> Self {
        Self {
            bt_idle_secs: 120,
            rf24_idle_secs: 120,
            bt_deep_secs: 28 * 60,
            rf24_deep_secs: 28 * 60,
        }
    }
}

/// Dynamic Keystroke (DKS, `mode = 2`): 4 sub-key actions bound across shallow/deep press & release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DksConfig {
    pub dynamic_travel_um10: u16,
    /// 4 sub-key 4-byte matrix entries written to `son_profile = 0..=3`.
    pub keys: [[u8; 4]; 4],
    /// 4 trigger bitmasks (`MAG_DKS_TRIGGERS = 8`).
    pub triggers: [u8; 4],
}

/// Mod-Tap (MT, `mode = 3`): Hold emits `hold_key` (`son_profile = 0`), Tap emits `tap_key` (`son_profile = 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModTapConfig {
    pub hold_key: [u8; 4],
    pub tap_key: [u8; 4],
    pub hold_ms: u16,
}

/// Single step in an Akko / MonsGeek onboard keyboard macro (`0x0B`/`0x16`/`0x8B`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardMacroEvent {
    Key {
        hid_code: u8,
        is_down: bool,
        delay_ms: u16,
    },
    /// Mouse button code: `240=Left, 241=Right, 242=Middle, 243=Back, 244=Forward`.
    MouseButton {
        code: u8,
        is_down: bool,
        delay_ms: u16,
    },
    MouseMove {
        dx: i8,
        dy: i8,
        delay_ms: u16,
    },
}

/// Onboard keyboard macro slot (`0..16`, encoded into up to 256 bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardMacro {
    pub index: u8,
    pub name: String,
    pub repeat_count: u16,
    pub events: Vec<KeyboardMacroEvent>,
}

impl KeyboardMacro {
    #[allow(dead_code)]
    pub fn empty(index: u8) -> Self {
        Self {
            index,
            name: format!("Macro {}", index + 1),
            repeat_count: 1,
            events: Vec::new(),
        }
    }
}

/// Keyboard RGB backlight configuration (`0x07` SET / `0x87` GET).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyboardRgbState {
    pub mode: u8,
    pub brightness: u8, // 0..=4 (or 0..=5 on RK, 0..=9 on AULA)
    pub speed: u8,      // 0..=4 (4 = fastest; 1..=5 on RK)
    pub color: (u8, u8, u8),
    pub dazzle: bool, // Multi-color / Rainbow (Akko/MonsGeek DAZZLE=7, NORMAL=8)
    pub option: u8,   // Direction / style option (0..=3)
}

impl Default for KeyboardRgbState {
    fn default() -> Self {
        Self {
            mode: 4, // Wave
            brightness: 4,
            speed: 2,
            color: (0x38, 0x98, 0xFF),
            dazzle: true,
            option: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardState {
    pub layout: KeyboardLayoutKind,
    pub proto: KeyboardProtocol,
    pub firmware_device_id: u32,
    #[allow(dead_code)]
    pub is_dongle: bool,
    pub profile_index: u8,
    pub polling_rate_hz: u32,
    pub supported_polling_rates: Vec<u32>,
    /// Minimum adjustment step in `0.01 mm` units (`10` = 0.10mm on YC3121, `1` = 0.01mm on RY5088).
    pub travel_step_um10: u16,
    /// Raw firmware scale units per mm (`10`, `100`, `200`, or `1000`).
    pub travel_scale: u16,
    pub min_travel_um10: u16,
    pub max_travel_um10: u16,
    pub supports_top_deadzone: bool,
    #[allow(dead_code)]
    pub supports_rt_stabilizer: bool,
    /// YC3121 hardware magnetic preset mode (`0x9D`/`0x1D`): `0=Comfort (2.0mm)`, `1=Sensitive (0.5mm)`,
    /// `2=Gaming (0.5mm + RT)`, `3=Custom`. `None` on RY5088 boards.
    pub mag_preset_mode: Option<u8>,
    /// True when the firmware answers per-key `0xE5` Hall Effect queries (RY5088 or YC3121 >= v2.00).
    pub per_key_magnetism_supported: bool,
    pub anti_mistouch: bool,
    pub rt_stabilizer: u8, // 0, 25, 50, 75, 100, 125
    pub wasd_arrow_swap: bool,
    pub win_key_lock: bool,
    pub mac_mode: bool,
    pub rgb: KeyboardRgbState,
    /// Optional side-strip / underglow RGB (`0x08`/`0x88`).
    #[allow(dead_code)]
    pub side_rgb: Option<KeyboardRgbState>,
    /// Wireless 2.4G & Bluetooth idle/deep sleep timers (`0x11`/`0x91`, `0x12`/`0x92`).
    #[allow(dead_code)]
    pub sleep: KeyboardSleepConfig,
    /// Per-matrix-slot Hall Effect config (`len == 128`).
    pub keys: Vec<MagneticKeyConfig>,
    /// Raw 4-byte Layer-0 keymap entries (`len == 128`).
    pub keymap: Vec<[u8; 4]>,
    /// Raw 4-byte Fn-layer keymap entries (`len == 128`).
    #[allow(dead_code)]
    pub fn_keymap: Vec<[u8; 4]>,
    /// 4 sub-profile keymaps (`son_profile 0..=3`, each `len == 128`) used by DKS & Mod-Tap.
    #[allow(dead_code)]
    pub sub_keymaps: [Vec<[u8; 4]>; 4],
    /// Loaded onboard macros (`0..16`).
    #[allow(dead_code)]
    pub macros: Vec<KeyboardMacro>,
    /// True when both wired USB-C and 2.4G dongle are physically plugged in and merged.
    #[allow(dead_code)]
    pub dual_link_merged: bool,
    #[allow(dead_code)]
    pub supports_sleep_time: bool,
    #[allow(dead_code)]
    pub supports_fn_layer: bool,
    #[allow(dead_code)]
    pub supports_advanced_he: bool,
    #[allow(dead_code)]
    pub supports_macros: bool,
    /// True for magnetic Hall Effect boards (Akko/MonsGeek); false for standard mechanical boards (RK84, AULA).
    pub has_hall_effect: bool,
    /// True for full RGB keyboards; false for single-color backlight keyboards (e.g. RK84 `258A:0057`).
    pub supports_rgb_color: bool,
    /// True when firmware accepts keymap remapping; false on RK84 Single (`258A:0057`).
    pub supports_keymap: bool,
    /// True when per-key custom lighting (`mode == 14` on RK84, `mode == 21` on AULA) is supported.
    pub supports_per_key_rgb: bool,
    /// Maximum hardware brightness level (`4` on RongYuan, `5` on Royal Kludge, `9` on AULA).
    pub max_brightness: u8,
    /// Minimum & maximum hardware effect speed (`0..=4` on RongYuan/AULA, `1..=5` on Royal Kludge).
    pub min_speed: u8,
    pub max_speed: u8,
    /// Per-key LED color/on-off table (`len == 128`) indexed by matrix `bIndex`.
    pub per_key_rgb: Vec<(u8, u8, u8)>,
    /// Royal Kludge backlight sleep code (`Some(1..=5)`: 1=5m, 2=10m, 3=20m, 4=30m, 5=Off).
    pub rk_sleep_code: Option<u8>,
    /// True for RK84 Single (`0057`) whose arrow `bIndex` values differ slightly from RK84 RGB (`c8/f3/10d`).
    pub rk_single_matrix: bool,
    /// AULA F75 / F99 Pro rotary knob mode (`Some(0)` = Media Vol/Mute, `Some(1)` = Lighting Bright/Effect).
    pub aula_knob_mode: Option<u8>,
    /// AULA white side light bar mode (`Some(0)` = Off, `Some(1)` = Stream, `Some(2)` = Breathing, `Some(3)` = Static).
    pub aula_side_bar_mode: Option<u8>,
    /// AULA hardware key debounce level (`block[3]`, `Some(0..=4)`, ~1–5 ms).
    pub aula_debounce_level: Option<u8>,
    /// MCHOSE low-latency / speed mode (`Some(true)` = Low-Latency ON, `Some(false)` = Standard).
    pub mchose_low_latency: Option<bool>,
    /// True only on MCHOSE models supporting Rainbow Wheel Mode 6 (`G75 V2` 1K).
    pub supports_mchose_mode6: bool,
}

impl KeyboardState {
    /// Construct a neutral baseline `KeyboardState` whose 128-slot `keymap` and `sub_keymaps[0]`
    /// are seeded from the physical layout rows in `crate::device::layout`.
    ///
    /// Hardware providers (`akko`, `royalkludge`, `aula`) build on this baseline and configure
    /// their protocol-specific capabilities, lighting defaults, and extra slots.
    pub fn blank(
        layout: KeyboardLayoutKind,
        proto: KeyboardProtocol,
        firmware_device_id: u32,
        is_dongle: bool,
        rk_single_matrix: bool,
    ) -> Self {
        let mut kb = Self {
            layout,
            proto,
            firmware_device_id,
            is_dongle,
            profile_index: 0,
            polling_rate_hz: 1000,
            supported_polling_rates: vec![1000],
            travel_step_um10: 10,
            travel_scale: 10,
            min_travel_um10: 10,
            max_travel_um10: 400,
            supports_top_deadzone: false,
            supports_rt_stabilizer: false,
            mag_preset_mode: None,
            per_key_magnetism_supported: false,
            anti_mistouch: false,
            rt_stabilizer: 0,
            wasd_arrow_swap: false,
            win_key_lock: false,
            mac_mode: false,
            rgb: KeyboardRgbState::default(),
            side_rgb: None,
            sleep: KeyboardSleepConfig::default(),
            keys: vec![MagneticKeyConfig::default(); 128],
            keymap: vec![[0u8; 4]; 128],
            fn_keymap: vec![[0u8; 4]; 128],
            sub_keymaps: [
                vec![[0u8; 4]; 128],
                vec![[0u8; 4]; 128],
                vec![[0u8; 4]; 128],
                vec![[0u8; 4]; 128],
            ],
            macros: Vec::new(),
            dual_link_merged: false,
            supports_sleep_time: false,
            supports_fn_layer: false,
            supports_advanced_he: false,
            supports_macros: false,
            has_hall_effect: false,
            supports_rgb_color: true,
            supports_keymap: true,
            supports_per_key_rgb: false,
            max_brightness: 4,
            min_speed: 0,
            max_speed: 4,
            per_key_rgb: vec![(0, 0, 0); 128],
            rk_sleep_code: None,
            rk_single_matrix,
            aula_knob_mode: None,
            aula_side_bar_mode: None,
            aula_debounce_level: None,
            mchose_low_latency: None,
            supports_mchose_mode6: false,
        };
        let keymap = default_keymap_for_rows(super::layout::layout_rows(&kb));
        kb.sub_keymaps[0] = keymap.clone();
        kb.keymap = keymap;
        kb
    }

    /// Per-key custom RGB hardware mode ID, if supported by this keyboard protocol.
    pub fn per_key_rgb_mode(&self) -> Option<u8> {
        match self.proto {
            KeyboardProtocol::RoyalKludge => Some(14),
            KeyboardProtocol::AulaF68 | KeyboardProtocol::MchoseRid9 => Some(19),
            KeyboardProtocol::AulaS75Pro => Some(0x80),
            p if p.is_sinowealth_bidir() => Some(21),
            _ => None,
        }
    }

    /// Solid / static backlight hardware mode ID for this keyboard protocol.
    pub fn static_rgb_mode(&self) -> u8 {
        match self.proto {
            KeyboardProtocol::RoyalKludge => 17,
            KeyboardProtocol::Zuoya => 6,
            _ => 1,
        }
    }

    /// True when the keyboard supports per-key custom RGB and is currently in that mode.
    pub fn is_per_key_rgb_active(&self) -> bool {
        self.supports_per_key_rgb && self.per_key_rgb_mode() == Some(self.rgb.mode)
    }

    /// True when hardware multi-profile switching (P1..P4) is supported.
    pub fn supports_profiles(&self) -> bool {
        matches!(
            self.proto,
            KeyboardProtocol::Ry5088 | KeyboardProtocol::Yc3121
        )
    }

    /// Representative global actuation point (from `W` key slot 14, falling back to first active key).
    pub fn primary_key(&self) -> MagneticKeyConfig {
        self.keys
            .get(14)
            .copied()
            .or_else(|| self.keys.first().copied())
            .unwrap_or_default()
    }

    /// True if `A` (slot 9) and `D` (slot 21) are paired in SOCD / Snap Key mode (`mode == 7`).
    pub fn is_ad_socd_enabled(&self) -> bool {
        let a = self.keys.get(9).copied().unwrap_or_default();
        let d = self.keys.get(21).copied().unwrap_or_default();
        a.mode == 7 && a.socd_partner == 21 && d.mode == 7 && d.socd_partner == 9
    }

    /// Count how many active keys have Rapid Trigger enabled.
    pub fn rapid_trigger_key_count(&self) -> usize {
        self.keys
            .iter()
            .enumerate()
            .filter(|&(i, k)| {
                self.keymap.get(i).is_some_and(|e| *e != [0, 0, 0, 0]) && k.rapid_trigger
            })
            .count()
    }

    /// Return matrix slots whose existing SOCD pairing would be orphaned when `slots` are
    /// cleared or reassigned to a new advanced key mode.
    pub fn stale_socd_partners(&self, slots: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for &slot in slots {
            let Some(k) = self.keys.get(slot) else {
                continue;
            };
            if k.mode == 7 && k.socd_partner < 128 {
                let p = k.socd_partner as usize;
                if p != slot && !slots.contains(&p) && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        out
    }
}

/// Free-function helper delegating to [`KeyboardState::stale_socd_partners`].
pub fn stale_socd_partners(kb: &KeyboardState, slots: &[usize]) -> Vec<usize> {
    kb.stale_socd_partners(slots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::layout::default_slot_entry;

    #[test]
    fn stale_socd_partners_detects_orphaned_keys() {
        let mut kb = KeyboardState::blank(
            KeyboardLayoutKind::Layout75,
            KeyboardProtocol::Yc3121,
            1637,
            false,
            false,
        );
        // Factory default binding for key A (matrix index 9) on Akko 75% HE
        assert_eq!(default_slot_entry(&kb, 9), [0, 0, 4, 0]);
        kb.keys[9].mode = 7;
        kb.keys[9].socd_partner = 21;
        kb.keys[21].mode = 7;
        kb.keys[21].socd_partner = 9;
        kb.keys[15].mode = 7;
        kb.keys[15].socd_partner = 27;
        kb.keys[27].mode = 7;
        kb.keys[27].socd_partner = 15;

        // Re-pairing A(9) with S(15) leaves D(21) and F(27) orphaned.
        assert_eq!(kb.stale_socd_partners(&[9, 15]), vec![21, 27]);
        assert_eq!(stale_socd_partners(&kb, &[9, 15]), vec![21, 27]);
        // Clearing A(9) alone leaves D(21) orphaned.
        assert_eq!(kb.stale_socd_partners(&[9]), vec![21]);
        // Operating on the existing pair A(9)+D(21) leaves no stale partners.
        assert!(kb.stale_socd_partners(&[9, 21]).is_empty());
    }
}
