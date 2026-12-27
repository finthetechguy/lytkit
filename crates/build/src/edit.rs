//! Single edits to the files of an archive.

use lytkit_archive::Darc;
use lytkit_convert::{decode_png, format_name, loses_colour, pixel_format, replace_bclim};
use lytkit_format::{Layout, Rgba, Texture, TextureFormat};

use crate::Error;

/// Replaces the whole file at `path`.
pub fn replace(darc: &mut Darc, path: &str, data: Vec<u8>) -> Result<(), Error> {
    darc.replace(path, data)
        .map_err(|_| Error::Edit(format!("no file `{path}` in the archive")))
}

/// A replaced texture.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Retextured {
    /// Path of the texture.
    pub path: String,
    /// Set when the texture format cannot hold the colour of the PNG.
    pub warning: Option<String>,
}

/// Replaces a texture with a PNG image.
pub fn retexture(
    darc: &mut Darc,
    name: &str,
    png: &[u8],
    format: Option<TextureFormat>,
) -> Result<Retextured, Error> {
    let path = find(darc, name, &[".bclim", ".bflim"], "texture")?;
    let mut warning = None;
    edit_file(darc, &path, |data| {
        let original = Texture::read(data).map_err(|e| e.to_string())?;
        let target = format.unwrap_or_else(|| pixel_format(&original));
        let image = decode_png(png).map_err(|e| e.to_string())?;
        if loses_colour(&image, target) {
            let target = format_name(target).unwrap_or("unknown");
            warning = Some(format!(
                "{path}: `{target}` has no colour, so the colour of the PNG is lost"
            ));
        }
        replace_bclim(data, png, format).map_err(|e| e.to_string())
    })?;
    Ok(Retextured { path, warning })
}

/// A colour to set, which may leave alpha out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha, or `None` to keep the stored alpha.
    pub a: Option<u8>,
}

impl Color {
    /// The colour to store in place of `old`.
    pub fn over(self, old: Rgba) -> Rgba {
        Rgba::new(self.r, self.g, self.b, self.a.unwrap_or(old.a))
    }
}

/// Sets the white and black colours of a material and returns the path of the layout.
pub fn recolor(
    darc: &mut Darc,
    layout: &str,
    material: &str,
    white: Option<Color>,
    black: Option<Color>,
) -> Result<String, Error> {
    let path = find(darc, layout, &[".bclyt", ".bflyt"], "layout")?;
    edit_layout(darc, &path, |layout| {
        let found = layout
            .material_mut(material)
            .ok_or_else(|| format!("material `{material}` not found"))?;
        if let Some(c) = white {
            found.set_white(c.over(found.white));
        }
        if let Some(c) = black {
            found.set_black(c.over(found.black));
        }
        Ok(())
    })?;
    Ok(path)
}

/// Sets the string of a text box pane and returns the path of the layout.
pub fn set_text(darc: &mut Darc, layout: &str, pane: &str, text: &str) -> Result<String, Error> {
    let path = find(darc, layout, &[".bclyt", ".bflyt"], "layout")?;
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
pub fn parse_color(s: &str) -> Result<Color, Error> {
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
        [r, g, b] => Ok(Color { r, g, b, a: None }),
        [r, g, b, a] => Ok(Color {
            r,
            g,
            b,
            a: Some(a),
        }),
        _ => Err(invalid()),
    }
}

// The path of the file that `query` names, by full path or by file name with or without one of `exts`.
fn find(darc: &Darc, query: &str, exts: &[&str], kind: &str) -> Result<String, Error> {
    let norm = query.replace('\\', "/");
    let named = |file: &str| {
        // A SARC file name holds the whole path.
        let file = file.rsplit('/').next().unwrap_or(file);
        file.eq_ignore_ascii_case(&norm)
            || exts
                .iter()
                .any(|ext| file.eq_ignore_ascii_case(&format!("{norm}{ext}")))
    };
    let files = darc.files();
    files
        .iter()
        .find(|(path, _)| *path == norm)
        .or_else(|| files.iter().find(|(_, file)| named(&file.name)))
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
