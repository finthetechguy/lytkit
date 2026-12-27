//! Bitmap fonts (`CFNT`, `FFNT`): font info, glyph sheets, glyph widths and character maps.
//!
//! The blocks are `FINF`, `TGLP`, then chains of `CWDH` and `CMAP` blocks. `FINF` points to the first
//! block of each kind, and each `CWDH` and `CMAP` points to the next one. Pointers aim at the block body,
//! just past its 8-byte header. A font loaded by the console's OS has every pointer moved by the same
//! amount, which [`Font::pointer_base`] keeps.

use alloc::vec::Vec;

use crate::common::{FileHeader, FileKind, Flavor};
use crate::error::{Context, Error, Result};
use crate::reader::Reader;
use crate::section::{RawSection, SectionRef, read_sections};
use crate::writer::{Slot, Writer};

/// File offset that glyph sheets start on a multiple of.
pub const SHEET_ALIGN: usize = 0x80;

/// A font file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Font {
    /// The file header.
    pub header: FileHeader,
    /// Amount added to every pointer: zero for a font file, the load address for a font taken from memory.
    pub pointer_base: u32,
    /// The blocks in file order.
    pub blocks: Vec<FontBlock>,
}

/// One block of a font.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontBlock {
    /// `FINF`.
    Info(FontInfo),
    /// `TGLP`.
    Glyphs(GlyphSheets),
    /// `CWDH`.
    Widths(WidthBlock),
    /// `CMAP`.
    Map(CharMap),
    /// A Wii U `FINF`.
    CafeInfo(CafeFontInfo),
    /// A Wii U `TGLP`.
    CafeGlyphs(CafeGlyphSheets),
    /// A block with no typed model.
    Raw(RawSection),
}

/// A Wii U `FINF` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CafeFontInfo {
    /// The shared fields, with the line feed limited to 255.
    pub info: FontInfo,
    /// Distance between lines, used unless `info.line_feed` was changed.
    pub line_feed: u16,
}

/// A Wii U `TGLP` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CafeGlyphSheets {
    /// The shared fields, with the baseline limited to 255.
    pub sheets: GlyphSheets,
    /// Baseline position inside a cell, used unless `sheets.baseline` was changed.
    pub baseline: u16,
    /// Sheet alignment in bytes.
    pub alignment: u16,
}

fn narrow(v: u16) -> u8 {
    u8::try_from(v).unwrap_or(u8::MAX)
}

fn widen(short: u8, full: u16) -> u16 {
    if narrow(full) == short {
        full
    } else {
        short.into()
    }
}

impl CafeFontInfo {
    /// Distance between lines.
    pub fn line_feed(&self) -> u16 {
        widen(self.info.line_feed, self.line_feed)
    }
}

impl CafeGlyphSheets {
    /// Baseline position inside a cell.
    pub fn baseline(&self) -> u16 {
        widen(self.sheets.baseline, self.baseline)
    }
}

/// Horizontal metrics of a glyph.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CharWidth {
    /// Space before the glyph.
    pub left: i8,
    /// Width of the glyph image.
    pub glyph_width: u8,
    /// How far the pen moves after the glyph.
    pub char_width: u8,
}

impl CharWidth {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(CharWidth {
            left: r.i8()?,
            glyph_width: r.u8()?,
            char_width: r.u8()?,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.i8(self.left);
        w.u8(self.glyph_width);
        w.u8(self.char_width);
    }
}

/// The `FINF` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontInfo {
    /// Font type.
    pub font_type: u8,
    /// Distance between lines.
    pub line_feed: u8,
    /// Glyph index to draw for characters the font does not have.
    pub alter_char_index: u16,
    /// Metrics for glyphs with no entry in a width block.
    pub default_width: CharWidth,
    /// Character encoding: 0 UTF-8, 1 UTF-16, 2 Shift JIS, 3 CP1252.
    pub encoding: u8,
    /// Font height.
    pub height: u8,
    /// Font width.
    pub width: u8,
    /// Distance from the top of a line to the baseline.
    pub ascent: u8,
    /// Byte after the ascent, normally zero.
    pub reserved: u8,
    /// Bytes past the known fields, from newer versions.
    pub extra: Vec<u8>,
}

/// The `TGLP` block: glyph cells laid out in a grid on one or more sheets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlyphSheets {
    /// Width of a glyph cell.
    pub cell_width: u8,
    /// Height of a glyph cell.
    pub cell_height: u8,
    /// Baseline position inside a cell.
    pub baseline: u8,
    /// Widest glyph.
    pub max_char_width: u8,
    /// Size of one sheet in bytes.
    pub sheet_size: u32,
    /// Number of sheets.
    pub sheet_count: u16,
    /// Pixel format of the sheets, numbered as the GPU numbers them.
    pub sheet_format: u16,
    /// Cells per row.
    pub columns: u16,
    /// Rows per sheet.
    pub rows: u16,
    /// Sheet width in pixels.
    pub sheet_width: u16,
    /// Sheet height in pixels.
    pub sheet_height: u16,
    /// The sheet bytes, every sheet in order.
    pub data: Vec<u8>,
}

/// A `CWDH` block: metrics for a range of glyph indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidthBlock {
    /// Glyph index of the first entry.
    pub first: u16,
    /// One entry per glyph index from `first`.
    pub widths: Vec<CharWidth>,
}

/// A `CMAP` block: glyph indices for a range of character codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharMap {
    /// First character code.
    pub code_begin: u16,
    /// Last character code.
    pub code_end: u16,
    /// Field after the method, normally zero.
    pub reserved: u16,
    /// How codes turn into glyph indices.
    pub mapping: Mapping,
}

/// How a character map turns codes into glyph indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mapping {
    /// Method 0: indices follow on from `first_index` in code order.
    Direct {
        /// Glyph index of `code_begin`.
        first_index: u16,
    },
    /// Method 1: one index per code from `code_begin` to `code_end`; `0xffff` means no glyph.
    Table(Vec<u16>),
    /// Method 2: a list of code and index pairs.
    Scan(Vec<(u16, u16)>),
}

/// The index that means a code has no glyph.
pub const NO_GLYPH: u16 = 0xffff;

impl CharMap {
    /// The glyph index for `code`, if this map has one.
    pub fn lookup(&self, code: u16) -> Option<u16> {
        if code < self.code_begin || code > self.code_end {
            return None;
        }
        let index = match &self.mapping {
            Mapping::Direct { first_index } => first_index.checked_add(code - self.code_begin)?,
            Mapping::Table(table) => *table.get(usize::from(code - self.code_begin))?,
            Mapping::Scan(pairs) => pairs.iter().find(|(c, _)| *c == code)?.1,
        };
        (index != NO_GLYPH).then_some(index)
    }
}

impl Font {
    /// Reads a font.
    pub fn read(data: &[u8]) -> Result<Font> {
        let magic = if data.starts_with(b"FFNT") {
            *b"FFNT"
        } else {
            FileKind::Font.magic(Flavor::Ctr)
        };
        let (header, sections) = read_sections(data, magic)?;
        let pointer_base = find_pointer_base(&sections)?;
        let mut blocks = Vec::with_capacity(sections.len());
        for s in &sections {
            let mut r = s.reader();
            let block = match &s.magic {
                b"FINF" if r.cafe.is_some() => {
                    FontBlock::CafeInfo(read_cafe_info(&mut r).context("FINF")?)
                }
                b"TGLP" if r.cafe.is_some() => {
                    FontBlock::CafeGlyphs(read_cafe_glyphs(s, pointer_base).context("TGLP")?)
                }
                b"FINF" => FontBlock::Info(read_info(&mut r).context("FINF")?),
                b"TGLP" => FontBlock::Glyphs(read_glyphs(s, pointer_base).context("TGLP")?),
                b"CWDH" => FontBlock::Widths(read_widths(&mut r).context("CWDH")?),
                b"CMAP" => FontBlock::Map(read_map(&mut r).context("CMAP")?),
                _ => FontBlock::Raw(s.to_raw()),
            };
            blocks.push(block);
        }
        Ok(Font {
            header,
            pointer_base,
            blocks,
        })
    }

    /// Writes the font, with every pointer rebuilt from the block order.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut w = Writer::new(self.header.endian);
        let slots = self.header.write(&mut w)?;
        let mut info_slots: Vec<[Slot; 3]> = Vec::new();
        let mut firsts: [Option<usize>; 3] = [None; 3];
        let mut chains: [Vec<(usize, Slot)>; 2] = [Vec::new(), Vec::new()];
        for (i, block) in self.blocks.iter().enumerate() {
            let start = w.pos();
            let magic = match block {
                FontBlock::Info(_) | FontBlock::CafeInfo(_) => *b"FINF",
                FontBlock::Glyphs(_) | FontBlock::CafeGlyphs(_) => *b"TGLP",
                FontBlock::Widths(_) => *b"CWDH",
                FontBlock::Map(_) => *b"CMAP",
                FontBlock::Raw(s) => s.magic,
            };
            w.bytes(&magic);
            let size = w.reserve_u32();
            let body = w.pos();
            match block {
                FontBlock::Info(v) => info_slots.push(write_info(&mut w, v, None)?),
                FontBlock::CafeInfo(v) => {
                    info_slots.push(write_info(&mut w, &v.info, Some(v.line_feed()))?);
                }
                FontBlock::Glyphs(v) => {
                    firsts[0].get_or_insert(body);
                    write_glyphs(&mut w, v, None, self.pointer_base).context(("block", i))?;
                }
                FontBlock::CafeGlyphs(v) => {
                    firsts[0].get_or_insert(body);
                    write_glyphs(&mut w, &v.sheets, Some(v), self.pointer_base)
                        .context(("block", i))?;
                }
                FontBlock::Widths(v) => {
                    firsts[1].get_or_insert(body);
                    let next = write_widths(&mut w, v).context(("block", i))?;
                    chains[0].push((body, next));
                }
                FontBlock::Map(v) => {
                    firsts[2].get_or_insert(body);
                    let next = write_map(&mut w, v).context(("block", i))?;
                    chains[1].push((body, next));
                }
                FontBlock::Raw(s) => w.bytes(&s.body),
            }
            w.patch_usize(size, w.pos() - start)?;
        }
        let pointer = |at: Option<usize>| -> Result<u32> {
            match at {
                None => Ok(0),
                Some(at) => u32::try_from(at)
                    .map(|at| at.wrapping_add(self.pointer_base))
                    .map_err(|_| Error::invalid("font is too large", at)),
            }
        };
        for info in info_slots {
            for (slot, first) in info.into_iter().zip(firsts) {
                w.patch_u32(slot, pointer(first)?)?;
            }
        }
        for chain in &chains {
            for (i, (_, slot)) in chain.iter().enumerate() {
                w.patch_u32(*slot, pointer(chain.get(i + 1).map(|c| c.0))?)?;
            }
        }
        let total = w.pos();
        FileHeader::finish(&mut w, slots, total, self.blocks.len())?;
        Ok(w.into_inner())
    }

    /// The `FINF` block.
    pub fn info(&self) -> Option<&FontInfo> {
        self.blocks.iter().find_map(|b| match b {
            FontBlock::Info(v) => Some(v),
            FontBlock::CafeInfo(v) => Some(&v.info),
            _ => None,
        })
    }

    /// The `TGLP` block.
    pub fn glyphs(&self) -> Option<&GlyphSheets> {
        self.blocks.iter().find_map(|b| match b {
            FontBlock::Glyphs(v) => Some(v),
            FontBlock::CafeGlyphs(v) => Some(&v.sheets),
            _ => None,
        })
    }

    /// Distance between lines, at full width for Wii U fonts.
    pub fn line_feed(&self) -> Option<u16> {
        self.blocks.iter().find_map(|b| match b {
            FontBlock::Info(v) => Some(v.line_feed.into()),
            FontBlock::CafeInfo(v) => Some(v.line_feed()),
            _ => None,
        })
    }

    /// Baseline position inside a glyph cell, at full width for Wii U fonts.
    pub fn baseline(&self) -> Option<u16> {
        self.blocks.iter().find_map(|b| match b {
            FontBlock::Glyphs(v) => Some(v.baseline.into()),
            FontBlock::CafeGlyphs(v) => Some(v.baseline()),
            _ => None,
        })
    }

    /// The Wii U `TGLP` block.
    pub fn cafe_glyphs(&self) -> Option<&CafeGlyphSheets> {
        self.blocks.iter().find_map(|b| match b {
            FontBlock::CafeGlyphs(v) => Some(v),
            _ => None,
        })
    }

    /// The glyph index for a character code, if the font has one.
    pub fn glyph_index(&self, code: u32) -> Option<u16> {
        let code = u16::try_from(code).ok()?;
        self.blocks.iter().find_map(|b| match b {
            FontBlock::Map(m) => m.lookup(code),
            _ => None,
        })
    }

    /// Metrics of a glyph index, falling back to the default width.
    pub fn char_width(&self, index: u16) -> CharWidth {
        self.blocks
            .iter()
            .find_map(|b| match b {
                FontBlock::Widths(v) if index >= v.first => {
                    v.widths.get(usize::from(index - v.first)).copied()
                }
                _ => None,
            })
            .or_else(|| self.info().map(|i| i.default_width))
            .unwrap_or_default()
    }
}

impl TryFrom<&[u8]> for Font {
    type Error = Error;

    fn try_from(data: &[u8]) -> Result<Font> {
        Font::read(data)
    }
}

// The FINF pointer to TGLP gives the bias, since TGLP's real place is known from the block walk.
fn find_pointer_base(sections: &[SectionRef<'_>]) -> Result<u32> {
    let Some(info) = sections.iter().find(|s| &s.magic == b"FINF") else {
        return Ok(0);
    };
    let Some(glyphs) = sections.iter().find(|s| &s.magic == b"TGLP") else {
        return Ok(0);
    };
    let pointer = info
        .reader()
        .peek_u32(if info.body.cafe.is_some() { 12 } else { 8 })
        .context("FINF")?;
    let body = u32::try_from(glyphs.body.base())
        .map_err(|_| Error::invalid("font is too large", glyphs.offset()))?;
    Ok(pointer.wrapping_sub(body))
}

fn read_cafe_info(r: &mut Reader<'_>) -> Result<CafeFontInfo> {
    let font_type = r.u8()?;
    let height = r.u8()?;
    let width = r.u8()?;
    let ascent = r.u8()?;
    let line_feed = r.u16()?;
    let alter_char_index = r.u16()?;
    let default_width = CharWidth::read(r)?;
    let encoding = r.u8()?;
    r.skip(12)?;
    Ok(CafeFontInfo {
        info: FontInfo {
            font_type,
            line_feed: narrow(line_feed),
            alter_char_index,
            default_width,
            encoding,
            height,
            width,
            ascent,
            reserved: 0,
            extra: r.rest().to_vec(),
        },
        line_feed,
    })
}

fn read_info(r: &mut Reader<'_>) -> Result<FontInfo> {
    let font_type = r.u8()?;
    let line_feed = r.u8()?;
    let alter_char_index = r.u16()?;
    let default_width = CharWidth::read(r)?;
    let encoding = r.u8()?;
    r.skip(12)?;
    Ok(FontInfo {
        font_type,
        line_feed,
        alter_char_index,
        default_width,
        encoding,
        height: r.u8()?,
        width: r.u8()?,
        ascent: r.u8()?,
        reserved: r.u8()?,
        extra: r.rest().to_vec(),
    })
}

fn check_console(w: &Writer, cafe: bool) -> Result<()> {
    if w.cafe.is_some() != cafe {
        return Err(Error::invalid(
            "font block does not match the header",
            w.pos(),
        ));
    }
    Ok(())
}

fn write_info(w: &mut Writer, v: &FontInfo, line_feed: Option<u16>) -> Result<[Slot; 3]> {
    check_console(w, line_feed.is_some())?;
    w.u8(v.font_type);
    if let Some(line_feed) = line_feed {
        w.bytes(&[v.height, v.width, v.ascent]);
        w.u16(line_feed);
    } else {
        w.u8(v.line_feed);
    }
    w.u16(v.alter_char_index);
    v.default_width.write(w);
    w.u8(v.encoding);
    let slots = [w.reserve_u32(), w.reserve_u32(), w.reserve_u32()];
    if line_feed.is_none() {
        w.bytes(&[v.height, v.width, v.ascent, v.reserved]);
    }
    w.bytes(&v.extra);
    Ok(slots)
}

fn read_cafe_glyphs(s: &SectionRef<'_>, base: u32) -> Result<CafeGlyphSheets> {
    let mut r = s.reader();
    let cell_width = r.u8()?;
    let cell_height = r.u8()?;
    let sheet_count = r.u8()?;
    let max_char_width = r.u8()?;
    let sheet_size = r.u32()?;
    let baseline = r.u16()?;
    let sheets = GlyphSheets {
        cell_width,
        cell_height,
        baseline: narrow(baseline),
        max_char_width,
        sheet_size,
        sheet_count: sheet_count.into(),
        ..Default::default()
    };
    let (sheets, pointer) = read_sheets(&mut r, s, base, sheets)?;
    let len = (sheet_size as usize).checked_mul(usize::from(sheet_count));
    if len != Some(sheets.data.len()) {
        return Err(r.invalid_at(4, "invalid sheet size"));
    }
    Ok(CafeGlyphSheets {
        sheets,
        baseline,
        alignment: if pointer.is_multiple_of(8192) {
            8192
        } else {
            128
        },
    })
}

fn read_glyphs(s: &SectionRef<'_>, base: u32) -> Result<GlyphSheets> {
    let mut r = s.reader();
    let sheets = GlyphSheets {
        cell_width: r.u8()?,
        cell_height: r.u8()?,
        baseline: r.u8()?,
        max_char_width: r.u8()?,
        sheet_size: r.u32()?,
        sheet_count: r.u16()?,
        ..Default::default()
    };
    Ok(read_sheets(&mut r, s, base, sheets)?.0)
}

// Reads the fields both consoles share, and returns the file offset of the sheets too.
fn read_sheets(
    r: &mut Reader<'_>,
    s: &SectionRef<'_>,
    base: u32,
    start: GlyphSheets,
) -> Result<(GlyphSheets, usize)> {
    let sheet_format = r.u16()?;
    let columns = r.u16()?;
    let rows = r.u16()?;
    let sheet_width = r.u16()?;
    let sheet_height = r.u16()?;
    let pointer_at = r.pos();
    let pointer = r.u32()?.wrapping_sub(base) as usize;
    let Some(at) = pointer
        .checked_sub(s.body.base())
        .filter(|&at| at >= r.pos())
    else {
        return Err(r.invalid_at(pointer_at, "sheet pointer is outside the block"));
    };
    let sheets = GlyphSheets {
        sheet_format,
        columns,
        rows,
        sheet_width,
        sheet_height,
        data: r.slice(at, r.len().saturating_sub(at))?.to_vec(),
        ..start
    };
    Ok((sheets, pointer))
}

fn write_glyphs(
    w: &mut Writer,
    v: &GlyphSheets,
    cafe: Option<&CafeGlyphSheets>,
    base: u32,
) -> Result<()> {
    check_console(w, cafe.is_some())?;
    w.u8(v.cell_width);
    w.u8(v.cell_height);
    if let Some(c) = cafe {
        w.u8(u8::try_from(v.sheet_count).map_err(|_| Error::invalid("too many sheets", w.pos()))?);
        w.u8(v.max_char_width);
        w.u32(v.sheet_size);
        w.u16(c.baseline());
    } else {
        w.u8(v.baseline);
        w.u8(v.max_char_width);
        w.u32(v.sheet_size);
        w.u16(v.sheet_count);
    }
    w.u16(v.sheet_format);
    w.u16(v.columns);
    w.u16(v.rows);
    w.u16(v.sheet_width);
    w.u16(v.sheet_height);
    let pointer = w.reserve_u32();
    w.align(if cafe.is_some_and(|c| c.alignment == 8192) {
        8192
    } else {
        SHEET_ALIGN
    });
    let at = u32::try_from(w.pos()).map_err(|_| Error::invalid("font is too large", w.pos()))?;
    w.patch_u32(pointer, at.wrapping_add(base))?;
    w.bytes(&v.data);
    Ok(())
}

fn read_widths(r: &mut Reader<'_>) -> Result<WidthBlock> {
    let first = r.u16()?;
    let last = r.u16()?;
    let _next = r.u32()?;
    let count = match (last as usize + 1).checked_sub(usize::from(first)) {
        Some(n) => n,
        None => return Err(r.invalid_at(0, "width range is reversed")),
    };
    let count = r.check_count(count, 3)?;
    let widths = (0..count)
        .map(|_| CharWidth::read(r))
        .collect::<Result<_>>()?;
    Ok(WidthBlock { first, widths })
}

fn write_widths(w: &mut Writer, v: &WidthBlock) -> Result<Slot> {
    let last = (usize::from(v.first) + v.widths.len())
        .checked_sub(1)
        .and_then(|l| u16::try_from(l).ok())
        .ok_or_else(|| Error::invalid("width range does not fit", w.pos()))?;
    w.u16(v.first);
    w.u16(last);
    let next = w.reserve_u32();
    v.widths.iter().for_each(|c| c.write(w));
    w.align(4);
    Ok(next)
}

fn read_map(r: &mut Reader<'_>) -> Result<CharMap> {
    let code_begin = r.u16()?;
    let code_end = r.u16()?;
    let method_at = r.pos();
    let method = r.u16()?;
    let reserved = r.u16()?;
    let _next = r.u32()?;
    let mapping = match method {
        0 => Mapping::Direct {
            first_index: r.u16()?,
        },
        1 => {
            let Some(count) = (usize::from(code_end) + 1).checked_sub(usize::from(code_begin))
            else {
                return Err(r.invalid_at(0, "code range is reversed"));
            };
            let count = r.check_count(count, 2)?;
            Mapping::Table((0..count).map(|_| r.u16()).collect::<Result<_>>()?)
        }
        2 => {
            let count = usize::from(r.u16()?);
            let count = r.check_count(count, 4)?;
            let mut pairs = Vec::with_capacity(count);
            for _ in 0..count {
                pairs.push((r.u16()?, r.u16()?));
            }
            Mapping::Scan(pairs)
        }
        _ => return Err(r.invalid_at(method_at, "unknown character map method")),
    };
    Ok(CharMap {
        code_begin,
        code_end,
        reserved,
        mapping,
    })
}

fn write_map(w: &mut Writer, v: &CharMap) -> Result<Slot> {
    w.u16(v.code_begin);
    w.u16(v.code_end);
    let method = match &v.mapping {
        Mapping::Direct { .. } => 0,
        Mapping::Table(_) => 1,
        Mapping::Scan(_) => 2,
    };
    w.u16(method);
    w.u16(v.reserved);
    let next = w.reserve_u32();
    match &v.mapping {
        Mapping::Direct { first_index } => w.u16(*first_index),
        Mapping::Table(table) => {
            let want = (usize::from(v.code_end) + 1).saturating_sub(usize::from(v.code_begin));
            if table.len() != want {
                return Err(Error::invalid(
                    "table length does not match the code range",
                    w.pos(),
                ));
            }
            table.iter().for_each(|&i| w.u16(i));
        }
        Mapping::Scan(pairs) => {
            let count = u16::try_from(pairs.len())
                .map_err(|_| Error::invalid("too many scan entries", w.pos()))?;
            w.u16(count);
            for &(code, index) in pairs {
                w.u16(code);
                w.u16(index);
            }
        }
    }
    w.align(4);
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Endian;
    use alloc::vec;

    fn sample(base: u32) -> Font {
        Font {
            header: FileHeader {
                magic: *b"CFNT",
                endian: Endian::Little,
                version: 0x0300_0000,
                reserved: 0,
                extra: vec![],
            },
            pointer_base: base,
            blocks: vec![
                FontBlock::Info(FontInfo {
                    font_type: 1,
                    line_feed: 16,
                    alter_char_index: 0,
                    default_width: CharWidth {
                        left: 0,
                        glyph_width: 15,
                        char_width: 15,
                    },
                    encoding: 1,
                    height: 16,
                    width: 16,
                    ascent: 13,
                    reserved: 0,
                    extra: vec![],
                }),
                FontBlock::Glyphs(GlyphSheets {
                    cell_width: 15,
                    cell_height: 17,
                    baseline: 13,
                    max_char_width: 14,
                    sheet_size: 0x40,
                    sheet_count: 2,
                    sheet_format: 0xb,
                    columns: 4,
                    rows: 3,
                    sheet_width: 64,
                    sheet_height: 64,
                    data: (0..0x80).map(|i| i as u8).collect(),
                }),
                FontBlock::Widths(WidthBlock {
                    first: 0,
                    widths: vec![
                        CharWidth {
                            left: -1,
                            glyph_width: 5,
                            char_width: 6,
                        };
                        3
                    ],
                }),
                FontBlock::Map(CharMap {
                    code_begin: 0x41,
                    code_end: 0x42,
                    reserved: 0,
                    mapping: Mapping::Direct { first_index: 1 },
                }),
                FontBlock::Map(CharMap {
                    code_begin: 0x61,
                    code_end: 0x63,
                    reserved: 0,
                    mapping: Mapping::Table(vec![0, NO_GLYPH, 2]),
                }),
                FontBlock::Map(CharMap {
                    code_begin: 0,
                    code_end: 0xffff,
                    reserved: 0,
                    mapping: Mapping::Scan(vec![(0x3042, 2)]),
                }),
            ],
        }
    }

    #[test]
    fn round_trip_and_pointers() {
        let font = sample(0);
        let bytes = font.write().unwrap();
        let back = Font::read(&bytes).unwrap();
        assert_eq!(back, font);
        assert_eq!(back.write().unwrap(), bytes);
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        // FINF points at the TGLP body, and TGLP points at sheets on a 0x80 boundary.
        let tglp = 0x14 + 0x20;
        assert_eq!(u32_at(0x14 + 8 + 8), tglp as u32 + 8);
        assert_eq!(u32_at(tglp + 8 + 0x14), 0x80);
        assert_eq!(&bytes[0x80..0x84], [0, 1, 2, 3]);
    }

    #[test]
    fn rebased_pointers_still_read() {
        let base = 0x1800_0000;
        let bytes = sample(base).write().unwrap();
        let back = Font::read(&bytes).unwrap();
        assert_eq!(back.pointer_base, base);
        assert_eq!(back, sample(base));
        assert_eq!(back.glyphs().unwrap().data.len(), 0x80);
    }

    #[test]
    fn every_info_block_gets_pointers() {
        let mut font = sample(0);
        let info = font.blocks[0].clone();
        font.blocks.push(info);
        let bytes = font.write().unwrap();
        let back = Font::read(&bytes).unwrap();
        assert_eq!(back.pointer_base, 0);
        assert_eq!(back.write().unwrap(), bytes);
    }

    #[test]
    fn glyph_lookup() {
        let font = sample(0);
        assert_eq!(font.glyph_index('A' as u32), Some(1));
        assert_eq!(font.glyph_index('B' as u32), Some(2));
        assert_eq!(font.glyph_index('a' as u32), Some(0));
        assert_eq!(font.glyph_index('b' as u32), None);
        assert_eq!(font.glyph_index(0x3042), Some(2));
        assert_eq!(font.glyph_index(0x1_0000), None);
        assert_eq!(font.char_width(2).char_width, 6);
        assert_eq!(font.char_width(9).char_width, 15);
    }

    #[test]
    fn bad_input_never_panics() {
        let bytes = sample(0).write().unwrap();
        for len in 0..bytes.len() {
            assert!(Font::read(&bytes[..len]).is_err());
        }
        for i in 0x14..0x100.min(bytes.len()) {
            for v in [0, 0x7f, 0xff] {
                let mut b = bytes.clone();
                b[i] = v;
                let _ = Font::read(&b);
            }
        }
    }
}
