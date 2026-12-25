//! GX2 one-dimensional and two-dimensional thin tiles.

use crate::{Error, Image};
use lytkit_format::{TextureFormat, texture::Gx2Surface};

fn element(x: usize, y: usize, n: usize) -> usize {
    let (u, v) = (x & 7, y & 7);
    match n {
        1 => u | ((v & 2) << 2) | ((v & 1) << 4) | ((v & 4) << 3),
        2 => u | (v << 3),
        4 => (u & 3) | ((v & 1) << 2) | ((u & 4) << 1) | ((v & 6) << 3),
        8 => (u & 1) | ((v & 1) << 1) | ((u & 6) << 1) | ((v & 6) << 3),
        _ => (v & 1) | (u << 1) | ((v & 6) << 3),
    }
}

fn address(x: usize, y: usize, n: usize, pitch: usize, s: Gx2Surface) -> usize {
    let pixel = element(x, y, n);
    if s.tile_mode == 2 {
        return ((y / 8 * (pitch / 8) + x / 8) * 64 + pixel) * n;
    }
    let tile = y / 16 * (pitch / 32) + x / 32;
    let offset = (tile * 64 + pixel) * n;
    let pipe = ((x ^ y) >> 3) & 1;
    let bank = (((x >> 3) ^ (y >> 5)) & 1) | (((x >> 3) ^ (y >> 3)) & 2);
    let lane = (bank * 2 + pipe) ^ usize::from(s.swizzle);
    // Eight banks and pipes alternate at 256-byte boundaries.
    (offset & 255) | (lane << 8) | ((offset >> 8) << 11)
}

/// Decodes one Cafe font sheet with the surface layout implied by TGLP.
pub fn decode_sheet(
    data: &[u8],
    sheets: &lytkit_format::font::GlyphSheets,
    index: usize,
) -> Result<Image, Error> {
    let format = match sheets.sheet_format {
        0 | 14 => 9,
        12 => 16,
        13 => 17,
        other => return Err(Error::Format(TextureFormat::Other(other.into()))),
    };
    let alignment = sheets
        .cafe_alignment
        .ok_or(Error::Format(TextureFormat::Other(
            sheets.sheet_format.into(),
        )))?;
    let height = sheets.sheet_height;
    let mut image = decode(
        data,
        sheets.sheet_width,
        height,
        Gx2Surface {
            alignment,
            format,
            tile_mode: 4,
            // Successive sheets rotate through the four banks.
            swizzle: ((index & 3) * 2) as u8,
        },
    )?;
    // Cafe glyph sheets store the bottom row first.
    let stride = image.width * 4;
    for y in 0..image.height / 2 {
        let (top, bottom) = image.pixels.split_at_mut((image.height - 1 - y) * stride);
        top[y * stride..][..stride].swap_with_slice(&mut bottom[..stride]);
    }
    Ok(image)
}

/// Decodes a Wii U surface to RGBA8, keeping sRGB values in their stored colour space.
pub fn decode(data: &[u8], width: u16, height: u16, s: Gx2Surface) -> Result<Image, Error> {
    decode_with_bc5(data, width, height, s, |_, _, _| {})
}

/// Decodes a surface and visits BC5 blocks with their top-left pixel coordinates.
pub fn decode_with_bc5(
    data: &[u8],
    width: u16,
    height: u16,
    s: Gx2Surface,
    mut visit: impl FnMut(usize, usize, &[u8; 16]),
) -> Result<Image, Error> {
    let (width, height) = (usize::from(width), usize::from(height));
    let format = s.format;
    let unsupported = Error::Format(TextureFormat::Other(format.into()));
    let n = match format {
        0..=2 => 1,
        3..=5 | 7 | 8 | 25 => 2,
        9 | 20 | 24 => 4,
        12 | 15 | 16 | 21 => 8,
        13 | 14 | 17 | 22 | 23 => 16,
        _ => return Err(unsupported),
    };
    let (align, rows) = match s.tile_mode {
        2 => (8.max(32 / n), 8),
        4 if s.swizzle < 8 => (32.max(128 / n), 16),
        _ => return Err(unsupported),
    };
    let side = if n >= 8 { 4 } else { 1 };
    let (w, h) = (width.div_ceil(side), height.div_ceil(side));
    let pitch = w.next_multiple_of(align);
    let size = Error::Size { width, height };
    let need = pitch
        .checked_mul(h.next_multiple_of(rows))
        .and_then(|len| len.checked_mul(n))
        .ok_or_else(|| size.clone())?;
    if data.len() < need {
        return Err(Error::Short {
            need,
            have: data.len(),
        });
    }
    if width * height > isize::MAX as usize / 4 {
        return Err(size);
    }
    let mut image = Image::new(width, height);
    for y in 0..h {
        for x in 0..w {
            let at = address(x, y, n, pitch, s);
            let b = &data[at..at + n];
            if side == 1 {
                image.set_pixel(x, y, plain(b, format));
                continue;
            }
            let mut pixels = [0; 64];
            match format {
                12 | 21 => bcdec_rs::bc1(b, &mut pixels, 16),
                13 | 22 => bcdec_rs::bc2(b, &mut pixels, 16),
                14 | 23 => bcdec_rs::bc3(b, &mut pixels, 16),
                15 | 16 => bcdec_rs::bc4(b, &mut pixels, 4, false),
                _ => {
                    visit(x * 4, y * 4, b.try_into().unwrap());
                    bcdec_rs::bc5(b, &mut pixels, 8, false);
                }
            }
            for j in 0..4.min(height - y * 4) {
                for i in 0..4.min(width - x * 4) {
                    let k = j * 4 + i;
                    let rgba = match format {
                        15 => [pixels[k], pixels[k], pixels[k], 255],
                        16 => [255, 255, 255, pixels[k]],
                        17 => [
                            pixels[2 * k],
                            pixels[2 * k],
                            pixels[2 * k],
                            pixels[2 * k + 1],
                        ],
                        _ => [
                            pixels[k * 4],
                            pixels[k * 4 + 1],
                            pixels[k * 4 + 2],
                            pixels[k * 4 + 3],
                        ],
                    };
                    image.set_pixel(x * 4 + i, y * 4 + j, rgba);
                }
            }
        }
    }
    Ok(image)
}

fn plain(b: &[u8], format: u8) -> [u8; 4] {
    let v = b
        .iter()
        .rev()
        .fold(0u32, |value, &byte| (value << 8) | u32::from(byte));
    let channel = |shift: u32, mask: u32| (((v >> shift & mask) * 255 + mask / 2) / mask) as u8;
    let l = b[0];
    match format {
        0 => [l, l, l, 255],
        1 => [255, 255, 255, l],
        2 => [
            channel(0, 15),
            channel(0, 15),
            channel(0, 15),
            channel(4, 15),
        ],
        3 => [l, l, l, b[1]],
        4 => [l, b[1], 0, 255],
        5 | 25 => [channel(11, 31), channel(5, 63), channel(0, 31), 255],
        7 => [
            channel(0, 31),
            channel(5, 31),
            channel(10, 31),
            channel(15, 1),
        ],
        8 => [
            channel(12, 15),
            channel(8, 15),
            channel(4, 15),
            channel(0, 15),
        ],
        24 => [
            channel(0, 1023),
            channel(10, 1023),
            channel(20, 1023),
            channel(30, 3),
        ],
        _ => [l, b[1], b[2], b[3]],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    fn surface(format: u8, tile_mode: u8) -> Gx2Surface {
        Gx2Surface {
            alignment: 2048,
            format,
            tile_mode,
            swizzle: 0,
        }
    }
    #[test]
    fn macro_tile_lanes() {
        let mut data = vec![0; 2048];
        for (i, chunk) in data.chunks_mut(256).enumerate() {
            chunk.fill(i as u8);
        }
        let mut s = surface(9, 4);
        s.swizzle = 5;
        let image = decode(&data, 32, 16, s).unwrap();
        assert_eq!(image.pixel(0, 0), [5; 4]);
        assert_eq!(image.pixel(8, 0), [6; 4]);
        assert_eq!(image.pixel(16, 8), [0; 4]);
        assert!(decode(&data[..2047], 32, 16, s).is_err());
    }
    #[test]
    fn cropped_bc5() {
        let mut data = [0; 1024];
        data[0] = 127;
        data[8] = 193;
        let image = decode(&data, 3, 2, surface(17, 2)).unwrap();
        assert_eq!(image.pixels.len(), 24);
        assert_eq!(image.pixel(2, 1), [127, 127, 127, 193]);
    }
}
