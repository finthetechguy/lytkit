//! Decoding tiled GPU pixels into RGBA8 rows.
//!
//! The colour formats keep red in the high bits: RGBA8 is stored as A, B, G, R bytes, and the 16-bit
//! formats put red at the top of a little-endian `u16`. Luminance fills R, G and B, and alpha-only formats
//! decode as white with that alpha.

use alloc::vec;
use alloc::vec::Vec;

use lytkit_format::TextureFormat;

use crate::Error;
use crate::tile::{image_len, padded_size, walk};

/// An image of RGBA8 pixels, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Pixels as R, G, B, A bytes, `width * height * 4` long.
    pub pixels: Vec<u8>,
}

impl Image {
    /// A transparent black image.
    pub fn new(width: usize, height: usize) -> Self {
        Image {
            width,
            height,
            pixels: vec![0; width * height * 4],
        }
    }

    /// The pixel at `x`, `y`.
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    /// Sets the pixel at `x`, `y`.
    pub fn set_pixel(&mut self, x: usize, y: usize, rgba: [u8; 4]) {
        let i = (y * self.width + x) * 4;
        self.pixels[i..i + 4].copy_from_slice(&rgba);
    }
}

/// Bits per pixel of a format, or an error for one that is not known.
pub fn bits_per_pixel(format: TextureFormat) -> Result<usize, Error> {
    format.bits_per_pixel().ok_or(Error::Format(format))
}

/// Byte length of the stored image for a texture of `width` × `height`.
pub fn stored_len(width: usize, height: usize, format: TextureFormat) -> Result<usize, Error> {
    let (w, h) = padded_size(width, height, format);
    Ok(image_len(w, h, bits_per_pixel(format)?))
}

/// Decodes the stored image of a `width` × `height` texture and crops away the padding.
pub fn decode(
    data: &[u8],
    width: usize,
    height: usize,
    format: TextureFormat,
) -> Result<Image, Error> {
    let (pw, ph) = padded_size(width, height, format);
    let need = stored_len(width, height, format)?;
    if data.len() < need {
        return Err(Error::Short {
            need,
            have: data.len(),
        });
    }
    let mut image = Image::new(width, height);
    if matches!(format, TextureFormat::Etc1 | TextureFormat::Etc1A4) {
        crate::etc1::decode_into(data, pw, ph, format == TextureFormat::Etc1A4, &mut image);
        return Ok(image);
    }
    let bits = bits_per_pixel(format)?;
    walk(pw, ph, |stored, x, y| {
        if x < width && y < height {
            image.set_pixel(x, y, decode_pixel(data, stored, bits, format));
        }
    });
    Ok(image)
}

/// The format for a value in GPU numbering, as font sheets store it.
pub fn gpu_format(v: u16) -> TextureFormat {
    use TextureFormat::*;
    match v {
        0 => Rgba8,
        1 => Rgb8,
        2 => Rgba5551,
        3 => Rgb565,
        4 => Rgba4,
        5 => La8,
        6 => HiLo8,
        7 => L8,
        8 => A8,
        9 => La4,
        10 => L4,
        11 => A4,
        12 => Etc1,
        13 => Etc1A4,
        v => Other(u32::from(v)),
    }
}

/// Decodes a texture file's image.
pub fn decode_texture(texture: &lytkit_format::Texture) -> Result<Image, Error> {
    if let Some(surface) = texture.gx2() {
        return crate::gx2::decode(&texture.data, texture.width, texture.height, surface);
    }
    decode(
        &texture.data,
        usize::from(texture.width),
        usize::from(texture.height),
        texture.format,
    )
}

fn decode_pixel(data: &[u8], index: usize, bits: usize, format: TextureFormat) -> [u8; 4] {
    use TextureFormat::*;
    let at = index * bits / 8;
    let byte = |i: usize| data[at + i];
    let half = || u16::from_le_bytes([byte(0), byte(1)]);
    let nibble = || data[index / 2] >> (index % 2 * 4) & 0xf;
    match format {
        Rgba8 => [byte(3), byte(2), byte(1), byte(0)],
        Rgb8 => [byte(2), byte(1), byte(0), 0xff],
        Rgba5551 => {
            let v = half();
            [
                expand5(v >> 11),
                expand5(v >> 6),
                expand5(v >> 1),
                if v & 1 != 0 { 0xff } else { 0 },
            ]
        }
        Rgb565 => {
            let v = half();
            [expand5(v >> 11), expand6(v >> 5), expand5(v), 0xff]
        }
        Rgba4 => {
            let v = half();
            [
                expand4(v >> 12),
                expand4(v >> 8),
                expand4(v >> 4),
                expand4(v),
            ]
        }
        La8 => [byte(1), byte(1), byte(1), byte(0)],
        HiLo8 => [byte(1), byte(0), 0, 0xff],
        L8 => [byte(0), byte(0), byte(0), 0xff],
        A8 => [0xff, 0xff, 0xff, byte(0)],
        La4 => {
            let l = expand4(u16::from(byte(0) >> 4));
            [l, l, l, expand4(u16::from(byte(0)))]
        }
        L4 => {
            let l = expand4(u16::from(nibble()));
            [l, l, l, 0xff]
        }
        A4 => [0xff, 0xff, 0xff, expand4(u16::from(nibble()))],
        Etc1 | Etc1A4 | Other(_) => [0; 4],
    }
}

/// Widens the low 4 bits of `v` to 8 bits.
pub(crate) fn expand4(v: u16) -> u8 {
    let v = (v & 0xf) as u8;
    v << 4 | v
}

/// Widens the low 5 bits of `v` to 8 bits.
pub(crate) fn expand5(v: u16) -> u8 {
    let v = (v & 0x1f) as u8;
    v << 3 | v >> 2
}

/// Widens the low 6 bits of `v` to 8 bits.
pub(crate) fn expand6(v: u16) -> u8 {
    let v = (v & 0x3f) as u8;
    v << 2 | v >> 4
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tile::tile;
    use TextureFormat::*;

    /// Tiles one stored value per pixel for an 8×8 image whose top-left pixel is `first`.
    fn one_pixel(format: TextureFormat, first: &[u8]) -> [u8; 4] {
        let bits = format.bits_per_pixel().unwrap();
        let mut rows = vec![0u8; image_len(8, 8, bits)];
        rows[..first.len()].copy_from_slice(first);
        let stored = tile(&rows, 8, 8, bits).unwrap();
        decode(&stored, 1, 1, format).unwrap().pixel(0, 0)
    }

    #[test]
    fn channel_order() {
        assert_eq!(
            one_pixel(Rgba8, &[0x44, 0x33, 0x22, 0x11]),
            [0x11, 0x22, 0x33, 0x44]
        );
        assert_eq!(
            one_pixel(Rgb8, &[0x33, 0x22, 0x11]),
            [0x11, 0x22, 0x33, 0xff]
        );
        // Red only, in the high bits.
        assert_eq!(
            one_pixel(Rgb565, &0xf800u16.to_le_bytes()),
            [0xff, 0, 0, 0xff]
        );
        assert_eq!(
            one_pixel(Rgb565, &0x07e0u16.to_le_bytes()),
            [0, 0xff, 0, 0xff]
        );
        assert_eq!(
            one_pixel(Rgb565, &0x001fu16.to_le_bytes()),
            [0, 0, 0xff, 0xff]
        );
        assert_eq!(
            one_pixel(Rgba4, &0x1234u16.to_le_bytes()),
            [0x11, 0x22, 0x33, 0x44]
        );
        assert_eq!(
            one_pixel(Rgba5551, &0xf801u16.to_le_bytes()),
            [0xff, 0, 0, 0xff]
        );
        assert_eq!(
            one_pixel(Rgba5551, &0x003eu16.to_le_bytes()),
            [0, 0, 0xff, 0]
        );
    }

    #[test]
    fn luminance_and_alpha() {
        assert_eq!(one_pixel(La8, &[0x80, 0x40]), [0x40, 0x40, 0x40, 0x80]);
        assert_eq!(one_pixel(HiLo8, &[0x12, 0x34]), [0x34, 0x12, 0, 0xff]);
        assert_eq!(one_pixel(L8, &[0x7f]), [0x7f, 0x7f, 0x7f, 0xff]);
        assert_eq!(one_pixel(A8, &[0x7f]), [0xff, 0xff, 0xff, 0x7f]);
        assert_eq!(one_pixel(La4, &[0x3c]), [0x33, 0x33, 0x33, 0xcc]);
        assert_eq!(one_pixel(L4, &[0xa5]), [0x55, 0x55, 0x55, 0xff]);
        assert_eq!(one_pixel(A4, &[0xa5]), [0xff, 0xff, 0xff, 0x55]);
    }

    #[test]
    fn crops_padding() {
        // A 4×36 texture is stored at 8×64.
        let bits = 8;
        let mut rows = vec![0u8; image_len(8, 64, bits)];
        rows[35 * 8 + 3] = 0x99;
        rows[36 * 8] = 0x11;
        let stored = tile(&rows, 8, 64, bits).unwrap();
        let image = decode(&stored, 4, 36, L8).unwrap();
        assert_eq!((image.width, image.height), (4, 36));
        assert_eq!(image.pixels.len(), 4 * 36 * 4);
        assert_eq!(image.pixel(3, 35), [0x99, 0x99, 0x99, 0xff]);
        assert!(image.pixels.chunks(4).all(|p| p[0] != 0x11));
    }

    #[test]
    fn errors() {
        assert_eq!(
            decode(&[0; 63], 8, 8, L8),
            Err(Error::Short { need: 64, have: 63 })
        );
        assert_eq!(
            decode(&[0; 64], 8, 8, Other(77)),
            Err(Error::Format(Other(77)))
        );
    }

    #[test]
    fn gpu_numbering() {
        assert_eq!(gpu_format(0), Rgba8);
        assert_eq!(gpu_format(11), A4);
        assert_eq!(gpu_format(13), Etc1A4);
        assert_eq!(gpu_format(14).bits_per_pixel(), None);
    }

    #[test]
    fn expands_evenly() {
        assert_eq!((expand4(0), expand4(15)), (0, 255));
        assert_eq!((expand5(0), expand5(31), expand5(16)), (0, 255, 132));
        assert_eq!((expand6(0), expand6(63), expand6(32)), (0, 255, 130));
    }
}
