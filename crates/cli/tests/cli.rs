//! Runs the `lytkit` binary on the synthetic fixtures.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use lytkit_archive::{Darc, File, Node};
use lytkit_testkit::fixtures;

// Writes the fixtures into a folder of the test's own, so tests can run side by side.
fn fixture_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli")
        .join(test);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (name, data) in fixtures::all() {
        fs::write(dir.join(name), data).unwrap();
    }
    dir
}

fn run(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_lytkit"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn json(args: &[&str]) -> serde_json::Value {
    let (ok, out, err) = run(args);
    assert!(ok, "{err}");
    serde_json::from_str(&out).unwrap()
}

fn path(dir: &std::path::Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_string()
}

#[test]
fn info() {
    let dir = fixture_dir("info");
    let v = json(&["info", "--json", &path(&dir, "layout.bclyt")]);
    assert_eq!(v["kind"], "layout");
    assert_eq!(v["magic"], "CLYT");
    assert_eq!(v["version"], "2.2.0.0");
    assert_eq!(v["panes"], 6);
    assert_eq!(v["materials"], 4);
    assert_eq!(v["groups"], 3);
    assert_eq!(v["fonts"][0], "font.bcfnt");

    let v = json(&["info", "--json", &path(&dir, "archive_LZ.bin")]);
    assert_eq!(v["kind"], "archive");
    assert_eq!(v["compressed"], true);
    assert_eq!(v["files"], 17);
    assert_eq!(v["extensions"]["bclim"], 14);

    let v = json(&["info", "--json", &path(&dir, "animation.bclan")]);
    assert_eq!(v["name"], "Show");
    assert_eq!(v["groups"][0], "G_Show");
    assert_eq!(v["entries"], 2);

    let v = json(&["info", "--json", &path(&dir, "texture_09.bclim")]);
    assert_eq!(v["format"], "Rgba8");
    assert_eq!(v["size_matches_format"], true);

    let v = json(&["info", "--json", &path(&dir, "font.bcfnt")]);
    assert_eq!(v["char_maps"], 3);

    let (ok, text, _) = run(&["info", &path(&dir, "layout.bclyt")]);
    assert!(ok && text.contains("kind                 layout"), "{text}");
    let (ok, _, err) = run(&["info", &path(&dir, "SHA256SUMS-missing")]);
    assert!(!ok && err.starts_with("lytkit: "));
}

#[test]
fn list() {
    let dir = fixture_dir("list");
    for archive in ["archive.arc", "archive_LZ.bin"] {
        let (ok, text, err) = run(&["list", &path(&dir, archive)]);
        assert!(ok, "{err}");
        assert_eq!(text.lines().count(), 17);
        assert!(text.contains("blyt/layout.bclyt"));
        assert!(text.contains("timg/texture_13.bclim"));
    }
    let (ok, _, err) = run(&["list", &path(&dir, "layout.bclyt")]);
    assert!(!ok && err.contains("not a darc archive"));
}

#[test]
fn tree() {
    let dir = fixture_dir("tree");
    let (ok, text, err) = run(&["tree", &path(&dir, "layout.bclyt")]);
    assert!(ok, "{err}");
    assert!(text.starts_with("layout.bclyt (400x240)"), "{text}");
    assert!(
        text.contains("\n  pan1 RootPane\n    pic1 P_Picture  [P_Picture]\n      bnd1 B_Hit\n")
    );
    assert!(text.contains("wnd1 W_Window  [W_Window]"));

    let archive = path(&dir, "archive_LZ.bin");
    for name in ["layout", "layout.bclyt", "blyt/layout.bclyt"] {
        let v = json(&["tree", "--json", &archive, name]);
        assert_eq!(v["compressed"], true);
        let layout = &v["layouts"][0];
        assert_eq!(layout["name"], "layout.bclyt");
        assert_eq!(layout["width"], 400.0);
        assert_eq!(layout["paneCount"], 6);
        assert_eq!(layout["textures"][0], "texture_09.bclim");
        let m = &layout["materials"][1];
        assert_eq!(m["index"], 1);
        assert_eq!(m["name"], "P_Picture");
        assert_eq!(m["malformed"], false);
        assert_eq!(m["black"], "00000000");
        assert_eq!(m["white"], "ffc864ff");
        let pic = &layout["panes"]["children"][0];
        assert_eq!(pic["kind"], "pic1");
        assert_eq!(pic["material"], "P_Picture");
        assert_eq!(pic["children"][0]["name"], "B_Hit");
    }
    let (ok, _, err) = run(&["tree", &archive, "missing"]);
    assert!(!ok && err.contains("no layout named `missing`"));
}

#[test]
fn extract() {
    let dir = fixture_dir("extract");
    let out = dir.join("out");
    let (ok, _, err) = run(&[
        "extract",
        &path(&dir, "archive_LZ.bin"),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    for (name, data) in fixtures::all() {
        let folder = match name.rsplit_once('.').map(|(_, e)| e) {
            Some("bclyt") => "blyt",
            Some("bclan") => "anim",
            Some("bclim") => "timg",
            Some("bcfnt") => "font",
            _ => continue,
        };
        assert_eq!(
            fs::read(out.join(folder).join(&name)).unwrap(),
            data,
            "{name}"
        );
    }
}

#[test]
fn extract_rejects_paths_outside() {
    let dir = fixture_dir("extract_outside");
    let mut darc = Darc::new();
    darc.root
        .children
        .push(Node::File(File::new("..", b"bad".to_vec())));
    let bad = dir.join("bad.arc");
    fs::write(&bad, darc.write().unwrap()).unwrap();
    let out = dir.join("out");
    let (ok, _, err) = run(&[
        "extract",
        bad.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(!ok && err.contains("leaves the output folder"), "{err}");
    assert!(!out.exists());
}

#[test]
fn compress_round_trip() {
    let dir = fixture_dir("compress");
    let packed = path(&dir, "packed_LZ.bin");
    let unpacked = path(&dir, "unpacked.arc");
    assert!(run(&["compress", &path(&dir, "archive.arc"), "-o", &packed]).0);
    assert!(run(&["decompress", &packed, "-o", &unpacked]).0);
    assert_eq!(
        fs::read(&unpacked).unwrap(),
        fs::read(dir.join("archive.arc")).unwrap()
    );
    let (ok, _, err) = run(&["decompress", &path(&dir, "layout.bclyt"), "-o", &unpacked]);
    assert!(!ok && err.contains("not LZ11 data"));
}
