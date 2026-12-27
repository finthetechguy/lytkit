//! Pane sections and the pane tree.
//!
//! Every pane section (`pan1`, `pic1`, `txt1`, `wnd1`, `bnd1`, `prt1`) starts with the same 0x44-byte
//! header. In the section list, a pane is followed by its optional user data (`usd1`), then its children
//! between `pas1` and `pae1`.

use alloc::{boxed::Box, vec::Vec};

use crate::error::{Context, Error, Result};
use crate::layout::user_data::UserData;
use crate::reader::Reader;
use crate::section::{SECTION_HEADER_SIZE, SectionRef, SectionWriter};
use crate::text::FixedName;
use crate::types::{
    Rgba, TexCoords, Vec2, Vec3, VertexColors, read_vertex_colors, write_vertex_colors,
};
use crate::writer::Writer;

/// Magic of the section that opens a list of child panes.
pub const CHILDREN_START: [u8; 4] = *b"pas1";
/// Magic of the section that closes a list of child panes.
pub const CHILDREN_END: [u8; 4] = *b"pae1";

/// How deep the pane tree may nest.
pub const MAX_DEPTH: usize = 512;

/// Size of the header that every pane section starts with.
pub const PANE_HEADER_SIZE: usize = 0x44;

/// True if `magic` is one of the pane sections.
pub fn is_pane(magic: &[u8; 4]) -> bool {
    matches!(
        magic,
        b"pan1" | b"pic1" | b"txt1" | b"wnd1" | b"bnd1" | b"prt1"
    )
}

/// A pane: the shared header and the data of its kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    /// Bit 0 visible, bit 1 children take this pane's alpha, bit 2 adjusts to the screen.
    pub flags: u8,
    /// Which point of the pane sits at its position: x is `origin % 3` and y is `origin / 3` on 3DS, and bits
    /// 0–1 and 2–3 on Wii U, where 0 is the centre, 1 left or top, and 2 right or bottom.
    pub origin: u8,
    /// Pane alpha.
    pub alpha: u8,
    /// Scale flags.
    pub mag_flags: u8,
    /// Name of the pane.
    pub name: FixedName<0x18>,
    /// Position relative to the parent.
    pub translate: Vec3,
    /// Rotation in degrees around each axis.
    pub rotate: Vec3,
    /// Scale.
    pub scale: Vec2,
    /// Width and height.
    pub size: Vec2,
    /// What kind of pane this is, with its own data.
    pub kind: PaneKind,
}

/// The kind of a pane and the data that only that kind has.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum PaneKind {
    /// `pan1`: a pane that only groups and moves its children.
    Null {
        /// Bytes after the header, normally none.
        extra: Vec<u8>,
    },
    /// `pic1`: a textured quad.
    Picture(Picture),
    /// `txt1`: a text box.
    Text(TextBox),
    /// `wnd1`: a window with a content area and frames.
    Window(Window),
    /// `bnd1`: an area used for hit tests.
    Bounding {
        /// Bytes after the header, normally none.
        extra: Vec<u8>,
    },
    /// `prt1`: a part that places another layout, kept as raw bytes.
    Part {
        /// Bytes after the header.
        body: Vec<u8>,
    },
    /// A Wii U pane of one of the other kinds.
    Cafe(Box<CafePane>),
}

/// The kind of a Wii U pane and the fields only Wii U panes have.
#[derive(Debug, Clone, PartialEq)]
pub struct CafePane {
    /// Pane user bytes.
    pub user: [u8; 8],
    /// Any kind other than [`PaneKind::Cafe`].
    pub kind: PaneKind,
    /// Extra settings of a text box.
    pub text: Option<CafeText>,
}

impl PaneKind {
    /// The section magic for this kind.
    pub fn magic(&self) -> [u8; 4] {
        match self {
            PaneKind::Null { .. } => *b"pan1",
            PaneKind::Picture(_) => *b"pic1",
            PaneKind::Text(_) => *b"txt1",
            PaneKind::Window(_) => *b"wnd1",
            PaneKind::Bounding { .. } => *b"bnd1",
            PaneKind::Part { .. } => *b"prt1",
            PaneKind::Cafe(c) => c.kind.magic(),
        }
    }

    /// The kind itself, without the Wii U wrapper.
    pub fn content(&self) -> &PaneKind {
        match self {
            PaneKind::Cafe(c) => c.kind.content(),
            kind => kind,
        }
    }

    pub(super) fn into_content(self) -> PaneKind {
        match self {
            PaneKind::Cafe(c) => c.kind.into_content(),
            kind => kind,
        }
    }

    /// The kind itself for changing, without the Wii U wrapper.
    pub fn content_mut(&mut self) -> &mut PaneKind {
        match self {
            PaneKind::Cafe(c) => c.kind.content_mut(),
            kind => kind,
        }
    }
}

/// Data of a picture pane.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Corner colours.
    pub vertex_colors: VertexColors,
    /// Index of the material.
    pub material: u16,
    /// Byte after the coordinate set count, normally zero.
    pub reserved: u8,
    /// Texture coordinate sets.
    pub tex_coords: Vec<TexCoords>,
    /// Bytes after the coordinate sets, normally none.
    pub extra: Vec<u8>,
}

impl Picture {
    /// Sets the corner colours.
    pub fn set_vertex_colors(&mut self, colors: VertexColors) {
        self.vertex_colors = colors;
    }

    /// Sets the material list index.
    pub fn set_material(&mut self, material: u16) {
        self.material = material;
    }
}

/// Data of a text box.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBox {
    /// Size in bytes of the text buffer the box gets at run time.
    pub buffer_size: u16,
    /// Index of the material.
    pub material: u16,
    /// Index of the font in the font list.
    pub font: u16,
    /// Where the text block sits in the box, stored like [`Pane::origin`].
    pub position: u8,
    /// Line alignment: 0 follows the position, 1 left, 2 center, 3 right.
    pub alignment: u8,
    /// Text flags.
    pub flags: u8,
    /// Byte after the flags, normally zero.
    pub reserved: u8,
    /// Colour at the top of each line.
    pub top_color: Rgba,
    /// Colour at the bottom of each line.
    pub bottom_color: Rgba,
    /// Glyph width and height.
    pub font_size: Vec2,
    /// Space between characters.
    pub char_space: f32,
    /// Space between lines.
    pub line_space: f32,
    /// The stored UTF-16 units, with the zero unit at the end when there is one.
    pub text: Vec<u16>,
}

/// Wii U text box extension.
#[derive(Debug, Clone, PartialEq)]
pub struct CafeText {
    /// Italic ratio.
    pub italic: f32,
    /// Whether an identifier follows the text.
    pub has_id: bool,
    /// Shadow parameters and version-specific fields.
    pub settings: Vec<u8>,
    /// Optional text identifier and padding.
    pub suffix: Vec<u8>,
}
const TEXT_FIXED_SIZE: usize = 0x6c;

impl TextBox {
    /// The stored text up to the first zero unit, with bad units replaced.
    pub fn text_string(&self) -> alloc::string::String {
        let end = self
            .text
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(self.text.len());
        char::decode_utf16(self.text[..end].iter().copied())
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    }

    /// Replaces the text, adds a zero unit, and grows the buffer when the text needs more room.
    pub fn set_text(&mut self, text: &str) -> Result<()> {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        if !units.is_empty() {
            units.push(0);
        }
        let bytes =
            u16::try_from(units.len() * 2).map_err(|_| Error::invalid("text is too long", 0))?;
        self.buffer_size = self.buffer_size.max(bytes);
        self.text = units;
        Ok(())
    }

    /// Sets the font list index.
    pub fn set_font(&mut self, font: u16) {
        self.font = font;
    }

    /// Sets the material list index.
    pub fn set_material(&mut self, material: u16) {
        self.material = material;
    }

    /// Sets the top and bottom line colours.
    pub fn set_colors(&mut self, top: Rgba, bottom: Rgba) {
        self.top_color = top;
        self.bottom_color = bottom;
    }

    /// Sets the glyph width and height.
    pub fn set_font_size(&mut self, size: Vec2) {
        self.font_size = size;
    }

    /// Sets the space between characters.
    pub fn set_char_space(&mut self, space: f32) {
        self.char_space = space;
    }

    /// Sets the space between lines.
    pub fn set_line_space(&mut self, space: f32) {
        self.line_space = space;
    }
}

/// Data of a window pane.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// How far the content reaches under the left, right, top and bottom frames.
    pub inflation: [f32; 4],
    /// Bit 0 one material for all frames, bit 1 frames use the content's vertex colours, bits 2–3 the
    /// window kind, bit 4 content not drawn.
    pub flags: u8,
    /// Bytes after the flags, normally zero.
    pub reserved: [u8; 2],
    /// The content area.
    pub content: WindowContent,
    /// The frames, in top left, top right, bottom left, bottom right, left, right, top, bottom order.
    pub frames: Vec<WindowFrame>,
}

/// The content area of a window.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowContent {
    /// Corner colours.
    pub vertex_colors: VertexColors,
    /// Index of the material.
    pub material: u16,
    /// Byte after the coordinate set count, normally zero.
    pub reserved: u8,
    /// Texture coordinate sets.
    pub tex_coords: Vec<TexCoords>,
}

impl WindowContent {
    /// Sets the corner colours.
    pub fn set_vertex_colors(&mut self, colors: VertexColors) {
        self.vertex_colors = colors;
    }

    /// Sets the material list index.
    pub fn set_material(&mut self, material: u16) {
        self.material = material;
    }
}

/// One window frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowFrame {
    /// Index of the material.
    pub material: u16,
    /// Texture flip: 0 none, 1 horizontal, 2 vertical, 3–5 rotate by 90, 180 and 270 degrees.
    pub flip: u8,
    /// Byte after the flip, normally zero.
    pub reserved: u8,
}

impl Pane {
    /// True if the pane is drawn.
    pub fn visible(&self) -> bool {
        self.flags & 1 != 0
    }

    /// True if children multiply their alpha by this pane's alpha.
    pub fn influences_alpha(&self) -> bool {
        self.flags & 2 != 0
    }

    /// Sets whether the pane is drawn.
    pub fn set_visible(&mut self, visible: bool) {
        if visible {
            self.flags |= 1;
        } else {
            self.flags &= !1;
        }
    }

    /// Sets whether children multiply their alpha by this pane's alpha.
    pub fn set_influences_alpha(&mut self, influences: bool) {
        if influences {
            self.flags |= 2;
        } else {
            self.flags &= !2;
        }
    }

    /// Sets the origin point of the pane.
    pub fn set_origin(&mut self, origin: u8) {
        self.origin = origin;
    }

    /// Sets the pane alpha.
    pub fn set_alpha(&mut self, alpha: u8) {
        self.alpha = alpha;
    }

    /// Sets the scale flags.
    pub fn set_mag_flags(&mut self, mag_flags: u8) {
        self.mag_flags = mag_flags;
    }

    /// Sets the pane name.
    pub fn set_name(&mut self, name: &str) -> Result<()> {
        self.name = FixedName::new(name).ok_or_else(|| Error::invalid("invalid pane name", 0))?;
        Ok(())
    }

    /// Sets the position relative to the parent.
    pub fn set_translate(&mut self, translate: Vec3) {
        self.translate = translate;
    }

    /// Sets the rotation in degrees around each axis.
    pub fn set_rotate(&mut self, rotate: Vec3) {
        self.rotate = rotate;
    }

    /// Sets the scale.
    pub fn set_scale(&mut self, scale: Vec2) {
        self.scale = scale;
    }

    /// Sets the width and height.
    pub fn set_size(&mut self, size: Vec2) {
        self.size = size;
    }

    /// Sets corner colours on a picture or window pane.
    pub fn set_vertex_colors(&mut self, colors: VertexColors) -> Result<()> {
        match self.kind.content_mut() {
            PaneKind::Picture(p) => p.set_vertex_colors(colors),
            PaneKind::Window(w) => w.content.set_vertex_colors(colors),
            _ => return Err(Error::invalid("pane does not have vertex colours", 0)),
        }
        Ok(())
    }

    /// Sets the text on a text box pane.
    pub fn set_text(&mut self, text: &str) -> Result<()> {
        match self.kind.content_mut() {
            PaneKind::Text(t) => t.set_text(text),
            _ => Err(Error::invalid("pane is not a text box", 0)),
        }
    }

    /// Sets the font index on a text box pane.
    pub fn set_font(&mut self, font: u16) -> Result<()> {
        match self.kind.content_mut() {
            PaneKind::Text(t) => {
                t.set_font(font);
                Ok(())
            }
            _ => Err(Error::invalid("pane is not a text box", 0)),
        }
    }

    /// Returns the picture data if this is a picture pane.
    pub fn as_picture(&self) -> Option<&Picture> {
        match self.kind.content() {
            PaneKind::Picture(p) => Some(p),
            _ => None,
        }
    }

    /// Returns the picture data for changing if this is a picture pane.
    pub fn as_picture_mut(&mut self) -> Option<&mut Picture> {
        match self.kind.content_mut() {
            PaneKind::Picture(p) => Some(p),
            _ => None,
        }
    }

    /// Returns the text box data if this is a text box pane.
    pub fn as_text(&self) -> Option<&TextBox> {
        match self.kind.content() {
            PaneKind::Text(t) => Some(t),
            _ => None,
        }
    }

    /// Returns the text box data for changing if this is a text box pane.
    pub fn as_text_mut(&mut self) -> Option<&mut TextBox> {
        match self.kind.content_mut() {
            PaneKind::Text(t) => Some(t),
            _ => None,
        }
    }

    /// Returns the window data if this is a window pane.
    pub fn as_window(&self) -> Option<&Window> {
        match self.kind.content() {
            PaneKind::Window(w) => Some(w),
            _ => None,
        }
    }

    /// Returns the window data for changing if this is a window pane.
    pub fn as_window_mut(&mut self) -> Option<&mut Window> {
        match self.kind.content_mut() {
            PaneKind::Window(w) => Some(w),
            _ => None,
        }
    }

    /// Reads a pane section body.
    pub fn read(magic: [u8; 4], r: &mut Reader<'_>) -> Result<Pane> {
        if r.remaining() < PANE_HEADER_SIZE {
            return Err(r.invalid_at(r.pos(), "pane section is smaller than the pane header"));
        }
        let flags = r.u8()?;
        let origin = r.u8()?;
        let alpha = r.u8()?;
        let mag_flags = r.u8()?;
        let name = FixedName::read(r)?;
        let user = r.cafe.map(|_| r.array()).transpose()?;
        let mut text = None;
        let translate = Vec3::read(r)?;
        let rotate = Vec3::read(r)?;
        let scale = Vec2::read(r)?;
        let size = Vec2::read(r)?;
        let kind = match &magic {
            b"pan1" => PaneKind::Null {
                extra: r.rest().to_vec(),
            },
            b"bnd1" => PaneKind::Bounding {
                extra: r.rest().to_vec(),
            },
            b"prt1" => PaneKind::Part {
                body: r.rest().to_vec(),
            },
            b"pic1" => PaneKind::Picture(read_picture(r).context("pic1")?),
            b"txt1" => PaneKind::Text(read_text(r, &mut text).context("txt1")?),
            b"wnd1" => PaneKind::Window(read_window(r).context("wnd1")?),
            _ => return Err(r.invalid_at(0, "not a pane section")),
        };
        let kind = match user {
            Some(user) => PaneKind::Cafe(Box::new(CafePane { user, kind, text })),
            None => kind,
        };
        Ok(Pane {
            flags,
            origin,
            alpha,
            mag_flags,
            name,
            translate,
            rotate,
            scale,
            size,
            kind,
        })
    }

    /// Writes the pane section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        let start = w.pos();
        let cafe = match &self.kind {
            PaneKind::Cafe(c) => Some(c),
            _ => None,
        };
        if cafe.is_some() && w.cafe.is_none() {
            return Err(Error::invalid(
                "Wii U pane in a layout of another console",
                start,
            ));
        }
        w.u8(self.flags);
        w.u8(self.origin);
        w.u8(self.alpha);
        w.u8(self.mag_flags);
        self.name.write(w);
        if w.cafe.is_some() {
            w.bytes(&cafe.map_or([0; 8], |c| c.user));
        }
        self.translate.write(w);
        self.rotate.write(w);
        self.scale.write(w);
        self.size.write(w);
        match self.kind.content() {
            PaneKind::Null { extra } | PaneKind::Bounding { extra } => w.bytes(extra),
            PaneKind::Part { body } => w.bytes(body),
            PaneKind::Picture(p) => write_picture(w, p)?,
            PaneKind::Text(t) => write_text(w, t, cafe.and_then(|c| c.text.as_ref()), start)?,
            PaneKind::Window(win) => write_window(w, win, start)?,
            PaneKind::Cafe(_) => {}
        }
        Ok(())
    }
}

fn read_tex_coords(r: &mut Reader<'_>, count: u8) -> Result<Vec<TexCoords>> {
    let count = r.check_count(usize::from(count), TexCoords::SIZE)?;
    (0..count).map(|_| TexCoords::read(r)).collect()
}

fn tex_coord_count(sets: &[TexCoords], at: usize) -> Result<u8> {
    u8::try_from(sets.len()).map_err(|_| Error::invalid("too many texture coordinate sets", at))
}

fn read_picture(r: &mut Reader<'_>) -> Result<Picture> {
    let vertex_colors = read_vertex_colors(r)?;
    let material = r.u16()?;
    let count = r.u8()?;
    let reserved = r.u8()?;
    let tex_coords = read_tex_coords(r, count)?;
    Ok(Picture {
        vertex_colors,
        material,
        reserved,
        tex_coords,
        extra: r.rest().to_vec(),
    })
}

fn write_picture(w: &mut Writer, p: &Picture) -> Result<()> {
    write_vertex_colors(w, &p.vertex_colors);
    w.u16(p.material);
    w.u8(tex_coord_count(&p.tex_coords, w.pos())?);
    w.u8(p.reserved);
    p.tex_coords.iter().for_each(|t| t.write(w));
    w.bytes(&p.extra);
    Ok(())
}

fn read_text(r: &mut Reader<'_>, cafe: &mut Option<CafeText>) -> Result<TextBox> {
    let buffer_size = r.u16()?;
    let size_at = r.pos();
    let string_size = usize::from(r.u16()?);
    let material = r.u16()?;
    let font = r.u16()?;
    let position = r.u8()?;
    let alignment = r.u8()?;
    let flags = r.u8()?;
    let reserved = r.u8()?;
    let italic = if r.cafe.is_some() { r.f32()? } else { 0.0 };
    let string_at = r.pos();
    let string_offset = r.u32_usize()?;
    let top_color = Rgba::read(r)?;
    let bottom_color = Rgba::read(r)?;
    let font_size = Vec2::read(r)?;
    let char_space = r.f32()?;
    let line_space = r.f32()?;
    if string_size % 2 != 0 {
        return Err(r.invalid_at(size_at, "text size is odd"));
    }
    let mut text = Vec::new();
    if string_size > 0 {
        let Some(at) = string_offset.checked_sub(SECTION_HEADER_SIZE) else {
            return Err(r.invalid_at(string_at, "text offset is inside the section header"));
        };
        let mut s = r.sub(at, string_size).context("text")?;
        text.reserve(string_size / 2);
        for _ in 0..string_size / 2 {
            text.push(s.u16()?);
        }
    }
    if r.cafe.is_some() {
        let at = string_offset
            .checked_sub(8)
            .ok_or_else(|| r.invalid_at(string_at, "invalid text offset"))?;
        let len = at
            .checked_sub(r.pos())
            .ok_or_else(|| r.invalid_at(string_at, "invalid text offset"))?;
        let has_id = r.u32()? != 0;
        let settings = r
            .bytes(
                len.checked_sub(4)
                    .ok_or_else(|| r.invalid_at(string_at, "missing text settings"))?,
            )?
            .to_vec();
        r.skip(string_size)?;
        r.skip(string_size % 4)?;
        *cafe = Some(CafeText {
            has_id,
            italic,
            settings,
            suffix: r.rest().to_vec(),
        });
    }
    Ok(TextBox {
        buffer_size,
        material,
        font,
        position,
        alignment,
        flags,
        reserved,
        top_color,
        bottom_color,
        font_size,
        char_space,
        line_space,
        text,
    })
}

fn write_text(w: &mut Writer, t: &TextBox, cafe: Option<&CafeText>, start: usize) -> Result<()> {
    let size =
        u16::try_from(t.text.len() * 2).map_err(|_| Error::invalid("text is too long", w.pos()))?;
    w.u16(t.buffer_size);
    w.u16(size);
    w.u16(t.material);
    w.u16(t.font);
    w.u8(t.position);
    w.u8(t.alignment);
    w.u8(t.flags);
    w.u8(t.reserved);
    if w.cafe.is_some() != cafe.is_some() {
        return Err(Error::invalid("text settings do not match layout", start));
    }
    if let Some(c) = cafe {
        w.f32(c.italic);
    }
    let offset = w.reserve_u32();
    t.top_color.write(w);
    t.bottom_color.write(w);
    t.font_size.write(w);
    w.f32(t.char_space);
    w.f32(t.line_space);
    if let Some(c) = cafe {
        let id = if c.has_id {
            w.pos() - start + 8 + 4 + c.settings.len() + usize::from(size).next_multiple_of(4)
        } else {
            0
        };
        w.u32_usize(id)?;
        w.bytes(&c.settings);
    } else {
        debug_assert_eq!(w.pos() - start, TEXT_FIXED_SIZE);
    }
    w.patch_usize(offset, w.pos() - start + SECTION_HEADER_SIZE)?;
    for &u in &t.text {
        w.u16(u);
    }
    if let Some(c) = cafe {
        w.fill(usize::from(size % 4), 0);
        w.bytes(&c.suffix);
    }
    w.align(4);
    Ok(())
}

fn read_window(r: &mut Reader<'_>) -> Result<Window> {
    let mut inflation = [0.0; 4];
    for v in &mut inflation {
        *v = r.f32()?;
    }
    let frame_count = usize::from(r.u8()?);
    let flags = r.u8()?;
    let reserved = r.array()?;
    let content_at = r.u32_usize()?;
    let table_at = r.u32_usize()?;
    let body = |offset: usize, what| {
        offset
            .checked_sub(SECTION_HEADER_SIZE)
            .ok_or_else(|| r.invalid_at(0, what))
    };
    let mut c = r.at(body(
        content_at,
        "content offset is inside the section header",
    )?)?;
    let vertex_colors = read_vertex_colors(&mut c).context("content")?;
    let material = c.u16()?;
    let count = c.u8()?;
    let content_reserved = c.u8()?;
    let tex_coords = read_tex_coords(&mut c, count).context("content")?;
    let mut t = r.at(body(
        table_at,
        "frame table offset is inside the section header",
    )?)?;
    let frame_count = t.check_count(frame_count, 4)?;
    let mut frames = Vec::with_capacity(frame_count);
    for i in 0..frame_count {
        let at = t.u32_usize().context(("frame", i))?;
        let mut f = r
            .at(body(at, "frame offset is inside the section header")?)
            .context(("frame", i))?;
        frames.push(WindowFrame {
            material: f.u16()?,
            flip: f.u8()?,
            reserved: f.u8()?,
        });
    }
    Ok(Window {
        inflation,
        flags,
        reserved,
        content: WindowContent {
            vertex_colors,
            material,
            reserved: content_reserved,
            tex_coords,
        },
        frames,
    })
}

fn write_window(w: &mut Writer, win: &Window, start: usize) -> Result<()> {
    let rel = |w: &Writer| w.pos() - start + SECTION_HEADER_SIZE;
    for v in win.inflation {
        w.f32(v);
    }
    let count =
        u8::try_from(win.frames.len()).map_err(|_| Error::invalid("too many frames", w.pos()))?;
    w.u8(count);
    w.u8(win.flags);
    w.bytes(&win.reserved);
    let content = w.reserve_u32();
    let table = w.reserve_u32();
    w.patch_usize(content, rel(w))?;
    write_vertex_colors(w, &win.content.vertex_colors);
    w.u16(win.content.material);
    w.u8(tex_coord_count(&win.content.tex_coords, w.pos())?);
    w.u8(win.content.reserved);
    win.content.tex_coords.iter().for_each(|t| t.write(w));
    w.patch_usize(table, rel(w))?;
    let slots: Vec<_> = win.frames.iter().map(|_| w.reserve_u32()).collect();
    for (slot, f) in slots.into_iter().zip(&win.frames) {
        w.patch_usize(slot, rel(w))?;
        w.u16(f.material);
        w.u8(f.flip);
        w.u8(f.reserved);
    }
    Ok(())
}

/// A pane with its user data and its children.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneNode {
    /// The pane.
    pub pane: Pane,
    /// The `usd1` section right after the pane, if there is one.
    pub user_data: Option<UserData>,
    /// Child panes in order.
    pub children: Vec<PaneNode>,
}

impl PaneNode {
    /// Creates a node with no user data and no children.
    pub fn new(pane: Pane) -> Self {
        PaneNode {
            pane,
            user_data: None,
            children: Vec::new(),
        }
    }

    /// Reads a pane and everything below it, starting at `sections[*pos]`, and moves `pos` past it.
    pub fn read(sections: &[SectionRef<'_>], pos: &mut usize) -> Result<PaneNode> {
        read_node(sections, pos, 0)
    }

    /// Writes the pane, its user data and its children.
    pub fn write(&self, out: &mut SectionWriter) -> Result<()> {
        out.section(self.pane.kind.magic(), |w| self.pane.write(w))
            .context("pane")?;
        if let Some(user_data) = &self.user_data {
            out.section(UserData::MAGIC, |w| user_data.write(w))?;
        }
        if !self.children.is_empty() {
            out.section(CHILDREN_START, |_| Ok(()))?;
            for child in &self.children {
                child.write(out)?;
            }
            out.section(CHILDREN_END, |_| Ok(()))?;
        }
        Ok(())
    }

    /// Every pane in this tree, parents before children.
    pub fn iter(&self) -> impl Iterator<Item = &PaneNode> {
        let mut stack = alloc::vec![self];
        core::iter::from_fn(move || {
            let node = stack.pop()?;
            stack.extend(node.children.iter().rev());
            Some(node)
        })
    }

    /// The first pane in this tree with `name`.
    pub fn find(&self, name: &str) -> Option<&PaneNode> {
        self.iter().find(|n| n.pane.name == name)
    }

    /// The first pane in this tree with `name`, for changing.
    pub fn find_mut(&mut self, name: &str) -> Option<&mut PaneNode> {
        if self.pane.name == name {
            return Some(self);
        }
        for child in &mut self.children {
            if let Some(found) = child.find_mut(name) {
                return Some(found);
            }
        }
        None
    }
}

fn read_single(sections: &[SectionRef<'_>], pos: &mut usize) -> Result<PaneNode> {
    let section = &sections[*pos];
    let index = *pos;
    let pane = Pane::read(section.magic, &mut section.reader()).context(("section", index))?;
    *pos += 1;
    let mut node = PaneNode::new(pane);
    if let Some(s) = sections.get(*pos).filter(|s| s.magic == UserData::MAGIC) {
        node.user_data = Some(UserData::read(&mut s.reader()).context(("section", *pos))?);
        *pos += 1;
    }
    Ok(node)
}
fn read_node(sections: &[SectionRef<'_>], pos: &mut usize, depth: usize) -> Result<PaneNode> {
    let section = sections
        .get(*pos)
        .ok_or_else(|| Error::invalid("pane section is missing", 0))?;
    if depth > MAX_DEPTH {
        return Err(Error::invalid("pane tree is too deep", section.offset()));
    }
    let mut node = read_single(sections, pos)?;
    if sections
        .get(*pos)
        .is_some_and(|s| s.magic == CHILDREN_START)
    {
        let open = sections[*pos].offset();
        *pos += 1;
        loop {
            let Some(s) = sections.get(*pos) else {
                return Err(Error::invalid("children list has no end", open));
            };
            if s.magic == CHILDREN_END {
                *pos += 1;
                break;
            }
            if !is_pane(&s.magic) {
                return Err(Error::invalid(
                    "section inside a children list is not a pane",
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
    use crate::section::read_section_ref;
    use crate::{Endian, Reader};
    use alloc::vec;

    fn pane(name: &str, kind: PaneKind) -> Pane {
        Pane {
            flags: 1,
            origin: 4,
            alpha: 255,
            mag_flags: 0,
            name: FixedName::new(name).unwrap(),
            translate: Vec3::new(1.0, -2.0, 0.0),
            rotate: Vec3::new(0.0, 0.0, 90.0),
            scale: Vec2::new(1.0, 1.0),
            size: Vec2::new(32.0, 16.0),
            kind,
        }
    }

    fn quad() -> TexCoords {
        TexCoords {
            top_left: Vec2::new(0.0, 0.0),
            top_right: Vec2::new(1.0, 0.0),
            bottom_left: Vec2::new(0.0, 1.0),
            bottom_right: Vec2::new(1.0, 1.0),
        }
    }

    fn sample() -> PaneNode {
        let mut text = TextBox {
            buffer_size: 4,
            material: 1,
            font: 0,
            position: 4,
            alignment: 0,
            flags: 0,
            reserved: 0,
            top_color: Rgba::WHITE,
            bottom_color: Rgba::new(10, 20, 30, 40),
            font_size: Vec2::new(16.0, 16.0),
            char_space: 0.0,
            line_space: 2.0,
            text: vec![],
        };
        text.set_text("Hi!").unwrap();
        let window = Window {
            inflation: [1.0, 2.0, 3.0, 4.0],
            flags: 0,
            reserved: [0; 2],
            content: WindowContent {
                vertex_colors: [Rgba::WHITE; 4],
                material: 2,
                reserved: 0,
                tex_coords: vec![quad()],
            },
            frames: vec![
                WindowFrame {
                    material: 3,
                    flip: 0,
                    reserved: 0
                };
                4
            ],
        };
        let mut root = PaneNode::new(pane("RootPane", PaneKind::Null { extra: vec![] }));
        let mut pic = PaneNode::new(pane(
            "P_Pic",
            PaneKind::Picture(Picture {
                vertex_colors: [Rgba::WHITE, Rgba::WHITE, Rgba::TRANSPARENT, Rgba::WHITE],
                material: 0,
                reserved: 0,
                tex_coords: vec![quad(), quad()],
                extra: vec![],
            }),
        ));
        pic.children
            .push(PaneNode::new(pane("T_Text", PaneKind::Text(text))));
        root.children.push(pic);
        root.children
            .push(PaneNode::new(pane("W_Win", PaneKind::Window(window))));
        root.children.push(PaneNode::new(pane(
            "B_Hit",
            PaneKind::Bounding { extra: vec![] },
        )));
        root
    }

    fn write(node: &PaneNode, endian: Endian) -> (Vec<u8>, usize) {
        let mut out = SectionWriter::new(endian);
        node.write(&mut out).unwrap();
        (out.w.into_inner(), out.count)
    }

    fn read(bytes: &[u8], endian: Endian, count: usize) -> Result<PaneNode> {
        let mut r = Reader::new(bytes, endian);
        let sections: Vec<_> = (0..count)
            .map(|_| read_section_ref(&mut r).unwrap())
            .collect();
        let mut pos = 0;
        let node = PaneNode::read(&sections, &mut pos)?;
        assert_eq!(pos, count);
        Ok(node)
    }

    #[test]
    fn tree_round_trip() {
        for endian in [Endian::Little, Endian::Big] {
            let tree = sample();
            let (bytes, count) = write(&tree, endian);
            // root, pas1, pic1, pas1, txt1, pae1, wnd1, bnd1, pae1
            assert_eq!(count, 9);
            let back = read(&bytes, endian, count).unwrap();
            assert_eq!(back, tree);
            assert_eq!(write(&back, endian).0, bytes);
            let names: Vec<_> = back
                .iter()
                .map(|n| n.pane.name.to_str().into_owned())
                .collect();
            assert_eq!(names, ["RootPane", "P_Pic", "T_Text", "W_Win", "B_Hit"]);
            assert!(back.find("T_Text").is_some());
        }
    }

    #[test]
    fn text_layout() {
        let (bytes, _) = write(&sample(), Endian::Little);
        let at = bytes.windows(4).position(|w| w == b"txt1").unwrap();
        let body = &bytes[at + 8..];
        assert_eq!(&body[0x46..0x48], 8u16.to_le_bytes());
        assert_eq!(&body[0x50..0x54], 0x74u32.to_le_bytes());
        assert_eq!(&body[0x6c..0x74], [b'H', 0, b'i', 0, b'!', 0, 0, 0]);
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap());
        assert_eq!(size, 8 + 0x6c + 8);
        let PaneKind::Text(t) = &sample().children[0].children[0].pane.kind else {
            unreachable!()
        };
        assert_eq!(t.text_string(), "Hi!");
        assert_eq!(t.buffer_size, 8);
    }

    #[test]
    fn bad_trees_are_errors() {
        let (bytes, count) = write(&sample(), Endian::Little);
        // A children list cut before its end.
        assert!(read(&bytes, Endian::Little, count - 1).is_err());
        let mut r = Reader::new(&bytes, Endian::Little);
        let mut sections: Vec<_> = (0..count)
            .map(|_| read_section_ref(&mut r).unwrap())
            .collect();
        sections[2].magic = *b"zzz1";
        assert!(PaneNode::read(&sections, &mut 0).is_err());
        assert!(PaneNode::read(&sections, &mut 99).is_err());
    }

    #[test]
    fn deep_trees_are_errors() {
        let leaf = || PaneNode::new(pane("N", PaneKind::Null { extra: vec![] }));
        let mut node = leaf();
        for _ in 0..MAX_DEPTH + 2 {
            let mut parent = leaf();
            parent.children.push(node);
            node = parent;
        }
        let (bytes, count) = write(&node, Endian::Little);
        let err = read(&bytes, Endian::Little, count).unwrap_err();
        assert!(alloc::format!("{err}").contains("too deep"));
    }
}
