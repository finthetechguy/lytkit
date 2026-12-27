//! An archive file opened for changes.

use lytkit_archive::{Compression, Darc};

use crate::pack::{finish, size_changes};
use crate::unpack::read_archive;
use crate::{ArchiveKind, Error, FileSize};

/// A darc or SARC archive that can be changed and written back in its original form.
///
/// ```
/// # let files = lytkit_testkit::fixtures::all();
/// # let data = files.iter().find(|(n, _)| n == "archive_LZ.bin").map(|(_, d)| d).unwrap();
/// use lytkit_build::{Archive, edit};
///
/// // `data` holds the bytes of an archive file.
/// let mut archive = Archive::read(data)?;
/// assert_eq!(archive.write()?, *data);
///
/// edit::set_text(&mut archive.files, "layout", "T_Text", "Ready")?;
/// for change in archive.changes() {
///     println!("{change}");
/// }
/// # assert_eq!(archive.changes().len(), 1);
/// # Ok::<(), lytkit_build::Error>(())
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Archive {
    /// The files, for reading and changing.
    pub files: Darc,
    original: Darc,
    stored: Vec<u8>,
    compression: Compression,
    kind: ArchiveKind,
}

impl Archive {
    /// Reads an archive file, plain or compressed.
    pub fn read(stored: &[u8]) -> Result<Archive, Error> {
        let (files, compression, kind) = read_archive(stored)?;
        Ok(Archive {
            original: files.clone(),
            files,
            stored: stored.to_vec(),
            compression,
            kind,
        })
    }

    /// The archive kind.
    pub fn kind(&self) -> ArchiveKind {
        self.kind
    }

    /// The compression around the archive.
    pub fn compression(&self) -> Compression {
        self.compression
    }

    /// The files as they were read.
    pub fn original(&self) -> &Darc {
        &self.original
    }

    /// The archive file as it was read.
    pub fn stored(&self) -> &[u8] {
        &self.stored
    }

    /// Every file that differs from the file that was read, with its old and new size.
    pub fn changes(&self) -> Vec<FileSize> {
        size_changes(&self.original, &self.files)
    }

    /// The archive file with the current files, which has the original bytes if nothing changed.
    pub fn write(&self) -> Result<Vec<u8>, Error> {
        finish(&self.files, Some(&self.stored), self.compression, self.kind).map(|(data, _)| data)
    }
}
