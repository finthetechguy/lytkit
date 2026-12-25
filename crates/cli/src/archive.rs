//! `list`, `extract`, `compress` and `decompress`.

use std::fs;
use std::path::{Component, Path, PathBuf};

use lytkit_archive::Compression;

use crate::Input;

pub(crate) fn list(path: &Path) -> Result<(), String> {
    let darc = Input::load(path)?.archive(path)?;
    for (name, file) in darc.files() {
        outln!("{:>10}  {name}", file.data.len());
    }
    Ok(())
}

pub(crate) fn extract(path: &Path, out: &Path) -> Result<(), String> {
    let darc = Input::load(path)?.archive(path)?;
    let files = darc.files();
    // Check every path first, so a bad archive writes nothing.
    let targets = files
        .iter()
        .map(|(name, _)| safe_path(name).map(|p| out.join(p)))
        .collect::<Result<Vec<_>, _>>()?;
    for (target, (_, file)) in targets.iter().zip(&files) {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(target, &file.data).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    outln!("wrote {} files to {}", files.len(), out.display());
    Ok(())
}

// Keeps a stored path inside the output folder.
fn safe_path(name: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(name.replace('\\', "/"));
    let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
    if !plain || path.as_os_str().is_empty() {
        return Err(format!("archive path `{name}` leaves the output folder"));
    }
    Ok(path)
}

pub(crate) fn compress(
    input: &Path,
    out: &Path,
    lz10: bool,
    blz: bool,
    yaz0: bool,
) -> Result<(), String> {
    let data = fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let compression = if yaz0 {
        Compression::Yaz0
    } else if blz {
        Compression::Blz
    } else if lz10 {
        Compression::Lz10
    } else {
        Compression::Lz11
    };
    let size = data.len();
    let packed = compression
        .encode(data)
        .map_err(|e| format!("{}: {e}", input.display()))?;
    fs::write(out, &packed).map_err(|e| format!("{}: {e}", out.display()))?;
    outln!("{size} -> {} bytes", packed.len());
    Ok(())
}

pub(crate) fn decompress(input: &Path, out: &Path) -> Result<(), String> {
    let data = fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let compression = Compression::detect(&data);
    if compression == Compression::None {
        return Err(format!(
            "{}: not BLZ, LZ10 or LZ11 data or a Yaz0 stream",
            input.display()
        ));
    }
    let raw = compression
        .decode(&data)
        .map_err(|e| format!("{}: {e}", input.display()))?;
    fs::write(out, &raw).map_err(|e| format!("{}: {e}", out.display()))?;
    outln!("{} -> {} bytes", data.len(), raw.len());
    Ok(())
}
