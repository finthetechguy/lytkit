//! LZ10 compression: a `0x10` byte, the decompressed size, then flag bytes and tokens.
//!
//! The size is 3 bytes little-endian. Each flag byte covers the next 8 tokens, most significant bit first. A
//! clear bit is one literal byte. A set bit is a 2-byte back reference: 4 bits of length minus 3, then 12
//! bits of distance minus 1.

use alloc::vec::Vec;

use crate::{Error, ErrorKind, Result, lz};

/// The first byte of LZ10 data.
pub const MAGIC: u8 = 0x10;

/// Longest run one back reference can copy.
const MAX_RUN: usize = 18;

/// Shortest distance the encoder uses, since a decoder that writes 16 bits at a time cannot use 1.
const MIN_DIST: usize = 2;

/// Largest size the header can hold.
const MAX_SIZE: usize = 0xff_ffff;

/// True if `data` starts with the LZ10 byte and has room for a header.
pub fn is_lz10(data: &[u8]) -> bool {
    data.len() >= 4 && data[0] == MAGIC
}

/// Reads the header: the decompressed size and the header length (4).
pub fn header(src: &[u8]) -> Result<(usize, usize)> {
    if src.first().is_some_and(|&b| b != MAGIC) {
        return Err(Error::invalid("not LZ10 data (first byte is not 0x10)", 0));
    }
    let Some(&[_, a, b, c]) = src.first_chunk::<4>() else {
        return Err(Error::new(
            ErrorKind::UnexpectedEof {
                needed: 4,
                available: src.len(),
            },
            0,
        ));
    };
    Ok((u32::from_le_bytes([a, b, c, 0]) as usize, 4))
}

/// Decompresses LZ10 data.
pub fn decode(src: &[u8]) -> Result<Vec<u8>> {
    decode_with_limit(src, usize::MAX)
}

/// Decompresses LZ10 data, failing when the output would be larger than `limit` bytes.
pub fn decode_with_limit(src: &[u8], limit: usize) -> Result<Vec<u8>> {
    let (size, pos) = header(src)?;
    // One flag byte and eight 2-byte tokens make the densest group.
    let possible = (src.len() / 17 + 1).saturating_mul(8 * MAX_RUN);
    lz::check_size(size, limit, possible)?;
    lz::inflate(src, pos, size, 0, token)
}

// Reads a back reference as (length, distance).
fn token(src: &[u8], pos: &mut usize) -> Result<(usize, usize)> {
    let at = *pos;
    let Some(&[b0, b1]) = src.get(at..).and_then(<[u8]>::first_chunk::<2>) else {
        return Err(lz::eof(src, at, 2));
    };
    *pos += 2;
    Ok((
        usize::from(b0 >> 4) + 3,
        (usize::from(b0 & 0xf) << 8 | usize::from(b1)) + 1,
    ))
}

/// Compresses data as LZ10. Inputs of 16 MiB or more are an error.
pub fn encode(src: &[u8]) -> Result<Vec<u8>> {
    if src.len() > MAX_SIZE {
        return Err(Error::invalid("data is too large for LZ10", 0));
    }
    let mut out = Vec::with_capacity(src.len() / 2 + 16);
    out.push(MAGIC);
    out.extend_from_slice(&(src.len() as u32).to_le_bytes()[..3]);
    lz::deflate(src, &mut out, MAX_RUN, MIN_DIST, 0, |out, len, dist, _| {
        let d = dist - 1;
        out.extend_from_slice(&[((len - 3) << 4 | d >> 8) as u8, d as u8]);
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn references() {
        // "ab" then a reference copying 4 bytes from 2 back.
        let src = [MAGIC, 6, 0, 0, 0b0010_0000, b'a', b'b', 0x10, 0x01];
        assert_eq!(decode(&src).unwrap(), b"ababab");
    }

    #[test]
    fn bad_input_is_an_error() {
        assert!(decode(b"").is_err());
        assert!(decode(&[0x11, 1, 0, 0, 0, 0]).is_err());
        assert!(decode(&[MAGIC, 0, 0]).is_err());
        assert!(decode(&[MAGIC, 4, 0, 0, 0x80, 0x10]).is_err());
        assert!(decode(&[MAGIC, 4, 0, 0, 0x80, 0x10, 0x00]).is_err());
        assert!(decode_with_limit(&[MAGIC, 2, 0, 0, 0, 1, 2], 1).is_err());
        assert!(encode(&vec![0; MAX_SIZE + 1]).is_err());
    }

    #[test]
    fn encode_round_trips() {
        let mixed: Vec<u8> = (0..0x3000u32).map(|i| (i * 7 % 251) as u8).collect();
        for data in [&b""[..], b"a", b"abcabcabcabcabc", &[0; 0x5000], &mixed] {
            let packed = encode(data).unwrap();
            assert_eq!(decode(&packed).unwrap(), data, "len {}", data.len());
        }
    }
}
