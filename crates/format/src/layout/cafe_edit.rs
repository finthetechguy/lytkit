//! Wii U parts and controls that can be changed and written.

use super::{Pane, PaneKind, UserData};
use crate::{
    Endian, Error, FixedName, RawSection, Reader, Result, Vec2, Vec3,
    section::{SECTION_HEADER_SIZE, read_section_ref},
    text::{read_cstring, write_cstring},
    writer::Writer,
};
use alloc::{string::String, vec::Vec};

/// Bytes of a part section before the part body.
const PART_BODY: usize = 84;
/// Size of the common properties up to the alpha.
const PROPERTIES_SIZE: usize = 48;

/// A nested layout and its overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedPart {
    /// Layout name.
    pub layout: String,
    /// Layout magnification.
    pub scale: Vec2,
    /// Overrides in file order.
    pub overrides: Vec<OwnedOverride>,
}

/// Changes to one pane of a nested layout.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedOverride {
    /// Target pane.
    pub name: FixedName<24>,
    /// Property usage flags.
    pub flags: [u8; 4],
    /// Replacement pane, with materials and fonts of the layout that holds the part.
    pub pane: Option<Pane>,
    /// Replacement user data.
    pub user_data: Option<UserData>,
    /// Common pane properties, used as the second flags byte says.
    pub properties: Option<PartProperties>,
}

/// Common pane properties of an override.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartProperties {
    /// Pane user bytes.
    pub user: [u8; 8],
    /// Position relative to the parent.
    pub translate: Vec3,
    /// Rotation in degrees around each axis.
    pub rotate: Vec3,
    /// Scale.
    pub scale: Vec2,
    /// Width and height.
    pub size: Vec2,
    /// Pane alpha, which some older files leave out.
    pub alpha: Option<u8>,
}

fn cafe_writer(version: u32) -> Writer {
    let mut w = Writer::new(Endian::Big);
    w.cafe = Some(version);
    w
}

fn write_embedded(
    w: &mut Writer,
    magic: [u8; 4],
    write: impl FnOnce(&mut Writer) -> Result<()>,
) -> Result<()> {
    let start = w.pos();
    w.bytes(&magic);
    let size = w.reserve_u32();
    write(w)?;
    w.patch_usize(size, w.pos() - start)
}

impl OwnedPart {
    /// Reads the body of a part pane from a layout of the given version.
    pub fn read(body: &[u8], version: u32) -> Result<Self> {
        let reader = || {
            let mut r = Reader::new(body, Endian::Big);
            r.cafe = Some(version);
            r
        };
        let mut r = reader();
        let count = r.u32_usize()?;
        let scale = Vec2::read(&mut r)?;
        let count = r.check_count(count, 40)?;
        let mut records = Vec::with_capacity(count);
        let mut starts = Vec::new();
        for _ in 0..count {
            let name = FixedName::read(&mut r)?;
            let flags: [u8; 4] = r.array()?;
            let mut targets = [None; 3];
            for target in &mut targets {
                let offset = r.u32_usize()?;
                if offset != 0 {
                    let at = offset
                        .checked_sub(PART_BODY)
                        .ok_or_else(|| r.invalid_at(r.pos() - 4, "invalid override offset"))?;
                    starts.push(at);
                    *target = Some(at);
                }
            }
            // Some files point missing data at the common properties.
            if targets[1] == targets[2] {
                targets[1] = None;
            }
            records.push((name, flags, targets));
        }
        starts.sort_unstable();
        let layout = read_cstring(&mut r)?;
        let mut overrides = Vec::with_capacity(count);
        for (name, flags, [pane, data, common]) in records {
            let pane = pane
                .map(|at| {
                    let s = read_section_ref(&mut reader().at(at)?)?;
                    Pane::read(s.magic, &mut s.reader())
                })
                .transpose()?;
            let user_data = data
                .map(|at| {
                    let s = read_section_ref(&mut reader().at(at)?)?;
                    if s.magic != UserData::MAGIC {
                        return Err(r.invalid_at(at, "override data is not user data"));
                    }
                    UserData::read(&mut s.reader())
                })
                .transpose()?;
            let properties = common
                .map(|at| {
                    let next = starts.partition_point(|&s| s <= at);
                    let end = starts.get(next).copied().unwrap_or(body.len());
                    PartProperties::read(&mut reader().at(at)?, end.saturating_sub(at))
                })
                .transpose()?;
            overrides.push(OwnedOverride {
                name,
                flags,
                pane,
                user_data,
                properties,
            });
        }
        Ok(OwnedPart {
            layout,
            scale,
            overrides,
        })
    }

    /// Writes the body of a part pane for a layout of the given version.
    pub fn write(&self, version: u32) -> Result<Vec<u8>> {
        let mut w = cafe_writer(version);
        w.u32_usize(self.overrides.len())?;
        self.scale.write(&mut w);
        let mut slots = Vec::with_capacity(self.overrides.len());
        for o in &self.overrides {
            o.name.write(&mut w);
            w.bytes(&o.flags);
            slots.push([w.reserve_u32(), w.reserve_u32(), w.reserve_u32()]);
        }
        write_cstring(&mut w, &self.layout)?;
        w.align(4);
        for (o, [pane, data, common]) in self.overrides.iter().zip(slots) {
            if let Some(p) = &o.pane {
                if !matches!(p.kind, PaneKind::Cafe(_)) {
                    return Err(Error::invalid("override pane is not a Wii U pane", w.pos()));
                }
                w.patch_usize(pane, w.pos() + PART_BODY)?;
                write_embedded(&mut w, p.kind.magic(), |w| p.write(w))?;
                w.align(4);
            }
            if let Some(d) = &o.user_data {
                w.patch_usize(data, w.pos() + PART_BODY)?;
                write_embedded(&mut w, UserData::MAGIC, |w| d.write(w))?;
            }
            if let Some(p) = &o.properties {
                w.patch_usize(common, w.pos() + PART_BODY)?;
                p.write(&mut w);
            }
        }
        Ok(w.into_inner())
    }
}

impl PartProperties {
    fn read(r: &mut Reader<'_>, len: usize) -> Result<Self> {
        Ok(PartProperties {
            user: r.array()?,
            translate: Vec3::read(r)?,
            rotate: Vec3::read(r)?,
            scale: Vec2::read(r)?,
            size: Vec2::read(r)?,
            alpha: (len > PROPERTIES_SIZE).then(|| r.u8()).transpose()?,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.bytes(&self.user);
        self.translate.write(w);
        self.rotate.write(w);
        self.scale.write(w);
        self.size.write(w);
        if let Some(alpha) = self.alpha {
            w.bytes(&[alpha, 0, 0, 0]);
        }
    }
}

/// A control and the names bound to its slots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnedControl {
    /// Control type.
    pub name: String,
    /// Instance name, only in version 3 and later.
    pub instance: Option<String>,
    /// Panes in slot order.
    pub panes: Vec<FixedName<24>>,
    /// Animations in slot order.
    pub animations: Vec<String>,
    /// Name of each pane slot, only in version 3 and later.
    pub pane_slots: Vec<String>,
    /// Name of each animation slot, only in version 3 and later.
    pub animation_slots: Vec<String>,
}

/// Whether controls of this layout version name the instance and each slot.
pub(super) fn has_slot_names(version: u32) -> bool {
    version >= 0x0300_0000
}

// Reads strings from a table of offsets that count from the table.
fn read_strings(r: &mut Reader<'_>, count: usize) -> Result<Vec<String>> {
    let base = r.pos();
    (0..r.check_count(count, 4)?)
        .map(|_| {
            let offset = r.u32_usize()?;
            read_cstring(&mut r.at(base.saturating_add(offset))?)
        })
        .collect()
}

fn write_strings(w: &mut Writer, strings: &[String]) -> Result<()> {
    let base = w.pos();
    let slots: Vec<_> = strings.iter().map(|_| w.reserve_u32()).collect();
    for (slot, s) in slots.into_iter().zip(strings) {
        w.patch_offset(slot, base)?;
        write_cstring(w, s)?;
    }
    w.align(4);
    Ok(())
}

impl OwnedControl {
    /// The section magic.
    pub const MAGIC: [u8; 4] = *b"cnt1";

    /// Reads the section body from a layout of the given version.
    pub fn read(body: &[u8], version: u32) -> Result<Self> {
        let mut r = Reader::new(body, Endian::Big);
        let at = |offset: usize| {
            let r = Reader::new(body, Endian::Big);
            r.at(offset
                .checked_sub(SECTION_HEADER_SIZE)
                .ok_or_else(|| r.invalid_at(0, "invalid control offset"))?)
        };
        let named = has_slot_names(version);
        let instance = named
            .then(|| read_cstring(&mut at(r.u32_usize()?)?))
            .transpose()?;
        let mut p = at(r.u32_usize()?)?;
        let pane_count = usize::from(r.u16()?);
        let animation_count = usize::from(r.u16()?);
        let mut pane_slots = Vec::new();
        let mut animation_slots = Vec::new();
        if named {
            pane_slots = read_strings(&mut at(r.u32_usize()?)?, pane_count)?;
            animation_slots = read_strings(&mut at(r.u32_usize()?)?, animation_count)?;
        }
        Ok(OwnedControl {
            name: read_cstring(&mut r)?,
            instance,
            panes: (0..p.check_count(pane_count, 24)?)
                .map(|_| FixedName::read(&mut p))
                .collect::<Result<_>>()?,
            animations: read_strings(&mut p, animation_count)?,
            pane_slots,
            animation_slots,
        })
    }

    /// Writes the section for a layout of the given version.
    pub fn write(&self, version: u32) -> Result<RawSection> {
        let named = has_slot_names(version);
        let slots = |values: usize, names: usize| names == if named { values } else { 0 };
        if self.instance.is_some() != named
            || !slots(self.panes.len(), self.pane_slots.len())
            || !slots(self.animations.len(), self.animation_slots.len())
        {
            return Err(Error::invalid(
                "control names do not match the layout version",
                0,
            ));
        }
        let mut w = cafe_writer(version);
        let count =
            |n: usize| u16::try_from(n).map_err(|_| Error::invalid("too many control slots", 0));
        let instance = named.then(|| w.reserve_u32());
        let panes = w.reserve_u32();
        w.u16(count(self.panes.len())?);
        w.u16(count(self.animations.len())?);
        let names = named.then(|| (w.reserve_u32(), w.reserve_u32()));
        write_cstring(&mut w, &self.name)?;
        w.align(4);
        if let (Some(slot), Some(name)) = (instance, &self.instance) {
            w.patch_usize(slot, w.pos() + SECTION_HEADER_SIZE)?;
            write_cstring(&mut w, name)?;
            w.align(4);
        }
        w.patch_usize(panes, w.pos() + SECTION_HEADER_SIZE)?;
        self.panes.iter().for_each(|p| p.write(&mut w));
        write_strings(&mut w, &self.animations)?;
        if let Some((pane_names, animation_names)) = names {
            w.patch_usize(pane_names, w.pos() + SECTION_HEADER_SIZE)?;
            write_strings(&mut w, &self.pane_slots)?;
            w.patch_usize(animation_names, w.pos() + SECTION_HEADER_SIZE)?;
            write_strings(&mut w, &self.animation_slots)?;
        }
        Ok(RawSection::new(Self::MAGIC, w.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{CafePane, UserDataEntry, UserDataValue};
    use alloc::{boxed::Box, vec};

    fn part(alpha: Option<u8>) -> OwnedPart {
        let pane = Pane {
            flags: 1,
            origin: 4,
            alpha: 255,
            mag_flags: 0,
            name: FixedName::new("P_A").unwrap(),
            translate: Vec3::new(1.0, 2.0, 3.0),
            rotate: Vec3::new(0.0, 0.0, 0.0),
            scale: Vec2::new(1.0, 1.0),
            size: Vec2::new(8.0, 8.0),
            kind: PaneKind::Cafe(Box::new(CafePane {
                user: [1; 8],
                kind: PaneKind::Null { extra: vec![] },
                text: None,
            })),
        };
        let properties = PartProperties {
            user: [2; 8],
            translate: Vec3::new(4.0, 5.0, 6.0),
            rotate: Vec3::new(0.0, 0.0, 90.0),
            scale: Vec2::new(2.0, 2.0),
            size: Vec2::new(16.0, 16.0),
            alpha,
        };
        let empty = OwnedOverride {
            name: FixedName::new("P_A").unwrap(),
            flags: [0, 8, 0, 0],
            pane: None,
            user_data: None,
            properties: Some(properties),
        };
        OwnedPart {
            layout: "Button".into(),
            scale: Vec2::new(1.0, 1.0),
            overrides: vec![
                empty.clone(),
                OwnedOverride {
                    pane: Some(pane),
                    user_data: Some(UserData {
                        entries: vec![UserDataEntry {
                            name: "n".into(),
                            value: UserDataValue::Ints(vec![5]),
                            reserved: 0,
                        }],
                        reserved: 0,
                    }),
                    ..empty
                },
            ],
        }
    }

    #[test]
    fn part_round_trip() {
        for (version, alpha) in [(0x0202_0000, None), (0x0502_0000, Some(128))] {
            let part = part(alpha);
            let body = part.write(version).unwrap();
            assert_eq!(OwnedPart::read(&body, version).unwrap(), part);
            for len in 0..body.len() {
                let _ = OwnedPart::read(&body[..len], version);
            }
        }
    }

    #[test]
    fn shared_offset_means_no_user_data() {
        let part = part(None);
        let mut body = part.write(0x0202_0000).unwrap();
        // Copies the common offset of the first record over its data offset.
        body.copy_within(48..52, 44);
        let read = OwnedPart::read(&body, 0x0202_0000).unwrap();
        assert_eq!(read, part);
        let pane = Pane {
            kind: PaneKind::Part { body },
            ..part.overrides[1].pane.clone().unwrap()
        };
        let read = pane.cafe_part().unwrap().unwrap();
        assert!(read.overrides[0].data.is_none());
        assert!(read.overrides[0].common.is_some());
        assert!(read.overrides[1].data.is_some());
    }

    #[test]
    fn control_round_trip() {
        let old = OwnedControl {
            name: "Button".into(),
            panes: vec![FixedName::new("B_Hit").unwrap()],
            animations: vec!["On".into(), String::new()],
            ..Default::default()
        };
        let new = OwnedControl {
            instance: Some("Button0".into()),
            pane_slots: vec!["Hit".into()],
            animation_slots: vec!["Select".into(), "Cancel".into()],
            ..old.clone()
        };
        for (version, control) in [
            (0x0202_0000, &old),
            (0x0303_0000, &new),
            (0x0400_0000, &new),
            (0x0502_0000, &new),
        ] {
            let section = control.write(version).unwrap();
            assert_eq!(
                OwnedControl::read(&section.body, version).unwrap(),
                *control
            );
            for len in 0..section.body.len() {
                let _ = OwnedControl::read(&section.body[..len], version);
            }
        }
        assert!(old.write(0x0502_0000).is_err());
        assert!(new.write(0x0202_0000).is_err());
    }
}
