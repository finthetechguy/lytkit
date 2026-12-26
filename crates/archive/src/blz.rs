//! BLZ stores a plain prefix followed by LZ tokens read from the end.

use crate::{Error, Result, lz};
use alloc::vec::Vec;

struct Footer {
    start: usize,
    end: usize,
    size: usize,
}

fn footer(src: &[u8]) -> Option<Footer> {
    let &[a, b, c, h, d, e, f, g] = src.last_chunk()?;
    let packed = u32::from_le_bytes([a, b, c, 0]) as usize;
    let extra = u32::from_le_bytes([d, e, f, g]) as usize;
    let start = src.len().checked_sub(packed)?;
    let end = src.len().checked_sub(h as usize)?;
    if !(8..=11).contains(&h)
        || extra == 0
        || start >= end
        || src[end..src.len() - 8].iter().any(|&b| b != 0xff)
    {
        return None;
    }
    let size = src.len().checked_add(extra)?;
    (size - start <= (end - start) * 9).then_some(Footer { start, end, size })
}

/// Checks the BLZ footer and tokens without allocating the output.
pub fn is_blz(src: &[u8]) -> bool {
    footer(src).is_some_and(|f| walk(src, &f, |_| {}).is_ok())
}

/// Decompresses BLZ data.
pub fn decode(src: &[u8]) -> Result<Vec<u8>> {
    decode_with_limit(src, usize::MAX)
}

/// Decompresses BLZ data up to a maximum output size.
pub fn decode_with_limit(src: &[u8], limit: usize) -> Result<Vec<u8>> {
    let footer = footer(src)
        .ok_or_else(|| Error::invalid("invalid BLZ footer", src.len().saturating_sub(8)))?;
    let Footer { start, size, .. } = footer;
    lz::check_size(size, limit, size)?;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&src[..start]);
    walk(src, &footer, |token| match token {
        Token::Literal(byte) => out.push(byte),
        Token::Copy(len, dist) => {
            for _ in 0..len {
                out.push(out[out.len() - dist]);
            }
        }
    })?;
    out[start..].reverse();
    Ok(out)
}

enum Token {
    Literal(u8),
    Copy(usize, usize),
}

fn walk(
    src: &[u8],
    &Footer { start, end, size }: &Footer,
    mut emit: impl FnMut(Token),
) -> Result<()> {
    let mut written = start;
    let mut stream = src[start..end].iter().rev().copied();
    while let Some(flags) = stream.next() {
        if stream.len() == 0 {
            return Err(Error::invalid("missing BLZ token", start));
        }
        for bit in (0..8).rev() {
            let at = start + stream.len();
            let Some(byte) = stream.next() else { break };
            if flags >> bit & 1 == 0 {
                if written == size {
                    return Err(Error::invalid("extra BLZ literal", at - 1));
                }
                emit(Token::Literal(byte));
                written += 1;
            } else {
                let low = stream
                    .next()
                    .ok_or_else(|| Error::invalid("short BLZ token", at - 1))?;
                let len = usize::from(byte >> 4) + 3;
                let dist = usize::from(u16::from_be_bytes([byte & 15, low])) + 3;
                if dist > written - start || len > size - written {
                    return Err(Error::invalid("invalid BLZ back reference", at - 2));
                }
                emit(Token::Copy(len, dist));
                written += len;
            }
        }
    }
    if written != size {
        return Err(Error::invalid("short BLZ stream", start));
    }
    Ok(())
}

/// Compresses data as BLZ, failing if the result cannot fit in a smaller file.
pub fn encode(src: &[u8]) -> Result<Vec<u8>> {
    if src.len() > 0xff_ffff {
        return Err(Error::invalid("data is too large for BLZ", 0));
    }
    let reversed: Vec<_> = src.iter().rev().copied().collect();
    let mut stream = Vec::new();
    let (mut saved, mut packed) = (0, 0);
    // Stop at the largest saving so in-place decoding cannot overwrite unread tokens.
    lz::deflate(&reversed, &mut stream, 18, 3, 0, |out, len, dist, pos| {
        let token = ((len - 3) << 12) | (dist - 3);
        out.extend_from_slice(&(token as u16).to_be_bytes());
        let gain = (pos + len).saturating_sub(out.len());
        if gain > saved {
            saved = gain;
            packed = out.len();
        }
    });
    let prefix = src.len() - saved - packed;
    let total = (prefix + packed).next_multiple_of(4) + 8;
    if total >= src.len() {
        return Err(Error::invalid("BLZ cannot shrink the data", 0));
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&src[..prefix]);
    out.extend(stream[..packed].iter().rev());
    let header = total - out.len();
    out.resize(total - 8, 0xff);
    out.extend_from_slice(&((total - prefix) as u32).to_le_bytes()[..3]);
    out.push(header as u8);
    out.extend_from_slice(&((src.len() - total) as u32).to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_and_overlapping_match() {
        // Read three literals, then copy 18 bytes from distance three.
        let mut src = *b"ok\x00\xf0abc\x10\x0e\0\0\x08\x07\0\0\0";
        assert_eq!(decode(&src).unwrap(), b"okabcabcabcabcabcabcabc");
        assert!(decode_with_limit(&src, 22).is_err());
        src[2] = 1;
        assert!(decode(&src).is_err());
        for n in 0..src.len() {
            assert!(decode(&src[..n]).is_err());
        }
    }

    #[test]
    fn compression_round_trip() {
        assert!(encode(b"abc").is_err());
        for n in 60..90 {
            let data: Vec<_> = (0..n).chain(core::iter::repeat_n(42, 500)).collect();
            let packed = encode(&data).unwrap();
            assert_eq!(packed.len() % 4, 0);
            assert_eq!(decode(&packed).unwrap(), data);
        }
    }
}
