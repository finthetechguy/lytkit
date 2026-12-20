//! Every layout, animation, texture and font in the corpus is identified, and the versions are listed.

use std::collections::BTreeMap;

use lytkit_format::{FileKind, Flavor, identify};
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_files_are_identified() {
    let dir = require_corpus!();
    let expected = [
        ("bclyt", FileKind::Layout),
        ("bclan", FileKind::Animation),
        ("bclim", FileKind::Texture),
        ("bcfnt", FileKind::Font),
    ];
    let mut versions = BTreeMap::new();
    for (ext, kind) in expected {
        let files = corpus_files(&dir, &[ext]);
        assert!(!files.is_empty(), "no .{ext} files in the corpus");
        for file in files {
            let id =
                identify(&file.data).unwrap_or_else(|| panic!("{}: not identified", file.label));
            assert_eq!((id.kind, id.flavor), (kind, Flavor::Ctr), "{}", file.label);
            *versions
                .entry((
                    format!("{:?}", id.kind),
                    format!("{:?}", id.endian),
                    id.version,
                    id.is_known_version(),
                ))
                .or_insert(0usize) += 1;
        }
    }
    println!("versions found:");
    for ((kind, endian, version, known), count) in &versions {
        println!("  {kind:<9} {endian} 0x{version:08x} known={known} files={count}");
    }
    assert!(
        versions.keys().all(|k| k.3),
        "a version is missing from KNOWN_VERSIONS"
    );
}
