//! Root GPUI view entity ([`GearAppView`]), keyboard/titlebar/switch-lab event
//! dispatch, 3D mouse orbit viewport, and main window management.

use std::cell::RefCell;
use std::rc::Rc;
#[cfg(any(target_os = "macos", feature = "visual-snap"))]
use std::time::Duration;
use std::time::Instant;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton,
    Pixels, Point, Render, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};

use crate::device::layout::slot_for_hid;
use crate::device::{ButtonBinding, ButtonSlot, DeviceCommand, MagneticKeyConfig};
use crate::mouse_visuals::THREE_QUARTER;
use crate::switch_lab;
use crate::ui::kit::{NumberRollTracker, TextRollMap, palette};
use crate::ui::mouse::stage::CachedRender3D;
use crate::ui::state::{KbSliderBounds, StudioDialog, StudioTool, StudioUiState};

use super::core::{CoreGlobal, GearCore};
use super::input::{ButtonTesterState, hid_code_from_keystroke, keystroke_to_hid_binding};
use super::snapshot::{Snapshot, display_name};
use super::{CloseWindow, ExitFullScreen, MinimizeWindow, OpenSettings, ToggleFullScreen};

pub struct GearAppView {
    pub(crate) core: Entity<GearCore>,
    pub(crate) focus_handle: FocusHandle,
    #[cfg(target_os = "macos")]
    last_titlebar_click: Option<(Instant, Point<Pixels>)>,
    pub(crate) dpi_edit_text: Option<String>,
    pub(crate) dpi_edit_fresh: bool,
    pub(crate) dpi_roll: NumberRollTracker,
    pub(crate) btn_test: ButtonTesterState,
    pub(crate) selected_button_slot: ButtonSlot,
    pub(crate) remap_category: usize,
    pub(crate) recording_key_slot: Option<ButtonSlot>,
    pub(crate) pending_left_click_warn: Option<(String, ButtonSlot, ButtonBinding)>,
    pub(crate) orbit_yaw: f32,
    pub(crate) orbit_pitch: f32,
    pub(crate) orbit_dragging: Option<(Point<Pixels>, f32, f32)>,
    pub(crate) orbit_drag_moved: bool,
    pub(crate) orbit_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(crate) cached_3d: RefCell<Option<CachedRender3D>>,
    pub(crate) kb_selection: Vec<u8>,
    pub(crate) kb_remap_slot: u8,
    pub(crate) kb_remap_category: usize,
    pub(crate) kb_rt_linked: bool,
    pub(crate) kb_slider_bounds: KbSliderBounds,
    pub(crate) kb_layer: u8,
    pub(crate) kb_combo_mods: u8,
    /// Odometer history of keyboard slider value pills.
    pub(crate) kb_rolls: TextRollMap,
    /// Unified Adaptive Pro-App Studio V2 UI state.
    pub(crate) studio: StudioUiState,
    pub(crate) started: Instant,
}

impl GearAppView {
    pub fn new(core: Entity<GearCore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        #[allow(unused_mut)]
        let mut view = Self {
            core,
            focus_handle,
            #[cfg(target_os = "macos")]
            last_titlebar_click: None,
            dpi_edit_text: None,
            dpi_edit_fresh: false,
            dpi_roll: NumberRollTracker::default(),
            btn_test: ButtonTesterState::default(),
            selected_button_slot: ButtonSlot::Left,
            remap_category: 0,
            recording_key_slot: None,
            pending_left_click_warn: None,
            orbit_yaw: THREE_QUARTER.0,
            orbit_pitch: THREE_QUARTER.1,
            orbit_dragging: None,
            orbit_drag_moved: false,
            orbit_bounds: Rc::new(RefCell::new(None)),
            cached_3d: RefCell::new(None),
            kb_selection: Vec::new(),
            kb_remap_slot: 14,
            kb_remap_category: 0,
            kb_rt_linked: true,
            kb_slider_bounds: KbSliderBounds::default(),
            kb_layer: 0,
            kb_combo_mods: 0x01,
            kb_rolls: TextRollMap::default(),
            studio: StudioUiState::default(),
            started: Instant::now(),
        };
        // Snapshot helpers: preselect view, dark mode, or keyboard sub-states in debug builds.
        #[cfg(debug_assertions)]
        {
            if let Ok(view_name) = std::env::var("GEARAPP_INITIAL_VIEW") {
                // Keep the requested demo tool through the initial device sync.
                view.studio.tool_synced_device =
                    view.core.read(cx).selected_device().map(|d| d.id.clone());
                match view_name.as_str() {
                    "dpi" | "overview" => view.studio.tool = StudioTool::Dpi,
                    "performance" | "perf" => view.studio.tool = StudioTool::Perf,
                    "buttons" | "map" => view.studio.tool = StudioTool::Map,
                    "test" => view.studio.tool = StudioTool::Test,
                    "key" | "actuation" => view.studio.tool = StudioTool::Key,
                    "extra" | "advanced" => view.studio.tool = StudioTool::Extra,
                    "lighting" | "light" => view.studio.tool = StudioTool::Light,
                    "settings" => {
                        view.studio.dialog = StudioDialog::Settings { tab: 0 };
                    }
                    "settings:notifications" => {
                        view.studio.dialog = StudioDialog::Settings { tab: 1 };
                    }
                    "settings:updates" => {
                        view.studio.dialog = StudioDialog::Settings { tab: 2 };
                    }
                    "help" => view.studio.dialog = StudioDialog::HelpMenu,
                    "tour" | "tour:2" | "tour:3" | "tour:4" => {
                        if let Some(dev) = view.core.read(cx).selected_device() {
                            view.studio.tool = StudioTool::default_for(dev);
                        }
                        let step = view_name
                            .strip_prefix("tour:")
                            .and_then(|n| n.parse::<usize>().ok())
                            .unwrap_or(1)
                            - 1;
                        view.studio.dialog = StudioDialog::Walkthrough { step };
                    }
                    "explainer:rt" => {
                        view.studio.dialog =
                            StudioDialog::Explainer(crate::ui::state::HelpTopic::Rt);
                    }
                    "explainer:dks" => {
                        view.studio.dialog =
                            StudioDialog::Explainer(crate::ui::state::HelpTopic::Dks);
                    }
                    "explainer:motion" => {
                        view.studio.dialog =
                            StudioDialog::Explainer(crate::ui::state::HelpTopic::Motion);
                    }
                    _ => {}
                }
            }
            if std::env::var("GEARAPP_DARK_MODE").is_ok_and(|v| v == "1" || v == "true") {
                view.core.update(cx, |core, _| {
                    core.settings.dark_mode = true;
                });
            }
            if std::env::var("GEARAPP_DARK_MODE").is_ok_and(|v| v == "0" || v == "false") {
                view.core.update(cx, |core, _| {
                    core.settings.dark_mode = false;
                });
            }
            if std::env::var("GEARAPP_KB_LAYER").is_ok_and(|v| v == "fn") {
                view.kb_layer = 1;
            }
        }
        view
    }

    pub(crate) fn request_button_binding(
        &mut self,
        device_id: String,
        slot: ButtonSlot,
        binding: ButtonBinding,
        cx: &mut Context<Self>,
    ) {
        self.recording_key_slot = None;
        let bindings = self
            .core
            .read(cx)
            .selected_device()
            .map(|d| d.settings.button_bindings)
            .unwrap_or_else(ButtonBinding::default_six);
        let current = bindings[slot.index()];
        if current == binding {
            self.pending_left_click_warn = None;
            cx.notify();
            return;
        }
        let left_count = bindings
            .iter()
            .filter(|&&b| b == ButtonBinding::LeftClick)
            .count();
        if current == ButtonBinding::LeftClick
            && binding != ButtonBinding::LeftClick
            && left_count <= 1
        {
            self.pending_left_click_warn = Some((device_id, slot, binding));
            cx.notify();
            return;
        }
        self.pending_left_click_warn = None;
        self.send(
            DeviceCommand::SetButtonBinding {
                device_id,
                slot,
                binding,
            },
            cx,
        );
    }

    pub(crate) fn send(&mut self, cmd: DeviceCommand, cx: &mut Context<Self>) {
        self.core
            .update(cx, |core, cx| core.dispatch_command(cmd, cx));
    }

    pub(crate) fn rescan(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.scanning = true;
            core.image_cache.reset_failures();
            core.model_cache.reset_failures();
            for dev in &core.real_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                core.image_cache.ensure(&dev.name, col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                    core.model_cache.ensure(&dev.name);
                }
            }
            core.worker.send(DeviceCommand::RescanAll);
            cx.notify();
        });
    }

    pub(crate) fn enter_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = true;
            core.selected_device_id = core.demo_devices.first().map(|d| d.id.clone());
            for dev in &core.demo_devices {
                let col = core.settings.mouse_colors.get(&dev.id).map(String::as_str);
                core.image_cache.ensure(&display_name(dev), col);
                if core.settings.show_3d_models {
                    core.model_cache.ensure(&display_name(dev));
                }
            }
            core.refresh_tray_tooltip();
            cx.notify();
        });
    }

    pub(crate) fn exit_demo(&mut self, cx: &mut Context<Self>) {
        self.core.update(cx, |core, cx| {
            core.demo_mode = false;
            core.selected_device_id = core.real_devices.first().map(|d| d.id.clone());
            core.refresh_tray_tooltip();
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn commit_dpi_edit(&mut self, cx: &mut Context<Self>) {
        let Some(raw) = self.dpi_edit_text.take() else {
            return;
        };
        self.dpi_edit_fresh = false;
        let trimmed = raw.trim();
        if let Ok(parsed) = trimmed.parse::<u32>()
            && let Some(dev) = self.core.read(cx).selected_device().cloned()
        {
            let clamped = parsed.clamp(dev.sensor.min_dpi(), dev.sensor.max_dpi());
            let stage = dev.settings.active_dpi_index;
            if clamped != dev.settings.active_dpi() {
                self.send(
                    DeviceCommand::SetStageDpi {
                        device_id: dev.id,
                        stage_index: stage,
                        dpi: clamped,
                    },
                    cx,
                );
            }
        }
        cx.notify();
    }

    /// Resolve the focused key's Hall Effect config and physical full travel (mm).
    pub(crate) fn kb_focus_key_and_max(&self, cx: &Context<Self>) -> (MagneticKeyConfig, f32) {
        self.kb_live(cx)
            .map(|(_, kb)| {
                let k = self
                    .kb_selection
                    .first()
                    .and_then(|&slot| kb.keys.get(slot as usize).copied())
                    .unwrap_or_else(|| kb.primary_key());
                (k, switch_lab::SwitchLab::max_travel_mm(&kb))
            })
            .unwrap_or((MagneticKeyConfig::default(), 4.0))
    }

    fn dispatch_lab_commands(&mut self, cmds: Vec<DeviceCommand>, cx: &mut Context<Self>) {
        for cmd in cmds {
            self.send(cmd, cx);
        }
    }

    pub(crate) fn stop_switch_lab_live(&mut self, cx: &mut Context<Self>) {
        let cmds = self.studio.switch_lab.stop_live();
        self.dispatch_lab_commands(cmds, cx);
    }

    pub(crate) fn toggle_switch_lab_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.studio.switch_lab.is_live() {
            self.stop_switch_lab_live(cx);
        } else {
            let target = self
                .core
                .read(cx)
                .selected_device()
                .filter(|d| d.keyboard.as_ref().is_some_and(|kb| kb.has_hall_effect))
                .map(|d| (d.id.clone(), !d.is_demo));
            if let Some((device_id, is_hw)) = target {
                let cmds = self.studio.switch_lab.set_live(Some(device_id), is_hw);
                self.dispatch_lab_commands(cmds, cx);
                self.focus_handle.focus(window, cx);
            }
        }
        cx.notify();
    }

    /// Feed host keyboard events into the Hall Effect switch visualizer while
    /// its explicit live-test mode is enabled. Real hardware analog travel is
    /// streamed via `0x1B` reports; host events select the active keycap (and
    /// provide fallback movement in Demo mode).
    fn handle_live_keyboard_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.studio.switch_lab.is_live()
            || !matches!(self.studio.tool, StudioTool::Key | StudioTool::Extra)
        {
            return false;
        }
        let modifiers_empty = !ev.keystroke.modifiers.control
            && !ev.keystroke.modifiers.shift
            && !ev.keystroke.modifiers.alt
            && !ev.keystroke.modifiers.platform;
        let hid = hid_code_from_keystroke(&ev.keystroke);
        let Some((_, kb)) = self.kb_live(cx) else {
            self.stop_switch_lab_live(cx);
            return true;
        };
        let slot = hid.and_then(|code| slot_for_hid(&kb, code));
        let key_cfg = slot
            .and_then(|s| kb.keys.get(s as usize).copied())
            .unwrap_or_else(|| kb.primary_key());
        let max_travel = switch_lab::SwitchLab::max_travel_mm(&kb);

        match self.studio.switch_lab.on_host_key_down(
            ev.keystroke.key.as_str(),
            modifiers_empty,
            hid,
            ev.is_held,
            slot,
            key_cfg,
            max_travel,
        ) {
            switch_lab::LiveKeyOutcome::Ignored => false,
            switch_lab::LiveKeyOutcome::Stopped(cmds) => {
                self.dispatch_lab_commands(cmds, cx);
                cx.stop_propagation();
                cx.notify();
                true
            }
            switch_lab::LiveKeyOutcome::Consumed { select_slot } => {
                if let Some(s) = select_slot {
                    self.kb_selection = vec![s];
                    self.focus_handle.focus(window, cx);
                }
                cx.stop_propagation();
                cx.notify();
                true
            }
        }
    }

    fn handle_live_keyboard_up(
        &mut self,
        ev: &KeyUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.studio.switch_lab.is_live()
            || !matches!(self.studio.tool, StudioTool::Key | StudioTool::Extra)
        {
            return false;
        }
        let hid = hid_code_from_keystroke(&ev.keystroke);
        let (key_cfg, max_travel) = self.kb_focus_key_and_max(cx);
        if self
            .studio
            .switch_lab
            .on_host_key_up(hid, key_cfg, max_travel)
        {
            cx.stop_propagation();
            cx.notify();
            true
        } else {
            false
        }
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.handle_live_keyboard_down(ev, window, cx) {
            return;
        }
        // Handle ActionPicker search & live key capture first.
        if let StudioDialog::ActionPicker(ref mut ap) = self.studio.dialog {
            let key = ev.keystroke.key.as_str();
            if key == "escape" {
                if ap.capture {
                    ap.capture = false;
                } else {
                    self.studio.dialog = StudioDialog::None;
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if ap.capture {
                if let Some(ButtonBinding::KeyCombo { keycode: hid, .. }) =
                    keystroke_to_hid_binding(&ev.keystroke)
                {
                    self.v2_apply_action_picker([0, 0, hid, 0], cx);
                    cx.stop_propagation();
                }
                return;
            }
            if key == "backspace" {
                ap.query.pop();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if let Some(ch) = ev.keystroke.key_char.as_deref()
                && !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.platform
                && !ev.keystroke.modifiers.alt
                && ch.chars().all(|c| !c.is_control())
            {
                ap.query.push_str(ch);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            return;
        }
        if !matches!(self.studio.dialog, StudioDialog::None) && ev.keystroke.key.as_str() == "escape"
        {
            self.studio.dialog = StudioDialog::None;
            self.pending_left_click_warn = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if matches!(
            self.studio.dialog,
            StudioDialog::HelpMenu
                | StudioDialog::Walkthrough { .. }
                | StudioDialog::Explainer(_)
        ) {
            cx.stop_propagation();
            return;
        }
        if self.pending_left_click_warn.is_some() && ev.keystroke.key.as_str() == "escape" {
            self.pending_left_click_warn = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if let Some(slot) = self.recording_key_slot {
            let key = ev.keystroke.key.as_str();
            if key == "escape"
                && !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.shift
                && !ev.keystroke.modifiers.alt
                && !ev.keystroke.modifiers.platform
            {
                self.recording_key_slot = None;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if let Some(binding) = keystroke_to_hid_binding(&ev.keystroke) {
                if let Some(dev_id) = self.core.read(cx).selected_device().map(|d| d.id.clone()) {
                    self.request_button_binding(dev_id, slot, binding, cx);
                } else {
                    self.recording_key_slot = None;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            return;
        }
        if self.dpi_edit_text.is_none() {
            return;
        }
        let key = ev.keystroke.key.as_str();
        match key {
            "enter" | "numpadenter" => {
                self.commit_dpi_edit(cx);
                cx.stop_propagation();
                return;
            }
            "escape" => {
                self.dpi_edit_text = None;
                self.dpi_edit_fresh = false;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "backspace" => {
                if let Some(buf) = &mut self.dpi_edit_text {
                    if self.dpi_edit_fresh {
                        buf.clear();
                        self.dpi_edit_fresh = false;
                    } else {
                        buf.pop();
                    }
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            "up" | "down" => {
                let step = if ev.keystroke.modifiers.shift {
                    200
                } else {
                    50
                };
                let delta = if key == "up" { step } else { -step };
                if let Some(dev) = self.core.read(cx).selected_device().cloned() {
                    let cur = self
                        .dpi_edit_text
                        .as_deref()
                        .and_then(|s| s.parse::<i32>().ok())
                        .unwrap_or(dev.settings.active_dpi() as i32);
                    let next = (cur + delta)
                        .clamp(dev.sensor.min_dpi() as i32, dev.sensor.max_dpi() as i32)
                        as u32;
                    self.dpi_edit_text = Some(next.to_string());
                    self.dpi_edit_fresh = false;
                    self.send(
                        DeviceCommand::SetStageDpi {
                            device_id: dev.id,
                            stage_index: dev.settings.active_dpi_index,
                            dpi: next,
                        },
                        cx,
                    );
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            _ => {}
        }

        if let Some(ch) = ev
            .keystroke
            .key_char
            .as_deref()
            .and_then(|s| s.chars().next())
            .or_else(|| (key.len() == 1).then(|| key.chars().next()).flatten())
            && ch.is_ascii_digit()
        {
            if let Some(buf) = &mut self.dpi_edit_text {
                if self.dpi_edit_fresh {
                    buf.clear();
                    self.dpi_edit_fresh = false;
                }
                if buf.len() < 5 {
                    buf.push(ch);
                }
            }
            cx.stop_propagation();
            cx.notify();
        }
    }

    // ── Unified 52px Native Titlebar + Toolbar (Full Drag + Double-Click Zoom) ──

    #[cfg(target_os = "macos")]
    pub(crate) fn handle_titlebar_mouse_down(
        &mut self,
        ev: &gpui::MouseDownEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let is_double = ev.click_count >= 2
            || self.last_titlebar_click.is_some_and(|(t, pos)| {
                now.duration_since(t) <= Duration::from_millis(450)
                    && (f32::from(ev.position.x) - f32::from(pos.x)).abs() <= 6.0
                    && (f32::from(ev.position.y) - f32::from(pos.y)).abs() <= 6.0
            });

        if is_double {
            self.last_titlebar_click = None;
            window.titlebar_double_click();
        } else {
            let origin_before = window.bounds().origin;
            window.start_window_move();
            let moved = window.bounds().origin != origin_before;
            self.last_titlebar_click = if moved {
                None
            } else {
                Some((now, ev.position))
            };
        }
    }
}

impl Render for GearAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = Snapshot::capture(self.core.read(cx));
        #[cfg(feature = "visual-snap")]
        let snap = if std::env::var("GEARAPP_INITIAL_VIEW").as_deref() == Ok("scanning") {
            Snapshot {
                selected: None,
                devices: Vec::new(),
                blocked: Vec::new(),
                scanning: true,
                demo_mode: false,
                has_real: false,
                ..snap
            }
        } else {
            snap
        };
        let p = palette(snap.settings.dark_mode);
        let v2_body = self.render_studio_v2(window, &snap, cx);

        div()
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_key_up(cx.listener(|this, ev, window, cx| {
                let _ = this.handle_live_keyboard_up(ev, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.commit_dpi_edit(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.studio.dialog = StudioDialog::Settings { tab: 0 };
                cx.notify();
            }))
            .on_action(|_: &CloseWindow, window, cx| {
                let core_entity = cx.global::<CoreGlobal>().0.clone();
                let run_in_bg = core_entity.read(cx).settings.run_in_background;
                window.remove_window();
                if !run_in_bg {
                    core_entity.update(cx, |core, _| {
                        core.instance_guard.take();
                    });
                    cx.quit();
                }
            })
            .on_action(|_: &MinimizeWindow, window, _| {
                window.minimize_window();
            })
            .on_action(|_: &ToggleFullScreen, window, _| {
                window.toggle_fullscreen();
            })
            .on_action(|_: &ExitFullScreen, window, _| {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
            })
            .size_full()
            .bg(p.paper)
            .flex()
            .flex_col()
            .child(v2_body)
    }
}

pub fn open_or_focus_main_window(cx: &mut App) {
    if let Some(handle) = cx.windows().into_iter().next() {
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            cx.activate(true);
        });
        return;
    }

    let core = cx.global::<CoreGlobal>().0.clone();
    let (win_w, win_h) = {
        #[cfg(debug_assertions)]
        {
            std::env::var("GEARAPP_WINDOW_SIZE")
                .ok()
                .and_then(|s| {
                    let (w, h) = s.split_once('x')?;
                    Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
                })
                .unwrap_or((1000.0, 701.0))
        }
        #[cfg(not(debug_assertions))]
        {
            (1000.0, 701.0)
        }
    };
    let bounds = Bounds::centered(None, size(px(win_w), px(win_h)), cx);
    let window_bounds = {
        #[cfg(debug_assertions)]
        {
            if std::env::var("GEARAPP_WINDOW_SIZE").ok().as_deref() == Some("max") {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            }
        }
        #[cfg(not(debug_assertions))]
        {
            WindowBounds::Windowed(bounds)
        }
    };
    let win_res = cx.open_window(
        WindowOptions {
            window_bounds: Some(window_bounds),
            window_min_size: Some(size(px(1000.0), px(701.0))),
            is_movable: true,
            is_resizable: true,
            is_minimizable: true,
            app_owns_titlebar_drag: true,
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("GearApp".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(19.0))),
            }),
            ..Default::default()
        },
        move |window, cx| cx.new(|cx| GearAppView::new(core.clone(), window, cx)),
    );
    #[cfg(feature = "visual-snap")]
    if let Ok(snap_path) = std::env::var("GEARAPP_SNAPSHOT_PATH") {
        cx.spawn(async move |cx| {
            if let Ok(handle) = win_res.await {
                if std::env::var("GEARAPP_FORCE_DEMO").is_ok() {
                    cx.background_executor()
                        .timer(Duration::from_millis(750))
                        .await;
                } else {
                    for _ in 0..40 {
                        let done = cx.update(|cx| {
                            let core = cx.global::<CoreGlobal>().0.clone();
                            !core.read(cx).scanning
                        });
                        if done {
                            break;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                }
                let _ = handle.update(cx, |_, window, _| {
                    window.refresh();
                });
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let res = handle.update(cx, |_, window, _| window.render_to_image());
                match res {
                    Ok(Ok(img)) => {
                        if let Err(err) = img.save(&snap_path) {
                            eprintln!("visual-snap save failed ({snap_path}): {err}");
                        }
                    }
                    Ok(Err(err)) => eprintln!("visual-snap render_to_image failed: {err}"),
                    Err(err) => eprintln!("visual-snap window update failed: {err}"),
                }
            }
            cx.update(|cx| {
                let core = cx.global::<CoreGlobal>().0.clone();
                core.update(cx, |core, _| {
                    core.force_quit = true;
                    core.instance_guard.take();
                });
            });
            std::process::exit(0);
        })
        .detach();
        return;
    }
    win_res.detach_and_log_err(cx);
    cx.activate(true);
}
