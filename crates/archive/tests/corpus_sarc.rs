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

fn file_offsets(raw: &[u8]) -> Vec<usize> {
    let big = raw[6..8] == [0xfe, 0xff];
    let word = |at: usize| {
        let bytes = raw[at..at + 4].try_into().unwrap();
        let n = if big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        };
        n as usize
    };
    let count = [raw[26], raw[27]];
    let count = if big {
        u16::from_be_bytes(count)
    } else {
        u16::from_le_bytes(count)
    };
    (0..usize::from(count))
        .map(|i| word(12) + word(40 + 16 * i))
        .collect()
}

#[test]
fn corpus_sarc_rebuild_keeps_alignment() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut queue: Vec<_> = files_with_ext(&root, &["arc", "sarc", "szs", "lyarc", "pack"])
        .iter()
        .map(|p| std::fs::read(p).unwrap())
        .collect();
    let mut checked = 0;
    while let Some(bytes) = queue.pop() {
        let raw = Compression::detect(&bytes).decode(&bytes).unwrap();
        let mut archive = Sarc::read(&raw).unwrap();
        for e in archive.entries() {
            if Compression::detect(&e.data)
                .decode(&e.data)
                .is_ok_and(|d| d.starts_with(b"SARC"))
            {
                queue.push(e.data.clone());
            }
        }
        let Some(first) = archive.entries().first().map(|e| e.data.clone()) else {
            continue;
        };
        archive.replace(0, [&first[..], &[0; 3]].concat()).unwrap();
        archive.replace(0, first).unwrap();
        let rebuilt = archive.write().unwrap();
        for (i, (old, new)) in file_offsets(&raw)
            .into_iter()
            .zip(file_offsets(&rebuilt))
            .enumerate()
        {
            let align = 1 << old.trailing_zeros().min(14);
            assert_eq!(new % align, 0, "{:?}", archive.entries()[i].name);
            checked += 1;
        }
    }
    assert!(checked > 0);
}
