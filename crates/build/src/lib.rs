//! Unpack, build and patch layout archives.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

pub mod manifest;

use std::fmt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub use manifest::{ArchiveInfo, Entry, Form, MANIFEST_NAME, Manifest};

/// Why an archive or project operation failed.
#[derive(Debug)]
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
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { path, error } => write!(f, "{}: {error}", path.display()),
            Error::Manifest(msg) => write!(f, "invalid project: {msg}"),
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

/// The SHA-256 of `data` as lowercase hex.
pub fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
