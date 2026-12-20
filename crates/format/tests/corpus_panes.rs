//! The pane tree of every corpus layout writes back to the same bytes.

use lytkit_format::layout::{PaneNode, is_pane};
use lytkit_format::section::{SectionWriter, read_sections};
use lytkit_testkit::{corpus_files, require_corpus};

#[test]
fn corpus_pane_trees() {
    let dir = require_corpus!();
    let (mut trees, mut panes) = (0, 0);
    for file in corpus_files(&dir, &["bclyt"]) {
        let (header, sections) = read_sections(&file.data, *b"CLYT").unwrap();
        let mut pos = 0;
        while pos < sections.len() {
            if !is_pane(&sections[pos].magic) {
                pos += 1;
                continue;
            }
            let first = pos;
            let tree = PaneNode::read(&sections, &mut pos)
                .unwrap_or_else(|e| panic!("{}: {e}", file.label));
            let start = sections[first].offset();
            let end = sections.get(pos).map_or(file.data.len(), |s| s.offset());
            let mut out = SectionWriter::new(header.endian);
            tree.write(&mut out).unwrap();
            assert_eq!(out.count, pos - first, "{}", file.label);
            assert!(
                out.w.as_slice() == &file.data[start..end],
                "{}: pane tree differs",
                file.label
            );
            trees += 1;
            panes += tree.iter().count();
        }
    }
    println!("{trees} pane trees, {panes} panes");
}
