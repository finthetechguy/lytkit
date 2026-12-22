//! 8×8 tiles with the pixels of each tile in Morton (Z) order.
//!
//! Tiles run left to right, then top to bottom, and the first row of the first tile is the top row of the
//! image. Inside a tile, bit 0 of a pixel's position is x bit 0, bit 1 is y bit 0, bit 2 is x bit 1, and so
//! on. Formats with 4 bits per pixel keep the earlier pixel in the low nibble of each byte.

use alloc::vec;
use alloc::vec::Vec;

use lytkit_format::TextureFormat;

use crate::Error;

/// Width and height of one tile, in pixels.
pub const TILE: usize = 8;

/// The stored size of one side: the next power of two, and at least one tile.
pub fn padded_side(side: usize) -> usize {
    side.next_power_of_two().max(TILE)
}

/// The stored size of an image in `format`, each side padded with [`padded_side`] and at least
/// [`TextureFormat::min_side`].
pub fn padded_size(width: usize, height: usize, format: TextureFormat) -> (usize, usize) {
    let min = format.min_side();
    (padded_side(width).max(min), padded_side(height).max(min))
}

/// The position inside a tile of the pixel at `x`, `y` (each below 8).
pub const fn morton_index(x: usize, y: usize) -> usize {
    (x & 1) | (y & 1) << 1 | (x & 2) << 1 | (y & 2) << 2 | (x & 4) << 2 | (y & 4) << 3
}

/// The `x`, `y` of the pixel at `index` (below 64) inside a tile.
pub const fn morton_point(index: usize) -> (usize, usize) {
    let x = (index & 1) | (index >> 1 & 2) | (index >> 2 & 4);
    let y = (index >> 1 & 1) | (index >> 2 & 2) | (index >> 3 & 4);
    (x, y)
}

/// Byte length of a `width` × `height` image with `bits` per pixel.
pub fn image_len(width: usize, height: usize, bits: usize) -> usize {
    width * height * bits / 8
}

/// Turns tiled pixels into rows, top row first, keeping the bits per pixel.
///
/// `width` and `height` must be whole tiles. `bits` is 4 or a multiple of 8.
pub fn untile(data: &[u8], width: usize, height: usize, bits: usize) -> Result<Vec<u8>, Error> {
    check(data, width, height, bits)?;
    let mut out = vec![0; image_len(width, height, bits)];
    walk(width, height, |stored, x, y| {
        copy_pixel(data, stored, &mut out, y * width + x, bits);
    });
    Ok(out)
}

/// Turns rows of pixels, top row first, into tiles. The exact inverse of [`untile`].
pub fn tile(data: &[u8], width: usize, height: usize, bits: usize) -> Result<Vec<u8>, Error> {
    check(data, width, height, bits)?;
    let mut out = vec![0; image_len(width, height, bits)];
    walk(width, height, |stored, x, y| {
        copy_pixel(data, y * width + x, &mut out, stored, bits);
    });
    Ok(out)
}

/// Calls `f(stored_index, x, y)` for every pixel, in stored order.
pub(crate) fn walk(width: usize, height: usize, mut f: impl FnMut(usize, usize, usize)) {
    let mut stored = 0;
    for ty in (0..height).step_by(TILE) {
        for tx in (0..width).step_by(TILE) {
            for i in 0..TILE * TILE {
                let (x, y) = morton_point(i);
                f(stored, tx + x, ty + y);
                stored += 1;
            }
        }
    }
}

fn check(data: &[u8], width: usize, height: usize, bits: usize) -> Result<(), Error> {
    if !width.is_multiple_of(TILE) || !height.is_multiple_of(TILE) {
        return Err(Error::Size { width, height });
    }
    if bits != 4 && (bits == 0 || !bits.is_multiple_of(8)) {
        return Err(Error::Bits(bits));
    }
    let need = image_len(width, height, bits);
    if data.len() < need {
        return Err(Error::Short {
            need,
            have: data.len(),
        });
    }
    Ok(())
}

fn copy_pixel(src: &[u8], from: usize, dst: &mut [u8], to: usize, bits: usize) {
    if bits == 4 {
        let v = src[from / 2] >> (from % 2 * 4) & 0xf;
        let shift = to % 2 * 4;
        dst[to / 2] = dst[to / 2] & !(0xf << shift) | v << shift;
    } else {
        let n = bits / 8;
        dst[to * n..to * n + n].copy_from_slice(&src[from * n..from * n + n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORED_ORDER: [usize; 64] = [
        0, 1, 8, 9, 2, 3, 10, 11, 16, 17, 24, 25, 18, 19, 26, 27, 4, 5, 12, 13, 6, 7, 14, 15, 20,
        21, 28, 29, 22, 23, 30, 31, 32, 33, 40, 41, 34, 35, 42, 43, 48, 49, 56, 57, 50, 51, 58, 59,
        36, 37, 44, 45, 38, 39, 46, 47, 52, 53, 60, 61, 54, 55, 62, 63,
    ];

    #[test]
    fn morton_order() {
        for (i, &pos) in STORED_ORDER.iter().enumerate() {
            let (x, y) = morton_point(i);
            assert_eq!(y * 8 + x, pos);
            assert_eq!(morton_index(x, y), i);
        }
    }

    #[test]
    fn padding() {
        assert_eq!(padded_size(4, 36, TextureFormat::Rgba8), (8, 64));
        assert_eq!(padded_size(2, 2, TextureFormat::Rgba8), (8, 8));
        assert_eq!(padded_size(16, 4, TextureFormat::Rgba8), (16, 8));
        assert_eq!(padded_size(0, 1, TextureFormat::Rgba8), (8, 8));
        assert_eq!(padded_size(257, 1024, TextureFormat::Rgba8), (512, 1024));
        assert_eq!(padded_size(8, 32, TextureFormat::Etc1), (16, 32));
        assert_eq!(padded_size(8, 8, TextureFormat::Etc1A4), (8, 8));
    }

    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 + i / 251) as u8).collect()
    }

    #[test]
    fn round_trip_every_padded_size() {
        let sides = [8, 16, 32, 64, 128, 256, 512, 1024];
        for w in sides {
            for h in sides {
                for bits in [4, 32] {
                    let x = pattern(image_len(w, h, bits));
                    let tiled = tile(&x, w, h, bits).unwrap();
                    assert_eq!(untile(&tiled, w, h, bits).unwrap(), x, "{w}x{h} {bits}");
                }
            }
        }
    }

    #[test]
    fn round_trip_every_pixel_size() {
        for bits in [4, 8, 16, 24, 32] {
            let x = pattern(image_len(32, 16, bits));
            let tiled = tile(&x, 32, 16, bits).unwrap();
            assert_ne!(tiled, x);
            assert_eq!(untile(&tiled, 32, 16, bits).unwrap(), x);
        }
    }

    #[test]
    fn places_pixels() {
        // One byte per pixel, each byte its stored index: the second tile starts at x = 8.
        let stored: Vec<u8> = (0..128).map(|i| i as u8).collect();
        let rows = untile(&stored, 16, 8, 8).unwrap();
        assert_eq!(&rows[..4], &[0, 1, 4, 5]);
        assert_eq!(rows[16], 2);
        assert_eq!(rows[8], 64);
        assert_eq!(rows[7 * 16 + 7], 63);
        let nibbles = untile(&[0x21, 0x43], 8, 8, 4);
        assert!(nibbles.is_err());
        let mut four = vec![0u8; 32];
        four[0] = 0x21;
        four[1] = 0x43;
        let rows = untile(&four, 8, 8, 4).unwrap();
        assert_eq!(rows[0], 0x21);
        assert_eq!(rows[4], 0x43);
    }

    #[test]
    fn bad_sizes() {
        assert_eq!(
            untile(&[0; 64], 12, 8, 8),
            Err(Error::Size {
                width: 12,
                height: 8
            })
        );
        assert_eq!(untile(&[0; 64], 8, 8, 12), Err(Error::Bits(12)));
        assert_eq!(
            tile(&[0; 63], 8, 8, 8),
            Err(Error::Short { need: 64, have: 63 })
        );
    }
}
