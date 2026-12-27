#![no_main]

use libfuzzer_sys::fuzz_target;
use lytkit_format::{Font, Texture};
use lytkit_texture::gx2;

fuzz_target!(|data: &[u8]| {
    if let Ok(texture) = Texture::read(data) {
        if let Some(surface) = texture.gx2()
            && let Ok(image) = gx2::decode(&texture.data, texture.width, texture.height, surface)
        {
            assert_eq!(image.pixels.len(), image.width * image.height * 4);
        }
        return;
    }
    let Ok(font) = Font::read(data) else {
        return;
    };
    let Some(glyphs) = font.cafe_glyphs() else {
        return;
    };
    let size = glyphs.sheets.sheet_size.max(1) as usize;
    for (i, sheet) in glyphs.sheets.data.chunks(size).take(5).enumerate() {
        let _ = gx2::decode_sheet(sheet, glyphs, i);
    }
});
