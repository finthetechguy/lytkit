use lytkit_format::Font;
use lytkit_testkit::{require_corpus, visit_cafe};
#[test]
fn cafe_font_identity() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut count = 0;
    visit_cafe(&root, |data| {
        if data.starts_with(b"FFNT") {
            let font = Font::read(data).unwrap();
            let g = font.glyphs().unwrap();
            assert_eq!(
                g.data.len(),
                usize::from(g.sheet_count) * g.sheet_size as usize
            );
            assert!(font.write().unwrap() == data);
            count += 1;
        }
    });
    assert!(count > 0);
}
