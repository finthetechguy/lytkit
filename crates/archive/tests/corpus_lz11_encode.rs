//! Every LZ11 file in the corpus decodes, encodes back, and stays within 5% of its original size.

use lytkit_archive::lz11;
use lytkit_testkit::{archives, require_corpus};

#[test]
fn corpus_lz11_encodes() {
    let dir = require_corpus!();
    let (mut ours, mut theirs, mut count) = (0usize, 0usize, 0);
    for path in archives(&dir) {
        let bytes = std::fs::read(&path).unwrap();
        if !lz11::is_lz11(&bytes) {
            continue;
        }
        let raw = lz11::decode(&bytes).unwrap();
        let packed = lz11::encode(&raw).unwrap();
        assert!(
            lz11::decode(&packed).unwrap() == raw,
            "{}: round trip differs",
            path.display()
        );
        assert!(
            packed.len() * 100 <= bytes.len() * 105,
            "{}: {} bytes, original {}",
            path.display(),
            packed.len(),
            bytes.len()
        );
        ours += packed.len();
        theirs += bytes.len();
        count += 1;
    }
    assert!(count > 0);
    println!("{count} files: {ours} bytes, original {theirs}");
}
