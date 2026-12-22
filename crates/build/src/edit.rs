//! Single edits to the files of an archive.

use lytkit_archive::Darc;
use lytkit_convert::replace_bclim;
use lytkit_format::{Layout, Rgba, TextureFormat};

use crate::Error;

/// Replaces the whole file at `path`.
pub fn replace(darc: &mut Darc, path: &str, data: Vec<u8>) -> Result<(), Error> {
    darc.replace(path, data)
        .map_err(|_| Error::Edit(format!("no file `{path}` in the archive")))
}

/// Replaces a texture with a PNG image and returns the path of the texture.
pub fn retexture(
    darc: &mut Darc,
    name: &str,
    png: &[u8],
    format: Option<TextureFormat>,
) -> Result<String, Error> {
    let path = find(darc, name, ".bclim", "texture")?;
    edit_file(darc, &path, |data| {
        replace_bclim(data, png, format).map_err(|e| e.to_string())
    })?;
    Ok(path)
}

/// Sets the white and black colours of a material and returns the path of the layout.
pub fn recolor(
    darc: &mut Darc,
    layout: &str,
    material: &str,
    white: Option<Rgba>,
    black: Option<Rgba>,
) -> Result<String, Error> {
    let path = find(darc, layout, ".bclyt", "layout")?;
    edit_layout(darc, &path, |layout| {
        let found = layout
            .material_mut(material)
            .ok_or_else(|| format!("material `{material}` not found"))?;
        if let Some(c) = white {
            found.set_white(c);
        }
        if let Some(c) = black {
            found.set_black(c);
        }
        Ok(())
    })?;
    Ok(path)
}

/// Sets the string of a text box pane and returns the path of the layout.
pub fn set_text(darc: &mut Darc, layout: &str, pane: &str, text: &str) -> Result<String, Error> {
    let path = find(darc, layout, ".bclyt", "layout")?;
    edit_layout(darc, &path, |layout| {
        layout
            .pane_mut(pane)
            .ok_or_else(|| format!("pane `{pane}` not found"))?
            .pane
            .set_text(text)
            .map_err(|e| format!("{pane}: {e}"))
    })?;
    Ok(path)
}

/// Parses a colour written as `#RRGGBB`, `#RRGGBBAA` or `R,G,B[,A]`.
pub fn parse_color(s: &str) -> Result<Rgba, Error> {
    let invalid = || Error::Edit(format!("invalid colour `{s}`"));
    let trimmed = s.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let values: Vec<u8> =
        if matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| invalid()))
                .collect::<Result<_, _>>()?
        } else {
            trimmed
                .split(',')
                .map(|p| p.trim().parse().map_err(|_| invalid()))
                .collect::<Result<_, _>>()?
        };
    match values[..] {
        [r, g, b] => Ok(Rgba::new(r, g, b, 255)),
        [r, g, b, a] => Ok(Rgba::new(r, g, b, a)),
        _ => Err(invalid()),
    }
}

// The path of the file that `query` names, by full path or by file name with or without `ext`.
fn find(darc: &Darc, query: &str, ext: &str, kind: &str) -> Result<String, Error> {
    let norm = query.replace('\\', "/");
    let with_ext = if norm.to_ascii_lowercase().ends_with(ext) {
        norm.clone()
    } else {
        format!("{norm}{ext}")
    };
    let files = darc.files();
    files
        .iter()
        .find(|(path, _)| *path == norm)
        .or_else(|| {
            files.iter().find(|(_, file)| {
                file.name.eq_ignore_ascii_case(&norm) || file.name.eq_ignore_ascii_case(&with_ext)
            })
        })
        .map(|(path, _)| path.clone())
        .ok_or_else(|| Error::Edit(format!("{kind} `{query}` not found")))
}

fn edit_file(
    darc: &mut Darc,
    path: &str,
    change: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<(), Error> {
    let file = darc
        .file_mut(path)
        .ok_or_else(|| Error::Edit(format!("no file `{path}` in the archive")))?;
    file.data = change(&file.data).map_err(|e| Error::Edit(format!("{path}: {e}")))?;
    Ok(())
}

fn edit_layout(
    darc: &mut Darc,
    path: &str,
    change: impl FnOnce(&mut Layout) -> Result<(), String>,
) -> Result<(), Error> {
    edit_file(darc, path, |data| {
        let mut layout = Layout::read(data).map_err(|e| e.to_string())?;
        change(&mut layout)?;
        layout.write().map_err(|e| e.to_string())
    })
}
