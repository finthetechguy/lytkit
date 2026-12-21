//! Every non-ETC corpus texture round-trips through PNG with identical bytes and length.

use lytkit_convert::{bclim_to_png, replace_bclim};
use lytkit_format::{Texture, TextureFormat};
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_texture_png_round_trip() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclim"]);
    assert!(!files.is_empty());
    let mut replaced = 0;
    for file in &files {
        let tex = Texture::read(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        let png = bclim_to_png(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        if matches!(tex.format, TextureFormat::Etc1 | TextureFormat::Etc1A4) {
            continue;
        }
        let back =
            replace_bclim(&file.data, &png, None).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert_eq!(
            back.len(),
            file.data.len(),
            "{}: length changed",
            file.label
        );
        assert_eq!(back, file.data, "{}: bytes differ", file.label);
        replaced += 1;
    }
    println!("{replaced} textures round-tripped through PNG");
}
