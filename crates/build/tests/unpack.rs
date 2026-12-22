//! Unpacking synthetic archives.

use std::fs;
use std::path::PathBuf;

use lytkit_archive::{Compression, Darc};
use lytkit_build::{Form, MANIFEST_NAME, Manifest, unpack};
use lytkit_testkit::fixtures;

fn out_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("unpack")
        .join(test);
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn fixture(name: &str) -> Vec<u8> {
    fixtures::all()
        .into_iter()
        .find(|(n, _)| *n == name)
        .unwrap()
        .1
}

#[test]
fn unpacks_each_form() {
    let out = out_dir("forms");
    let stored = fixture("archive_LZ.bin");
    let manifest = unpack(&stored, &out).unwrap();
    assert_eq!(Manifest::load(&out.join(MANIFEST_NAME)).unwrap(), manifest);
    for form in [Form::Toml, Form::Png] {
        assert!(manifest.entries.iter().any(|e| e.form == form), "{form:?}");
    }
    assert_eq!(fs::read(out.join("originals/archive.bin")).unwrap(), stored);
    assert!(unpack(&stored, &out).is_err(), "a used folder is refused");
}

#[test]
fn keeps_clashing_and_broken_files_apart() {
    let mut darc = Darc::new();
    darc.add("a.bin", vec![1]).unwrap();
    darc.add("A.bin", vec![2]).unwrap();
    darc.add("project.toml", vec![3]).unwrap();
    darc.add("blyt/bad.bclyt", vec![4]).unwrap();
    let out = out_dir("clash");
    let manifest = unpack(&darc.write_container(Compression::None).unwrap(), &out).unwrap();
    let sources: Vec<_> = manifest
        .entries
        .iter()
        .filter_map(|e| e.source.as_deref())
        .collect();
    assert_eq!(
        sources,
        ["a.bin", "2~A.bin", "2~project.toml", "blyt/bad.bclyt"]
    );
    assert!(manifest.entries.iter().all(|e| e.form != Form::Toml));
}

#[test]
fn rejects_data_that_is_not_an_archive() {
    assert!(unpack(b"nothing", &out_dir("bad")).is_err());
}
