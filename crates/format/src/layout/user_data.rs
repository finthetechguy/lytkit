//! The `usd1` section: named values attached to the pane or layout before it.
//!
//! The body is a count, a reserved field, then 12-byte entries. Each entry holds a name offset and a data
//! offset (both from the start of the entry), a value count, a kind and a reserved byte. With any string
//! value, the data and name of each entry follow in turn, otherwise all data comes before all names.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Context, Error, Result};
use crate::reader::Reader;
use crate::text::{read_cstring, write_cstring};
use crate::writer::Writer;

/// The `usd1` section.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserData {
    /// The entries in order.
    pub entries: Vec<UserDataEntry>,
    /// Field after the count, normally zero.
    pub reserved: u16,
}

/// One named value.
#[derive(Debug, Clone, PartialEq)]
pub struct UserDataEntry {
    /// Name of the entry.
    pub name: String,
    /// The value.
    pub value: UserDataValue,
    /// Byte after the kind, normally zero.
    pub reserved: u8,
}

/// The value of a user data entry.
#[derive(Debug, Clone, PartialEq)]
pub enum UserDataValue {
    /// Kind 0: a string.
    String(String),
    /// Kind 1: a list of integers.
    Ints(Vec<i32>),
    /// Kind 2: a list of floats.
    Floats(Vec<f32>),
}

impl UserDataValue {
    fn kind(&self) -> u8 {
        match self {
            UserDataValue::String(_) => 0,
            UserDataValue::Ints(_) => 1,
            UserDataValue::Floats(_) => 2,
        }
    }

    fn count(&self) -> usize {
        match self {
            UserDataValue::String(s) => s.len(),
            UserDataValue::Ints(v) => v.len(),
            UserDataValue::Floats(v) => v.len(),
        }
    }
}

const ENTRY_SIZE: usize = 12;

impl UserData {
    /// The section magic.
    pub const MAGIC: [u8; 4] = *b"usd1";

    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let count = usize::from(r.u16()?);
        let reserved = r.u16()?;
        let count = r.check_count(count, ENTRY_SIZE)?;
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            entries.push(read_entry(r).context(("entry", i))?);
        }
        Ok(UserData { entries, reserved })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        let count = u16::try_from(self.entries.len())
            .map_err(|_| Error::invalid("too many user data entries", w.pos()))?;
        w.u16(count);
        w.u16(self.reserved);
        let mut slots = Vec::with_capacity(self.entries.len());
        for e in &self.entries {
            let start = w.pos();
            let name = w.reserve_u32();
            let data = w.reserve_u32();
            let count = u16::try_from(e.value.count())
                .map_err(|_| Error::invalid("user data value is too long", w.pos()))?;
            w.u16(count);
            w.u8(e.value.kind());
            w.u8(e.reserved);
            slots.push((start, name, data));
        }
        let cafe = w.cafe.is_some();
        let in_turn = cafe
            || self
                .entries
                .iter()
                .any(|e| matches!(e.value, UserDataValue::String(_)));
        if cafe {
            for (e, &(start, _, data)) in self.entries.iter().zip(&slots) {
                if !matches!(e.value, UserDataValue::String(_)) {
                    w.patch_offset(data, start)?;
                    write_value(w, &e.value);
                }
            }
        }
        for (i, (e, &(start, name, data))) in self.entries.iter().zip(&slots).enumerate() {
            if !cafe || matches!(e.value, UserDataValue::String(_)) {
                if !matches!(e.value, UserDataValue::String(_)) {
                    w.align(4);
                }
                w.patch_offset(data, start).context(("entry", i))?;
                write_value(w, &e.value);
            }
            if in_turn {
                w.patch_offset(name, start).context(("entry", i))?;
                write_cstring(w, &e.name)?;
            }
        }
        if !in_turn {
            for (i, (e, &(start, name, _))) in self.entries.iter().zip(&slots).enumerate() {
                w.patch_offset(name, start).context(("entry", i))?;
                write_cstring(w, &e.name)?;
            }
        }
        w.align(4);
        Ok(())
    }
}

fn write_value(w: &mut Writer, value: &UserDataValue) {
    match value {
        // The stored count gives the length, so a zero byte inside is kept.
        UserDataValue::String(s) => {
            w.bytes(s.as_bytes());
            w.u8(0);
        }
        UserDataValue::Ints(v) => v.iter().for_each(|&x| w.i32(x)),
        UserDataValue::Floats(v) => v.iter().for_each(|&x| w.f32(x)),
    }
}
fn read_entry(r: &mut Reader<'_>) -> Result<UserDataEntry> {
    let start = r.pos();
    let name_offset = r.u32_usize()?;
    let data_offset = r.u32_usize()?;
    let count = usize::from(r.u16()?);
    let kind_at = r.pos();
    let kind = r.u8()?;
    let reserved = r.u8()?;
    let mut name = r.at(start.saturating_add(name_offset)).context("name")?;
    let name = read_cstring(&mut name).context("name")?;
    let mut data = r.at(start.saturating_add(data_offset)).context("data")?;
    let value = match kind {
        0 => {
            let bytes = data.bytes(count).context("data")?;
            let s = String::from_utf8(bytes.to_vec())
                .map_err(|_| data.invalid_at(start + data_offset, "string is not valid UTF-8"))?;
            UserDataValue::String(s)
        }
        1 => {
            let count = data.check_count(count, 4)?;
            UserDataValue::Ints((0..count).map(|_| data.i32()).collect::<Result<_>>()?)
        }
        2 => {
            let count = data.check_count(count, 4)?;
            UserDataValue::Floats((0..count).map(|_| data.f32()).collect::<Result<_>>()?)
        }
        _ => return Err(r.invalid_at(kind_at, "unknown user data kind")),
    };
    Ok(UserDataEntry {
        name,
        value,
        reserved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Endian;
    use alloc::vec;

    #[test]
    fn matches_known_layout() {
        // Two string entries, laid out as real files do.
        let mut body = vec![2, 0, 0, 0];
        for v in [0x1au32, 0x18, 1] {
            body.extend_from_slice(&v.to_le_bytes()[..if v == 1 { 2 } else { 4 }]);
        }
        body.extend_from_slice(&[0, 0]);
        for v in [0x22u32, 0x13, 14] {
            body.extend_from_slice(&v.to_le_bytes()[..if v == 14 { 2 } else { 4 }]);
        }
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(b"0\0PSTR\0T_TotalCoin_01\0CopyTo00\0\0");
        let data = UserData::read(&mut Reader::new(&body, Endian::Little)).unwrap();
        assert_eq!(
            data.entries[1],
            UserDataEntry {
                name: "CopyTo00".into(),
                value: UserDataValue::String("T_TotalCoin_01".into()),
                reserved: 0
            }
        );
        let mut w = Writer::new(Endian::Little);
        data.write(&mut w).unwrap();
        assert_eq!(w.into_inner(), body);
    }

    #[test]
    fn numbers_come_before_names() {
        let mut body = vec![2, 0, 0, 0];
        for (name, data, kind) in [(0x20u32, 0x18u32, 1u8), (0x19, 0x10, 2)] {
            body.extend_from_slice(&name.to_le_bytes());
            body.extend_from_slice(&data.to_le_bytes());
            body.extend_from_slice(&[1, 0, kind, 0]);
        }
        body.extend_from_slice(&(-2i32).to_le_bytes());
        body.extend_from_slice(&0.4f32.to_le_bytes());
        body.extend_from_slice(b"Ruby\0AdjustRate\0");
        body.resize(body.len().next_multiple_of(4), 0);
        let data = UserData::read(&mut Reader::new(&body, Endian::Little)).unwrap();
        assert_eq!(data.entries[1].name, "AdjustRate");
        let mut w = Writer::new(Endian::Little);
        data.write(&mut w).unwrap();
        assert_eq!(w.into_inner(), body);
    }

    #[test]
    fn string_with_zero_byte_round_trips() {
        let data = UserData {
            entries: vec![UserDataEntry {
                name: "s".into(),
                value: UserDataValue::String("a\0b".into()),
                reserved: 0,
            }],
            reserved: 0,
        };
        let mut w = Writer::new(Endian::Little);
        data.write(&mut w).unwrap();
        let bytes = w.into_inner();
        assert_eq!(
            UserData::read(&mut Reader::new(&bytes, Endian::Little)).unwrap(),
            data
        );
    }

    #[test]
    fn numbers_round_trip() {
        for endian in [Endian::Little, Endian::Big] {
            let data = UserData {
                entries: vec![
                    UserDataEntry {
                        name: "s".into(),
                        value: UserDataValue::String("abc".into()),
                        reserved: 0,
                    },
                    UserDataEntry {
                        name: "ints".into(),
                        value: UserDataValue::Ints(vec![-1, 7]),
                        reserved: 0,
                    },
                    UserDataEntry {
                        name: "floats".into(),
                        value: UserDataValue::Floats(vec![0.5]),
                        reserved: 0,
                    },
                ],
                reserved: 0,
            };
            let mut w = Writer::new(endian);
            data.write(&mut w).unwrap();
            let bytes = w.into_inner();
            assert_eq!(bytes.len() % 4, 0);
            assert_eq!(
                UserData::read(&mut Reader::new(&bytes, endian)).unwrap(),
                data
            );
        }
    }

    #[test]
    fn bad_entries_are_errors() {
        let read = |b: &[u8]| UserData::read(&mut Reader::new(b, Endian::Little));
        assert!(read(&[1, 0, 0, 0]).is_err());
        let mut body = vec![1, 0, 0, 0];
        body.extend_from_slice(&[0xff, 0, 0, 0, 12, 0, 0, 0, 1, 0, 0, 0, b'a', 0, 0, 0]);
        assert!(read(&body).is_err());
        body[4] = 12;
        body[14] = 9;
        assert!(read(&body).is_err());
        body[14] = 0;
        body[8] = 0xf0;
        assert!(read(&body).is_err());
    }
}
