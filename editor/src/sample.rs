//! A small archive to try the editor with, made without files from a console.

use lytkit_archive::Darc;
use lytkit_format::animation::{
    AnimBlock, AnimEntry, AnimGroupRef, AnimInfo, AnimTag, AnimTagCurves, AnimTarget, AnimTrack,
    HermiteKey, Keys,
};
use lytkit_format::font::{
    CharMap, CharWidth, FontBlock, FontInfo, GlyphSheets, Mapping, WidthBlock,
};
use lytkit_format::layout::{
    Block, Group, GroupNode, LayoutInfo, NameList, Pane, PaneKind, PaneNode,
};
use lytkit_format::{
    Animation, Endian, FileHeader, FixedName, Font, Layout, Rgba, TextureFormat, Vec2, Vec3,
};
use lytkit_session::{Error, NewPane, Session};
use lytkit_texture::Image;

const LAYOUT: &str = "blyt/sample.bclyt";

/// The bytes of the archive.
pub fn sample() -> Result<Vec<u8>, Error> {
    let mut files = Darc::new();
    let layout = empty_layout();
    let mut add = |path: &str, data| files.add(path, data);
    add(LAYOUT, layout.write()?)?;
    add("anim/sample_Start.bclan", start().write()?)?;
    add("anim/sample_Loop.bclan", turn().write()?)?;
    add("font/pixel.bcfnt", font()?.write()?)?;
    let panel = |x: f32, y: f32| rounded(x, y, [240.0, 128.0], 14.0);
    let button = |x: f32, y: f32| rounded(x, y, [120.0, 32.0], 16.0);
    add("timg/panel.bclim", texture(240, 128, panel)?)?;
    add("timg/button.bclim", texture(120, 32, button)?)?;
    add("timg/star.bclim", texture(48, 48, star)?)?;
    let mut session = Session::open(&files.write()?)?;
    fill(&mut session)?;
    session.write()
}

/// Adds the panes to the empty layout.
fn fill(session: &mut Session) -> Result<(), Error> {
    let sky = [Rgba::new(38, 92, 160, 255), Rgba::new(18, 32, 72, 255)];
    let white = [Rgba::WHITE, Rgba::new(214, 226, 244, 255)];
    let green = [Rgba::new(110, 210, 120, 255), Rgba::new(40, 150, 90, 255)];
    let gold = [Rgba::new(255, 226, 110, 255), Rgba::new(244, 160, 40, 255)];
    let dark = Rgba::new(40, 52, 80, 255);

    let root = "RootPane";
    let size = (400.0, 240.0);
    add(
        session,
        NewPane::Picture,
        "P_Back",
        root,
        (0.0, 0.0),
        size,
        |pane| paint(pane, sky),
    )?;
    let window = "N_Window";
    add(
        session,
        NewPane::Null,
        window,
        root,
        (0.0, 0.0),
        (240.0, 128.0),
        // The panes below fade with the window.
        |pane| pane.set_influences_alpha(true),
    )?;
    let mut picture = |name, parent, at, size, colors: [Rgba; 2], texture: &str| {
        add(session, NewPane::Picture, name, parent, at, size, |pane| {
            paint(pane, colors)
        })?;
        set_texture(session, name, texture)
    };
    let panel = "panel.bclim";
    picture("P_Panel", window, (0.0, 0.0), (240.0, 128.0), white, panel)?;
    picture(
        "P_Star",
        window,
        (-84.0, 28.0),
        (48.0, 48.0),
        gold,
        "star.bclim",
    )?;
    let button = "P_Button";
    picture(
        button,
        window,
        (0.0, -36.0),
        (120.0, 32.0),
        green,
        "button.bclim",
    )?;
    let mut text = |name, parent, at, size, color, words: &str| {
        add(session, NewPane::Text, name, parent, at, size, |pane| {
            if let PaneKind::Text(text) = &mut pane.kind {
                (text.top_color, text.bottom_color) = (color, color);
                text.font_size = Vec2::new(10.0, 16.0);
                let _ = text.set_text(words);
            }
        })
    };
    text(
        "T_Title",
        window,
        (24.0, 36.0),
        (160.0, 20.0),
        dark,
        "Sample layout",
    )?;
    text(
        "T_Text",
        window,
        (24.0, 12.0),
        (160.0, 20.0),
        dark,
        "Drag a pane!",
    )?;
    text(
        "T_Button",
        button,
        (0.0, 0.0),
        (112.0, 20.0),
        Rgba::WHITE,
        "OK",
    )?;
    let size = (120.0, 32.0);
    add(
        session,
        NewPane::Bounding,
        "B_Button",
        button,
        (0.0, 0.0),
        size,
        |_| {},
    )?;
    session.add_to_group(LAYOUT, "G_Window", window)?;
    session.add_to_group(LAYOUT, "G_Star", "P_Star")
}

fn paint(pane: &mut Pane, [top, bottom]: [Rgba; 2]) {
    if let PaneKind::Picture(picture) = &mut pane.kind {
        picture.vertex_colors = [top, top, bottom, bottom];
    }
}

type Pair = (f32, f32);

fn add(
    session: &mut Session,
    kind: NewPane,
    name: &str,
    parent: &str,
    (x, y): Pair,
    (width, height): Pair,
    change: impl FnOnce(&mut Pane),
) -> Result<(), Error> {
    let made = session.add_pane(LAYOUT, parent, kind)?;
    session.edit(LAYOUT, "Sample", |layout| {
        if let Some(node) = layout.pane_mut(&made) {
            node.pane.translate = Vec3::new(x, y, 0.0);
            node.pane.size = Vec2::new(width, height);
            change(&mut node.pane);
        }
        Ok(())
    })?;
    session.rename_pane(LAYOUT, &made, name, &[])
}

fn set_texture(session: &mut Session, pane: &str, texture: &str) -> Result<(), Error> {
    let layout = session.layout(LAYOUT)?;
    let material = match layout.pane(pane).map(|node| &node.pane.kind) {
        Some(PaneKind::Picture(picture)) => picture.material.into(),
        _ => return Ok(()),
    };
    session.set_texture(LAYOUT, material, 0, texture)
}

fn name<const N: usize>(text: &str) -> FixedName<N> {
    FixedName::new(text).unwrap_or_default()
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

fn empty_layout() -> Layout {
    let root = Pane {
        flags: 1,
        origin: 4,
        alpha: 255,
        mag_flags: 0,
        name: name("RootPane"),
        translate: Vec3::default(),
        rotate: Vec3::default(),
        scale: Vec2::new(1.0, 1.0),
        size: Vec2::new(400.0, 240.0),
        kind: PaneKind::Null { extra: Vec::new() },
    };
    let group = |text, children| GroupNode {
        group: Group {
            name: name(text),
            panes: Vec::new(),
            reserved: 0,
        },
        children,
    };
    let groups = vec![group("G_Window", Vec::new()), group("G_Star", Vec::new())];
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
            Block::Fonts(NameList {
                names: vec!["pixel.bcfnt".into()],
                reserved: 0,
            }),
            Block::Panes(PaneNode::new(root)),
            Block::Groups(group("RootGroup", groups)),
        ],
    }
}

/// The value at the first and the last frame, and the slope at both.
fn curve(target: u8, end: f32, [from, to]: [f32; 2], slope: f32) -> AnimTrack {
    let key = |frame, value| HermiteKey {
        frame,
        value,
        slope,
    };
    AnimTrack {
        index: 0,
        target,
        reserved: 0,
        reserved2: 0,
        keys: Keys::Hermite(vec![key(0.0, from), key(end, to)]),
    }
}

fn animation(
    (tag, group, pane): (&str, &str, &str),
    frames: u16,
    looped: bool,
    tags: Vec<(&[u8; 4], Vec<AnimTrack>)>,
) -> Animation {
    let tags = tags.into_iter().map(|(magic, tracks)| AnimTagCurves {
        magic: *magic,
        reserved: [0; 3],
        tracks,
    });
    Animation {
        header: header(b"CLAN", 0x0202_0000),
        blocks: vec![
            AnimBlock::Tag(AnimTag {
                order: 0,
                name: tag.into(),
                groups: vec![AnimGroupRef {
                    name: name(group),
                    reserved: [0; 4],
                }],
                start_frame: 0,
                end_frame: frames as i16,
                flags: 0,
                reserved: [0; 3],
            }),
            AnimBlock::Info(AnimInfo {
                frame_size: frames,
                looped: looped.into(),
                reserved: 0,
                textures: Vec::new(),
                entries: vec![AnimEntry {
                    name: name(pane),
                    target: AnimTarget::Pane,
                    reserved: [0; 2],
                    tags: tags.collect(),
                }],
            }),
        ],
    }
}

/// The window fades in and grows.
fn start() -> Animation {
    let place = vec![
        curve(1, 29.0, [-24.0, 0.0], 0.0),
        curve(6, 29.0, [0.8, 1.0], 0.0),
        curve(7, 29.0, [0.8, 1.0], 0.0),
    ];
    let alpha = vec![curve(0x10, 29.0, [0.0, 255.0], 0.0)];
    let names = ("Start", "G_Window", "N_Window");
    animation(names, 30, false, vec![(b"CLPA", place), (b"CLVC", alpha)])
}

/// The star turns at an even speed.
fn turn() -> Animation {
    let turn = vec![curve(5, 180.0, [0.0, 360.0], 2.0)];
    animation(
        ("Loop", "G_Star", "P_Star"),
        180,
        true,
        vec![(b"CLPA", turn)],
    )
}

/// A white texture, with `inside` as its shape. Edges are smooth.
fn texture(
    width: usize,
    height: usize,
    inside: impl Fn(f32, f32) -> bool,
) -> Result<Vec<u8>, Error> {
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let hits = (0..16).filter(|i| {
                let part = |i: usize| (i as f32 + 0.5) / 4.0;
                inside(x as f32 + part(i % 4), y as f32 + part(i / 4))
            });
            pixels.extend([255, 255, 255, (hits.count() * 255 / 16) as u8]);
        }
    }
    let image = Image {
        width,
        height,
        pixels,
    };
    let png = lytkit_convert::encode_png(&image);
    let data = png.and_then(|png| lytkit_convert::png_to_bclim(&png, TextureFormat::La8));
    data.map_err(|error| Error::Refused(error.to_string()))
}

fn rounded(x: f32, y: f32, [width, height]: [f32; 2], radius: f32) -> bool {
    let far = |v: f32, size: f32| (radius - v).max(v - (size - radius)).max(0.0);
    far(x, width).hypot(far(y, height)) <= radius
}

fn star(x: f32, y: f32) -> bool {
    let (x, y) = (x - 24.0, 24.0 - y);
    // One half of one of the five points, which are all the same.
    let part = std::f32::consts::TAU / 10.0;
    let angle = (x.atan2(y) + part).rem_euclid(part * 2.0) - part;
    let (tip, inner) = (23.0_f32, 10.0_f32);
    let length = x.hypot(y);
    let (across, along) = (length * angle.abs().sin(), length * angle.cos());
    let corner = (inner * part.sin(), inner * part.cos());
    (tip - along) * corner.0 >= across * (tip - corner.1)
}

/// The columns of the characters from the space to `~`, five for each, with the top in the lowest bit.
const GLYPHS: &[u8; 95 * 5] = b"\
\x00\x00\x00\x00\x00\x00\x00\x5f\x00\x00\x00\x07\x00\x07\x00\x14\x7f\x14\x7f\x14\
\x24\x2a\x7f\x2a\x12\x23\x13\x08\x64\x62\x36\x49\x56\x20\x50\x00\x08\x07\x03\x00\
\x00\x1c\x22\x41\x00\x00\x41\x22\x1c\x00\x2a\x1c\x7f\x1c\x2a\x08\x08\x3e\x08\x08\
\x00\x80\x70\x30\x00\x08\x08\x08\x08\x08\x00\x00\x60\x60\x00\x20\x10\x08\x04\x02\
\x3e\x51\x49\x45\x3e\x00\x42\x7f\x40\x00\x72\x49\x49\x49\x46\x21\x41\x49\x4d\x33\
\x18\x14\x12\x7f\x10\x27\x45\x45\x45\x39\x3c\x4a\x49\x49\x31\x41\x21\x11\x09\x07\
\x36\x49\x49\x49\x36\x46\x49\x49\x29\x1e\x00\x00\x14\x00\x00\x00\x40\x34\x00\x00\
\x00\x08\x14\x22\x41\x14\x14\x14\x14\x14\x00\x41\x22\x14\x08\x02\x01\x59\x09\x06\
\x3e\x41\x5d\x59\x4e\x7c\x12\x11\x12\x7c\x7f\x49\x49\x49\x36\x3e\x41\x41\x41\x22\
\x7f\x41\x41\x41\x3e\x7f\x49\x49\x49\x41\x7f\x09\x09\x09\x01\x3e\x41\x41\x51\x73\
\x7f\x08\x08\x08\x7f\x00\x41\x7f\x41\x00\x20\x40\x41\x3f\x01\x7f\x08\x14\x22\x41\
\x7f\x40\x40\x40\x40\x7f\x02\x1c\x02\x7f\x7f\x04\x08\x10\x7f\x3e\x41\x41\x41\x3e\
\x7f\x09\x09\x09\x06\x3e\x41\x51\x21\x5e\x7f\x09\x19\x29\x46\x26\x49\x49\x49\x32\
\x03\x01\x7f\x01\x03\x3f\x40\x40\x40\x3f\x1f\x20\x40\x20\x1f\x3f\x40\x38\x40\x3f\
\x63\x14\x08\x14\x63\x03\x04\x78\x04\x03\x61\x59\x49\x4d\x43\x00\x7f\x41\x41\x41\
\x02\x04\x08\x10\x20\x00\x41\x41\x41\x7f\x04\x02\x01\x02\x04\x40\x40\x40\x40\x40\
\x00\x03\x07\x08\x00\x20\x54\x54\x78\x40\x7f\x28\x44\x44\x38\x38\x44\x44\x44\x28\
\x38\x44\x44\x28\x7f\x38\x54\x54\x54\x18\x00\x08\x7e\x09\x02\x18\xa4\xa4\x9c\x78\
\x7f\x08\x04\x04\x78\x00\x44\x7d\x40\x00\x20\x40\x40\x3d\x00\x7f\x10\x28\x44\x00\
\x00\x41\x7f\x40\x00\x7c\x04\x78\x04\x78\x7c\x08\x04\x04\x78\x38\x44\x44\x44\x38\
\xfc\x18\x24\x24\x18\x18\x24\x24\x18\xfc\x7c\x08\x04\x04\x08\x48\x54\x54\x54\x24\
\x04\x04\x3f\x44\x24\x3c\x40\x40\x20\x7c\x1c\x20\x40\x20\x1c\x3c\x40\x30\x40\x3c\
\x44\x28\x10\x28\x44\x4c\x90\x90\x90\x7c\x44\x64\x54\x4c\x44\x00\x08\x36\x41\x00\
\x00\x00\x77\x00\x00\x00\x41\x36\x08\x00\x02\x01\x02\x04\x02";

/// A font of dots, each two pixels wide.
fn font() -> Result<Font, Error> {
    const CELL: [usize; 2] = [10, 16];
    const COLUMNS: usize = 11;
    let (width, height) = (128, 256);
    let mut image = Image {
        width,
        height,
        pixels: [255, 255, 255, 0].repeat(width * height),
    };
    for (index, &column) in GLYPHS.iter().enumerate() {
        let (glyph, x) = (index / 5, index % 5 * 2);
        for y in (0..CELL[1]).filter(|y| column >> (y / 2) & 1 != 0) {
            let left = glyph % COLUMNS * (CELL[0] + 1) + 1 + x;
            let top = glyph / COLUMNS * (CELL[1] + 1) + 1 + y;
            for x in [left, left + 1] {
                image.pixels[(top * width + x) * 4 + 3] = 255;
            }
        }
    }
    let data = lytkit_texture::encode(&image, TextureFormat::A4)
        .map_err(|error| Error::Refused(error.to_string()))?;
    let wide = CharWidth {
        left: 0,
        glyph_width: CELL[0] as u8,
        char_width: CELL[0] as u8 + 2,
    };
    Ok(Font {
        header: header(b"CFNT", 0x0300_0000),
        pointer_base: 0,
        blocks: vec![
            FontBlock::Info(FontInfo {
                font_type: 1,
                line_feed: 18,
                alter_char_index: 31,
                default_width: wide,
                encoding: 1,
                height: 16,
                width: 10,
                ascent: 14,
                reserved: 0,
                extra: Vec::new(),
            }),
            FontBlock::Glyphs(GlyphSheets {
                cell_width: CELL[0] as u8,
                cell_height: CELL[1] as u8,
                baseline: 14,
                max_char_width: 12,
                sheet_size: data.len() as u32,
                sheet_count: 1,
                sheet_format: 0xb,
                columns: COLUMNS as u16,
                rows: 15,
                sheet_width: width as u16,
                sheet_height: height as u16,
                data,
            }),
            FontBlock::Widths(WidthBlock {
                first: 0,
                widths: vec![wide; 95],
            }),
            FontBlock::Map(CharMap {
                code_begin: 0x20,
                code_end: 0x7e,
                reserved: 0,
                mapping: Mapping::Direct { first_index: 0 },
            }),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_session::{Preview, Screen, Shared, View};

    #[test]
    fn the_sample_has_no_problems() {
        let session = Session::open(&sample().unwrap()).unwrap();
        assert_eq!(session.check(&Shared::new()).unwrap(), []);
        let view = View::new(Screen::Top);
        let request = session.request(LAYOUT, view, &Default::default());
        let frame = Preview::new().draw(&request.unwrap());
        assert!(frame.problems.is_empty(), "{:?}", frame.problems);
        assert_eq!(frame.panes.len(), 10);
        // Every sample is the same, so that its picture can be compared.
        assert_eq!(sample().unwrap(), session.write().unwrap());
    }
}
