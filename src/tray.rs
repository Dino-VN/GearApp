//! Native Menu Bar (macOS) & System Tray (Windows) icon for background mode.

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    OpenWindow,
    RescanDevices,
    Quit,
}

pub struct GearTray {
    tray: TrayIcon,
    status_item: MenuItem,
    open_item: MenuItem,
    rescan_item: MenuItem,
    quit_item: MenuItem,
    open_id: MenuId,
    rescan_id: MenuId,
    quit_id: MenuId,
    last_status_text: String,
}

impl GearTray {
    pub fn create(
        status_label: &str,
        open_label: &str,
        rescan_label: &str,
        quit_label: &str,
        tooltip: &str,
    ) -> Result<Self, String> {
        let menu = Menu::new();
        let status_item = MenuItem::new(status_label, false, None);
        let open_item = MenuItem::new(open_label, true, None);
        let rescan_item = MenuItem::new(rescan_label, true, None);
        let quit_item = MenuItem::new(quit_label, true, None);

        let open_id = open_item.id().clone();
        let rescan_id = rescan_item.id().clone();
        let quit_id = quit_item.id().clone();

        let _ = menu.append(&status_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&open_item);
        let _ = menu.append(&rescan_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let icon = build_tray_icon()?;

        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(tooltip);

        #[cfg(target_os = "macos")]
        let builder = builder
            .with_icon_templated(icon)
            .with_menu_on_left_click(true);

        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon);

        let tray = builder
            .build()
            .map_err(|e| format!("Failed creating system tray icon: {e}"))?;

        Ok(Self {
            tray,
            status_item,
            open_item,
            rescan_item,
            quit_item,
            open_id,
            rescan_id,
            quit_id,
            last_status_text: status_label.to_string(),
        })
    }

    pub fn set_labels(&mut self, open_label: &str, rescan_label: &str, quit_label: &str) {
        self.open_item.set_text(open_label);
        self.rescan_item.set_text(rescan_label);
        self.quit_item.set_text(quit_label);
    }

    pub fn update_status(&mut self, summary: &str) {
        if self.last_status_text == summary {
            return;
        }
        self.last_status_text = summary.to_string();
        self.status_item.set_text(summary);
        let _ = self.tray.set_tooltip(Some(summary));
    }

    pub fn drain_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();

        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == self.open_id {
                actions.push(TrayAction::OpenWindow);
            } else if event.id == self.rescan_id {
                actions.push(TrayAction::RescanDevices);
            } else if event.id == self.quit_id {
                actions.push(TrayAction::Quit);
            }
        }

        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    #[cfg(not(target_os = "macos"))]
                    actions.push(TrayAction::OpenWindow);
                }
                _ => {}
            }
        }

        actions
    }
}

/// Embed GearApp's DPI Precision Dial tray icon:
/// - macOS: 44x44 (@2x = 22pt) crisp monochrome transparent template glyph (auto-tints white/black)
/// - Windows/other: 32x32 full-color transparent RGBA icon
fn build_tray_icon() -> Result<Icon, String> {
    #[cfg(target_os = "macos")]
    {
        const SIZE: u32 = 44;
        const TRAY_RGBA: &[u8] = include_bytes!("../assets/icons/tray-macos-44.rgba");
        Icon::from_rgba(TRAY_RGBA.to_vec(), SIZE, SIZE)
            .map_err(|e| format!("Failed building macOS menu bar icon: {e}"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        const SIZE: u32 = 32;
        const TRAY_RGBA: &[u8] = include_bytes!("../assets/icons/tray-32.rgba");
        Icon::from_rgba(TRAY_RGBA.to_vec(), SIZE, SIZE)
            .map_err(|e| format!("Failed building tray icon: {e}"))
    }
}
