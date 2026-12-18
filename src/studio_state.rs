//! State types for the unified Adaptive Pro-App Studio UI.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{Bounds, Pixels, ScrollHandle};

use crate::device::{DeviceState, MagneticKeyConfig};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTool {
    Dpi,
    Perf,
    Map,
    Test,
    Key,
    Extra,
    Light,
}

impl StudioTool {
    pub fn default_for(dev: &DeviceState) -> Self {
        if let Some(kb) = &dev.keyboard {
            if kb.has_hall_effect {
                Self::Key
            } else {
                Self::Light
            }
        } else {
            Self::Dpi
        }
    }

    pub fn valid_for(self, dev: &DeviceState) -> bool {
        if let Some(kb) = &dev.keyboard {
            if kb.has_hall_effect {
                matches!(
                    self,
                    Self::Key | Self::Extra | Self::Map | Self::Light | Self::Perf
                )
            } else if kb.supports_keymap {
                matches!(self, Self::Light | Self::Map)
            } else {
                matches!(self, Self::Light)
            }
        } else {
            matches!(self, Self::Dpi | Self::Perf | Self::Map | Self::Test)
        }
    }

    pub fn tools_for(dev: &DeviceState) -> &'static [Self] {
        if let Some(kb) = &dev.keyboard {
            if kb.has_hall_effect {
                &[Self::Key, Self::Extra, Self::Map, Self::Light, Self::Perf]
            } else if kb.supports_keymap {
                &[Self::Light, Self::Map]
            } else {
                &[Self::Light]
            }
        } else {
            &[Self::Dpi, Self::Perf, Self::Map, Self::Test]
        }
    }

    pub fn icon(self, is_mouse: bool) -> &'static str {
        match self {
            Self::Dpi => "icons/dpi.svg",
            Self::Perf => "icons/perf.svg",
            Self::Map if is_mouse => "icons/mouse-click.svg",
            Self::Map => "icons/keymap.svg",
            Self::Test => "icons/test.svg",
            Self::Key => "icons/actuation.svg",
            Self::Extra => "icons/extra.svg",
            Self::Light => "icons/backlight.svg",
        }
    }

    pub fn label(self, is_mouse: bool, lang: &str) -> &'static str {
        let en = lang.eq_ignore_ascii_case("en");
        match self {
            Self::Dpi => {
                if en {
                    "Sensitivity"
                } else {
                    "Độ nhạy"
                }
            }
            Self::Perf => {
                if en {
                    "Performance"
                } else {
                    "Hiệu suất"
                }
            }
            Self::Map if is_mouse => {
                if en {
                    "Buttons"
                } else {
                    "Gán nút"
                }
            }
            Self::Map => {
                if en {
                    "Keymap"
                } else {
                    "Gán phím"
                }
            }
            Self::Test => {
                if en {
                    "Test"
                } else {
                    "Kiểm tra"
                }
            }
            Self::Key => {
                if en {
                    "Actuation"
                } else {
                    "Phím từ"
                }
            }
            Self::Extra => {
                if en {
                    "Advanced"
                } else {
                    "Nâng cao"
                }
            }
            Self::Light => {
                if en {
                    "Lighting"
                } else {
                    "Đèn nền"
                }
            }
        }
    }

    pub fn heading(self, is_mouse: bool, lang: &str) -> &'static str {
        let en = lang.eq_ignore_ascii_case("en");
        match self {
            Self::Dpi => {
                if en {
                    "DPI sensitivity"
                } else {
                    "Độ nhạy DPI"
                }
            }
            _ => self.label(is_mouse, lang),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpTopic {
    Act,
    Rt,
    Socd,
    Dead,
    Preset,
    Layer,
    Dpi,
    Hz,
    Lod,
    Debounce,
    Motion,
    Ripple,
    Snap,
    Range,
    Dks,
    ModTap,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerTarget {
    DksStep(usize),
    ModTapTap,
    ModTapHold,
}

#[derive(Clone, Debug)]
pub struct ActionPickerState {
    pub source_slot: u8,
    pub source_label: String,
    pub target: PickerTarget,
    pub step_label: String,
    pub current: [u8; 4],
    pub group: usize,
    pub query: String,
    pub capture: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    Calibrate(String),
    FactoryReset(String),
    ResetMouseButtons(String),
}

#[derive(Clone, Debug)]
pub enum StudioDialog {
    None,
    Settings {
        tab: usize,
    },
    Info,
    /// Header help menu with links to the onboarding tour and contextual help.
    HelpMenu,
    DisabledKeys,
    Explainer(HelpTopic),
    Walkthrough {
        step: usize,
    },
    ActionPicker(ActionPickerState),
    Confirm {
        title: String,
        body: String,
        confirm_label: String,
        danger: bool,
        action: ConfirmAction,
    },
}

/// Interactive cross-section switch simulator state (`Thử nhấn [Key]` + drag / `Nhấn thử`).
pub struct SwitchLabState {
    pub depth_mm: f32,
    pub active: bool,
    pub triggered: bool,
    pub extreme: f32,
    pub prev_depth: f32,
    pub done_hint: bool,
    pub drag_origin: Option<(f32, f32)>,
    pub sim_started: Option<Instant>,
    pub bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

impl Default for SwitchLabState {
    fn default() -> Self {
        Self {
            depth_mm: 0.0,
            active: false,
            triggered: false,
            extreme: 0.0,
            prev_depth: 0.0,
            done_hint: false,
            drag_origin: None,
            sim_started: None,
            bounds: Rc::new(RefCell::new(None)),
        }
    }
}

impl SwitchLabState {
    pub fn reset(&mut self) {
        self.depth_mm = 0.0;
        self.active = false;
        self.triggered = false;
        self.extreme = 0.0;
        self.prev_depth = 0.0;
        self.done_hint = false;
        self.drag_origin = None;
        self.sim_started = None;
    }

    /// Advance the Rapid Trigger / Actuation state machine to `depth_mm` (`0.0..=4.0`).
    pub fn move_to(&mut self, raw_depth: f32, k: MagneticKeyConfig, done: bool) {
        let x = (raw_depth.clamp(0.0, 4.0) * 100.0).round() / 100.0;
        let act = (k.actuation_um10 as f32 / 100.0).clamp(0.1, 4.0);
        let top = (k.top_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let bot = (k.bottom_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let rt_up = (k.rt_release_um10 as f32 / 100.0).clamp(0.01, 4.0);
        let rt_down = (k.rt_press_um10 as f32 / 100.0).clamp(0.01, 4.0);

        let t = if x <= top {
            0.0
        } else if x >= 4.0 - bot {
            4.0
        } else {
            x
        };

        if !k.rapid_trigger {
            self.active = t >= act;
            self.triggered = self.active;
            self.extreme = t;
        } else if t <= 0.0001 {
            self.active = false;
            self.triggered = false;
            self.extreme = 0.0;
        } else if !self.triggered {
            if t >= act {
                self.active = true;
                self.triggered = true;
                self.extreme = t;
            }
        } else if self.active {
            self.extreme = self.extreme.max(t);
            if self.extreme - t >= rt_up - 0.0001 {
                self.active = false;
                self.extreme = t;
            }
        } else {
            self.extreme = self.extreme.min(t);
            if t - self.extreme >= rt_down - 0.0001 {
                self.active = true;
                self.extreme = t;
            }
        }

        self.prev_depth = self.depth_mm;
        self.depth_mm = x;
        self.done_hint = done;
    }

    pub fn tick_simulation(&mut self, k: MagneticKeyConfig) -> bool {
        let Some(started) = self.sim_started else {
            return false;
        };
        let elapsed_ms = started.elapsed().as_millis() as f32;
        let bot = (k.bottom_deadzone_um10 as f32 / 100.0).clamp(0.0, 1.0);
        let rt_up = (k.rt_release_um10 as f32 / 100.0).clamp(0.05, 3.0);
        let release_depth = (4.0 - rt_up - 0.08).min(4.0 - bot - 0.05).max(0.0);

        let frames: &[(f32, f32)] = if k.rapid_trigger {
            &[
                (0.0, 0.0),
                (850.0, 4.0),
                (1250.0, 4.0),
                (1720.0, release_depth),
                (2300.0, release_depth),
                (2750.0, 4.0),
                (3100.0, 4.0),
                (3900.0, 0.0),
            ]
        } else {
            &[(0.0, 0.0), (1100.0, 4.0), (1750.0, 4.0), (2850.0, 0.0)]
        };

        if let Some(idx) = frames.iter().position(|(t, _)| *t > elapsed_ms) {
            if idx == 0 {
                self.move_to(0.0, k, false);
            } else {
                let (t0, d0) = frames[idx - 1];
                let (t1, d1) = frames[idx];
                let frac = ((elapsed_ms - t0) / (t1 - t0).max(1.0)).clamp(0.0, 1.0);
                self.move_to(d0 + (d1 - d0) * frac, k, false);
            }
            true
        } else {
            self.sim_started = None;
            self.move_to(0.0, k, true);
            false
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TourTarget {
    Connect,
    Devices,
    Preview,
    Tools,
    Inspector,
    Dpi,
    Actuation,
    RapidTrigger,
    Lab,
    SavedKeys,
    Help,
}

pub struct StudioUiState {
    pub device_refresh: Option<Instant>,
    pub rescan: Option<Instant>,
    pub locale_refresh: Option<Instant>,
    pub appearance: crate::studio_theme::Appearance,
    pub tour_target: Option<TourTarget>,
    pub tour_bounds: Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    pub tour_scroll: Option<gpui::Point<Pixels>>,
    pub tool: StudioTool,
    pub tool_synced_device: Option<String>,
    pub dialog: StudioDialog,
    pub saved_kb_group: Option<Vec<u8>>,
    pub changing_adv_kind: bool,
    pub switch_lab: SwitchLabState,
    pub inspector_scroll: ScrollHandle,
    pub rail_scroll: ScrollHandle,
    pub dialog_scroll: ScrollHandle,
    pub toast: Option<(String, Instant)>,
    pub color_picker_stage: Option<usize>,
    pub kb_pulse_key: Option<(u8, Instant)>,
    pub kb_preset_idx: Option<usize>,
    /// Active slider bounds for DPI log slider in the new Studio UI.
    pub v2_dpi_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub v2_dpi_dragging: bool,
    pub slider_moved: bool,
    pub mouse_view_preset: Option<usize>,
    pub kb_he_slider_dragging: Option<crate::keyboard_studio::KbSlider>,
}

impl Default for StudioUiState {
    fn default() -> Self {
        Self {
            device_refresh: None,
            rescan: None,
            locale_refresh: None,
            appearance: Default::default(),
            tour_target: None,
            tour_bounds: Rc::default(),
            tour_scroll: None,
            tool: StudioTool::Dpi,
            tool_synced_device: None,
            dialog: StudioDialog::None,
            saved_kb_group: None,
            changing_adv_kind: false,
            switch_lab: SwitchLabState::default(),
            inspector_scroll: ScrollHandle::new(),
            rail_scroll: ScrollHandle::new(),
            dialog_scroll: ScrollHandle::new(),
            toast: None,
            color_picker_stage: None,
            kb_pulse_key: None,
            kb_preset_idx: None,
            v2_dpi_bounds: Rc::new(RefCell::new(None)),
            v2_dpi_dragging: false,
            slider_moved: false,
            mouse_view_preset: Some(0),
            kb_he_slider_dragging: None,
        }
    }
}

impl StudioUiState {
    /// Measure only the active target. The overlay reads it later in the same prepaint pass.
    pub fn marker(&self, target: TourTarget) -> Option<gpui::AnyElement> {
        use gpui::prelude::*;
        if self.tour_target != Some(target) {
            return None;
        }
        let bounds = self.tour_bounds.clone();
        Some(
            gpui::canvas(move |rect, _, _| bounds.set(Some(rect)), |_, _, _, _| {})
                .absolute()
                .inset_0()
                .into_any_element(),
        )
    }
}
