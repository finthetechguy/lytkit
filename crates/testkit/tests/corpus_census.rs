//! The corpus holds at least one archive.

use lytkit_testkit::{archives, require_corpus};

#[test]
fn corpus_archives() {
    let dir = require_corpus!();
    let count = archives(&dir).len();
    println!("{count} archives in {}", dir.display());
    assert!(count > 0, "no archives in {}", dir.display());
}
