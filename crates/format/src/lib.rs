//! Read and write layout, animation, texture and font files.
//!
//! Parsers never panic on bad input. They return an [`Error`] with the file offset and the path of the
//! structure that failed.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod animation;
pub mod common;
pub mod error;
pub mod font;
pub mod layout;
pub mod reader;
pub mod section;
pub mod text;
pub mod texture;
pub mod types;
pub mod writer;

pub use animation::Animation;
pub use common::{FileHeader, FileId, FileKind, Flavor, identify};
pub use error::{Context, Error, ErrorKind, PathSeg, Result};
pub use font::Font;
pub use layout::Layout;
pub use reader::{Endian, Reader};
pub use section::{RawSection, SectionFile, SectionRef, SectionWriter};
pub use text::FixedName;
pub use texture::{Texture, TextureFormat};
pub use types::{Rgba, TexCoords, Vec2, Vec3};
pub use writer::{Slot, Writer};
