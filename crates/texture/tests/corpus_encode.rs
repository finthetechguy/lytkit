//! Every corpus texture that is not ETC1 encodes back to its stored bytes.

use lytkit_format::{Texture, TextureFormat};
use lytkit_testkit::{corpus_files, require_corpus};
use lytkit_texture::{decode, decode_texture, encode};

#[test]
fn corpus_encode() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclim"]);
    assert!(!files.is_empty());
    let mut encoded = 0;
    for file in &files {
        let tex = Texture::read(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        if matches!(tex.format, TextureFormat::Etc1 | TextureFormat::Etc1A4) {
            continue;
        }
        let image = decode_texture(&tex).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        let stored = encode(&image, tex.format).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        let (w, h) = (usize::from(tex.width), usize::from(tex.height));
        assert!(
            decode(&stored, w, h, tex.format).unwrap() == image,
            "{}: decode after encode differs",
            file.label
        );
        assert!(stored == tex.data, "{}: encoded bytes differ", file.label);
        encoded += 1;
    }
    println!("{encoded} textures encoded");
}
