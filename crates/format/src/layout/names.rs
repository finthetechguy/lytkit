//! The `txl1` and `fnl1` sections: lists of texture and font file names.
//!
//! The body is a count, a reserved field, one offset per name from the start of the offset table, then
//! the zero-terminated names, padded to 4 bytes.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Context, Error, Result};
use crate::reader::Reader;
use crate::text::{read_cstring, write_cstring};
use crate::writer::Writer;

/// A list of file names, used by `txl1` (textures) and `fnl1` (fonts).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameList {
    /// The names in order. Materials and text boxes refer to them by index.
    pub names: Vec<String>,
    /// Field after the count, normally zero.
    pub reserved: u16,
}

impl NameList {
    /// Magic of the texture list.
    pub const TEXTURES: [u8; 4] = *b"txl1";
    /// Magic of the font list.
    pub const FONTS: [u8; 4] = *b"fnl1";

    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let count = usize::from(r.u16()?);
        let reserved = r.u16()?;
        let table = r.pos();
        let count = r.check_count(count, 4)?;
        let mut names = Vec::with_capacity(count);
        for i in 0..count {
            let offset = r.peek_u32(table + i * 4).context(("name", i))? as usize;
            let mut at = r.at(table.saturating_add(offset)).context(("name", i))?;
            names.push(read_cstring(&mut at).context(("name", i))?);
        }
        Ok(NameList { names, reserved })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        let count = u16::try_from(self.names.len())
            .map_err(|_| Error::invalid("too many names", w.pos()))?;
        w.u16(count);
        w.u16(self.reserved);
        let table = w.pos();
        let slots: Vec<_> = self.names.iter().map(|_| w.reserve_u32()).collect();
        for (slot, name) in slots.into_iter().zip(&self.names) {
            w.patch_offset(slot, table)?;
            write_cstring(w, name)?;
        }
        w.align(4);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Endian;
    use alloc::vec;

    #[test]
    fn round_trip() {
        let list = NameList {
            names: vec!["a.bclim".into(), "bb.bclim".into()],
            reserved: 0,
        };
        let mut w = Writer::new(Endian::Little);
        list.write(&mut w).unwrap();
        let bytes = w.into_inner();
        assert_eq!(&bytes[..12], [2, 0, 0, 0, 8, 0, 0, 0, 16, 0, 0, 0]);
        assert_eq!(bytes.len(), 12 + 8 + 9 + 3);
        assert_eq!(
            NameList::read(&mut Reader::new(&bytes, Endian::Little)).unwrap(),
            list
        );
    }

    #[test]
    fn bad_offsets_are_errors() {
        let bytes = [1, 0, 0, 0, 0xff, 0, 0, 0];
        assert!(NameList::read(&mut Reader::new(&bytes, Endian::Little)).is_err());
        let bytes = [0xff, 0xff, 0, 0];
        assert!(NameList::read(&mut Reader::new(&bytes, Endian::Little)).is_err());
    }
}
