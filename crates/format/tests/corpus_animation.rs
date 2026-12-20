//! Every animation in the corpus reads and writes back to the same bytes.

use lytkit_format::Animation;
use lytkit_format::animation::AnimBlock;
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_animation_identity() {
    let dir = require_corpus!();
    let files = corpus_files(&dir, &["bclan"]);
    assert!(!files.is_empty());
    let (mut tracks, mut raw) = (0, 0);
    for file in &files {
        let anim = Animation::read(&file.data).unwrap_or_else(|e| panic!("{}: {e}", file.label));
        for block in &anim.blocks {
            match block {
                AnimBlock::Info(info) => {
                    tracks += info
                        .entries
                        .iter()
                        .flat_map(|e| &e.tags)
                        .map(|t| t.tracks.len())
                        .sum::<usize>()
                }
                AnimBlock::Raw(_) => raw += 1,
                AnimBlock::Tag(_) => {}
            }
        }
        let out = anim
            .write()
            .unwrap_or_else(|e| panic!("{}: {e}", file.label));
        assert!(out == file.data, "{}: typed write differs", file.label);
    }
    println!(
        "{} animations, {tracks} tracks, {raw} raw sections",
        files.len()
    );
}
