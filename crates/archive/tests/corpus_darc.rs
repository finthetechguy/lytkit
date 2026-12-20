//! Every darc in the corpus reads, raw or inside LZ11 data.

use lytkit_archive::darc::{self, Darc};
use lytkit_archive::lz11;
use lytkit_testkit::{archives, require_corpus};

#[test]
fn corpus_darc_reads() {
    let dir = require_corpus!();
    let (mut read, mut files, mut skipped) = (0, 0, 0);
    for path in archives(&dir) {
        let bytes = std::fs::read(&path).unwrap();
        let raw = if lz11::is_lz11(&bytes) {
            lz11::decode(&bytes).unwrap()
        } else {
            bytes
        };
        if !darc::is_darc(&raw) {
            skipped += 1;
            continue;
        }
        let darc = Darc::read(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for (name, file) in darc.files() {
            assert!(darc.file(&name).is_some(), "{}: {name}", path.display());
            assert!(!file.name.is_empty(), "{}: {name}", path.display());
        }
        files += darc.files().len();
        read += 1;
    }
    println!("{read} archives, {files} files, {skipped} files that are not darc");
    assert!(read > 0);
}
