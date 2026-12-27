//! Errors of the session.

use std::fmt;

/// Why an archive could not be opened, changed or written.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The archive could not be read or written.
    Archive(lytkit_build::Error),
    /// The archive has no file with this path.
    NoFile(String),
    /// A file in the archive could not be read or written.
    File {
        /// Path inside the archive.
        path: String,
        /// The cause.
        error: lytkit_format::Error,
    },
    /// A layout or animation could not be changed as asked.
    Format(lytkit_format::Error),
    /// A change is not allowed.
    Refused(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Archive(error) => error.fmt(f),
            Error::NoFile(path) => write!(f, "no file `{path}` in the archive"),
            Error::File { path, error } => write!(f, "{path}: {error}"),
            // The offset of a refused edit has no meaning.
            Error::Format(error) => error.kind().fmt(f),
            Error::Refused(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Archive(error) => Some(error),
            Error::File { error, .. } | Error::Format(error) => Some(error),
            _ => None,
        }
    }
}

impl From<lytkit_build::Error> for Error {
    fn from(error: lytkit_build::Error) -> Self {
        Error::Archive(error)
    }
}

impl From<lytkit_format::Error> for Error {
    fn from(error: lytkit_format::Error) -> Self {
        Error::Format(error)
    }
}
