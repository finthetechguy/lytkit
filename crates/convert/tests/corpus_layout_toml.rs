//! Every corpus layout round-trips through TOML with identical bytes.

use lytkit_convert::{bclyt_to_toml, toml_to_bclyt};
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_layout_toml_round_trip() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclyt"]);
    assert!(!files.is_empty());
    for file in &files {
        let text = bclyt_to_toml(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        let back = toml_to_bclyt(&text).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert_eq!(back, file.data, "{}: bytes differ", file.label);
    }
    println!("{} layouts round-tripped through TOML", files.len());
}
