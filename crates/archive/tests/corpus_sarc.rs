//! Round trips for SARC archives and their Yaz0 wrappers.

use lytkit_archive::{Compression, Sarc};
use lytkit_testkit::{files_with_ext, require_corpus};

#[test]
fn corpus_sarc_identity() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let paths = files_with_ext(&root, &["arc", "sarc", "szs", "lyarc", "pack"]);
    assert!(!paths.is_empty());
    for path in paths {
        let bytes = std::fs::read(&path).unwrap();
        let archive =
            Sarc::read_container(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let raw = Compression::detect(&bytes).decode(&bytes).unwrap();
        assert!(archive.write().unwrap() == *raw, "{}", path.display());
        assert!(
            archive.write_container().unwrap() == bytes,
            "{}",
            path.display()
        );
    }
}

#[test]
fn cafe_edits_survive_repacking() {
    use lytkit_archive::yaz0;
    use lytkit_format::{Animation, Layout};

    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    for path in files_with_ext(&root, &["arc", "sarc", "szs", "lyarc", "pack"]) {
        let bytes = std::fs::read(&path).unwrap();
        let original = Sarc::read_container(&bytes).unwrap();
        let entries = original.entries();
        let find = |magic: &[u8]| entries.iter().position(|e| e.data.starts_with(magic));
        let (Some(layout_index), Some(anim_index)) = (find(b"FLYT"), find(b"FLAN")) else {
            continue;
        };
        let mut layout = Layout::read(&entries[layout_index].data).unwrap();
        let mut animation = Animation::read(&entries[anim_index].data).unwrap();
        layout.root_pane_mut().unwrap().pane.translate.x += 200.;
        animation.info_mut().unwrap().looped ^= 1;

        let packed = yaz0::encode(&original.write().unwrap()).unwrap();
        let mut archive = Sarc::read_container(&packed).unwrap();
        archive
            .replace(layout_index, layout.write().unwrap())
            .unwrap();
        archive
            .replace(anim_index, animation.write().unwrap())
            .unwrap();
        let out = archive.write_container().unwrap();
        assert!(out.starts_with(b"Yaz0"));
        let reopened = Sarc::read_container(&out).unwrap();
        let saved = reopened.entries();
        assert_eq!(saved.len(), entries.len());
        assert_eq!(Layout::read(&saved[layout_index].data).unwrap(), layout);
        assert_eq!(Animation::read(&saved[anim_index].data).unwrap(), animation);
        for (i, (before, after)) in entries.iter().zip(saved).enumerate() {
            assert_eq!(before.name, after.name);
            assert_eq!(before.hash, after.hash);
            if i != layout_index && i != anim_index {
                assert!(
                    before.data == after.data,
                    "member {i} in {}",
                    path.display()
                );
            }
        }
        return;
    }
    panic!("no Cafe archive with both a layout and an animation");
}
