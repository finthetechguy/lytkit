//! Developer tasks, run with `cargo xtask <task>`.

#![forbid(unsafe_code)]

mod assets;
mod c_example;
mod coverage;
mod fixtures;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("c-example") => c_example::run(&workspace_root()),
        Some("coverage") => coverage::run(&workspace_root()),
        Some("check-assets") => assets::run(&workspace_root()),
        Some("fixtures") => fixtures::run(&workspace_root(), &args[1..]),
        _ => {
            eprintln!(
                "usage: cargo xtask <task>\n\ntasks:\n  c-example\n  check-assets\n  coverage\n  fixtures [--check]"
            );
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the workspace")
        .to_path_buf()
}
