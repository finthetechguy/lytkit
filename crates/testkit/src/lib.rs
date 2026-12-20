//! Shared test helpers, including access to the corpus named by `LYTKIT_CORPUS`.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// Name of the environment variable that points at the corpus folder.
pub const CORPUS_VAR: &str = "LYTKIT_CORPUS";

/// Returns the corpus folder (a relative path starts at the workspace root), or `None` when `LYTKIT_CORPUS` is unset, and panics if it is not a folder.
pub fn corpus_dir() -> Option<PathBuf> {
    let value = std::env::var_os(CORPUS_VAR).filter(|v| !v.is_empty())?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(value);
    assert!(
        dir.is_dir(),
        "{CORPUS_VAR} is set to {} but that is not a folder",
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
