//! Decode and encode GPU texture formats.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod tile;

use core::fmt;

pub use tile::{padded_side, padded_size, tile, untile};

/// Why an image could not be converted.
#[derive(Debug, Clone, PartialEq, Eq)]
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
        }
    }
}

impl core::error::Error for Error {}
