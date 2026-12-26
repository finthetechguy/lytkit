//! Resolve parts with a layout and its dependencies in the same archive.

use lytkit_archive::Sarc;
use lytkit_runtime::{DarcAccessor, Layout, Resources};
use lytkit_testkit::{files_with_ext, require_corpus};

#[test]
fn cafe_parts_in_archives() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut count = 0;
    for path in files_with_ext(&root, &["arc", "szs", "sarc", "lyarc"]) {
        let bytes = std::fs::read(&path).unwrap();
        let archive = Sarc::read_container(&bytes).unwrap();
        let layouts: Vec<_> = archive
            .entries()
            .iter()
            .filter(|e| e.data.starts_with(b"FLYT"))
            .filter_map(|e| e.name.as_deref())
            .collect();
        if layouts.len() < 2 {
            continue;
        }
        let res = Resources::new(DarcAccessor::read(&bytes).unwrap());
        for name in layouts {
            let mut layout = Layout::create(&res, name)
                .unwrap_or_else(|e| panic!("{} {name}: {e}", path.display()));
            layout.calculate();
            for (i, node) in layout.resource().panes().enumerate() {
                if let Some(part) = node.pane.cafe_part().unwrap()
                    && res.find(&format!("{}.bflyt", part.layout)).is_some()
                {
                    assert_eq!(layout.part(i).unwrap().name(), part.layout);
                    count += 1;
                }
            }
        }
    }
    eprintln!("Resolved {count} parts");
    assert!(count > 0);
}
