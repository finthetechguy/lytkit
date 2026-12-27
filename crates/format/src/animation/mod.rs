//! Layout animation files (`CLAN`): which groups an animation is for, and the curves it plays.

mod info;
pub(crate) mod tag;

pub use info::{
    AnimEntry, AnimInfo, AnimTagCurves, AnimTarget, AnimTrack, CafeAnimInfo, HermiteKey, Keys,
    StepKey,
};
pub use tag::{AnimGroupRef, AnimTag, CafeAnimTag};

use alloc::string::String;
use alloc::vec::Vec;

use crate::common::{FileHeader, FileKind, Flavor};
use crate::error::{Context, Error, Result};
use crate::section::{RawSection, SectionWriter, read_sections};

/// An animation file.
///
/// Sections are kept in file order, so writing an animation that was read gives the same bytes. `pah1`
/// and other sections with no typed model are kept raw.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    /// The file header.
    pub header: FileHeader,
    /// The sections in file order.
    pub blocks: Vec<AnimBlock>,
}

/// One section of an animation.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum AnimBlock {
    /// `pat1`.
    Tag(AnimTag),
    /// `pai1`.
    Info(AnimInfo),
    /// A Wii U `pat1`.
    CafeTag(CafeAnimTag),
    /// A Wii U `pai1`.
    CafeInfo(CafeAnimInfo),
    /// A section with no typed model.
    Raw(RawSection),
}

impl Animation {
    /// Reads an animation.
    pub fn read(data: &[u8]) -> Result<Animation> {
        let ctr = FileKind::Animation.magic(Flavor::Ctr);
        let magic = if data.starts_with(&ctr) {
            ctr
        } else {
            FileKind::Animation.magic(Flavor::Cafe)
        };
        let (header, sections) = read_sections(data, magic)?;
        let mut blocks = Vec::with_capacity(sections.len());
        for s in &sections {
            let mut r = s.reader();
            let block = match &s.magic {
                b"pat1" if magic == ctr => AnimBlock::Tag(AnimTag::read(&mut r).context("pat1")?),
                b"pai1" if magic == ctr => AnimBlock::Info(AnimInfo::read(&mut r).context("pai1")?),
                b"pat1" if r.cafe.is_some() => {
                    AnimBlock::CafeTag(CafeAnimTag::read(&mut r).context("pat1")?)
                }
                b"pai1" if r.cafe.is_some() => {
                    AnimBlock::CafeInfo(CafeAnimInfo::read(&mut r).context("pai1")?)
                }
                _ => AnimBlock::Raw(s.to_raw()),
            };
            blocks.push(block);
        }
        Ok(Animation { header, blocks })
    }

    /// Writes the animation from its typed data.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut out = SectionWriter::new(self.header.endian);
        let slots = self.header.write(&mut out.w)?;
        for (i, block) in self.blocks.iter().enumerate() {
            match block {
                AnimBlock::Tag(v) => out.section(AnimTag::MAGIC, |w| v.write(w)),
                AnimBlock::Info(v) => out.section(AnimInfo::MAGIC, |w| v.write(w)),
                AnimBlock::CafeTag(v) => out.section(AnimTag::MAGIC, |w| v.write(w)),
                AnimBlock::CafeInfo(v) => out.section(AnimInfo::MAGIC, |w| v.write(w)),
                AnimBlock::Raw(v) => out.raw(v),
            }
            .context(("block", i))?;
        }
        let size = out.w.pos();
        FileHeader::finish(&mut out.w, slots, size, out.count)?;
        Ok(out.w.into_inner())
    }

    /// The `pat1` section.
    pub fn tag(&self) -> Option<&AnimTag> {
        self.blocks.iter().find_map(|b| match b {
            AnimBlock::Tag(v) => Some(v),
            AnimBlock::CafeTag(v) => Some(&v.tag),
            _ => None,
        })
    }

    /// The `pai1` section.
    pub fn info(&self) -> Option<&AnimInfo> {
        self.blocks.iter().find_map(|b| match b {
            AnimBlock::Info(v) => Some(v),
            AnimBlock::CafeInfo(v) => Some(&v.info),
            _ => None,
        })
    }

    /// Names of the groups the animation is for, at full length for Wii U files.
    pub fn group_names(&self) -> Vec<String> {
        let full = self.blocks.iter().find_map(|b| match b {
            AnimBlock::CafeTag(v) => Some(v),
            _ => None,
        });
        let groups = self.tag().map(|t| t.groups.as_slice()).unwrap_or_default();
        groups
            .iter()
            .enumerate()
            .map(|(i, g)| match full.and_then(|v| v.name(i)) {
                Some(name) => name.to_str().into_owned(),
                None => g.name.to_str().into_owned(),
            })
            .collect()
    }

    /// Names of the panes and materials that `info` animates, at full length for Wii U files.
    pub fn entry_names(&self) -> Vec<String> {
        let full = self.blocks.iter().find_map(|b| match b {
            AnimBlock::CafeInfo(v) => Some(v),
            _ => None,
        });
        let entries = self
            .info()
            .map(|i| i.entries.as_slice())
            .unwrap_or_default();
        entries
            .iter()
            .enumerate()
            .map(|(i, e)| match full.and_then(|v| v.name(i)) {
                Some(name) => name.to_str().into_owned(),
                None => e.name.to_str().into_owned(),
            })
            .collect()
    }

    /// The `pai1` section for changing.
    pub fn info_mut(&mut self) -> Option<&mut AnimInfo> {
        self.blocks.iter_mut().find_map(|b| match b {
            AnimBlock::Info(v) => Some(v),
            AnimBlock::CafeInfo(v) => Some(&mut v.info),
            _ => None,
        })
    }
}

impl TryFrom<&[u8]> for Animation {
    type Error = Error;

    fn try_from(data: &[u8]) -> Result<Animation> {
        Animation::read(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Endian, FixedName};
    use alloc::vec;

    fn sample(endian: Endian) -> Animation {
        let track = |target, keys| AnimTrack {
            index: 0,
            target,
            reserved: 0,
            reserved2: 0,
            keys,
        };
        let hermite = Keys::Hermite(vec![
            HermiteKey {
                frame: 0.0,
                value: 1.0,
                slope: 0.0,
            },
            HermiteKey {
                frame: 10.0,
                value: -4.5,
                slope: 0.25,
            },
        ]);
        let step = Keys::Step(vec![StepKey {
            frame: 3.0,
            value: -1,
            reserved: 0,
        }]);
        let tag = |magic: &[u8; 4], tracks| AnimTagCurves {
            magic: *magic,
            reserved: [0; 3],
            tracks,
        };
        let pane = AnimEntry {
            name: FixedName::new("P_Coin").unwrap(),
            target: AnimTarget::Pane,
            reserved: [0; 2],
            tags: vec![
                tag(
                    b"CLPA",
                    vec![track(0, hermite.clone()), track(6, hermite.clone())],
                ),
                tag(b"CLVI", vec![track(0, step.clone())]),
                tag(b"CLVC", vec![track(0x10, hermite.clone())]),
            ],
        };
        let material = AnimEntry {
            name: FixedName::new("M_Coin").unwrap(),
            target: AnimTarget::Material,
            reserved: [0; 2],
            tags: vec![
                tag(b"CLMC", vec![track(4, hermite.clone())]),
                tag(b"CLTS", vec![track(1, hermite)]),
                tag(b"CLTP", vec![track(0, Keys::Constant(vec![]))]),
            ],
        };
        Animation {
            header: FileHeader {
                magic: *b"CLAN",
                endian,
                version: 0x0202_0000,
                reserved: 0,
                extra: vec![],
            },
            blocks: vec![
                AnimBlock::Tag(AnimTag {
                    order: 0,
                    name: "Coin_In".into(),
                    groups: vec![AnimGroupRef {
                        name: FixedName::new("G_Coin").unwrap(),
                        reserved: [0; 4],
                    }],
                    start_frame: 0,
                    end_frame: 10,
                    flags: 1,
                    reserved: [0; 3],
                }),
                AnimBlock::Raw(RawSection::new(*b"pah1", vec![1, 2, 3, 4])),
                AnimBlock::Info(AnimInfo {
                    frame_size: 11,
                    looped: 1,
                    reserved: 0,
                    textures: vec!["a.bclim".into(), "bb.bclim".into()],
                    entries: vec![pane, material],
                }),
            ],
        }
    }

    #[test]
    fn round_trip() {
        for endian in [Endian::Little, Endian::Big] {
            let anim = sample(endian);
            let bytes = anim.write().unwrap();
            let back = Animation::read(&bytes).unwrap();
            assert_eq!(back, anim);
            assert_eq!(back.write().unwrap(), bytes);
            assert_eq!(back.tag().unwrap().name, "Coin_In");
            assert_eq!(back.info().unwrap().entries[0].tags.len(), 3);
        }
    }

    #[test]
    fn track_layout() {
        let bytes = sample(Endian::Little).write().unwrap();
        let at = bytes.windows(4).position(|w| w == b"CLVI").unwrap();
        // Tag: magic, count, 3 reserved, one track offset; then the track.
        let track = &bytes[at + 12..];
        assert_eq!(track[2], 1, "step curve");
        assert_eq!(&track[4..6], 1u16.to_le_bytes(), "key count at +4");
        assert_eq!(
            &track[8..12],
            12u32.to_le_bytes(),
            "keys right after the track"
        );
        assert_eq!(&track[12..20], [0, 0, 0x40, 0x40, 0xff, 0xff, 0, 0]);
    }

    #[test]
    fn bad_input_never_panics() {
        let bytes = sample(Endian::Little).write().unwrap();
        for len in 0..bytes.len() {
            assert!(Animation::read(&bytes[..len]).is_err());
        }
        for i in 0x14..bytes.len() {
            for v in [0, 0x7f, 0xff] {
                let mut b = bytes.clone();
                b[i] = v;
                let _ = Animation::read(&b);
            }
        }
    }
}
