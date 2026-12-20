//! Files made of a header and a list of sections, each a magic, a size and a body.
//!
//! Layouts, animations and fonts share this shape. A section size counts its own 8-byte header.

use alloc::vec::Vec;

use crate::common::{FileHeader, FileKind, Flavor};
use crate::error::{Context, Error, ErrorKind, Result};
use crate::reader::{Endian, Reader};
use crate::writer::Writer;

/// Size of a section header: the magic and the size.
pub const SECTION_HEADER_SIZE: usize = 8;

/// A section kept as raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSection {
    /// The section magic, like `lyt1`.
    pub magic: [u8; 4],
    /// The section body, after the 8-byte header.
    pub body: Vec<u8>,
}

impl RawSection {
    /// Creates a section.
    pub fn new(magic: [u8; 4], body: Vec<u8>) -> Self {
        RawSection { magic, body }
    }

    /// Size of the section with its header.
    pub fn size(&self) -> usize {
        SECTION_HEADER_SIZE + self.body.len()
    }

    /// A reader over the body. Errors report offsets inside the body.
    pub fn reader(&self, endian: Endian) -> Reader<'_> {
        Reader::new(&self.body, endian)
    }
}

/// A section whose body is still inside the file, with a reader that reports file offsets.
#[derive(Debug, Clone)]
pub struct SectionRef<'a> {
    /// The section magic.
    pub magic: [u8; 4],
    /// A reader over the body.
    pub body: Reader<'a>,
}

impl<'a> SectionRef<'a> {
    /// A reader at the start of the body.
    pub fn reader(&self) -> Reader<'a> {
        self.body.clone()
    }

    /// File offset of the section header.
    pub fn offset(&self) -> usize {
        self.body.base() - SECTION_HEADER_SIZE
    }

    /// The section as an owned raw section.
    pub fn to_raw(&self) -> RawSection {
        RawSection::new(self.magic, self.body.data().to_vec())
    }
}

/// Reads the header of a file that starts with `magic`, and every section after it.
pub fn read_sections(data: &[u8], magic: [u8; 4]) -> Result<(FileHeader, Vec<SectionRef<'_>>)> {
    let mut r = Reader::new(data, Endian::Little);
    let (header, file_size, count) = FileHeader::read(&mut r, magic)?;
    if file_size as usize != data.len() {
        return Err(r.invalid_at(0xc, "file size does not match the data"));
    }
    let count = r.check_count(usize::from(count), SECTION_HEADER_SIZE)?;
    let mut sections = Vec::with_capacity(count);
    for i in 0..count {
        sections.push(read_section_ref(&mut r).context(("section", i))?);
    }
    if r.remaining() != 0 {
        return Err(r.error(ErrorKind::Invalid("data after the last section")));
    }
    Ok((header, sections))
}

/// Reads one section header and moves past the body.
pub fn read_section_ref<'a>(r: &mut Reader<'a>) -> Result<SectionRef<'a>> {
    let start = r.pos();
    let magic = r.array::<4>()?;
    let size = r.u32_usize()?;
    if size < SECTION_HEADER_SIZE {
        return Err(r.invalid_at(start + 4, "section size is smaller than its header"));
    }
    let body = r
        .sub(start + SECTION_HEADER_SIZE, size - SECTION_HEADER_SIZE)
        .map_err(|_| {
            r.error_at(
                start,
                ErrorKind::OutOfBounds {
                    start: r.base() + start,
                    len: size,
                },
            )
        })?;
    r.seek(start + size)?;
    Ok(SectionRef { magic, body })
}

/// Writes sections and counts them.
#[derive(Debug)]
pub struct SectionWriter {
    /// The output.
    pub w: Writer,
    /// Sections written so far.
    pub count: usize,
}

impl SectionWriter {
    /// Creates a section writer.
    pub fn new(endian: Endian) -> Self {
        SectionWriter {
            w: Writer::new(endian),
            count: 0,
        }
    }

    /// Writes a section header, the body from `body`, and fills in the size.
    pub fn section(
        &mut self,
        magic: [u8; 4],
        body: impl FnOnce(&mut Writer) -> Result<()>,
    ) -> Result<()> {
        let start = self.w.pos();
        self.w.bytes(&magic);
        let size = self.w.reserve_u32();
        body(&mut self.w)?;
        let len = self.w.pos() - start;
        self.w.patch_usize(size, len)?;
        self.count += 1;
        Ok(())
    }

    /// Writes a raw section.
    pub fn raw(&mut self, s: &RawSection) -> Result<()> {
        self.section(s.magic, |w| {
            w.bytes(&s.body);
            Ok(())
        })
    }
}

/// A file as its header and raw sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionFile {
    /// The file header.
    pub header: FileHeader,
    /// Every section in file order.
    pub sections: Vec<RawSection>,
}

impl SectionFile {
    /// Reads a file of `kind`, with either flavor's magic.
    pub fn read(data: &[u8], kind: FileKind) -> Result<SectionFile> {
        let magic = data.get(..4).unwrap_or_default();
        let magic = if magic == kind.magic(Flavor::Ctr) {
            kind.magic(Flavor::Ctr)
        } else {
            kind.magic(Flavor::Cafe)
        };
        SectionFile::read_magic(data, magic)
    }

    /// Reads a file that starts with `magic`.
    pub fn read_magic(data: &[u8], magic: [u8; 4]) -> Result<SectionFile> {
        let (header, refs) = read_sections(data, magic)?;
        let sections = refs.iter().map(SectionRef::to_raw).collect();
        Ok(SectionFile { header, sections })
    }

    /// Writes the file.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut w = Writer::new(self.header.endian);
        let slots = self.header.write(&mut w)?;
        for (i, s) in self.sections.iter().enumerate() {
            write_section(&mut w, s).context(("section", i))?;
        }
        let size = w.pos();
        FileHeader::finish(&mut w, slots, size, self.sections.len())?;
        Ok(w.into_inner())
    }

    /// The first section with `magic`.
    pub fn find(&self, magic: [u8; 4]) -> Option<&RawSection> {
        self.sections.iter().find(|s| s.magic == magic)
    }
}

/// Writes one section with its header.
pub fn write_section(w: &mut Writer, s: &RawSection) -> Result<()> {
    w.bytes(&s.magic);
    let size =
        u32::try_from(s.size()).map_err(|_| Error::invalid("section is too large", w.pos()))?;
    w.u32(size);
    w.bytes(&s.body);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn sample(endian: Endian) -> SectionFile {
        SectionFile {
            header: FileHeader {
                magic: *b"CLYT",
                endian,
                version: 0x0202_0000,
                reserved: 0,
                extra: Vec::new(),
            },
            sections: vec![
                RawSection::new(*b"lyt1", vec![1, 0, 0, 0, 0, 0, 0xc8, 0x43]),
                RawSection::new(*b"pas1", Vec::new()),
                RawSection::new(*b"zzz1", vec![9; 12]),
            ],
        }
    }

    #[test]
    fn round_trip_both_orders() {
        for endian in [Endian::Little, Endian::Big] {
            let file = sample(endian);
            let bytes = file.write().unwrap();
            assert_eq!(bytes.len(), 0x14 + 16 + 8 + 20);
            let back = SectionFile::read(&bytes, FileKind::Layout).unwrap();
            assert_eq!(back, file);
            assert_eq!(back.write().unwrap(), bytes);
            assert_eq!(back.find(*b"zzz1").unwrap().body, [9; 12]);
        }
    }

    #[test]
    fn bad_files_are_errors() {
        let bytes = sample(Endian::Little).write().unwrap();
        assert!(SectionFile::read(&bytes, FileKind::Animation).is_err());
        assert!(SectionFile::read(&bytes[..bytes.len() - 1], FileKind::Layout).is_err());
        let mut more = bytes.clone();
        more.push(0);
        assert!(SectionFile::read(&more, FileKind::Layout).is_err());
        // A section size below 8, and a section running past the end.
        let mut small = bytes.clone();
        small[0x18] = 4;
        assert!(SectionFile::read(&small, FileKind::Layout).is_err());
        let mut long = bytes.clone();
        long[0x18] = 0xff;
        assert!(SectionFile::read(&long, FileKind::Layout).is_err());
        // A section count larger than the data can hold.
        let mut count = bytes.clone();
        count[0x10] = 0xff;
        assert!(SectionFile::read(&count, FileKind::Layout).is_err());
        for len in 0..bytes.len() {
            let _ = SectionFile::read(&bytes[..len], FileKind::Layout);
        }
    }
}
