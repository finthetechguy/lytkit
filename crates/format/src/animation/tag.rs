//! The `pat1` section: the animation's name, frame range and the groups it is made for.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Context, Error, Result};
use crate::reader::Reader;
use crate::section::SECTION_HEADER_SIZE;
use crate::text::{FixedName, full_name, read_cstring, write_cstring};
use crate::writer::Writer;

/// The `pat1` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimTag {
    /// Order among the layout's animations.
    pub order: u16,
    /// Name of the animation.
    pub name: String,
    /// Groups the animation is made for, in order.
    pub groups: Vec<AnimGroupRef>,
    /// First frame.
    pub start_frame: i16,
    /// Last frame.
    pub end_frame: i16,
    /// Bit 0: bind the group panes' descendants too.
    pub flags: u8,
    /// Bytes after the flags, normally zero.
    pub reserved: [u8; 3],
}

/// A group named by an animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimGroupRef {
    /// Name of the group.
    pub name: FixedName<0x10>,
    /// Bytes after the name, normally zero.
    pub reserved: [u8; 4],
}

pub(crate) fn group_width(version: Option<u32>) -> usize {
    match version {
        Some(v) if v < 0x0400_0000 => 24,
        _ => 32,
    }
}

/// A Wii U `pat1` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CafeAnimTag {
    /// The shared fields, with group names cut to 16 bytes.
    pub tag: AnimTag,
    /// Full group names, one per group in the same order.
    pub names: Vec<FixedName<32>>,
}

impl CafeAnimTag {
    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut names = Vec::new();
        let tag = AnimTag::read_with(r, group_width(r.cafe), |g| {
            let name = FixedName::read_width(g, group_width(g.cafe))?;
            names.push(name);
            Ok(name.resize())
        })?;
        Ok(CafeAnimTag { tag, names })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        if self.names.len() != self.tag.groups.len() {
            return Err(Error::invalid("each group needs one full name", w.pos()));
        }
        self.tag.write_with(w, |w, i| {
            self.name(i)
                .ok_or_else(|| Error::invalid("several full names match a group", w.pos()))?
                .write_width(w, group_width(w.cafe))
        })
    }

    /// The full name of a group, unless its short name was changed to one that several names share.
    pub fn name(&self, index: usize) -> Option<FixedName<32>> {
        full_name(&self.tag.groups.get(index)?.name, &self.names, index)
    }
}

impl AnimTag {
    /// The section magic.
    pub const MAGIC: [u8; 4] = *b"pat1";

    /// True if the animation binds the descendants of its group panes too.
    pub fn binds_descendants(&self) -> bool {
        self.flags & 1 != 0
    }

    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Self::read_with(r, 16, FixedName::read)
    }

    fn read_with(
        r: &mut Reader<'_>,
        name_width: usize,
        mut read_name: impl FnMut(&mut Reader<'_>) -> Result<FixedName<0x10>>,
    ) -> Result<Self> {
        let order = r.u16()?;
        let group_count = usize::from(r.u16()?);
        let name_offset = r.u32_usize()?;
        let groups_offset = r.u32_usize()?;
        let start_frame = r.i16()?;
        let end_frame = r.i16()?;
        let flags = r.u8()?;
        let reserved = r.array()?;
        let body = |offset: usize, what| {
            offset
                .checked_sub(SECTION_HEADER_SIZE)
                .ok_or_else(|| r.invalid_at(4, what))
        };
        let mut n = r.at(body(
            name_offset,
            "name offset is inside the section header",
        )?)?;
        let name = read_cstring(&mut n).context("name")?;
        let mut g = r.at(body(
            groups_offset,
            "group offset is inside the section header",
        )?)?;
        let group_count = g.check_count(group_count, name_width + 4)?;
        let mut groups = Vec::with_capacity(group_count);
        for _ in 0..group_count {
            groups.push(AnimGroupRef {
                name: read_name(&mut g)?,
                reserved: g.array()?,
            });
        }
        Ok(AnimTag {
            order,
            name,
            groups,
            start_frame,
            end_frame,
            flags,
            reserved,
        })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        self.write_with(w, |w, i| {
            self.groups[i].name.write(w);
            Ok(())
        })
    }

    fn write_with(
        &self,
        w: &mut Writer,
        write_name: impl Fn(&mut Writer, usize) -> Result<()>,
    ) -> Result<()> {
        let start = w.pos();
        let rel = |w: &Writer| w.pos() - start + SECTION_HEADER_SIZE;
        w.u16(self.order);
        let count = u16::try_from(self.groups.len())
            .map_err(|_| Error::invalid("too many groups", w.pos()))?;
        w.u16(count);
        let name = w.reserve_u32();
        let groups = w.reserve_u32();
        w.i16(self.start_frame);
        w.i16(self.end_frame);
        w.u8(self.flags);
        w.bytes(&self.reserved);
        w.patch_usize(name, rel(w))?;
        write_cstring(w, &self.name)?;
        w.align(4);
        w.patch_usize(groups, rel(w))?;
        for (i, g) in self.groups.iter().enumerate() {
            write_name(w, i)?;
            w.bytes(&g.reserved);
        }
        Ok(())
    }
}
