//! `retexture`, `recolor` and `set-text`.

use std::fs;
use std::path::Path;

use lytkit_archive::{Darc, Sarc};
use lytkit_build::edit;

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

    for spec in replacements {
        let (name, file_path) = spec
            .split_once('=')
            .ok_or_else(|| format!("expected NAME=file.png, got `{spec}`"))?;
        let png = fs::read(file_path).map_err(|e| format!("{file_path}: {e}"))?;
        let done = edit::retexture(&mut darc, name, &png, target_format)
            .map_err(|e| format!("{}: {e}", archive.display()))?;
        if let Some(warning) = done.warning {
            errln!("warning: {warning}");
        }
        outln!("replaced {}", done.path);
    }

    write_archive(&darc, &loaded, out.unwrap_or(archive))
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
    let loaded = Input::load(archive)?;
    let mut darc = loaded.archive(archive)?;
    let path = edit::recolor(&mut darc, layout_name, material_name, white, black)
        .map_err(|e| format!("{}: {e}", archive.display()))?;
    outln!("recolored {material_name} in {path}");
    write_archive(&darc, &loaded, out.unwrap_or(archive))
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
    let path = edit::set_text(&mut darc, layout_name, pane_name, text)
        .map_err(|e| format!("{}: {e}", archive.display()))?;
    outln!("updated {pane_name} in {path}");
    write_archive(&darc, &loaded, out.unwrap_or(archive))
}

fn write_archive(darc: &Darc, loaded: &Input, dest: &Path) -> Result<(), String> {
    let bytes = if loaded.data.starts_with(b"SARC") {
        let mut sarc = Sarc::read(&loaded.data).map_err(|e| e.to_string())?;
        sarc.update(darc).map_err(|e| e.to_string())?;
        sarc.write()
            .and_then(|raw| loaded.compression.encode_like(raw, &loaded.start))
    } else {
        darc.write_container(loaded.compression)
    }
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
