//! `unpack`.

use std::path::Path;

use lytkit_build::Form;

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
