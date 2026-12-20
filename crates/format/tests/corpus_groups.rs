//! The group trees and user data of every corpus layout write back to the same bytes.

use lytkit_format::Writer;
use lytkit_format::layout::{GROUP, GroupNode, UserData};
use lytkit_format::section::{SectionWriter, read_sections};
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_groups_and_user_data() {
    let dir = require_corpus!();
    let (mut trees, mut user_data) = (0, 0);
    for file in corpus_files(&dir, &["bclyt"]) {
        let (header, sections) = read_sections(&file.data, *b"CLYT").unwrap();
        for s in sections.iter().filter(|s| s.magic == UserData::MAGIC) {
            let data =
                UserData::read(&mut s.reader()).unwrap_or_else(|e| panic!("{}: {e}", file.label));
            let mut w = Writer::new(header.endian);
            data.write(&mut w).unwrap();
            assert!(
                w.as_slice() == s.body.data(),
                "{}: usd1 differs",
                file.label
            );
            user_data += 1;
        }
        let mut pos = 0;
        while pos < sections.len() {
            if sections[pos].magic != GROUP {
                pos += 1;
                continue;
            }
            let first = pos;
            let tree = GroupNode::read(&sections, &mut pos)
                .unwrap_or_else(|e| panic!("{}: {e}", file.label));
            let start = sections[first].offset();
            let end = sections.get(pos).map_or(file.data.len(), |s| s.offset());
            let mut out = SectionWriter::new(header.endian);
            tree.write(&mut out).unwrap();
            assert!(
                out.w.as_slice() == &file.data[start..end],
                "{}: group tree differs",
                file.label
            );
            trees += 1;
        }
    }
    println!("{trees} group trees, {user_data} usd1 sections");
}
