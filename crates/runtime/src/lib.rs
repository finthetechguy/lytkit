//! Play layouts: pane state, animation, text and input.
//!
//! The crate has no I/O except [`FolderAccessor`], which needs the `std` feature.
//!
//! # Example
//!
//! ```
//! use lytkit_runtime::{Binding, DarcAccessor, Layout, PlayMode, Resources};
//! # let files = lytkit_testkit::fixtures::all();
//! # let data = files.iter().find(|(n, _)| n == "archive_LZ.bin").map(|(_, d)| d).unwrap();
//!
//! // `data` holds the bytes of an archive.
//! let resources = Resources::new(DarcAccessor::read(data)?);
//! let mut layout = Layout::create(&resources, "layout")?;
//!
//! // Change panes, text, colours and textures.
//! layout.find_pane_mut("W_Window").unwrap().visible = false;
//! layout.find_text_box_mut("T_Text").unwrap().set_text("Ready");
//! layout.find_material_mut("P_Picture").unwrap().white.a = 128;
//! layout.set_texture("P_Picture", 0, "texture_00.bclim");
//!
//! // Play an animation to its end, one update for each displayed frame.
//! let show = layout.create_animation(&resources, "animation", &Binding::default())?;
//! layout.animation_mut(show).unwrap().play_mode(PlayMode::Once);
//! while !layout.update(1.0).contains(&show) {}
//! assert_eq!(layout.find_pane("P_Picture").unwrap().translate.x, 100.0);
//!
//! // Work out the matrices for drawing and hit tests.
//! layout.calculate();
//!
//! layout.destroy_animation(show);
//! resources.release_unused();
//! # Ok::<(), lytkit_runtime::Error>(())
//! ```

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod animation;
pub mod button;
pub mod input;
pub mod layout;
pub mod material;
pub mod math;
pub mod resources;
pub mod stage;
pub mod stereo;
pub mod text;

use alloc::string::String;
use core::fmt;

pub use animation::{Animation, AnimationId, Binding, PlayMode};
pub use button::{
    Button, ButtonAnimation, ButtonEvent, ButtonId, ButtonKeys, ButtonKind, ButtonManager,
    ButtonState, Direction,
};
pub use input::{InputState, Keys};
pub use layout::{Horizontal, Layout, Pane, PaneType, Vertical, top_left};
pub use material::{Material, TexMtx};
pub use math::Mtx34;
#[cfg(feature = "std")]
pub use resources::FolderAccessor;
pub use resources::{Accessor, DarcAccessor, MultiAccessor, Resources};
pub use stage::{LayoutId, Stage};
pub use stereo::{Eye, StereoCamera, StereoView};
pub use text::{GlyphQuad, LineAlignment, TextParams, TextState, layout_text};

/// Why a runtime object could not be made.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Error {
    /// No file has this name.
    NotFound(String),
    /// A file did not parse.
    Parse {
        /// Name of the file.
        name: String,
        /// What went wrong.
        error: lytkit_format::Error,
    },
    /// An animation names groups but the layout has none of them, or a binding names a missing group.
    NoGroup(String),
    /// The stage has no such layout.
    NoLayout,
    /// The layout has no pane of this name.
    NoPane(String),
    /// A layout cannot be attached to itself or to a layout attached to it.
    AttachLoop,
    /// Part expansion exceeded the depth or instance limit.
    PartLimit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(name) => write!(f, "{name}: not found"),
            Error::Parse { name, error } if name.is_empty() => write!(f, "{error}"),
            Error::Parse { name, error } => write!(f, "{name}: {error}"),
            Error::NoGroup(name) => write!(f, "{name}: no group to bind to"),
            Error::NoLayout => write!(f, "no such layout"),
            Error::NoPane(name) => write!(f, "{name}: no such pane"),
            Error::PartLimit => write!(f, "too many nested layout parts"),
            Error::AttachLoop => write!(f, "layouts cannot be attached in a loop"),
        }
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Error::Parse { error, .. } => Some(error),
            _ => None,
        }
    }
}
