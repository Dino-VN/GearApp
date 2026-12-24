//! Embedded Studio and Lucide SVGs, plus the sculpted mouse fallback layers.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let data: Option<&'static [u8]> = match path {
            "icons/gear.svg" => Some(include_bytes!("../assets/icons/ui/gear.svg")),
            "icons/chevron-left.svg" => Some(include_bytes!("../assets/icons/ui/chevron-left.svg")),
            "icons/chevron-right.svg" => {
                Some(include_bytes!("../assets/icons/ui/chevron-right.svg"))
            }
            "icons/radio.svg" => Some(ICON_RADIO.as_bytes()),
            "icons/studio-usb.svg" => Some(ICON_STUDIO_USB.as_bytes()),
            "icons/wireless.svg" => Some(include_bytes!("../assets/icons/ui/wireless.svg")),
            "icons/usb.svg" => Some(include_bytes!("../assets/icons/ui/usb.svg")),
            "icons/bolt.svg" => Some(include_bytes!("../assets/icons/ui/bolt.svg")),
            "icons/refresh.svg" => Some(include_bytes!("../assets/icons/ui/refresh.svg")),
            "icons/reset.svg" => Some(include_bytes!("../assets/icons/ui/reset.svg")),
            "icons/folder.svg" => Some(include_bytes!("../assets/icons/ui/folder.svg")),
            "icons/bell.svg" => Some(include_bytes!("../assets/icons/ui/bell.svg")),
            "icons/alert.svg" => Some(include_bytes!("../assets/icons/ui/alert.svg")),
            "icons/logo.svg" => Some(ICON_LOGO.as_bytes()),
            "icons/moon.svg" => Some(ICON_MOON.as_bytes()),
            "icons/sun.svg" => Some(ICON_SUN.as_bytes()),
            "icons/help.svg" => Some(ICON_HELP.as_bytes()),
            "icons/info.svg" => Some(ICON_INFO.as_bytes()),
            "icons/play.svg" => Some(ICON_PLAY.as_bytes()),
            "icons/close.svg" => Some(ICON_CLOSE.as_bytes()),
            "icons/window-minimize.svg" => {
                Some(include_bytes!("../assets/icons/ui/window-minimize.svg"))
            }
            "icons/window-maximize.svg" => {
                Some(include_bytes!("../assets/icons/ui/window-maximize.svg"))
            }
            "icons/window-restore.svg" => {
                Some(include_bytes!("../assets/icons/ui/window-restore.svg"))
            }
            "icons/window-close.svg" => {
                Some(include_bytes!("../assets/icons/ui/window-close.svg"))
            }
            "icons/check.svg" => Some(ICON_CHECK.as_bytes()),
            "icons/exit.svg" => Some(ICON_EXIT.as_bytes()),
            "icons/dpi.svg" => Some(include_bytes!("../assets/icons/ui/dpi.svg")),
            "icons/perf.svg" => Some(include_bytes!("../assets/icons/ui/perf.svg")),
            "icons/mouse-click.svg" => Some(include_bytes!("../assets/icons/ui/mouse-click.svg")),
            "icons/keymap.svg" => Some(include_bytes!("../assets/icons/ui/keymap.svg")),
            "icons/actuation.svg" => Some(include_bytes!("../assets/icons/ui/actuation.svg")),
            "icons/test.svg" => Some(include_bytes!("../assets/icons/ui/test.svg")),
            "icons/backlight.svg" => Some(include_bytes!("../assets/icons/ui/backlight.svg")),
            "icons/sliders.svg" => Some(include_bytes!("../assets/icons/ui/sliders.svg")),
            "icons/download.svg" => Some(include_bytes!("../assets/icons/ui/download.svg")),
            "icons/extra.svg" => Some(ICON_EXTRA.as_bytes()),
            "icons/mouse.svg" => Some(ICON_MOUSE.as_bytes()),
            "icons/keyboard.svg" => Some(ICON_KEYBOARD.as_bytes()),
            "icons/battery.svg" => Some(ICON_BATTERY.as_bytes()),
            "mouse/shadow.svg" => Some(MOUSE_SHADOW.as_bytes()),
            "mouse/body.svg" => Some(MOUSE_BODY.as_bytes()),
            "mouse/triggers.svg" => Some(MOUSE_TRIGGERS.as_bytes()),
            "mouse/highlight.svg" => Some(MOUSE_HIGHLIGHT.as_bytes()),
            "mouse/rim.svg" => Some(MOUSE_RIM.as_bytes()),
            "mouse/wheel-well.svg" => Some(MOUSE_WHEEL_WELL.as_bytes()),
            "mouse/wheel.svg" => Some(MOUSE_WHEEL.as_bytes()),
            "mouse/wheel-grooves.svg" => Some(MOUSE_WHEEL_GROOVES.as_bytes()),
            "mouse/side-buttons.svg" => Some(MOUSE_SIDE_BUTTONS.as_bytes()),
            _ => None,
        };
        Ok(data.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Soft contact shadow seated directly underneath the mouse silhouette.
const MOUSE_SHADOW: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240">
  <path fill="currentColor" d="
    M 80 18
    C 110 18, 129 34, 131 63
    C 133 84, 127 104, 126 122
    C 125 142, 133 162, 130 188
    C 127 215, 108 232, 80 232
    C 52 232, 33 215, 30 188
    C 27 162, 35 142, 34 122
    C 33 104, 27 84, 29 63
    C 31 34, 50 18, 80 18 Z
  "/>
</svg>"##;

/// Sculpted lightweight esports mouse top-down silhouette (tapered waist, smooth
/// ergonomic nose and rear palm — matte graphite).
const MOUSE_BODY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240">
  <path fill="currentColor" d="
    M 80 12
    C 110 12, 130 28, 132 58
    C 134 80, 128 100, 127 118
    C 126 138, 134 158, 131 184
    C 128 212, 108 228, 80 228
    C 52 228, 32 212, 29 184
    C 26 158, 34 138, 33 118
    C 32 100, 26 80, 28 58
    C 30 28, 50 12, 80 12 Z
  "/>
</svg>"##;

/// Top-lit sculpted left & right main click paddles (clean tonal separation from
/// palm shell with NO dark stain oval in the palm).
const MOUSE_TRIGGERS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240">
  <path fill="currentColor" d="
    M 78.2 15
    C 52 16, 34 31, 32 58
    C 31 72, 33 84, 35 92
    C 50 89, 64 88, 78.2 88 Z
  "/>
  <path fill="currentColor" d="
    M 81.8 15
    C 108 16, 126 31, 128 58
    C 129 72, 127 84, 125 92
    C 110 89, 96 88, 81.8 88 Z
  "/>
</svg>"##;

/// Subtle studio top-light specular contour along the nose bevel & palm hump
/// (gives genuine 3D matte-graphite curvature instead of flat clip-art).
const MOUSE_HIGHLIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240">
  <path fill="currentColor" opacity="0.65" d="
    M 80 15
    C 104 15, 122 29, 126 54
    C 121 34, 103 21, 80 21
    C 57 21, 39 34, 34 54
    C 38 29, 56 15, 80 15 Z
  "/>
  <path fill="currentColor" opacity="0.38" d="
    M 80 102
    C 102 102, 118 126, 118 158
    C 118 188, 102 212, 80 212
    C 58 212, 42 188, 42 158
    C 42 126, 58 102, 80 102 Z
  "/>
</svg>"##;

/// Crisp metallic rim catchlight, center split gap, and scroll housing bezel
/// (no placeholder brand mark).
const MOUSE_RIM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">
  <path stroke-width="1.5" d="
    M 80 12
    C 110 12, 130 28, 132 58
    C 134 80, 128 100, 127 118
    C 126 138, 134 158, 131 184
    C 128 212, 108 228, 80 228
    C 52 228, 32 212, 29 184
    C 26 158, 34 138, 33 118
    C 32 100, 26 80, 28 58
    C 30 28, 50 12, 80 12 Z
  "/>
  <line x1="80" y1="13" x2="80" y2="30" stroke-width="1.45"/>
  <line x1="80" y1="67" x2="80" y2="88" stroke-width="1.35"/>
  <path stroke-width="1.05" opacity="0.55" d="M 35 91 C 52 87, 66 87, 80 87 C 94 87, 108 87, 125 91"/>
  <rect x="70.5" y="30" width="19" height="37" rx="9.5" stroke-width="1.35"/>
</svg>"##;

/// Recessed dark well behind the scroll wheel (separate layer for monochrome SVG mask).
const MOUSE_WHEEL_WELL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240">
  <rect x="72" y="31.5" width="16" height="34" rx="8" fill="currentColor"/>
</svg>"##;

/// Machined rubber/aluminum scroll wheel tire.
const MOUSE_WHEEL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240">
  <rect x="74.5" y="34.5" width="11" height="28" rx="5.5" fill="currentColor"/>
</svg>"##;

/// Crisp dark machined tread grooves across the scroll wheel (separate layer).
const MOUSE_WHEEL_GROOVES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round">
  <line x1="76" y1="40.5" x2="84" y2="40.5"/>
  <line x1="76" y1="44.8" x2="84" y2="44.8"/>
  <line x1="76" y1="49.1" x2="84" y2="49.1"/>
  <line x1="76" y1="53.4" x2="84" y2="53.4"/>
  <line x1="76" y1="57.7" x2="84" y2="57.7"/>
</svg>"##;

/// Precision-flush contoured side thumb buttons integrated cleanly into the left waist.
const MOUSE_SIDE_BUTTONS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 240">
  <path fill="currentColor" d="M 30.8 83 C 28.4 83.6, 28.0 88.5, 28.8 103.5 C 29.2 108.5, 30.4 109.8, 32.0 109.5 L 33.2 83.4 Z"/>
  <path fill="currentColor" d="M 31.8 113.5 C 29.5 114.0, 29.0 119.5, 29.4 134.5 C 29.8 139.5, 31.0 141.0, 32.6 140.8 L 33.8 113.8 Z"/>
</svg>"##;

// The GearApp mark is a single, angular G. It keeps enough negative space at
// 16–20 px for the header and tray, while the same silhouette scales cleanly
// into the desktop application icon.
const ICON_LOGO: &str = include_str!("../assets/icons/ui/logo.svg");
const ICON_MOON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20.8 14A9 9 0 0 1 10 3.2 9 9 0 1 0 20.8 14Z"/></svg>"##;
const ICON_SUN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><path d="M12 1v2m0 18v2M1 12h2m18 0h2M4.2 4.2l1.4 1.4m12.8 12.8 1.4 1.4M4.2 19.8l1.4-1.4M18.4 5.6l1.4-1.4"/></svg>"##;
const ICON_HELP: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M9 9a3 3 0 1 1 4 2.8c-1 .4-1 1-1 2M12 17v.2"/></svg>"##;
const ICON_INFO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 11v6m0-10v.5"/></svg>"##;
const ICON_PLAY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4l13 8-13 8z"/></svg>"##;
const ICON_CLOSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6l12 12M18 6 6 18"/></svg>"##;
const ICON_CHECK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12l5 5 11-11"/></svg>"##;
const ICON_EXIT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M10 4H4v16h6m-2-8h13m-5-5 5 5-5 5"/></svg>"##;
const ICON_EXTRA: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8l9-5 9 5-9 5zM3 12l9 5 9-5M3 16l9 5 9-5"/></svg>"##;
const ICON_MOUSE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 9a7 7 0 0 1 14 0v6a7 7 0 0 1-14 0ZM12 2v8M5 10h14"/></svg>"##;
const ICON_KEYBOARD: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h.5M10 9h.5M14 9h.5M18 9h.5M6 12.5h.5M10 12.5h.5M14 12.5h.5M18 12.5h.5M8 16h8"/></svg>"##;
const ICON_BATTERY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h15q1 0 1 1v10q0 1-1 1H3q-2 0-2-2V8q0-2 2-2ZM22 10v4M5 9v6m3-6v6m3-6v6m3-6v6"/></svg>"##;
const ICON_RADIO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8 8a6 6 0 0 0 0 8m8-8a6 6 0 0 1 0 8M5 5a10 10 0 0 0 0 14M19 5a10 10 0 0 1 0 14M13.5 12a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0"/></svg>"##;
const ICON_STUDIO_USB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20V3m-3 3 3-3 3 3M6 9v4l6 4m6-10v4l-6 4"/></svg>"##;
