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
