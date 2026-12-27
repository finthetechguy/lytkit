//! Convert layout files to and from PNG and TOML.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod animation;
mod common;
mod font;
mod layout;
mod texture;

use std::fmt;

pub use animation::{animation_from_toml, animation_to_toml, bclan_to_toml, toml_to_bclan};
pub use font::{FontChar, FontExport, bcfnt_to_pngs, font_to_pngs, format_char_list};
pub use layout::{bclyt_to_toml, layout_from_toml, layout_to_toml, toml_to_bclyt};
pub use texture::{
    bclim_to_png, decode_png, encode_png, format_from_name, format_name, loses_colour,
    pixel_format, png_to_bclim, png_to_bflim, png_to_texture, replace_bclim, replace_texture,
    texture_formats, texture_to_png,
};

/// Why a conversion failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A layout or texture container error.
    Format(lytkit_format::Error),
    /// A texture pixel encoding or decoding error.
    Texture(lytkit_texture::Error),
    /// PNG data could not be read or written.
    Png(String),
    /// TOML text could not be read or written.
    Toml(String),
    /// A TOML value could not be converted back into a binary structure.
    InvalidToml(String),
    /// A font could not be exported.
    InvalidFont(String),
    /// Image dimensions do not fit in a texture header.
    InvalidSize {
        /// Width in pixels.
        width: usize,
        /// Height in pixels.
        height: usize,
    },
    /// A file holds something this conversion does not cover.
    Unsupported(String),
    /// The image buffer is shorter than `width * height * 4`.
    ShortImage {
        /// Bytes needed.
        need: usize,
        /// Bytes given.
        have: usize,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Format(e) => write!(f, "{e}"),
            Error::Texture(e) => write!(f, "{e}"),
            Error::Png(msg) => write!(f, "PNG {msg}"),
            Error::Toml(msg) => write!(f, "TOML {msg}"),
            Error::InvalidToml(msg) => write!(f, "invalid TOML: {msg}"),
            Error::InvalidFont(msg) => write!(f, "invalid font: {msg}"),
            Error::InvalidSize { width, height } => {
                write!(f, "image size {width}x{height} does not fit in u16")
            }
            Error::Unsupported(what) => write!(f, "unsupported {what}"),
            Error::ShortImage { need, have } => {
                write!(f, "image needs {need} bytes but only {have} were given")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Format(e) => Some(e),
            Error::Texture(e) => Some(e),
            _ => None,
        }
    }
}

impl From<lytkit_format::Error> for Error {
    fn from(e: lytkit_format::Error) -> Self {
        Error::Format(e)
    }
}

impl From<lytkit_texture::Error> for Error {
    fn from(e: lytkit_texture::Error) -> Self {
        Error::Texture(e)
    }
}

/// Writes a document as TOML text.
fn to_toml(doc: &impl serde::Serialize) -> Result<String, Error> {
    toml::to_string_pretty(doc).map_err(|e| Error::Toml(format!("encode failed: {e}")))
}

/// Parses a document from TOML text.
fn from_toml<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, Error> {
    toml::from_str(text).map_err(|e| Error::Toml(format!("decode failed: {e}")))
}
