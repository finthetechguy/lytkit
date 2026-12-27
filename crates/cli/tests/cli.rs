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
    assert!(run(&["compress", "--blz", &unpacked, "-o", &packed]).0);
    assert!(run(&["decompress", &packed, "-o", &unpacked]).0);
    assert_eq!(
        fs::read(&unpacked).unwrap(),
        fs::read(dir.join("archive.arc")).unwrap()
    );
    let (ok, _, err) = run(&["decompress", &path(&dir, "layout.bclyt"), "-o", &unpacked]);
    assert!(!ok && err.contains("not BLZ, LZ10 or LZ11 data"));
}

#[test]
fn info_reads_a_texture_that_starts_with_a_compression_byte() {
    let dir = fixture_dir("texture_magic");
    let mut data = fs::read(dir.join("texture_00.bclim")).unwrap();
    for first in [0x10, 0x11] {
        data[0] = first;
        fs::write(dir.join("magic.bclim"), &data).unwrap();
        let v = json(&["info", "--json", &path(&dir, "magic.bclim")]);
        assert_eq!(v["kind"], "texture");
        assert_eq!(v["compressed"], false);
    }
}

/// Width, height and RGBA pixels of a PNG.
fn read_png(path: &str) -> (u32, u32, Vec<u8>) {
    let dec = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap()));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

#[test]
fn render_sizes() {
    let dir = fixture_dir("render_sizes");
    let arc = path(&dir, "archive_LZ.bin");
    let out = path(&dir, "out.png");
    let render = |extra: &[&str]| {
        let mut args = vec!["render", &arc, "layout", "-o", &out];
        args.extend_from_slice(extra);
        let (ok, _, err) = run(&args);
        assert!(ok, "{err}");
        let (w, h, px) = read_png(&out);
        assert!(px.chunks(4).all(|p| p[3] == 255));
        (w, h)
    };
    assert_eq!(render(&[]), (400, 240));
    assert_eq!(render(&["--screen", "bottom"]), (320, 240));
    assert_eq!(render(&["--screen", "tv", "--resource", &arc]), (1280, 720));
    assert_eq!(render(&["--screen", "drc"]), (854, 480));
    assert_eq!(render(&["--size", "64x32"]), (64, 32));
    assert_eq!(render(&["--console-rounding"]), (400, 240));

    for bad in [
        vec!["render", &arc, "missing", "-o", &out],
        vec!["render", &arc, "layout", "-o", &out, "--size", "0x0"],
        vec!["render", &arc, "layout", "-o", &out, "--frames", "5..2"],
        vec!["render", &arc, "layout", "-o", &out, "--font", "nofile"],
        vec!["render", &arc, "layout", "-o", &out, "--anim", "missing"],
    ] {
        let (ok, _, err) = run(&bad);
        assert!(!ok && err.starts_with("lytkit: "), "{bad:?}");
    }
}

#[test]
fn render_animation_frames() {
    let dir = fixture_dir("render_animation_frames");
    let arc = path(&dir, "archive_LZ.bin");
    let pose = |frame: &str, name: &str| {
        let out = path(&dir, name);
        let args = [
            "render",
            &arc,
            "layout",
            "-o",
            &out,
            "--bounds",
            "--anim",
            "animation",
            "--frame",
            frame,
        ];
        let (ok, _, err) = run(&args);
        assert!(ok, "{err}");
        read_png(&out).2
    };
    let start = pose("0", "start.png");
    // The bounding pane is drawn in magenta, and the animation moves its parent.
    assert!(start.chunks(4).any(|p| p[..3] == [255, 0, 255]));
    assert_ne!(start, pose("15", "middle.png"));

    let seq = path(&dir, "seq.png");
    let args = [
        "render",
        &arc,
        "layout",
        "-o",
        &seq,
        "--anim",
        "animation",
        "--frames",
        "0..3",
        "--bind",
        "all",
    ];
    let (ok, _, err) = run(&args);
    assert!(ok, "{err}");
    for n in 0..3 {
        assert!(dir.join(format!("seq_{n:04}.png")).is_file());
    }
    assert!(!dir.join("seq_0003.png").exists());

    let bad = [
        "render",
        &arc,
        "layout",
        "-o",
        &seq,
        "--anim",
        "animation",
        "--bind",
        "G_None",
    ];
    assert!(!run(&bad).0);
}

#[test]
fn render_fonts_and_folders() {
    let dir = fixture_dir("render_fonts_and_folders");
    let arc = path(&dir, "archive_LZ.bin");
    let out = path(&dir, "out.png");
    let font = format!("font.bcfnt={}", path(&dir, "font.bcfnt"));
    let (ok, _, err) = run(&["render", &arc, "layout", "-o", &out, "--font", &font]);
    assert!(ok, "{err}");

    // A loose folder in the usual layout works like an archive.
    let root = dir.join("romfs");
    for (sub, ext) in [("blyt", "bclyt"), ("timg", "bclim"), ("font", "bcfnt")] {
        fs::create_dir_all(root.join(sub)).unwrap();
        for entry in fs::read_dir(&dir).unwrap() {
            let p = entry.unwrap().path();
            if p.extension().is_some_and(|e| e == ext) {
                fs::copy(&p, root.join(sub).join(p.file_name().unwrap())).unwrap();
            }
        }
    }
    let folder = root.to_str().unwrap().to_string();
    let (ok, _, err) = run(&["render", &folder, "layout", "-o", &out]);
    assert!(ok, "{err}");
    assert_eq!(read_png(&out).0, 400);
}

#[test]
fn closed_pipe() {
    let dir = fixture_dir("closed_pipe");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let out = Command::new(env!("CARGO_BIN_EXE_lytkit"))
        .args(["textures", "list", &path(&dir, "archive.arc")])
        .stdout(writer)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && err.is_empty(), "{err}");
}

#[test]
fn yaz0_sarc() {
    let dir = fixture_dir("sarc");
    let mut sarc = lytkit_archive::Sarc::new(lytkit_archive::Endian::Big);
    sarc.add("blyt/test.bflyt", vec![7; 128]).unwrap();
    let src = path(&dir, "plain.sarc");
    let dst = path(&dir, "packed.szs");
    fs::write(&src, sarc.write().unwrap()).unwrap();
    assert!(run(&["compress", "--yaz0", &src, "-o", &dst]).0);
    let info = json(&["info", "--json", &dst]);
    assert_eq!(info["magic"], "SARC");
    assert_eq!(info["compressed"], true);
    assert!(run(&["list", &dst]).1.contains("blyt/test.bflyt"));
    assert!(run(&["extract", &dst, "-o", &path(&dir, "out")]).0);
    assert_eq!(
        fs::read(dir.join("out/blyt/test.bflyt")).unwrap(),
        vec![7; 128]
    );
    let project = path(&dir, "project");
    let output = path(&dir, "built.szs");
    assert!(run(&["unpack", &dst, "-o", &project]).0);
    assert!(run(&["build", &project, "-o", &output]).0);
    assert_eq!(fs::read(&output).unwrap(), fs::read(&dst).unwrap());
    let replacement = format!("blyt/test.bflyt={src}");
    assert!(run(&["patch", &dst, "--replace", &replacement, "-o", &output]).0);
    let packed = fs::read(output).unwrap();
    assert_eq!(packed[8..12], [0, 0, 0x20, 0]);
    let archive = lytkit_archive::Sarc::read_container(&packed).unwrap();
    assert_eq!(archive.entries()[0].data, fs::read(src).unwrap());
}
