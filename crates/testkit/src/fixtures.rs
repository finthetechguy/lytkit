//! Small synthetic files made with lytkit's own writers, for tests, fuzz seeds and the CLI.

use lytkit_archive::{Compression, Darc, Sarc, lz11, yaz0};
use lytkit_format::animation::{
    AnimBlock, AnimEntry, AnimGroupRef, AnimInfo, AnimTag, AnimTagCurves, AnimTarget, AnimTrack,
    CafeAnimInfo, CafeAnimTag, HermiteKey, Keys, StepKey,
};
use lytkit_format::font::{
    CafeFontInfo, CafeGlyphSheets, CharMap, CharWidth, FontBlock, FontInfo, GlyphSheets, Mapping,
    NO_GLYPH, WidthBlock,
};
use lytkit_format::layout::{
    AlphaCompare, BlendMode, Block, CafeMaterial, CafeMaterials, CafePane, CafeText, Filter, Group,
    GroupNode, LayoutInfo, Material, Materials, NameList, Pane, PaneKind, PaneNode, Picture,
    TevCombiner, TevStage, TexCoordGen, TexMap, TexSrt, TextBox, UserData, UserDataEntry,
    UserDataValue, Window, WindowContent, WindowFrame, Wrap,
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
    out.extend(cafe_files());
    out.push((
        "data.yaz0".to_string(),
        yaz0::encode(&text).expect("data fixture encodes"),
    ));
    out
}

/// Every Wii U fixture as `(file name, bytes)`, with the archives last.
fn cafe_files() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for version in [0x0202_0000, 0x0502_0000] {
        out.push((
            format!("layout_{}.bflyt", version >> 24),
            cafe_layout(version).write().expect("layout fixture writes"),
        ));
    }
    out.push((
        "animation.bflan".to_string(),
        cafe_animation().write().expect("animation fixture writes"),
    ));
    out.push((
        "font.bffnt".to_string(),
        cafe_font().write().expect("font fixture writes"),
    ));
    for (format, tile_mode, swizzle) in CAFE_TEXTURES {
        out.push((
            format!("texture_{format:02}_{tile_mode}.bflim"),
            cafe_texture(format, tile_mode, swizzle)
                .write()
                .expect("texture fixture writes"),
        ));
    }
    let mut sarc = Sarc::new(Endian::Big);
    // Large textures would push the archive past the 64 KiB fuzz input limit.
    for (file, data) in out.iter().filter(|(_, data)| data.len() < 0x3000) {
        let folder = match file.rsplit_once('.').map(|(_, e)| e) {
            Some("bflyt") => "blyt",
            Some("bflan") => "anim",
            Some("bffnt") => "font",
            _ => "timg",
        };
        sarc.add(&format!("{folder}/{file}"), data.clone())
            .expect("fixture paths are unique");
    }
    let sarc = sarc.write().expect("archive fixture writes");
    let packed = yaz0::encode(&sarc).expect("archive fixture encodes");
    out.push(("archive.sarc".to_string(), sarc));
    out.push(("archive.szs".to_string(), packed));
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

/// Format, tile mode and swizzle of each Wii U texture fixture.
const CAFE_TEXTURES: [(u8, u8, u8); 10] = [
    (1, 2, 0),
    (3, 4, 1),
    (5, 4, 0),
    (9, 2, 0),
    (9, 4, 5),
    (12, 4, 0),
    (14, 4, 3),
    (15, 2, 0),
    (16, 4, 2),
    (17, 4, 7),
];

fn cafe_header(magic: &[u8; 4], version: u32) -> FileHeader {
    FileHeader {
        endian: Endian::Big,
        ..header(magic, version)
    }
}

fn cafe_pane(node: &mut PaneNode) {
    let mut kind = std::mem::replace(&mut node.pane.kind, PaneKind::Null { extra: Vec::new() });
    if let PaneKind::Part { body } = &mut kind {
        *body = cafe_part_body();
    }
    let text = matches!(kind, PaneKind::Text(_)).then(|| CafeText {
        italic: 0.5,
        has_id: false,
        settings: vec![0; 28],
        suffix: Vec::new(),
    });
    let user = [7; 8];
    node.pane.kind = PaneKind::Cafe(Box::new(CafePane { user, kind, text }));
    node.children.iter_mut().for_each(cafe_pane);
}

/// A part body with one override that has extra data and common properties.
fn cafe_part_body() -> Vec<u8> {
    // Offsets count from the start of the section, 84 bytes before the body.
    const DATA: u32 = 84 + 64;
    let mut body = Vec::new();
    body.extend(1u32.to_be_bytes());
    body.extend([1.0f32, 0.5].map(f32::to_be_bytes).concat());
    body.extend(padded("P_Picture", 24));
    body.extend([1, 0, 0, 0]);
    body.extend([0, DATA, DATA + 16].map(u32::to_be_bytes).concat());
    body.extend(padded("layout_2", 12));
    body.extend(b"usd1\0\0\0\x10\0\0\0\0\0\0\0\0");
    body.extend([3; 16]);
    body
}

/// A control with one pane and one animation, in the form the layout version uses.
fn cafe_control(version: u32) -> RawSection {
    let modern = version >= 0x0300_0000;
    let mut body = Vec::new();
    if modern {
        body.extend([40, 48].map(u32::to_be_bytes).concat());
    } else {
        body.extend(28u32.to_be_bytes());
    }
    body.extend([0, 1, 0, 1]);
    if modern {
        body.extend([0; 8]);
    }
    body.extend(padded("C_Button", 12));
    if modern {
        body.extend(padded("Button0", 8));
    }
    body.extend(padded("P_Picture", 24));
    body.extend(4u32.to_be_bytes());
    body.extend(padded("Push", 8));
    RawSection::new(*b"cnt1", body)
}

fn padded(text: &str, len: usize) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    bytes.resize(len, 0);
    bytes
}

/// The layout fixture as a Wii U file of the given version.
pub fn cafe_layout(version: u32) -> Layout {
    let mut file = layout();
    file.header = cafe_header(b"FLYT", version);
    for block in &mut file.blocks {
        *block = match block.clone() {
            Block::Materials(shared) => {
                let extra = shared.materials.iter().map(|m| CafeMaterial {
                    name: name(&m.name.to_str()),
                    ..Default::default()
                });
                Block::CafeMaterials(CafeMaterials {
                    extra: extra.collect(),
                    shared,
                })
            }
            Block::Groups(root) => Block::CafeGroups(root.into()),
            Block::Panes(mut root) => {
                cafe_pane(&mut root);
                Block::Panes(root)
            }
            other => other,
        };
    }
    file.blocks.push(Block::Raw(cafe_control(version)));
    file
}

/// A group name in [`cafe_animation`] that is too long for a 3DS file.
pub const CAFE_GROUP: &str = "G_LongGroupName_00_Animated";
/// A pane name in [`cafe_animation`] that is too long for a 3DS file.
pub const CAFE_PANE: &str = "P_LongPaneName_00000_B";

/// The animation fixture as a Wii U file with a long group name and a long pane name.
pub fn cafe_animation() -> Animation {
    let mut file = animation();
    file.header = cafe_header(b"FLAN", 0x0502_0000);
    for block in &mut file.blocks {
        *block = match block.clone() {
            AnimBlock::Tag(mut tag) => {
                tag.groups[0].name = name(&CAFE_GROUP[..16]);
                let names = vec![name(CAFE_GROUP)];
                AnimBlock::CafeTag(CafeAnimTag { tag, names })
            }
            AnimBlock::Info(mut info) => {
                info.entries[0].name = name(&CAFE_PANE[..20]);
                for tag in info.entries.iter_mut().flat_map(|e| &mut e.tags) {
                    tag.magic[0] = b'F';
                }
                let names = vec![name(CAFE_PANE), name(&info.entries[1].name.to_str())];
                AnimBlock::CafeInfo(CafeAnimInfo { info, names })
            }
            other => other,
        };
    }
    file
}

/// A Wii U texture of 32x32 pixels, filled with a fixed pattern.
pub fn cafe_texture(format: u8, tile_mode: u8, swizzle: u8) -> Texture {
    let bytes = match format {
        0..=2 => 1,
        3..=8 => 2,
        9 => 4,
        12 | 15 | 16 => 8,
        _ => 16,
    };
    // Macro tiles are at least 32 units and 128 bytes wide, and 16 units high.
    let side = if format >= 12 { 8usize } else { 32 };
    let units = if tile_mode == 2 {
        side.next_multiple_of(32 / bytes.min(4)) * side
    } else {
        side.next_multiple_of(32.max(128 / bytes)) * side.next_multiple_of(16)
    };
    let data: Vec<u8> = (0..units * bytes).map(|i| (i * 37 % 251) as u8).collect();
    Texture {
        header: cafe_header(b"FLIM", 0x0202_0000),
        imag_size: 0x10,
        width: 32,
        height: 32,
        format: TextureFormat::Other(u32::from_be_bytes([8, 0, format, tile_mode | swizzle << 5])),
        data,
    }
}

/// The font fixture as a Wii U file with two BC4 sheets and metrics above 255.
pub fn cafe_font() -> Font {
    let mut file = font();
    file.header = cafe_header(b"FFNT", 0x0300_0000);
    for block in &mut file.blocks {
        *block = match block.clone() {
            FontBlock::Info(mut info) => {
                info.line_feed = 255;
                FontBlock::CafeInfo(CafeFontInfo {
                    info,
                    line_feed: 300,
                })
            }
            FontBlock::Glyphs(sheets) => FontBlock::CafeGlyphs(CafeGlyphSheets {
                sheets: GlyphSheets {
                    baseline: 255,
                    sheet_size: 0x1000,
                    sheet_count: 2,
                    sheet_format: 12,
                    data: (0..0x2000).map(|i| (i * 13 % 251) as u8).collect(),
                    ..sheets
                },
                baseline: 270,
                alignment: 8192,
            }),
            other => other,
        };
    }
    file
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
    fn cafe_fixtures_read_back() {
        for (file, data) in cafe_files() {
            let written = match file.rsplit_once('.').unwrap().1 {
                "bflyt" => {
                    let layout = Layout::read(&data).unwrap();
                    let control = layout.cafe_control().unwrap().unwrap();
                    assert_eq!(control.name, "C_Button");
                    assert_eq!(control.panes[0].to_str(), "P_Picture");
                    assert_eq!(control.animations, ["Push"]);
                    let node = layout.pane("N_Part").unwrap();
                    let part = node.pane.cafe_part().unwrap().unwrap();
                    assert_eq!(part.layout, "layout_2");
                    assert_eq!(part.overrides[0].common.unwrap(), [3; 16]);
                    assert!(part.overrides[0].data.is_some());
                    layout.write()
                }
                "bflan" => Animation::read(&data).unwrap().write(),
                "bffnt" => Font::read(&data).unwrap().write(),
                "bflim" => {
                    let texture = Texture::read(&data).unwrap();
                    assert!(texture.gx2().is_some(), "{file}");
                    texture.write()
                }
                _ => {
                    let sarc = Sarc::read_container(&data).unwrap();
                    assert!(sarc.write().unwrap().len() < 0x10000, "{file}");
                    sarc.write_container()
                }
            };
            assert!(written.unwrap() == data, "{file}");
        }
    }

    #[test]
    fn fixtures_are_stable() {
        assert_eq!(all(), all());
    }
}
