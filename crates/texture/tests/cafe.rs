use lytkit_format::Texture;
use lytkit_testkit::{require_corpus, visit_cafe};
use lytkit_texture::decode_texture;
#[test]
fn cafe_images() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut count = 0;
    visit_cafe(&root, |data| {
        if data.len() >= 40 && data[data.len() - 40..].starts_with(b"FLIM") {
            let texture = Texture::read(data).unwrap();
            let image = decode_texture(&texture).unwrap();
            assert_eq!(
                image.pixels.len(),
                usize::from(texture.width) * usize::from(texture.height) * 4
            );
            count += 1;
        }
    });
    assert!(count > 0);
}

#[test]
fn narrow_bc4_digits() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut heights = std::collections::BTreeSet::new();
    visit_cafe(&root, |data| {
        if !data.starts_with(b"FFNT") {
            return;
        }
        let font = lytkit_format::Font::read(data).unwrap();
        let cafe = font.cafe_glyphs().unwrap();
        let g = &cafe.sheets;
        if g.sheet_width != 64 || g.sheet_format != 12 || font.glyph_index('0'.into()).is_none() {
            return;
        }
        heights.insert(g.sheet_height);
        let sheet = &g.data[..g.sheet_size as usize];
        let image = lytkit_texture::gx2::decode_sheet(sheet, cafe, 0).unwrap();
        assert!(lytkit_texture::gx2::decode_sheet(&sheet[..sheet.len() / 2], cafe, 0).is_err());
        let columns = usize::from(g.columns);
        let w = usize::from(g.cell_width) + 1;
        let h = usize::from(g.cell_height) + 1;
        for digit in '0'..='9' {
            let index = usize::from(font.glyph_index(digit.into()).unwrap());
            let left = index % columns * w + 1;
            let top = index / columns * h + 1;
            assert!(
                (top..top + h - 1).any(|y| (left..left + w - 1).any(|x| image.pixel(x, y)[3] > 0)),
                "empty digit {digit}"
            );
        }
    });
    assert!(heights.contains(&512) && heights.contains(&1024));
}

#[test]
fn cafe_fixtures_decode() {
    for (name, data) in lytkit_testkit::fixtures::all() {
        if name.ends_with(".bflim") {
            let texture = lytkit_format::Texture::read(&data).unwrap();
            let image = lytkit_texture::decode_texture(&texture).unwrap();
            assert_eq!((image.width, image.height), (32, 32), "{name}");
        }
    }
    let font = lytkit_testkit::fixtures::cafe_font();
    let glyphs = font.cafe_glyphs().unwrap();
    let size = glyphs.sheets.sheet_size as usize;
    for (i, sheet) in glyphs.sheets.data.chunks(size).enumerate() {
        lytkit_texture::gx2::decode_sheet(sheet, glyphs, i).unwrap();
    }
}
