//! Every texture in the corpus reads, has the size its format calls for, and writes back to the same bytes.

use lytkit_format::Texture;
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_texture_identity() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclim"]);
    assert!(!files.is_empty());
    for file in &files {
        let tex = Texture::read(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert!(
            tex.size_matches_format(),
            "{}: {}x{} {:?} has {} bytes, expected {:?}",
            file.label,
            tex.width,
            tex.height,
            tex.format,
            tex.data.len(),
            tex.expected_data_size()
        );
        let out = tex
            .write()
            .unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert!(out == file.data, "{}: write differs", file.label);
    }
    println!("{} textures", files.len());
}
