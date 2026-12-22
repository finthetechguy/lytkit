//! Every corpus archive unpacks into a project that loads.

use std::fs;
use std::path::PathBuf;

use lytkit_build::{MANIFEST_NAME, Manifest, unpack};
use lytkit_testkit::{darc_archives, require_corpus};

#[test]
fn corpus_unpack() {
    let dir = require_corpus!();
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("corpus_unpack");
    let archives = darc_archives(&dir);
    assert!(!archives.is_empty());
    for a in &archives {
        let _ = fs::remove_dir_all(&out);
        unpack(&a.stored, &out).unwrap_or_else(|e| panic!("{}: {e}", a.path.display()));
        Manifest::load(&out.join(MANIFEST_NAME))
            .unwrap_or_else(|e| panic!("{}: {e}", a.path.display()));
    }
    fs::remove_dir_all(&out).unwrap();
    println!("{} archives", archives.len());
}
