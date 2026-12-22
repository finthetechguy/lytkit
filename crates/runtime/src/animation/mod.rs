//! Animations: curve values, what they drive, and playback.

pub mod curve;
pub mod player;
pub mod target;

pub use curve::{KEY_SNAP, evaluate};
pub use player::{Animation, AnimationId, Binding, PlayMode};
pub use target::{apply_material, apply_pane, material_color_byte, pane_color_byte};
