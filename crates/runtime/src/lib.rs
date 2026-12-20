//! Play layouts: pane state, animation, text and input.
//!
//! The crate has no I/O except [`FolderAccessor`], which needs the `std` feature.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod animation;
pub mod layout;
pub mod material;
pub mod math;
pub mod resources;
pub mod text;

use alloc::string::String;
use core::fmt;

pub use animation::{Animation, Binding, PlayMode};
pub use layout::{Horizontal, Layout, Pane, PaneType, Vertical, top_left};
pub use material::{Material, TexMtx};
pub use math::Mtx34;
#[cfg(feature = "std")]
pub use resources::FolderAccessor;
pub use resources::{Accessor, DarcAccessor, MultiAccessor, Resources};
pub use text::{GlyphQuad, LineAlignment, TextParams, TextState, layout_text};

/// Why a runtime object could not be made.
#[derive(Debug, Clone, PartialEq)]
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
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound(name) => write!(f, "{name}: not found"),
            Error::Parse { name, error } if name.is_empty() => write!(f, "{error}"),
            Error::Parse { name, error } => write!(f, "{name}: {error}"),
            Error::NoGroup(name) => write!(f, "{name}: no group to bind to"),
        }
    }
}

impl core::error::Error for Error {}
