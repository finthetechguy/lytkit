//! Writes the synthetic fixtures and checks them against the committed SHA-256 hashes.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use lytkit_testkit::fixtures;
use sha2::{Digest, Sha256};

const SUMS: &str = "SHA256SUMS";

pub(crate) fn run(root: &Path, args: &[String]) -> ExitCode {
    let check = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => {
            eprintln!("usage: cargo xtask fixtures [--check]");
            return ExitCode::FAILURE;
        }
    };
    let dir = root.join(fixtures::DIR);
    let sums = sums();
    if check {
        let committed = fs::read_to_string(dir.join(SUMS)).unwrap_or_default();
        if committed != sums {
            eprintln!("fixtures: hashes differ from `{}/{SUMS}`", fixtures::DIR);
            return ExitCode::FAILURE;
        }
        println!("fixtures: hashes match");
        return ExitCode::SUCCESS;
    }
    let result = fs::create_dir_all(&dir).and_then(|()| {
        for (name, data) in fixtures::all() {
            fs::write(dir.join(name), data)?;
        }
        fs::write(dir.join(SUMS), &sums)
    });
    match result {
        Ok(()) => {
            println!("fixtures: wrote `{}`", fixtures::DIR);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("fixtures: {e}");
            ExitCode::FAILURE
        }
    }
}

// One line per file, in the same form as `sha256sum`.
pub(crate) fn sums() -> String {
    let mut out = String::new();
    for (name, data) in fixtures::all() {
        let hash = Sha256::digest(&data);
        for b in hash {
            let _ = write!(out, "{b:02x}");
        }
        let _ = writeln!(out, "  {name}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_match_committed() {
        let path = crate::workspace_root().join(fixtures::DIR).join(SUMS);
        let committed = fs::read_to_string(&path).expect("committed hashes");
        assert_eq!(
            sums(),
            committed,
            "run `cargo xtask fixtures` and commit the hashes"
        );
    }
}
