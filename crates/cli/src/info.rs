//! `info`: a summary of any supported file.

use std::collections::BTreeMap;
use std::path::Path;

use lytkit_archive::{Compression, Darc};
use lytkit_format::{Animation, Endian, FileKind, Flavor, Font, Layout, Texture, identify};
use serde_json::{Value, json};

use crate::{Input, print_json, version_string};

pub(crate) fn run(path: &Path, as_json: bool) -> Result<(), String> {
    let input = Input::load(path)?;
    let fail = |e: lytkit_format::Error| format!("{}: {e}", path.display());
    let mut v = if input.is_archive() {
        let view = input.archive(path)?;
        let mut value = archive(&view);
        if input.data.starts_with(b"SARC") {
            value["magic"] = json!("SARC");
            value["version"] = json!(format!("{}.{}", view.version >> 8, view.version & 255));
        }
        value
    } else {
        let id = identify(&input.data)
            .ok_or_else(|| format!("{}: not a known file type", path.display()))?;
        let mut v = match id.kind {
            FileKind::Layout => layout(&Layout::read(&input.data).map_err(fail)?),
            FileKind::Animation => animation(&Animation::read(&input.data).map_err(fail)?),
            FileKind::Texture => texture(&Texture::read(&input.data).map_err(fail)?),
            FileKind::Font => font(&Font::read(&input.data).map_err(fail)?),
            _ => return Err(format!("{}: file type is not supported", path.display())),
        };
        v["magic"] = json!(String::from_utf8_lossy(&id.kind.magic(id.flavor)));
        v["flavor"] = json!(match id.flavor {
            Flavor::Ctr => "3ds",
            Flavor::Cafe => "wiiu",
            Flavor::Nx => "switch",
            _ => "unknown",
        });
        v["endian"] = json!(endian(id.endian));
        v["version"] = json!(version_string(id.version));
        v["known_version"] = json!(id.is_known_version());
        v
    };
    v["compressed"] = json!(input.compression != Compression::None);
    v["size"] = json!(input.data.len());
    if as_json {
        print_json(&v);
    } else {
        print_text(&v, 0);
    }
    Ok(())
}

fn endian(e: Endian) -> &'static str {
    match e {
        Endian::Little => "little",
        Endian::Big => "big",
    }
}

fn archive(darc: &Darc) -> Value {
    let files = darc.files();
    let mut kinds = BTreeMap::<String, usize>::new();
    for (path, _) in &files {
        let ext = path.rsplit_once('.').map_or("", |(_, e)| e);
        *kinds.entry(ext.to_ascii_lowercase()).or_default() += 1;
    }
    json!({
        "kind": "archive",
        "magic": "darc",
        "endian": endian(darc.endian),
        "version": version_string(darc.version),
        "files": files.len(),
        "extensions": kinds,
    })
}

fn layout(l: &Layout) -> Value {
    let info = l.info();
    json!({
        "kind": "layout",
        "width": info.map(|i| i.width),
        "height": info.map(|i| i.height),
        "panes": l.panes().count(),
        "groups": l.root_group().map_or(0, |g| g.iter().count()),
        "materials": l.materials().len(),
        "textures": l.textures(),
        "fonts": l.fonts(),
    })
}

fn animation(a: &Animation) -> Value {
    let tag = a.tag();
    let info = a.info();
    json!({
        "kind": "animation",
        "name": tag.map(|t| t.name.as_str()),
        "start_frame": tag.map(|t| t.start_frame),
        "end_frame": tag.map(|t| t.end_frame),
        "groups": tag.map_or(Vec::new(), |t| t.groups.iter().map(|g| g.name.to_string()).collect()),
        "frame_size": info.map(|i| i.frame_size),
        "loop": info.map(|i| i.is_loop()),
        "entries": info.map_or(0, |i| i.entries.len()),
        "textures": info.map_or(&[][..], |i| &i.textures),
    })
}

fn texture(t: &Texture) -> Value {
    json!({
        "kind": "texture",
        "width": t.width,
        "height": t.height,
        "format": format!("{:?}", t.format),
        "data_size": t.data.len(),
        "size_matches_format": t.size_matches_format(),
    })
}

fn font(f: &Font) -> Value {
    let maps = f
        .blocks
        .iter()
        .filter(|b| matches!(b, lytkit_format::font::FontBlock::Map(_)))
        .count();
    json!({
        "kind": "font",
        "line_feed": f.info().map(|i| i.line_feed),
        "encoding": f.info().map(|i| i.encoding),
        "cell_width": f.glyphs().map(|g| g.cell_width),
        "cell_height": f.glyphs().map(|g| g.cell_height),
        "sheets": f.glyphs().map(|g| g.sheet_count),
        "char_maps": maps,
    })
}

fn print_text(v: &Value, indent: usize) {
    let Some(map) = v.as_object() else {
        return;
    };
    for (key, value) in map {
        let pad = "  ".repeat(indent);
        match value {
            Value::Object(_) => {
                outln!("{pad}{key}");
                print_text(value, indent + 1);
            }
            Value::Array(items) => {
                let items: Vec<String> = items.iter().map(plain).collect();
                outln!("{pad}{key:<20} {}", items.join(", "));
            }
            _ => outln!("{pad}{key:<20} {}", plain(value)),
        }
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        v => v.to_string(),
    }
}
