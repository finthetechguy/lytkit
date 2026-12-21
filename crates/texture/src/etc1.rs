//! ETC1 and ETC1A4 compressed images.
//!
//! The image is cut into 8×8 tiles in the usual order. Each tile holds four 4×4 blocks: top left, top
//! right, bottom left, bottom right. A block is one little-endian 64-bit ETC1 word. ETC1A4 puts a
//! little-endian 64-bit alpha word before each block, with 4 bits per pixel.
//!
//! Inside an ETC1 word and an alpha word, pixel `i` is at `x = i / 4`, `y = i % 4`.

use alloc::vec::Vec;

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

/// Encodes `image` into the stored bytes of a padded `pw` × `ph` ETC1 or ETC1A4 texture.
pub(crate) fn encode_from(image: &Image, pw: usize, ph: usize, alpha: bool) -> Vec<u8> {
    let step = if alpha { 16 } else { 8 };
    let block_count = (pw / TILE) * (ph / TILE) * 4;
    let mut out = Vec::with_capacity(block_count * step);
    let max_x = image.width - 1;
    let max_y = image.height - 1;
    for ty in (0..ph).step_by(TILE) {
        for tx in (0..pw).step_by(TILE) {
            for b in 0..4 {
                let bx = tx + b % 2 * BLOCK;
                let by = ty + b / 2 * BLOCK;
                let mut rgb = [[0u8; 3]; 16];
                let mut alpha_word = 0u64;
                for (i, px) in rgb.iter_mut().enumerate() {
                    let x = (bx + i / BLOCK).min(max_x);
                    let y = (by + i % BLOCK).min(max_y);
                    let rgba = image.pixel(x, y);
                    *px = [rgba[0], rgba[1], rgba[2]];
                    if alpha {
                        let a4 = (u16::from(rgba[3]) + 8) / 17;
                        alpha_word |= u64::from(a4) << (i * 4);
                    }
                }
                if alpha {
                    out.extend_from_slice(&alpha_word.to_le_bytes());
                }
                out.extend_from_slice(&encode_block(&rgb).to_le_bytes());
            }
        }
    }
    out
}

/// Encodes 16 RGB pixels into one ETC1 word, pixel `i` at `x = i / 4`, `y = i % 4`.
pub fn encode_block(pixels: &[[u8; 3]; 16]) -> u64 {
    let mut best_err = u32::MAX;
    let mut best_word = 0u64;
    for flip in [false, true] {
        let indices = subblock_indices(flip);
        let sub0 = gather(pixels, &indices[0]);
        let sub1 = gather(pixels, &indices[1]);

        let (ind_c0, ind0) = optimize_subblock(&sub0, false, [0; 3], [15; 3]);
        let (ind_c1, ind1) = optimize_subblock(&sub1, false, [0; 3], [15; 3]);
        let ind_err = ind0.err + ind1.err;
        if ind_err < best_err {
            best_err = ind_err;
            best_word = pack_word(false, flip, ind_c0, ind_c1, &indices, ind0, ind1);
        }

        let (diff_c0, diff0) = optimize_subblock(&sub0, true, [0; 3], [31; 3]);
        let lo = [
            diff_c0[0].saturating_sub(4),
            diff_c0[1].saturating_sub(4),
            diff_c0[2].saturating_sub(4),
        ];
        let hi = [
            (diff_c0[0] + 3).min(31),
            (diff_c0[1] + 3).min(31),
            (diff_c0[2] + 3).min(31),
        ];
        let (diff_c1, diff1) = optimize_subblock(&sub1, true, lo, hi);
        let diff_err = diff0.err + diff1.err;
        if diff_err < best_err {
            best_err = diff_err;
            best_word = pack_word(true, flip, diff_c0, diff_c1, &indices, diff0, diff1);
        }
    }
    best_word
}

#[derive(Clone, Copy)]
struct SubblockResult {
    table: usize,
    err: u32,
    msb: [u8; 8],
    lsb: [u8; 8],
}

fn subblock_indices(flip: bool) -> [[usize; 8]; 2] {
    if flip {
        [[0, 1, 4, 5, 8, 9, 12, 13], [2, 3, 6, 7, 10, 11, 14, 15]]
    } else {
        [[0, 1, 2, 3, 4, 5, 6, 7], [8, 9, 10, 11, 12, 13, 14, 15]]
    }
}

fn gather(pixels: &[[u8; 3]; 16], indices: &[usize; 8]) -> [[u8; 3]; 8] {
    let mut out = [[0u8; 3]; 8];
    for (dst, &idx) in out.iter_mut().zip(indices) {
        *dst = pixels[idx];
    }
    out
}

fn quantize_mean(sub: &[[u8; 3]; 8], diff: bool, lo: [u8; 3], hi: [u8; 3]) -> [u8; 3] {
    let mut sum = [0u32; 3];
    for p in sub {
        sum[0] += u32::from(p[0]);
        sum[1] += u32::from(p[1]);
        sum[2] += u32::from(p[2]);
    }
    let mut q = [0u8; 3];
    for c in 0..3 {
        let mean = (sum[c] + 4) / 8;
        let v = if diff {
            ((mean * 31 + 127) / 255) as u8
        } else {
            ((mean + 8) / 17) as u8
        };
        q[c] = v.clamp(lo[c], hi[c]);
    }
    q
}

fn expand_color(q: [u8; 3], diff: bool) -> [u8; 3] {
    if diff {
        [
            expand5(i32::from(q[0])),
            expand5(i32::from(q[1])),
            expand5(i32::from(q[2])),
        ]
    } else {
        [q[0] << 4 | q[0], q[1] << 4 | q[1], q[2] << 4 | q[2]]
    }
}

fn eval_subblock(sub: &[[u8; 3]; 8], base: [u8; 3]) -> SubblockResult {
    let mut best = SubblockResult {
        table: 0,
        err: u32::MAX,
        msb: [0; 8],
        lsb: [0; 8],
    };
    let [br, bg, bb] = base.map(i32::from);
    for (table, &[m0, m1]) in MODIFIERS.iter().enumerate() {
        let mods = [
            (0u8, 0u8, i32::from(m0)),
            (0u8, 1u8, i32::from(m1)),
            (1u8, 0u8, -i32::from(m0)),
            (1u8, 1u8, -i32::from(m1)),
        ];
        let mut total = 0u32;
        let mut msb = [0u8; 8];
        let mut lsb = [0u8; 8];
        for (i, p) in sub.iter().enumerate() {
            let [pr, pg, pb] = p.map(i32::from);
            let mut px_err = u32::MAX;
            let mut px_msb = 0;
            let mut px_lsb = 0;
            for &(m, l, delta) in &mods {
                let dr = (br + delta).clamp(0, 255) - pr;
                let dg = (bg + delta).clamp(0, 255) - pg;
                let db = (bb + delta).clamp(0, 255) - pb;
                let e = (dr * dr + dg * dg + db * db) as u32;
                if e < px_err {
                    px_err = e;
                    px_msb = m;
                    px_lsb = l;
                }
            }
            total += px_err;
            msb[i] = px_msb;
            lsb[i] = px_lsb;
            if total >= best.err {
                break;
            }
        }
        if total < best.err {
            best = SubblockResult {
                table,
                err: total,
                msb,
                lsb,
            };
        }
    }
    best
}

fn optimize_subblock(
    sub: &[[u8; 3]; 8],
    diff: bool,
    lo: [u8; 3],
    hi: [u8; 3],
) -> ([u8; 3], SubblockResult) {
    let mut best_q = quantize_mean(sub, diff, lo, hi);
    let mut best = eval_subblock(sub, expand_color(best_q, diff));
    for _ in 0..4 {
        let mut improved = false;
        for c in 0..3 {
            let cur = best_q[c];
            for next in [cur.saturating_sub(1), cur.saturating_add(1)] {
                let next = next.clamp(lo[c], hi[c]);
                if next == cur {
                    continue;
                }
                let mut cand = best_q;
                cand[c] = next;
                let res = eval_subblock(sub, expand_color(cand, diff));
                if res.err < best.err {
                    best_q = cand;
                    best = res;
                    improved = true;
                }
            }
        }
        if !improved {
            break;
        }
    }
    (best_q, best)
}

fn pack_word(
    diff: bool,
    flip: bool,
    c0: [u8; 3],
    c1: [u8; 3],
    indices: &[[usize; 8]; 2],
    s0: SubblockResult,
    s1: SubblockResult,
) -> u64 {
    let colors = if diff {
        let ch = |a: u8, b: u8, shift: u32| {
            let delta = (i32::from(b) - i32::from(a)) as u32 & 7;
            (u32::from(a) << 3 | delta) << shift
        };
        ch(c0[0], c1[0], 24) | ch(c0[1], c1[1], 16) | ch(c0[2], c1[2], 8)
    } else {
        let ch = |a: u8, b: u8, shift: u32| (u32::from(a) << 4 | u32::from(b)) << shift;
        ch(c0[0], c1[0], 24) | ch(c0[1], c1[1], 16) | ch(c0[2], c1[2], 8)
    };
    let high = colors
        | (s0.table as u32) << 5
        | (s1.table as u32) << 2
        | u32::from(diff) << 1
        | u32::from(flip);
    let mut msb = 0u64;
    let mut lsb = 0u64;
    for (idx_list, sub) in indices.iter().zip([s0, s1]) {
        for (i, &px) in idx_list.iter().enumerate() {
            msb |= u64::from(sub.msb[i]) << px;
            lsb |= u64::from(sub.lsb[i]) << px;
        }
    }
    u64::from(high) << 32 | msb << 16 | lsb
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
        // ETC1 is stored at 16 × 16 or more, so three more tiles follow.
        etc.resize(128, 0);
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

    fn rgb_psnr(a: &Image, b: &Image) -> f64 {
        let mut mse = 0.0f64;
        let count = (a.width * a.height * 3) as f64;
        for y in 0..a.height {
            for x in 0..a.width {
                let pa = a.pixel(x, y);
                let pb = b.pixel(x, y);
                for c in 0..3 {
                    let d = f64::from(pa[c]) - f64::from(pb[c]);
                    mse += d * d;
                }
            }
        }
        mse /= count;
        if mse == 0.0 {
            f64::INFINITY
        } else {
            10.0 * (255.0f64 * 255.0 / mse).log10()
        }
    }

    #[test]
    fn encodes_sharp_splits() {
        let mut horiz = [[0u8; 3]; 16];
        for (i, px) in horiz.iter_mut().enumerate() {
            *px = if i / BLOCK < 2 {
                [240, 20, 20]
            } else {
                [20, 20, 240]
            };
        }
        let w = encode_block(&horiz);
        assert_eq!(w >> 32 & 1, 0);
        let dec = decode_block(w);
        for (i, (src, dst)) in horiz.iter().zip(&dec).enumerate() {
            for c in 0..3 {
                assert!(
                    (i16::from(src[c]) - i16::from(dst[c])).abs() <= 10,
                    "pixel {i} ch {c}: {src:?} vs {dst:?}"
                );
            }
        }

        let mut vert = [[0u8; 3]; 16];
        for (i, px) in vert.iter_mut().enumerate() {
            *px = if i % BLOCK < 2 {
                [20, 220, 20]
            } else {
                [220, 20, 220]
            };
        }
        let w = encode_block(&vert);
        assert_eq!(w >> 32 & 1, 1);
        let dec = decode_block(w);
        for (i, (src, dst)) in vert.iter().zip(&dec).enumerate() {
            for c in 0..3 {
                assert!(
                    (i16::from(src[c]) - i16::from(dst[c])).abs() <= 10,
                    "pixel {i} ch {c}: {src:?} vs {dst:?}"
                );
            }
        }
    }

    #[test]
    fn encodes_differential_and_individual() {
        let mut close = [[0u8; 3]; 16];
        for (i, px) in close.iter_mut().enumerate() {
            *px = if i / BLOCK < 2 {
                [130, 130, 130]
            } else {
                [138, 138, 138]
            };
        }
        let w = encode_block(&close);
        assert_eq!(w >> 33 & 1, 1);

        let mut far = [[0u8; 3]; 16];
        for (i, px) in far.iter_mut().enumerate() {
            *px = if i / BLOCK < 2 {
                [0, 0, 255]
            } else {
                [255, 255, 0]
            };
        }
        let w = encode_block(&far);
        assert_eq!(w >> 33 & 1, 0);
    }

    #[test]
    fn encode_decode_psnr_and_alpha() {
        let mut grad = Image::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                grad.set_pixel(
                    x,
                    y,
                    [(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8, 255],
                );
            }
        }
        let encoded = crate::encode(&grad, TextureFormat::Etc1).unwrap();
        assert_eq!(encoded.len(), 64 * 64 / 2);
        let decoded = decode(&encoded, 64, 64, TextureFormat::Etc1).unwrap();
        let psnr = rgb_psnr(&grad, &decoded);
        assert!(psnr >= 35.0, "gradient PSNR {psnr:.2} dB");

        let mut alpha_img = Image::new(13, 21);
        for y in 0..21 {
            for x in 0..13 {
                alpha_img.set_pixel(
                    x,
                    y,
                    [
                        (x * 19) as u8,
                        (y * 12) as u8,
                        (x * 4 + y * 8) as u8,
                        ((x * 17 + y * 5) % 256) as u8,
                    ],
                );
            }
        }
        let encoded = crate::encode(&alpha_img, TextureFormat::Etc1A4).unwrap();
        assert_eq!(encoded.len(), 16 * 32);
        let decoded = decode(&encoded, 13, 21, TextureFormat::Etc1A4).unwrap();
        let psnr = rgb_psnr(&alpha_img, &decoded);
        assert!(psnr >= 30.0, "alpha image PSNR {psnr:.2} dB");
        for y in 0..21 {
            for x in 0..13 {
                let expected = ((u16::from(alpha_img.pixel(x, y)[3]) + 8) / 17 * 17) as u8;
                assert_eq!(decoded.pixel(x, y)[3], expected, "alpha at ({x}, {y})");
            }
        }
    }

    #[test]
    fn encode_block_order() {
        let mut img = Image::new(8, 8);
        let blocks = [
            (0, 0, [255, 0, 0, 255]),
            (4, 0, [0, 255, 0, 255]),
            (0, 4, [0, 0, 255, 255]),
            (4, 4, [255, 255, 0, 255]),
        ];
        for (bx, by, rgba) in blocks {
            for y in by..by + 4 {
                for x in bx..bx + 4 {
                    img.set_pixel(x, y, rgba);
                }
            }
        }
        let encoded = crate::encode(&img, TextureFormat::Etc1).unwrap();
        for (b, (bx, by, expected)) in blocks.into_iter().enumerate() {
            let mut word_bytes = [0u8; 8];
            word_bytes.copy_from_slice(&encoded[b * 8..b * 8 + 8]);
            let px = decode_block(u64::from_le_bytes(word_bytes));
            for c in 0..3 {
                assert!(
                    (i16::from(px[0][c]) - i16::from(expected[c])).abs() <= 8,
                    "block {b} ({bx}, {by}) ch {c}: {:?} vs {expected:?}",
                    px[0]
                );
            }
        }
    }
}
