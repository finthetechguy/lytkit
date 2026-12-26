//! Writing curve values into pane and material state.
//!
//! | Tag | Drives | Targets |
//! |---|---|---|
//! | `CLPA` | pane | 0–2 translate, 3–5 rotate, 6–7 scale, 8–9 size |
//! | `CLVI` | pane | 0 visibility |
//! | `CLVC` | pane | 0–15 corner × RGBA (top left, top right, bottom left, bottom right), 16 alpha |
//! | `CLMC` | material | 0–3 black, 4–7 white, 8–27 TEV constants 0–4, each RGBA |
//! | `CLTP` | material | 0 texture, picked from the animation's texture list; the track index is the map |
//! | `CLTS` | material | 0–1 translate, 2 rotate, 3–4 scale; the track index is the map |

use lytkit_format::Rgba;
use lytkit_format::animation::{AnimEntry, AnimTrack};

use crate::animation::curve::evaluate;
use crate::layout::Pane;
use crate::material::Material;

/// Pane position, rotation, scale and size.
pub const PANE_SRT: [u8; 4] = *b"CLPA";
/// Pane visibility.
pub const VISIBILITY: [u8; 4] = *b"CLVI";
/// Corner colours and pane alpha.
pub const VERTEX_COLOR: [u8; 4] = *b"CLVC";
/// Material colours.
pub const MATERIAL_COLOR: [u8; 4] = *b"CLMC";
/// Texture pattern.
pub const TEXTURE_PATTERN: [u8; 4] = *b"CLTP";
/// Texture transform.
pub const TEXTURE_SRT: [u8; 4] = *b"CLTS";

/// The `CLVC` target for pane alpha.
pub const PANE_ALPHA: u8 = 0x10;

/// A pane colour channel: rounds, then keeps the low byte of the result as an unsigned integer.
pub fn pane_color_byte(v: f32) -> u8 {
    let r = v + 0.5;
    if r.is_nan() || r <= 0.0 {
        0
    } else if r >= 4_294_967_296.0 {
        0xff
    } else {
        r as u32 as u8
    }
}

/// A material colour channel: rounds and clamps to 0–255.
pub fn material_color_byte(v: f32) -> u8 {
    (v + 0.5).clamp(0.0, 255.0) as u8
}

// Cafe uses the FL prefix for the same track targets.
fn track_kind(mut magic: [u8; 4]) -> [u8; 4] {
    if magic.starts_with(b"FL") {
        magic[0] = b'C';
    }
    magic
}

/// Writes an entry's values at `frame` into a pane.
pub fn apply_pane(pane: &mut Pane, entry: &AnimEntry, frame: f32) {
    for tag in &entry.tags {
        for track in &tag.tracks {
            apply_pane_track(pane, track_kind(tag.magic), track, frame);
        }
    }
}

fn apply_pane_track(pane: &mut Pane, tag: [u8; 4], track: &AnimTrack, frame: f32) {
    let t = track.target;
    match tag {
        PANE_SRT if t <= 9 => {
            let v = evaluate(&track.keys, frame);
            let field = match t {
                0 => &mut pane.translate.x,
                1 => &mut pane.translate.y,
                2 => &mut pane.translate.z,
                3 => &mut pane.rotate.x,
                4 => &mut pane.rotate.y,
                5 => &mut pane.rotate.z,
                6 => &mut pane.scale.x,
                7 => &mut pane.scale.y,
                8 => &mut pane.size.x,
                _ => &mut pane.size.y,
            };
            *field = v;
        }
        VISIBILITY if t == 0 => pane.visible = evaluate(&track.keys, frame) != 0.0,
        VERTEX_COLOR if t == PANE_ALPHA => {
            pane.alpha = pane_color_byte(evaluate(&track.keys, frame));
        }
        VERTEX_COLOR if t < 16 => {
            let corner = usize::from(t / 4);
            let mut color = pane.vertex_color(corner);
            set_channel(
                &mut color,
                t % 4,
                pane_color_byte(evaluate(&track.keys, frame)),
            );
            pane.set_vertex_color(corner, color);
        }
        _ => {}
    }
}

/// Writes an entry's values at `frame` into a material.
///
/// `textures` maps each name in the animation's texture list to an index in the layout's texture list,
/// or `None` where the texture is missing.
pub fn apply_material(
    material: &mut Material,
    entry: &AnimEntry,
    frame: f32,
    textures: &[Option<usize>],
) {
    for tag in &entry.tags {
        for track in &tag.tracks {
            apply_material_track(material, track_kind(tag.magic), track, frame, textures);
        }
    }
}

fn apply_material_track(
    material: &mut Material,
    tag: [u8; 4],
    track: &AnimTrack,
    frame: f32,
    textures: &[Option<usize>],
) {
    let t = track.target;
    let map = usize::from(track.index);
    match tag {
        MATERIAL_COLOR if t < 28 => {
            let value = material_color_byte(evaluate(&track.keys, frame));
            let color = match t / 4 {
                0 => &mut material.black,
                1 => &mut material.white,
                k => &mut material.tev_constants[usize::from(k - 2)],
            };
            set_channel(color, t % 4, value);
        }
        TEXTURE_PATTERN if map < material.map_count() => {
            let pattern = evaluate(&track.keys, frame) as usize;
            if let Some(Some(texture)) = textures.get(pattern) {
                material.textures[map] = Some(*texture);
            }
        }
        TEXTURE_SRT if map < material.srt_count() && t <= 4 => {
            let v = evaluate(&track.keys, frame);
            let srt = &mut material.tex_srts[map];
            let field = match t {
                0 => &mut srt.translate.x,
                1 => &mut srt.translate.y,
                2 => &mut srt.rotate,
                3 => &mut srt.scale.x,
                _ => &mut srt.scale.y,
            };
            *field = v;
        }
        _ => {}
    }
}

fn set_channel(color: &mut Rgba, channel: u8, v: u8) {
    match channel {
        0 => color.r = v,
        1 => color.g = v,
        2 => color.b = v,
        _ => color.a = v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Layout;
    use alloc::sync::Arc;
    use alloc::vec;
    use alloc::vec::Vec;
    use lytkit_format::animation::{AnimTagCurves, AnimTarget, HermiteKey, Keys, StepKey};
    use lytkit_format::{FixedName, Vec2};
    use lytkit_testkit::fixtures;

    fn flat(v: f32) -> Keys {
        Keys::Hermite(vec![HermiteKey {
            frame: 0.0,
            value: v,
            slope: 0.0,
        }])
    }

    /// A tag magic and its tracks as (index, target, keys).
    type Tag = ([u8; 4], Vec<(u8, u8, Keys)>);

    fn entry(name: &str, target: AnimTarget, tags: Vec<Tag>) -> AnimEntry {
        AnimEntry {
            name: FixedName::new(name).unwrap(),
            target,
            reserved: [0; 2],
            tags: tags
                .into_iter()
                .map(|(magic, tracks)| AnimTagCurves {
                    magic,
                    reserved: [0; 3],
                    tracks: tracks
                        .into_iter()
                        .map(|(index, target, keys)| AnimTrack {
                            index,
                            target,
                            reserved: 0,
                            reserved2: 0,
                            keys,
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    fn layout() -> Layout {
        Layout::new(Arc::new(fixtures::layout()), "layout")
    }

    #[test]
    fn rounding() {
        assert_eq!(pane_color_byte(127.4), 127);
        assert_eq!(pane_color_byte(127.5), 128);
        assert_eq!(pane_color_byte(-3.0), 0);
        assert_eq!(pane_color_byte(f32::NAN), 0);
        // No clamp: the low byte of the rounded value is kept.
        assert_eq!(pane_color_byte(256.0), 0);
        assert_eq!(pane_color_byte(300.2), 44);
        assert_eq!(pane_color_byte(1e10), 0xff);
        assert_eq!(material_color_byte(254.6), 255);
        assert_eq!(material_color_byte(300.0), 255);
        assert_eq!(material_color_byte(-1.0), 0);
        assert_eq!(material_color_byte(9.49), 9);
    }

    #[test]
    fn cafe_translation() {
        let mut lyt = layout();
        let e = entry(
            "P_Picture",
            AnimTarget::Pane,
            vec![(*b"FLPA", vec![(0, 0, flat(42.0))])],
        );
        let pane = &mut lyt.panes_mut()[1];
        apply_pane(pane, &e, 0.0);
        assert_eq!(pane.translate.x, 42.0);
    }

    #[test]
    fn pane_targets() {
        let mut lyt = layout();
        let e = entry(
            "P_Picture",
            AnimTarget::Pane,
            vec![
                (
                    PANE_SRT,
                    vec![
                        (0, 0, flat(1.0)),
                        (0, 5, flat(45.0)),
                        (0, 7, flat(2.0)),
                        (0, 8, flat(9.0)),
                        (0, 10, flat(5.0)),
                    ],
                ),
                (
                    VISIBILITY,
                    vec![(
                        0,
                        0,
                        Keys::Step(vec![StepKey {
                            frame: 0.0,
                            value: 0,
                            reserved: 0,
                        }]),
                    )],
                ),
                (
                    VERTEX_COLOR,
                    vec![(0, PANE_ALPHA, flat(99.6)), (0, 6, flat(7.0))],
                ),
            ],
        );
        let pane = lyt.find_pane_mut("P_Picture").unwrap();
        let before = pane.clone();
        apply_pane(pane, &e, 0.0);
        assert_eq!(pane.translate.x, 1.0);
        assert_eq!(pane.translate.y, before.translate.y);
        assert_eq!(pane.rotate.z, 45.0);
        assert_eq!(pane.scale, Vec2::new(before.scale.x, 2.0));
        assert_eq!(pane.size.x, 9.0);
        assert!(!pane.visible);
        assert_eq!(pane.alpha, 100);
        assert_eq!(pane.vertex_color(1).b, 7);
        assert_eq!(pane.vertex_color(1).r, before.vertex_color(1).r);
    }

    #[test]
    fn text_corners_drive_text_colors() {
        let mut lyt = layout();
        let e = entry(
            "T_Text",
            AnimTarget::Pane,
            vec![(VERTEX_COLOR, vec![(0, 12, flat(10.0))])],
        );
        let pane = lyt.find_pane_mut("T_Text").unwrap();
        apply_pane(pane, &e, 0.0);
        assert_eq!(pane.vertex_color(2).r, 10);
        assert_eq!(pane.vertex_color(3).r, 10);
        assert_eq!(pane.vertex_color(0).r, 255);
    }

    #[test]
    fn material_targets() {
        let mut lyt = layout();
        let extra = lyt.add_texture("extra.bclim");
        let mat = &mut lyt.materials_mut()[1];
        let maps = mat.map_count();
        assert!(maps > 0 && mat.srt_count() > 0);
        let e = entry(
            "any",
            AnimTarget::Material,
            vec![
                (
                    MATERIAL_COLOR,
                    vec![
                        (0, 0, flat(12.4)),
                        (0, 7, flat(300.0)),
                        (0, 27, flat(5.0)),
                        (0, 28, flat(1.0)),
                    ],
                ),
                (
                    TEXTURE_PATTERN,
                    vec![
                        (
                            0,
                            0,
                            Keys::Step(vec![StepKey {
                                frame: 0.0,
                                value: 1,
                                reserved: 0,
                            }]),
                        ),
                        (3, 0, flat(0.0)),
                    ],
                ),
                (
                    TEXTURE_SRT,
                    vec![(0, 2, flat(30.0)), (0, 4, flat(0.5)), (9, 0, flat(1.0))],
                ),
            ],
        );
        apply_material(mat, &e, 0.0, &[None, Some(extra)]);
        assert_eq!(mat.black.r, 12);
        assert_eq!(mat.white.a, 255);
        assert_eq!(mat.tev_constants[4].a, 5);
        assert_eq!(mat.textures[0], Some(extra));
        assert_eq!(mat.tex_srts[0].rotate, 30.0);
        assert_eq!(mat.tex_srts[0].scale.y, 0.5);
        // A pattern with no texture leaves the map alone.
        let before = mat.textures[0];
        apply_material(mat, &e, 0.0, &[None, None]);
        assert_eq!(mat.textures[0], before);
    }
}
