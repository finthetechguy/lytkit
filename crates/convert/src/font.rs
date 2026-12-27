//! Export CFNT and FFNT bitmap font sheets to PNG and a character list.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use lytkit_format::Font;
use lytkit_format::font::{FontBlock, Mapping, NO_GLYPH};
use lytkit_texture::{decode, gpu_format};

use crate::Error;
use crate::texture::encode_png;

/// A character entry exported from a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct FontChar {
    /// Character code point.
    pub code: u32,
    /// Glyph index in the font sheets.
    pub glyph: u16,
    /// Space before the glyph.
    pub left: i8,
    /// Width of the glyph image.
    pub glyph_width: u8,
    /// Advance width after the glyph.
    pub char_width: u8,
}

/// Decoded glyph sheet PNGs and character metrics for a font.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FontExport {
    /// Each glyph sheet encoded as PNG bytes, in sheet order.
    pub sheets: Vec<Vec<u8>>,
    /// Mapped characters with their widths, sorted by character code.
    pub chars: Vec<FontChar>,
}

/// Decodes a font's glyph sheets to PNG bytes and collects its character list.
pub fn font_to_pngs(font: &Font) -> Result<FontExport, Error> {
    let glyphs = font
        .glyphs()
        .ok_or_else(|| Error::InvalidFont("missing TGLP block".into()))?;
    let width = usize::from(glyphs.sheet_width);
    let height = usize::from(glyphs.sheet_height);
    let sheet_size = glyphs.sheet_size as usize;
    let count = usize::from(glyphs.sheet_count);

    let mut sheets = Vec::with_capacity(count);
    for i in 0..count {
        let start = i
            .checked_mul(sheet_size)
            .ok_or(Error::InvalidSize { width, height })?;
        let end = start
            .checked_add(sheet_size)
            .ok_or(Error::InvalidSize { width, height })?;
        let data = glyphs.data.get(start..end).ok_or(Error::ShortImage {
            need: end,
            have: glyphs.data.len(),
        })?;
        let image = if let Some(cafe) = font.cafe_glyphs() {
            lytkit_texture::gx2::decode_sheet(data, cafe, i)?
        } else {
            decode(data, width, height, gpu_format(glyphs.sheet_format))?
        };
        sheets.push(encode_png(&image)?);
    }

    let mut map: BTreeMap<u16, u16> = BTreeMap::new();
    for block in &font.blocks {
        let FontBlock::Map(cm) = block else {
            continue;
        };
        match &cm.mapping {
            Mapping::Direct { first_index } => {
                for code in cm.code_begin..=cm.code_end {
                    let Some(glyph) = first_index.checked_add(code - cm.code_begin) else {
                        continue;
                    };
                    if glyph != NO_GLYPH {
                        map.entry(code).or_insert(glyph);
                    }
                }
            }
            Mapping::Table(table) => {
                for (offset, &glyph) in table.iter().enumerate() {
                    if glyph == NO_GLYPH {
                        continue;
                    }
                    let Ok(offset) = u16::try_from(offset) else {
                        break;
                    };
                    let Some(code) = cm.code_begin.checked_add(offset) else {
                        break;
                    };
                    if code <= cm.code_end {
                        map.entry(code).or_insert(glyph);
                    }
                }
            }
            Mapping::Scan(pairs) => {
                for &(code, glyph) in pairs {
                    if glyph != NO_GLYPH && code >= cm.code_begin && code <= cm.code_end {
                        map.entry(code).or_insert(glyph);
                    }
                }
            }
        }
    }

    let chars = map
        .into_iter()
        .map(|(code, glyph)| {
            let w = font.char_width(glyph);
            FontChar {
                code: u32::from(code),
                glyph,
                left: w.left,
                glyph_width: w.glyph_width,
                char_width: w.char_width,
            }
        })
        .collect();

    Ok(FontExport { sheets, chars })
}

/// Reads a BCFNT file, decodes its glyph sheets to PNG bytes, and collects its character list.
pub fn bcfnt_to_pngs(data: &[u8]) -> Result<FontExport, Error> {
    let font = Font::read(data)?;
    font_to_pngs(&font)
}

/// Formats a character list as a tab-separated table with header.
pub fn format_char_list(chars: &[FontChar]) -> String {
    let mut out = String::from("code\tchar\tglyph\tleft\tglyph_width\tchar_width\n");
    for c in chars {
        let ch = char::from_u32(c.code)
            .filter(|ch| !ch.is_control() && *ch != '\t' && *ch != '\n' && *ch != '\r');
        let _ = write!(out, "U+{:04X}\t", c.code);
        if let Some(ch) = ch {
            out.push(ch);
        }
        let _ = writeln!(
            out,
            "\t{}\t{}\t{}\t{}",
            c.glyph, c.left, c.glyph_width, c.char_width
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture::decode_png;
    use lytkit_testkit::fixtures;

    #[test]
    fn exports_synthetic_font_sheets_and_chars() {
        let mut font = fixtures::font();
        for block in &mut font.blocks {
            if let FontBlock::Glyphs(g) = block {
                g.sheet_size = 0x200;
                g.data = (0..0x200).map(|i| (i * 13 % 256) as u8).collect();
            }
        }
        let export = font_to_pngs(&font).unwrap();
        assert_eq!(export.sheets.len(), 1);
        let img = decode_png(&export.sheets[0]).unwrap();
        assert_eq!((img.width, img.height), (32, 32));
        // 10 digits + A, B, D + space + U+3042.
        assert_eq!(export.chars.len(), 15);
        assert!(export.chars.iter().all(|c| c.code != u32::from('C')));

        let zero = export
            .chars
            .iter()
            .find(|c| c.code == u32::from('0'))
            .unwrap();
        assert_eq!(zero.glyph, 0);
        assert_eq!((zero.left, zero.glyph_width, zero.char_width), (0, 4, 5));

        let table = format_char_list(&export.chars);
        let lines: Vec<_> = table.lines().collect();
        assert_eq!(lines.len(), 16);
        assert_eq!(lines[0], "code\tchar\tglyph\tleft\tglyph_width\tchar_width");
        assert!(lines.contains(&"U+0041\tA\t10\t0\t6\t7"));
        assert!(lines.contains(&"U+3042\t\u{3042}\t14\t0\t6\t7"));
    }
}
