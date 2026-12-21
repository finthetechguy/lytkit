//! Every corpus animation round-trips through TOML with identical bytes.

use lytkit_convert::{bclan_to_toml, toml_to_bclan};
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_animation_toml_round_trip() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclan"]);
    assert!(!files.is_empty());
    for file in &files {
        let text = bclan_to_toml(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        let back = toml_to_bclan(&text).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert_eq!(back, file.data, "{}: bytes differ", file.label);
    }
    println!("{} animations round-tripped through TOML", files.len());
}
