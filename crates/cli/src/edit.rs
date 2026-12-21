//! `retexture`, `recolor` and `set-text`.

use std::fs;
use std::path::Path;

use lytkit_archive::{Compression, Darc};
use lytkit_convert::replace_bclim;
use lytkit_format::{Layout, Rgba};

use crate::Input;
use crate::textures::parse_format;

pub(crate) fn retexture(
    archive: &Path,
    replacements: &[String],
    format: Option<&str>,
    out: Option<&Path>,
) -> Result<(), String> {
    if replacements.is_empty() {
        return Err("no NAME=file.png replacements given".into());
    }
    let target_format = format.map(parse_format).transpose()?;
    let loaded = Input::load(archive)?;
    let mut darc = loaded.archive(archive)?;
    let files: Vec<String> = darc.files().into_iter().map(|(n, _)| n).collect();

    for spec in replacements {
        let (name, file_path) = spec
            .split_once('=')
            .ok_or_else(|| format!("expected NAME=file.png, got `{spec}`"))?;
        let entry_path = resolve_entry(&files, name, ".bclim")
            .ok_or_else(|| format!("texture `{name}` not found in {}", archive.display()))?;
        let png = fs::read(file_path).map_err(|e| format!("{file_path}: {e}"))?;
        let entry = darc
            .file_mut(&entry_path)
            .ok_or_else(|| format!("texture `{entry_path}` not found"))?;
        entry.data = replace_bclim(&entry.data, &png, target_format)
            .map_err(|e| format!("{entry_path}: {e}"))?;
        println!("replaced {entry_path}");
    }

    write_archive(&darc, loaded.compressed, out.unwrap_or(archive))
}

pub(crate) fn recolor(
    archive: &Path,
    layout_name: &str,
    material_name: &str,
    white: Option<&str>,
    black: Option<&str>,
    out: Option<&Path>,
) -> Result<(), String> {
    if white.is_none() && black.is_none() {
        return Err("pass --white and/or --black".into());
    }
    let white = white.map(parse_color).transpose()?;
    let black = black.map(parse_color).transpose()?;
    let loaded = Input::load(archive)?;
    let mut darc = loaded.archive(archive)?;
    let entry_path = find_layout_entry(&darc, layout_name, archive)?;
    let entry = darc
        .file_mut(&entry_path)
        .ok_or_else(|| format!("layout `{entry_path}` not found"))?;
    let mut layout = Layout::read(&entry.data).map_err(|e| format!("{entry_path}: {e}"))?;
    let mat = layout
        .material_mut(material_name)
        .ok_or_else(|| format!("material `{material_name}` not found in `{entry_path}`"))?;
    if let Some(c) = white {
        mat.set_white(c);
    }
    if let Some(c) = black {
        mat.set_black(c);
    }
    entry.data = layout.write().map_err(|e| format!("{entry_path}: {e}"))?;
    println!("recolored {material_name} in {entry_path}");
    write_archive(&darc, loaded.compressed, out.unwrap_or(archive))
}

pub(crate) fn set_text(
    archive: &Path,
    layout_name: &str,
    pane_name: &str,
    text: &str,
    out: Option<&Path>,
) -> Result<(), String> {
    let loaded = Input::load(archive)?;
    let mut darc = loaded.archive(archive)?;
    let entry_path = find_layout_entry(&darc, layout_name, archive)?;
    let entry = darc
        .file_mut(&entry_path)
        .ok_or_else(|| format!("layout `{entry_path}` not found"))?;
    let mut layout = Layout::read(&entry.data).map_err(|e| format!("{entry_path}: {e}"))?;
    let node = layout
        .pane_mut(pane_name)
        .ok_or_else(|| format!("pane `{pane_name}` not found in `{entry_path}`"))?;
    node.pane
        .set_text(text)
        .map_err(|e| format!("{pane_name}: {e}"))?;
    entry.data = layout.write().map_err(|e| format!("{entry_path}: {e}"))?;
    println!("updated {pane_name} in {entry_path}");
    write_archive(&darc, loaded.compressed, out.unwrap_or(archive))
}

fn find_layout_entry(darc: &Darc, name: &str, archive: &Path) -> Result<String, String> {
    let files: Vec<String> = darc.files().into_iter().map(|(n, _)| n).collect();
    resolve_entry(&files, name, ".bclyt")
        .ok_or_else(|| format!("layout `{name}` not found in {}", archive.display()))
}

fn resolve_entry(files: &[String], query: &str, ext: &str) -> Option<String> {
    let norm = query.replace('\\', "/");
    if let Some(f) = files.iter().find(|f| f.replace('\\', "/") == norm) {
        return Some(f.clone());
    }
    let with_ext = if norm.to_ascii_lowercase().ends_with(ext) {
        norm.clone()
    } else {
        format!("{norm}{ext}")
    };
    files
        .iter()
        .find(|f| {
            let p = f.replace('\\', "/");
            let file_name = p.rsplit('/').next().unwrap_or(&p);
            file_name.eq_ignore_ascii_case(&norm) || file_name.eq_ignore_ascii_case(&with_ext)
        })
        .cloned()
}

fn write_archive(darc: &Darc, compressed: bool, dest: &Path) -> Result<(), String> {
    let compression = if compressed {
        Compression::Lz11
    } else {
        Compression::None
    };
    let bytes = darc
        .write_container(compression)
        .map_err(|e| format!("{}: {e}", dest.display()))?;
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(dest, &bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
    println!("wrote {} ({} bytes)", dest.display(), bytes.len());
    Ok(())
}

fn parse_color(s: &str) -> Result<Rgba, String> {
    let trimmed = s.trim();
    if let Some(hex) = trimmed.strip_prefix('#').or(Some(trimmed))
        && (hex.len() == 6 || hex.len() == 8)
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let r = u8::from_str_radix(&hex[0..2], 16).map_err(|e| e.to_string())?;
        let g = u8::from_str_radix(&hex[2..4], 16).map_err(|e| e.to_string())?;
        let b = u8::from_str_radix(&hex[4..6], 16).map_err(|e| e.to_string())?;
        let a = if hex.len() == 8 {
            u8::from_str_radix(&hex[6..8], 16).map_err(|e| e.to_string())?
        } else {
            255
        };
        return Ok(Rgba::new(r, g, b, a));
    }
    let parts: Vec<&str> = trimmed.split(',').collect();
    if parts.len() == 3 || parts.len() == 4 {
        let parse = |p: &str| {
            p.trim()
                .parse::<u8>()
                .map_err(|_| format!("invalid colour `{s}`"))
        };
        let r = parse(parts[0])?;
        let g = parse(parts[1])?;
        let b = parse(parts[2])?;
        let a = if parts.len() == 4 {
            parse(parts[3])?
        } else {
            255
        };
        return Ok(Rgba::new(r, g, b, a));
    }
    Err(format!("invalid colour `{s}`"))
}
