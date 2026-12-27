//! Wii U corpus textures keep their size and layout through PNG, and uncompressed ones their pixels.

use lytkit_convert::{bclim_to_png, pixel_format, replace_bclim};
use lytkit_format::{Texture, TextureFormat};
use lytkit_testkit::{require_corpus, visit_cafe};

#[test]
fn corpus_cafe_png_round_trip() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut seen = std::collections::HashMap::new();
    visit_cafe(&root, |data| {
        if data.len() < 40 || !data[data.len() - 40..].starts_with(b"FLIM") {
            return;
        }
        let old = Texture::read(data).unwrap();
        let count = seen.entry(old.format).or_insert(0);
        *count += 1;
        // A few textures of each layout are enough.
        if *count > 3 {
            return;
        }
        let png = bclim_to_png(data).unwrap();
        let new = Texture::read(&replace_bclim(data, &png, None).unwrap()).unwrap();
        assert_eq!(new.header, old.header);
        assert_eq!(new.format, old.format);
        assert_eq!((new.width, new.height), (old.width, old.height));
        assert_eq!(new.data.len(), old.data.len());
        if !matches!(pixel_format(&old), TextureFormat::Other(12..=17 | 21..=23)) {
            assert!(bclim_to_png(&new.write().unwrap()).unwrap() == png);
        }
    });
    assert!(!seen.is_empty());
}
