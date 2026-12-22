//! Rejects tracked files that look like retail layout, texture, font or archive data.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const HEAD_MAGICS: [&[u8; 4]; 12] = [
    b"darc", b"CLYT", b"CLAN", b"CLIM", b"CFNT", b"FLYT", b"FLAN", b"FLIM", b"FFNT", b"SARC",
    b"Yaz0", b"BNTX",
];

// Textures keep their header in a footer of this size at the end of the file.
const FOOTER_SIZE: usize = 0x28;
const FOOTER_MAGICS: [&[u8; 4]; 2] = [b"CLIM", b"FLIM"];

const ALLOWED_DIR: &str = "tests/fixtures/synthetic/";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    Magic {
        path: PathBuf,
        magic: String,
        packed: bool,
    },
    Unreadable {
        path: PathBuf,
        error: String,
    },
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Magic {
                path,
                magic,
                packed,
            } => {
                let what = if *packed {
                    "is compressed data holding"
                } else {
                    "has"
                };
                write!(
                    f,
                    "{}: {what} `{magic}` but is not under `{ALLOWED_DIR}`",
                    path.display()
                )
            }
            Problem::Unreadable { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}

pub(crate) fn run(root: &Path) -> ExitCode {
    let files = match tracked_files(root) {
        Ok(files) => files,
        Err(error) => {
            eprintln!("check-assets: {error}");
            return ExitCode::FAILURE;
        }
    };
    let problems = check(root, &files);
    if problems.is_empty() {
        println!("check-assets: {} tracked files are clean", files.len());
        return ExitCode::SUCCESS;
    }
    for problem in &problems {
        eprintln!("check-assets: {problem}");
    }
    ExitCode::FAILURE
}

pub(crate) fn tracked_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let output = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .output()
        .map_err(|e| format!("failed to run `git ls-files`: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(output
        .stdout
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(String::from_utf8_lossy(p).into_owned()))
        .collect())
}

pub(crate) fn check(root: &Path, files: &[PathBuf]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for rel in files {
        if is_allowed(rel) {
            continue;
        }
        let path = root.join(rel);
        // Files deleted from the work tree but still in the index are skipped.
        let Ok(meta) = path.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                problems.push(Problem::Unreadable {
                    path: rel.clone(),
                    error: e.to_string(),
                });
                continue;
            }
        };
        let found = match find_magic(&bytes) {
            Some(magic) => Some((magic, false)),
            None => lz_decode(&bytes)
                .and_then(|inner| find_magic(&inner))
                .map(|magic| (magic, true)),
        };
        if let Some((magic, packed)) = found {
            problems.push(Problem::Magic {
                path: rel.clone(),
                magic: String::from_utf8_lossy(magic).into_owned(),
                packed,
            });
        }
    }
    problems
}

fn find_magic(bytes: &[u8]) -> Option<&'static [u8; 4]> {
    let head = bytes.get(..4)?;
    if let Some(magic) = HEAD_MAGICS.iter().find(|m| m[..] == *head) {
        return Some(magic);
    }
    let foot = bytes.len().checked_sub(FOOTER_SIZE)?;
    let foot = &bytes[foot..foot + 4];
    FOOTER_MAGICS.iter().find(|m| m[..] == *foot).copied()
}

fn is_allowed(rel: &Path) -> bool {
    let rel = rel.to_string_lossy().replace('\\', "/");
    rel.starts_with(ALLOWED_DIR) || rel.contains(&format!("/{ALLOWED_DIR}"))
}

/// Decodes LZ10 or LZ11 data, or returns `None` when the bytes are neither.
fn lz_decode(src: &[u8]) -> Option<Vec<u8>> {
    if src.len() < 4 || !matches!(src[0], 0x10 | 0x11) {
        return None;
    }
    let mut size = u32::from_le_bytes([src[1], src[2], src[3], 0]) as usize;
    let mut pos = 4;
    if size == 0 && src[0] == 0x11 {
        size = u32::from_le_bytes(src.get(4..8)?.try_into().ok()?) as usize;
        pos = 8;
    }
    // Real data is never this much larger than its compressed form, so a bigger size is not compressed data.
    if size > src.len().saturating_mul(16).max(0x1000) {
        return None;
    }
    let mut out = Vec::with_capacity(size);
    while out.len() < size {
        let flags = *src.get(pos)?;
        pos += 1;
        for bit in (0..8).rev() {
            if out.len() >= size {
                break;
            }
            if flags >> bit & 1 == 0 {
                out.push(*src.get(pos)?);
                pos += 1;
                continue;
            }
            let b0 = *src.get(pos)? as usize;
            let (len, disp) = match b0 >> 4 {
                n if src[0] == 0x10 => {
                    let b1 = usize::from(*src.get(pos + 1)?);
                    pos += 2;
                    (n + 3, ((b0 & 0xF) << 8 | b1) + 1)
                }
                0 => {
                    let [b1, b2] = [*src.get(pos + 1)?, *src.get(pos + 2)?].map(usize::from);
                    pos += 3;
                    (
                        ((b0 & 0xF) << 4 | b1 >> 4) + 0x11,
                        ((b1 & 0xF) << 8 | b2) + 1,
                    )
                }
                1 => {
                    let [b1, b2, b3] = [*src.get(pos + 1)?, *src.get(pos + 2)?, *src.get(pos + 3)?]
                        .map(usize::from);
                    pos += 4;
                    (
                        ((b0 & 0xF) << 12 | b1 << 4 | b2 >> 4) + 0x111,
                        ((b2 & 0xF) << 8 | b3) + 1,
                    )
                }
                n => {
                    let b1 = usize::from(*src.get(pos + 1)?);
                    pos += 2;
                    (n + 1, ((b0 & 0xF) << 8 | b1) + 1)
                }
            };
            let start = out.len().checked_sub(disp)?;
            for i in 0..len.min(size - out.len()) {
                out.push(out[start + i]);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("lytkit-xtask-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn write(&self, rel: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            PathBuf::from(rel)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn magic(path: PathBuf, magic: &str, packed: bool) -> Problem {
        Problem::Magic {
            path,
            magic: magic.into(),
            packed,
        }
    }

    // Stores `data` as LZ11 literals only.
    fn lz11_literals(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x11];
        out.extend_from_slice(&(data.len() as u32).to_le_bytes()[..3]);
        for chunk in data.chunks(8) {
            out.push(0);
            out.extend_from_slice(chunk);
        }
        out
    }

    #[test]
    fn rejects_head_magic_outside_fixtures() {
        let dir = TempDir::new("head");
        let bad = dir.write("data/top.bclyt", b"CLYT\xff\xfe\x14\x00");
        let problems = check(&dir.0, std::slice::from_ref(&bad));
        assert_eq!(problems, vec![magic(bad, "CLYT", false)]);
    }

    #[test]
    fn rejects_texture_footer() {
        let dir = TempDir::new("footer");
        let mut clim = vec![0u8; 0x40];
        clim.extend_from_slice(b"CLIM");
        clim.extend_from_slice(&[0; FOOTER_SIZE - 4]);
        let bad = dir.write("a.bin", &clim);
        let problems = check(&dir.0, std::slice::from_ref(&bad));
        assert_eq!(problems, vec![magic(bad, "CLIM", false)]);
    }

    #[test]
    fn rejects_lz11_wrapped_data() {
        let dir = TempDir::new("lz11");
        let mut inner = b"darc\xff\xfe\x1c\x00".to_vec();
        inner.extend_from_slice(&[0; 24]);
        let bad = dir.write("ui_LZ.bin", &lz11_literals(&inner));
        let problems = check(&dir.0, std::slice::from_ref(&bad));
        assert_eq!(problems, vec![magic(bad, "darc", true)]);
    }

    #[test]
    fn decodes_lz10_back_references() {
        let src = [0x10, 6, 0, 0, 0b0010_0000, b'a', b'b', 0x10, 0x01];
        assert_eq!(lz_decode(&src).unwrap(), b"ababab");
    }

    #[test]
    fn decodes_lz11_back_references() {
        // "ab" then a 2-byte reference copying 4 bytes from 2 back.
        let src = [0x11, 6, 0, 0, 0b0010_0000, b'a', b'b', 0x30, 0x01];
        assert_eq!(lz_decode(&src).unwrap(), b"ababab");
    }

    #[test]
    fn allows_magic_in_synthetic_fixtures() {
        let dir = TempDir::new("fixture");
        let top = dir.write("tests/fixtures/synthetic/a.bclyt", b"CLYT....");
        let nested = dir.write("crates/format/tests/fixtures/synthetic/b.arc", b"darc....");
        assert!(check(&dir.0, &[top, nested]).is_empty());
    }

    #[test]
    fn allows_other_and_short_files() {
        let dir = TempDir::new("plain");
        let a = dir.write("a.txt", b"CL");
        let b = dir.write("b.txt", b"clyt lower case");
        let c = dir.write("c.txt", b"");
        let d = dir.write("d.bin", &[0x11, 0xff, 0xff, 0xff]);
        assert!(check(&dir.0, &[a, b, c, d]).is_empty());
    }

    #[test]
    fn workspace_tree_is_clean() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let Ok(files) = tracked_files(root) else {
            eprintln!("skipped: not a git checkout");
            return;
        };
        assert_eq!(check(root, &files), vec![]);
    }
}
