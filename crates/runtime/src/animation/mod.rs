//! Animations: curve values, what they drive, and playback.

pub mod curve;
pub mod target;

pub use curve::{KEY_SNAP, evaluate};
pub use target::{apply_material, apply_pane, material_color_byte, pane_color_byte};
