//! Every font in the corpus reads and writes back to the same bytes.

use lytkit_format::Font;
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_font_identity() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bcfnt"]);
    assert!(!files.is_empty());
    for file in &files {
        let font = Font::read(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert!(font.info().is_some(), "{}: no FINF", file.label);
        assert!(font.glyphs().is_some(), "{}: no TGLP", file.label);
        let out = font
            .write()
            .unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert!(out == file.data, "{}: write differs", file.label);
    }
    println!("{} fonts", files.len());
}
