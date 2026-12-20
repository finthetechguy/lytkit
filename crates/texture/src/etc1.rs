//! ETC1 and ETC1A4 compressed images.
//!
//! The image is cut into 8×8 tiles in the usual order. Each tile holds four 4×4 blocks: top left, top
//! right, bottom left, bottom right. A block is one little-endian 64-bit ETC1 word. ETC1A4 puts a
//! little-endian 64-bit alpha word before each block, with 4 bits per pixel.
//!
//! Inside an ETC1 word and an alpha word, pixel `i` is at `x = i / 4`, `y = i % 4`.

use crate::decode::Image;
use crate::tile::TILE;

/// Side of one compressed block, in pixels.
pub const BLOCK: usize = 4;

/// Brightness changes for each table, for pixel index values 0 and 1. Values 2 and 3 are the negatives.
pub const MODIFIERS: [[i16; 2]; 8] = [
    [2, 8],
    [5, 17],
    [9, 29],
    [13, 42],
    [18, 60],
    [24, 80],
    [33, 106],
    [47, 183],
];

/// Decodes the stored image of a padded `pw` × `ph` texture into `image`, cropping to its size.
pub(crate) fn decode_into(data: &[u8], pw: usize, ph: usize, alpha: bool, image: &mut Image) {
    let step = if alpha { 16 } else { 8 };
    let mut at = 0;
    for ty in (0..ph).step_by(TILE) {
        for tx in (0..pw).step_by(TILE) {
            for b in 0..4 {
                let bx = tx + b % 2 * BLOCK;
                let by = ty + b / 2 * BLOCK;
                let word = |o: usize| {
                    let mut bytes = [0; 8];
                    bytes.copy_from_slice(&data[at + o..at + o + 8]);
                    u64::from_le_bytes(bytes)
                };
                let (alphas, color) = if alpha {
                    (Some(word(0)), word(8))
                } else {
                    (None, word(0))
                };
                at += step;
                let pixels = decode_block(color);
                for (i, rgb) in pixels.iter().enumerate() {
                    let (x, y) = (bx + i / BLOCK, by + i % BLOCK);
                    if x >= image.width || y >= image.height {
                        continue;
                    }
                    let a = alphas.map_or(0xff, |w| {
                        let v = (w >> (i * 4) & 0xf) as u8;
                        v << 4 | v
                    });
                    image.set_pixel(x, y, [rgb[0], rgb[1], rgb[2], a]);
                }
            }
        }
    }
}

/// The 16 RGB pixels of one ETC1 word, pixel `i` at `x = i / 4`, `y = i % 4`.
pub fn decode_block(word: u64) -> [[u8; 3]; 16] {
    let high = (word >> 32) as u32;
    let low = word as u32;
    let flip = high & 1 != 0;
    let diff = high & 2 != 0;
    let tables = [(high >> 5 & 7) as usize, (high >> 2 & 7) as usize];
    let channel = |shift: u32| -> [u8; 2] {
        if diff {
            let base = (high >> (shift + 3) & 0x1f) as i32;
            let delta = ((high >> shift & 7) as i32) << 29 >> 29;
            let second = (base + delta) & 0x1f;
            [expand5(base), expand5(second)]
        } else {
            let first = (high >> (shift + 4) & 0xf) as u8;
            let second = (high >> shift & 0xf) as u8;
            [first << 4 | first, second << 4 | second]
        }
    };
    let (r, g, b) = (channel(24), channel(16), channel(8));
    let mut out = [[0; 3]; 16];
    for (i, px) in out.iter_mut().enumerate() {
        let (x, y) = (i / BLOCK, i % BLOCK);
        let sub = usize::from(if flip { y >= 2 } else { x >= 2 });
        let msb = low >> (16 + i) & 1;
        let lsb = low >> i & 1;
        let size = MODIFIERS[tables[sub]][lsb as usize];
        let modifier = if msb != 0 { -size } else { size };
        let shade = |c: u8| (i16::from(c) + modifier).clamp(0, 255) as u8;
        *px = [shade(r[sub]), shade(g[sub]), shade(b[sub])];
    }
    out
}

fn expand5(v: i32) -> u8 {
    let v = v as u8;
    v << 3 | v >> 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode;
    use alloc::vec::Vec;
    use lytkit_format::TextureFormat;

    /// Builds an ETC1 word from its fields.
    fn word(colors: u32, tables: [u32; 2], diff: bool, flip: bool, msb: u16, lsb: u16) -> u64 {
        let high =
            colors << 8 | tables[0] << 5 | tables[1] << 2 | u32::from(diff) << 1 | u32::from(flip);
        u64::from(high) << 32 | u64::from(msb) << 16 | u64::from(lsb)
    }

    #[test]
    fn individual_mode() {
        // Left half red 0x8 and table 0, right half red 0x2 and table 1; G and B zero.
        let w = word(0x82_00_00, [0, 1], false, false, 0, 0);
        let px = decode_block(w);
        assert_eq!(px[0], [0x88 + 2, 2, 2]);
        assert_eq!(px[15], [0x22 + 5, 5, 5]);
        // Pixel 4 is x = 1, still the left half.
        assert_eq!(px[4][0], 0x8a);
        assert_eq!(px[8][0], 0x27);
    }

    #[test]
    fn index_bits() {
        let w = word(0x88_88_88, [0, 0], false, false, 0b1100, 0b1010);
        let px = decode_block(w);
        // Pixel 0: msb 0, lsb 0 → +2. Pixel 1: 0, 1 → +8. Pixel 2: 1, 0 → -2. Pixel 3: 1, 1 → -8.
        assert_eq!(
            [px[0][0], px[1][0], px[2][0], px[3][0]],
            [0x8a, 0x90, 0x86, 0x80]
        );
    }

    #[test]
    fn differential_mode_and_flip() {
        // R base 0x10 with delta -1; tables 7 and 0; top and bottom halves when flipped.
        let colors = (0x10 << 3 | 0b111) << 16;
        let w = word(colors, [7, 0], true, true, 0xffff, 0xffff);
        let px = decode_block(w);
        let top = expand5(0x10) as i16 - 183;
        let bottom = expand5(0x0f) as i16 - 8;
        assert_eq!(px[0][0], top.max(0) as u8);
        assert_eq!(px[2][0], bottom.max(0) as u8);
        assert_eq!(px[12][0], top.max(0) as u8);
        assert_eq!(px[3][1], 0);
    }

    #[test]
    fn clamps() {
        let w = word(0xff_ff_ff, [7, 7], false, false, 0, 0xffff);
        assert!(decode_block(w).iter().all(|p| *p == [0xff; 3]));
    }

    #[test]
    fn block_order_and_alpha() {
        // Four blocks per tile, each a flat colour: R is 0x11 times the block number.
        let mut etc = Vec::new();
        let mut etca = Vec::new();
        for b in 0..4u32 {
            let w = word(b << 20 | b << 16, [0, 0], false, false, 0xffff, 0xffff);
            etc.extend_from_slice(&w.to_le_bytes());
            let alpha: u64 = (b as u64 + 1) << 4;
            etca.extend_from_slice(&alpha.to_le_bytes());
            etca.extend_from_slice(&w.to_le_bytes());
        }
        let image = decode(&etc, 8, 8, TextureFormat::Etc1).unwrap();
        for (b, (x, y)) in [(0, 0), (4, 0), (0, 4), (4, 4)].into_iter().enumerate() {
            let r = (0x11 * b as i16 - 8).max(0) as u8;
            assert_eq!(image.pixel(x, y), [r, 0, 0, 0xff], "block {b}");
        }
        let image = decode(&etca, 8, 8, TextureFormat::Etc1A4).unwrap();
        // Alpha nibble 1 is pixel 1: x = 0, y = 1.
        assert_eq!(image.pixel(4, 1)[3], 0x22);
        assert_eq!(image.pixel(4, 0)[3], 0);
        assert_eq!(image.pixel(4, 5)[3], 0x44);
    }

    #[test]
    fn crops() {
        let data = [0u8; 16 * 4];
        let image = decode(&data, 5, 3, TextureFormat::Etc1A4).unwrap();
        assert_eq!((image.width, image.height), (5, 3));
        assert!(decode(&data[..63], 5, 3, TextureFormat::Etc1A4).is_err());
    }
}
