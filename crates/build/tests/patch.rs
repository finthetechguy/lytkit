//! Patching synthetic archives.

use std::fs;
use std::path::PathBuf;

use lytkit_archive::{Darc, lz11};
use lytkit_build::{Edit, Patch};
use lytkit_format::{Layout, Rgba};
use lytkit_testkit::fixtures;

fn archive() -> Vec<u8> {
    fixtures::all()
        .into_iter()
        .find(|(n, _)| *n == "archive_LZ.bin")
        .unwrap()
        .1
}

fn work_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("patch")
        .join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(data: &[u8]) -> Darc {
    Darc::read(&lz11::decode(data).unwrap()).unwrap()
}

#[test]
fn an_empty_patch_gives_the_same_bytes() {
    let patched = Patch::default().apply(&archive()).unwrap();
    assert_eq!(patched.data, archive());
    assert!(patched.changed.is_empty());

    let plain = lz11::decode(&archive()).unwrap();
    assert_eq!(Patch::default().apply(&plain).unwrap().data, plain);
}

#[test]
fn replaces_one_file_and_keeps_the_rest() {
    let dir = work_dir("replace");
    fs::write(dir.join("new.bin"), [7; 5]).unwrap();
    let before = read(&archive());
    let (path, old) = before.files()[0].clone();
    let toml = format!("[[edit]]\ntype = \"replace\"\npath = \"{path}\"\nfile = \"new.bin\"\n");
    fs::write(dir.join("patch.toml"), toml).unwrap();

    let patched = Patch::load(&dir.join("patch.toml"))
        .unwrap()
        .apply(&archive())
        .unwrap();
    assert_eq!(patched.changed.len(), 1);
    assert_eq!(patched.changed[0].old, Some(old.data.len()));
    assert_eq!(patched.changed[0].new, 5);
    let after = read(&patched.data);
    for ((path_a, a), (path_b, b)) in before.files().into_iter().zip(after.files()).skip(1) {
        assert_eq!((path_a, &a.data), (path_b, &b.data));
    }
}

#[test]
fn applies_layout_edits() {
    let dir = work_dir("layout");
    let before = read(&archive());
    let (path, layout) = before
        .files()
        .into_iter()
        .filter(|(p, _)| p.ends_with(".bclyt"))
        .find_map(|(p, f)| Some((p, Layout::read(&f.data).ok()?)))
        .unwrap();
    let material = layout.materials()[0].name.to_string();
    let toml = format!(
        "[[edit]]\ntype = \"recolor\"\nlayout = \"{path}\"\nmaterial = \"{material}\"\nwhite = \"#010203\"\n"
    );
    fs::write(dir.join("patch.toml"), toml).unwrap();
    let patched = Patch::load(&dir.join("patch.toml"))
        .unwrap()
        .apply(&archive())
        .unwrap();
    let after = Layout::read(&read(&patched.data).file(&path).unwrap().data).unwrap();
    assert_eq!(
        after.material(&material).unwrap().white,
        Rgba::new(1, 2, 3, 255)
    );
}

#[test]
fn bad_edits_are_errors() {
    let edit = |edit| Patch { edits: vec![edit] }.apply(&archive());
    let text = Edit::SetText {
        layout: "missing".into(),
        pane: "p".into(),
        text: "t".into(),
    };
    assert!(edit(text).is_err());
    let replace = Edit::Replace {
        path: "missing".into(),
        file: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
    };
    assert!(edit(replace).is_err());
}
