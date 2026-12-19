//! Layer 2 mouse visual asset pipeline: 2D colorway PNGs, encrypted 3D
//! `.gm3d.enc` models, pure-Rust CPU rasterizer, and SDF part hit-testing.

mod fetch;
pub mod images;
pub mod parts;
pub mod render_3d;

pub use images::{MouseImageCache, color_variants, x1};
pub use parts::{
    PART_LEFT_CLICK, PART_RIGHT_CLICK, PART_SCROLL_WHEEL, PART_SIDE_BACK, PART_SIDE_FORWARD,
};
pub use render_3d::{
    MouseMesh3D, MouseModelCache, RenderedMouse3D, SIDE, THREE_QUARTER, TOP, clear_raster_scratch,
    render_mouse_3d_quality, resolve_model_slug,
};
