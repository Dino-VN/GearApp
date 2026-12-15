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
    open_id: MenuId,
    rescan_id: MenuId,
    quit_id: MenuId,
    last_status_text: String,
}

impl GearTray {
    pub fn create() -> Result<Self, String> {
        let menu = Menu::new();
        let status_item = MenuItem::new("GearApp · Scanning...", false, None);
        let open_item = MenuItem::new("Open GearApp", true, None);
        let rescan_item = MenuItem::new("Rescan Devices", true, None);
        let quit_item = MenuItem::new("Quit GearApp", true, None);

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

        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("GearApp · ATK Control Center")
            .with_icon(icon);

        #[cfg(target_os = "macos")]
        {
            builder = builder.with_menu_on_left_click(true);
        }

        let tray = builder
            .build()
            .map_err(|e| format!("Failed creating system tray icon: {e}"))?;

        Ok(Self {
            tray,
            status_item,
            open_id,
            rescan_id,
            quit_id,
            last_status_text: "GearApp · Scanning...".into(),
        })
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

/// Embed the 32x32 RGBA raster of GearApp's DPI Precision Dial icon (A3).
fn build_tray_icon() -> Result<Icon, String> {
    const SIZE: u32 = 32;
    const TRAY_RGBA: &[u8] = include_bytes!("../assets/icons/tray-32.rgba");
    Icon::from_rgba(TRAY_RGBA.to_vec(), SIZE, SIZE)
        .map_err(|e| format!("Failed building tray icon: {e}"))
}
