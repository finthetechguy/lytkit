//! Opening, changing and writing synthetic archives.

use lytkit_archive::{Compression, Darc, Sarc, read_files};
use lytkit_build::{Archive, ArchiveKind, edit};
use lytkit_testkit::fixtures;

const PACKED: [Compression; 5] = [
    Compression::None,
    Compression::Lz10,
    Compression::Lz11,
    Compression::Blz,
    Compression::Yaz0,
];

fn fixture(name: &str) -> Vec<u8> {
    let files = fixtures::all();
    files.into_iter().find(|(n, _)| n == name).unwrap().1
}

// Each archive fixture in each compression, with its layout name.
fn archives() -> Vec<(ArchiveKind, Compression, &'static str, Vec<u8>)> {
    let mut out = Vec::new();
    for (kind, name, layout) in [
        (ArchiveKind::Darc, "archive.arc", "layout"),
        (ArchiveKind::Sarc, "archive.sarc", "layout_5"),
    ] {
        for packed in PACKED {
            // A SARC in a BLZ stream still starts like a plain SARC.
            if kind == ArchiveKind::Sarc && packed == Compression::Blz {
                continue;
            }
            let data = packed.encode(fixture(name)).unwrap();
            out.push((kind, packed, layout, data));
        }
    }
    out
}

#[test]
fn unchanged_archives_keep_their_bytes() {
    for (kind, packed, _, data) in archives() {
        let archive = Archive::read(&data).unwrap();
        assert_eq!((archive.kind(), archive.compression()), (kind, packed));
        assert!(archive.changes().is_empty());
        assert_eq!(archive.write().unwrap(), data, "{kind:?} {packed:?}");
    }
}

#[test]
fn an_edit_changes_one_file() {
    for (kind, packed, layout, data) in archives() {
        let mut archive = Archive::read(&data).unwrap();
        let path = edit::set_text(&mut archive.files, layout, "T_Text", "A new text").unwrap();
        let changes = archive.changes();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, path);

        let written = archive.write().unwrap();
        assert_eq!(Compression::detect(&written), packed, "{kind:?}");
        let back = read_files(&packed.decode(&written).unwrap()).unwrap();
        for ((path, new), (_, old)) in back.files().iter().zip(archive.original().files()) {
            assert_eq!(new.data != old.data, *path == changes[0].path, "{path}");
        }
        assert_eq!(archive.stored(), data);

        // Putting the old file back gives the original bytes again.
        archive.files = archive.original().clone();
        assert_eq!(archive.write().unwrap(), data);
    }
}

#[test]
fn yaz0_alignment_is_kept() {
    let mut data = fixture("archive.szs");
    data[8..12].copy_from_slice(&0x100u32.to_be_bytes());
    let mut archive = Archive::read(&data).unwrap();
    edit::set_text(&mut archive.files, "layout_5", "T_Text", "Hi").unwrap();
    assert_eq!(archive.write().unwrap()[8..16], data[8..16]);
}

#[test]
fn other_files_are_errors() {
    for data in [&b""[..], b"text", &fixture("layout.bclyt")] {
        let error = Archive::read(data).unwrap_err().to_string();
        assert!(error.contains("not a darc archive"), "{error}");
    }
    assert!(Archive::read(&Darc::new().write().unwrap()).is_ok());
    let empty = Sarc::new(lytkit_archive::Endian::Big).write().unwrap();
    assert!(Archive::read(&empty).is_ok());
}
