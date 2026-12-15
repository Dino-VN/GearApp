use gpui::Rgba;

const fn color(r: u8, g: u8, b: u8) -> Rgba {
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

pub const BG: Rgba = color(0x0a, 0x0c, 0x10);
pub const PANEL: Rgba = color(0x11, 0x14, 0x1a);
pub const PANEL_RAISED: Rgba = color(0x17, 0x1b, 0x23);
pub const PANEL_HOVER: Rgba = color(0x1c, 0x22, 0x2c);
pub const BORDER: Rgba = color(0x25, 0x2b, 0x36);
pub const TEXT: Rgba = color(0xf4, 0xf6, 0xfa);
pub const MUTED: Rgba = color(0x8b, 0x94, 0xa5);
pub const DIM: Rgba = color(0x59, 0x62, 0x74);
pub const ACCENT: Rgba = color(0x8b, 0xf2, 0x2e);
pub const ACCENT_DARK: Rgba = color(0x24, 0x3e, 0x18);
pub const BLUE: Rgba = color(0x68, 0xa5, 0xff);
pub const ORANGE: Rgba = color(0xff, 0xb2, 0x5e);
pub const RED: Rgba = color(0xff, 0x6b, 0x72);
