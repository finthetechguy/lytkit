//! Editing an archive file without unpacking it.

use std::path::{Path, PathBuf};

use lytkit_archive::Darc;
use lytkit_convert::format_from_name;
use serde::Deserialize;

use crate::pack::{finish, size_changes};
use crate::unpack::read_archive;
use crate::{Error, FileSize, edit, read_file};

/// A list of edits, as read from a `patch.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    /// Edits in the order to apply them.
    #[serde(rename = "edit", default)]
    pub edits: Vec<Edit>,
}

/// One edit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Edit {
    /// Replace a whole file.
    Replace {
        /// Path inside the archive.
        path: String,
        /// The new contents.
        file: PathBuf,
    },
    /// Set the string of a text box pane.
    SetText {
        /// Layout name.
        layout: String,
        /// Pane name.
        pane: String,
        /// The new string.
        text: String,
    },
    /// Set the colours of a material.
    Recolor {
        /// Layout name.
        layout: String,
        /// Material name.
        material: String,
        /// New white colour.
        white: Option<String>,
        /// New black colour.
        black: Option<String>,
    },
    /// Replace a texture with a PNG image.
    Retexture {
        /// Texture name.
        texture: String,
        /// The PNG file.
        file: PathBuf,
        /// Texture format, the current one if not given.
        format: Option<String>,
    },
}

/// A patched archive.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Patched {
    /// The archive file.
    pub data: Vec<u8>,
    /// The archive before compression.
    pub darc: Darc,
    /// Every file that changed.
    pub changed: Vec<FileSize>,
    /// Size of the archive file before the patch.
    pub old_size: usize,
    /// Edits that applied but lost part of the input.
    pub warnings: Vec<String>,
}

impl Patch {
    /// Reads a `patch.toml`, with file paths taken from the folder of the patch.
    pub fn load(path: &Path) -> Result<Patch, Error> {
        let fail = |message: String| Error::Edit(format!("{}: {message}", path.display()));
        let text = String::from_utf8(read_file(path)?)
            .map_err(|_| fail("the patch is not UTF-8".into()))?;
        let mut patch: Patch = toml::from_str(&text).map_err(|e| fail(e.to_string()))?;
        let dir = path.parent().unwrap_or(Path::new(""));
        for edit in &mut patch.edits {
            if let Edit::Replace { file, .. } | Edit::Retexture { file, .. } = edit {
                *file = dir.join(&*file);
            }
        }
        Ok(patch)
    }

    /// Applies the edits to an archive file, plain or compressed.
    pub fn apply(&self, stored: &[u8]) -> Result<Patched, Error> {
        let (original, compression, kind) = read_archive(stored)?;
        let mut darc = original.clone();
        let mut warnings = Vec::new();
        for edit in &self.edits {
            warnings.extend(apply(&mut darc, edit)?);
        }
        let (data, _) = finish(&darc, Some(stored), compression, kind)?;
        Ok(Patched {
            changed: size_changes(&original, &darc),
            data,
            darc,
            old_size: stored.len(),
            warnings,
        })
    }
}

// Returns the warning of the edit, if any.
fn apply(darc: &mut Darc, change: &Edit) -> Result<Option<String>, Error> {
    match change {
        Edit::Replace { path, file } => edit::replace(darc, path, read_file(file)?).map(|()| None),
        Edit::SetText { layout, pane, text } => {
            edit::set_text(darc, layout, pane, text).map(|_| None)
        }
        Edit::Recolor {
            layout,
            material,
            white,
            black,
        } => {
            if white.is_none() && black.is_none() {
                return Err(Error::Edit("a recolor needs `white` or `black`".into()));
            }
            let white = white.as_deref().map(edit::parse_color).transpose()?;
            let black = black.as_deref().map(edit::parse_color).transpose()?;
            edit::recolor(darc, layout, material, white, black).map(|_| None)
        }
        Edit::Retexture {
            texture,
            file,
            format,
        } => {
            let format = format
                .as_deref()
                .map(|n| {
                    format_from_name(n)
                        .ok_or_else(|| Error::Edit(format!("unknown texture format `{n}`")))
                })
                .transpose()?;
            Ok(edit::retexture(darc, texture, &read_file(file)?, format)?.warning)
        }
    }
}
