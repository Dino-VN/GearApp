//! State types for the unified Adaptive Pro-App Studio UI.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gpui::{AnyElement, Bounds, Pixels, Point, ScrollHandle, prelude::*};

use crate::device::{DeviceState, KeyboardProtocol};
use crate::switch_lab::SwitchLab;

use super::kit::Appearance;

/// Every draggable slider in the keyboard studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KbSlider {
    Actuation = 0,
    RtPress = 1,
    RtRelease = 2,
    DzBottom = 3,
    DzTop = 4,
    Brightness = 5,
    Speed = 6,
    SideBrightness = 7,
    DksTravel = 8,
    MtTime = 9,
    Release = 10,
}

/// Painted track bounds per [`KbSlider`] (captured during prepaint).
pub type KbSliderBounds = Rc<RefCell<[Option<Bounds<Pixels>>; KbSlider::Release as usize + 1]>>;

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
            } else if matches!(
                kb.proto,
                KeyboardProtocol::AulaF75
                    | KeyboardProtocol::AulaF99
                    | KeyboardProtocol::MchoseG75Pro
            ) {
                matches!(self, Self::Light | Self::Map | Self::Perf)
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
            } else if matches!(
                kb.proto,
                KeyboardProtocol::AulaF75
                    | KeyboardProtocol::AulaF99
                    | KeyboardProtocol::MchoseG75Pro
            ) {
                &[Self::Light, Self::Map, Self::Perf]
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
    ToggleOutput,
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
    pub appearance: Appearance,
    pub tour_target: Option<TourTarget>,
    pub tour_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub tour_scroll: Option<Point<Pixels>>,
    pub tool: StudioTool,
    pub tool_synced_device: Option<String>,
    pub dialog: StudioDialog,
    pub saved_kb_group: Option<Vec<u8>>,
    pub changing_adv_kind: bool,
    pub switch_lab: SwitchLab,
    pub inspector_scroll: ScrollHandle,
    pub rail_scroll: ScrollHandle,
    pub dialog_scroll: ScrollHandle,
    pub toast: Option<(String, Instant)>,
    pub rgb_timer_pending: bool,
    pub color_picker_stage: Option<usize>,
    pub kb_pulse_key: Option<(u8, Instant)>,
    pub kb_preset_idx: Option<usize>,
    /// Active slider bounds for DPI log slider in the Studio UI.
    pub v2_dpi_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub v2_dpi_dragging: bool,
    pub slider_moved: bool,
    pub mouse_view_preset: Option<usize>,
    pub kb_he_slider_dragging: Option<KbSlider>,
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
            switch_lab: SwitchLab::default(),
            inspector_scroll: ScrollHandle::new(),
            rail_scroll: ScrollHandle::new(),
            dialog_scroll: ScrollHandle::new(),
            toast: None,
            rgb_timer_pending: false,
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
    pub fn marker(&self, target: TourTarget) -> Option<AnyElement> {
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
