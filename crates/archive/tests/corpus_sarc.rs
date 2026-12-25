//! Round trips for SARC archives and their Yaz0 wrappers.

use lytkit_archive::{Compression, Sarc};
use lytkit_testkit::{files_with_ext, require_corpus};

#[test]
fn corpus_sarc_identity() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let paths = files_with_ext(&root, &["arc", "sarc", "szs", "lyarc", "pack"]);
    assert!(!paths.is_empty());
    for path in paths {
        let bytes = std::fs::read(&path).unwrap();
        let archive =
            Sarc::read_container(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let raw = Compression::detect(&bytes).decode(&bytes).unwrap();
        assert!(archive.write().unwrap() == *raw, "{}", path.display());
        assert!(
            archive.write_container().unwrap() == bytes,
            "{}",
            path.display()
        );
    }
}
