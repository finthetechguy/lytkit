//! The files a preview reads: the open archive with its changes, and shared archives.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use lytkit_archive::Darc;
use lytkit_format::Font;
use lytkit_runtime::{Accessor, DarcAccessor};

use crate::Error;
use crate::history::{Content, Files};

/// The files of an archive as it was opened, found by path or by file name in any case.
#[derive(Debug, Default)]
pub(crate) struct Stored {
    data: BTreeMap<String, Arc<[u8]>>,
    // Lowercase paths and file names, with the path of the first file that answers to them.
    names: BTreeMap<String, String>,
}

impl Stored {
    pub(crate) fn new(files: &Darc) -> Stored {
        let mut out = Stored::default();
        let files = files.files();
        for (path, file) in &files {
            let data = || Arc::from(file.data.as_slice());
            out.data.entry(path.clone()).or_insert_with(data);
            out.names
                .entry(path.to_ascii_lowercase())
                .or_insert_with(|| path.clone());
        }
        // A whole path wins over a file name.
        for (path, _) in &files {
            let name = path.rsplit('/').next().unwrap_or(path);
            out.names
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| path.clone());
        }
        out
    }

    pub(crate) fn get(&self, path: &str) -> Option<&Arc<[u8]>> {
        self.data.get(path)
    }
}

/// The open archive with its changes.
pub(crate) struct Changed {
    pub(crate) stored: Arc<Stored>,
    pub(crate) files: Files,
}

impl Accessor for Changed {
    fn find(&self, name: &str) -> Option<Arc<[u8]>> {
        let key = name.trim_start_matches("./").to_ascii_lowercase();
        let path = self.stored.names.get(&key)?;
        match self.files.get(path) {
            Some(content) => content.encode().ok(),
            None => self.stored.get(path).cloned(),
        }
    }
}

/// Archives and fonts that a preview uses besides the open archive.
#[derive(Clone, Default)]
pub struct Shared {
    pub(crate) archives: Vec<Arc<DarcAccessor>>,
    pub(crate) fonts: Vec<(String, Arc<Font>)>,
    pub(crate) system_font: Option<Arc<Font>>,
    // The paths of all files, without contents.
    pub(crate) names: Darc,
}

impl fmt::Debug for Shared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shared")
            .field("archives", &self.archives.len())
            .field(
                "fonts",
                &self.fonts.iter().map(|(n, _)| n).collect::<Vec<_>>(),
            )
            .field("system_font", &self.system_font.is_some())
            .finish()
    }
}

impl Shared {
    /// Nothing besides the open archive.
    pub fn new() -> Shared {
        Shared::default()
    }

    /// Adds an archive or a font file, plain or compressed.
    ///
    /// `name` is the file name. A font whose name starts with `cbf_` is the system font of the 3DS, which
    /// answers to all names of that form.
    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<(), Error> {
        let raw = decode(name, data)?;
        if raw.starts_with(b"CFNT") || raw.starts_with(b"FFNT") {
            if name.to_ascii_lowercase().starts_with("cbf_") {
                return self.set_system_font(name, &raw);
            }
            let font = Font::read(&raw).map_err(|error| in_file(name, error))?;
            self.fonts.push((name.into(), Arc::new(font)));
            self.add_name(name);
        } else {
            let files = lytkit_archive::read_files(&raw).map_err(|error| in_file(name, error))?;
            for (path, _) in files.files() {
                self.add_name(&path);
            }
            self.archives.push(Arc::new(DarcAccessor::new(&files)));
        }
        Ok(())
    }

    /// Uses a font file, plain or compressed, for all names that start with `cbf_`.
    pub fn set_system_font(&mut self, name: &str, data: &[u8]) -> Result<(), Error> {
        let raw = decode(name, data)?;
        let font = Font::read(&raw).map_err(|error| in_file(name, error))?;
        self.system_font = Some(Arc::new(font));
        Ok(())
    }

    // The first of two files with the same path is the one that is used.
    fn add_name(&mut self, path: &str) {
        let _ = self.names.add(path, Vec::new());
    }
}

fn decode(name: &str, data: &[u8]) -> Result<Vec<u8>, Error> {
    let raw = lytkit_archive::Compression::detect(data).decode(data);
    raw.map(Into::into).map_err(|error| in_file(name, error))
}

fn in_file(name: &str, error: lytkit_format::Error) -> Error {
    Error::File {
        path: name.into(),
        error,
    }
}

/// An archive that several accessors share.
pub(crate) struct SharedArchive(pub(crate) Arc<DarcAccessor>);

impl Accessor for SharedArchive {
    fn find(&self, name: &str) -> Option<Arc<[u8]>> {
        self.0.find(name)
    }
}

/// True if both hold the same contents, compared without reading them.
pub(crate) fn same(a: &Content, b: &Content) -> bool {
    match (a, b) {
        (Content::Bytes(a), Content::Bytes(b)) => Arc::ptr_eq(a, b),
        (Content::Layout(a), Content::Layout(b)) => Arc::ptr_eq(a, b),
        (Content::Animation(a), Content::Animation(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}
