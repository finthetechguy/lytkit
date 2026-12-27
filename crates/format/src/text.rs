//! Names and strings stored in files.

use alloc::borrow::Cow;
use alloc::string::String;
use core::fmt;

use crate::error::{Error, Result};
use crate::reader::Reader;
use crate::writer::Writer;

/// A name in a fixed-size field, padded with zeros.
///
/// All bytes are kept, including any bytes after the first zero, so the field writes back as it was read.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FixedName<const N: usize>(pub [u8; N]);

impl<const N: usize> FixedName<N> {
    /// Creates a name, or returns `None` when it does not fit in `N` bytes.
    pub fn new(name: &str) -> Option<Self> {
        let src = name.as_bytes();
        if src.len() > N || src.contains(&0) {
            return None;
        }
        let mut bytes = [0; N];
        bytes[..src.len()].copy_from_slice(src);
        Some(FixedName(bytes))
    }

    /// The bytes before the first zero.
    pub fn bytes(&self) -> &[u8] {
        let len = self.0.iter().position(|&b| b == 0).unwrap_or(N);
        &self.0[..len]
    }

    /// The name as text, with bytes that are not UTF-8 replaced.
    pub fn to_str(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(self.bytes())
    }

    pub(crate) fn read_width(r: &mut Reader<'_>, width: usize) -> Result<Self> {
        let mut name = Self::default();
        name.0[..width].copy_from_slice(r.bytes(width)?);
        Ok(name)
    }
    // Keeps the first bytes that fit.
    pub(crate) fn resize<const M: usize>(&self) -> FixedName<M> {
        let mut out = FixedName([0; M]);
        let len = N.min(M);
        out.0[..len].copy_from_slice(&self.0[..len]);
        out
    }
    pub(crate) fn write_width(&self, w: &mut Writer, width: usize) -> Result<()> {
        if self.0[width..].iter().any(|&x| x != 0) {
            return Err(Error::invalid("name exceeds field width", w.pos()));
        }
        w.bytes(&self.0[..width]);
        Ok(())
    }
    /// Reads the field.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(FixedName(r.array::<N>()?))
    }

    /// Writes the field.
    pub fn write(&self, w: &mut Writer) {
        w.bytes(&self.0);
    }
}

// The full name behind a shortened one, or the shortened name if it was edited.
pub(crate) fn full_name<const N: usize, const M: usize>(
    short: &FixedName<N>,
    names: &[FixedName<M>],
    index: usize,
) -> Option<FixedName<M>> {
    if let Some(name) = names.get(index).filter(|n| n.resize() == *short) {
        return Some(*name);
    }
    let mut found = names.iter().filter(|n| n.resize() == *short);
    match (found.next(), found.next()) {
        (None, _) => Some(short.resize()),
        (Some(name), None) => Some(*name),
        _ => None,
    }
}

impl<const N: usize> Default for FixedName<N> {
    fn default() -> Self {
        FixedName([0; N])
    }
}

impl<const N: usize> PartialEq<str> for FixedName<N> {
    fn eq(&self, other: &str) -> bool {
        self.bytes() == other.as_bytes()
    }
}

impl<const N: usize> PartialEq<&str> for FixedName<N> {
    fn eq(&self, other: &&str) -> bool {
        self.bytes() == other.as_bytes()
    }
}

impl<const N: usize> fmt::Debug for FixedName<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.to_str())
    }
}

impl<const N: usize> fmt::Display for FixedName<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_str())
    }
}

/// Reads a zero-terminated UTF-8 string.
pub fn read_cstring(r: &mut Reader<'_>) -> Result<String> {
    let at = r.pos();
    let bytes = r.cstr()?;
    String::from_utf8(bytes.into()).map_err(|_| r.invalid_at(at, "string is not valid UTF-8"))
}

/// Writes a string and a zero byte after it.
pub fn write_cstring(w: &mut Writer, s: &str) -> Result<()> {
    if s.as_bytes().contains(&0) {
        return Err(Error::invalid("string holds a zero byte", w.pos()));
    }
    w.cstr(s.as_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Endian;
    use alloc::string::ToString;

    #[test]
    fn fixed_name_keeps_every_byte() {
        let raw = *b"T_Title\0\0!\0\0";
        let name = FixedName(raw);
        assert_eq!(name.bytes(), b"T_Title");
        assert_eq!(name, "T_Title");
        assert_eq!(name.to_string(), "T_Title");
        let mut w = Writer::new(Endian::Little);
        name.write(&mut w);
        assert_eq!(w.as_slice(), raw);
        assert_eq!(FixedName::<4>::new("abcd").unwrap().bytes(), b"abcd");
        assert!(FixedName::<4>::new("abcde").is_none());
        assert!(FixedName::<4>::new("a\0").is_none());
    }

    #[test]
    fn cstrings() {
        let mut r = Reader::new(b"tex.bclim\0\xff\0", Endian::Little);
        assert_eq!(read_cstring(&mut r).unwrap(), "tex.bclim");
        assert!(read_cstring(&mut r).is_err());
        let mut w = Writer::new(Endian::Little);
        write_cstring(&mut w, "a").unwrap();
        assert!(write_cstring(&mut w, "a\0b").is_err());
        assert_eq!(w.as_slice(), b"a\0");
    }
}
