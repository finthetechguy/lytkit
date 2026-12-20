//! Every layout in the corpus reads and writes back to the same bytes.

use lytkit_format::layout::RawLayout;
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_layout_raw_round_trip() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclyt"]);
    assert!(!files.is_empty());
    for file in &files {
        let raw = RawLayout::read(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        let out = raw
            .write()
            .unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert!(out == file.data, "{}: raw write differs", file.label);
    }
    println!("{} layouts", files.len());
}
