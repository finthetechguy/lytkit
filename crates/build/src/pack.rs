//! Building an archive from a project folder.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::path::Path;

use lytkit_archive::darc::{Dir, File, Node};
use lytkit_archive::{Compression, Darc, Endian};
use lytkit_convert::{
    format_from_name, pixel_format, png_to_bclim, png_to_bflim, replace_bclim, toml_to_bclan,
    toml_to_bclyt,
};
use lytkit_format::Texture;

use crate::manifest::{ArchiveKind, ByteOrder, CompressionKind};
use crate::unpack::read_archive;
use crate::{Entry, Error, Form, MANIFEST_NAME, Manifest, hash, read_file};

/// How to build.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct Options {
    /// Fail when a file is larger than the original.
    pub strict_size: bool,
}

impl Options {
    /// The same options with [`Options::strict_size`] set.
    pub fn with_strict_size(mut self, strict_size: bool) -> Options {
        self.strict_size = strict_size;
        self
    }
}

/// The size of one file before and after.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileSize {
    /// Path inside the archive.
    pub path: String,
    /// Size of the original file, or `None` for a new file.
    pub old: Option<usize>,
    /// Size now.
    pub new: usize,
}

impl fmt::Display for FileSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.old {
            Some(old) => write!(
                f,
                "{}: {old} -> {} bytes ({:+})",
                self.path,
                self.new,
                self.new as i64 - old as i64
            ),
            None => write!(f, "{}: {} bytes (new)", self.path, self.new),
        }
    }
}

/// A built archive.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Built {
    /// The archive file, compressed if the manifest says so.
    pub data: Vec<u8>,
    /// The archive before compression.
    pub darc: Darc,
    /// Every file that differs from the original.
    pub changed: Vec<FileSize>,
    /// True if the original archive file was used as it is.
    pub unchanged: bool,
}

/// Builds the archive of the project at `project`, a `project.toml` file or its folder.
pub fn build(project: &Path, options: Options) -> Result<Built, Error> {
    let manifest_path = if project.is_dir() {
        project.join(MANIFEST_NAME)
    } else {
        project.to_path_buf()
    };
    let manifest = Manifest::load(&manifest_path)?;
    let dir = manifest_path.parent().unwrap_or(Path::new(""));

    let stored = match &manifest.archive.original {
        Some(path) => Some(read_original(dir, path, manifest.archive.hash.as_deref())?),
        None => None,
    };
    let original = stored.as_deref().map(read_archive).transpose()?;
    // Original files by path, so that unchanged data keeps the same place in the archive.
    let mut old_files: HashMap<String, VecDeque<File>> = HashMap::new();
    if let Some((darc, _, _)) = &original {
        collect(&darc.root, "", &mut old_files);
    }

    let mut darc = Darc::new();
    darc.endian = match manifest.archive.byte_order {
        ByteOrder::Little => Endian::Little,
        ByteOrder::Big => Endian::Big,
    };
    darc.version = manifest.archive.format_version;
    darc.root.name = manifest.archive.root.clone();

    for entry in &manifest.entries {
        let parts: Vec<&str> = entry.path.split('/').collect();
        let Some((name, dirs)) = parts.split_last() else {
            continue;
        };
        if entry.form == Form::Dir {
            dir_at(&mut darc.root, &parts);
            continue;
        }
        let old = old_files.get_mut(&entry.path).and_then(VecDeque::pop_front);
        let data = file_data(dir, entry)?;
        if manifest.archive.kind == ArchiveKind::Sarc {
            darc.root
                .children
                .push(Node::File(File::new(entry.path.clone(), data)));
            continue;
        }
        let mut file = old.unwrap_or_else(|| File::new(*name, Vec::new()));
        file.data = data;
        file.align = entry.align.or(file.align);
        dir_at(&mut darc.root, dirs).children.push(Node::File(file));
    }

    let empty = Darc::new();
    let changed = size_changes(original.as_ref().map_or(&empty, |(d, _, _)| d), &darc);

    if options.strict_size {
        let grew: Vec<_> = changed
            .iter()
            .filter(|s| s.old.is_some_and(|old| s.new > old))
            .cloned()
            .collect();
        if !grew.is_empty() {
            return Err(Error::Grew(grew));
        }
    }

    let compression = match manifest.archive.compression {
        CompressionKind::None => Compression::None,
        CompressionKind::Lz11 => Compression::Lz11,
        CompressionKind::Yaz0 => Compression::Yaz0,
        CompressionKind::Blz => Compression::Blz,
        CompressionKind::Lz10 => Compression::Lz10,
    };
    let (data, unchanged) = finish(&darc, stored.as_deref(), compression, manifest.archive.kind)?;
    Ok(Built {
        data,
        darc,
        changed,
        unchanged,
    })
}

// The archive file for `darc`, using the original file when the contents match.
pub(crate) fn finish(
    darc: &Darc,
    original: Option<&[u8]>,
    compression: Compression,
    kind: ArchiveKind,
) -> Result<(Vec<u8>, bool), Error> {
    let fail = |e: lytkit_format::Error| Error::Archive(e.to_string());
    let raw = if kind == ArchiveKind::Sarc {
        let mut sarc = match original {
            Some(bytes) => {
                lytkit_archive::Sarc::read(&Compression::detect(bytes).decode(bytes).map_err(fail)?)
                    .map_err(fail)?
            }
            None => lytkit_archive::Sarc::new(darc.endian),
        };
        sarc.update(darc).map_err(fail)?;
        sarc.write().map_err(fail)?
    } else {
        darc.write().map_err(fail)?
    };
    // Compressing again can give other bytes than the original file.
    let reused = original.filter(|s| {
        Compression::detect(s) == compression && compression.decode(s).is_ok_and(|d| *d == raw[..])
    });
    Ok(match reused {
        Some(data) => (data.to_vec(), true),
        None => (
            compression
                .encode_like(raw, original.unwrap_or_default())
                .map_err(fail)?,
            false,
        ),
    })
}

// Every file of `new` that differs from the file with the same path in `old`.
pub(crate) fn size_changes(old: &Darc, new: &Darc) -> Vec<FileSize> {
    let mut before: HashMap<String, VecDeque<&File>> = HashMap::new();
    for (path, file) in old.files() {
        before.entry(path).or_default().push_back(file);
    }
    new.files()
        .into_iter()
        .filter_map(|(path, file)| {
            let was = before.get_mut(&path).and_then(VecDeque::pop_front);
            was.is_none_or(|w| w.data != file.data).then(|| FileSize {
                path,
                old: was.map(|w| w.data.len()),
                new: file.data.len(),
            })
        })
        .collect()
}

fn read_original(dir: &Path, path: &str, expected: Option<&str>) -> Result<Vec<u8>, Error> {
    let data = read_file(&dir.join(path))?;
    if expected.is_some_and(|h| h != hash(&data)) {
        return Err(Error::Manifest(format!(
            "`{path}` does not match the recorded hash"
        )));
    }
    Ok(data)
}

// The bytes of a file: the original when the source is untouched, else the source compiled.
fn file_data(dir: &Path, entry: &Entry) -> Result<Vec<u8>, Error> {
    let fail = |message: String| Error::Source {
        path: entry.path.clone(),
        message,
    };
    let source_path = entry.source.as_deref().unwrap_or_default();
    let source = read_file(&dir.join(source_path))?;
    let original = || {
        entry
            .original
            .as_deref()
            .map(|p| read_original(dir, p, entry.hash.as_deref()))
            .transpose()
    };
    let format = entry
        .format
        .as_deref()
        .map(|n| format_from_name(n).ok_or_else(|| fail(format!("unknown texture format `{n}`"))))
        .transpose()?;

    if entry.source_hash.as_deref() == Some(hash(&source).as_str())
        && let Some(data) = original()?
    {
        let same_format =
            format.is_none_or(|f| Texture::read(&data).is_ok_and(|t| pixel_format(&t) == f));
        if entry.form != Form::Png || same_format {
            return Ok(data);
        }
    }

    match entry.form {
        Form::Raw => Ok(source),
        Form::Toml => {
            let text = String::from_utf8(source)
                .map_err(|_| fail(format!("`{source_path}` is not UTF-8")))?;
            let path = entry.path.to_ascii_lowercase();
            let compiled = if [".bclyt", ".bflyt"].iter().any(|e| path.ends_with(e)) {
                toml_to_bclyt(&text)
            } else if [".bclan", ".bflan"].iter().any(|e| path.ends_with(e)) {
                toml_to_bclan(&text)
            } else {
                return Err(fail("only layouts and animations can be TOML".into()));
            };
            compiled.map_err(|e| fail(e.to_string()))
        }
        Form::Png => match original()? {
            Some(data) => replace_bclim(&data, &source, format),
            None => {
                let format = format.ok_or_else(|| fail("a new texture needs `format`".into()))?;
                if entry.path.to_ascii_lowercase().ends_with(".bflim") {
                    png_to_bflim(&source, format)
                } else {
                    png_to_bclim(&source, format)
                }
            }
        }
        .map_err(|e| fail(e.to_string())),
        Form::Dir => Err(fail("a directory has no data".into())),
    }
}

// The directory named by `parts`, adding any that are missing.
fn dir_at<'a>(mut dir: &'a mut Dir, parts: &[&str]) -> &'a mut Dir {
    for part in parts {
        let found = dir
            .children
            .iter()
            .position(|c| matches!(c, Node::Dir(d) if d.name == *part));
        let index = found.unwrap_or_else(|| {
            dir.children.push(Node::Dir(Dir {
                name: (*part).to_string(),
                children: Vec::new(),
            }));
            dir.children.len() - 1
        });
        dir = match &mut dir.children[index] {
            Node::Dir(d) => d,
            Node::File(_) => unreachable!("the index names a directory"),
        };
    }
    dir
}

fn collect(dir: &Dir, prefix: &str, out: &mut HashMap<String, VecDeque<File>>) {
    for child in &dir.children {
        let path = if prefix.is_empty() {
            child.name().to_string()
        } else {
            format!("{prefix}/{}", child.name())
        };
        match child {
            Node::Dir(d) => collect(d, &path, out),
            Node::File(f) => out.entry(path).or_default().push_back(f.clone()),
        }
    }
}
