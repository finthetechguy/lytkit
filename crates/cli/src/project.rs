//! `unpack`, `build` and `patch`.

use std::fs;
use std::path::Path;

use lytkit_build::{Edit, Form, Options, Patch};

pub(crate) fn unpack(archive: &Path, out: &Path) -> Result<(), String> {
    let manifest = lytkit_build::unpack_file(archive, out).map_err(|e| e.to_string())?;
    let count = |form| manifest.entries.iter().filter(|e| e.form == form).count();
    println!(
        "wrote {} TOML, {} PNG and {} raw files to {}",
        count(Form::Toml),
        count(Form::Png),
        count(Form::Raw),
        out.display()
    );
    Ok(())
}

pub(crate) fn build(project: &Path, out: &Path, strict_size: bool) -> Result<(), String> {
    let built = lytkit_build::build(project, Options { strict_size }).map_err(|e| e.to_string())?;
    built.changed.iter().for_each(|s| println!("{s}"));
    write(out, &built.data)
}

pub(crate) fn write(out: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(out, data).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {} ({} bytes)", out.display(), data.len());
    Ok(())
}

pub(crate) fn patch(
    archive: &Path,
    replacements: &[String],
    patch_file: Option<&Path>,
    out: &Path,
) -> Result<(), String> {
    let mut patch = match patch_file {
        Some(path) => Patch::load(path).map_err(|e| e.to_string())?,
        None => Patch::default(),
    };
    for spec in replacements {
        let (path, file) = spec
            .split_once('=')
            .ok_or_else(|| format!("expected PATH=file, got `{spec}`"))?;
        patch.edits.push(Edit::Replace {
            path: path.into(),
            file: file.into(),
        });
    }
    let stored = fs::read(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let patched = patch.apply(&stored).map_err(|e| e.to_string())?;
    patched.changed.iter().for_each(|s| println!("{s}"));
    println!(
        "archive: {} -> {} bytes ({:+})",
        patched.old_size,
        patched.data.len(),
        patched.data.len() as i64 - patched.old_size as i64
    );
    write(out, &patched.data)
}
