//! Small synthetic files made with lytkit's own writers, for tests, fuzz seeds and the CLI.

use lytkit_archive::{Compression, Darc, lz11};
use lytkit_format::animation::{
    AnimBlock, AnimEntry, AnimGroupRef, AnimInfo, AnimTag, AnimTagCurves, AnimTarget, AnimTrack,
    HermiteKey, Keys, StepKey,
};
use lytkit_format::font::{
    CharMap, CharWidth, FontBlock, FontInfo, GlyphSheets, Mapping, NO_GLYPH, WidthBlock,
};
use lytkit_format::layout::{
    AlphaCompare, BlendMode, Block, Filter, Group, GroupNode, LayoutInfo, Material, Materials,
    NameList, Pane, PaneKind, PaneNode, Picture, TevCombiner, TevStage, TexCoordGen, TexMap,
    TexSrt, TextBox, UserData, UserDataEntry, UserDataValue, Window, WindowContent, WindowFrame,
    Wrap,
};
use lytkit_format::{
    Animation, Endian, FileHeader, FixedName, Font, Layout, RawSection, Rgba, TexCoords, Texture,
    TextureFormat, Vec2, Vec3,
};

/// Folder the fixtures are written to, from the workspace root.
pub const DIR: &str = "tests/fixtures/synthetic";

/// Every fixture as `(file name, bytes)`, in a fixed order.
pub fn all() -> Vec<(String, Vec<u8>)> {
    let layout = layout().write().expect("layout fixture writes");
    let animation = animation().write().expect("animation fixture writes");
    let font = font().write().expect("font fixture writes");
    let mut out = vec![
        ("layout.bclyt".to_string(), layout),
        ("animation.bclan".to_string(), animation),
        ("font.bcfnt".to_string(), font),
    ];
    for (i, format) in (0..14).map(TextureFormat::from_u32).enumerate() {
        let tex = texture(format, 16 + i as u16, 8);
        out.push((
            format!("texture_{i:02}.bclim"),
            tex.write().expect("texture fixture writes"),
        ));
    }
    let darc = archive(&out);
    out.push((
        "archive.arc".to_string(),
        darc.write().expect("archive fixture writes"),
    ));
    out.push((
        "archive_LZ.bin".to_string(),
        darc.write_container(Compression::Lz11)
            .expect("archive fixture writes"),
    ));
    let text = b"lytkit synthetic data ".repeat(40);
    out.push((
        "data_LZ.bin".to_string(),
        lz11::encode(&text).expect("data fixture encodes"),
    ));
    out
}

fn header(magic: &[u8; 4], version: u32) -> FileHeader {
    FileHeader {
        magic: *magic,
        endian: Endian::Little,
        version,
        reserved: 0,
        extra: Vec::new(),
    }
}

fn name<const N: usize>(s: &str) -> FixedName<N> {
    FixedName::new(s).expect("fixture names fit")
}

fn colors(base: u8) -> [Rgba; 4] {
    [0, 1, 2, 3].map(|i| Rgba::new(base, base.wrapping_add(i * 40), 255 - base, 255))
}

fn quad() -> TexCoords {
    TexCoords {
        top_left: Vec2::new(0.0, 0.0),
        top_right: Vec2::new(1.0, 0.0),
        bottom_left: Vec2::new(0.0, 1.0),
        bottom_right: Vec2::new(1.0, 1.0),
    }
}

fn pane(n: &str, kind: PaneKind, x: f32, size: (f32, f32)) -> Pane {
    Pane {
        cafe_data: [0; 8],
        flags: 1,
        origin: 4,
        alpha: 255,
        mag_flags: 0,
        name: name(n),
        translate: Vec3::new(x, 10.0, 0.0),
        rotate: Vec3::new(0.0, 0.0, 15.0),
        scale: Vec2::new(1.0, 1.0),
        size: Vec2::new(size.0, size.1),
        kind,
    }
}

fn combiner(source: u8) -> TevCombiner {
    TevCombiner {
        sources: [source, 0, 0],
        operands: [0, 0, 0],
        mode: 1,
        scale: 0,
        save_to_buffer: false,
        high_bit: false,
    }
}

fn material(n: &str, maps: usize, stages: usize, extras: bool) -> Material {
    let map = |texture| TexMap {
        texture,
        wrap_s: Wrap::Repeat,
        wrap_t: Wrap::Clamp,
        min_filter: Filter::Linear,
        mag_filter: Filter::Linear,
        high_bits: [0; 2],
    };
    Material {
        name: name(n),
        black: Rgba::new(0, 0, 0, 0),
        white: Rgba::new(255, 200, 100, 255),
        tev_constants: [Rgba::WHITE; 5],
        tex_maps: (0..maps as u16).map(|t| map(t % 2)).collect(),
        tex_srts: (0..maps)
            .map(|i| TexSrt {
                translate: Vec2::new(i as f32 * 0.5, 0.0),
                rotate: 0.0,
                scale: Vec2::new(1.0, 1.0),
            })
            .collect(),
        tex_coord_gens: (0..maps as u8)
            .map(|i| TexCoordGen {
                kind: 0,
                source: i,
                reserved: [0; 2],
            })
            .collect(),
        tev_stages: (0..stages as u8)
            .map(|i| TevStage {
                color: combiner(3 + i),
                alpha: combiner(3),
                konst_color: 0,
                konst_alpha: 0,
                konst_high: 0,
            })
            .collect(),
        alpha_compare: extras.then_some(AlphaCompare {
            function: 6,
            reserved: [0; 3],
            reference: 0.5,
        }),
        blend: extras.then_some(BlendMode::DEFAULT),
        blend_alpha: extras.then_some(BlendMode::DEFAULT),
        texture_only: false,
        cafe: None,
        high_flags: 0,
    }
}

/// A layout with one pane of every kind, materials, groups and user data.
pub fn layout() -> Layout {
    let picture = PaneKind::Picture(Picture {
        vertex_colors: colors(10),
        material: 1,
        reserved: 0,
        tex_coords: vec![quad()],
        extra: Vec::new(),
    });
    let mut text = TextBox {
        cafe: None,
        buffer_size: 0,
        material: 2,
        font: 0,
        position: 4,
        alignment: 0,
        flags: 0,
        reserved: 0,
        top_color: Rgba::WHITE,
        bottom_color: Rgba::new(200, 200, 255, 255),
        font_size: Vec2::new(16.0, 16.0),
        char_space: 1.0,
        line_space: 2.0,
        text: Vec::new(),
    };
    text.set_text("Hello, lytkit!").expect("short text");
    let window = PaneKind::Window(Window {
        inflation: [2.0, 2.0, 2.0, 2.0],
        flags: 0,
        reserved: [0; 2],
        content: WindowContent {
            vertex_colors: colors(90),
            material: 3,
            reserved: 0,
            tex_coords: vec![quad()],
        },
        frames: (0..4)
            .map(|i| WindowFrame {
                material: 3,
                flip: i,
                reserved: 0,
            })
            .collect(),
    });

    let mut root = PaneNode::new(pane(
        "RootPane",
        PaneKind::Null { extra: Vec::new() },
        0.0,
        (400.0, 240.0),
    ));
    let mut pic = PaneNode::new(pane("P_Picture", picture, -100.0, (64.0, 64.0)));
    pic.children.push(PaneNode::new(pane(
        "B_Hit",
        PaneKind::Bounding { extra: Vec::new() },
        0.0,
        (32.0, 32.0),
    )));
    let mut txt = PaneNode::new(pane("T_Text", PaneKind::Text(text), 0.0, (160.0, 24.0)));
    txt.user_data = Some(UserData {
        entries: vec![
            UserDataEntry {
                name: "label".into(),
                value: UserDataValue::String("greeting".into()),
                reserved: 0,
            },
            UserDataEntry {
                name: "ints".into(),
                value: UserDataValue::Ints(vec![1, -2, 3]),
                reserved: 0,
            },
            UserDataEntry {
                name: "floats".into(),
                value: UserDataValue::Floats(vec![0.5, 2.0]),
                reserved: 0,
            },
        ],
        reserved: 0,
    });
    let win = PaneNode::new(pane("W_Window", window, 100.0, (96.0, 48.0)));
    let part = PaneNode::new(pane(
        "N_Part",
        PaneKind::Part {
            body: vec![1, 0, 0, 0, b'p', b'a', b'r', b't', 0, 0, 0, 0],
        },
        0.0,
        (10.0, 10.0),
    ));
    root.children = vec![pic, txt, win, part];

    let groups = GroupNode {
        group: Group {
            name: name("RootGroup"),
            panes: Vec::new(),
            reserved: 0,
        },
        children: vec![
            GroupNode {
                group: Group {
                    name: name("G_Show"),
                    panes: vec![name("P_Picture"), name("T_Text")],
                    reserved: 0,
                },
                children: Vec::new(),
            },
            GroupNode {
                group: Group {
                    name: name("G_Window"),
                    panes: vec![name("W_Window")],
                    reserved: 0,
                },
                children: Vec::new(),
            },
        ],
    };

    Layout {
        header: header(b"CLYT", 0x0202_0000),
        blocks: vec![
            Block::Info(LayoutInfo {
                origin: 1,
                reserved: [0; 3],
                width: 400.0,
                height: 240.0,
                extra: Vec::new(),
            }),
            Block::Textures(NameList {
                names: vec!["texture_09.bclim".into(), "texture_00.bclim".into()],
                reserved: 0,
            }),
            Block::Fonts(NameList {
                names: vec!["font.bcfnt".into()],
                reserved: 0,
            }),
            Block::Materials(Materials {
                materials: vec![
                    material("RootPane", 0, 1, false),
                    material("P_Picture", 2, 2, true),
                    material("T_Text", 0, 1, false),
                    material("W_Window", 1, 3, true),
                ],
                reserved: 0,
            }),
            Block::Panes(root),
            Block::Groups(groups),
        ],
    }
}

/// The bytes of an archive like the fixture one, whose layout has every material on the default colour
/// program, so that all its panes draw.
pub fn visible_archive() -> Vec<u8> {
    let mut layout = layout();
    for m in layout.materials_mut().expect("fixture materials") {
        m.tev_stages.clear();
        m.alpha_compare = None;
    }
    let mut files = all();
    files[0].1 = layout.write().expect("layout fixture writes");
    archive(&files)
        .write_container(Compression::Lz11)
        .expect("archive fixture writes")
}

fn track(target: u8, keys: Keys) -> AnimTrack {
    AnimTrack {
        index: 0,
        target,
        reserved: 0,
        reserved2: 0,
        keys,
    }
}

fn tag(magic: &[u8; 4], tracks: Vec<AnimTrack>) -> AnimTagCurves {
    AnimTagCurves {
        magic: *magic,
        reserved: [0; 3],
        tracks,
    }
}

fn hermite(from: f32, to: f32) -> Keys {
    Keys::Hermite(vec![
        HermiteKey {
            frame: 0.0,
            value: from,
            slope: 0.0,
        },
        HermiteKey {
            frame: 30.0,
            value: to,
            slope: 0.0,
        },
    ])
}

fn step(values: &[i16]) -> Vec<StepKey> {
    values
        .iter()
        .enumerate()
        .map(|(i, &value)| StepKey {
            frame: i as f32 * 10.0,
            value,
            reserved: 0,
        })
        .collect()
}

/// An animation with every tag kind and every curve kind.
pub fn animation() -> Animation {
    let pane_entry = AnimEntry {
        name: name("P_Picture"),
        target: AnimTarget::Pane,
        reserved: [0; 2],
        tags: vec![
            tag(
                b"CLPA",
                vec![
                    track(0, hermite(-100.0, 100.0)),
                    track(9, hermite(0.0, 360.0)),
                ],
            ),
            tag(b"CLVI", vec![track(0, Keys::Step(step(&[1, 0, 1])))]),
            tag(b"CLVC", vec![track(0x10, hermite(255.0, 0.0))]),
        ],
    };
    let material_entry = AnimEntry {
        name: name("P_Picture"),
        target: AnimTarget::Material,
        reserved: [0; 2],
        tags: vec![
            tag(b"CLMC", vec![track(4, hermite(0.0, 255.0))]),
            tag(b"CLTS", vec![track(0, hermite(0.0, 1.0))]),
            tag(b"CLTP", vec![track(0, Keys::Constant(step(&[0, 1])))]),
        ],
    };
    Animation {
        header: header(b"CLAN", 0x0202_0000),
        blocks: vec![
            AnimBlock::Tag(AnimTag {
                order: 0,
                name: "Show".into(),
                groups: vec![AnimGroupRef {
                    name: name("G_Show"),
                    reserved: [0; 4],
                }],
                start_frame: 0,
                end_frame: 30,
                flags: 0,
                reserved: [0; 3],
            }),
            AnimBlock::Raw(RawSection::new(*b"pah1", vec![0; 8])),
            AnimBlock::Info(AnimInfo {
                frame_size: 31,
                looped: 0,
                reserved: 0,
                textures: vec!["texture_09.bclim".into(), "texture_00.bclim".into()],
                entries: vec![pane_entry, material_entry],
            }),
        ],
    }
}

/// A texture of the given format and size, filled with a fixed pattern.
pub fn texture(format: TextureFormat, width: u16, height: u16) -> Texture {
    let mut texture = Texture {
        header: header(b"CLIM", 0x0202_0000),
        imag_size: 0x10,
        width,
        height,
        format,
        data: Vec::new(),
    };
    let len = texture.expected_data_size().expect("known format");
    texture.data = (0..len).map(|i| (i * 37 % 256) as u8).collect();
    texture
}

/// A font with an 8x8 glyph sheet and all three character map kinds.
pub fn font() -> Font {
    let width = |w| CharWidth {
        left: 0,
        glyph_width: w,
        char_width: w + 1,
    };
    Font {
        header: header(b"CFNT", 0x0300_0000),
        pointer_base: 0,
        blocks: vec![
            FontBlock::Info(FontInfo {
                font_type: 1,
                line_feed: 10,
                alter_char_index: 0,
                default_width: width(7),
                encoding: 1,
                height: 10,
                width: 8,
                ascent: 8,
                reserved: 0,
                extra: Vec::new(),
            }),
            FontBlock::Glyphs(GlyphSheets {
                cafe_alignment: None,
                cell_width: 8,
                cell_height: 8,
                baseline: 7,
                max_char_width: 8,
                sheet_size: 0x200,
                sheet_count: 1,
                sheet_format: 0xb,
                columns: 4,
                rows: 4,
                sheet_width: 32,
                sheet_height: 32,
                data: (0..0x200).map(|i| (i * 13 % 256) as u8).collect(),
            }),
            FontBlock::Widths(WidthBlock {
                first: 0,
                widths: (0..16).map(|i| width(4 + i % 4)).collect(),
            }),
            FontBlock::Map(CharMap {
                code_begin: u16::from(b'0'),
                code_end: u16::from(b'9'),
                reserved: 0,
                mapping: Mapping::Direct { first_index: 0 },
            }),
            FontBlock::Map(CharMap {
                code_begin: u16::from(b'A'),
                code_end: u16::from(b'D'),
                reserved: 0,
                mapping: Mapping::Table(vec![10, 11, NO_GLYPH, 12]),
            }),
            FontBlock::Map(CharMap {
                code_begin: 0,
                code_end: 0xffff,
                reserved: 0,
                mapping: Mapping::Scan(vec![(0x20, 13), (0x3042, 14)]),
            }),
        ],
    }
}

// An archive laid out the way games lay theirs out: a `.` directory holding one folder per kind.
fn archive(files: &[(String, Vec<u8>)]) -> Darc {
    let mut darc = Darc::new();
    darc.root
        .children
        .push(lytkit_archive::Node::Dir(lytkit_archive::Dir {
            name: ".".into(),
            children: Vec::new(),
        }));
    for (file, data) in files {
        let folder = match file.rsplit_once('.').map(|(_, e)| e) {
            Some("bclyt") => "blyt",
            Some("bclan") => "anim",
            Some("bclim") => "timg",
            Some("bcfnt") => "font",
            _ => continue,
        };
        darc.add(&format!("{folder}/{file}"), data.clone())
            .expect("fixture paths are unique");
    }
    darc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixtures_read_back() {
        let files = all();
        let get = |n: &str| &files.iter().find(|(f, _)| f == n).unwrap().1;
        let layout = Layout::read(get("layout.bclyt")).unwrap();
        assert_eq!(layout, super::layout());
        assert_eq!(layout.panes().count(), 6);
        assert_eq!(
            Animation::read(get("animation.bclan")).unwrap(),
            animation()
        );
        let font = Font::read(get("font.bcfnt")).unwrap();
        assert_eq!(font.glyph_index(u32::from('B')), Some(11));
        for (file, data) in files.iter().filter(|(f, _)| f.ends_with(".bclim")) {
            assert!(Texture::read(data).unwrap().size_matches_format(), "{file}");
        }
        let (darc, how) = Darc::read_container(get("archive_LZ.bin")).unwrap();
        assert_eq!(how, Compression::Lz11);
        assert_eq!(&darc.write().unwrap(), get("archive.arc"));
        assert_eq!(
            darc.file("blyt/layout.bclyt").unwrap().data,
            *get("layout.bclyt")
        );
    }

    #[test]
    fn fixtures_are_stable() {
        assert_eq!(all(), all());
    }
}
