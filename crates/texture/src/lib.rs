//! Decode and encode GPU texture formats.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod decode;
pub mod encode;
pub mod etc1;
pub mod gx2;
pub mod tile;

use core::fmt;

use lytkit_format::TextureFormat;

pub use decode::{Image, decode, decode_texture, gpu_format};
pub use encode::encode;
pub use tile::{padded_side, padded_size, tile, untile};

/// Why an image could not be converted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A side is not a whole number of tiles.
    Size {
        /// Width in pixels.
        width: usize,
        /// Height in pixels.
        height: usize,
    },
    /// Bits per pixel that are neither 4 nor a multiple of 8.
    Bits(usize),
    /// The data is shorter than the image needs.
    Short {
        /// Bytes needed.
        need: usize,
        /// Bytes given.
        have: usize,
    },
    /// A pixel format that can not be converted.
    Format(TextureFormat),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Size { width, height } => {
                write!(f, "{width}x{height} is not a whole number of 8x8 tiles")
            }
            Error::Bits(bits) => write!(f, "{bits} bits per pixel is not supported"),
            Error::Short { need, have } => {
                write!(f, "image needs {need} bytes but only {have} were given")
            }
            Error::Format(format) => write!(f, "pixel format {format:?} is not supported"),
        }
    }
}

impl core::error::Error for Error {}
