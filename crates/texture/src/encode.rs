//! Encoding RGBA8 rows into tiled GPU pixels, the inverse of [`crate::decode()`].
//!
//! Channels are cut to the bits the format keeps. Luminance comes from the red channel. The padding past
//! the image repeats the last column and the last row.

use alloc::vec;
use alloc::vec::Vec;

use lytkit_format::TextureFormat;

use crate::Error;
use crate::decode::{Image, bits_per_pixel};
use crate::tile::{image_len, padded_size, walk};

/// Encodes `image` into the stored bytes of a texture in `format`.
pub fn encode(image: &Image, format: TextureFormat) -> Result<Vec<u8>, Error> {
    let bits = bits_per_pixel(format)?;
    let need = image.width * image.height * 4;
    if image.pixels.len() < need {
        return Err(Error::Short {
            need,
            have: image.pixels.len(),
        });
    }
    let (pw, ph) = padded_size(image.width, image.height, format);
    if image.width == 0 || image.height == 0 {
        return Ok(vec![0; image_len(pw, ph, bits)]);
    }
    if matches!(format, TextureFormat::Etc1 | TextureFormat::Etc1A4) {
        return Ok(crate::etc1::encode_from(
            image,
            pw,
            ph,
            format == TextureFormat::Etc1A4,
        ));
    }
    let mut out = vec![0; image_len(pw, ph, bits)];
    walk(pw, ph, |stored, x, y| {
        let rgba = image.pixel(x.min(image.width - 1), y.min(image.height - 1));
        encode_pixel(&mut out, stored, bits, format, rgba);
    });
    Ok(out)
}

fn encode_pixel(out: &mut [u8], index: usize, bits: usize, format: TextureFormat, rgba: [u8; 4]) {
    use TextureFormat::*;
    let [r, g, b, a] = rgba.map(u16::from);
    let at = index * bits / 8;
    let mut bytes = |v: &[u8]| out[at..at + v.len()].copy_from_slice(v);
    match format {
        Rgba8 => bytes(&[a as u8, b as u8, g as u8, r as u8]),
        Rgb8 => bytes(&[b as u8, g as u8, r as u8]),
        Rgba5551 => bytes(&(r >> 3 << 11 | g >> 3 << 6 | b >> 3 << 1 | a >> 7).to_le_bytes()),
        Rgb565 => bytes(&(r >> 3 << 11 | g >> 2 << 5 | b >> 3).to_le_bytes()),
        Rgba4 => bytes(&(r >> 4 << 12 | g >> 4 << 8 | b >> 4 << 4 | a >> 4).to_le_bytes()),
        La8 => bytes(&[a as u8, r as u8]),
        HiLo8 => bytes(&[g as u8, r as u8]),
        L8 => bytes(&[r as u8]),
        A8 => bytes(&[a as u8]),
        La4 => bytes(&[(r >> 4 << 4 | a >> 4) as u8]),
        L4 | A4 => {
            let v = if format == L4 { r >> 4 } else { a >> 4 } as u8;
            let shift = index % 2 * 4;
            out[index / 2] = out[index / 2] & !(0xf << shift) | v << shift;
        }
        Etc1 | Etc1A4 | Other(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode;
    use TextureFormat::*;

    const FORMATS: [TextureFormat; 12] = [
        Rgba8, Rgb8, Rgba5551, Rgb565, Rgba4, La8, HiLo8, L8, A8, La4, L4, A4,
    ];

    fn sample(width: usize, height: usize) -> Image {
        let mut image = Image::new(width, height);
        for (i, p) in image.pixels.iter_mut().enumerate() {
            *p = (i * 37 + i / 7) as u8;
        }
        image
    }

    #[test]
    fn inverse_of_decode() {
        for format in FORMATS {
            let x = sample(13, 21);
            let once = decode(&encode(&x, format).unwrap(), 13, 21, format).unwrap();
            let stored = encode(&once, format).unwrap();
            let twice = decode(&stored, 13, 21, format).unwrap();
            assert_eq!(twice, once, "{format:?}");
            assert_eq!(encode(&twice, format).unwrap(), stored, "{format:?}");
        }
    }

    #[test]
    fn exact_for_full_formats() {
        let x = sample(8, 8);
        let back = decode(&encode(&x, Rgba8).unwrap(), 8, 8, Rgba8).unwrap();
        assert_eq!(back, x);
    }

    #[test]
    fn pads_with_edges() {
        let mut image = Image::new(3, 2);
        image.set_pixel(2, 0, [9, 9, 9, 9]);
        image.set_pixel(0, 1, [7, 7, 7, 7]);
        image.set_pixel(2, 1, [5, 5, 5, 5]);
        let stored = encode(&image, A8).unwrap();
        let padded = decode(&stored, 8, 8, A8).unwrap();
        assert_eq!(padded.pixel(7, 0)[3], 9);
        assert_eq!(padded.pixel(0, 7)[3], 7);
        assert_eq!(padded.pixel(7, 7)[3], 5);
    }

    #[test]
    fn errors() {
        let image = sample(8, 8);
        assert_eq!(encode(&image, Other(20)), Err(Error::Format(Other(20))));
        let short = Image {
            width: 8,
            height: 8,
            pixels: vec![0; 10],
        };
        assert!(encode(&short, L8).is_err());
        assert_eq!(encode(&Image::new(0, 0), L4).unwrap().len(), 32);
        assert_eq!(encode(&Image::new(0, 0), Etc1).unwrap().len(), 128);
        assert_eq!(encode(&Image::new(0, 0), Etc1A4).unwrap().len(), 64);
    }
}
