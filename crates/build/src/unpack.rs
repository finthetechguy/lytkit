//! Writing an archive out as a project folder.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use lytkit_archive::darc::{Dir, Node};
use lytkit_archive::{Darc, Endian, lz11};
use lytkit_convert::{
    bclan_to_toml, bclim_to_png, bclyt_to_toml, format_name, toml_to_bclan, toml_to_bclyt,
};
use lytkit_format::Texture;

use crate::manifest::{ArchiveKind, ByteOrder, CompressionKind, MANIFEST_VERSION, is_inside};
use crate::{ArchiveInfo, Entry, Error, Form, MANIFEST_NAME, Manifest, hash};

const ORIGINALS: &str = "originals";

/// Unpacks the archive file at `archive` into the folder `out`.
pub fn unpack_file(archive: &Path, out: &Path) -> Result<Manifest, Error> {
    let data = crate::read_file(archive)?;
    unpack(&data, out).map_err(|e| match e {
        Error::Archive(msg) => Error::Archive(format!("{}: {msg}", archive.display())),
        other => other,
    })
}

/// Unpacks a darc, plain or LZ11 compressed, into the folder `out`, which must be new or empty.
pub fn unpack(stored: &[u8], out: &Path) -> Result<Manifest, Error> {
    let (darc, compressed) = read_darc(stored)?;
    if fs::read_dir(out).is_ok_and(|mut d| d.next().is_some()) {
        return Err(Error::Archive(format!(
            "output folder {} is not empty",
            out.display()
        )));
    }

    let mut list = Vec::new();
    collect(&darc.root, "", &mut list)?;

    let mut taken = Taken::default();
    taken.claim(MANIFEST_NAME);
    taken.claim(ORIGINALS);
    let original = format!("{ORIGINALS}/archive.bin");
    crate::write_file(&out.join(&original), stored)?;

    let mut entries = Vec::with_capacity(list.len());
    for (path, data) in list {
        let Some(data) = data else {
            entries.push(Entry::dir(path));
            continue;
        };
        let disk = disk_path(&path)?;
        let converted = convert(&disk, data);
        let source = taken.unique(&converted.name);
        let original = taken.unique(&format!("{ORIGINALS}/{disk}"));
        let source_data = converted.data.as_deref().unwrap_or(data);
        crate::write_file(&out.join(&source), source_data)?;
        crate::write_file(&out.join(&original), data)?;
        entries.push(Entry {
            path,
            form: converted.form,
            source: Some(source),
            source_hash: Some(hash(source_data)),
            original: Some(original),
            hash: Some(hash(data)),
            align: Some(alignment(&disk)),
            format: converted.format,
        });
    }

    let manifest = Manifest {
        version: MANIFEST_VERSION,
        archive: ArchiveInfo {
            kind: ArchiveKind::Darc,
            compression: if compressed {
                CompressionKind::Lz11
            } else {
                CompressionKind::None
            },
            byte_order: match darc.endian {
                Endian::Little => ByteOrder::Little,
                Endian::Big => ByteOrder::Big,
            },
            format_version: darc.version,
            root: darc.root.name.clone(),
            original: Some(original),
            hash: Some(hash(stored)),
        },
        entries,
    };
    crate::write_file(&out.join(MANIFEST_NAME), manifest.to_toml()?.as_bytes())?;
    Ok(manifest)
}

/// Reads a darc, plain or LZ11 compressed, and says whether the data was compressed.
pub(crate) fn read_darc(stored: &[u8]) -> Result<(Darc, bool), Error> {
    let fail = |e: lytkit_format::Error| Error::Archive(e.to_string());
    let compressed = lz11::is_lz11(stored);
    let darc = if compressed {
        Darc::read(&lz11::decode(stored).map_err(fail)?)
    } else {
        Darc::read(stored)
    };
    Ok((darc.map_err(fail)?, compressed))
}

/// The data alignment the archive writer uses for a file name.
pub(crate) fn alignment(name: &str) -> u32 {
    if name.to_ascii_lowercase().ends_with(".bclim") {
        0x80
    } else {
        0x20
    }
}

// Lists directories and files in table order, with every directory name kept in the path.
fn collect<'a>(
    dir: &'a Dir,
    prefix: &str,
    out: &mut Vec<(String, Option<&'a [u8]>)>,
) -> Result<(), Error> {
    for child in &dir.children {
        let name = child.name();
        if name.is_empty() || name == ".." || name.contains(['/', '\\', '\0']) {
            return Err(Error::Archive(format!(
                "entry name `{name}` cannot be kept in a project"
            )));
        }
        let path = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{prefix}/{name}")
        };
        match child {
            Node::Dir(d) => {
                out.push((path.clone(), None));
                collect(d, &path, out)?;
            }
            Node::File(f) => out.push((path, Some(&f.data))),
        }
    }
    Ok(())
}

// The path of a file inside the project folder.
fn disk_path(path: &str) -> Result<String, Error> {
    let parts: Vec<&str> = path.split('/').filter(|p| *p != ".").collect();
    let joined = parts.join("/");
    if joined.contains(':') || !is_inside(&joined) {
        return Err(Error::Archive(format!(
            "entry path `{path}` cannot be kept in a project"
        )));
    }
    Ok(joined)
}

struct Converted {
    form: Form,
    name: String,
    data: Option<Vec<u8>>,
    format: Option<String>,
}

// Converts a file to an editable form, keeping it raw when the conversion would lose data.
fn convert(disk: &str, data: &[u8]) -> Converted {
    let lower = disk.to_ascii_lowercase();
    let toml = |text: String| Converted {
        form: Form::Toml,
        name: format!("{disk}.toml"),
        data: Some(text.into_bytes()),
        format: None,
    };
    let converted = if lower.ends_with(".bclyt") {
        bclyt_to_toml(data)
            .ok()
            .filter(|t| toml_to_bclyt(t).is_ok_and(|b| b == data))
            .map(toml)
    } else if lower.ends_with(".bclan") {
        bclan_to_toml(data)
            .ok()
            .filter(|t| toml_to_bclan(t).is_ok_and(|b| b == data))
            .map(toml)
    } else if lower.ends_with(".bclim") {
        texture(disk, data)
    } else {
        None
    };
    converted.unwrap_or_else(|| Converted {
        form: Form::Raw,
        name: disk.to_string(),
        data: None,
        format: None,
    })
}

fn texture(disk: &str, data: &[u8]) -> Option<Converted> {
    let format = format_name(Texture::read(data).ok()?.format)?;
    let stem = &disk[..disk.len() - ".bclim".len()];
    Some(Converted {
        form: Form::Png,
        name: format!("{stem}.png"),
        data: Some(bclim_to_png(data).ok()?),
        format: Some(format.to_string()),
    })
}

// Project paths already used, compared without case for file systems that ignore case.
#[derive(Default)]
struct Taken(HashSet<String>);

impl Taken {
    fn claim(&mut self, path: &str) -> bool {
        self.0.insert(path.to_lowercase())
    }

    fn unique(&mut self, path: &str) -> String {
        if self.claim(path) {
            return path.to_string();
        }
        let (dir, name) = path.rsplit_once('/').map_or(("", path), |(d, n)| (d, n));
        let mut n = 2;
        loop {
            let candidate = if dir.is_empty() {
                format!("{n}~{name}")
            } else {
                format!("{dir}/{n}~{name}")
            };
            if self.claim(&candidate) {
                return candidate;
            }
            n += 1;
        }
    }
}
