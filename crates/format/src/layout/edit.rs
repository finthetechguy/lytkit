//! Structural editing for panes, materials, groups, textures and fonts.

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::common::Flavor;
use crate::error::{Error, Result};
use crate::layout::group::{CafeGroupNode, Group, GroupNode};
use crate::layout::material::{CafeMaterial, CafeMaterials, Material, Materials};
use crate::layout::names::NameList;
use crate::layout::pane::{PaneKind, PaneNode};
use crate::layout::{Block, Layout, Pane};
use crate::text::FixedName;
use crate::{Endian, Writer};

impl Layout {
    /// Adds `node` under `parent` at `index` (or at the end when `None`).
    pub fn add_pane(&mut self, parent: &str, index: Option<usize>, node: PaneNode) -> Result<()> {
        let mut seen = BTreeSet::new();
        for p in node.iter() {
            let name = p.pane.name.to_str();
            if name.is_empty() {
                return Err(Error::invalid("pane name is empty", 0));
            }
            if p.pane.name.bytes().contains(&0) {
                return Err(Error::invalid("pane name holds a zero byte", 0));
            }
            let owned = name.into_owned();
            if !seen.insert(owned.clone()) {
                return Err(Error::invalid("duplicate pane name", 0));
            }
            if self.pane(&owned).is_some() {
                return Err(Error::invalid("pane name already exists", 0));
            }
        }
        let target = self
            .pane_mut(parent)
            .ok_or_else(|| Error::invalid("parent pane not found", 0))?;
        let at = index.unwrap_or(target.children.len());
        if at > target.children.len() {
            return Err(Error::invalid("pane index out of range", 0));
        }
        target.children.insert(at, node);
        Ok(())
    }

    /// Removes and returns the pane named `name` and its subtree.
    pub fn remove_pane(&mut self, name: &str) -> Result<PaneNode> {
        let root = self
            .root_pane_mut()
            .ok_or_else(|| Error::invalid("layout has no root pane", 0))?;
        if root.pane.name == name {
            return Err(Error::invalid("cannot remove root pane", 0));
        }
        remove_pane_in(root, name).ok_or_else(|| Error::invalid("pane not found", 0))
    }

    /// Moves `name` under `new_parent` at `index` (or at the end when `None`).
    ///
    /// `index` counts the children of `new_parent` without the moved pane. An error leaves the layout as it was.
    pub fn reparent_pane(
        &mut self,
        name: &str,
        new_parent: &str,
        index: Option<usize>,
    ) -> Result<()> {
        let root = self
            .root_pane()
            .ok_or_else(|| Error::invalid("layout has no root pane", 0))?;
        if root.pane.name == name {
            return Err(Error::invalid("cannot reparent root pane", 0));
        }
        let node = root
            .find(name)
            .ok_or_else(|| Error::invalid("pane not found", 0))?;
        if node.find(new_parent).is_some() {
            return Err(Error::invalid("cannot reparent pane into itself", 0));
        }
        let target = root
            .find(new_parent)
            .ok_or_else(|| Error::invalid("target parent pane not found", 0))?;
        let others = target.children.iter().filter(|c| c.pane.name != name);
        let count = others.count();
        let at = index.unwrap_or(count);
        if at > count {
            return Err(Error::invalid("pane index out of range", 0));
        }
        let removed = self.remove_pane(name)?;
        self.pane_mut(new_parent)
            .ok_or_else(|| Error::invalid("target parent pane not found", 0))?
            .children
            .insert(at, removed);
        Ok(())
    }

    /// Moves `name` to `new_index` among its siblings.
    pub fn reorder_pane(&mut self, name: &str, new_index: usize) -> Result<()> {
        let root = self
            .root_pane_mut()
            .ok_or_else(|| Error::invalid("layout has no root pane", 0))?;
        if root.pane.name == name {
            return Err(Error::invalid("cannot reorder root pane", 0));
        }
        reorder_pane_in(root, name, new_index)
    }

    /// Appends `material` and returns its index.
    pub fn add_material(&mut self, material: Material) -> Result<u16> {
        let short = material.name;
        let name = short.to_str();
        if name.is_empty() {
            return Err(Error::invalid("material name is empty", 0));
        }
        if self.material(&name).is_some() {
            return Err(Error::invalid("material name already exists", 0));
        }
        let idx = self.ensure_materials_block().materials.len();
        let out = u16::try_from(idx).map_err(|_| Error::invalid("too many materials", 0))?;
        self.ensure_materials_block().materials.push(material);
        if let Some(v) = self.cafe_materials_mut() {
            v.extra.push(CafeMaterial {
                name: short.resize(),
                ..Default::default()
            });
        }
        Ok(out)
    }

    /// Removes the material at `index` and shifts higher material indices down.
    pub fn remove_material(&mut self, index: usize) -> Result<Material> {
        let count = self.materials().len();
        if index >= count {
            return Err(Error::invalid("material index out of range", 0));
        }
        let target =
            u16::try_from(index).map_err(|_| Error::invalid("material index out of range", 0))?;
        self.shift_indices(Removal::Material(target))?;
        let removed = self.ensure_materials_block().materials.remove(index);
        if let Some(v) = self.cafe_materials_mut()
            && index < v.extra.len()
        {
            v.extra.remove(index);
        }
        Ok(removed)
    }

    /// Adds `group` as a child of the group named `parent`.
    pub fn add_group(&mut self, parent: &str, group: Group) -> Result<()> {
        let name = group.name.to_str();
        if name.is_empty() {
            return Err(Error::invalid("group name is empty", 0));
        }
        if self.group_names().iter().any(|n| *n == name) {
            return Err(Error::invalid("group name already exists", 0));
        }
        let missing = "parent group not found";
        if let Some(root) = self.cafe_root_group_mut() {
            let target = root
                .find_mut(parent)
                .ok_or_else(|| Error::invalid(missing, 0))?;
            let node = GroupNode {
                group,
                children: Vec::new(),
            };
            target.children.push(node.into());
            return Ok(());
        }
        let root = self
            .blocks
            .iter_mut()
            .find_map(|b| match b {
                Block::Groups(v) => Some(v),
                _ => None,
            })
            .ok_or_else(|| Error::invalid("layout has no root group", 0))?;
        let target = find_group_node_mut(root, parent).ok_or_else(|| Error::invalid(missing, 0))?;
        target.children.push(GroupNode {
            group,
            children: Vec::new(),
        });
        Ok(())
    }

    /// Removes and returns the Wii U group named `name` and its child groups.
    pub fn remove_cafe_group(&mut self, name: &str) -> Result<CafeGroupNode> {
        let root = self
            .cafe_root_group_mut()
            .ok_or_else(|| Error::invalid("layout has no root group", 0))?;
        if root.name == name {
            return Err(Error::invalid("cannot remove root group", 0));
        }
        root.remove(name)
            .ok_or_else(|| Error::invalid("group not found", 0))
    }

    /// Removes and returns the group named `name` and its child groups. Wii U layouts use
    /// [`Layout::remove_cafe_group`].
    pub fn remove_group(&mut self, name: &str) -> Result<GroupNode> {
        let root = self
            .blocks
            .iter_mut()
            .find_map(|b| match b {
                Block::Groups(v) => Some(v),
                _ => None,
            })
            .ok_or_else(|| Error::invalid("layout has no root group", 0))?;
        if root.group.name == name {
            return Err(Error::invalid("cannot remove root group", 0));
        }
        remove_group_in(root, name).ok_or_else(|| Error::invalid("group not found", 0))
    }

    /// Adds a pane name to `group`.
    pub fn add_group_member(&mut self, group: &str, pane: &str) -> Result<()> {
        if pane.is_empty() {
            return Err(Error::invalid("group member name is empty", 0));
        }
        if let Some(root) = self.cafe_root_group_mut() {
            let group = root
                .find_mut(group)
                .ok_or_else(|| Error::invalid("group not found", 0))?;
            return add_member(&mut group.panes, pane);
        }
        let group = self
            .group_mut(group)
            .ok_or_else(|| Error::invalid("group not found", 0))?;
        add_member(&mut group.panes, pane)
    }

    /// Removes a pane name from `group`, returning `true` if it was present.
    pub fn remove_group_member(&mut self, group: &str, pane: &str) -> Result<bool> {
        if let Some(root) = self.cafe_root_group_mut() {
            let group = root
                .find_mut(group)
                .ok_or_else(|| Error::invalid("group not found", 0))?;
            return Ok(remove_member(&mut group.panes, pane));
        }
        let group = self
            .group_mut(group)
            .ok_or_else(|| Error::invalid("group not found", 0))?;
        Ok(remove_member(&mut group.panes, pane))
    }

    /// Appends a texture name to `txl1` and returns its index.
    pub fn add_texture(&mut self, name: &str) -> Result<u16> {
        validate_list_name(name, "texture")?;
        if self.textures().iter().any(|n| n == name) {
            return Err(Error::invalid("texture name already exists", 0));
        }
        let list = self.ensure_textures_block();
        let out =
            u16::try_from(list.names.len()).map_err(|_| Error::invalid("too many textures", 0))?;
        list.names.push(name.to_string());
        Ok(out)
    }

    /// Removes the texture at `index` from `txl1` and shifts higher material texture indices down.
    pub fn remove_texture(&mut self, index: usize) -> Result<String> {
        if index >= self.textures().len() {
            return Err(Error::invalid("texture index out of range", 0));
        }
        let target =
            u16::try_from(index).map_err(|_| Error::invalid("texture index out of range", 0))?;
        for m in self.materials() {
            if m.tex_maps.iter().any(|tm| tm.texture == target) {
                return Err(Error::invalid("texture is still used by a material", 0));
            }
        }
        let removed = self.ensure_textures_block().names.remove(index);
        if let Some(mats) = self.materials_mut() {
            for m in mats {
                for tm in &mut m.tex_maps {
                    if tm.texture > target {
                        tm.texture -= 1;
                    }
                }
            }
        }
        Ok(removed)
    }

    /// Appends a font name to `fnl1` and returns its index.
    pub fn add_font(&mut self, name: &str) -> Result<u16> {
        validate_list_name(name, "font")?;
        if self.fonts().iter().any(|n| n == name) {
            return Err(Error::invalid("font name already exists", 0));
        }
        let list = self.ensure_fonts_block();
        let out =
            u16::try_from(list.names.len()).map_err(|_| Error::invalid("too many fonts", 0))?;
        list.names.push(name.to_string());
        Ok(out)
    }

    /// Removes the font at `index` from `fnl1` and shifts higher text box font indices down.
    pub fn remove_font(&mut self, index: usize) -> Result<String> {
        if index >= self.fonts().len() {
            return Err(Error::invalid("font index out of range", 0));
        }
        let target =
            u16::try_from(index).map_err(|_| Error::invalid("font index out of range", 0))?;
        self.shift_indices(Removal::Font(target))?;
        let removed = self.ensure_fonts_block().names.remove(index);
        Ok(removed)
    }

    fn shift_indices(&mut self, removal: Removal) -> Result<()> {
        let version = (self.flavor() == Flavor::Cafe).then_some(self.header.version);
        if let Some(root) = self.root_pane_mut() {
            // A later pane can still refuse the removal.
            let mut updated = root.clone();
            removal.update_tree(&mut updated, version)?;
            *root = updated;
        }
        Ok(())
    }

    fn ensure_textures_block(&mut self) -> &mut NameList {
        if !self.blocks.iter().any(|b| matches!(b, Block::Textures(_))) {
            let at = self
                .blocks
                .iter()
                .position(|b| matches!(b, Block::Info(_)))
                .map_or(0, |i| i + 1);
            self.blocks.insert(at, Block::Textures(NameList::default()));
        }
        self.blocks
            .iter_mut()
            .find_map(|b| match b {
                Block::Textures(v) => Some(v),
                _ => None,
            })
            .unwrap()
    }

    fn ensure_fonts_block(&mut self) -> &mut NameList {
        if !self.blocks.iter().any(|b| matches!(b, Block::Fonts(_))) {
            let at = self
                .blocks
                .iter()
                .rposition(|b| matches!(b, Block::Info(_) | Block::Textures(_)))
                .map_or(0, |i| i + 1);
            self.blocks.insert(at, Block::Fonts(NameList::default()));
        }
        self.blocks
            .iter_mut()
            .find_map(|b| match b {
                Block::Fonts(v) => Some(v),
                _ => None,
            })
            .unwrap()
    }

    pub(super) fn ensure_materials_block(&mut self) -> &mut Materials {
        let is_materials = |b: &Block| matches!(b, Block::Materials(_) | Block::CafeMaterials(_));
        if !self.blocks.iter().any(is_materials) {
            let block = if self.flavor() == Flavor::Cafe {
                Block::CafeMaterials(CafeMaterials::default())
            } else {
                Block::Materials(Materials::default())
            };
            let at = self
                .blocks
                .iter()
                .rposition(|b| matches!(b, Block::Info(_) | Block::Textures(_) | Block::Fonts(_)))
                .map_or(0, |i| i + 1);
            self.blocks.insert(at, block);
        }
        self.blocks
            .iter_mut()
            .find_map(|b| match b {
                Block::Materials(v) => Some(v),
                Block::CafeMaterials(v) => Some(&mut v.shared),
                _ => None,
            })
            .unwrap()
    }
}

fn add_member<const N: usize>(panes: &mut Vec<FixedName<N>>, pane: &str) -> Result<()> {
    let name =
        FixedName::new(pane).ok_or_else(|| Error::invalid("invalid group member name", 0))?;
    if panes.contains(&name) {
        return Err(Error::invalid("pane is already in group", 0));
    }
    panes.push(name);
    Ok(())
}

fn remove_member<const N: usize>(panes: &mut Vec<FixedName<N>>, pane: &str) -> bool {
    let found = panes.iter().position(|p| p == pane);
    found.map(|i| panes.remove(i)).is_some()
}

fn validate_list_name(name: &str, what: &str) -> Result<()> {
    if name.is_empty() {
        return Err(Error::invalid(
            if what == "texture" {
                "texture name is empty"
            } else {
                "font name is empty"
            },
            0,
        ));
    }
    if name.as_bytes().contains(&0) {
        return Err(Error::invalid(
            if what == "texture" {
                "texture name holds a zero byte"
            } else {
                "font name holds a zero byte"
            },
            0,
        ));
    }
    Ok(())
}

fn remove_pane_in(parent: &mut PaneNode, name: &str) -> Option<PaneNode> {
    if let Some(pos) = parent.children.iter().position(|c| c.pane.name == name) {
        return Some(parent.children.remove(pos));
    }
    for child in &mut parent.children {
        if let Some(removed) = remove_pane_in(child, name) {
            return Some(removed);
        }
    }
    None
}

fn reorder_pane_in(parent: &mut PaneNode, name: &str, new_index: usize) -> Result<()> {
    if let Some(pos) = parent.children.iter().position(|c| c.pane.name == name) {
        if new_index >= parent.children.len() {
            return Err(Error::invalid("pane index out of range", 0));
        }
        let node = parent.children.remove(pos);
        parent.children.insert(new_index, node);
        return Ok(());
    }
    for child in &mut parent.children {
        match reorder_pane_in(child, name, new_index) {
            Ok(()) => return Ok(()),
            Err(e) if matches!(e.kind(), crate::ErrorKind::Invalid("pane not found")) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(Error::invalid("pane not found", 0))
}

#[derive(Clone, Copy)]
enum Removal {
    Material(u16),
    Font(u16),
}

impl Removal {
    fn shift(self, index: &mut u16) -> Result<bool> {
        let (removed, message) = match self {
            Self::Material(i) => (i, "material is still used by a pane"),
            Self::Font(i) => (i, "font is still used by a text box"),
        };
        if *index == removed {
            return Err(Error::invalid(message, 0));
        }
        if *index > removed && *index != u16::MAX {
            *index -= 1;
            return Ok(true);
        }
        Ok(false)
    }

    fn update(self, kind: &mut PaneKind) -> Result<bool> {
        match (self, kind.content_mut()) {
            (Self::Font(_), PaneKind::Text(t)) => self.shift(&mut t.font),
            (Self::Material(_), PaneKind::Picture(p)) => self.shift(&mut p.material),
            (Self::Material(_), PaneKind::Text(t)) => self.shift(&mut t.material),
            (Self::Material(_), PaneKind::Window(w)) => {
                let mut changed = self.shift(&mut w.content.material)?;
                for frame in &mut w.frames {
                    changed |= self.shift(&mut frame.material)?;
                }
                Ok(changed)
            }
            _ => Ok(false),
        }
    }

    fn update_tree(self, node: &mut PaneNode, version: Option<u32>) -> Result<()> {
        self.update(&mut node.pane.kind)?;
        if let Some(version) = version {
            self.update_part(&mut node.pane, version, 0)?;
        }
        for child in &mut node.children {
            self.update_tree(child, version)?;
        }
        Ok(())
    }

    fn update_part(self, owner: &mut Pane, version: u32, depth: usize) -> Result<bool> {
        let Some(part) = owner.cafe_part()? else {
            return Ok(false);
        };
        if depth >= 32 {
            return Err(Error::invalid("too many nested parts", 0));
        }
        let mut changes = Vec::new();
        let mut seen = BTreeSet::new();
        for section in part.overrides.into_iter().filter_map(|o| o.pane) {
            if !seen.insert(section.offset()) {
                continue;
            }
            let mut reader = section.reader();
            reader.cafe = Some(version);
            let mut pane = Pane::read(section.magic, &mut reader)?;
            if self.update(&mut pane.kind)? || self.update_part(&mut pane, version, depth + 1)? {
                let mut writer = Writer::new(Endian::Big);
                writer.cafe = Some(version);
                pane.write(&mut writer)?;
                if writer.pos() != section.body.data().len() {
                    return Err(Error::invalid(
                        "override pane changed size",
                        section.offset(),
                    ));
                }
                changes.push((section.body.base(), writer.into_inner()));
            }
        }
        // Keep the original offsets and padding of the part.
        let changed = !changes.is_empty();
        if let PaneKind::Part { body } = owner.kind.content_mut() {
            for (start, bytes) in changes {
                body[start..start + bytes.len()].copy_from_slice(&bytes);
            }
        }
        Ok(changed)
    }
}

fn find_group_node_mut<'a>(node: &'a mut GroupNode, name: &str) -> Option<&'a mut GroupNode> {
    if node.group.name == name {
        return Some(node);
    }
    for child in &mut node.children {
        if let Some(found) = find_group_node_mut(child, name) {
            return Some(found);
        }
    }
    None
}

fn remove_group_in(parent: &mut GroupNode, name: &str) -> Option<GroupNode> {
    if let Some(pos) = parent.children.iter().position(|c| c.group.name == name) {
        return Some(parent.children.remove(pos));
    }
    for child in &mut parent.children {
        if let Some(removed) = remove_group_in(child, name) {
            return Some(removed);
        }
    }
    None
}
