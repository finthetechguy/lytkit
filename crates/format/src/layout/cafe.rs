//! Wii U part overrides and control bindings.

use super::{Block, Layout, Pane, PaneKind, material::CafeMaterial};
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

impl Part<'_> {
    /// The referenced layout path without an optional `.bflyt` extension.
    pub fn layout_base(&self) -> &str {
        self.layout
            .rsplit_once('.')
            .filter(|(_, ext)| ext.eq_ignore_ascii_case("bflyt"))
            .map_or(&self.layout, |(base, _)| base)
    }
}

impl Pane {
    /// Reads the Wii U property table without copying embedded sections.
    pub fn cafe_part(&self) -> Result<Option<Part<'_>>> {
        let PaneKind::Part { body } = self.kind.content() else {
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
            let offsets = [r.u32_usize()?, r.u32_usize()?, r.u32_usize()?];
            let target = |i: usize| -> Result<Option<Reader<'_>>> {
                let offset = offsets[i];
                // Some files point missing data at the common properties.
                if offset == 0 || (i == 1 && offset == offsets[2]) {
                    return Ok(None);
                }
                let at = offset
                    .checked_sub(84)
                    .ok_or_else(|| r.invalid_at(r.pos() - 12 + i * 4, "invalid override offset"))?;
                Ok(Some(r.at(at)?))
            };
            let pane = target(0)?.as_mut().map(read_section_ref).transpose()?;
            let data = target(1)?.as_mut().map(read_section_ref).transpose()?;
            let common = target(2)?.map(|v| v.rest());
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
        let modern = super::cafe_edit::has_slot_names(self.header.version);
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

impl Override<'_> {
    /// Applies a part property to a private copy of the referenced layout.
    pub fn apply(&self, child: &mut Layout, owner: &Layout) -> Result<()> {
        let name = self.name.to_str();
        let Some(target) = child.pane(&name) else {
            return Ok(());
        };
        let mut pane = target.pane.clone();
        if let Some(section) = &self.pane {
            let mut r = section.reader();
            r.cafe = Some(owner.header.version);
            let mut replacement = Pane::read(section.magic, &mut r)?;
            if let (PaneKind::Cafe(old), PaneKind::Cafe(new)) =
                (&mut pane.kind, &mut replacement.kind)
                && new.text.is_some()
                && old.text.is_some()
            {
                old.text = new.text.take();
            }
            // Embedded panes supply type-specific data, while the common mask selects transforms.
            match (pane.kind.content_mut(), replacement.kind.into_content()) {
                (PaneKind::Picture(old), PaneKind::Picture(mut new)) => {
                    new.material = child.part_material(owner, new.material, old.material)?;
                    *old = new;
                }
                (PaneKind::Text(old), PaneKind::Text(mut new)) => {
                    new.material = child.part_material(owner, new.material, old.material)?;
                    new.font = match owner.fonts().get(usize::from(new.font)) {
                        Some(font) => match child.fonts().iter().position(|f| f == font) {
                            Some(i) => i as u16,
                            None => child.add_font(font)?,
                        },
                        None => old.font,
                    };
                    *old = new;
                }
                (PaneKind::Window(old), PaneKind::Window(mut new)) => {
                    new.content.material =
                        child.part_material(owner, new.content.material, old.content.material)?;
                    for (i, frame) in new.frames.iter_mut().enumerate() {
                        let fallback = old.frames.get(i).map_or(frame.material, |f| f.material);
                        frame.material = child.part_material(owner, frame.material, fallback)?;
                    }
                    *old = new;
                }
                (PaneKind::Part { body }, PaneKind::Part { body: new }) => *body = new,
                _ => {}
            }
        }
        let mask = self.flags[1];
        if mask & 1 != 0 {
            pane.flags = (pane.flags & !1) | ((mask >> 1) & 1);
        }
        if let Some(bytes) = self.common {
            let mut r = Reader::new(bytes, Endian::Big);
            if mask & 4 != 0
                && let PaneKind::Cafe(c) = &mut pane.kind
            {
                c.user = r.array()?;
            }
            if mask & 8 != 0 {
                pane.translate = crate::Vec3::read(&mut r.at(8)?)?;
            }
            if mask & 16 != 0 {
                pane.size = Vec2::read(&mut r.at(40)?)?;
            }
            if mask & 32 != 0 {
                pane.scale = Vec2::read(&mut r.at(32)?)?;
            }
            if mask & 64 != 0 {
                pane.rotate = crate::Vec3::read(&mut r.at(20)?)?;
            }
            if mask & 128 != 0 {
                pane.alpha = r.at(48)?.u8()?;
            }
        }
        if let Some(target) = child.pane_mut(&name) {
            target.pane = pane;
            if let Some(data) = &self.data
                && data.magic == super::UserData::MAGIC
            {
                target.user_data = Some(super::UserData::read(&mut data.reader())?);
            }
        }
        Ok(())
    }
}

impl Layout {
    fn part_material(&mut self, owner: &Layout, index: u16, fallback: u16) -> Result<u16> {
        let index = usize::from(index);
        let Some(mut material) = owner.materials().get(index).cloned() else {
            return Ok(fallback);
        };
        let extra = owner.cafe_materials().and_then(|v| v.extra.get(index));
        let extra = extra.cloned().unwrap_or_else(|| CafeMaterial {
            name: material.name.resize(),
            ..Default::default()
        });
        for map in &mut material.tex_maps {
            let Some(name) = owner.textures().get(usize::from(map.texture)) else {
                return Ok(fallback);
            };
            map.texture = match self.textures().iter().position(|t| t == name) {
                Some(i) => i as u16,
                None => self.add_texture(name)?,
            };
        }
        self.ensure_materials_block();
        let Some(list) = self.cafe_materials_mut() else {
            return Ok(fallback);
        };
        let mut pairs = list.shared.materials.iter().zip(&list.extra);
        if let Some(i) = pairs.position(|(m, e)| *m == material && *e == extra) {
            return Ok(i as u16);
        }
        let index = u16::try_from(list.shared.materials.len())
            .map_err(|_| crate::Error::invalid("too many materials", 0))?;
        list.shared.materials.push(material);
        list.extra.push(extra);
        Ok(index)
    }
}
