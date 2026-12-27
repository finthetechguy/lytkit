//! Every Wii U corpus layout and animation round-trips through TOML with identical bytes.

use lytkit_convert::{bclan_to_toml, bclyt_to_toml, toml_to_bclan, toml_to_bclyt};
use lytkit_testkit::{require_corpus, visit_cafe};

#[test]
fn corpus_cafe_toml_round_trip() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut counts = [0; 2];
    visit_cafe(&root, |data| {
        let back = if data.starts_with(b"FLYT") {
            counts[0] += 1;
            toml_to_bclyt(&bclyt_to_toml(data).unwrap()).unwrap()
        } else if data.starts_with(b"FLAN") {
            counts[1] += 1;
            toml_to_bclan(&bclan_to_toml(data).unwrap()).unwrap()
        } else {
            return;
        };
        assert!(back == data, "bytes differ");
    });
    println!("{counts:?} layouts and animations round-tripped through TOML");
    assert!(counts.into_iter().all(|n| n > 0));
}
