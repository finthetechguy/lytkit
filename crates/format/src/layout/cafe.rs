//! Wii U part overrides and control bindings.

use super::{Block, Layout, Pane, PaneKind};
use crate::{
    Endian, FixedName, Reader, Result, SectionRef, Vec2, section::read_section_ref,
    text::read_cstring,
};
use alloc::{string::String, vec::Vec};

/// A nested layout and its overrides.
#[derive(Debug)]
pub struct Part<'a> {
    /// Layout name.
    pub layout: String,
    /// Layout magnification.
    pub scale: Vec2,
    /// Property records in file order.
    pub overrides: Vec<Override<'a>>,
}

/// One property record with offsets relative to the part section.
#[derive(Debug)]
pub struct Override<'a> {
    /// Target pane.
    pub name: FixedName<24>,
    /// Property usage flags.
    pub flags: [u8; 4],
    /// Replacement pane section.
    pub pane: Option<SectionRef<'a>>,
    /// Extra data section.
    pub data: Option<SectionRef<'a>>,
    /// Common pane properties.
    pub common: Option<&'a [u8]>,
}

impl Pane {
    /// Reads the Wii U property table without copying embedded sections.
    pub fn cafe_part(&self) -> Result<Option<Part<'_>>> {
        let PaneKind::Part { body } = &self.kind else {
            return Ok(None);
        };
        let mut r = Reader::new(body, Endian::Big);
        let count = r.u32_usize()?;
        let scale = Vec2::read(&mut r)?;
        let count = r.check_count(count, 40)?;
        let mut overrides = Vec::with_capacity(count);
        for _ in 0..count {
            let name = FixedName::read(&mut r)?;
            let flags = r.array()?;
            let mut target = || -> Result<Option<Reader<'_>>> {
                let offset = r.u32_usize()?;
                if offset == 0 {
                    return Ok(None);
                }
                let at = offset
                    .checked_sub(84)
                    .ok_or_else(|| r.invalid_at(r.pos() - 4, "invalid override offset"))?;
                Ok(Some(r.at(at)?))
            };
            let pane = target()?.as_mut().map(read_section_ref).transpose()?;
            let data = target()?.as_mut().map(read_section_ref).transpose()?;
            let common = target()?.map(|v| v.rest());
            overrides.push(Override {
                name,
                flags,
                pane,
                data,
                common,
            });
        }
        Ok(Some(Part {
            layout: read_cstring(&mut r)?,
            scale,
            overrides,
        }))
    }
}

/// A control and the names bound to its slots.
#[derive(Debug)]
pub struct Control {
    /// Control type.
    pub name: String,
    /// Instance name in newer layouts.
    pub instance: Option<String>,
    /// Pane slots.
    pub panes: Vec<FixedName<24>>,
    /// Animation slots.
    pub animations: Vec<String>,
}

impl Layout {
    /// Reads Wii U control bindings from the first cnt1 section.
    pub fn cafe_control(&self) -> Result<Option<Control>> {
        let Some(section) = self.blocks.iter().find_map(|b| match b {
            Block::Raw(s) if s.magic == *b"cnt1" => Some(s),
            _ => None,
        }) else {
            return Ok(None);
        };
        let mut r = section.reader(Endian::Big);
        let at = |offset: usize| {
            section
                .reader(Endian::Big)
                .at(offset.checked_sub(8).ok_or_else(|| {
                    section
                        .reader(Endian::Big)
                        .invalid_at(0, "invalid control offset")
                })?)
        };
        let first = r.u32_usize()?;
        let modern = self.header.version >= 0x0500_0000;
        let (instance, mut p) = if modern {
            (Some(read_cstring(&mut at(first)?)?), at(r.u32_usize()?)?)
        } else {
            (None, at(first)?)
        };
        let count = usize::from(r.u16()?);
        let animations = usize::from(r.u16()?);
        if modern {
            r.skip(8)?;
        }
        let name = read_cstring(&mut r)?;
        let panes = (0..p.check_count(count, 24)?)
            .map(|_| FixedName::read(&mut p))
            .collect::<Result<_>>()?;
        let base = p.pos();
        let animations = (0..p.check_count(animations, 4)?)
            .map(|_| {
                let offset = p.u32_usize()?;
                read_cstring(&mut p.at(base.saturating_add(offset))?)
            })
            .collect::<Result<_>>()?;
        Ok(Some(Control {
            name,
            instance,
            panes,
            animations,
        }))
    }
}
