//! Loading and checking `project.toml`.

use std::fs;
use std::path::PathBuf;

use lytkit_build::{Error, Form, Manifest};

const TEXT: &str = r#"
version = 1

[archive]
kind = "darc"
compression = "lz11"
byte_order = "little"
format_version = 16777216

[[entry]]
path = "."
form = "dir"

[[entry]]
path = "./blyt/a.bclyt"
form = "toml"
source = "blyt/a.bclyt.toml"
original = "originals/blyt/a.bclyt"
align = 32
"#;

fn project(test: &str, files: &[&str]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("manifest")
        .join(test);
    let _ = fs::remove_dir_all(&dir);
    for name in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("project.toml"), TEXT).unwrap();
    dir
}

#[test]
fn loads_and_writes_back() {
    let dir = project("load", &["blyt/a.bclyt.toml", "originals/blyt/a.bclyt"]);
    let manifest = Manifest::load(&dir.join("project.toml")).unwrap();
    assert_eq!(manifest.entries.len(), 2);
    assert_eq!(manifest.entries[1].form, Form::Toml);
    assert_eq!(
        Manifest::parse(&manifest.to_toml().unwrap()).unwrap(),
        manifest
    );
}

#[test]
fn names_every_missing_file() {
    let dir = project("missing", &[]);
    let error = Manifest::load(&dir.join("project.toml")).unwrap_err();
    assert!(matches!(&error, Error::Missing(p) if p.len() == 2));
    let text = error.to_string();
    assert!(text.contains("a.bclyt.toml"), "{text}");
    assert!(text.contains("originals"), "{text}");
}

#[test]
fn rejects_bad_manifests() {
    let cases = [
        ("version = 1", "version = 2"),
        ("kind = \"darc\"", "kind = \"zip\""),
        ("blyt/a.bclyt.toml", "../a.toml"),
        ("originals/blyt/a.bclyt", "/etc/passwd"),
        ("./blyt/a.bclyt", "blyt//a.bclyt"),
        ("./blyt/a.bclyt", "../a.bclyt"),
        ("source = \"blyt/a.bclyt.toml\"", ""),
        ("align = 32", "align = 3"),
        ("align = 32", "colour = 3"),
    ];
    for (from, to) in cases {
        let text = TEXT.replacen(from, to, 1);
        assert!(Manifest::parse(&text).is_err(), "{to}");
    }
}
