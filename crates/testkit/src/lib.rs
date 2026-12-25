//! Shared test helpers, including access to the corpus named by `LYTKIT_CORPUS`.

#![forbid(unsafe_code)]

pub mod fixtures;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use lytkit_archive::{Compression, Darc, darc};

/// Name of the environment variable that points at the corpus folder.
pub const CORPUS_VAR: &str = "LYTKIT_CORPUS";

/// Name of the environment variable that points at the folder of reference captures.
pub const CAPTURES_VAR: &str = "LYTKIT_CAPTURES";

/// Returns the corpus folder (a relative path starts at the workspace root), or `None` when `LYTKIT_CORPUS` is unset, and panics if it is not a folder.
pub fn corpus_dir() -> Option<PathBuf> {
    dir_from_env(CORPUS_VAR)
}

/// Returns the captures folder (a relative path starts at the workspace root), or `None` when `LYTKIT_CAPTURES` is unset, and panics if it is not a folder.
pub fn captures_dir() -> Option<PathBuf> {
    dir_from_env(CAPTURES_VAR)
}

fn dir_from_env(var: &str) -> Option<PathBuf> {
    let value = std::env::var_os(var).filter(|v| !v.is_empty())?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(value);
    assert!(
        dir.is_dir(),
        "{var} is set to {} but that is not a folder",
        dir.display()
    );
    Some(dir)
}

/// Evaluates to the corpus folder, or prints a note and returns from the test when it is unset.
#[macro_export]
macro_rules! require_corpus {
    () => {
        match $crate::corpus_dir() {
            Some(dir) => dir,
            None => {
                eprintln!("skipped: {} is not set", $crate::CORPUS_VAR);
                return;
            }
        }
    };
}

/// Evaluates to the captures folder, or prints a note and returns from the test when it is unset.
#[macro_export]
macro_rules! require_captures {
    () => {
        match $crate::captures_dir() {
            Some(dir) => dir,
            None => {
                eprintln!("skipped: {} is not set", $crate::CAPTURES_VAR);
                return;
            }
        }
    };
}

/// Reads a file, unpacking it if it is gzip data. Panics if it cannot be read.
pub fn read_unzipped(path: &Path) -> Vec<u8> {
    let data = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    if !data.starts_with(&[0x1f, 0x8b]) {
        return data;
    }
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(&data[..])
        .read_to_end(&mut raw)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    raw
}

/// Reads an 8-bit RGB or RGBA PNG as width, height and RGBA pixels. Panics on anything else.
pub fn read_png(path: &Path) -> (usize, usize, Vec<u8>) {
    let file = fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut buf = vec![0; reader.output_buffer_size().expect("PNG size fits")];
    let info = reader
        .next_frame(&mut buf)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (w, h) = (info.width as usize, info.height as usize);
    assert_eq!(info.bit_depth, png::BitDepth::Eight, "{}", path.display());
    let pixels = match info.color_type {
        png::ColorType::Rgba => buf[..w * h * 4].to_vec(),
        png::ColorType::Rgb => buf[..w * h * 3]
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        other => panic!("{}: {other:?} PNGs are not supported", path.display()),
    };
    (w, h, pixels)
}

/// Every archive under `root` (`*_LZ.bin`, `.arc`, `.darc`), sorted by path.
pub fn archives(root: &Path) -> Vec<PathBuf> {
    files_matching(root, |path| {
        has_ext(path, &["arc", "darc"])
            || path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().ends_with("_lz.bin"))
    })
}

/// Every loose `.bclyt` layout under `root`, sorted by path.
pub fn loose_layouts(root: &Path) -> Vec<PathBuf> {
    files_with_ext(root, &["bclyt"])
}

/// Every loose `.bclan` animation under `root`, sorted by path.
pub fn loose_animations(root: &Path) -> Vec<PathBuf> {
    files_with_ext(root, &["bclan"])
}

/// Every loose `.bclim` texture under `root`, sorted by path.
pub fn loose_textures(root: &Path) -> Vec<PathBuf> {
    files_with_ext(root, &["bclim"])
}

/// Every loose `.bcfnt` font under `root`, sorted by path.
pub fn loose_fonts(root: &Path) -> Vec<PathBuf> {
    files_with_ext(root, &["bcfnt"])
}

/// A corpus archive that holds a darc.
#[derive(Debug)]
pub struct CorpusArchive {
    /// Path of the archive file.
    pub path: PathBuf,
    /// The archive file as stored on disk.
    pub stored: Vec<u8>,
    /// The darc bytes, after decoding when the archive is compressed.
    pub darc: Vec<u8>,
    /// True if the archive is compressed.
    pub compressed: bool,
}

/// Every archive under `root` that holds a darc, plain or compressed, sorted by path.
pub fn darc_archives(root: &Path) -> Vec<CorpusArchive> {
    let mut out = Vec::new();
    for path in archives(root) {
        let stored = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let compression = Compression::detect(&stored);
        let compressed = compression != Compression::None;
        let Ok(darc) = compression.decode(&stored).map(|d| d.into_owned()) else {
            continue;
        };
        if darc::is_darc(&darc) {
            out.push(CorpusArchive {
                path,
                stored,
                darc,
                compressed,
            });
        }
    }
    out
}

/// A file from the corpus, loose or inside an archive.
#[derive(Debug)]
pub struct CorpusFile {
    /// Where the file came from, like `home/hud_LZ.bin:blyt/HudMenu_00.bclyt`.
    pub label: String,
    /// The file contents.
    pub data: Vec<u8>,
}

/// Every file named with one of `exts`, loose under `root` or inside a darc archive, sorted by label.
///
/// Loose `.gz` files are unpacked, and their extension is the one before `.gz`.
pub fn corpus_files(root: &Path, exts: &[&str]) -> Vec<CorpusFile> {
    let wanted = |name: &str| {
        let name = name.to_ascii_lowercase();
        let name = name.strip_suffix(".gz").unwrap_or(&name);
        exts.iter()
            .any(|e| name.ends_with(&format!(".{}", e.to_ascii_lowercase())))
    };
    let rel = |path: &Path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut out = Vec::new();
    let loose = files_matching(root, |p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(wanted)
    });
    for path in loose {
        let mut data = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if data.starts_with(&[0x1f, 0x8b]) {
            let mut raw = Vec::new();
            flate2::read::GzDecoder::new(&data[..])
                .read_to_end(&mut raw)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            data = raw;
        }
        out.push(CorpusFile {
            label: rel(&path),
            data,
        });
    }
    for archive in darc_archives(root) {
        let darc =
            Darc::read(&archive.darc).unwrap_or_else(|e| panic!("{}: {e}", archive.path.display()));
        for (name, file) in darc.files() {
            if wanted(&name) {
                out.push(CorpusFile {
                    label: format!("{}:{name}", rel(&archive.path)),
                    data: file.data.clone(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.label.cmp(&b.label));
    out
}

/// Every file under `root` with one of `exts`, ignoring case and hidden folders, sorted by path.
pub fn files_with_ext(root: &Path, exts: &[&str]) -> Vec<PathBuf> {
    files_matching(root, |path| has_ext(path, exts))
}

fn files_matching(root: &Path, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !entry.file_name().to_string_lossy().starts_with('.') {
                    pending.push(path);
                }
            } else if keep(&path) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn has_ext(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Visits loose Wii U files and members of nested SARC archives.
pub fn visit_cafe(root: &Path, mut visit: impl FnMut(&[u8])) {
    fn unpack(data: &[u8], visit: &mut impl FnMut(&[u8])) {
        if data.starts_with(b"SARC") || data.starts_with(b"Yaz0") {
            let raw = Compression::detect(data).decode(data).unwrap();
            if raw.starts_with(b"SARC") {
                for entry in lytkit_archive::Sarc::read(&raw).unwrap().entries() {
                    unpack(&entry.data, visit);
                }
            } else {
                visit(&raw);
            }
        } else {
            visit(data);
        }
    }
    for path in files_with_ext(
        root,
        &[
            "arc", "sarc", "szs", "lyarc", "pack", "bflyt", "bflan", "bflim", "bffnt",
        ],
    ) {
        unpack(&fs::read(path).unwrap(), &mut visit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_files_by_kind() {
        let dir = std::env::temp_dir().join(format!("lytkit-testkit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::create_dir_all(dir.join(".hidden")).unwrap();
        for name in [
            "ui_LZ.bin",
            "plain.bin",
            "a/Menu.arc",
            "a/b/x.darc",
            "a/b/top.bclyt",
            "a/b/in.BCLAN",
            "a/tex.bclim",
            "a/font.bcfnt",
            ".hidden/h.arc",
        ] {
            fs::write(dir.join(name), b"").unwrap();
        }
        let names = |v: Vec<PathBuf>| -> Vec<String> {
            v.iter()
                .map(|p| {
                    p.strip_prefix(&dir)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect()
        };
        assert_eq!(
            names(archives(&dir)),
            ["a/Menu.arc", "a/b/x.darc", "ui_LZ.bin"]
        );
        assert_eq!(names(loose_layouts(&dir)), ["a/b/top.bclyt"]);
        assert_eq!(names(loose_animations(&dir)), ["a/b/in.BCLAN"]);
        assert_eq!(names(loose_textures(&dir)), ["a/tex.bclim"]);
        assert_eq!(names(loose_fonts(&dir)), ["a/font.bcfnt"]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
