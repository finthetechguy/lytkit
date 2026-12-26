//! Byte writer with alignment and back-patching.

use alloc::vec::Vec;

use crate::error::{Error, ErrorKind, Result};
use crate::reader::Endian;

/// A slot reserved for a value that is written later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "a reserved slot stays zero until it is filled"]
pub struct Slot {
    pos: usize,
    size: usize,
    endian: Endian,
}

impl Slot {
    /// Position of the slot in the output.
    pub fn pos(&self) -> usize {
        self.pos
    }
}

/// Writes bytes into a growing buffer.
#[derive(Debug, Clone)]
pub struct Writer {
    buf: Vec<u8>,
    endian: Endian,
    pub(crate) cafe: Option<u32>,
}

macro_rules! write_int {
    ($name:ident, $ty:ty) => {
        #[doc = concat!("Writes a `", stringify!($ty), "` in the current byte order.")]
        pub fn $name(&mut self, v: $ty) {
            match self.endian {
                Endian::Little => self.buf.extend_from_slice(&v.to_le_bytes()),
                Endian::Big => self.buf.extend_from_slice(&v.to_be_bytes()),
            }
        }
    };
}

impl Writer {
    /// Creates an empty writer.
    pub fn new(endian: Endian) -> Self {
        Writer {
            buf: Vec::new(),
            endian,
            cafe: None,
        }
    }

    /// Current length of the output.
    pub fn pos(&self) -> usize {
        self.buf.len()
    }

    /// The bytes written so far.
    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    /// Returns the output.
    pub fn into_inner(self) -> Vec<u8> {
        self.buf
    }

    /// The current byte order.
    pub fn endian(&self) -> Endian {
        self.endian
    }

    /// Changes the byte order.
    pub fn set_endian(&mut self, endian: Endian) {
        self.endian = endian;
    }

    /// Writes raw bytes.
    pub fn bytes(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }

    /// Writes bytes and a zero byte after them.
    pub fn cstr(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
        self.buf.push(0);
    }

    /// Writes `n` copies of `fill`.
    pub fn fill(&mut self, n: usize, fill: u8) {
        self.buf.resize(self.buf.len() + n, fill);
    }

    /// Pads with zeros up to the next multiple of `align`.
    pub fn align(&mut self, align: usize) {
        if align > 1 {
            let pad = (align - self.buf.len() % align) % align;
            self.fill(pad, 0);
        }
    }

    /// Pads with zeros up to `pos`; fails if the output is already past it.
    pub fn pad_to(&mut self, pos: usize) -> Result<()> {
        if pos < self.buf.len() {
            return Err(Error::new(
                ErrorKind::Invalid("pad target is behind the output"),
                pos,
            ));
        }
        self.buf.resize(pos, 0);
        Ok(())
    }

    /// Writes a `u8`.
    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    /// Writes an `i8`.
    pub fn i8(&mut self, v: i8) {
        self.buf.push(v as u8);
    }

    write_int!(u16, u16);
    write_int!(i16, i16);
    write_int!(u32, u32);
    write_int!(i32, i32);
    write_int!(u64, u64);

    /// Writes the low 24 bits of `v`.
    pub fn u24(&mut self, v: u32) {
        let b = match self.endian {
            Endian::Little => {
                let b = v.to_le_bytes();
                [b[0], b[1], b[2]]
            }
            Endian::Big => {
                let b = v.to_be_bytes();
                [b[1], b[2], b[3]]
            }
        };
        self.buf.extend_from_slice(&b);
    }

    /// Writes an `f32` in the current byte order.
    pub fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }

    /// Writes a length or offset as a `u32`, failing when it does not fit.
    pub fn u32_usize(&mut self, v: usize) -> Result<()> {
        let v = u32::try_from(v)
            .map_err(|_| Error::invalid("value does not fit in 32 bits", self.pos()))?;
        self.u32(v);
        Ok(())
    }

    /// Reserves a zeroed `u32` to fill in later with [`Writer::patch_u32`].
    pub fn reserve_u32(&mut self) -> Slot {
        self.reserve(4)
    }

    /// Reserves a zeroed `u16` to fill in later with [`Writer::patch_u16`].
    pub fn reserve_u16(&mut self) -> Slot {
        self.reserve(2)
    }

    fn reserve(&mut self, size: usize) -> Slot {
        let slot = Slot {
            pos: self.buf.len(),
            size,
            endian: self.endian,
        };
        self.fill(size, 0);
        slot
    }

    fn slot_bytes(&mut self, slot: Slot, size: usize) -> Result<&mut [u8]> {
        if slot.size != size {
            return Err(Error::invalid("slot size mismatch", slot.pos));
        }
        let len = self.buf.len();
        slot.pos
            .checked_add(size)
            .and_then(|end| self.buf.get_mut(slot.pos..end))
            .ok_or_else(|| {
                Error::new(
                    ErrorKind::OutOfBounds {
                        start: slot.pos,
                        len: size,
                    },
                    len,
                )
            })
    }

    /// Fills a `u32` slot, in the byte order it was reserved with.
    pub fn patch_u32(&mut self, slot: Slot, v: u32) -> Result<()> {
        let b = match slot.endian {
            Endian::Little => v.to_le_bytes(),
            Endian::Big => v.to_be_bytes(),
        };
        self.slot_bytes(slot, 4)?.copy_from_slice(&b);
        Ok(())
    }

    /// Fills a `u16` slot, in the byte order it was reserved with.
    pub fn patch_u16(&mut self, slot: Slot, v: u16) -> Result<()> {
        let b = match slot.endian {
            Endian::Little => v.to_le_bytes(),
            Endian::Big => v.to_be_bytes(),
        };
        self.slot_bytes(slot, 2)?.copy_from_slice(&b);
        Ok(())
    }

    /// Fills a `u32` slot with a length or offset, failing when it does not fit.
    pub fn patch_usize(&mut self, slot: Slot, v: usize) -> Result<()> {
        let v = u32::try_from(v)
            .map_err(|_| Error::invalid("value does not fit in 32 bits", slot.pos))?;
        self.patch_u32(slot, v)
    }

    /// Fills a `u32` slot with the distance from `from` to the current position.
    pub fn patch_offset(&mut self, slot: Slot, from: usize) -> Result<()> {
        let d = self
            .pos()
            .checked_sub(from)
            .ok_or_else(|| Error::invalid("offset is negative", slot.pos))?;
        self.patch_usize(slot, d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::Reader;

    #[test]
    fn both_endians() {
        let mut w = Writer::new(Endian::Little);
        w.u16(0x0201);
        w.u24(0x050403);
        w.set_endian(Endian::Big);
        w.u16(0x0607);
        w.u24(0x08090a);
        w.i8(-1);
        assert_eq!(w.as_slice(), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0xff]);
    }

    #[test]
    fn round_trip_with_reader() {
        for endian in [Endian::Little, Endian::Big] {
            let mut w = Writer::new(endian);
            w.u8(0xab);
            w.i16(-2);
            w.u32(0xdead_beef);
            w.i32(-123_456);
            w.u64(0x0123_4567_89ab_cdef);
            w.f32(-0.5);
            w.u24(0x00ab_cdef);
            w.cstr(b"name");
            let buf = w.into_inner();
            let mut r = Reader::new(&buf, endian);
            assert_eq!(r.u8().unwrap(), 0xab);
            assert_eq!(r.i16().unwrap(), -2);
            assert_eq!(r.u32().unwrap(), 0xdead_beef);
            assert_eq!(r.i32().unwrap(), -123_456);
            assert_eq!(r.u64().unwrap(), 0x0123_4567_89ab_cdef);
            assert_eq!(r.f32().unwrap(), -0.5);
            assert_eq!(r.u24().unwrap(), 0x00ab_cdef);
            assert_eq!(r.cstr().unwrap(), b"name");
            assert_eq!(r.remaining(), 0);
        }
    }

    #[test]
    fn align_and_pad() {
        let mut w = Writer::new(Endian::Little);
        w.u8(1);
        w.align(4);
        assert_eq!(w.pos(), 4);
        w.align(4);
        assert_eq!(w.pos(), 4);
        w.pad_to(6).unwrap();
        assert_eq!(w.as_slice(), [1, 0, 0, 0, 0, 0]);
        assert!(w.pad_to(2).is_err());
    }

    #[test]
    fn slots_keep_their_byte_order() {
        let mut w = Writer::new(Endian::Big);
        let a = w.reserve_u32();
        w.set_endian(Endian::Little);
        let b = w.reserve_u16();
        w.u8(9);
        w.patch_u32(a, 0x0102_0304).unwrap();
        w.patch_u16(b, 0x0506).unwrap();
        assert_eq!(w.as_slice(), [1, 2, 3, 4, 6, 5, 9]);
        assert!(w.patch_u16(a, 0).is_err());
        let c = w.reserve_u32();
        w.u16(0);
        w.patch_offset(c, a.pos()).unwrap();
        assert_eq!(&w.as_slice()[7..11], 13u32.to_le_bytes());
        assert!(w.patch_offset(c, 100).is_err());
    }
}
