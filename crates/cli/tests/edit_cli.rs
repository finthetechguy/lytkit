//! Tests for `textures`, `retexture`, `recolor` and `set-text`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use lytkit_archive::{Darc, lz11};
use lytkit_format::{Layout, Rgba, Texture, TextureFormat};
use lytkit_testkit::fixtures;

fn fixture_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("edit_cli")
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

fn path(dir: &std::path::Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_string()
}

fn load_archive(file: &std::path::Path) -> (Darc, bool) {
    let raw = fs::read(file).unwrap();
    if lz11::is_lz11(&raw) {
        let dec = lz11::decode(&raw).unwrap();
        (Darc::read(&dec).unwrap(), true)
    } else {
        (Darc::read(&raw).unwrap(), false)
    }
}

#[test]
fn textures_list_decode_encode() {
    let dir = fixture_dir("textures");
    let (ok, out, err) = run(&["textures", "list", &path(&dir, "archive_LZ.bin")]);
    assert!(ok, "{err}");
    assert_eq!(out.lines().count(), 14, "{out}");
    assert!(out.contains("timg/texture_09.bclim"));

    let png_path = dir.join("tex09.png");
    let (ok, _, err) = run(&[
        "textures",
        "decode",
        &path(&dir, "texture_09.bclim"),
        "--out",
        png_path.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    assert!(png_path.exists());

    let reencoded = dir.join("tex09_re.bclim");
    let (ok, _, err) = run(&[
        "textures",
        "encode",
        png_path.to_str().unwrap(),
        "--format",
        "rgba8",
        "--out",
        reencoded.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let orig = Texture::read(&fs::read(dir.join("texture_09.bclim")).unwrap()).unwrap();
    let back = Texture::read(&fs::read(&reencoded).unwrap()).unwrap();
    assert_eq!(back.format, TextureFormat::Rgba8);
    assert_eq!(back.width, orig.width);
    assert_eq!(back.height, orig.height);

    let decoded_dir = dir.join("decoded_all");
    let (ok, _, err) = run(&[
        "textures",
        "decode",
        &path(&dir, "archive_LZ.bin"),
        "--out",
        decoded_dir.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    assert_eq!(fs::read_dir(&decoded_dir).unwrap().count(), 14);
}

#[test]
fn retexture_replaces_entry_and_preserves_lz11() {
    let dir = fixture_dir("retexture");
    let png_path = dir.join("tex09.png");
    let (ok, _, err) = run(&[
        "textures",
        "decode",
        &path(&dir, "texture_09.bclim"),
        "--out",
        png_path.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");

    let out_arc = dir.join("out_LZ.bin");
    let spec = format!("texture_09={}", png_path.to_str().unwrap());
    let (ok, _, err) = run(&[
        "retexture",
        &path(&dir, "archive_LZ.bin"),
        &spec,
        "--out",
        out_arc.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");

    let (darc, compressed) = load_archive(&out_arc);
    assert!(compressed, "output should remain LZ11 compressed");
    let tex = Texture::read(&darc.file("timg/texture_09.bclim").unwrap().data).unwrap();
    assert_eq!(tex.format, TextureFormat::Rgba8);
}

#[test]
fn retexture_warns_when_colour_is_lost() {
    let dir = fixture_dir("retexture_grey");
    let png_path = dir.join("red.png");
    let file = fs::File::create(&png_path).unwrap();
    let mut red = png::Encoder::new(file, 8, 8);
    red.set_color(png::ColorType::Rgb);
    red.set_depth(png::BitDepth::Eight);
    let pixels = [255, 0, 0].repeat(64);
    red.write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();

    let spec = format!("texture_09={}", png_path.to_str().unwrap());
    for (format, warns) in [("la8", true), ("rgba8", false)] {
        let (ok, _, err) = run(&[
            "retexture",
            &path(&dir, "archive.arc"),
            &spec,
            "--format",
            format,
            "--out",
            &path(&dir, "out.arc"),
        ]);
        assert!(ok, "{err}");
        assert_eq!(err.contains("has no colour"), warns, "{err}");
    }
}

#[test]
fn recolor_updates_material_colors() {
    let dir = fixture_dir("recolor");
    let old = fixtures::layout().materials()[0].clone();
    let mat_name = old.name.to_str().into_owned();
    let out_arc = dir.join("out.arc");
    let (ok, _, err) = run(&[
        "recolor",
        &path(&dir, "archive.arc"),
        "layout",
        &mat_name,
        "--white",
        "#11223344",
        "--black",
        "5,6,7",
        "--out",
        out_arc.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");

    let (darc, compressed) = load_archive(&out_arc);
    assert!(!compressed);
    let lyt = Layout::read(&darc.file("blyt/layout.bclyt").unwrap().data).unwrap();
    let m = lyt.material(&mat_name).unwrap();
    assert_eq!(m.white, Rgba::new(0x11, 0x22, 0x33, 0x44));
    assert_eq!(m.black, Rgba::new(5, 6, 7, old.black.a));
}

#[test]
fn set_text_updates_pane_and_preserves_lz11() {
    let dir = fixture_dir("set_text");
    let out_arc = dir.join("out_LZ.bin");
    let (ok, _, err) = run(&[
        "set-text",
        &path(&dir, "archive_LZ.bin"),
        "layout",
        "T_Text",
        "Updated text!",
        "--out",
        out_arc.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");

    let (darc, compressed) = load_archive(&out_arc);
    assert!(compressed, "output should remain LZ11 compressed");
    let lyt = Layout::read(&darc.file("blyt/layout.bclyt").unwrap().data).unwrap();
    let tb = lyt.pane("T_Text").unwrap().pane.as_text().unwrap();
    assert_eq!(tb.text_string(), "Updated text!");
}

#[test]
fn font_exports_sheets_and_char_list() {
    let dir = fixture_dir("font");
    let mut font = fixtures::font();
    for block in &mut font.blocks {
        if let lytkit_format::font::FontBlock::Glyphs(g) = block {
            g.sheet_size = 0x200;
            g.data = (0..0x200).map(|i| (i * 13 % 256) as u8).collect();
        }
    }
    let font_path = dir.join("valid_font.bcfnt");
    fs::write(&font_path, font.write().unwrap()).unwrap();
    let out_dir = dir.join("font_out");
    let (ok, stdout, err) = run(&[
        "font",
        font_path.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    assert!(stdout.contains("1 sheets and 15 characters"), "{stdout}");

    let sheet_path = out_dir.join("sheet_00.png");
    assert!(sheet_path.exists());
    let decoder = png::Decoder::new(std::io::Cursor::new(fs::read(&sheet_path).unwrap()));
    let reader = decoder.read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (32, 32));

    let chars = fs::read_to_string(out_dir.join("chars.tsv")).unwrap();
    let lines: Vec<_> = chars.lines().collect();
    assert_eq!(lines.len(), 16);
    assert_eq!(lines[0], "code\tchar\tglyph\tleft\tglyph_width\tchar_width");
    assert!(lines.contains(&"U+0030\t0\t0\t0\t4\t5"));
    assert!(lines.contains(&"U+0041\tA\t10\t0\t6\t7"));
    assert!(lines.contains(&"U+3042\t\u{3042}\t14\t0\t6\t7"));
    assert!(!chars.contains("U+0043"));
}

#[test]
fn unpack_build_and_patch() {
    let dir = fixture_dir("project");
    let archive = path(&dir, "archive_LZ.bin");
    let project = path(&dir, "project");
    let (ok, _, err) = run(&["unpack", &archive, "-o", &project]);
    assert!(ok, "{err}");

    let built = path(&dir, "built_LZ.bin");
    let (ok, _, err) = run(&["build", &project, "-o", &built, "--strict-size"]);
    assert!(ok, "{err}");
    assert_eq!(fs::read(&built).unwrap(), fs::read(&archive).unwrap());

    let patched = path(&dir, "patched_LZ.bin");
    let (ok, out, err) = run(&["patch", &archive, "-o", &patched]);
    assert!(ok, "{err}");
    assert!(out.contains("(+0)"), "{out}");
    assert_eq!(fs::read(&patched).unwrap(), fs::read(&archive).unwrap());
}

#[test]
fn check_reports_broken_names() {
    let dir = fixture_dir("check");
    let mut darc = Darc::new();
    let (_, layout) = fixtures::all()
        .into_iter()
        .find(|(n, _)| n.ends_with(".bclyt"))
        .unwrap();
    darc.add("blyt/a.bclyt", layout).unwrap();
    let file = dir.join("broken.arc");
    fs::write(&file, darc.write().unwrap()).unwrap();
    let (ok, _, err) = run(&["check", file.to_str().unwrap()]);
    assert!(!ok);
    assert!(err.contains("warning: blyt/a.bclyt: "), "{err}");
}

#[test]
fn cafe_retexture() {
    let dir = fixture_dir("cafe_retexture");
    let archive = path(&dir, "textures.arc");
    let mut image = lytkit_texture::Image::new(40, 24);
    for (i, p) in image.pixels.iter_mut().enumerate() {
        *p = (i / 4) as u8;
    }
    let png = lytkit_convert::encode_png(&image).unwrap();
    fs::write(dir.join("image.png"), png).unwrap();
    let mut sarc = lytkit_archive::Sarc::new(lytkit_format::Endian::Big);
    let old = fixtures::cafe_texture(14, 4, 7);
    sarc.add("timg/a.bflim", old.write().unwrap()).unwrap();
    let bytes = sarc.write().unwrap();
    fs::write(&archive, &bytes).unwrap();
    let out = path(&dir, "out.arc");
    let spec = format!("a={}", path(&dir, "image.png"));
    let patch = path(&dir, "patch.toml");
    fs::write(
        &patch,
        r#"[[edit]]
type = "retexture"
texture = "timg/a.bflim"
file = "image.png"
format = "rgba8"
"#,
    )
    .unwrap();
    for (args, format) in [
        (vec!["retexture", &archive, &spec, "-o", &out], 14),
        (vec!["patch", &archive, "--patch", &patch, "-o", &out], 9),
    ] {
        let (ok, _, err) = run(&args);
        assert!(ok, "{err}");
        let new = lytkit_archive::Sarc::read(&fs::read(&out).unwrap()).unwrap();
        let texture = Texture::read(&new.entries()[0].data).unwrap();
        assert_eq!((texture.width, texture.height), (40, 24));
        let surface = texture.gx2().unwrap();
        assert_eq!((surface.format, surface.swizzle), (format, 7));
        if format == 9 {
            assert_eq!(lytkit_texture::decode_texture(&texture).unwrap(), image);
        }
    }
    // A format that the console does not have leaves the archive alone.
    let (ok, _, err) = run(&["retexture", &archive, &spec, "--format", "etc1"]);
    assert!(!ok && err.contains("unsupported BFLIM format"), "{err}");
    assert_eq!(fs::read(&archive).unwrap(), bytes);

    let loose = path(&dir, "new.bflim");
    let image_path = path(&dir, "image.png");
    let (ok, _, err) = run(&[
        "textures",
        "encode",
        &image_path,
        "--format",
        "bc3",
        "-o",
        &loose,
    ]);
    assert!(ok, "{err}");
    let texture = Texture::read(&fs::read(&loose).unwrap()).unwrap();
    assert_eq!(texture.gx2().unwrap().format, 14);
}
