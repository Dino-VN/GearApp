//! Disk- and memory-cached official ATK / VXE / MAD R product renders with
//! per-model colorways, studio white-matte edge decontamination, and
//! premultiplied Lanczos3 2x supersampling so dark UI cards show zero jagged
//! white fringes.
//!
//! Each `(series, colorway)` image is downloaded at most once, defringed &
//! downscaled once, and cached permanently on disk:
//! - macOS: `~/Library/Caches/GearApp/mouse-images/<key>-v2.png`
//! - Windows: `%LOCALAPPDATA%\GearApp\cache\mouse-images\<key>-v2.png`

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gpui::RenderImage;
use image::imageops::FilterType;
use image::{Frame, RgbaImage};

use super::fetch::{cache_dir, fetch_bytes, write_file_atomic};

const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;

macro_rules! oss {
    ($rel:literal) => {
        concat!("https://bpcdn.atkgear.com/device/ossAssets/", $rel)
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseColorVariant {
    pub id: &'static str,
    pub label: &'static str,
    pub swatch: u32,
    pub url: &'static str,
}

/// Shell swatches with contrasting thumb buttons in the product photos.
pub mod paint {
    pub const A9_ORANGE: u32 = 0xff872d;
    pub const A9_BLACK_GOLD: u32 = 0x2a2620;
    pub const A9_WHITE_GOLD: u32 = 0xebe6da;
    pub const A9_SPRIGATITO: u32 = 0xb2c8b5;
    pub const F1_BLUE: u32 = 0xb8c2d5;
    pub const F1_LEV: u32 = 0x38a6f6;
    pub const R1_ORANGE: u32 = 0xee6a28;
    pub const R1_PURPLE: u32 = 0xc1b5e0;
    pub const R1_PINK: u32 = 0xecd2c9;
    pub const R1_YELLOW: u32 = 0xe6e63b;
    pub const G502_BLACK: u32 = 0x1b1d1f;
    pub const G502_WHITE: u32 = 0xe5e7e9;
}

const G502_X_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: paint::G502_BLACK,
        url: "",
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: paint::G502_WHITE,
        url: "",
    },
];

const G502_HERO_VARIANTS: &[MouseColorVariant] = &[MouseColorVariant {
    id: "black",
    label: "Black",
    swatch: paint::G502_BLACK,
    url: "",
}];

const A9_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: x1::BLACK,
        url: oss!("a9/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: x1::WHITE,
        url: oss!("a9/white.webp"),
    },
    MouseColorVariant {
        id: "rose-red",
        label: "Rose Red",
        swatch: 0xdb205f,
        url: oss!("a9/rose-red.webp"),
    },
    MouseColorVariant {
        id: "scarlet",
        label: "Scarlet",
        swatch: 0xd51a31,
        url: oss!("a9/scarlet.webp"),
    },
    MouseColorVariant {
        id: "pink",
        label: "Pink",
        swatch: 0xf6c3d9,
        url: oss!("a9/pink.webp"),
    },
    MouseColorVariant {
        id: "green",
        label: "Green",
        swatch: 0xc5f0d7,
        url: oss!("a9/green.webp"),
    },
    MouseColorVariant {
        id: "orange",
        label: "Orange",
        swatch: paint::A9_ORANGE,
        url: oss!("a9/phantom-orange.webp"),
    },
];

const A9_WHITE_FIRST_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: x1::WHITE,
        url: oss!("a9/white.webp"),
    },
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: x1::BLACK,
        url: oss!("a9/black.webp"),
    },
    MouseColorVariant {
        id: "rose-red",
        label: "Rose Red",
        swatch: 0xdb205f,
        url: oss!("a9/rose-red.webp"),
    },
];

const A9_MAG_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "rose-red",
        label: "Rose Red",
        swatch: 0xff4f88,
        url: oss!("a9-mag/rose-red.webp"),
    },
    MouseColorVariant {
        id: "night-white",
        label: "Night White",
        swatch: 0xd9dde6,
        url: oss!("a9-mag/night-white.webp"),
    },
];

const A9_GOLD_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black-gold",
        label: "Black Gold",
        swatch: paint::A9_BLACK_GOLD,
        url: oss!("a9/black-gold.webp"),
    },
    MouseColorVariant {
        id: "white-gold",
        label: "White Gold",
        swatch: paint::A9_WHITE_GOLD,
        url: oss!("a9/white-gold.webp"),
    },
];

const A9_SPRIGATITO_VARIANTS: &[MouseColorVariant] = &[MouseColorVariant {
    id: "sprigatito",
    label: "Sprigatito",
    swatch: paint::A9_SPRIGATITO,
    url: oss!("a9/sprigatito.webp"),
}];

/// Shared neutral paints and X1 metallic finishes under the studio lights.
pub mod x1 {
    pub const BLACK: u32 = 0x141414;
    pub const WHITE: u32 = 0xe8e8e8;
    pub const V1_RED: u32 = 0xa32222;
    pub const V1_PURPLE: u32 = 0x7142a3;
    pub const RED: u32 = 0xb21e1e;
    pub const SILVER: u32 = 0xbfc1c1;
    pub const PURPLE: u32 = 0x702f89;
    pub const ORANGE: u32 = 0xff6b26;
}

const X1_V2_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: x1::BLACK,
        url: oss!("x1/sky-x1-v2-black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: x1::WHITE,
        url: oss!("x1/sky-x1-v2-white.webp"),
    },
    MouseColorVariant {
        id: "metal-red",
        label: "Metal Red",
        swatch: x1::RED,
        url: oss!("x1/sky-x1-v2-metal-red.webp"),
    },
    MouseColorVariant {
        id: "metal-silver",
        label: "Metal Silver",
        swatch: x1::SILVER,
        url: oss!("x1/sky-x1-v2-metal-silver.webp"),
    },
    MouseColorVariant {
        id: "metal-purple",
        label: "Metal Purple",
        swatch: x1::PURPLE,
        url: oss!("x1/sky-x1-v2-metal-purple.webp"),
    },
    MouseColorVariant {
        id: "orange",
        label: "Orange",
        swatch: x1::ORANGE,
        url: oss!("x1/phantom-orange.webp"),
    },
];

const X1_V1_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: x1::BLACK,
        url: oss!("x1/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: x1::WHITE,
        url: oss!("x1/white.webp"),
    },
    MouseColorVariant {
        id: "metal-red",
        label: "Metal Red",
        swatch: x1::V1_RED,
        url: oss!("x1/metal-red.webp"),
    },
    MouseColorVariant {
        id: "metal-purple",
        label: "Metal Purple",
        swatch: x1::V1_PURPLE,
        url: oss!("x1/metal-purple.webp"),
    },
];

const F1_V2_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: x1::BLACK,
        url: oss!("f1/sky-f1-v2-black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: x1::WHITE,
        url: oss!("f1/sky-f1-v2-white.webp"),
    },
    MouseColorVariant {
        id: "blue",
        label: "Blue",
        swatch: paint::F1_BLUE,
        url: oss!("f1/sky-f1-v2-blue.webp"),
    },
    MouseColorVariant {
        id: "pink",
        label: "Pink",
        swatch: 0xeabcb7,
        url: oss!("f1/sky-f1-v2-pink.webp"),
    },
    MouseColorVariant {
        id: "green",
        label: "Green",
        swatch: 0xbfe8d1,
        url: oss!("f1/sky-f1-v2-green.webp"),
    },
    MouseColorVariant {
        id: "lev",
        label: "Leviatán",
        swatch: paint::F1_LEV,
        url: oss!("f1/sky-f1-v2-lev.webp"),
    },
];

const F1_V1_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: x1::BLACK,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-kLVeKquv.webp",
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: x1::WHITE,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/white-CnM8dqcL.webp",
    },
    MouseColorVariant {
        id: "lev",
        label: "Leviatán",
        swatch: paint::F1_LEV,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/lev-fqHhofih.webp",
    },
];

const Z1_V2_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("z1/sky-z1-v2-black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("z1/sky-z1-v2-white.webp"),
    },
    MouseColorVariant {
        id: "orange",
        label: "Orange",
        swatch: 0xe66b2d,
        url: oss!("z1/sky-z1-v2-orange.webp"),
    },
];

const Z1_V1_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("z1/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("z1/white.webp"),
    },
    MouseColorVariant {
        id: "orange",
        label: "Orange",
        swatch: 0xe66b2d,
        url: oss!("z1/orange.webp"),
    },
];

const U2_V2_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("u2/sky-u2-v2-black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("u2/sky-u2-v2-white.webp"),
    },
    MouseColorVariant {
        id: "rose-red",
        label: "Rose Red",
        swatch: 0xc50d75,
        url: oss!("u2/sky-u2-v2-rose-red.webp"),
    },
    MouseColorVariant {
        id: "green",
        label: "Green",
        swatch: 0x2d7a50,
        url: oss!("u2/sky-u2-v2-green.webp"),
    },
];

const U2_V1_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("u2/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("u2/white.webp"),
    },
];

const Y9_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("y9/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("y9/white.webp"),
    },
    MouseColorVariant {
        id: "rose-red",
        label: "Rose Red",
        swatch: 0xc50d75,
        url: oss!("y9/rose-red.webp"),
    },
];

const ZERO_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("zero/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("zero/white.webp"),
    },
    MouseColorVariant {
        id: "blue",
        label: "Blue",
        swatch: 0x4f83d1,
        url: oss!("zero/blue.webp"),
    },
    MouseColorVariant {
        id: "pink",
        label: "Pink",
        swatch: 0xf0b2c4,
        url: oss!("zero/pink.webp"),
    },
];

const DUCKBILL_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("duck-bill/white.webp"),
    },
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("duck-bill/black.webp"),
    },
    MouseColorVariant {
        id: "silver",
        label: "Silver",
        swatch: 0xa0a5ae,
        url: oss!("duck-bill/silver.webp"),
    },
    MouseColorVariant {
        id: "purple",
        label: "Purple",
        swatch: 0x7a5ea8,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/purple-DpbLwWsF.webp",
    },
];

const GHOST_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("ghost/black.webp"),
    },
    MouseColorVariant {
        id: "red",
        label: "Red",
        swatch: 0xc93b3b,
        url: oss!("ghost/red.webp"),
    },
    MouseColorVariant {
        id: "silver",
        label: "Silver",
        swatch: 0xa0a5ae,
        url: oss!("ghost/silver.webp"),
    },
    MouseColorVariant {
        id: "purple",
        label: "Purple",
        swatch: 0x7a5ea8,
        url: oss!("ghost/purple.webp"),
    },
];

const PHANTOM_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "border",
        label: "Border",
        swatch: 0x2a2f3a,
        url: oss!("phantom/border.webp"),
    },
    MouseColorVariant {
        id: "dune",
        label: "Dune",
        swatch: 0xc9b498,
        url: oss!("phantom/dune.webp"),
    },
    MouseColorVariant {
        id: "primordial",
        label: "Primordial",
        swatch: 0x5c6372,
        url: oss!("phantom/primordial.webp"),
    },
    MouseColorVariant {
        id: "solar-eclipse",
        label: "Solar Eclipse",
        swatch: 0xd96b38,
        url: oss!("phantom/solar-eclipse.webp"),
    },
];

const FIERCE_X_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-CDKCqxhs.webp",
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/white-CExDBJvE.webp",
    },
    MouseColorVariant {
        id: "gray",
        label: "Gray",
        swatch: 0x80848e,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/gray-DeUg3Pt1.webp",
    },
];

const ARC01_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "red",
        label: "Bordeaux Red",
        swatch: 0xa36079,
        url: oss!("arc01/red.webp"),
    },
    MouseColorVariant {
        id: "blue",
        label: "Sky Blue",
        swatch: 0xb9c6e8,
        url: oss!("arc01/blue.webp"),
    },
    MouseColorVariant {
        id: "purple",
        label: "Night Purple",
        swatch: 0x453561,
        url: oss!("arc01/purple.webp"),
    },
    MouseColorVariant {
        id: "silver",
        label: "Silver",
        swatch: 0x929292,
        url: oss!("arc01/silver.webp"),
    },
    MouseColorVariant {
        id: "pink",
        label: "Pink",
        swatch: 0xecbbce,
        url: oss!("arc01/pink.webp"),
    },
];

const MADR_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/black-DCbDiXsF.webp",
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: "https://bpcdn.atkgear.com/hub-v3/production/3.2.36/static/white-mYWaqE2h.webp",
    },
];

const R1_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: x1::BLACK,
        url: oss!("r1/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: x1::WHITE,
        url: oss!("r1/white.webp"),
    },
    MouseColorVariant {
        id: "orange",
        label: "Orange",
        swatch: paint::R1_ORANGE,
        url: oss!("r1/orange.webp"),
    },
    MouseColorVariant {
        id: "purple",
        label: "Purple",
        swatch: paint::R1_PURPLE,
        url: oss!("r1/purple.webp"),
    },
    MouseColorVariant {
        id: "pink",
        label: "Sakura Pink",
        swatch: paint::R1_PINK,
        url: oss!("r1/sakura-pink.webp"),
    },
    MouseColorVariant {
        id: "yellow",
        label: "Yellow",
        swatch: paint::R1_YELLOW,
        url: oss!("r1/yellow.webp"),
    },
];

const V3_VARIANTS: &[MouseColorVariant] = &[
    MouseColorVariant {
        id: "black",
        label: "Black",
        swatch: 0x1e222b,
        url: oss!("v3/black.webp"),
    },
    MouseColorVariant {
        id: "white",
        label: "White",
        swatch: 0xeceef2,
        url: oss!("v3/white.webp"),
    },
    MouseColorVariant {
        id: "blue",
        label: "Blue",
        swatch: 0x4f83d1,
        url: oss!("v3/blue.webp"),
    },
    MouseColorVariant {
        id: "purple",
        label: "Purple",
        swatch: 0x7a5ea8,
        url: oss!("v3/purple.webp"),
    },
    MouseColorVariant {
        id: "pink",
        label: "Pink",
        swatch: 0xf0b2c4,
        url: oss!("v3/pink.webp"),
    },
];

fn series_info(model_name: &str) -> Option<(&'static str, &'static [MouseColorVariant])> {
    let lower = model_name.to_ascii_lowercase();
    let compact: String = lower
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let is_v2 = lower.contains("2.0") || lower.contains("v2") || lower.contains("v3");

    if compact.contains("g502") {
        if compact.contains("g502x") {
            Some(("g502-x", G502_X_VARIANTS))
        } else {
            Some(("g502-hero", G502_HERO_VARIANTS))
        }
    } else if lower.contains("a9") {
        if lower.contains("mag") {
            Some(("a9-mag", A9_MAG_VARIANTS))
        } else if lower.contains("sprigatito") {
            Some(("a9", A9_SPRIGATITO_VARIANTS))
        } else if lower.contains("wireless charging") {
            Some(("a9", A9_GOLD_VARIANTS))
        } else if lower.contains("a9 se 3.0") || lower.contains("a9 2.0 nk") {
            Some(("a9", A9_WHITE_FIRST_VARIANTS))
        } else {
            Some(("a9", A9_VARIANTS))
        }
    } else if lower.contains("x1") {
        if is_v2 || lower.contains("extreme") || lower.contains("gt") || lower.contains("air") {
            Some(("x1-v2", X1_V2_VARIANTS))
        } else {
            Some(("x1", X1_V1_VARIANTS))
        }
    } else if lower.contains("f1") {
        if is_v2
            || lower.contains("extreme")
            || lower.contains("ultimate")
            || lower.contains("leviatan")
        {
            Some(("f1-v2", F1_V2_VARIANTS))
        } else {
            Some(("f1", F1_V1_VARIANTS))
        }
    } else if lower.contains("z1") {
        Some(if is_v2 {
            ("z1-v2", Z1_V2_VARIANTS)
        } else {
            ("z1", Z1_V1_VARIANTS)
        })
    } else if lower.contains("u2") {
        Some(if is_v2 {
            ("u2-v2", U2_V2_VARIANTS)
        } else {
            ("u2", U2_V1_VARIANTS)
        })
    } else if lower.contains("y9") {
        Some(("y9", Y9_VARIANTS))
    } else if lower.contains("zero") {
        Some(("zero", ZERO_VARIANTS))
    } else if lower.contains("duckbill") {
        Some(("duckbill", DUCKBILL_VARIANTS))
    } else if lower.contains("ghost") {
        Some(("ghost", GHOST_VARIANTS))
    } else if lower.contains("phantom") {
        Some(("phantom", PHANTOM_VARIANTS))
    } else if lower.contains("fierce") {
        Some(("fierce-x", FIERCE_X_VARIANTS))
    } else if lower.contains("arc 01") || lower.contains("arc01") {
        Some(("arc01", ARC01_VARIANTS))
    } else if lower.contains("mad r") || lower.contains("madr") {
        Some(("madr", MADR_VARIANTS))
    } else if lower.contains("r1") {
        Some(("r1", R1_VARIANTS))
    } else if lower.contains("v3") {
        Some(("v3", V3_VARIANTS))
    } else {
        None
    }
}

/// All available official colorways for `model_name`.
pub fn color_variants(model_name: &str) -> &'static [MouseColorVariant] {
    series_info(model_name).map(|(_, v)| v).unwrap_or(&[])
}

/// Resolve a `(model_name, optional_color_id)` pair to `(cache_key, variant)`.
pub fn resolve_variant(
    model_name: &str,
    preferred_color: Option<&str>,
) -> Option<(String, &'static MouseColorVariant)> {
    let (series, variants) = series_info(model_name)?;
    let chosen = preferred_color
        .and_then(|cid| variants.iter().find(|v| v.id == cid))
        .or_else(|| variants.first())?;
    Some((format!("{series}-{}", chosen.id), chosen))
}

fn is_valid_webp(bytes: &[u8]) -> bool {
    bytes.len() > 1024 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

fn is_valid_png(bytes: &[u8]) -> bool {
    bytes.len() > 512 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
}

/// Permanent v2 disk cache path storing the pre-defringed, Lanczos3 2x PNG.
fn disk_cache_path(key: &str) -> Option<PathBuf> {
    Some(cache_dir("mouse-images")?.join(format!("{key}-v2.png")))
}

fn decode_png_to_render_image(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let dyn_img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let mut bgra = dyn_img.to_rgba8();
    for px in bgra.pixels_mut() {
        px.0.swap(0, 2); // RGBA -> BGRA for GPUI RenderImage
    }
    Some(Arc::new(RenderImage::new([Frame::new(bgra)])))
}

fn read_cached_png(key: &str) -> Option<Arc<RenderImage>> {
    let path = disk_cache_path(key)?;
    let bytes = fs::read(path).ok()?;
    if !is_valid_png(&bytes) {
        return None;
    }
    decode_png_to_render_image(&bytes)
}

/// Remove studio white-matte fringe around cutout edges and downscale via
/// premultiplied-alpha Lanczos3 to crisp 2x UI resolution (max height 480px),
/// eliminating both white halos and GPU non-mipmapped jagged aliasing.
fn process_webp_to_clean_png(webp_bytes: &[u8]) -> Option<Vec<u8>> {
    let dyn_img = image::load_from_memory_with_format(webp_bytes, image::ImageFormat::WebP).ok()?;
    let mut rgba = dyn_img.to_rgba8();
    defringe_and_bleed_edges(&mut rgba);

    let (w, h) = rgba.dimensions();
    const TARGET_MAX_H: u32 = 480;
    let final_rgba = if h > TARGET_MAX_H {
        let new_h = TARGET_MAX_H;
        let new_w = ((w as f64 * new_h as f64 / h as f64).round() as u32).max(1);
        resize_premultiplied(rgba, new_w, new_h)
    } else {
        rgba
    };

    let mut png_bytes = Vec::with_capacity(96 * 1024);
    final_rgba
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .ok()?;
    Some(png_bytes)
}

/// Replace white-matted edge RGB values with the true opaque interior color of
/// the mouse shell (preserves white/silver mice untouched while completely
/// eliminating white halos on dark/colored mice).
fn defringe_and_bleed_edges(img: &mut RgbaImage) {
    let (w, h) = img.dimensions();
    let orig = img.clone();

    let mut near_transparent = vec![false; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            if orig.get_pixel(x, y)[3] < 200 {
                continue;
            }
            let y0 = y.saturating_sub(2);
            let y1 = (y + 2).min(h - 1);
            let x0 = x.saturating_sub(2);
            let x1 = (x + 2).min(w - 1);
            'check: for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if orig.get_pixel(nx, ny)[3] < 200 {
                        near_transparent[(y * w + x) as usize] = true;
                        break 'check;
                    }
                }
            }
        }
    }

    for y in 0..h {
        for x in 0..w {
            let p = *orig.get_pixel(x, y);
            let a = p[3];

            if a < 18 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
                continue;
            }

            let idx = (y * w + x) as usize;
            if a >= 252 && !near_transparent[idx] {
                continue;
            }

            let y0 = y.saturating_sub(5);
            let y1 = (y + 5).min(h - 1);
            let x0 = x.saturating_sub(5);
            let x1 = (x + 5).min(w - 1);

            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            let mut sw = 0.0f32;

            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let np = orig.get_pixel(nx, ny);
                    if np[3] >= 250 && !near_transparent[(ny * w + nx) as usize] {
                        let dx = nx as f32 - x as f32;
                        let dy = ny as f32 - y as f32;
                        let wgt = 1.0 / (1.0 + dx * dx + dy * dy);
                        sr += np[0] as f32 * wgt;
                        sg += np[1] as f32 * wgt;
                        sb += np[2] as f32 * wgt;
                        sw += wgt;
                    }
                }
            }

            if sw == 0.0 {
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let np = orig.get_pixel(nx, ny);
                        if np[3] >= 245 {
                            let dx = nx as f32 - x as f32;
                            let dy = ny as f32 - y as f32;
                            let wgt = 1.0 / (1.0 + dx * dx + dy * dy);
                            sr += np[0] as f32 * wgt;
                            sg += np[1] as f32 * wgt;
                            sb += np[2] as f32 * wgt;
                            sw += wgt;
                        }
                    }
                }
            }

            if sw <= 0.0 {
                continue;
            }

            let ir = (sr / sw).clamp(0.0, 255.0);
            let ig = (sg / sw).clamp(0.0, 255.0);
            let ib = (sb / sw).clamp(0.0, 255.0);

            if a < 252 {
                let t = ((a as f32 - 18.0) / (252.0 - 18.0)).clamp(0.0, 1.0);
                let smooth_a = (t.powf(1.15) * 255.0).round().clamp(0.0, 255.0) as u8;
                img.put_pixel(
                    x,
                    y,
                    image::Rgba([
                        ir.round() as u8,
                        ig.round() as u8,
                        ib.round() as u8,
                        smooth_a,
                    ]),
                );
            } else {
                let px_luma = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                let in_luma = 0.299 * ir + 0.587 * ig + 0.114 * ib;
                if px_luma > in_luma + 22.0 {
                    img.put_pixel(
                        x,
                        y,
                        image::Rgba([ir.round() as u8, ig.round() as u8, ib.round() as u8, a]),
                    );
                }
            }
        }
    }
}

/// Downscale in premultiplied alpha space in-place (avoiding a full extra image clone)
/// so transparent pixels never bleed color into opaque borders, then un-premultiply cleanly.
fn resize_premultiplied(mut premul: RgbaImage, new_w: u32, new_h: u32) -> RgbaImage {
    for p in premul.pixels_mut() {
        let a = p[3] as f32 / 255.0;
        p[0] = (p[0] as f32 * a).round().clamp(0.0, 255.0) as u8;
        p[1] = (p[1] as f32 * a).round().clamp(0.0, 255.0) as u8;
        p[2] = (p[2] as f32 * a).round().clamp(0.0, 255.0) as u8;
    }
    let mut resized = image::imageops::resize(&premul, new_w, new_h, FilterType::Lanczos3);
    for p in resized.pixels_mut() {
        let a = p[3];
        if a == 0 {
            p[0] = 0;
            p[1] = 0;
            p[2] = 0;
        } else if a < 255 {
            let inv = 255.0 / a as f32;
            p[0] = (p[0] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            p[1] = (p[1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
            p[2] = (p[2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
        }
    }
    resized
}

fn load_or_download_and_cache(key: &str, url: &str) -> Option<Arc<RenderImage>> {
    if let Some(img) = read_cached_png(key) {
        return Some(img);
    }
    let raw_webp = fetch_bytes(
        url,
        Some("image/webp,image/*,*/*;q=0.8"),
        MAX_IMAGE_BYTES,
        is_valid_webp,
    )?;
    let png_bytes = process_webp_to_clean_png(&raw_webp)?;

    if let Some(path) = disk_cache_path(key) {
        write_file_atomic(&path, &png_bytes);
    }

    decode_png_to_render_image(&png_bytes)
}

const RETRY_COOLDOWN: Duration = Duration::from_secs(12);
const MAX_RETRIES: u8 = 4;
const MAX_CACHED_IMAGES: usize = 6;

pub struct MouseImageCache {
    loaded: HashMap<String, (Arc<RenderImage>, u64)>,
    access_seq: u64,
    evicted: Vec<Arc<RenderImage>>,
    in_flight: HashSet<String>,
    retry_after: HashMap<String, (Instant, u8)>,
    tx: Sender<(String, Option<Arc<RenderImage>>)>,
    rx: Receiver<(String, Option<Arc<RenderImage>>)>,
}

impl MouseImageCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            loaded: HashMap::new(),
            access_seq: 0,
            evicted: Vec::new(),
            in_flight: HashSet::new(),
            retry_after: HashMap::new(),
            tx,
            rx,
        }
    }

    /// Allow previously failed downloads to retry immediately (e.g. on manual rescan).
    pub fn reset_failures(&mut self) {
        self.retry_after.clear();
    }

    /// Evict all decoded 2D images when closing the last window to tray.
    pub fn clear_for_tray(&mut self) {
        self.loaded.clear();
        self.evicted.clear();
    }

    /// Drain evicted GPU images so the active window can call `window.drop_image`.
    pub fn drain_evicted(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.evicted)
    }

    pub fn has_evicted(&self) -> bool {
        !self.evicted.is_empty()
    }

    pub fn has_in_flight(&self) -> bool {
        !self.in_flight.is_empty()
    }

    fn insert_lru(&mut self, key: String, img: Arc<RenderImage>) {
        self.access_seq = self.access_seq.wrapping_add(1);
        let seq = self.access_seq;
        if let Some((old, _)) = self.loaded.insert(key, (img, seq)) {
            self.evicted.push(old);
        }
        while self.loaded.len() > MAX_CACHED_IMAGES {
            if let Some(oldest) = self
                .loaded
                .iter()
                .min_by_key(|(_, (_, s))| *s)
                .map(|(k, _)| k.clone())
            {
                if let Some((old, _)) = self.loaded.remove(&oldest) {
                    self.evicted.push(old);
                }
            } else {
                break;
            }
        }
    }

    /// Ensure the product render for `(model_name, preferred_color)` is loaded
    /// from memory, or queued for background disk-cache decode / download.
    pub fn ensure(&mut self, model_name: &str, preferred_color: Option<&str>) {
        let Some((key, variant)) = resolve_variant(model_name, preferred_color) else {
            return;
        };
        if variant.url.is_empty() {
            return;
        }
        if let Some((_, seq)) = self.loaded.get_mut(&key) {
            self.access_seq = self.access_seq.wrapping_add(1);
            *seq = self.access_seq;
            return;
        }
        if self.in_flight.contains(&key) {
            return;
        }
        if let Some(&(until, attempts)) = self.retry_after.get(&key)
            && (attempts >= MAX_RETRIES || Instant::now() < until)
        {
            return;
        }

        let url_owned = variant.url.to_string();
        self.in_flight.insert(key.clone());
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name(format!("gearapp-img-{key}"))
            .spawn(move || {
                let res = load_or_download_and_cache(&key, &url_owned);
                let _ = tx.send((key, res));
            })
            .ok();
    }

    /// Drain completed background downloads into memory. Returns `true` if any new image arrived.
    pub fn drain_completed(&mut self) -> bool {
        let mut changed = false;
        while let Ok((key, res)) = self.rx.try_recv() {
            self.in_flight.remove(&key);
            if let Some(img) = res {
                self.retry_after.remove(&key);
                self.insert_lru(key, img);
                changed = true;
            } else {
                let attempts = self
                    .retry_after
                    .get(&key)
                    .map(|&(_, n)| n.saturating_add(1))
                    .unwrap_or(1);
                self.retry_after
                    .insert(key, (Instant::now() + RETRY_COOLDOWN, attempts));
            }
        }
        changed
    }

    /// Returns `true` if any previously failed image download is due for a retry.
    pub fn has_due_retry(&self) -> bool {
        let now = Instant::now();
        self.retry_after
            .values()
            .any(|&(until, attempts)| attempts < MAX_RETRIES && now >= until)
    }

    /// Look up the already-cached pre-decoded `Arc<RenderImage>` for `(model_name, preferred_color)`.
    pub fn get(&self, model_name: &str, preferred_color: Option<&str>) -> Option<Arc<RenderImage>> {
        let (key, _) = resolve_variant(model_name, preferred_color)?;
        self.loaded.get(&key).map(|(img, _)| img.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_official_renders_and_colorways_for_atk_models() {
        assert_eq!(
            resolve_variant("ATK A9 Pro Max 2.0 NK", None).map(|(k, _)| k),
            Some("a9-black".into())
        );
        assert_eq!(
            resolve_variant("ATK A9 Pro Max 2.0 NK", Some("white")).map(|(k, _)| k),
            Some("a9-white".into())
        );
        assert_eq!(
            resolve_variant("ATK A9 Pro Max 2.0 NK", Some("rose-red")).map(|(k, _)| k),
            Some("a9-rose-red".into())
        );
        assert_eq!(
            resolve_variant("ATK X1 Ultra Max 2.0", Some("metal-red")).map(|(k, _)| k),
            Some("x1-v2-metal-red".into())
        );
        assert!(color_variants("ATK A9 Pro Max 2.0 NK").len() >= 3);
        assert!(color_variants("ATK X1 Ultra Max 2.0").len() >= 3);
        assert_eq!(color_variants("Logitech G502 X").len(), 2);
        assert_eq!(color_variants("Logitech G502 HERO").len(), 1);
    }

    #[test]
    fn defringe_removes_white_halo_on_dark_edge() {
        let mut img = RgbaImage::from_pixel(24, 24, image::Rgba([0, 0, 0, 0]));
        for y in 6..18 {
            for x in 6..18 {
                img.put_pixel(x, y, image::Rgba([24, 26, 30, 255]));
            }
        }
        for y in 6..18 {
            img.put_pixel(5, y, image::Rgba([240, 240, 240, 128]));
        }
        defringe_and_bleed_edges(&mut img);
        let edge = img.get_pixel(5, 12);
        assert!(
            edge[0] < 40 && edge[1] < 40 && edge[2] < 40,
            "edge RGB should match dark interior, got {edge:?}"
        );
        assert!(
            edge[3] > 0 && edge[3] < 200,
            "edge alpha should stay smooth, got {}",
            edge[3]
        );
    }
}
