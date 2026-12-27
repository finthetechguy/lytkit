//! Text boxes: their run-time state, and where each glyph goes.
//!
//! The font is scaled so its nominal size becomes the box's font size. Each glyph moves the pen by its
//! advance times the scale, plus the character spacing. Lines step by the line feed times the scale, plus
//! the line spacing. The block of lines is placed in the pane by the text position, and each line is
//! aligned inside the block. Centring rounds the half size up to a whole unit; other placements keep
//! fractions. A line wider than the pane breaks between characters.

use alloc::string::String;
use alloc::vec::Vec;

use lytkit_format::Vec2;
use lytkit_format::font::{CharWidth, Font};
use lytkit_format::layout::TextBox;

use crate::layout::{Horizontal, Vertical, top_left};

/// How each line sits inside the text block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineAlignment {
    /// Follows the horizontal text position.
    Position,
    /// Left.
    Left,
    /// Centre.
    Center,
    /// Right.
    Right,
}

impl LineAlignment {
    /// The alignment for a stored value; unknown values follow the position.
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => LineAlignment::Left,
            2 => LineAlignment::Center,
            3 => LineAlignment::Right,
            _ => LineAlignment::Position,
        }
    }
}

/// The run-time state of a text box. Its colours are the pane's corner colours.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TextState {
    /// The text as UTF-16 units, without a trailing zero.
    pub text: Vec<u16>,
    /// Index into the layout's font list.
    pub font: usize,
    /// Glyph width and height.
    pub font_size: Vec2,
    /// Space between characters.
    pub char_space: f32,
    /// Space between lines.
    pub line_space: f32,
    /// Where the block sits across the pane.
    pub position_x: Horizontal,
    /// Where the block sits along the pane.
    pub position_y: Vertical,
    /// How each line sits inside the block.
    pub line_alignment: LineAlignment,
    /// Squeezes a block wider than the pane so it fits, in place of wrapping. Off unless the host sets
    /// it.
    pub shrink_to_fit: bool,
}

impl TextState {
    /// The state a text box starts with.
    pub fn new(file: &TextBox) -> Self {
        let end = file
            .text
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(file.text.len());
        TextState {
            text: file.text[..end].to_vec(),
            font: usize::from(file.font),
            font_size: file.font_size,
            char_space: file.char_space,
            line_space: file.line_space,
            position_x: Horizontal::from_packed(file.position),
            position_y: Vertical::from_packed(file.position),
            line_alignment: LineAlignment::from_u8(file.alignment),
            shrink_to_fit: false,
        }
    }

    /// Replaces the text.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.encode_utf16().collect();
    }

    /// Replaces the text with UTF-16 units.
    pub fn set_text_utf16(&mut self, text: &[u16]) {
        self.text = text.to_vec();
    }

    /// The text, with bad units replaced.
    pub fn text_string(&self) -> String {
        char::decode_utf16(self.text.iter().copied())
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    }
}

/// Everything that places a text box's glyphs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextParams {
    /// Width and height of the pane.
    pub pane_size: Vec2,
    /// Where the pane's origin sits across it.
    pub origin_x: Horizontal,
    /// Where the pane's origin sits along it.
    pub origin_y: Vertical,
    /// Where the block sits across the pane.
    pub position_x: Horizontal,
    /// Where the block sits along the pane.
    pub position_y: Vertical,
    /// How each line sits inside the block.
    pub line_alignment: LineAlignment,
    /// Glyph width and height.
    pub font_size: Vec2,
    /// Space between characters.
    pub char_space: f32,
    /// Space between lines.
    pub line_space: f32,
    /// Squeezes a block wider than the pane so it fits, in place of wrapping.
    pub shrink_to_fit: bool,
}

/// A glyph's place in its pane and on its sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct GlyphQuad {
    /// Index of the glyph sheet.
    pub sheet: usize,
    /// Left edge, in pane space with Y up.
    pub left: f32,
    /// Top edge.
    pub top: f32,
    /// Right edge.
    pub right: f32,
    /// Bottom edge.
    pub bottom: f32,
    /// Sheet coordinates of the top left corner, with v going down.
    pub u0: f32,
    /// Top edge on the sheet.
    pub v0: f32,
    /// Right edge on the sheet.
    pub u1: f32,
    /// Bottom edge on the sheet.
    pub v1: f32,
}

/// Where a glyph is in a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Glyph {
    /// Index of the glyph sheet.
    pub sheet: usize,
    /// Texel column of the glyph cell, inside its one-texel border.
    pub cell_x: u32,
    /// Texel row of the glyph cell.
    pub cell_y: u32,
    /// Ink offset, ink width and advance.
    pub width: CharWidth,
}

/// The glyph for a UTF-16 unit, falling back to the font's alternate glyph.
pub fn find_glyph(font: &Font, code: u16) -> Option<Glyph> {
    let info = font.info()?;
    let sheets = font.glyphs()?;
    let index = font
        .glyph_index(u32::from(code))
        .or((info.alter_char_index != lytkit_format::font::NO_GLYPH)
            .then_some(info.alter_char_index))?;
    let per_sheet = u32::from(sheets.columns) * u32::from(sheets.rows);
    if per_sheet == 0 {
        return None;
    }
    let index32 = u32::from(index);
    let cell = index32 % per_sheet;
    let sheet = (index32 / per_sheet) as usize;
    if sheet >= usize::from(sheets.sheet_count) {
        return None;
    }
    let columns = u32::from(sheets.columns);
    Some(Glyph {
        sheet,
        cell_x: cell % columns * (u32::from(sheets.cell_width) + 1) + 1,
        cell_y: cell / columns * (u32::from(sheets.cell_height) + 1) + 1,
        width: font.char_width(index),
    })
}

/// Places the glyphs of `text` in its pane. Units below 0x20 other than `\n` are skipped, and so are
/// characters the font has no glyph for.
pub fn layout_text(font: &Font, text: &[u16], params: &TextParams) -> Vec<GlyphQuad> {
    let mut out = Vec::new();
    let (Some(info), Some(sheets)) = (font.info(), font.glyphs()) else {
        return out;
    };
    if text.is_empty() {
        return out;
    }
    let (font_w, font_h) = (f32::from(info.width), f32::from(info.height));
    let mut sx = if info.width > 0 {
        params.font_size.x / font_w
    } else {
        1.0
    };
    let mut char_space = params.char_space;
    let sy = if info.height > 0 {
        params.font_size.y / font_h
    } else {
        1.0
    };
    let line_height = f32::from(font.line_feed().unwrap_or_default()) * sy + params.line_space;
    let cell_height = f32::from(sheets.cell_height) * sy;

    // Each line keeps at least one glyph, however narrow the pane.
    let limit = (!params.shrink_to_fit).then_some(params.pane_size.x);
    let mut lines: Vec<Vec<Glyph>> = Vec::new();
    let mut widths: Vec<f32> = Vec::new();
    for units in text.split(|&u| u == u16::from(b'\n')) {
        let mut line = Vec::new();
        let mut width = 0.0;
        for g in units
            .iter()
            .filter(|&&u| u >= 0x20)
            .filter_map(|&u| find_glyph(font, u))
        {
            let advance = f32::from(g.width.char_width) * sx;
            if !line.is_empty() {
                let longer = width + char_space + advance;
                if limit.is_none_or(|limit| longer <= limit) {
                    width = longer;
                    line.push(g);
                    continue;
                }
                lines.push(core::mem::take(&mut line));
                widths.push(width);
            }
            width = advance;
            line.push(g);
        }
        lines.push(line);
        widths.push(width);
    }
    let mut block_width = widths.iter().copied().fold(0.0, f32::max);
    let pane = params.pane_size;
    if params.shrink_to_fit && block_width > pane.x && pane.x > 0.0 {
        let fit = pane.x / block_width;
        sx *= fit;
        char_space *= fit;
        for w in &mut widths {
            *w *= fit;
        }
        block_width = pane.x;
    }
    let block_height = (lines.len() - 1) as f32 * line_height + font_h * sy;

    let corner = top_left(params.origin_x, params.origin_y, pane);
    let (left, top) = (corner.x, corner.y);
    let (right, bottom) = (left + pane.x, top - pane.y);
    let block_left = match params.position_x {
        Horizontal::Left => left,
        Horizontal::Center => (left + right) / 2.0 - half_up(block_width),
        Horizontal::Right => right - block_width,
    };
    let block_top = match params.position_y {
        Vertical::Top => top,
        Vertical::Center => (top + bottom) / 2.0 + half_up(block_height),
        Vertical::Bottom => bottom + block_height,
    };
    let alignment = match params.line_alignment {
        LineAlignment::Position => match params.position_x {
            Horizontal::Left => LineAlignment::Left,
            Horizontal::Center => LineAlignment::Center,
            Horizontal::Right => LineAlignment::Right,
        },
        a => a,
    };

    let ascent_offset =
        (f32::from(info.ascent) - f32::from(font.baseline().unwrap_or_default())) * sy;
    let sheet_w = f32::from(sheets.sheet_width);
    let sheet_h = f32::from(sheets.sheet_height);
    for (i, line) in lines.into_iter().enumerate() {
        let mut pen = match alignment {
            LineAlignment::Left | LineAlignment::Position => block_left,
            LineAlignment::Center => block_left + half_up(block_width) - half_up(widths[i]),
            LineAlignment::Right => block_left + block_width - widths[i],
        };
        let cell_top = block_top - i as f32 * line_height - ascent_offset;
        for g in line {
            if g.width.glyph_width > 0 {
                let l = pen + f32::from(g.width.left) * sx;
                out.push(GlyphQuad {
                    sheet: g.sheet,
                    left: l,
                    right: l + f32::from(g.width.glyph_width) * sx,
                    top: cell_top,
                    bottom: cell_top - cell_height,
                    u0: g.cell_x as f32 / sheet_w,
                    u1: (g.cell_x + u32::from(g.width.glyph_width)) as f32 / sheet_w,
                    v0: g.cell_y as f32 / sheet_h,
                    v1: (g.cell_y + u32::from(sheets.cell_height)) as f32 / sheet_h,
                });
            }
            pen += f32::from(g.width.char_width) * sx + char_space;
        }
    }
    out
}

/// Half of `size`, rounded up to a whole unit.
fn half_up(size: f32) -> f32 {
    libm::ceilf(size / 2.0 - 1e-3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_testkit::fixtures;

    fn font() -> Font {
        fixtures::font()
    }

    fn params(position: (Horizontal, Vertical)) -> TextParams {
        let info = font().info().cloned().unwrap();
        TextParams {
            pane_size: Vec2::new(200.0, 100.0),
            origin_x: Horizontal::Center,
            origin_y: Vertical::Center,
            position_x: position.0,
            position_y: position.1,
            line_alignment: LineAlignment::Position,
            font_size: Vec2::new(f32::from(info.width), f32::from(info.height)),
            char_space: 0.0,
            line_space: 0.0,
            shrink_to_fit: false,
        }
    }

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// A character the font has a glyph for, and its advance.
    fn known_char(font: &Font) -> (u16, f32) {
        let code = (0x20u16..0x7f)
            .find(|&c| {
                font.glyph_index(u32::from(c))
                    .is_some_and(|i| font.char_width(i).glyph_width > 0)
            })
            .unwrap();
        let g = find_glyph(font, code).unwrap();
        (code, f32::from(g.width.char_width))
    }

    #[test]
    fn left_top_keeps_the_corner() {
        let font = font();
        let (c, advance) = known_char(&font);
        let quads = layout_text(&font, &[c, c], &params((Horizontal::Left, Vertical::Top)));
        assert_eq!(quads.len(), 2);
        let info = font.info().unwrap();
        let sheets = font.glyphs().unwrap();
        let w = find_glyph(&font, c).unwrap().width;
        assert_eq!(quads[0].left, -100.0 + f32::from(w.left));
        assert_eq!(quads[1].left - quads[0].left, advance);
        assert_eq!(
            quads[0].top,
            50.0 - (f32::from(info.ascent) - f32::from(sheets.baseline))
        );
        assert_eq!(
            quads[0].top - quads[0].bottom,
            f32::from(sheets.cell_height)
        );
    }

    #[test]
    fn centring_rounds_half_up() {
        let font = font();
        let (c, advance) = known_char(&font);
        let mut p = params((Horizontal::Center, Vertical::Center));
        p.char_space = 0.5;
        let quads = layout_text(&font, &[c, c, c], &p);
        let w = find_glyph(&font, c).unwrap().width;
        let width = advance * 3.0 + 1.0;
        assert_eq!(quads[0].left, -half_up(width) + f32::from(w.left));
        assert_eq!(half_up(7.0), 4.0);
        assert_eq!(half_up(8.0), 4.0);
        assert_eq!(half_up(8.001), 4.0);
    }

    #[test]
    fn lines_and_control_characters() {
        let font = font();
        let (c, _) = known_char(&font);
        let info = font.info().unwrap();
        let mut p = params((Horizontal::Left, Vertical::Top));
        p.line_space = 3.0;
        let text = [c, 0x01, u16::from(b'\n'), 0x09, c];
        let quads = layout_text(&font, &text, &p);
        assert_eq!(quads.len(), 2);
        assert_eq!(quads[0].left, quads[1].left, "control units take no room");
        assert_eq!(quads[0].top - quads[1].top, f32::from(info.line_feed) + 3.0);
    }

    #[test]
    fn right_alignment_and_shrink() {
        let font = font();
        let (c, advance) = known_char(&font);
        let w = find_glyph(&font, c).unwrap().width;
        let mut p = params((Horizontal::Right, Vertical::Bottom));
        let quads = layout_text(&font, &[c], &p);
        assert_eq!(quads[0].left, 100.0 - advance + f32::from(w.left));

        p.pane_size.x = advance;
        p.shrink_to_fit = true;
        let line = [c; 4];
        let quads = layout_text(&font, &line, &p);
        let last = quads.last().unwrap();
        let first = quads.first().unwrap();
        assert!((last.left - first.left - 3.0 * advance / 4.0).abs() < 1e-4);
        assert_eq!(first.top - first.bottom, quads[0].top - quads[0].bottom);
    }

    #[test]
    fn wraps_between_characters() {
        let font = font();
        let (c, advance) = known_char(&font);
        let mut p = params((Horizontal::Left, Vertical::Top));
        p.char_space = 1.0;
        let tops = |p: &TextParams, n: usize| -> Vec<f32> {
            layout_text(&font, &alloc::vec![c; n], p)
                .iter()
                .map(|q| q.top)
                .collect()
        };

        p.pane_size.x = 2.0 * advance + 1.0;
        let top = tops(&p, 5);
        assert!(top[0] == top[1] && top[1] > top[2], "an exact fit stays");
        assert!(top[2] == top[3] && top[3] > top[4]);

        p.pane_size.x -= 0.5;
        let top = tops(&p, 2);
        assert!(top[0] > top[1]);

        p.pane_size.x = 0.0;
        let top = tops(&p, 2);
        let info = font.info().unwrap();
        assert_eq!(top[0] - top[1], f32::from(info.line_feed), "one per line");
    }

    #[test]
    fn state_from_the_file() {
        let file = fixtures::layout();
        let node = file.pane("T_Text").unwrap();
        let lytkit_format::layout::PaneKind::Text(t) = &node.pane.kind else {
            panic!("text box");
        };
        let mut state = TextState::new(t);
        assert_eq!(state.text_string(), "Hello, lytkit!");
        assert_eq!(state.line_alignment, LineAlignment::Position);
        assert_eq!(
            (state.position_x, state.position_y),
            (Horizontal::Center, Vertical::Center)
        );
        state.set_text("A\u{e000}");
        assert_eq!(state.text, [0x41, 0xe000]);
        state.set_text_utf16(&units("x"));
        assert_eq!(state.text_string(), "x");
    }

    #[test]
    fn missing_glyphs_use_the_alternate() {
        let font = font();
        let alt = font.info().unwrap().alter_char_index;
        let missing = (0x100u16..0xffff)
            .find(|&c| font.glyph_index(u32::from(c)).is_none())
            .unwrap();
        let g = find_glyph(&font, missing);
        assert_eq!(g.is_some(), alt != lytkit_format::font::NO_GLYPH);
    }
}
