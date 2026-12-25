//! LZ11 compression: a `0x11` byte, the decompressed size, then flag bytes and tokens.
//!
//! The size is 3 bytes little-endian. When it is zero, a 4-byte size follows instead. Each flag byte covers
//! the next 8 tokens, most significant bit first. A clear bit is one literal byte. A set bit is a back
//! reference in one of three forms:
//!
//! | First nibble | Bytes | Length | Distance |
//! |---|---|---|---|
//! | 0 | 3 | 8 bits + `0x11` | 12 bits + 1 |
//! | 1 | 4 | 16 bits + `0x111` | 12 bits + 1 |
//! | 2–15 | 2 | nibble + 1 | 12 bits + 1 |

use alloc::vec::Vec;

use crate::{Error, ErrorKind, Result, lz};

/// The first byte of LZ11 data.
pub const MAGIC: u8 = 0x11;

/// Longest run one back reference can copy.
const MAX_RUN: usize = 0x10110;

/// The largest output that `len` input bytes can produce, used to cap a hostile size field.
fn max_output(len: usize) -> usize {
    // One flag byte and eight 4-byte tokens make the densest group.
    (len / 33 + 1).saturating_mul(8 * MAX_RUN)
}

/// True if `data` starts with the LZ11 byte and has room for a header.
pub fn is_lz11(data: &[u8]) -> bool {
    data.len() >= 4 && data[0] == MAGIC
}

/// Reads the header: the decompressed size and the header length (4 or 8).
pub fn header(src: &[u8]) -> Result<(usize, usize)> {
    let Some(&first) = src.first() else {
        return Err(Error::new(
            ErrorKind::UnexpectedEof {
                needed: 4,
                available: 0,
            },
            0,
        ));
    };
    if first != MAGIC {
        return Err(Error::invalid("not LZ11 data (first byte is not 0x11)", 0));
    }
    let eof = |needed| {
        Error::new(
            ErrorKind::UnexpectedEof {
                needed,
                available: src.len(),
            },
            0,
        )
    };
    let small = src.get(1..4).ok_or_else(|| eof(4))?;
    let size = u32::from_le_bytes([small[0], small[1], small[2], 0]);
    if size != 0 {
        return Ok((size as usize, 4));
    }
    let big = src.get(4..8).ok_or_else(|| eof(8))?;
    let size = u32::from_le_bytes([big[0], big[1], big[2], big[3]]);
    let size =
        usize::try_from(size).map_err(|_| Error::invalid("size does not fit in memory", 4))?;
    Ok((size, 8))
}

/// Decompresses LZ11 data.
pub fn decode(src: &[u8]) -> Result<Vec<u8>> {
    decode_with_limit(src, usize::MAX)
}

/// Decompresses LZ11 data, failing when the output would be larger than `limit` bytes.
pub fn decode_with_limit(src: &[u8], limit: usize) -> Result<Vec<u8>> {
    let (size, pos) = header(src)?;
    lz::check_size(size, limit, max_output(src.len()))?;
    lz::inflate(src, pos, size, 0, token)
}

// Reads a back reference as (length, distance).
fn token(src: &[u8], pos: &mut usize) -> Result<(usize, usize)> {
    let at = *pos;
    let b0 = usize::from(*src.get(at).ok_or_else(|| lz::eof(src, at, 2))?);
    Ok(match b0 >> 4 {
        0 => {
            let b = src.get(at + 1..at + 3).ok_or_else(|| lz::eof(src, at, 3))?;
            let [b1, b2] = [usize::from(b[0]), usize::from(b[1])];
            *pos += 3;
            (
                ((b0 & 0xf) << 4 | b1 >> 4) + 0x11,
                ((b1 & 0xf) << 8 | b2) + 1,
            )
        }
        1 => {
            let b = src.get(at + 1..at + 4).ok_or_else(|| lz::eof(src, at, 4))?;
            let [b1, b2, b3] = [usize::from(b[0]), usize::from(b[1]), usize::from(b[2])];
            *pos += 4;
            (
                ((b0 & 0xf) << 12 | b1 << 4 | b2 >> 4) + 0x111,
                ((b2 & 0xf) << 8 | b3) + 1,
            )
        }
        n => {
            let b1 = usize::from(*src.get(at + 1).ok_or_else(|| lz::eof(src, at, 2))?);
            *pos += 2;
            (n + 1, ((b0 & 0xf) << 8 | b1) + 1)
        }
    })
}

/// Compresses data as LZ11.
///
/// The header uses the 4-byte form when the size does not fit in 3 bytes. Inputs larger than 4 GiB are an
/// error.
pub fn encode(src: &[u8]) -> Result<Vec<u8>> {
    let size =
        u32::try_from(src.len()).map_err(|_| Error::invalid("data is too large for LZ11", 0))?;
    let mut out = Vec::with_capacity(src.len() / 2 + 16);
    out.push(MAGIC);
    if size <= 0xff_ffff && size != 0 {
        out.extend_from_slice(&size.to_le_bytes()[..3]);
    } else {
        out.extend_from_slice(&[0, 0, 0]);
        out.extend_from_slice(&size.to_le_bytes());
    }
    lz::deflate(src, &mut out, MAX_RUN, 1, 0, push_match);
    Ok(out)
}

fn push_match(out: &mut Vec<u8>, len: usize, dist: usize, _: usize) {
    let d = dist - 1;
    if len > 0x110 {
        let v = len - 0x111;
        out.extend_from_slice(&[
            0x10 | (v >> 12) as u8,
            (v >> 4) as u8,
            ((v & 0xf) << 4 | d >> 8) as u8,
            d as u8,
        ]);
    } else if len > 0x10 {
        let v = len - 0x11;
        out.extend_from_slice(&[(v >> 4) as u8, ((v & 0xf) << 4 | d >> 8) as u8, d as u8]);
    } else {
        out.extend_from_slice(&[((len - 1) << 4 | d >> 8) as u8, d as u8]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    // Stores `data` as literals only.
    fn literals(data: &[u8]) -> Vec<u8> {
        let mut out = vec![MAGIC];
        out.extend_from_slice(&(data.len() as u32).to_le_bytes()[..3]);
        for chunk in data.chunks(8) {
            out.push(0);
            out.extend_from_slice(chunk);
        }
        out
    }

    #[test]
    fn literal_bytes() {
        assert_eq!(decode(&literals(b"hello world")).unwrap(), b"hello world");
        assert_eq!(decode(&[MAGIC, 0, 0, 0, 0, 0, 0, 0]).unwrap(), b"");
    }

    #[test]
    fn short_reference() {
        // "ab" then a 2-byte reference copying 4 bytes from 2 back.
        let src = [MAGIC, 6, 0, 0, 0b0010_0000, b'a', b'b', 0x30, 0x01];
        assert_eq!(decode(&src).unwrap(), b"ababab");
    }

    #[test]
    fn medium_and_long_references() {
        // "x" then a 3-byte reference of 0x11 + 0x0f = 0x20 bytes at distance 1.
        let src = [MAGIC, 0x21, 0, 0, 0b0100_0000, b'x', 0x00, 0xf0, 0x00];
        assert_eq!(decode(&src).unwrap(), vec![b'x'; 0x21]);
        // "y" then a 4-byte reference of 0x111 + 0x10 bytes at distance 1.
        let n = 0x111 + 0x10;
        let src = [
            MAGIC,
            (n + 1) as u8,
            ((n + 1) >> 8) as u8,
            0,
            0b0100_0000,
            b'y',
            0x10,
            0x01,
            0x00,
            0x00,
        ];
        assert_eq!(decode(&src).unwrap(), vec![b'y'; n + 1]);
    }

    #[test]
    fn four_byte_size_header() {
        let mut src = vec![MAGIC, 0, 0, 0, 3, 0, 0, 0, 0];
        src.extend_from_slice(b"abc");
        assert_eq!(header(&src).unwrap(), (3, 8));
        assert_eq!(decode(&src).unwrap(), b"abc");
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(decode(b"").is_err());
        assert!(decode(&[0x10, 1, 0, 0, 0, 0]).is_err());
        assert!(decode(&[MAGIC, 0, 0]).is_err());
        assert!(decode(&[MAGIC, 0, 0, 0, 1, 0]).is_err());
        // Truncated literal run.
        let mut src = literals(b"abcdef");
        src.truncate(src.len() - 2);
        assert!(decode(&src).is_err());
        // A reference before any output.
        assert!(decode(&[MAGIC, 4, 0, 0, 0x80, 0x30, 0x00]).is_err());
        // Truncated 4-byte token.
        assert!(decode(&[MAGIC, 4, 0, 0, 0x80, 0x10, 0x00]).is_err());
    }

    fn round_trip(data: &[u8]) {
        let packed = encode(data).unwrap();
        assert_eq!(decode(&packed).unwrap(), data, "len {}", data.len());
    }

    #[test]
    fn encode_round_trips() {
        round_trip(b"");
        round_trip(b"a");
        round_trip(b"abcabcabcabcabcabcabcabc");
        round_trip(&vec![0u8; 0x20000]);
        round_trip(
            &(0..0x3000u32)
                .map(|i| (i * 7 % 251) as u8)
                .collect::<Vec<_>>(),
        );
        let mut seed = 1u32;
        let noise: Vec<u8> = (0..5000)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 24) as u8 & 0x0f
            })
            .collect();
        round_trip(&noise);
        // Every run length around the token size limits.
        for len in [3, 16, 17, 0x110, 0x111, 0x200, 0x10110, 0x10111] {
            let mut data = b"xyz".to_vec();
            data.extend(core::iter::repeat_n(b'q', len));
            data.extend_from_slice(b"end");
            round_trip(&data);
        }
    }

    #[test]
    fn encode_shrinks_repeats() {
        let data = vec![5u8; 0x10000];
        assert!(encode(&data).unwrap().len() < 32);
        assert_eq!(&encode(b"abc").unwrap()[..4], [MAGIC, 3, 0, 0]);
        // An empty input needs the 4-byte size form, since a 3-byte zero means a 4-byte size follows.
        assert_eq!(encode(b"").unwrap(), [MAGIC, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn hostile_size_is_capped() {
        let src = [MAGIC, 0xff, 0xff, 0xff, 0];
        assert!(matches!(
            decode(&src).unwrap_err().kind(),
            ErrorKind::TooLarge { .. }
        ));
        assert!(decode_with_limit(&literals(b"abc"), 2).is_err());
        assert!(decode_with_limit(&literals(b"abc"), 3).is_ok());
    }
}
