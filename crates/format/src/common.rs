//! File identification and the header shared by layout, animation, texture and font files.

use alloc::vec::Vec;

use crate::error::{ErrorKind, Result};
use crate::reader::{Endian, Reader};
use crate::writer::{Slot, Writer};

/// The console family a file was made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Flavor {
    /// 3DS: `C*` magics, little-endian.
    Ctr,
    /// Wii U: `F*` magics, big-endian.
    Cafe,
    /// Switch: `F*` magics, little-endian.
    Nx,
}

/// What a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum FileKind {
    /// A layout (`CLYT`, `FLYT`).
    Layout,
    /// A layout animation (`CLAN`, `FLAN`).
    Animation,
    /// A texture (`CLIM`, `FLIM`), whose header is a footer at the end of the file.
    Texture,
    /// A bitmap font (`CFNT`, `FFNT`).
    Font,
}

impl FileKind {
    /// Every kind.
    pub const ALL: [FileKind; 4] = [
        FileKind::Layout,
        FileKind::Animation,
        FileKind::Texture,
        FileKind::Font,
    ];

    /// The magic of this kind for a flavor.
    pub fn magic(self, flavor: Flavor) -> [u8; 4] {
        match (self, flavor) {
            (FileKind::Layout, Flavor::Ctr) => *b"CLYT",
            (FileKind::Animation, Flavor::Ctr) => *b"CLAN",
            (FileKind::Texture, Flavor::Ctr) => *b"CLIM",
            (FileKind::Font, Flavor::Ctr) => *b"CFNT",
            (FileKind::Layout, _) => *b"FLYT",
            (FileKind::Animation, _) => *b"FLAN",
            (FileKind::Texture, _) => *b"FLIM",
            (FileKind::Font, _) => *b"FFNT",
        }
    }

    /// The usual file extension for a flavor, without the dot.
    pub fn extension(self, flavor: Flavor) -> &'static str {
        match (self, flavor) {
            (FileKind::Layout, Flavor::Ctr) => "bclyt",
            (FileKind::Animation, Flavor::Ctr) => "bclan",
            (FileKind::Texture, Flavor::Ctr) => "bclim",
            (FileKind::Font, Flavor::Ctr) => "bcfnt",
            (FileKind::Layout, _) => "bflyt",
            (FileKind::Animation, _) => "bflan",
            (FileKind::Texture, _) => "bflim",
            (FileKind::Font, _) => "bffnt",
        }
    }

    /// The kind and the magic's family (`C*` or `F*`) for a magic.
    fn from_magic(magic: [u8; 4]) -> Option<(FileKind, bool)> {
        FileKind::ALL.into_iter().find_map(|kind| {
            if magic == kind.magic(Flavor::Ctr) {
                Some((kind, true))
            } else if magic == kind.magic(Flavor::Cafe) {
                Some((kind, false))
            } else {
                None
            }
        })
    }
}

/// What [`identify`] found out about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FileId {
    /// What the file holds.
    pub kind: FileKind,
    /// The console family.
    pub flavor: Flavor,
    /// Byte order of the file.
    pub endian: Endian,
    /// Version field of the header.
    pub version: u32,
}

impl FileId {
    /// True if this version is in [`KNOWN_VERSIONS`].
    pub fn is_known_version(&self) -> bool {
        KNOWN_VERSIONS
            .iter()
            .any(|&(k, f, v)| (k, f, v) == (self.kind, self.flavor, self.version))
    }
}

/// Versions found in real files, for each kind and flavor.
pub const KNOWN_VERSIONS: &[(FileKind, Flavor, u32)] = &[
    (FileKind::Layout, Flavor::Ctr, 0x0202_0000),
    (FileKind::Animation, Flavor::Ctr, 0x0202_0000),
    (FileKind::Texture, Flavor::Ctr, 0x0202_0000),
    (FileKind::Layout, Flavor::Cafe, 0x0202_0000),
    (FileKind::Layout, Flavor::Cafe, 0x0400_0000),
    (FileKind::Layout, Flavor::Cafe, 0x0500_0000),
    (FileKind::Layout, Flavor::Cafe, 0x0502_0000),
    (FileKind::Animation, Flavor::Cafe, 0x0202_0000),
    (FileKind::Animation, Flavor::Cafe, 0x0400_0000),
    (FileKind::Animation, Flavor::Cafe, 0x0500_0000),
    (FileKind::Animation, Flavor::Cafe, 0x0502_0000),
    (FileKind::Texture, Flavor::Cafe, 0x0202_0000),
    (FileKind::Texture, Flavor::Cafe, 0x0400_0000),
    (FileKind::Texture, Flavor::Cafe, 0x0500_0000),
    (FileKind::Texture, Flavor::Cafe, 0x0502_0000),
    (FileKind::Font, Flavor::Cafe, 0x0300_0000),
    (FileKind::Font, Flavor::Ctr, 0x0300_0000),
];

/// Size of a texture footer: the file header then the `imag` block.
pub const TEXTURE_FOOTER_SIZE: usize = 0x28;

/// Identifies a layout, animation, texture or font file from its magic, byte order mark and version.
///
/// Texture headers are read from the footer at the end of the file.
pub fn identify(data: &[u8]) -> Option<FileId> {
    if let Some(id) = identify_header(data).filter(|id| id.kind != FileKind::Texture) {
        return Some(id);
    }
    let footer = data.len().checked_sub(TEXTURE_FOOTER_SIZE)?;
    let id = identify_header(&data[footer..])?;
    // A compressed stream can end with the magic of an embedded texture.
    let r = Reader::new(&data[footer..], id.endian);
    (id.kind == FileKind::Texture
        && usize::from(r.peek_u16(6).ok()?) == FileHeader::SIZE
        && r.peek_u32(12).ok()? as usize == data.len()
        && r.peek_u16(16).ok()? == 1
        && &data[footer + FileHeader::SIZE..][..4] == b"imag"
        && r.peek_u32(0x24).ok()? as usize == footer)
        .then_some(id)
}

fn identify_header(data: &[u8]) -> Option<FileId> {
    let magic: [u8; 4] = data.get(..4)?.try_into().ok()?;
    let (kind, ctr) = FileKind::from_magic(magic)?;
    let endian = Endian::from_bom(data.get(4..6)?.try_into().ok()?)?;
    let version = Reader::new(data, endian).peek_u32(8).ok()?;
    let flavor = match (ctr, endian) {
        (true, _) => Flavor::Ctr,
        (false, Endian::Big) => Flavor::Cafe,
        (false, Endian::Little) => Flavor::Nx,
    };
    Some(FileId {
        kind,
        flavor,
        endian,
        version,
    })
}

/// The header at the start of layout, animation and font files, and in a texture footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHeader {
    /// The file magic.
    pub magic: [u8; 4],
    /// Byte order of the file.
    pub endian: Endian,
    /// The version field.
    pub version: u32,
    /// Field after the section count, normally zero.
    pub reserved: u16,
    /// Header bytes past the usual 0x14, when the header size field is larger.
    pub extra: Vec<u8>,
}

/// Fields of a [`FileHeader`] that a writer fills in at the end.
#[derive(Debug, Clone, Copy)]
pub struct HeaderSlots {
    file_size: Slot,
    section_count: Slot,
}

impl FileHeader {
    /// Size of the usual header.
    pub const SIZE: usize = 0x14;

    /// Reads a header and returns it with the file size and section count fields.
    ///
    /// The reader switches to the byte order given by the byte order mark.
    pub fn read(r: &mut Reader<'_>, magic: [u8; 4]) -> Result<(FileHeader, u32, u16)> {
        r.expect_magic(magic)?;
        let bom_at = r.pos();
        let bom = r.array::<2>()?;
        let endian =
            Endian::from_bom(bom).ok_or_else(|| r.invalid_at(bom_at, "bad byte order mark"))?;
        r.set_endian(endian);
        let size_at = r.pos();
        let header_size = usize::from(r.u16()?);
        if header_size < Self::SIZE {
            return Err(r.invalid_at(size_at, "header size is smaller than 0x14"));
        }
        let version = r.u32()?;
        r.cafe = (magic[0] == b'F' && r.endian() == Endian::Big).then_some(version);
        let file_size = r.u32()?;
        let section_count = r.u16()?;
        let reserved = r.u16()?;
        let extra = r.bytes(header_size - Self::SIZE)?.to_vec();
        Ok((
            FileHeader {
                magic,
                endian,
                version,
                reserved,
                extra,
            },
            file_size,
            section_count,
        ))
    }

    /// Writes the header, leaving the file size and section count to fill in later.
    pub fn write(&self, w: &mut Writer) -> Result<HeaderSlots> {
        w.set_endian(self.endian);
        w.bytes(&self.magic);
        w.bytes(&self.endian.bom());
        let header_size = u16::try_from(Self::SIZE + self.extra.len())
            .map_err(|_| crate::Error::invalid("header is too large", w.pos()))?;
        w.u16(header_size);
        w.cafe = (self.magic[0] == b'F' && self.endian == Endian::Big).then_some(self.version);
        w.u32(self.version);
        let file_size = w.reserve_u32();
        let section_count = w.reserve_u16();
        w.u16(self.reserved);
        w.bytes(&self.extra);
        Ok(HeaderSlots {
            file_size,
            section_count,
        })
    }

    /// Fills in the file size and section count.
    pub fn finish(
        w: &mut Writer,
        slots: HeaderSlots,
        file_size: usize,
        sections: usize,
    ) -> Result<()> {
        w.patch_usize(slots.file_size, file_size)?;
        let count = u16::try_from(sections).map_err(|_| {
            crate::Error::new(
                ErrorKind::TooLarge {
                    count: sections,
                    max: usize::from(u16::MAX),
                },
                slots.section_count.pos(),
            )
        })?;
        w.patch_u16(slots.section_count, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn header(magic: &[u8; 4], bom: [u8; 2], version: [u8; 4]) -> Vec<u8> {
        let mut h = magic.to_vec();
        h.extend_from_slice(&bom);
        h.extend_from_slice(&[0x14, 0]);
        h.extend_from_slice(&version);
        h.extend_from_slice(&[0; 8]);
        h
    }

    #[test]
    fn identifies_ctr_files() {
        let id = identify(&header(b"CLYT", [0xff, 0xfe], [0, 0, 2, 2])).unwrap();
        assert_eq!(
            id,
            FileId {
                kind: FileKind::Layout,
                flavor: Flavor::Ctr,
                endian: Endian::Little,
                version: 0x0202_0000
            }
        );
        assert!(id.is_known_version());
        let font = identify(&header(b"CFNT", [0xff, 0xfe], [0, 0, 0, 3])).unwrap();
        assert_eq!(font.kind, FileKind::Font);
        assert!(font.is_known_version());
    }

    #[test]
    fn identifies_cafe_and_nx_by_byte_order() {
        let cafe = identify(&header(b"FLAN", [0xfe, 0xff], [2, 2, 0, 0])).unwrap();
        assert_eq!(
            (cafe.kind, cafe.flavor),
            (FileKind::Animation, Flavor::Cafe)
        );
        assert_eq!(cafe.version, 0x0202_0000);
        let nx = identify(&header(b"FFNT", [0xff, 0xfe], [0, 0, 0, 4])).unwrap();
        assert_eq!((nx.kind, nx.flavor), (FileKind::Font, Flavor::Nx));
        assert!(!nx.is_known_version());
    }

    #[test]
    fn identifies_texture_footer() {
        for (magic, endian, flavor) in [
            (*b"CLIM", Endian::Little, Flavor::Ctr),
            (*b"FLIM", Endian::Big, Flavor::Cafe),
        ] {
            let mut w = Writer::new(endian);
            w.bytes(&[0x11; 0x80]);
            w.bytes(&magic);
            w.u16(0xfeff);
            w.u16(0x14);
            w.u32(0x0202_0000);
            w.u32(0xa8);
            w.u16(1);
            w.u16(0);
            w.bytes(b"imag");
            w.bytes(&[0; 12]);
            w.u32(0x80);
            let data = w.into_inner();
            let id = identify(&data).unwrap();
            assert_eq!((id.kind, id.flavor), (FileKind::Texture, flavor));
            for offset in [0, 6, 12, 16, 20, 36] {
                let mut bad = data.clone();
                bad[0x80 + offset] ^= 1;
                assert!(identify(&bad).is_none());
            }
        }
    }

    #[test]
    fn ignores_texture_magic_in_compressed_data() {
        let mut data = vec![0x11, 53, 0, 0];
        data.extend_from_slice(&[0; 20]);
        data.extend_from_slice(&header(b"CLIM", [0xff, 0xfe], [0, 0, 0, 2]));
        data.extend_from_slice(&[0; 20]);
        assert!(identify(&data).is_none());
    }

    #[test]
    fn rejects_unknown_data() {
        assert!(identify(b"").is_none());
        assert!(identify(b"CLYT").is_none());
        assert!(identify(&header(b"CLYT", [0, 0], [0; 4])).is_none());
        assert!(identify(&header(b"darc", [0xff, 0xfe], [0; 4])).is_none());
    }

    #[test]
    fn header_round_trip() {
        for endian in [Endian::Little, Endian::Big] {
            let h = FileHeader {
                magic: *b"FLYT",
                endian,
                version: 0x0802_0000,
                reserved: 7,
                extra: vec![1, 2, 3, 4],
            };
            let mut w = Writer::new(Endian::Little);
            let slots = h.write(&mut w).unwrap();
            FileHeader::finish(&mut w, slots, 0x18, 3).unwrap();
            let bytes = w.into_inner();
            let mut r = Reader::new(&bytes, Endian::Little);
            let (back, size, count) = FileHeader::read(&mut r, *b"FLYT").unwrap();
            assert_eq!((back, size, count), (h, 0x18, 3));
            assert_eq!(r.pos(), 0x18);
        }
        let mut short = header(b"CLYT", [0xff, 0xfe], [0; 4]);
        short[6] = 0x10;
        assert!(FileHeader::read(&mut Reader::new(&short, Endian::Little), *b"CLYT").is_err());
    }
}
