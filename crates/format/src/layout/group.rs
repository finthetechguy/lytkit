//! Groups: named lists of panes (`grp1`), nested between `grs1` and `gre1`.

use crate::animation::tag::group_width;
use alloc::vec::Vec;

use crate::error::{Context, Error, Result};
use crate::layout::pane::MAX_DEPTH;
use crate::reader::Reader;
use crate::section::{SectionRef, SectionWriter};
use crate::text::FixedName;
use crate::writer::Writer;

/// Magic of a group section.
pub const GROUP: [u8; 4] = *b"grp1";
/// Magic of the section that opens a list of child groups.
pub const GROUP_CHILDREN_START: [u8; 4] = *b"grs1";
/// Magic of the section that closes a list of child groups.
pub const GROUP_CHILDREN_END: [u8; 4] = *b"gre1";

/// One group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Group {
    /// Name of the group.
    pub name: FixedName<32>,
    /// Names of the panes in the group.
    pub panes: Vec<FixedName<24>>,
    /// Field after the pane count, normally zero.
    pub reserved: u16,
}

impl Group {
    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let name = FixedName::read_width(r, group_width(r.cafe))?;
        let (a, b) = (r.u16()?, r.u16()?);
        let (count, reserved) = if group_width(r.cafe) == 32 {
            (b, a)
        } else {
            (a, b)
        };
        let count = usize::from(count);
        let width = if r.cafe.is_some() { 24 } else { 16 };
        let count = r.check_count(count, width)?;
        let panes = (0..count)
            .map(|i| FixedName::read_width(r, width).context(("pane", i)))
            .collect::<Result<_>>()?;
        Ok(Group {
            name,
            panes,
            reserved,
        })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        self.name.write_width(w, group_width(w.cafe))?;
        let count = u16::try_from(self.panes.len())
            .map_err(|_| Error::invalid("too many panes in a group", w.pos()))?;
        if group_width(w.cafe) == 32 {
            w.u16(self.reserved);
            w.u16(count);
        } else {
            w.u16(count);
            w.u16(self.reserved);
        }
        for p in &self.panes {
            p.write_width(w, if w.cafe.is_some() { 24 } else { 16 })?;
        }
        Ok(())
    }
}

/// A group with its child groups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupNode {
    /// The group.
    pub group: Group,
    /// Child groups in order.
    pub children: Vec<GroupNode>,
}

impl GroupNode {
    /// Reads a group and its children, starting at `sections[*pos]`, and moves `pos` past them.
    pub fn read(sections: &[SectionRef<'_>], pos: &mut usize) -> Result<GroupNode> {
        read_node(sections, pos, 0)
    }

    /// Writes the group and its children.
    pub fn write(&self, out: &mut SectionWriter) -> Result<()> {
        out.section(GROUP, |w| self.group.write(w))?;
        if !self.children.is_empty() {
            out.section(GROUP_CHILDREN_START, |_| Ok(()))?;
            for child in &self.children {
                child.write(out)?;
            }
            out.section(GROUP_CHILDREN_END, |_| Ok(()))?;
        }
        Ok(())
    }

    /// Every group in this tree, parents before children.
    pub fn iter(&self) -> impl Iterator<Item = &GroupNode> {
        let mut stack = alloc::vec![self];
        core::iter::from_fn(move || {
            let node = stack.pop()?;
            stack.extend(node.children.iter().rev());
            Some(node)
        })
    }

    /// The first group in this tree with `name`.
    pub fn find(&self, name: &str) -> Option<&Group> {
        self.iter().map(|n| &n.group).find(|g| g.name == name)
    }

    /// The first group in this tree with `name`, for changing.
    pub fn find_mut(&mut self, name: &str) -> Option<&mut Group> {
        if self.group.name == name {
            return Some(&mut self.group);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(name) {
                return Some(found);
            }
        }
        None
    }
}

fn read_node(sections: &[SectionRef<'_>], pos: &mut usize, depth: usize) -> Result<GroupNode> {
    let section = sections
        .get(*pos)
        .filter(|s| s.magic == GROUP)
        .ok_or_else(|| Error::invalid("group section is missing", 0))?;
    if depth > MAX_DEPTH {
        return Err(Error::invalid("group tree is too deep", section.offset()));
    }
    let index = *pos;
    let group = Group::read(&mut section.reader()).context(("section", index))?;
    *pos += 1;
    let mut node = GroupNode {
        group,
        children: Vec::new(),
    };
    if sections
        .get(*pos)
        .is_some_and(|s| s.magic == GROUP_CHILDREN_START)
    {
        let open = sections[*pos].offset();
        *pos += 1;
        loop {
            let Some(s) = sections.get(*pos) else {
                return Err(Error::invalid("group list has no end", open));
            };
            if s.magic == GROUP_CHILDREN_END {
                *pos += 1;
                break;
            }
            if s.magic != GROUP {
                return Err(Error::invalid(
                    "section inside a group list is not a group",
                    s.offset(),
                ));
            }
            node.children.push(read_node(sections, pos, depth + 1)?);
        }
    }
    Ok(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Endian;
    use crate::section::read_section_ref;
    use alloc::vec;

    fn group(name: &str, panes: &[&str]) -> GroupNode {
        GroupNode {
            group: Group {
                name: FixedName::new(name).unwrap(),
                panes: panes.iter().map(|p| FixedName::new(p).unwrap()).collect(),
                reserved: 0,
            },
            children: vec![],
        }
    }

    #[test]
    fn round_trip() {
        let mut root = group("RootGroup", &[]);
        let mut a = group("G_A", &["P_00", "P_01"]);
        a.children.push(group("G_A1", &["T_00"]));
        root.children.push(a);
        root.children.push(group("G_B", &[]));
        let mut out = SectionWriter::new(Endian::Big);
        root.write(&mut out).unwrap();
        assert_eq!(out.count, 8);
        let bytes = out.w.into_inner();
        let mut r = Reader::new(&bytes, Endian::Big);
        let sections: Vec<_> = (0..8).map(|_| read_section_ref(&mut r).unwrap()).collect();
        let mut pos = 0;
        let back = GroupNode::read(&sections, &mut pos).unwrap();
        assert_eq!(pos, 8);
        assert_eq!(back, root);
        assert_eq!(back.find("G_A1").unwrap().panes[0], "T_00");
        assert!(GroupNode::read(&sections[..7], &mut 0).is_err());
        assert!(GroupNode::read(&sections, &mut 1).is_err());
    }
}
