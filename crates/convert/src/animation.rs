//! Lossless conversion between [`Animation`] files and TOML.

use lytkit_format::animation::{
    AnimBlock, AnimEntry, AnimGroupRef, AnimInfo, AnimTag, AnimTagCurves, AnimTarget, AnimTrack,
    CafeAnimInfo, CafeAnimTag, HermiteKey, Keys, StepKey,
};
use lytkit_format::{Animation, Endian, FixedName};
use serde::{Deserialize, Serialize};

use crate::common::{
    Float32, HeaderDoc, MagicDoc, NameDoc, RawSectionDoc, cut_name, is_zero_bytes, is_zero_u8,
    is_zero_u16,
};
use crate::{Error, from_toml, to_toml};

/// Converts a binary animation (`CLAN` or Wii U `FLAN`) into lossless TOML text.
pub fn bclan_to_toml(data: &[u8]) -> Result<String, Error> {
    let anim = Animation::read(data)?;
    animation_to_toml(&anim)
}

/// Converts lossless TOML text into a binary animation (`CLAN` or Wii U `FLAN`).
pub fn toml_to_bclan(text: &str) -> Result<Vec<u8>, Error> {
    let anim = animation_from_toml(text)?;
    Ok(anim.write()?)
}

/// Converts an [`Animation`] into lossless TOML text.
pub fn animation_to_toml(anim: &Animation) -> Result<String, Error> {
    let doc = AnimationDoc::from_animation(anim)?;
    to_toml(&doc)
}

/// Parses lossless TOML text into an [`Animation`].
pub fn animation_from_toml(text: &str) -> Result<Animation, Error> {
    let doc: AnimationDoc = from_toml(text)?;
    doc.to_animation()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct AnimationDoc {
    header: HeaderDoc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    block_order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tag: Option<AnimTagDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    info: Option<AnimInfoDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    entries: Vec<AnimEntryDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    raw_sections: Vec<RawSectionDoc>,
}

impl AnimationDoc {
    fn from_animation(anim: &Animation) -> Result<Self, Error> {
        if anim.header.magic == *b"FLAN" && anim.header.endian == Endian::Little {
            return Err(Error::Unsupported("Switch animation".into()));
        }
        let shared = || Error::Unsupported("animation name shared by several full names".into());
        let mut tag = None;
        let mut info = None;
        let mut entries = Vec::new();
        let mut raw_sections = Vec::new();
        let mut order = Vec::new();
        let mut non_canonical = false;

        for block in &anim.blocks {
            match block {
                AnimBlock::Tag(_) | AnimBlock::CafeTag(_) => {
                    if tag.is_some() {
                        non_canonical = true;
                    } else {
                        tag = Some(match block {
                            AnimBlock::CafeTag(v) => {
                                let mut doc = AnimTagDoc::from_tag(&v.tag);
                                for (i, group) in doc.groups.iter_mut().enumerate() {
                                    group.name =
                                        NameDoc::from_fixed(&v.name(i).ok_or_else(shared)?);
                                }
                                doc
                            }
                            AnimBlock::Tag(v) => AnimTagDoc::from_tag(v),
                            _ => continue,
                        });
                    }
                    order.push("tag".to_owned());
                }
                AnimBlock::Info(v) | AnimBlock::CafeInfo(CafeAnimInfo { info: v, .. }) => {
                    if info.is_some() {
                        non_canonical = true;
                    } else {
                        info = Some(AnimInfoDoc {
                            frame_size: v.frame_size,
                            looped: v.looped,
                            reserved: v.reserved,
                            textures: v.textures.clone(),
                        });
                    }
                    entries = v
                        .entries
                        .iter()
                        .map(AnimEntryDoc::from_entry)
                        .collect::<Vec<_>>();
                    if let AnimBlock::CafeInfo(full) = block {
                        for (i, entry) in entries.iter_mut().enumerate() {
                            entry.name = NameDoc::from_fixed(&full.name(i).ok_or_else(shared)?);
                        }
                    }
                    order.push("info".to_owned());
                }
                AnimBlock::Raw(v) => {
                    raw_sections.push(RawSectionDoc::from_raw(v));
                    order.push("raw".to_owned());
                }
                _ => return Err(Error::Unsupported("animation section".into())),
            }
        }

        if !non_canonical && !is_canonical_order(&order) {
            non_canonical = true;
        }

        Ok(AnimationDoc {
            header: HeaderDoc::from_header(&anim.header),
            block_order: non_canonical.then_some(order),
            tag,
            info,
            entries,
            raw_sections,
        })
    }

    fn to_animation(&self) -> Result<Animation, Error> {
        let header = self.header.to_header()?;
        let cafe = self.header.is_cafe();
        let mut tag = match &self.tag {
            Some(t) if cafe => Some(AnimBlock::CafeTag(t.to_cafe()?)),
            Some(t) => Some(AnimBlock::Tag(t.to_tag(|g| g.name.to_fixed())?)),
            None => None,
        };
        let mut info = match &self.info {
            Some(i) => {
                let mut names = Vec::new();
                let mut entries = Vec::with_capacity(self.entries.len());
                for e in &self.entries {
                    let name = if cafe {
                        let full = e.name.to_fixed()?;
                        names.push(full);
                        cut_name(&full)
                    } else {
                        e.name.to_fixed()?
                    };
                    entries.push(e.to_entry(name)?);
                }
                let info = AnimInfo {
                    frame_size: i.frame_size,
                    looped: i.looped,
                    reserved: i.reserved,
                    textures: i.textures.clone(),
                    entries,
                };
                Some(if cafe {
                    AnimBlock::CafeInfo(CafeAnimInfo { info, names })
                } else {
                    AnimBlock::Info(info)
                })
            }
            None => None,
        };
        let mut raw_sections = self.raw_sections.iter().map(RawSectionDoc::to_raw);

        let mut blocks = Vec::new();
        match &self.block_order {
            Some(order) => {
                for item in order {
                    match item.as_str() {
                        "tag" => {
                            let v = tag
                                .take()
                                .ok_or_else(|| Error::InvalidToml("missing tag block".into()))?;
                            blocks.push(v);
                        }
                        "info" => {
                            let v = info
                                .take()
                                .ok_or_else(|| Error::InvalidToml("missing info block".into()))?;
                            blocks.push(v);
                        }
                        "raw" => {
                            let v = raw_sections.next().ok_or_else(|| {
                                Error::InvalidToml("missing raw_sections entry".into())
                            })??;
                            blocks.push(AnimBlock::Raw(v));
                        }
                        other => {
                            return Err(Error::InvalidToml(format!("unknown block '{other}'")));
                        }
                    }
                }
            }
            None => {
                if let Some(v) = tag.take() {
                    blocks.push(v);
                }
                for r in raw_sections {
                    blocks.push(AnimBlock::Raw(r?));
                }
                if let Some(v) = info.take() {
                    blocks.push(v);
                }
            }
        }

        Ok(Animation { header, blocks })
    }
}

/// True when `tag` comes first (optional), then any `raw`, then `info` (optional).
fn is_canonical_order(order: &[String]) -> bool {
    let mut stage = 0u8;
    for item in order {
        match item.as_str() {
            "tag" if stage == 0 => stage = 1,
            "raw" if stage <= 2 => stage = 2,
            "info" if stage <= 2 => stage = 3,
            _ => return false,
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AnimTagDoc {
    order: u16,
    name: String,
    start_frame: i16,
    end_frame: i16,
    flags: u8,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 3],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<AnimGroupRefDoc>,
}

impl AnimTagDoc {
    fn from_tag(t: &AnimTag) -> Self {
        AnimTagDoc {
            order: t.order,
            name: t.name.clone(),
            start_frame: t.start_frame,
            end_frame: t.end_frame,
            flags: t.flags,
            reserved: t.reserved,
            groups: t
                .groups
                .iter()
                .map(|g| AnimGroupRefDoc {
                    name: NameDoc::from_fixed(&g.name),
                    reserved: g.reserved,
                })
                .collect(),
        }
    }

    fn to_cafe(&self) -> Result<CafeAnimTag, Error> {
        let mut names = Vec::with_capacity(self.groups.len());
        let tag = self.to_tag(|g| {
            let full = g.name.to_fixed()?;
            names.push(full);
            Ok(cut_name(&full))
        })?;
        Ok(CafeAnimTag { tag, names })
    }

    fn to_tag(
        &self,
        mut name: impl FnMut(&AnimGroupRefDoc) -> Result<FixedName<0x10>, Error>,
    ) -> Result<AnimTag, Error> {
        let mut groups = Vec::with_capacity(self.groups.len());
        for g in &self.groups {
            groups.push(AnimGroupRef {
                name: name(g)?,
                reserved: g.reserved,
            });
        }
        Ok(AnimTag {
            order: self.order,
            name: self.name.clone(),
            groups,
            start_frame: self.start_frame,
            end_frame: self.end_frame,
            flags: self.flags,
            reserved: self.reserved,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AnimGroupRefDoc {
    name: NameDoc,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AnimInfoDoc {
    frame_size: u16,
    looped: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    reserved: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    textures: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum AnimTargetDoc {
    Named(AnimTargetNamed),
    Other(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AnimTargetNamed {
    Pane,
    Material,
}

impl From<AnimTarget> for AnimTargetDoc {
    fn from(t: AnimTarget) -> Self {
        match t {
            AnimTarget::Pane => AnimTargetDoc::Named(AnimTargetNamed::Pane),
            AnimTarget::Material => AnimTargetDoc::Named(AnimTargetNamed::Material),
            AnimTarget::Other(v) => AnimTargetDoc::Other(v),
        }
    }
}

impl From<AnimTargetDoc> for AnimTarget {
    fn from(t: AnimTargetDoc) -> Self {
        match t {
            AnimTargetDoc::Named(AnimTargetNamed::Pane) => AnimTarget::Pane,
            AnimTargetDoc::Named(AnimTargetNamed::Material) => AnimTarget::Material,
            AnimTargetDoc::Other(v) => AnimTarget::Other(v),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct AnimEntryDoc {
    name: NameDoc,
    target: AnimTargetDoc,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<AnimTagCurvesDoc>,
}

impl AnimEntryDoc {
    fn from_entry(e: &AnimEntry) -> Self {
        AnimEntryDoc {
            name: NameDoc::from_fixed(&e.name),
            target: e.target.into(),
            reserved: e.reserved,
            tags: e.tags.iter().map(AnimTagCurvesDoc::from_tag).collect(),
        }
    }

    fn to_entry(&self, name: FixedName<0x14>) -> Result<AnimEntry, Error> {
        let mut tags = Vec::with_capacity(self.tags.len());
        for t in &self.tags {
            tags.push(t.to_tag()?);
        }
        Ok(AnimEntry {
            name,
            target: self.target.clone().into(),
            reserved: self.reserved,
            tags,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct AnimTagCurvesDoc {
    magic: MagicDoc,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 3],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tracks: Vec<AnimTrackDoc>,
}

impl AnimTagCurvesDoc {
    fn from_tag(t: &AnimTagCurves) -> Self {
        AnimTagCurvesDoc {
            magic: MagicDoc::from_bytes(t.magic),
            reserved: t.reserved,
            tracks: t
                .tracks
                .iter()
                .map(|tr| AnimTrackDoc::from_track(t.magic, tr))
                .collect(),
        }
    }

    fn to_tag(&self) -> Result<AnimTagCurves, Error> {
        let magic = self.magic.to_bytes()?;
        let mut tracks = Vec::with_capacity(self.tracks.len());
        for tr in &self.tracks {
            tracks.push(tr.to_track(magic)?);
        }
        Ok(AnimTagCurves {
            magic,
            reserved: self.reserved,
            tracks,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum TrackTargetDoc {
    Name(String),
    Index(u8),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct AnimTrackDoc {
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    index: u8,
    target: TrackTargetDoc,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    reserved: u8,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    reserved2: u16,
    #[serde(flatten)]
    keys: KeysDoc,
}

impl AnimTrackDoc {
    fn from_track(tag: [u8; 4], t: &AnimTrack) -> Self {
        let target = match target_name(tag, t.target) {
            Some(name) => TrackTargetDoc::Name(name.to_owned()),
            None => TrackTargetDoc::Index(t.target),
        };
        let keys = match &t.keys {
            Keys::Constant(list) => KeysDoc::Constant {
                keys: list.iter().copied().map(StepKeyDoc::from_key).collect(),
            },
            Keys::Step(list) => KeysDoc::Step {
                keys: list.iter().copied().map(StepKeyDoc::from_key).collect(),
            },
            Keys::Hermite(list) => KeysDoc::Hermite {
                keys: list.iter().copied().map(HermiteKeyDoc::from_key).collect(),
            },
        };
        AnimTrackDoc {
            index: t.index,
            target,
            reserved: t.reserved,
            reserved2: t.reserved2,
            keys,
        }
    }

    fn to_track(&self, tag: [u8; 4]) -> Result<AnimTrack, Error> {
        let target = match &self.target {
            TrackTargetDoc::Index(v) => *v,
            TrackTargetDoc::Name(name) => target_index(tag, name)?,
        };
        let keys = match &self.keys {
            KeysDoc::Constant { keys } => {
                Keys::Constant(keys.iter().copied().map(StepKeyDoc::to_key).collect())
            }
            KeysDoc::Step { keys } => {
                Keys::Step(keys.iter().copied().map(StepKeyDoc::to_key).collect())
            }
            KeysDoc::Hermite { keys } => {
                Keys::Hermite(keys.iter().copied().map(HermiteKeyDoc::to_key).collect())
            }
        };
        Ok(AnimTrack {
            index: self.index,
            target,
            reserved: self.reserved,
            reserved2: self.reserved2,
            keys,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "curve", rename_all = "lowercase")]
enum KeysDoc {
    Constant {
        #[serde(default)]
        keys: Vec<StepKeyDoc>,
    },
    Step {
        #[serde(default)]
        keys: Vec<StepKeyDoc>,
    },
    Hermite {
        #[serde(default)]
        keys: Vec<HermiteKeyDoc>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct StepKeyDoc {
    frame: Float32,
    value: i16,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    reserved: u16,
}

impl StepKeyDoc {
    fn from_key(k: StepKey) -> Self {
        StepKeyDoc {
            frame: Float32(k.frame),
            value: k.value,
            reserved: k.reserved,
        }
    }

    fn to_key(self) -> StepKey {
        StepKey {
            frame: self.frame.0,
            value: self.value,
            reserved: self.reserved,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct HermiteKeyDoc {
    frame: Float32,
    value: Float32,
    slope: Float32,
}

impl HermiteKeyDoc {
    fn from_key(k: HermiteKey) -> Self {
        HermiteKeyDoc {
            frame: Float32(k.frame),
            value: Float32(k.value),
            slope: Float32(k.slope),
        }
    }

    fn to_key(self) -> HermiteKey {
        HermiteKey {
            frame: self.frame.0,
            value: self.value.0,
            slope: self.slope.0,
        }
    }
}

const CLPA_TARGETS: &[&str] = &[
    "translate_x",
    "translate_y",
    "translate_z",
    "rotate_x",
    "rotate_y",
    "rotate_z",
    "scale_x",
    "scale_y",
    "size_x",
    "size_y",
];

const CLVI_TARGETS: &[&str] = &["visible"];

const CLVC_TARGETS: &[&str] = &[
    "top_left_r",
    "top_left_g",
    "top_left_b",
    "top_left_a",
    "top_right_r",
    "top_right_g",
    "top_right_b",
    "top_right_a",
    "bottom_left_r",
    "bottom_left_g",
    "bottom_left_b",
    "bottom_left_a",
    "bottom_right_r",
    "bottom_right_g",
    "bottom_right_b",
    "bottom_right_a",
    "alpha",
];

const CLMC_TARGETS: &[&str] = &[
    "black_r", "black_g", "black_b", "black_a", "white_r", "white_g", "white_b", "white_a",
    "tev0_r", "tev0_g", "tev0_b", "tev0_a", "tev1_r", "tev1_g", "tev1_b", "tev1_a", "tev2_r",
    "tev2_g", "tev2_b", "tev2_a", "tev3_r", "tev3_g", "tev3_b", "tev3_a", "tev4_r", "tev4_g",
    "tev4_b", "tev4_a",
];

const CLTP_TARGETS: &[&str] = &["texture"];

const CLTS_TARGETS: &[&str] = &["translate_x", "translate_y", "rotate", "scale_x", "scale_y"];

fn target_table(tag: [u8; 4]) -> Option<&'static [&'static str]> {
    match &tag {
        b"CLPA" | b"FLPA" => Some(CLPA_TARGETS),
        b"CLVI" | b"FLVI" => Some(CLVI_TARGETS),
        b"CLVC" | b"FLVC" => Some(CLVC_TARGETS),
        b"CLMC" => Some(CLMC_TARGETS),
        // Wii U materials have no TEV constants.
        b"FLMC" => Some(&CLMC_TARGETS[..8]),
        b"CLTP" | b"FLTP" => Some(CLTP_TARGETS),
        b"CLTS" | b"FLTS" => Some(CLTS_TARGETS),
        _ => None,
    }
}

fn target_name(tag: [u8; 4], target: u8) -> Option<&'static str> {
    target_table(tag)?.get(usize::from(target)).copied()
}

fn target_index(tag: [u8; 4], name: &str) -> Result<u8, Error> {
    if let Some(table) = target_table(tag)
        && let Some(idx) = table.iter().position(|&t| t == name)
    {
        return Ok(idx as u8);
    }
    let tag_text = String::from_utf8_lossy(&tag);
    Err(Error::InvalidToml(format!(
        "unknown target '{name}' for tag '{tag_text}'"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_format::{FileHeader, RawSection};
    use lytkit_testkit::fixtures;

    fn sample() -> Animation {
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
        Animation {
            header: FileHeader {
                magic: *b"CLAN",
                endian: Endian::Little,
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
                    textures: vec!["a.bclim".into()],
                    entries: vec![
                        AnimEntry {
                            name: FixedName::new("P_Coin").unwrap(),
                            target: AnimTarget::Pane,
                            reserved: [0; 2],
                            tags: vec![
                                AnimTagCurves {
                                    magic: *b"CLPA",
                                    reserved: [0; 3],
                                    tracks: vec![
                                        track(0, hermite.clone()),
                                        track(6, hermite.clone()),
                                    ],
                                },
                                AnimTagCurves {
                                    magic: *b"CLVI",
                                    reserved: [0; 3],
                                    tracks: vec![track(0, step)],
                                },
                                AnimTagCurves {
                                    magic: *b"CLVC",
                                    reserved: [0; 3],
                                    tracks: vec![track(16, hermite.clone())],
                                },
                            ],
                        },
                        AnimEntry {
                            name: FixedName::new("M_Coin").unwrap(),
                            target: AnimTarget::Material,
                            reserved: [0; 2],
                            tags: vec![
                                AnimTagCurves {
                                    magic: *b"CLMC",
                                    reserved: [0; 3],
                                    tracks: vec![track(4, hermite)],
                                },
                                AnimTagCurves {
                                    magic: *b"CLTP",
                                    reserved: [0; 3],
                                    tracks: vec![track(0, Keys::Constant(vec![]))],
                                },
                            ],
                        },
                    ],
                }),
            ],
        }
    }

    #[test]
    fn sample_animation_round_trip() {
        let anim = sample();
        let bytes = anim.write().unwrap();
        let text = bclan_to_toml(&bytes).unwrap();
        assert!(text.contains("target = \"translate_x\""));
        assert!(text.contains("target = \"white_r\""));
        assert!(text.contains("target = \"visible\""));
        assert!(text.contains("target = \"alpha\""));
        assert!(text.contains("target = \"texture\""));
        let back = toml_to_bclan(&text).unwrap();
        assert_eq!(back, bytes);
    }

    #[test]
    fn cafe_animation_round_trip() {
        let anim = fixtures::cafe_animation();
        let bytes = anim.write().unwrap();
        let text = bclan_to_toml(&bytes).unwrap();
        assert!(text.contains(fixtures::CAFE_GROUP));
        assert!(text.contains(fixtures::CAFE_PANE));
        assert!(text.contains("target = \"translate_x\""));
        assert_eq!(animation_from_toml(&text).unwrap(), anim);
        assert_eq!(toml_to_bclan(&text).unwrap(), bytes);
    }

    #[test]
    fn unknown_target_round_trips() {
        let mut anim = sample();
        let info = anim.info_mut().unwrap();
        info.entries[0].tags.push(AnimTagCurves {
            magic: *b"CLXX",
            reserved: [1, 2, 3],
            tracks: vec![AnimTrack {
                index: 2,
                target: 42,
                reserved: 7,
                reserved2: 9,
                keys: Keys::Step(vec![StepKey {
                    frame: 1.5,
                    value: 5,
                    reserved: 3,
                }]),
            }],
        });
        let bytes = anim.write().unwrap();
        let text = animation_to_toml(&anim).unwrap();
        assert!(text.contains("target = 42"));
        let back = animation_from_toml(&text).unwrap();
        assert_eq!(back.write().unwrap(), bytes);
    }
}
