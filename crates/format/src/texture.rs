//! Texture files (`CLIM`): image bytes, then a footer with the header and an `imag` block.
//!
//! The image is stored in 8×8 tiles at a padded size: each side is the next power of two, and at least 8.
//! Decoding the pixels is the job of the texture crate; this module keeps the bytes as they are.

use alloc::vec::Vec;

use crate::common::{FileHeader, FileKind, Flavor, TEXTURE_FOOTER_SIZE};
use crate::error::{Error, Result};
use crate::reader::{Endian, Reader};
use crate::writer::Writer;

/// Pixel format of a texture, as stored in the `imag` block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureFormat {
    /// 8-bit luminance.
    L8,
    /// 8-bit alpha.
    A8,
    /// 4-bit luminance and 4-bit alpha.
    La4,
    /// 8-bit luminance and 8-bit alpha.
    La8,
    /// Two 8-bit channels.
    HiLo8,
    /// 16-bit colour, 5-6-5.
    Rgb565,
    /// 24-bit colour.
    Rgb8,
    /// 16-bit colour, 5-5-5 with 1-bit alpha.
    Rgba5551,
    /// 16-bit colour, 4 bits per channel.
    Rgba4,
    /// 32-bit colour.
    Rgba8,
    /// ETC1 compressed colour.
    Etc1,
    /// ETC1 compressed colour with 4-bit alpha.
    Etc1A4,
    /// 4-bit luminance.
    L4,
    /// 4-bit alpha.
    A4,
    /// A value with no known meaning.
    Other(u32),
}

impl TextureFormat {
    /// The format for a stored value.
    pub fn from_u32(v: u32) -> Self {
        use TextureFormat::*;
        match v {
            0 => L8,
            1 => A8,
            2 => La4,
            3 => La8,
            4 => HiLo8,
            5 => Rgb565,
            6 => Rgb8,
            7 => Rgba5551,
            8 => Rgba4,
            9 => Rgba8,
            10 => Etc1,
            11 => Etc1A4,
            12 => L4,
            13 => A4,
            v => Other(v),
        }
    }

    /// The stored value.
    pub fn to_u32(self) -> u32 {
        use TextureFormat::*;
        match self {
            L8 => 0,
            A8 => 1,
            La4 => 2,
            La8 => 3,
            HiLo8 => 4,
            Rgb565 => 5,
            Rgb8 => 6,
            Rgba5551 => 7,
            Rgba4 => 8,
            Rgba8 => 9,
            Etc1 => 10,
            Etc1A4 => 11,
            L4 => 12,
            A4 => 13,
            Other(v) => v,
        }
    }

    /// Bits per pixel, or `None` for an unknown format.
    pub fn bits_per_pixel(self) -> Option<usize> {
        use TextureFormat::*;
        Some(match self {
            L4 | A4 | Etc1 => 4,
            L8 | A8 | La4 | Etc1A4 => 8,
            La8 | HiLo8 | Rgb565 | Rgba5551 | Rgba4 => 16,
            Rgb8 => 24,
            Rgba8 => 32,
            Other(_) => return None,
        })
    }

    /// The smallest stored side: 16 for ETC1 and 8 for every other format.
    pub fn min_side(self) -> usize {
        if self == TextureFormat::Etc1 { 16 } else { 8 }
    }
}

/// The stored size of one side: the next power of two, and at least 8.
fn padded_side(side: u16) -> usize {
    usize::from(side).next_power_of_two().max(8)
}

/// A texture file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture {
    /// The file header from the footer.
    pub header: FileHeader,
    /// The size field of the `imag` block, normally 0x10.
    pub imag_size: u32,
    /// Width in pixels.
    pub width: u16,
    /// Height in pixels.
    pub height: u16,
    /// Pixel format.
    pub format: TextureFormat,
    /// The tiled image bytes.
    pub data: Vec<u8>,
}

/// Wii U image layout from the FLIM footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gx2Surface {
    /// Byte alignment.
    pub alignment: u16,
    /// FLIM pixel format.
    pub format: u8,
    /// GX2 tile mode.
    pub tile_mode: u8,
    /// Bank and pipe selection.
    pub swizzle: u8,
}
impl Texture {
    /// Surface layout for Wii U textures.
    pub fn gx2(&self) -> Option<Gx2Surface> {
        if self.header.magic != *b"FLIM" || self.header.endian != Endian::Big {
            return None;
        }
        let [a, b, format, mode] = self.format.to_u32().to_be_bytes();
        Some(Gx2Surface {
            alignment: u16::from_be_bytes([a, b]),
            format,
            tile_mode: mode & 31,
            swizzle: mode >> 5,
        })
    }
    /// Reads a texture.
    pub fn read(data: &[u8]) -> Result<Texture> {
        let Some(start) = data.len().checked_sub(TEXTURE_FOOTER_SIZE) else {
            return Err(Error::invalid("texture is smaller than its footer", 0));
        };
        let footer = Reader::new(data, Endian::Little).sub(start, TEXTURE_FOOTER_SIZE)?;
        let mut r = footer.clone();
        let magic = if data[start..].starts_with(b"FLIM") {
            *b"FLIM"
        } else {
            FileKind::Texture.magic(Flavor::Ctr)
        };
        let (header, file_size, count) = FileHeader::read(&mut r, magic)?;
        if !header.extra.is_empty() {
            return Err(r.invalid_at(6, "texture header size is not 0x14"));
        }
        if file_size as usize != data.len() {
            return Err(r.invalid_at(0xc, "file size does not match the data"));
        }
        if count != 1 {
            return Err(r.invalid_at(0x10, "texture does not have exactly one block"));
        }
        r.expect_magic(*b"imag")?;
        let imag_size = r.u32()?;
        let width = r.u16()?;
        let height = r.u16()?;
        let format = if r.cafe.is_some() {
            TextureFormat::Other(r.u32()?)
        } else {
            TextureFormat::from_u32(r.u32()?)
        };
        let image_size = r.u32_usize()?;
        if image_size != start {
            return Err(r.invalid_at(
                0x24,
                "image size does not match the bytes before the footer",
            ));
        }
        Ok(Texture {
            header,
            imag_size,
            width,
            height,
            format,
            data: data[..start].to_vec(),
        })
    }

    /// Writes the texture.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut w = Writer::new(self.header.endian);
        w.bytes(&self.data);
        let slots = self.header.write(&mut w)?;
        w.bytes(b"imag");
        w.u32(self.imag_size);
        w.u16(self.width);
        w.u16(self.height);
        w.u32(self.format.to_u32());
        w.u32_usize(self.data.len())?;
        let size = w.pos();
        FileHeader::finish(&mut w, slots, size, 1)?;
        Ok(w.into_inner())
    }

    /// Width and height of the stored image, padded to powers of two and the format's smallest side.
    pub fn padded_size(&self) -> (usize, usize) {
        let min = self.format.min_side();
        (
            padded_side(self.width).max(min),
            padded_side(self.height).max(min),
        )
    }

    /// The image size the format and the padded size call for, or `None` for an unknown format.
    pub fn expected_data_size(&self) -> Option<usize> {
        let (w, h) = self.padded_size();
        Some(w * h * self.format.bits_per_pixel()? / 8)
    }

    /// True if the image bytes are as long as the format and the padded size call for.
    pub fn size_matches_format(&self) -> bool {
        self.expected_data_size() == Some(self.data.len())
    }
}

impl TryFrom<&[u8]> for Texture {
    type Error = Error;

    fn try_from(data: &[u8]) -> Result<Texture> {
        Texture::read(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn sample() -> Texture {
        Texture {
            header: FileHeader {
                magic: *b"CLIM",
                endian: Endian::Little,
                version: 0x0202_0000,
                reserved: 0,
                extra: vec![],
            },
            imag_size: 0x10,
            width: 4,
            height: 36,
            format: TextureFormat::La8,
            data: vec![7; 8 * 64 * 2],
        }
    }

    #[test]
    fn round_trip_and_layout() {
        let tex = sample();
        assert!(tex.size_matches_format());
        assert_eq!(tex.padded_size(), (8, 64));
        let bytes = tex.write().unwrap();
        assert_eq!(bytes.len(), tex.data.len() + TEXTURE_FOOTER_SIZE);
        let footer = &bytes[tex.data.len()..];
        assert_eq!(&footer[..4], b"CLIM");
        assert_eq!(&footer[0xc..0x10], (bytes.len() as u32).to_le_bytes());
        assert_eq!(&footer[0x14..0x18], b"imag");
        assert_eq!(&footer[0x24..], (tex.data.len() as u32).to_le_bytes());
        assert_eq!(Texture::read(&bytes).unwrap(), tex);
        assert_eq!(crate::identify(&bytes).unwrap().kind, FileKind::Texture);
    }

    #[test]
    fn formats() {
        for v in 0..16 {
            assert_eq!(TextureFormat::from_u32(v).to_u32(), v);
        }
        assert_eq!(TextureFormat::Etc1.bits_per_pixel(), Some(4));
        assert_eq!(TextureFormat::Other(99).bits_per_pixel(), None);
        assert_eq!(padded_side(1), 8);
        assert_eq!(padded_side(9), 16);
        assert_eq!(padded_side(256), 256);
    }

    #[test]
    fn bad_footers_are_errors() {
        let bytes = sample().write().unwrap();
        let foot = bytes.len() - TEXTURE_FOOTER_SIZE;
        assert!(Texture::read(&bytes[..10]).is_err());
        assert!(Texture::read(&bytes[1..]).is_err());
        let mut size = bytes.clone();
        size[foot + 0x24] ^= 1;
        assert!(Texture::read(&size).is_err());
        let mut count = bytes.clone();
        count[foot + 0x10] = 2;
        assert!(Texture::read(&count).is_err());
        let mut magic = bytes.clone();
        magic[foot + 0x14] = b'x';
        assert!(Texture::read(&magic).is_err());
    }
}
