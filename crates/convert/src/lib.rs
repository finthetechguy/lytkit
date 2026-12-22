//! Convert layout files to and from PNG and TOML.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

pub mod animation;
pub mod common;
pub mod font;
pub mod layout;
pub mod texture;

use std::fmt;

pub use animation::{animation_from_toml, animation_to_toml, bclan_to_toml, toml_to_bclan};
pub use font::{FontChar, FontExport, bcfnt_to_pngs, font_to_pngs, format_char_list};
pub use layout::{bclyt_to_toml, layout_from_toml, layout_to_toml, toml_to_bclyt};
pub use texture::{
    bclim_to_png, decode_png, encode_png, format_from_name, format_name, png_to_bclim,
    png_to_texture, replace_bclim, replace_texture, texture_to_png,
};

/// Why a conversion failed.
#[derive(Debug)]
pub enum Error {
    /// A layout or texture container error.
    Format(lytkit_format::Error),
    /// A texture pixel encoding or decoding error.
    Texture(lytkit_texture::Error),
    /// A PNG decoding error.
    PngDecode(png::DecodingError),
    /// A PNG encoding error.
    PngEncode(png::EncodingError),
    /// A TOML serialization error.
    TomlEncode(toml::ser::Error),
    /// A TOML parsing error.
    TomlDecode(toml::de::Error),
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
    /// The PNG colour layout is not supported.
    UnsupportedColor {
        /// Colour type after decoding transforms.
        color_type: png::ColorType,
        /// Bit depth after decoding transforms.
        bit_depth: png::BitDepth,
    },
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
            Error::PngDecode(e) => write!(f, "PNG decode failed: {e}"),
            Error::PngEncode(e) => write!(f, "PNG encode failed: {e}"),
            Error::TomlEncode(e) => write!(f, "TOML encode failed: {e}"),
            Error::TomlDecode(e) => write!(f, "TOML decode failed: {e}"),
            Error::InvalidToml(msg) => write!(f, "invalid TOML: {msg}"),
            Error::InvalidFont(msg) => write!(f, "invalid font: {msg}"),
            Error::InvalidSize { width, height } => {
                write!(f, "image size {width}x{height} does not fit in u16")
            }
            Error::UnsupportedColor {
                color_type,
                bit_depth,
            } => write!(
                f,
                "unsupported PNG colour {color_type:?} with bit depth {bit_depth:?}"
            ),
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
            Error::PngDecode(e) => Some(e),
            Error::PngEncode(e) => Some(e),
            Error::TomlEncode(e) => Some(e),
            Error::TomlDecode(e) => Some(e),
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

impl From<png::DecodingError> for Error {
    fn from(e: png::DecodingError) -> Self {
        Error::PngDecode(e)
    }
}

impl From<png::EncodingError> for Error {
    fn from(e: png::EncodingError) -> Self {
        Error::PngEncode(e)
    }
}

impl From<toml::ser::Error> for Error {
    fn from(e: toml::ser::Error) -> Self {
        Error::TomlEncode(e)
    }
}

impl From<toml::de::Error> for Error {
    fn from(e: toml::de::Error) -> Self {
        Error::TomlDecode(e)
    }
}
