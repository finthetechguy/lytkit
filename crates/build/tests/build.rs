//! Building synthetic projects.

use std::fs;
use std::path::PathBuf;

use lytkit_archive::{Darc, lz11};
use lytkit_build::{Edit, Error, Form, Manifest, Options, Patch, build, unpack};
use lytkit_convert::{decode_png, encode_png};
use lytkit_testkit::fixtures;

fn archive() -> Vec<u8> {
    fixtures::all()
        .into_iter()
        .find(|(n, _)| *n == "archive_LZ.bin")
        .unwrap()
        .1
}

fn project(test: &str) -> (PathBuf, Manifest) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("build")
        .join(test);
    let _ = fs::remove_dir_all(&dir);
    let manifest = unpack(&archive(), &dir).unwrap();
    (dir, manifest)
}

fn source(manifest: &Manifest, form: Form) -> (String, String) {
    let entry = manifest.entries.iter().find(|e| e.form == form).unwrap();
    (entry.path.clone(), entry.source.clone().unwrap())
}

#[test]
fn an_untouched_project_gives_the_same_file() {
    let (dir, _) = project("same");
    let built = build(&dir, Options::default().with_strict_size(true)).unwrap();
    assert!(built.unchanged);
    assert!(built.changed.is_empty());
    assert_eq!(built.data, archive());
}

#[test]
fn builds_without_the_original_archive() {
    let (dir, mut manifest) = project("no_original");
    manifest.archive.original = None;
    manifest.archive.hash = None;
    fs::write(dir.join("project.toml"), manifest.to_toml().unwrap()).unwrap();
    let built = build(&dir, Options::default()).unwrap();
    assert!(!built.unchanged);
    assert_eq!(
        lz11::decode(&built.data).unwrap(),
        lz11::decode(&archive()).unwrap()
    );
}

#[test]
fn compiles_changed_sources() {
    let (dir, manifest) = project("changed");
    let (path, png) = source(&manifest, Form::Png);
    let mut image = decode_png(&fs::read(dir.join(&png)).unwrap()).unwrap();
    image.pixels.iter_mut().for_each(|p| *p = !*p);
    fs::write(dir.join(&png), encode_png(&image).unwrap()).unwrap();

    let built = build(&dir, Options::default()).unwrap();
    assert_eq!(built.changed.len(), 1);
    assert_eq!(built.changed[0].path, path.trim_start_matches("./"));
    let back = Darc::read(&lz11::decode(&built.data).unwrap()).unwrap();
    assert_eq!(back.files().len(), built.darc.files().len());
}

#[test]
fn strict_size_rejects_a_larger_file() {
    let (dir, mut manifest) = project("strict");
    manifest
        .entries
        .iter_mut()
        .filter(|e| e.form == Form::Png)
        .for_each(|e| e.format = Some("rgba8".into()));
    fs::write(dir.join("project.toml"), manifest.to_toml().unwrap()).unwrap();
    assert!(build(&dir, Options::default()).is_ok());
    assert!(matches!(
        build(&dir, Options::default().with_strict_size(true)),
        Err(Error::Grew(_))
    ));
}

#[test]
fn names_the_file_that_does_not_compile() {
    let (dir, manifest) = project("broken");
    let (path, toml) = source(&manifest, Form::Toml);
    fs::write(dir.join(toml), "not = [").unwrap();
    let error = build(&dir, Options::default()).unwrap_err().to_string();
    assert!(error.starts_with(&path), "{error}");
}

#[test]
fn a_changed_original_is_an_error() {
    let (dir, manifest) = project("original");
    let original = manifest
        .entries
        .iter()
        .find_map(|e| e.original.clone())
        .unwrap();
    fs::write(dir.join(original), b"other").unwrap();
    assert!(build(&dir, Options::default()).is_err());
}

#[test]
fn blz_project_keeps_compression_after_an_edit() {
    use lytkit_archive::Compression;
    let mut darc = Darc::new();
    darc.add("file.bin", vec![1; 1024]).unwrap();
    let packed = darc.write_container(Compression::Blz).unwrap();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("build/blz");
    let _ = fs::remove_dir_all(&dir);
    let manifest = unpack(&packed, &dir).unwrap();
    assert_eq!(build(&dir, Options::default()).unwrap().data, packed);
    let entry = &manifest.entries[0];
    fs::write(dir.join(entry.source.as_ref().unwrap()), [2; 1024]).unwrap();
    let rebuilt = build(&dir, Options::default()).unwrap();
    let (edited, kind) = Darc::read_container(&rebuilt.data).unwrap();
    assert_eq!(kind, Compression::Blz);
    assert_eq!(edited.file("file.bin").unwrap().data, [2; 1024]);
}

#[test]
fn cafe_sources_compile() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("build/cafe");
    let _ = fs::remove_dir_all(&dir);
    let mut sarc = lytkit_archive::Sarc::new(lytkit_archive::Endian::Big);
    let layout = fixtures::cafe_layout(0x0502_0000).write().unwrap();
    let texture = fixtures::cafe_texture(9, 4, 5).write().unwrap();
    sarc.add("blyt/a.bflyt", layout.clone()).unwrap();
    sarc.add("timg/a.bflim", texture.clone()).unwrap();
    let stored = sarc.write().unwrap();
    let mut manifest = unpack(&stored, &dir).unwrap();
    assert_eq!(build(&dir, Options::default()).unwrap().data, stored);
    source(&manifest, Form::Toml);
    let (_, png) = source(&manifest, Form::Png);

    // Without the originals, every file is compiled from its source.
    for entry in &mut manifest.entries {
        entry.original = None;
        entry.hash = None;
    }
    fs::write(dir.join("project.toml"), manifest.to_toml().unwrap()).unwrap();
    let built = build(&dir, Options::default()).unwrap();
    assert_eq!(built.darc.file("blyt/a.bflyt").unwrap().data, layout);
    let new = &built.darc.file("timg/a.bflim").unwrap().data;
    assert_eq!(
        lytkit_convert::bclim_to_png(new).unwrap(),
        fs::read(dir.join(png)).unwrap()
    );
}

#[test]
fn yaz0_alignment_survives_edits() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("build/yaz0");
    let _ = fs::remove_dir_all(&dir);
    let mut sarc = lytkit_archive::Sarc::new(lytkit_archive::Endian::Big);
    sarc.add("file.bin", vec![1; 1024]).unwrap();
    let mut stored = lytkit_archive::yaz0::encode(&sarc.write().unwrap()).unwrap();
    stored[8..12].copy_from_slice(&0x4000u32.to_be_bytes());

    let manifest = unpack(&stored, &dir).unwrap();
    let file = dir.join(manifest.entries[0].source.as_ref().unwrap());
    fs::write(&file, [2; 900]).unwrap();
    let built = build(&dir, Options::default()).unwrap().data;
    assert_eq!(built[8..12], stored[8..12]);

    let patch = Patch {
        edits: vec![Edit::Replace {
            path: "file.bin".into(),
            file,
        }],
    };
    let patched = patch.apply(&stored).unwrap().data;
    assert_eq!(patched[8..12], stored[8..12]);
}
