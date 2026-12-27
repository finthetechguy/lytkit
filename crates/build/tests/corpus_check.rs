//! The corpus has no broken references beyond the ones listed in `known-warnings.txt`, apart from
//! fonts in Wii U archives.

use std::collections::{BTreeSet, HashSet};
use std::fs;

use lytkit_archive::{Compression, Darc, read_files};
use lytkit_build::check;
use lytkit_testkit::{darc_archives, files_with_ext, require_corpus};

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

// Checks a SARC and every SARC inside it, and returns the number of archives.
fn check_cafe(
    name: &str,
    data: &[u8],
    seen: &mut HashSet<Vec<u8>>,
    bad: &mut Vec<String>,
) -> usize {
    if !data.starts_with(b"SARC") && !data.starts_with(b"Yaz0") {
        return 0;
    }
    let raw = Compression::detect(data).decode(data).unwrap();
    if !raw.starts_with(b"SARC") || !seen.insert(raw.to_vec()) {
        return 0;
    }
    let files = read_files(&raw).unwrap();
    // Most Wii U software keeps its fonts in other places.
    let warnings = check(&files).into_iter();
    bad.extend(
        warnings
            .filter(|w| !w.message.starts_with("font"))
            .map(|w| format!("{name}: {w}")),
    );
    let inner = files.files().into_iter();
    1 + inner
        .map(|(path, file)| check_cafe(&format!("{name}/{path}"), &file.data, seen, bad))
        .sum::<usize>()
}

#[test]
fn corpus_cafe_references() {
    let dir = require_corpus!();
    let (mut count, mut seen, mut bad) = (0, HashSet::new(), Vec::new());
    for path in files_with_ext(&dir.join("wiiu"), &["arc", "sarc", "szs", "lyarc", "pack"]) {
        let data = fs::read(&path).unwrap();
        let name = path.strip_prefix(&dir).unwrap_or(&path).to_string_lossy();
        count += check_cafe(&name.replace('\\', "/"), &data, &mut seen, &mut bad);
    }
    println!("{count} archives");
    let known = fs::read_to_string(dir.join("known-warnings.txt")).unwrap_or_default();
    bad.retain(|w| !known.lines().any(|k| k == w));
    assert!(
        bad.is_empty(),
        "{} warnings:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
