//! Unpacking then building every corpus archive gives back the same bytes.

use std::fs;
use std::path::PathBuf;

use lytkit_build::{Options, build, unpack};
use lytkit_testkit::{darc_archives, require_corpus};

#[test]
fn corpus_unpack_build_identity() {
    let dir = require_corpus!();
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("corpus_build");
    let archives = darc_archives(&dir);
    assert!(!archives.is_empty());
    for a in &archives {
        let name = a.path.display();
        let _ = fs::remove_dir_all(&out);
        unpack(&a.stored, &out).unwrap_or_else(|e| panic!("{name}: {e}"));
        let built = build(&out, Options::default().with_strict_size(true))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let raw = built.darc.write().unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(raw == a.darc, "{name}: the darc differs");
        assert!(built.data == a.stored, "{name}: the file differs");
    }
    fs::remove_dir_all(&out).unwrap();
    println!("{} archives", archives.len());
}
