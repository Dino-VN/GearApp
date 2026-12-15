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

/// Procedurally render a crisp 32x32 RGBA rounded neon-lime "G" badge icon.
fn build_tray_icon() -> Result<Icon, String> {
    const SIZE: u32 = 32;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];

    let bg = [0x11u8, 0x16u8, 0x1Cu8, 0xFFu8];
    let accent = [0x8Bu8, 0xF2u8, 0x2Eu8, 0xFFu8];

    // Simple 7x9 pixel-art "G" glyph centered in 32x32 (scaled 2x -> 14x18).
    #[rustfmt::skip]
    const GLYPH_G: [&str; 9] = [
        " ##### ",
        "##   ##",
        "##     ",
        "##     ",
        "## ####",
        "##   ##",
        "##   ##",
        "##   ##",
        " ##### ",
    ];

    let radius = 7.5f32;
    let half = (SIZE as f32 - 1.0) / 2.0;

    for y in 0..SIZE {
        for x in 0..SIZE {
            // Rounded-square SDF for clean icon corners.
            let dx = (x as f32 - half).abs() - (half - radius);
            let dy = (y as f32 - half).abs() - (half - radius);
            let outside_dist = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
            if outside_dist > radius {
                continue;
            }

            let is_border = outside_dist > radius - 1.8;
            let mut pixel = if is_border { accent } else { bg };

            // Overlay centered 2x scaled "G".
            if (9..23).contains(&x) && (7..25).contains(&y) {
                let gx = ((x - 9) / 2) as usize;
                let gy = ((y - 7) / 2) as usize;
                if GLYPH_G[gy].as_bytes()[gx] == b'#' {
                    pixel = accent;
                }
            }

            let idx = ((y * SIZE + x) * 4) as usize;
            rgba[idx..idx + 4].copy_from_slice(&pixel);
        }
    }

    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|e| format!("Failed building tray icon: {e}"))
}
