//! `retexture`, `recolor` and `set-text`.

use std::fs;
use std::path::Path;

use lytkit_build::{Archive, edit};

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
    let mut loaded = open(archive)?;

    for spec in replacements {
        let (name, file_path) = spec
            .split_once('=')
            .ok_or_else(|| format!("expected NAME=file.png, got `{spec}`"))?;
        let png = fs::read(file_path).map_err(|e| format!("{file_path}: {e}"))?;
        let done = edit::retexture(&mut loaded.files, name, &png, target_format)
            .map_err(|e| format!("{}: {e}", archive.display()))?;
        if let Some(warning) = done.warning {
            errln!("warning: {warning}");
        }
        outln!("replaced {}", done.path);
    }

    save(&loaded, out.unwrap_or(archive))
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
    let parse = |c| edit::parse_color(c).map_err(|e| e.to_string());
    let white = white.map(parse).transpose()?;
    let black = black.map(parse).transpose()?;
    let mut loaded = open(archive)?;
    let path = edit::recolor(&mut loaded.files, layout_name, material_name, white, black)
        .map_err(|e| format!("{}: {e}", archive.display()))?;
    outln!("recolored {material_name} in {path}");
    save(&loaded, out.unwrap_or(archive))
}

pub(crate) fn set_text(
    archive: &Path,
    layout_name: &str,
    pane_name: &str,
    text: &str,
    out: Option<&Path>,
) -> Result<(), String> {
    let mut loaded = open(archive)?;
    let path = edit::set_text(&mut loaded.files, layout_name, pane_name, text)
        .map_err(|e| format!("{}: {e}", archive.display()))?;
    outln!("updated {pane_name} in {path}");
    save(&loaded, out.unwrap_or(archive))
}

fn open(path: &Path) -> Result<Archive, String> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Archive::read(&data).map_err(|e| format!("{}: {e}", path.display()))
}

fn save(archive: &Archive, dest: &Path) -> Result<(), String> {
    let bytes = archive
        .write()
        .map_err(|e| format!("{}: {e}", dest.display()))?;
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(dest, &bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
    outln!("wrote {} ({} bytes)", dest.display(), bytes.len());
    Ok(())
}
