//! GX2 one-dimensional and two-dimensional thin tiles.

use alloc::{vec, vec::Vec};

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

// Size and shape of a stored surface, counted in pixels or 4x4 blocks.
struct Shape {
    bytes: usize,
    side: usize,
    pitch: usize,
    width: usize,
    height: usize,
    len: usize,
}

fn unit_bytes(format: u8) -> Result<usize, Error> {
    Ok(match format {
        0..=2 => 1,
        3..=5 | 7 | 8 | 25 => 2,
        9 | 20 | 24 => 4,
        12 | 15 | 16 | 21 => 8,
        13 | 14 | 17 | 22 | 23 => 16,
        _ => return Err(Error::Format(TextureFormat::Other(format.into()))),
    })
}

fn shape(width: usize, height: usize, s: Gx2Surface) -> Result<Shape, Error> {
    let bytes = unit_bytes(s.format)?;
    let (align, rows) = match s.tile_mode {
        2 => (8.max(32 / bytes), 8),
        4 if s.swizzle < 8 => (32.max(128 / bytes), 16),
        _ => return Err(Error::Format(TextureFormat::Other(s.format.into()))),
    };
    let side = if bytes >= 8 { 4 } else { 1 };
    let (w, h) = (width.div_ceil(side), height.div_ceil(side));
    let pitch = w.next_multiple_of(align);
    let len = pitch
        .checked_mul(h.next_multiple_of(rows))
        .and_then(|len| len.checked_mul(bytes))
        .ok_or(Error::Size { width, height })?;
    Ok(Shape {
        bytes,
        side,
        pitch,
        width: w,
        height: h,
        len,
    })
}

/// The surface layout for a new image, keeping the swizzle and thin tile mode of `original`.
///
/// Images under 32 pixels wide and 16 pixels high always get thin tiles.
pub fn surface(
    width: u16,
    height: u16,
    format: u8,
    original: Option<Gx2Surface>,
) -> Result<Gx2Surface, Error> {
    let bytes = unit_bytes(format)?;
    // GX2 can read these sizes as thin tiles even when the footer names another mode.
    let small = width < 32 && height < 16;
    let thin = small || original.is_some_and(|s| s.tile_mode == 2);
    Ok(Gx2Surface {
        alignment: if thin {
            256
        } else {
            2048.max(bytes as u16 * 512)
        },
        format,
        tile_mode: if thin { 2 } else { 4 },
        swizzle: original.map_or(0, |s| s.swizzle),
    })
}

/// Encodes an RGBA8 image as a Wii U surface, repeating the last column and row in the padding.
pub fn encode(image: &Image, s: Gx2Surface) -> Result<Vec<u8>, Error> {
    let need = image.width * image.height * 4;
    if image.pixels.len() < need {
        return Err(Error::Short {
            need,
            have: image.pixels.len(),
        });
    }
    let shape = shape(image.width, image.height, s)?;
    let mut out = vec![0; shape.len];
    if need == 0 {
        return Ok(out);
    }
    let (n, side) = (shape.bytes, shape.side);
    let pixel = |x: usize, y: usize| image.pixel(x.min(image.width - 1), y.min(image.height - 1));
    for y in 0..shape.len / n / shape.pitch {
        for x in 0..shape.pitch {
            let at = address(x, y, n, shape.pitch, s);
            let unit = &mut out[at..at + n];
            if side == 1 {
                unit.copy_from_slice(&plain_bits(pixel(x, y), s.format).to_le_bytes()[..n]);
            } else if x < shape.width && y < shape.height {
                let block = core::array::from_fn(|i| pixel(x * 4 + i % 4, y * 4 + i / 4));
                encode_block(block, s.format, unit);
            }
        }
    }
    Ok(out)
}

fn encode_block(mut block: [[u8; 4]; 16], format: u8, out: &mut [u8]) {
    use texpresso::{Format, Params};
    let kind = match format {
        12 | 21 => Format::Bc1,
        13 | 22 => Format::Bc2,
        14 | 23 => Format::Bc3,
        15 | 16 => Format::Bc4,
        _ => Format::Bc5,
    };
    // One-channel and two-channel blocks take their values from red and green.
    match format {
        16 => block.iter_mut().for_each(|p| p[0] = p[3]),
        17 => block.iter_mut().for_each(|p| p[1] = p[3]),
        _ => {}
    }
    let params = Params {
        weigh_colour_by_alpha: kind != Format::Bc1,
        ..Params::default()
    };
    kind.compress_block_masked(block, 0xffff, params, out);
}

// The stored value of a pixel, the inverse of `plain`.
fn plain_bits([r, g, b, a]: [u8; 4], format: u8) -> u32 {
    let channel = |v: u8, shift: u32, mask: u32| ((u32::from(v) * mask + 127) / 255) << shift;
    match format {
        0 => r.into(),
        1 => a.into(),
        2 => channel(r, 0, 15) | channel(a, 4, 15),
        3 => u16::from_le_bytes([r, a]).into(),
        4 => u16::from_le_bytes([r, g]).into(),
        5 | 25 => channel(r, 11, 31) | channel(g, 5, 63) | channel(b, 0, 31),
        7 => channel(r, 0, 31) | channel(g, 5, 31) | channel(b, 10, 31) | channel(a, 15, 1),
        8 => channel(r, 12, 15) | channel(g, 8, 15) | channel(b, 4, 15) | channel(a, 0, 15),
        24 => channel(r, 0, 1023) | channel(g, 10, 1023) | channel(b, 20, 1023) | channel(a, 30, 3),
        _ => u32::from_le_bytes([r, g, b, a]),
    }
}

/// Decodes one Cafe font sheet with the surface layout implied by TGLP.
pub fn decode_sheet(
    data: &[u8],
    glyphs: &lytkit_format::font::CafeGlyphSheets,
    index: usize,
) -> Result<Image, Error> {
    let sheets = &glyphs.sheets;
    let format = match sheets.sheet_format {
        0 | 14 => 9,
        12 => 16,
        13 => 17,
        other => return Err(Error::Format(TextureFormat::Other(other.into()))),
    };
    let height = sheets.sheet_height;
    let mut image = decode(
        data,
        sheets.sheet_width,
        height,
        Gx2Surface {
            alignment: glyphs.alignment,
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
    let Shape {
        bytes: n,
        side,
        pitch,
        width: w,
        height: h,
        len: need,
    } = shape(width, height, s)?;
    if data.len() < need {
        return Err(Error::Short {
            need,
            have: data.len(),
        });
    }
    if width * height > isize::MAX as usize / 4 {
        return Err(Error::Size { width, height });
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
    fn encode_inverts_decode() {
        for format in [0, 1, 2, 3, 4, 5, 7, 8, 9, 20, 24, 25] {
            for original in [None, Some(surface(format, 2)), Some(surface(format, 4))] {
                let (w, h) = (45, 13);
                let s = super::surface(w, h, format, original).unwrap();
                let need = shape(45, 13, s).unwrap().len;
                let data: Vec<u8> = (0..need).map(|i| (i * 37 + i / 7) as u8).collect();
                let image = decode(&data, w, h, s).unwrap();
                let stored = encode(&image, s).unwrap();
                assert_eq!(stored.len(), need);
                assert_eq!(decode(&stored, w, h, s).unwrap(), image, "{format} {s:?}");
            }
        }
    }
    #[test]
    fn encoded_blocks_stay_close() {
        let mut image = Image::new(70, 66);
        for y in 0..66 {
            for x in 0..70 {
                let v = (x * 2 + y) as u8;
                image.set_pixel(x, y, [v, v, v, 255 - v]);
            }
        }
        for (format, has_color, has_alpha) in [
            (12, true, false),
            (13, true, true),
            (14, true, true),
            (15, true, false),
            (16, false, true),
            (17, true, true),
            (21, true, false),
            (22, true, true),
            (23, true, true),
        ] {
            let mut source = image.clone();
            if !has_alpha {
                source.pixels.chunks_mut(4).for_each(|p| p[3] = 255);
            }
            let s = super::surface(70, 66, format, None).unwrap();
            let back = decode(&encode(&source, s).unwrap(), 70, 66, s).unwrap();
            for (a, b) in source.pixels.chunks(4).zip(back.pixels.chunks(4)) {
                assert!(
                    !has_color || a[0].abs_diff(b[0]) <= 12,
                    "{format} {a:?} {b:?}"
                );
                assert!(
                    a[3].abs_diff(b[3]) <= 12 || !has_alpha,
                    "{format} {a:?} {b:?}"
                );
            }
        }
    }
    #[test]
    fn surfaces_keep_the_thin_mode() {
        let thin = Some(surface(9, 2));
        let kept = super::surface(64, 64, 9, thin).unwrap();
        assert_eq!((kept.tile_mode, kept.alignment), (2, 256));
        let new = super::surface(64, 64, 9, None).unwrap();
        assert_eq!((new.tile_mode, new.alignment), (4, 2048));
        let block = super::surface(64, 64, 14, None).unwrap();
        assert_eq!((block.tile_mode, block.alignment), (4, 8192));
        assert!(super::surface(8, 8, 6, None).is_err());
        let large = Some(surface(17, 4));
        for (w, h, mode) in [(31, 15, 2), (4, 4, 2), (32, 4, 4), (4, 16, 4)] {
            for original in [None, large] {
                assert_eq!(super::surface(w, h, 17, original).unwrap().tile_mode, mode);
            }
        }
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
