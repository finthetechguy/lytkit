//! SARC archives with hash-ordered files and a word-aligned name table.

use crate::{Compression, Darc, Endian, Error, File, Node, Reader, Result, Writer};
use alloc::{format, string::String, vec::Vec};

/// One SFAT record.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Stored hash, including for unnamed files.
    pub hash: u32,
    /// Full archive path when present.
    pub name: Option<String>,
    /// Member bytes as stored inside the archive.
    pub data: Vec<u8>,
    align: usize,
}

/// The largest alignment kept from the offset of a file.
const MAX_KEPT_ALIGNMENT: usize = 0x4000;

/// A SARC archive in either byte order.
#[derive(Clone, Debug)]
pub struct Sarc {
    endian: Endian,
    version: u16,
    multiplier: u32,
    entries: Vec<Entry>,
    original: Vec<u8>,
    packed: Option<Vec<u8>>,
}

fn expect_size(r: &mut Reader<'_>, size: u16) -> Result<()> {
    if r.u16()? != size {
        return Err(Error::invalid("wrong section header size", r.offset() - 2));
    }
    Ok(())
}

impl Sarc {
    /// Creates an empty version 1 archive.
    pub fn new(endian: Endian) -> Self {
        Self {
            endian,
            version: 0x100,
            multiplier: 101,
            entries: Vec::new(),
            original: Vec::new(),
            packed: None,
        }
    }

    /// Archive byte order.
    pub fn endian(&self) -> Endian {
        self.endian
    }

    /// Version from the SARC header.
    pub fn version(&self) -> u16 {
        self.version
    }

    /// Files in SFAT order.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Reads a plain archive or a Yaz0 stream.
    pub fn read_container(data: &[u8]) -> Result<Self> {
        if data.starts_with(b"Yaz0") {
            let mut s = Self::read(&crate::yaz0::decode(data)?)?;
            s.packed = Some(data.to_vec());
            Ok(s)
        } else {
            Self::read(data)
        }
    }

    /// Reads a plain archive, keeping gaps and trailing bytes.
    pub fn read(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data, Endian::Big);
        r.expect_magic(*b"SARC")?;
        let endian = Endian::from_bom(r.at(6)?.array()?)
            .ok_or_else(|| Error::invalid("bad SARC byte order", 6))?;
        r.set_endian(endian);
        expect_size(&mut r, 20)?;
        r.skip(2)?;
        let size = r.u32_usize()?;
        let base = r.u32_usize()?;
        let version = r.u16()?;
        r.skip(2)?;
        r.expect_magic(*b"SFAT")?;
        expect_size(&mut r, 12)?;
        let count = usize::from(r.u16()?);
        let multiplier = r.u32()?;
        let mut names = r.at(32 + 16 * count)?;
        names.expect_magic(*b"SFNT")?;
        expect_size(&mut names, 8)?;
        names.skip(2)?;
        if count > 0x3fff || base < names.pos() || base > size || size > data.len() {
            return Err(Error::invalid("invalid SARC table bounds", 12));
        }
        let names = r.sub(names.pos(), base - names.pos())?;
        let payload = r.sub(base, size - base)?;
        let mut s = Self::new(endian);
        s.version = version;
        s.multiplier = multiplier;
        let mut remaining = size;
        for _ in 0..count {
            let hash = r.u32()?;
            let attr = r.u32()?;
            let start = r.u32_usize()?;
            let end = r.u32_usize()?;
            let name = if attr == 0 {
                None
            } else {
                let offset = (attr as usize & 0xffffff) * 4;
                let bytes = names.at(offset)?.cstr()?;
                remaining = remaining
                    .checked_sub(bytes.len())
                    .ok_or_else(|| Error::invalid("excess SARC names", r.pos() - 12))?;
                Some(
                    String::from_utf8(bytes.to_vec())
                        .map_err(|_| Error::invalid("invalid SARC name", names.base() + offset))?,
                )
            };
            let len = end
                .checked_sub(start)
                .ok_or_else(|| Error::invalid("reversed SARC range", r.pos() - 8))?;
            remaining = remaining
                .checked_sub(len)
                .ok_or_else(|| Error::invalid("excess SARC file data", r.pos() - 8))?;
            s.entries.push(Entry {
                hash,
                name,
                data: payload.slice(start, len)?.to_vec(),
                align: 1
                    << (base + start)
                        .trailing_zeros()
                        .min(MAX_KEPT_ALIGNMENT.ilog2()),
            });
        }
        s.original = data.to_vec();
        Ok(s)
    }

    /// Adds a named file using the archive hash multiplier and unsigned name bytes.
    pub fn add(&mut self, name: &str, data: Vec<u8>) -> Result<()> {
        if name.is_empty()
            || name.contains('\0')
            || self.entries.iter().any(|e| e.name.as_deref() == Some(name))
        {
            return Err(Error::invalid("invalid or duplicate SARC name", 0));
        }
        let hash = name.bytes().fold(0u32, |h, b| {
            h.wrapping_mul(self.multiplier).wrapping_add(u32::from(b))
        });
        self.entries.push(Entry {
            hash,
            name: Some(name.into()),
            data,
            align: 4,
        });
        self.entries.sort_by_key(|e| e.hash);
        self.original.clear();
        Ok(())
    }

    /// Replaces the contents of one SFAT record.
    pub fn replace(&mut self, index: usize, data: Vec<u8>) -> Result<()> {
        let entry = self
            .entries
            .get_mut(index)
            .ok_or_else(|| Error::invalid("missing SARC file", 0))?;
        if data != entry.data {
            entry.data = data;
            self.original.clear();
        }
        Ok(())
    }

    /// Writes the original container type, preserving untouched Yaz0 streams.
    pub fn write_container(&self) -> Result<Vec<u8>> {
        match &self.packed {
            Some(data) if !self.original.is_empty() => Ok(data.clone()),
            Some(original) => {
                let mut packed = Compression::Yaz0.encode(self.write()?)?;
                packed[8..16].copy_from_slice(&original[8..16]);
                Ok(packed)
            }
            None => self.write(),
        }
    }

    /// Writes a plain SARC, rebuilding offsets after edits.
    pub fn write(&self) -> Result<Vec<u8>> {
        if !self.original.is_empty() {
            return Ok(self.original.clone());
        }
        if self.entries.len() > 0x3fff {
            return Err(Error::invalid("too many SARC files", 26));
        }
        let mut w = Writer::new(self.endian);
        w.bytes(b"SARC");
        w.u16(20);
        w.bytes(&self.endian.bom());
        let size = w.reserve_u32();
        let base = w.reserve_u32();
        w.u16(self.version);
        w.u16(0);
        w.bytes(b"SFAT");
        w.u16(12);
        w.u16(self.entries.len() as u16);
        w.u32(self.multiplier);
        let mut names = Writer::new(self.endian);
        let mut ranges = Vec::new();
        let mut last = None;
        let mut ordinal = 0u32;
        for e in &self.entries {
            w.u32(e.hash);
            ordinal = if last == Some(e.hash) { ordinal + 1 } else { 1 };
            last = Some(e.hash);
            if let Some(name) = &e.name {
                if ordinal > 255 || names.pos() / 4 > 0xffffff {
                    return Err(Error::invalid("SARC name table overflow", w.pos()));
                }
                w.u32(ordinal << 24 | (names.pos() / 4) as u32);
                names.cstr(name.as_bytes());
                names.align(4);
            } else {
                w.u32(0);
            }
            ranges.push((w.reserve_u32(), w.reserve_u32()));
        }
        w.bytes(b"SFNT");
        w.u16(8);
        w.u16(0);
        w.bytes(names.as_slice());
        w.align(self.entries.iter().map(alignment).max().unwrap_or(4));
        let origin = w.pos();
        w.patch_usize(base, origin)?;
        for (e, (start, end)) in self.entries.iter().zip(ranges) {
            w.align(alignment(e));
            w.patch_offset(start, origin)?;
            w.bytes(&e.data);
            w.patch_offset(end, origin)?;
        }
        w.patch_usize(size, w.pos())?;
        Ok(w.into_inner())
    }

    /// Updates a SARC from a file view, keeping existing hashes and unnamed entries.
    pub fn update(&mut self, view: &Darc) -> Result<()> {
        let mut files = alloc::collections::BTreeMap::new();
        for (path, file) in view.files() {
            if files.insert(path, file).is_some() {
                return Err(Error::invalid("duplicate archive path", 0));
            }
        }
        let mut changed = self.endian != view.endian;
        self.endian = view.endian;
        self.entries.retain_mut(|entry| {
            let path = entry
                .name
                .clone()
                .unwrap_or_else(|| format!("{:08x}", entry.hash));
            let Some(file) = files.remove(&path) else {
                changed = true;
                return false;
            };
            if file.data != entry.data {
                entry.data.clone_from(&file.data);
                changed = true;
            }
            true
        });
        if changed {
            self.original.clear();
        }
        for (path, file) in files {
            self.add(&path, file.data.clone())?;
        }
        Ok(())
    }

    /// Moves files into a flat read view for path-based archive consumers.
    pub(crate) fn into_files(self) -> Darc {
        let mut tree = Darc::new();
        tree.endian = self.endian;
        tree.version = u32::from(self.version);
        for e in self.entries {
            let path = e.name.unwrap_or_else(|| format!("{:08x}", e.hash));
            tree.root.children.push(Node::File(File::new(path, e.data)));
        }
        tree
    }
}

/// The alignment from the original archive or the file type, whichever is larger.
fn alignment(entry: &Entry) -> usize {
    entry.align.max(type_alignment(entry))
}

fn type_alignment(entry: &Entry) -> usize {
    if entry.data.starts_with(b"Yaz0") {
        return 0x100;
    }
    if let Some(footer) = entry.data.last_chunk::<40>()
        && footer.starts_with(b"FLIM")
        && let Some(order) = Endian::from_bom([footer[4], footer[5]])
        && let Ok(n) = Reader::new(footer, order).peek_u16(32)
        && n.is_power_of_two()
    {
        return usize::from(n).max(4);
    }
    match entry
        .name
        .as_deref()
        .and_then(|s| s.rsplit_once('.'))
        .map(|(_, ext)| ext)
    {
        Some("ptcl") => 0x4000,
        Some("arc" | "bffnt" | "bfres" | "genvb") => 0x2000,
        Some("bflim" | "bntx") => 0x1000,
        Some("sarc" | "szs" | "byml" | "sharcfb") => 0x100,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn both_orders_and_padding() {
        for endian in [Endian::Little, Endian::Big] {
            let mut s = Sarc::new(endian);
            s.add("timg/a.bflim", vec![7]).unwrap();
            s.add("a", vec![1, 2]).unwrap();
            let mut bytes = s.write().unwrap();
            assert_eq!(bytes[4096], 1);
            assert_eq!(bytes[8192], 7);
            bytes[100] = 33;
            let mut back = Sarc::read(&bytes).unwrap();
            assert_eq!(back.entries()[0].hash, 97);
            assert_eq!(back.endian(), endian);
            assert_eq!(back.write().unwrap(), bytes);
            back.replace(0, vec![2; 88]).unwrap();
            let edited = crate::read_files(&back.write().unwrap()).unwrap();
            assert_eq!(edited.file("a").unwrap().data.len(), 88);
            assert_eq!(edited.file("timg/a.bflim").unwrap().data, [7]);
        }
    }

    #[test]
    fn edit_keeps_yaz0_alignment() {
        let mut archive = Sarc::new(Endian::Big);
        archive.add("a", vec![1]).unwrap();
        let mut packed = crate::yaz0::encode(&archive.write().unwrap()).unwrap();
        packed[8..16].copy_from_slice(&[0, 0, 32, 0, 0, 0, 0, 7]);
        let mut edited = Sarc::read_container(&packed).unwrap();
        edited.replace(0, vec![2; 512]).unwrap();
        let result = edited.write_container().unwrap();
        assert_eq!(&result[8..16], &packed[8..16]);
        assert_eq!(
            Sarc::read_container(&result).unwrap().entries()[0].data,
            [2; 512]
        );
    }

    fn offset(bytes: &[u8], data: &[u8]) -> usize {
        bytes.windows(data.len()).position(|w| w == data).unwrap()
    }

    #[test]
    fn edit_keeps_file_alignment() {
        let mut nested = Sarc::new(Endian::Big);
        nested.add("timg/a.bflim", vec![7]).unwrap();
        let nested = nested.write().unwrap();
        let mut archive = Sarc::new(Endian::Big);
        archive.add("a.arc", nested.clone()).unwrap();
        archive.add("b", vec![1]).unwrap();
        archive.add("c.unknown", vec![9; 16]).unwrap();
        for e in &mut archive.entries {
            if e.name.as_deref() == Some("c.unknown") {
                e.align = 0x800;
            }
        }
        let bytes = archive.write().unwrap();
        let mut edited = Sarc::read(&bytes).unwrap();
        let index = edited
            .entries()
            .iter()
            .position(|e| e.name.as_deref() == Some("b"))
            .unwrap();
        edited.replace(index, vec![2; 0x3001]).unwrap();
        let out = edited.write().unwrap();
        assert_eq!(offset(&out, &nested) % 0x2000, 0);
        assert_eq!(offset(&out, &[9; 16]) % 0x800, 0);
    }

    #[test]
    fn invalid_offsets() {
        let mut s = Sarc::new(Endian::Big);
        s.add("a", vec![1]).unwrap();
        let bytes = s.write().unwrap();
        for offset in [8, 12, 36, 40, 44] {
            let mut bad = bytes.clone();
            bad[offset..offset + 4].fill(255);
            assert!(Sarc::read(&bad).is_err());
        }
    }
}
