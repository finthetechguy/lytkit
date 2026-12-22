//! `tree`: the pane tree of a layout, alone or inside an archive.

use std::path::Path;

use lytkit_archive::Compression;
use lytkit_format::layout::{Material, PaneKind, PaneNode};
use lytkit_format::{Layout, Rgba};
use serde_json::{Value, json};

use crate::{Input, print_json};

pub(crate) fn run(path: &Path, wanted: Option<&str>, as_json: bool) -> Result<(), String> {
    let input = Input::load(path)?;
    let mut layouts = Vec::new();
    if input.is_archive() {
        let darc = input.archive(path)?;
        for (name, file) in darc.files() {
            let base = name.rsplit('/').next().unwrap_or(&name);
            let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
            let is_layout = file.data.starts_with(b"CLYT") || file.data.starts_with(b"FLYT");
            if is_layout && wanted.is_none_or(|w| w == name || w == base || w == stem) {
                let layout = Layout::read(&file.data).map_err(|e| format!("{name}: {e}"))?;
                layouts.push((base.to_string(), layout));
            }
        }
        if let (Some(w), true) = (wanted, layouts.is_empty()) {
            return Err(format!("{}: no layout named `{w}`", path.display()));
        }
    } else {
        if wanted.is_some() {
            return Err(format!(
                "{}: a layout name only goes with an archive",
                path.display()
            ));
        }
        let name = path
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let layout = Layout::read(&input.data).map_err(|e| format!("{}: {e}", path.display()))?;
        layouts.push((name, layout));
    }

    if as_json {
        let layouts: Vec<Value> = layouts.iter().map(|(n, l)| layout_json(n, l)).collect();
        print_json(&json!({
            "archive": path.display().to_string(),
            "compressed": input.compression != Compression::None,
            "layouts": layouts,
        }));
        return Ok(());
    }
    for (name, layout) in &layouts {
        let (w, h) = layout.info().map_or((0.0, 0.0), |i| (i.width, i.height));
        println!("{name} ({w}x{h})");
        let materials = layout.materials();
        if let Some(root) = layout.root_pane() {
            print_pane(root, materials, 1);
        }
    }
    Ok(())
}

fn material_index(kind: &PaneKind) -> Option<u16> {
    match kind {
        PaneKind::Picture(p) => Some(p.material),
        PaneKind::Text(t) => Some(t.material),
        PaneKind::Window(w) => Some(w.content.material),
        _ => None,
    }
}

fn material_name(materials: &[Material], index: u16) -> String {
    materials
        .get(usize::from(index))
        .map_or_else(|| format!("#{index}?"), |m| m.name.to_string())
}

fn print_pane(node: &PaneNode, materials: &[Material], depth: usize) {
    let pane = &node.pane;
    let magic = pane.kind.magic();
    let mut line = format!(
        "{}{} {}",
        "  ".repeat(depth),
        String::from_utf8_lossy(&magic),
        pane.name
    );
    if let Some(i) = material_index(&pane.kind) {
        line.push_str(&format!("  [{}]", material_name(materials, i)));
    }
    if !pane.visible() {
        line.push_str("  (hidden)");
    }
    println!("{line}");
    for child in &node.children {
        print_pane(child, materials, depth + 1);
    }
}

fn hex(c: Rgba) -> String {
    c.to_array().iter().map(|b| format!("{b:02x}")).collect()
}

fn pane_json(node: &PaneNode, materials: &[Material]) -> Value {
    let pane = &node.pane;
    let mut v = json!({
        "name": pane.name.to_string(),
        "kind": String::from_utf8_lossy(&pane.kind.magic()),
        "visible": pane.visible(),
        "children": node.children.iter().map(|c| pane_json(c, materials)).collect::<Vec<_>>(),
    });
    if let Some(i) = material_index(&pane.kind) {
        v["material"] = json!(material_name(materials, i));
    }
    v
}

fn layout_json(name: &str, layout: &Layout) -> Value {
    let materials = layout.materials();
    let (w, h) = layout.info().map_or((0.0, 0.0), |i| (i.width, i.height));
    json!({
        "name": name,
        "width": w,
        "height": h,
        "paneCount": layout.panes().count(),
        "textures": layout.textures(),
        "materials": materials.iter().enumerate().map(|(i, m)| json!({
            "index": i,
            "name": m.name.to_string(),
            "malformed": false,
            "black": hex(m.black),
            "white": hex(m.white),
        })).collect::<Vec<_>>(),
        "panes": layout.root_pane().map(|r| pane_json(r, materials)),
    })
}
