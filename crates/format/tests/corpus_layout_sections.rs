//! The `lyt1`, `txl1`, `fnl1` and `mat1` sections of every corpus layout write back to the same bytes.

use lytkit_format::layout::{LayoutInfo, Materials, NameList, RawLayout};
use lytkit_format::{Reader, Writer};
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_layout_header_sections() {
    let dir = require_corpus!();
    let mut count = 0;
    for file in corpus_files(&dir, &["bclyt"]) {
        let raw = RawLayout::read(&file.data).unwrap();
        let endian = raw.file.header.endian;
        for s in &raw.file.sections {
            let mut r = Reader::new(&s.body, endian);
            let mut w = Writer::new(endian);
            match &s.magic {
                b"lyt1" => LayoutInfo::read(&mut r).and_then(|v| v.write(&mut w)),
                b"txl1" | b"fnl1" => NameList::read(&mut r).and_then(|v| v.write(&mut w)),
                b"mat1" => Materials::read(&mut r).and_then(|v| v.write(&mut w)),
                _ => continue,
            }
            .unwrap_or_else(|e| panic!("{}: {e}", file.label));
            let magic = String::from_utf8_lossy(&s.magic);
            assert!(w.as_slice() == s.body, "{}: {magic} differs", file.label);
            count += 1;
        }
    }
    println!("{count} sections");
}
