//! `project.toml`: what an unpacked archive holds and how to put the archive back together.

use std::path::{Component, Path};

use lytkit_archive::Compression;
use serde::{Deserialize, Serialize};

use crate::Error;

/// File name of the manifest inside a project folder.
pub const MANIFEST_NAME: &str = "project.toml";

/// The manifest version written and accepted.
pub const MANIFEST_VERSION: u32 = 1;

/// The contents of `project.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Version of the manifest layout.
    pub version: u32,
    /// The archive itself.
    pub archive: ArchiveInfo,
    /// Directories and files in archive order.
    #[serde(rename = "entry", default)]
    pub entries: Vec<Entry>,
}

/// How the archive is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveInfo {
    /// The archive kind.
    pub kind: ArchiveKind,
    /// The compression around the archive.
    pub compression: CompressionKind,
    /// Byte order of the archive.
    pub byte_order: ByteOrder,
    /// Version field of the archive header.
    pub format_version: u32,
    /// Name of the root directory, normally empty.
    #[serde(default)]
    pub root: String,
    /// Project path of the original archive file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    /// Hash of the original archive file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// Archive kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ArchiveKind {
    /// A darc archive.
    Darc,
    /// A SARC archive.
    Sarc,
}

/// Compression kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum CompressionKind {
    /// Not compressed.
    None,
    /// LZ11.
    Lz11,
    /// LZ10.
    Lz10,
    /// Backward LZ.
    Blz,
    /// Yaz0.
    Yaz0,
}

impl From<Compression> for CompressionKind {
    fn from(compression: Compression) -> Self {
        match compression {
            Compression::Lz11 => CompressionKind::Lz11,
            Compression::Yaz0 => CompressionKind::Yaz0,
            Compression::Blz => CompressionKind::Blz,
            Compression::Lz10 => CompressionKind::Lz10,
            _ => CompressionKind::None,
        }
    }
}

/// Byte orders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ByteOrder {
    /// Little-endian.
    Little,
    /// Big-endian.
    Big,
}

/// How an entry is kept in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Form {
    /// A directory.
    Dir,
    /// A layout or animation as TOML.
    Toml,
    /// A texture as PNG.
    Png,
    /// The file as it is.
    Raw,
}

/// One directory or file of the archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Path inside the archive, with `/` between names.
    pub path: String,
    /// How the entry is kept.
    pub form: Form,
    /// Project path of the editable file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Hash of the editable file as unpacked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hash: Option<String>,
    /// Project path of the original file from the archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    /// Hash of the original file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// Data alignment in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<u32>,
    /// Texture format of a PNG entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

impl Entry {
    /// A directory entry.
    pub fn dir(path: impl Into<String>) -> Entry {
        Entry {
            path: path.into(),
            form: Form::Dir,
            source: None,
            source_hash: None,
            original: None,
            hash: None,
            align: None,
            format: None,
        }
    }
}

impl Manifest {
    /// Parses and checks the manifest text, without looking for files.
    pub fn parse(text: &str) -> Result<Manifest, Error> {
        let manifest: Manifest =
            toml::from_str(text).map_err(|e| Error::Manifest(e.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Reads `project.toml` and checks that every listed file exists.
    pub fn load(path: &Path) -> Result<Manifest, Error> {
        let text = String::from_utf8(crate::read_file(path)?)
            .map_err(|_| Error::Manifest("the manifest is not UTF-8".into()))?;
        let manifest = Manifest::parse(&text)?;
        let dir = path.parent().unwrap_or(Path::new(""));
        let missing: Vec<_> = manifest
            .project_files()
            .map(|p| dir.join(p))
            .filter(|p| !p.is_file())
            .collect();
        if missing.is_empty() {
            Ok(manifest)
        } else {
            Err(Error::Missing(missing))
        }
    }

    /// The manifest as TOML text.
    pub fn to_toml(&self) -> Result<String, Error> {
        toml::to_string(self).map_err(|e| Error::Manifest(e.to_string()))
    }

    // Every project path that the manifest names.
    fn project_files(&self) -> impl Iterator<Item = &str> {
        let entries = self
            .entries
            .iter()
            .flat_map(|e| [e.source.as_deref(), e.original.as_deref()]);
        std::iter::once(self.archive.original.as_deref())
            .chain(entries)
            .flatten()
    }

    fn validate(&self) -> Result<(), Error> {
        let fail = |msg: String| Err(Error::Manifest(msg));
        if self.version != MANIFEST_VERSION {
            return fail(format!("unsupported manifest version {}", self.version));
        }
        for path in self.project_files() {
            if !is_inside(path) {
                return fail(format!("`{path}` is not a path inside the project folder"));
            }
        }
        for e in &self.entries {
            let bad_name = |n: &str| n.is_empty() || n == ".." || n.contains(['\\', '\0']);
            if e.path.split('/').any(bad_name) {
                return fail(format!("`{}` is not an archive path", e.path));
            }
            if e.form == Form::Dir && e.source.is_some() {
                return fail(format!("directory `{}` has a source", e.path));
            }
            if e.form != Form::Dir && e.source.is_none() {
                return fail(format!("file `{}` has no source", e.path));
            }
            if e.align.is_some_and(|a| !a.is_power_of_two() || a > 0x1000) {
                return fail(format!(
                    "`{}`: alignment must be a power of two up to 4096",
                    e.path
                ));
            }
        }
        Ok(())
    }
}

/// True if `path` stays inside the folder that holds it.
pub(crate) fn is_inside(path: &str) -> bool {
    let mut parts = Path::new(path).components().peekable();
    parts.peek().is_some() && parts.all(|c| matches!(c, Component::Normal(_)))
}
