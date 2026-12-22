//! The corpus has no broken references beyond the ones listed in `known-warnings.txt`.

use std::collections::BTreeSet;
use std::fs;

use lytkit_archive::Darc;
use lytkit_build::check;
use lytkit_testkit::{darc_archives, require_corpus};

#[test]
fn corpus_references() {
    let dir = require_corpus!();
    let archives = darc_archives(&dir);
    assert!(!archives.is_empty());
    let known = fs::read_to_string(dir.join("known-warnings.txt")).unwrap_or_default();
    let known: BTreeSet<&str> = known.lines().collect();
    let mut new = Vec::new();
    for a in &archives {
        let darc = Darc::read(&a.darc).unwrap();
        let name = a.path.strip_prefix(&dir).unwrap_or(&a.path);
        let name = name.to_string_lossy().replace('\\', "/");
        new.extend(
            check(&darc)
                .iter()
                .map(|w| format!("{name}: {w}"))
                .filter(|w| !known.contains(w.as_str())),
        );
    }
    assert!(
        new.is_empty(),
        "{} warnings:\n{}",
        new.len(),
        new.join("\n")
    );
}
