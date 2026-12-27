//! Unpack, build and patch layout archives.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod archive;
mod check;
pub mod edit;
mod manifest;
mod pack;
mod patch;
mod unpack;

use std::fmt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub use archive::Archive;
pub use check::{Warning, check, check_with};
pub use manifest::{
    ArchiveInfo, ArchiveKind, ByteOrder, CompressionKind, Entry, Form, MANIFEST_NAME,
    MANIFEST_VERSION, Manifest,
};
pub use pack::{Built, FileSize, Options, build};
pub use patch::{Edit, Patch, Patched};
pub use unpack::{unpack, unpack_file};

/// Why an archive or project operation failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// A file could not be read or written.
    Io {
        /// The file.
        path: PathBuf,
        /// The cause.
        error: std::io::Error,
    },
    /// The project manifest is not valid.
    Manifest(String),
    /// Files listed in the manifest do not exist.
    Missing(Vec<PathBuf>),
    /// An archive could not be read or written, or cannot be kept as a project.
    Archive(String),
    /// A project file could not be turned back into an archive file.
    Source {
        /// Path inside the archive.
        path: String,
        /// The cause.
        message: String,
    },
    /// An edit could not be applied.
    Edit(String),
    /// Files grew and strict sizes were asked for.
    Grew(Vec<FileSize>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Error::Manifest(msg) => write!(f, "invalid project: {msg}"),
            Error::Archive(msg) | Error::Edit(msg) => f.write_str(msg),
            Error::Source { path, message } => write!(f, "{path}: {message}"),
            Error::Grew(files) => {
                write!(f, "files are larger than the originals:")?;
                files.iter().try_for_each(|s| write!(f, "\n  {s}"))
            }
            Error::Missing(paths) => {
                write!(f, "missing project files:")?;
                paths
                    .iter()
                    .try_for_each(|p| write!(f, "\n  {}", p.display()))
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { error, .. } => Some(error),
            _ => None,
        }
    }
}

pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    std::fs::read(path).map_err(|error| Error::Io {
        path: path.to_path_buf(),
        error,
    })
}

pub(crate) fn write_file(path: &Path, data: &[u8]) -> Result<(), Error> {
    let fail = |error| Error::Io {
        path: path.to_path_buf(),
        error,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(fail)?;
    }
    std::fs::write(path, data).map_err(fail)
}

/// The SHA-256 of `data` as lowercase hex.
pub fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
