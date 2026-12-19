//! GearApp Studio UI layer:
//! - `kit`: device-agnostic design tokens, motion, rolling readouts, controls, sections, modal chrome
//! - `state`: UI tool/dialog/selection/slider state
//! - `shell`: app chrome, device rail, workspace layout, banners, and toast overlay
//! - `mouse`: mouse stage visuals (3D orbit + SVG art) and inspectors
//! - `keyboard`: keyboard layout geometry, live RGB preview, 2.5D board, switch lab, and inspectors
//! - `modals`: settings page, device info, disabled keys, explainers, walkthrough tour, and action picker

pub mod keyboard;
pub mod kit;
pub mod modals;
pub mod mouse;
pub mod shell;
pub mod state;
