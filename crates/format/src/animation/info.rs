//! The `pai1` section: the curves that drive panes and materials.
//!
//! Entries name a pane or material. Each entry holds tags (`CLPA`, `CLVI`, `CLVC`, `CLMC`, `CLTS`,
//! `CLTP`), each tag holds tracks, and each track holds keys. Offsets to entries count from the section
//! start, offsets to tags from their entry, offsets to tracks from their tag, and offsets to keys from
//! their track.

use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Context, Error, Result};
use crate::reader::Reader;
use crate::section::SECTION_HEADER_SIZE;
use crate::text::{FixedName, full_name, read_cstring, write_cstring};
use crate::writer::Writer;

/// The `pai1` section.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimInfo {
    /// Number of frames.
    pub frame_size: u16,
    /// Non-zero if the animation loops.
    pub looped: u8,
    /// Byte after the loop flag, normally zero.
    pub reserved: u8,
    /// Texture file names that `CLTP` keys pick from.
    pub textures: Vec<String>,
    /// The animated panes and materials.
    pub entries: Vec<AnimEntry>,
}

/// What an entry animates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnimTarget {
    /// A pane.
    Pane,
    /// A material.
    Material,
    /// A value with no known meaning.
    Other(u8),
}

impl AnimTarget {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => AnimTarget::Pane,
            1 => AnimTarget::Material,
            v => AnimTarget::Other(v),
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            AnimTarget::Pane => 0,
            AnimTarget::Material => 1,
            AnimTarget::Other(v) => v,
        }
    }
}

/// The curves for one pane or material.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimEntry {
    /// Name of the pane or material.
    pub name: FixedName<0x14>,
    /// Whether the name is a pane or a material.
    pub target: AnimTarget,
    /// Bytes after the target, normally zero.
    pub reserved: [u8; 2],
    /// The tags, each a group of tracks.
    pub tags: Vec<AnimTagCurves>,
}

/// A group of tracks for one kind of value, like `CLPA` for pane position, rotation, scale and size.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimTagCurves {
    /// The tag magic.
    pub magic: [u8; 4],
    /// Bytes after the track count, normally zero.
    pub reserved: [u8; 3],
    /// The tracks.
    pub tracks: Vec<AnimTrack>,
}

/// One curve, driving one value.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimTrack {
    /// Which texture map or other slot the curve drives, normally 0.
    pub index: u8,
    /// Which value the curve drives; the meaning depends on the tag.
    pub target: u8,
    /// Byte after the curve kind, normally zero.
    pub reserved: u8,
    /// Field after the key count, normally zero.
    pub reserved2: u16,
    /// The keys.
    pub keys: Keys,
}

impl AnimTrack {
    /// Sets the frame of the key at `index`.
    pub fn set_key_frame(&mut self, index: usize, frame: f32) -> Result<()> {
        self.keys.set_frame(index, frame)
    }

    /// Sets the value of a constant or step key at `index`.
    pub fn set_step_value(&mut self, index: usize, value: i16) -> Result<()> {
        self.keys.set_step_value(index, value)
    }

    /// Sets the value of a Hermite key at `index`.
    pub fn set_hermite_value(&mut self, index: usize, value: f32) -> Result<()> {
        self.keys.set_hermite_value(index, value)
    }

    /// Sets the slope of a Hermite key at `index`.
    pub fn set_hermite_slope(&mut self, index: usize, slope: f32) -> Result<()> {
        self.keys.set_hermite_slope(index, slope)
    }
}

/// The keys of a track, by curve kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Keys {
    /// Kind 0: each value holds until the next key.
    Constant(Vec<StepKey>),
    /// Kind 1: each value holds until the next key.
    Step(Vec<StepKey>),
    /// Kind 2: a smooth curve through the keys, with a slope at each.
    Hermite(Vec<HermiteKey>),
}

impl Keys {
    fn kind(&self) -> u8 {
        match self {
            Keys::Constant(_) => 0,
            Keys::Step(_) => 1,
            Keys::Hermite(_) => 2,
        }
    }

    /// Number of keys.
    pub fn len(&self) -> usize {
        match self {
            Keys::Constant(k) | Keys::Step(k) => k.len(),
            Keys::Hermite(k) => k.len(),
        }
    }

    /// True if there are no keys.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Sets the frame of the key at `index`.
    pub fn set_frame(&mut self, index: usize, frame: f32) -> Result<()> {
        match self {
            Keys::Constant(keys) | Keys::Step(keys) => {
                let k = keys
                    .get_mut(index)
                    .ok_or_else(|| Error::invalid("key index out of range", 0))?;
                k.frame = frame;
            }
            Keys::Hermite(keys) => {
                let k = keys
                    .get_mut(index)
                    .ok_or_else(|| Error::invalid("key index out of range", 0))?;
                k.frame = frame;
            }
        }
        Ok(())
    }

    /// Sets the value of a constant or step key at `index`.
    pub fn set_step_value(&mut self, index: usize, value: i16) -> Result<()> {
        match self {
            Keys::Constant(keys) | Keys::Step(keys) => {
                let k = keys
                    .get_mut(index)
                    .ok_or_else(|| Error::invalid("key index out of range", 0))?;
                k.value = value;
                Ok(())
            }
            Keys::Hermite(_) => Err(Error::invalid("track does not have step keys", 0)),
        }
    }

    /// Sets the value of a Hermite key at `index`.
    pub fn set_hermite_value(&mut self, index: usize, value: f32) -> Result<()> {
        match self {
            Keys::Hermite(keys) => {
                let k = keys
                    .get_mut(index)
                    .ok_or_else(|| Error::invalid("key index out of range", 0))?;
                k.value = value;
                Ok(())
            }
            Keys::Constant(_) | Keys::Step(_) => {
                Err(Error::invalid("track does not have Hermite keys", 0))
            }
        }
    }

    /// Sets the slope of a Hermite key at `index`.
    pub fn set_hermite_slope(&mut self, index: usize, slope: f32) -> Result<()> {
        match self {
            Keys::Hermite(keys) => {
                let k = keys
                    .get_mut(index)
                    .ok_or_else(|| Error::invalid("key index out of range", 0))?;
                k.slope = slope;
                Ok(())
            }
            Keys::Constant(_) | Keys::Step(_) => {
                Err(Error::invalid("track does not have Hermite keys", 0))
            }
        }
    }
}

/// A key of a constant or step curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepKey {
    /// Frame of the key.
    pub frame: f32,
    /// Value from the key onward.
    pub value: i16,
    /// Field after the value, normally zero.
    pub reserved: u16,
}

/// A key of a Hermite curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HermiteKey {
    /// Frame of the key.
    pub frame: f32,
    /// Value at the key.
    pub value: f32,
    /// Slope at the key.
    pub slope: f32,
}

/// A Wii U `pai1` section.
#[derive(Debug, Clone, PartialEq)]
pub struct CafeAnimInfo {
    /// The shared fields, with entry names cut to 20 bytes.
    pub info: AnimInfo,
    /// Full entry names, one per entry in the same order.
    pub names: Vec<FixedName<28>>,
}

impl CafeAnimInfo {
    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut names = Vec::new();
        let info = AnimInfo::read_with(r, |e| {
            let name: FixedName<28> = FixedName::read(e)?;
            names.push(name);
            Ok(name.resize())
        })?;
        Ok(CafeAnimInfo { info, names })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        if self.names.len() != self.info.entries.len() {
            return Err(Error::invalid("each entry needs one full name", w.pos()));
        }
        self.info.write_with(w, |w, i| {
            self.name(i)
                .ok_or_else(|| Error::invalid("several full names match an entry", w.pos()))?
                .write(w);
            Ok(())
        })
    }

    /// The full name of an entry, unless its short name was changed to one that several names share.
    pub fn name(&self, index: usize) -> Option<FixedName<28>> {
        full_name(&self.info.entries.get(index)?.name, &self.names, index)
    }
}

impl AnimInfo {
    /// The section magic.
    pub const MAGIC: [u8; 4] = *b"pai1";

    /// True if the animation loops.
    pub fn is_loop(&self) -> bool {
        self.looped != 0
    }

    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Self::read_with(r, FixedName::read)
    }

    fn read_with(
        r: &mut Reader<'_>,
        mut read_name: impl FnMut(&mut Reader<'_>) -> Result<FixedName<0x14>>,
    ) -> Result<Self> {
        let frame_size = r.u16()?;
        let looped = r.u8()?;
        let reserved = r.u8()?;
        let texture_count = usize::from(r.u16()?);
        let entry_count = usize::from(r.u16()?);
        let table_at = r.pos();
        let entry_table = r.u32_usize()?;
        let names = r.pos();
        let texture_count = r.check_count(texture_count, 4)?;
        let mut textures = Vec::with_capacity(texture_count);
        for i in 0..texture_count {
            let offset = r.peek_u32(names + i * 4).context(("texture", i))? as usize;
            let mut t = r.at(names.saturating_add(offset)).context(("texture", i))?;
            textures.push(read_cstring(&mut t).context(("texture", i))?);
        }
        let Some(table) = entry_table.checked_sub(SECTION_HEADER_SIZE) else {
            return Err(r.invalid_at(table_at, "entry table offset is inside the section header"));
        };
        let t = r.at(table)?;
        let entry_count = t.check_count(entry_count, 4)?;
        let mut entries = Vec::with_capacity(entry_count);
        for i in 0..entry_count {
            let offset = t.peek_u32(table + i * 4).context(("entry", i))? as usize;
            let Some(at) = offset.checked_sub(SECTION_HEADER_SIZE) else {
                return Err(
                    r.invalid_at(table + i * 4, "entry offset is inside the section header")
                )
                .context(("entry", i));
            };
            entries.push(read_entry(r, at, &mut read_name).context(("entry", i))?);
        }
        Ok(AnimInfo {
            frame_size,
            looped,
            reserved,
            textures,
            entries,
        })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        self.write_with(w, |w, i| {
            self.entries[i].name.write(w);
            Ok(())
        })
    }

    fn write_with(
        &self,
        w: &mut Writer,
        write_name: impl Fn(&mut Writer, usize) -> Result<()>,
    ) -> Result<()> {
        let start = w.pos();
        w.u16(self.frame_size);
        w.u8(self.looped);
        w.u8(self.reserved);
        w.u16(count_u16(self.textures.len(), w.pos())?);
        w.u16(count_u16(self.entries.len(), w.pos())?);
        let table = w.reserve_u32();
        let names = w.pos();
        let slots: Vec<_> = self.textures.iter().map(|_| w.reserve_u32()).collect();
        for (slot, name) in slots.into_iter().zip(&self.textures) {
            w.patch_offset(slot, names)?;
            write_cstring(w, name)?;
        }
        w.align(4);
        w.patch_usize(table, w.pos() - start + SECTION_HEADER_SIZE)?;
        let slots: Vec<_> = self.entries.iter().map(|_| w.reserve_u32()).collect();
        for (i, (slot, entry)) in slots.into_iter().zip(&self.entries).enumerate() {
            w.patch_usize(slot, w.pos() - start + SECTION_HEADER_SIZE)?;
            write_entry(w, entry, |w| write_name(w, i)).context(("entry", i))?;
        }
        Ok(())
    }
}

fn count_u8(n: usize, at: usize) -> Result<u8> {
    u8::try_from(n).map_err(|_| Error::invalid("count does not fit in 8 bits", at))
}

fn count_u16(n: usize, at: usize) -> Result<u16> {
    u16::try_from(n).map_err(|_| Error::invalid("count does not fit in 16 bits", at))
}

// Reads a table of `count` offsets at the reader position, each from `base`, and reads an item at each.
fn read_table<T>(
    r: &Reader<'_>,
    at: &mut Reader<'_>,
    base: usize,
    count: usize,
    what: &'static str,
    read: impl Fn(&Reader<'_>, usize) -> Result<T>,
) -> Result<Vec<T>> {
    let count = at.check_count(count, 4)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let offset = at.u32_usize().context((what, i))?;
        out.push(read(r, base.saturating_add(offset)).context((what, i))?);
    }
    Ok(out)
}

fn read_entry(
    r: &Reader<'_>,
    start: usize,
    read_name: impl FnOnce(&mut Reader<'_>) -> Result<FixedName<0x14>>,
) -> Result<AnimEntry> {
    let mut e = r.at(start)?;
    let name = read_name(&mut e)?;
    let tag_count = usize::from(e.u8()?);
    let target = AnimTarget::from_u8(e.u8()?);
    let reserved = e.array()?;
    let tags = read_table(r, &mut e, start, tag_count, "tag", read_tag)?;
    Ok(AnimEntry {
        name,
        target,
        reserved,
        tags,
    })
}

fn read_tag(r: &Reader<'_>, start: usize) -> Result<AnimTagCurves> {
    let mut t = r.at(start)?;
    let magic = t.array()?;
    let track_count = usize::from(t.u8()?);
    let reserved = t.array()?;
    let tracks = read_table(r, &mut t, start, track_count, "track", read_track)?;
    Ok(AnimTagCurves {
        magic,
        reserved,
        tracks,
    })
}

fn read_track(r: &Reader<'_>, start: usize) -> Result<AnimTrack> {
    let mut t = r.at(start)?;
    let index = t.u8()?;
    let target = t.u8()?;
    let curve_at = t.pos();
    let curve = t.u8()?;
    let reserved = t.u8()?;
    let key_count = usize::from(t.u16()?);
    let reserved2 = t.u16()?;
    let keys_offset = t.u32_usize()?;
    let mut k = r.at(start.saturating_add(keys_offset)).context("keys")?;
    let keys = match curve {
        0 | 1 => {
            let count = k.check_count(key_count, 8)?;
            let mut keys = Vec::with_capacity(count);
            for _ in 0..count {
                keys.push(StepKey {
                    frame: k.f32()?,
                    value: k.i16()?,
                    reserved: k.u16()?,
                });
            }
            if curve == 0 {
                Keys::Constant(keys)
            } else {
                Keys::Step(keys)
            }
        }
        2 => {
            let count = k.check_count(key_count, 12)?;
            let mut keys = Vec::with_capacity(count);
            for _ in 0..count {
                keys.push(HermiteKey {
                    frame: k.f32()?,
                    value: k.f32()?,
                    slope: k.f32()?,
                });
            }
            Keys::Hermite(keys)
        }
        _ => return Err(r.invalid_at(curve_at, "unknown curve kind")),
    };
    Ok(AnimTrack {
        index,
        target,
        reserved,
        reserved2,
        keys,
    })
}

fn write_entry(
    w: &mut Writer,
    e: &AnimEntry,
    write_name: impl FnOnce(&mut Writer) -> Result<()>,
) -> Result<()> {
    let start = w.pos();
    write_name(w)?;
    w.u8(count_u8(e.tags.len(), w.pos())?);
    w.u8(e.target.to_u8());
    w.bytes(&e.reserved);
    let slots: Vec<_> = e.tags.iter().map(|_| w.reserve_u32()).collect();
    for (slot, tag) in slots.into_iter().zip(&e.tags) {
        w.patch_offset(slot, start)?;
        write_tag(w, tag)?;
    }
    Ok(())
}

fn write_tag(w: &mut Writer, tag: &AnimTagCurves) -> Result<()> {
    let start = w.pos();
    w.bytes(&tag.magic);
    w.u8(count_u8(tag.tracks.len(), w.pos())?);
    w.bytes(&tag.reserved);
    let slots: Vec<_> = tag.tracks.iter().map(|_| w.reserve_u32()).collect();
    for (slot, track) in slots.into_iter().zip(&tag.tracks) {
        w.patch_offset(slot, start)?;
        write_track(w, track)?;
    }
    Ok(())
}

fn write_track(w: &mut Writer, t: &AnimTrack) -> Result<()> {
    let start = w.pos();
    w.u8(t.index);
    w.u8(t.target);
    w.u8(t.keys.kind());
    w.u8(t.reserved);
    w.u16(count_u16(t.keys.len(), w.pos())?);
    w.u16(t.reserved2);
    let keys = w.reserve_u32();
    w.patch_offset(keys, start)?;
    match &t.keys {
        Keys::Constant(keys) | Keys::Step(keys) => {
            for k in keys {
                w.f32(k.frame);
                w.i16(k.value);
                w.u16(k.reserved);
            }
        }
        Keys::Hermite(keys) => {
            for k in keys {
                w.f32(k.frame);
                w.f32(k.value);
                w.f32(k.slope);
            }
        }
    }
    Ok(())
}
