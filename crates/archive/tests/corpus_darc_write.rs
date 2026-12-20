//! Every darc archive in the corpus writes back to the same bytes, and edits read back.

use lytkit_archive::Darc;
use lytkit_testkit::{darc_archives, require_corpus};

#[test]
fn corpus_darc_identity() {
    let dir = require_corpus!();
    let archives = darc_archives(&dir);
    assert!(!archives.is_empty());
    for a in &archives {
        let darc = Darc::read(&a.darc).unwrap_or_else(|e| panic!("{}: {e}", a.path.display()));
        let out = darc
            .write()
            .unwrap_or_else(|e| panic!("{}: {e}", a.path.display()));
        assert!(out == a.darc, "{}: write differs", a.path.display());
    }
    println!("{} archives", archives.len());
}

#[test]
fn corpus_darc_edits() {
    let dir = require_corpus!();
    for a in &darc_archives(&dir) {
        let mut darc = Darc::read(&a.darc).unwrap();
        let paths: Vec<String> = darc.files().into_iter().map(|(p, _)| p).collect();
        darc.add("lytkit/added.bin", vec![7; 9]).unwrap();
        if let Some(first) = paths.first() {
            darc.replace(first, b"replaced".to_vec()).unwrap();
        }
        if let Some(last) = paths.last().filter(|_| paths.len() > 1) {
            darc.remove(last).unwrap();
        }
        darc.rename("lytkit/added.bin", "renamed.bin").unwrap();
        let back = Darc::read(&darc.write().unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", a.path.display()));
        let contents = |d: &Darc| -> Vec<(String, Vec<u8>)> {
            d.files()
                .into_iter()
                .map(|(p, f)| (p, f.data.clone()))
                .collect()
        };
        assert_eq!(contents(&back), contents(&darc), "{}", a.path.display());
        assert_eq!(back.file("lytkit/renamed.bin").unwrap().data, [7; 9]);
    }
}
