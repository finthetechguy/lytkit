//! Layout files (`CLYT`): screen settings, textures, fonts, materials, the pane tree and groups.

mod cafe;
mod cafe_edit;
pub use cafe::{Control, Override, Part};
pub use cafe_edit::{OwnedControl, OwnedOverride, OwnedPart, PartProperties};
mod edit;
mod group;
mod info;
mod material;
mod names;
mod pane;
mod user_data;

pub use group::{CafeGroupNode, GROUP, GROUP_CHILDREN_END, GROUP_CHILDREN_START, Group, GroupNode};
pub use info::LayoutInfo;
pub use material::{
    AlphaCompare, BlendMode, CafeMaterial, CafeMaterials, Filter, Material, Materials, TevCombiner,
    TevStage, TexCoordGen, TexMap, TexSrt, Wrap,
};
pub use names::NameList;
pub use pane::{
    CHILDREN_END, CHILDREN_START, CafePane, CafeText, MAX_DEPTH, PANE_HEADER_SIZE, Pane, PaneKind,
    PaneNode, Picture, TextBox, Window, WindowContent, WindowFrame, is_pane,
};
pub use user_data::{UserData, UserDataEntry, UserDataValue};

use alloc::string::String;
use alloc::vec::Vec;

use crate::common::{FileHeader, FileKind, Flavor};
use crate::error::{Context, Error, Result};
use crate::section::{RawSection, SectionFile, SectionWriter, read_sections};

/// A layout file.
///
/// The sections are kept in file order as typed blocks, so writing a layout that was read gives the same
/// bytes. Sections with no typed model are kept raw.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The file header.
    pub header: FileHeader,
    /// The sections in file order.
    pub blocks: Vec<Block>,
}

/// One section, or one tree of sections, of a layout.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Block {
    /// `lyt1`.
    Info(LayoutInfo),
    /// `txl1`.
    Textures(NameList),
    /// `fnl1`.
    Fonts(NameList),
    /// `mat1`.
    Materials(Materials),
    /// A pane and everything below it.
    Panes(PaneNode),
    /// A group and the groups below it.
    Groups(GroupNode),
    /// A Wii U `mat1`.
    CafeMaterials(CafeMaterials),
    /// The Wii U group tree.
    CafeGroups(CafeGroupNode),
    /// A `usd1` section that does not follow a pane.
    UserData(UserData),
    /// A section with no typed model.
    Raw(RawSection),
}

impl Layout {
    /// Reads a layout.
    pub fn read(data: &[u8]) -> Result<Layout> {
        let magic = if data.starts_with(&FileKind::Layout.magic(Flavor::Ctr)) {
            FileKind::Layout.magic(Flavor::Ctr)
        } else {
            FileKind::Layout.magic(Flavor::Cafe)
        };
        let (header, sections) = read_sections(data, magic)?;
        let typed =
            magic == FileKind::Layout.magic(Flavor::Ctr) || header.endian == crate::Endian::Big;
        let mut blocks = Vec::new();
        let mut pos = 0;
        while pos < sections.len() {
            let s = &sections[pos];
            let block = if !typed {
                pos += 1;
                Block::Raw(s.to_raw())
            } else if is_pane(&s.magic) {
                Block::Panes(PaneNode::read(&sections, &mut pos)?)
            } else if s.magic == GROUP && header.magic[0] == b'F' {
                Block::CafeGroups(CafeGroupNode::read(&sections, &mut pos)?)
            } else if s.magic == GROUP {
                Block::Groups(GroupNode::read(&sections, &mut pos)?)
            } else {
                pos += 1;
                let mut r = s.reader();
                match &s.magic {
                    b"lyt1" => Block::Info(LayoutInfo::read(&mut r).context("lyt1")?),
                    b"txl1" => Block::Textures(NameList::read(&mut r).context("txl1")?),
                    b"fnl1" => Block::Fonts(NameList::read(&mut r).context("fnl1")?),
                    b"mat1" if r.cafe.is_some() => {
                        Block::CafeMaterials(CafeMaterials::read(&mut r).context("mat1")?)
                    }
                    b"mat1" => Block::Materials(Materials::read(&mut r).context("mat1")?),
                    b"usd1" => Block::UserData(UserData::read(&mut r).context("usd1")?),
                    _ => Block::Raw(s.to_raw()),
                }
            };
            blocks.push(block);
        }
        Ok(Layout { header, blocks })
    }

    /// Writes the layout from its typed data.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut out = SectionWriter::new(self.header.endian);
        let slots = self.header.write(&mut out.w)?;
        for (i, block) in self.blocks.iter().enumerate() {
            match block {
                Block::Info(v) => out.section(LayoutInfo::MAGIC, |w| v.write(w)),
                Block::Textures(v) => out.section(NameList::TEXTURES, |w| v.write(w)),
                Block::Fonts(v) => out.section(NameList::FONTS, |w| v.write(w)),
                Block::Materials(_) | Block::Groups(_) if out.w.cafe.is_some() => Err(
                    Error::invalid("section does not match a Wii U layout", out.w.pos()),
                ),
                Block::Materials(v) => out.section(Materials::MAGIC, |w| v.write(w)),
                Block::Panes(v) => v.write(&mut out),
                Block::Groups(v) => v.write(&mut out),
                Block::CafeMaterials(v) => out.section(Materials::MAGIC, |w| v.write(w)),
                Block::CafeGroups(v) => v.write(&mut out),
                Block::UserData(v) => out.section(UserData::MAGIC, |w| v.write(w)),
                Block::Raw(v) => out.raw(v),
            }
            .context(("block", i))?;
        }
        let size = out.w.pos();
        FileHeader::finish(&mut out.w, slots, size, out.count)?;
        Ok(out.w.into_inner())
    }

    /// The console family of the layout.
    pub fn flavor(&self) -> Flavor {
        if self.header.magic == FileKind::Layout.magic(Flavor::Ctr) {
            Flavor::Ctr
        } else if self.header.endian == crate::Endian::Big {
            Flavor::Cafe
        } else {
            Flavor::Nx
        }
    }

    /// The `lyt1` section.
    pub fn info(&self) -> Option<&LayoutInfo> {
        self.blocks.iter().find_map(|b| match b {
            Block::Info(v) => Some(v),
            _ => None,
        })
    }

    /// Texture file names, in the order materials use.
    pub fn textures(&self) -> &[String] {
        self.blocks
            .iter()
            .find_map(|b| match b {
                Block::Textures(v) => Some(v.names.as_slice()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Font file names, in the order text boxes use.
    pub fn fonts(&self) -> &[String] {
        self.blocks
            .iter()
            .find_map(|b| match b {
                Block::Fonts(v) => Some(v.names.as_slice()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The materials, in the order panes use.
    pub fn materials(&self) -> &[Material] {
        self.blocks
            .iter()
            .find_map(|b| match b {
                Block::Materials(v) => Some(v.materials.as_slice()),
                Block::CafeMaterials(v) => Some(v.shared.materials.as_slice()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The Wii U materials.
    pub fn cafe_materials(&self) -> Option<&CafeMaterials> {
        self.blocks.iter().find_map(|b| match b {
            Block::CafeMaterials(v) => Some(v),
            _ => None,
        })
    }

    /// The Wii U materials for changing.
    pub fn cafe_materials_mut(&mut self) -> Option<&mut CafeMaterials> {
        self.blocks.iter_mut().find_map(|b| match b {
            Block::CafeMaterials(v) => Some(v),
            _ => None,
        })
    }

    /// The name of a material, at full length for Wii U files.
    pub fn material_name(&self, index: usize) -> Option<String> {
        let short = self.materials().get(index)?.name;
        Some(match self.cafe_materials() {
            Some(v) => v.name(index).to_str().into_owned(),
            None => short.to_str().into_owned(),
        })
    }

    /// The index of the first material with `name`.
    pub fn material_index(&self, name: &str) -> Option<usize> {
        match self.cafe_materials() {
            Some(v) => (0..v.shared.materials.len()).find(|&i| v.name(i) == name),
            None => self.materials().iter().position(|m| m.name == name),
        }
    }

    /// The materials for changing. Wii U files need one extra record for each material when written.
    pub fn materials_mut(&mut self) -> Option<&mut Vec<Material>> {
        self.blocks.iter_mut().find_map(|b| match b {
            Block::Materials(v) => Some(&mut v.materials),
            Block::CafeMaterials(v) => Some(&mut v.shared.materials),
            _ => None,
        })
    }

    /// The root pane.
    pub fn root_pane(&self) -> Option<&PaneNode> {
        self.blocks.iter().find_map(|b| match b {
            Block::Panes(v) => Some(v),
            _ => None,
        })
    }

    /// The root pane for changing.
    pub fn root_pane_mut(&mut self) -> Option<&mut PaneNode> {
        self.blocks.iter_mut().find_map(|b| match b {
            Block::Panes(v) => Some(v),
            _ => None,
        })
    }

    /// The root group.
    pub fn root_group(&self) -> Option<&GroupNode> {
        self.blocks.iter().find_map(|b| match b {
            Block::Groups(v) => Some(v),
            _ => None,
        })
    }

    /// The root group of a Wii U layout.
    pub fn cafe_root_group(&self) -> Option<&CafeGroupNode> {
        self.blocks.iter().find_map(|b| match b {
            Block::CafeGroups(v) => Some(v),
            _ => None,
        })
    }

    /// The root group of a Wii U layout, for changing.
    pub fn cafe_root_group_mut(&mut self) -> Option<&mut CafeGroupNode> {
        self.blocks.iter_mut().find_map(|b| match b {
            Block::CafeGroups(v) => Some(v),
            _ => None,
        })
    }

    /// Names of every group on either console, parents before children.
    pub fn group_names(&self) -> Vec<String> {
        let ctr = self.root_group().into_iter().flat_map(GroupNode::iter);
        let cafe = self.cafe_root_group().into_iter();
        ctr.map(|n| n.group.name.to_str().into_owned())
            .chain(
                cafe.flat_map(CafeGroupNode::iter)
                    .map(|n| n.name.to_str().into_owned()),
            )
            .collect()
    }

    /// Names of the panes in the first group with `name` on either console.
    pub fn group_panes(&self, name: &str) -> Option<Vec<String>> {
        if let Some(root) = self.cafe_root_group() {
            let group = root.find(name)?;
            return Some(
                group
                    .panes
                    .iter()
                    .map(|p| p.to_str().into_owned())
                    .collect(),
            );
        }
        let group = self.group(name)?;
        Some(
            group
                .panes
                .iter()
                .map(|p| p.to_str().into_owned())
                .collect(),
        )
    }

    /// Every pane, parents before children.
    pub fn panes(&self) -> impl Iterator<Item = &PaneNode> {
        self.root_pane().into_iter().flat_map(PaneNode::iter)
    }

    /// The first pane with `name`.
    pub fn pane(&self, name: &str) -> Option<&PaneNode> {
        self.panes().find(|n| n.pane.name == name)
    }

    /// The first pane with `name`, for changing.
    pub fn pane_mut(&mut self, name: &str) -> Option<&mut PaneNode> {
        self.root_pane_mut()?.find_mut(name)
    }

    /// The first material with `name`.
    pub fn material(&self, name: &str) -> Option<&Material> {
        self.materials().get(self.material_index(name)?)
    }

    /// The first material with `name`, for changing.
    pub fn material_mut(&mut self, name: &str) -> Option<&mut Material> {
        let index = self.material_index(name)?;
        self.materials_mut()?.get_mut(index)
    }

    /// The first group with `name`.
    pub fn group(&self, name: &str) -> Option<&Group> {
        self.root_group()?.find(name)
    }

    /// The first group with `name`, for changing.
    pub fn group_mut(&mut self, name: &str) -> Option<&mut Group> {
        self.blocks.iter_mut().find_map(|b| match b {
            Block::Groups(v) => v.find_mut(name),
            _ => None,
        })
    }
}

impl TryFrom<&[u8]> for Layout {
    type Error = Error;

    fn try_from(data: &[u8]) -> Result<Layout> {
        Layout::read(data)
    }
}

/// A layout with every section kept as raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLayout {
    /// The header and sections.
    pub file: SectionFile,
}

impl RawLayout {
    /// Reads a layout without looking inside its sections.
    pub fn read(data: &[u8]) -> Result<RawLayout> {
        Ok(RawLayout {
            file: SectionFile::read(data, FileKind::Layout)?,
        })
    }

    /// Writes the layout from its raw sections.
    pub fn write(&self) -> Result<Vec<u8>> {
        self.file.write()
    }
}
