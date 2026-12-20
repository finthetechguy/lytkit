//! Every texture in the corpus decodes.

use lytkit_format::{Texture, TextureFormat};
use lytkit_testkit::{corpus_files, require_corpus};
use lytkit_texture::decode_texture;

#[test]
fn corpus_decode() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclim"]);
    assert!(!files.is_empty());
    let mut decoded = 0;
    let mut etc = 0;
    for file in &files {
        let tex = Texture::read(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        if matches!(tex.format, TextureFormat::Etc1 | TextureFormat::Etc1A4) {
            etc += 1;
        }
        let image = decode_texture(&tex).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert_eq!(
            image.pixels.len(),
            usize::from(tex.width) * usize::from(tex.height) * 4
        );
        decoded += 1;
    }
    println!("{decoded} textures decoded, {etc} of them ETC1");
}
