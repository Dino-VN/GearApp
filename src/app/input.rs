//! Input helpers: localized mouse button labels, GPUI keystroke -> USB HID keycode
//! translation, and switch chatter tester state.

use std::time::{Duration, Instant};

use crate::device::{ButtonBinding, ButtonSlot};
use crate::i18n;

pub fn button_slot_label_for(slot: ButtonSlot, is_logitech: bool, lang: &str) -> String {
    let vi = lang == "vi";
    if is_logitech {
        return match slot {
            ButtonSlot::Left => if vi {
                "Chuột trái (G1)"
            } else {
                "Left Click (G1)"
            }
            .into(),
            ButtonSlot::Right => if vi {
                "Chuột phải (G2)"
            } else {
                "Right Click (G2)"
            }
            .into(),
            ButtonSlot::Middle => if vi {
                "Nhấn con lăn (G3)"
            } else {
                "Middle Click (G3)"
            }
            .into(),
            ButtonSlot::Back => if vi {
                "Nút hông lùi (G4)"
            } else {
                "Back (G4)"
            }
            .into(),
            ButtonSlot::Forward => if vi {
                "Nút hông tiến (G5)"
            } else {
                "Forward (G5)"
            }
            .into(),
            ButtonSlot::Dpi => if vi {
                "Sniper / DPI Shift (G6)"
            } else {
                "Sniper / DPI Shift (G6)"
            }
            .into(),
            ButtonSlot::DpiDown => if vi {
                "Giảm DPI (G7)"
            } else {
                "DPI Down (G7)"
            }
            .into(),
            ButtonSlot::DpiUp => if vi { "Tăng DPI (G8)" } else { "DPI Up (G8)" }.into(),
            ButtonSlot::Profile => if vi {
                "Đổi hồ sơ (G9)"
            } else {
                "Profile Cycle (G9)"
            }
            .into(),
            ButtonSlot::ScrollLeft => if vi {
                "Gạt con lăn trái"
            } else {
                "Wheel Tilt Left"
            }
            .into(),
            ButtonSlot::ScrollRight => if vi {
                "Gạt con lăn phải"
            } else {
                "Wheel Tilt Right"
            }
            .into(),
        };
    }
    match slot {
        ButtonSlot::Left => i18n::tr(lang, "buttons.slot_left"),
        ButtonSlot::Right => i18n::tr(lang, "buttons.slot_right"),
        ButtonSlot::Middle => i18n::tr(lang, "buttons.slot_middle"),
        ButtonSlot::Back => i18n::tr(lang, "buttons.slot_back"),
        ButtonSlot::Forward => i18n::tr(lang, "buttons.slot_forward"),
        ButtonSlot::Dpi => i18n::tr(lang, "buttons.slot_dpi"),
        ButtonSlot::DpiDown => if vi { "Giảm DPI" } else { "DPI Down" }.into(),
        ButtonSlot::DpiUp => if vi { "Tăng DPI" } else { "DPI Up" }.into(),
        ButtonSlot::Profile => if vi {
            "Đổi hồ sơ"
        } else {
            "Profile Cycle"
        }
        .into(),
        ButtonSlot::ScrollLeft => if vi {
            "Gạt con lăn trái"
        } else {
            "Wheel Tilt Left"
        }
        .into(),
        ButtonSlot::ScrollRight => if vi {
            "Gạt con lăn phải"
        } else {
            "Wheel Tilt Right"
        }
        .into(),
    }
}

pub fn hid_keycode_name(code: u8) -> String {
    match code {
        0x04..=0x1D => ((b'A' + (code - 0x04)) as char).to_string(),
        0x1E..=0x26 => ((b'1' + (code - 0x1E)) as char).to_string(),
        0x27 => "0".into(),
        0x28 => "Enter".into(),
        0x29 => "Esc".into(),
        0x2A => "Backspace".into(),
        0x2B => "Tab".into(),
        0x2C => "Space".into(),
        0x2D => "-".into(),
        0x2E => "=".into(),
        0x2F => "[".into(),
        0x30 => "]".into(),
        0x31 => "\\".into(),
        0x33 => ";".into(),
        0x34 => "'".into(),
        0x35 => "`".into(),
        0x36 => ",".into(),
        0x37 => ".".into(),
        0x38 => "/".into(),
        0x3A..=0x45 => format!("F{}", code - 0x3A + 1),
        0x49 => "Insert".into(),
        0x4A => "Home".into(),
        0x4B => "PageUp".into(),
        0x4C => "Delete".into(),
        0x4D => "End".into(),
        0x4E => "PageDown".into(),
        0x4F => "→".into(),
        0x50 => "←".into(),
        0x51 => "↓".into(),
        0x52 => "↑".into(),
        other => format!("Key 0x{other:02X}"),
    }
}

pub fn keystroke_to_hid_binding(ks: &gpui::Keystroke) -> Option<ButtonBinding> {
    let mut modifiers = 0u8;
    if ks.modifiers.control {
        modifiers |= 0x01;
    }
    if ks.modifiers.shift {
        modifiers |= 0x02;
    }
    if ks.modifiers.alt {
        modifiers |= 0x04;
    }
    if ks.modifiers.platform {
        modifiers |= 0x08;
    }
    let key = ks.key.to_ascii_lowercase();
    let keycode = match key.as_str() {
        "a" => 0x04,
        "b" => 0x05,
        "c" => 0x06,
        "d" => 0x07,
        "e" => 0x08,
        "f" => 0x09,
        "g" => 0x0A,
        "h" => 0x0B,
        "i" => 0x0C,
        "j" => 0x0D,
        "k" => 0x0E,
        "l" => 0x0F,
        "m" => 0x10,
        "n" => 0x11,
        "o" => 0x12,
        "p" => 0x13,
        "q" => 0x14,
        "r" => 0x15,
        "s" => 0x16,
        "t" => 0x17,
        "u" => 0x18,
        "v" => 0x19,
        "w" => 0x1A,
        "x" => 0x1B,
        "y" => 0x1C,
        "z" => 0x1D,
        "1" => 0x1E,
        "2" => 0x1F,
        "3" => 0x20,
        "4" => 0x21,
        "5" => 0x22,
        "6" => 0x23,
        "7" => 0x24,
        "8" => 0x25,
        "9" => 0x26,
        "0" => 0x27,
        "enter" | "numpadenter" => 0x28,
        "escape" => 0x29,
        "backspace" => 0x2A,
        "tab" => 0x2B,
        "space" => 0x2C,
        "-" => 0x2D,
        "=" => 0x2E,
        "[" => 0x2F,
        "]" => 0x30,
        "\\" => 0x31,
        ";" => 0x33,
        "'" => 0x34,
        "`" => 0x35,
        "," => 0x36,
        "." => 0x37,
        "/" => 0x38,
        "f1" => 0x3A,
        "f2" => 0x3B,
        "f3" => 0x3C,
        "f4" => 0x3D,
        "f5" => 0x3E,
        "f6" => 0x3F,
        "f7" => 0x40,
        "f8" => 0x41,
        "f9" => 0x42,
        "f10" => 0x43,
        "f11" => 0x44,
        "f12" => 0x45,
        "insert" => 0x49,
        "home" => 0x4A,
        "pageup" => 0x4B,
        "delete" => 0x4C,
        "end" => 0x4D,
        "pagedown" => 0x4E,
        "right" => 0x4F,
        "left" => 0x50,
        "down" => 0x51,
        "up" => 0x52,
        _ => return None,
    };
    Some(ButtonBinding::KeyCombo { modifiers, keycode })
}

pub fn hid_code_from_keystroke(ks: &gpui::Keystroke) -> Option<u8> {
    match keystroke_to_hid_binding(ks) {
        Some(ButtonBinding::KeyCombo { keycode, .. }) => Some(keycode),
        _ => match ks.key.to_ascii_lowercase().as_str() {
            "control" | "ctrl" => Some(0xE0),
            "shift" => Some(0xE1),
            "alt" | "option" => Some(0xE2),
            "meta" | "cmd" | "command" | "win" | "super" => Some(0xE3),
            _ => None,
        },
    }
}

pub fn button_binding_label(binding: ButtonBinding, lang: &str) -> String {
    match binding {
        ButtonBinding::LeftClick => i18n::tr(lang, "buttons.bind_left"),
        ButtonBinding::RightClick => i18n::tr(lang, "buttons.bind_right"),
        ButtonBinding::MiddleClick => i18n::tr(lang, "buttons.bind_middle"),
        ButtonBinding::SideBack => i18n::tr(lang, "buttons.bind_back"),
        ButtonBinding::SideForward => i18n::tr(lang, "buttons.bind_forward"),
        ButtonBinding::DoubleClick => i18n::tr(lang, "buttons.bind_double_click"),
        ButtonBinding::ScrollUp => i18n::tr(lang, "buttons.bind_scroll_up"),
        ButtonBinding::ScrollDown => i18n::tr(lang, "buttons.bind_scroll_down"),
        ButtonBinding::ScrollLeft => if lang == "vi" {
            "Cuộn ngang trái"
        } else {
            "Scroll Left"
        }
        .into(),
        ButtonBinding::ScrollRight => if lang == "vi" {
            "Cuộn ngang phải"
        } else {
            "Scroll Right"
        }
        .into(),
        ButtonBinding::DpiCycle => i18n::tr(lang, "buttons.bind_dpi_cycle"),
        ButtonBinding::DpiUp => i18n::tr(lang, "buttons.bind_dpi_up"),
        ButtonBinding::DpiDown => i18n::tr(lang, "buttons.bind_dpi_down"),
        ButtonBinding::DpiShift => if lang == "vi" {
            "Giữ DPI Shift (Sniper)"
        } else {
            "DPI Shift (Sniper)"
        }
        .into(),
        ButtonBinding::GShift => "G-Shift".into(),
        ButtonBinding::PollingRateCycle => i18n::tr(lang, "buttons.bind_polling_cycle"),
        ButtonBinding::ProfileCycle => i18n::tr(lang, "buttons.bind_profile_cycle"),
        ButtonBinding::PlayPause => i18n::tr(lang, "buttons.bind_play_pause"),
        ButtonBinding::NextTrack => i18n::tr(lang, "buttons.bind_next_track"),
        ButtonBinding::PrevTrack => i18n::tr(lang, "buttons.bind_prev_track"),
        ButtonBinding::VolumeUp => i18n::tr(lang, "buttons.bind_vol_up"),
        ButtonBinding::VolumeDown => i18n::tr(lang, "buttons.bind_vol_down"),
        ButtonBinding::Mute => i18n::tr(lang, "buttons.bind_mute"),
        ButtonBinding::Disabled => i18n::tr(lang, "buttons.bind_disabled"),
        ButtonBinding::KeyCombo { modifiers, keycode } => {
            let mut parts: Vec<String> = Vec::new();
            if (modifiers & 0x11) != 0 {
                parts.push("Ctrl".into());
            }
            if (modifiers & 0x22) != 0 {
                parts.push("Shift".into());
            }
            if (modifiers & 0x44) != 0 {
                parts.push("Alt".into());
            }
            if (modifiers & 0x88) != 0 {
                parts.push(
                    if cfg!(target_os = "macos") {
                        "Cmd"
                    } else {
                        "Win"
                    }
                    .into(),
                );
            }
            if keycode != 0 {
                parts.push(hid_keycode_name(keycode));
            }
            if parts.is_empty() {
                i18n::tr(lang, "buttons.bind_disabled")
            } else {
                parts.join(" + ")
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TestButton {
    Left = 0,
    Right = 1,
    Middle = 2,
    Back = 3,
    Forward = 4,
}

impl TestButton {
    pub const ALL: [Self; 5] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Back,
        Self::Forward,
    ];

    pub fn label(self, lang: &str) -> String {
        match self {
            Self::Left => i18n::tr(lang, "buttons.left"),
            Self::Right => i18n::tr(lang, "buttons.right"),
            Self::Middle => i18n::tr(lang, "buttons.middle"),
            Self::Back => i18n::tr(lang, "buttons.back"),
            Self::Forward => i18n::tr(lang, "buttons.forward"),
        }
    }
}

#[derive(Default)]
pub struct ButtonTesterState {
    pub(crate) pressed: [bool; 5],
    pub(crate) counts: [u32; 5],
    pub(crate) last_down: [Option<Instant>; 5],
    pub(crate) min_interval_ms: [Option<u32>; 5],
    pub(crate) chatter_hits: [u32; 5],
    pub(crate) scroll_up: u32,
    pub(crate) scroll_down: u32,
    pub(crate) last_scroll: Option<(i8, Instant)>,
    pub(crate) hovered: Option<TestButton>,
}

impl ButtonTesterState {
    pub fn on_down(&mut self, btn: TestButton) {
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

    pub fn on_up(&mut self, btn: TestButton) {
        self.pressed[btn as usize] = false;
    }

    pub fn on_scroll(&mut self, dy: f32) {
        if dy > 0.0 {
            self.scroll_up = self.scroll_up.saturating_add(1);
            self.last_scroll = Some((1, Instant::now()));
        } else if dy < 0.0 {
            self.scroll_down = self.scroll_down.saturating_add(1);
            self.last_scroll = Some((-1, Instant::now()));
        }
    }

    pub fn reset(&mut self) {
        let hovered = self.hovered;
        *self = Self::default();
        self.hovered = hovered;
    }

    pub fn recent_scroll_dir(&self) -> i8 {
        self.last_scroll
            .filter(|(_, at)| at.elapsed() < Duration::from_millis(320))
            .map(|(d, _)| d)
            .unwrap_or(0)
    }
}
