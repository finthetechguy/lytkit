//! Yaz0 streams use big-endian sizes and set flag bits for literals.

use crate::{Endian, Reader, Result, Writer, lz};
use alloc::vec::Vec;

const MAX_RUN: usize = 273;

/// Decompresses a Yaz0 stream.
pub fn decode(src: &[u8]) -> Result<Vec<u8>> {
    decode_with_limit(src, usize::MAX)
}

/// Rejects streams whose declared size exceeds the limit.
pub fn decode_with_limit(src: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut r = Reader::new(src, Endian::Big);
    r.expect_magic(*b"Yaz0")?;
    let size = r.u32_usize()?;
    r.skip(8)?;
    lz::check_size(
        size,
        limit,
        (r.remaining() / 25 + 1).saturating_mul(8 * MAX_RUN),
    )?;
    lz::inflate(src, 16, size, 0xff, |src, pos| {
        let mut token = Reader::new(src, Endian::Big).at(*pos)?;
        let pair = usize::from(token.u16()?);
        let len = match pair >> 12 {
            0 => 18 + usize::from(token.u8()?),
            n => n + 2,
        };
        *pos = token.offset();
        Ok((len, (pair & 4095) + 1))
    })
}

/// The data alignment that Wii U software expects for an archive.
const ARCHIVE_ALIGNMENT: u32 = 0x2000;

/// Compresses bytes with a 4 KiB sliding window.
///
/// The header asks for 0x2000 byte alignment if `src` is a SARC archive.
pub fn encode(src: &[u8]) -> Result<Vec<u8>> {
    let mut w = Writer::new(Endian::Big);
    w.bytes(b"Yaz0");
    w.u32_usize(src.len())?;
    let align = if src.starts_with(b"SARC") {
        ARCHIVE_ALIGNMENT
    } else {
        0
    };
    w.u32(align);
    w.fill(4, 0);
    let mut out = w.into_inner();
    lz::deflate(src, &mut out, MAX_RUN, 1, 0xff, |out, len, dist, _| {
        let code = if len >= 18 { 0 } else { len - 2 };
        out.extend_from_slice(&(((code << 12) | (dist - 1)) as u16).to_be_bytes());
        if len >= 18 {
            out.push((len - 18) as u8);
        }
    });
    Ok(out)
}

/// Compresses bytes and keeps the alignment of the stream `original`.
pub fn encode_like(src: &[u8], original: &[u8]) -> Result<Vec<u8>> {
    let mut out = encode(src)?;
    if original.starts_with(b"Yaz0")
        && let Some(fields) = original.get(8..16)
    {
        out[8..16].copy_from_slice(fields);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alignment_field() {
        let new = encode(b"SARC1234").unwrap();
        assert_eq!(new[8..16], [0, 0, 0x20, 0, 0, 0, 0, 0]);
        assert_eq!(encode(b"text").unwrap()[8..16], [0; 8]);
        let mut old = new;
        old[8..16].copy_from_slice(&[0, 0, 1, 0, 0, 0, 0, 7]);
        assert_eq!(encode_like(b"SARC5", &old).unwrap()[8..16], old[8..16]);
        assert_eq!(encode_like(b"text", b"SARC").unwrap()[8..16], [0; 8]);
    }
    #[test]
    fn overlap_and_limits() {
        let mut stream = encode(b"aaaaaa").unwrap();
        assert_eq!(&stream[16..], &[0x80, b'a', 0x30, 0]);
        assert_eq!(decode(&stream).unwrap(), b"aaaaaa");
        assert!(decode_with_limit(&stream, 5).is_err());
        stream.pop();
        assert!(decode(&stream).is_err());
        for n in [0, 1, 18, 19, 274, 5000] {
            let data = alloc::vec![42;n];
            assert_eq!(decode(&encode(&data).unwrap()).unwrap(), data);
        }
    }
}
