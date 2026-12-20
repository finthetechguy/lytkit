//! Every LZ11 file in the corpus decodes.

use lytkit_archive::lz11;
use lytkit_testkit::{archives, require_corpus};

#[test]
fn corpus_lz11_decodes() {
    let dir = require_corpus!();
    let (mut darc, mut other) = (0, Vec::new());
    for path in archives(&dir) {
        let bytes = std::fs::read(&path).unwrap();
        if !lz11::is_lz11(&bytes) {
            continue;
        }
        let out = lz11::decode(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let (size, _) = lz11::header(&bytes).unwrap();
        assert_eq!(out.len(), size, "{}", path.display());
        if out.starts_with(b"darc") {
            darc += 1;
        } else {
            other.push(path);
        }
    }
    println!(
        "{darc} LZ11 files hold darc, {} hold other data",
        other.len()
    );
    for path in &other {
        println!("  not darc: {}", path.display());
    }
    assert!(darc > 0);
}
