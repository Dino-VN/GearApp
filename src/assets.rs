//! Embedded vector assets: crisp 16px Lucide-style UI icons and a studio-grade
//! multi-layer sculpted top-down gaming mouse illustration.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let data: Option<&'static [u8]> = match path {
            "icons/gear.svg" => Some(ICON_GEAR.as_bytes()),
            "icons/chevron-left.svg" => Some(ICON_CHEVRON_LEFT.as_bytes()),
            "icons/chevron-right.svg" => Some(ICON_CHEVRON_RIGHT.as_bytes()),
            "icons/wireless.svg" => Some(ICON_WIRELESS.as_bytes()),
            "icons/usb.svg" => Some(ICON_USB.as_bytes()),
            "icons/bolt.svg" => Some(ICON_BOLT.as_bytes()),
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

const ICON_GEAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="12" cy="12" r="3.2"/>
  <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 .92-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51.92H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>
</svg>"##;

const ICON_CHEVRON_LEFT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
  <polyline points="15 18 9 12 15 6"/>
</svg>"##;

const ICON_CHEVRON_RIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
  <polyline points="9 18 15 12 9 6"/>
</svg>"##;

const ICON_WIRELESS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <path d="M5 12.55a11 11 0 0 1 14.08 0"/>
  <path d="M8.53 16.11a6 6 0 0 1 6.95 0"/>
  <circle cx="12" cy="20" r="1.25" fill="currentColor" stroke="none"/>
</svg>"##;

const ICON_USB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <rect x="6" y="7" width="12" height="10" rx="3"/>
  <line x1="12" y1="3" x2="12" y2="7"/>
  <line x1="12" y1="17" x2="12" y2="21"/>
  <line x1="9.5" y1="12" x2="14.5" y2="12"/>
</svg>"##;

const ICON_BOLT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor">
  <path d="M13 2L4.5 13.5H11L10 22L19.5 10.5H13L13 2Z"/>
</svg>"##;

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
