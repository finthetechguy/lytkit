//! The `lytkit` command.

#![forbid(unsafe_code)]

mod archive;
mod info;
mod tree;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use lytkit_archive::{Darc, darc, lz11};

/// Inspect and unpack 3DS layout files and archives.
#[derive(Debug, Parser)]
#[command(name = "lytkit", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Show a summary of a layout, animation, texture, font or archive.
    Info {
        /// The file: raw, `.arc` or LZ11 data such as `*_LZ.bin`.
        file: PathBuf,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// List the files in an archive with their sizes.
    List {
        /// The `.arc` or `*_LZ.bin` archive.
        archive: PathBuf,
    },
    /// Show the pane tree of a layout, with pane kinds and materials.
    Tree {
        /// A layout file, or an archive that holds layouts.
        file: PathBuf,
        /// Path, file name or base name of one layout in the archive; every layout when left out.
        layout: Option<String>,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// Write every file in an archive to a folder.
    Extract {
        /// The `.arc` or `*_LZ.bin` archive.
        archive: PathBuf,
        /// Folder to write into; created if needed.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Compress a file as LZ11.
    Compress {
        /// The file to compress.
        input: PathBuf,
        /// Where to write the LZ11 data.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Decompress LZ11 data.
    Decompress {
        /// The LZ11 file.
        input: PathBuf,
        /// Where to write the plain data.
        #[arg(short, long)]
        out: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Cmd::Info { file, json } => info::run(&file, json),
        Cmd::List { archive } => archive::list(&archive),
        Cmd::Tree { file, layout, json } => tree::run(&file, layout.as_deref(), json),
        Cmd::Extract { archive, out } => archive::extract(&archive, &out),
        Cmd::Compress { input, out } => archive::compress(&input, &out),
        Cmd::Decompress { input, out } => archive::decompress(&input, &out),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("lytkit: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A file read from disk, with any LZ11 wrapping removed.
#[derive(Debug)]
pub(crate) struct Input {
    pub(crate) data: Vec<u8>,
    pub(crate) compressed: bool,
}

impl Input {
    pub(crate) fn load(path: &Path) -> Result<Input, String> {
        let raw = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if lz11::is_lz11(&raw) {
            let data = lz11::decode(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
            return Ok(Input {
                data,
                compressed: true,
            });
        }
        Ok(Input {
            data: raw,
            compressed: false,
        })
    }

    pub(crate) fn is_archive(&self) -> bool {
        darc::is_darc(&self.data)
    }

    pub(crate) fn archive(&self, path: &Path) -> Result<Darc, String> {
        if !self.is_archive() {
            return Err(format!("{}: not a darc archive", path.display()));
        }
        Darc::read(&self.data).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// A version field as four dotted bytes, like `2.2.0.0`.
pub(crate) fn version_string(v: u32) -> String {
    let [a, b, c, d] = v.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}

pub(crate) fn print_json(value: &serde_json::Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON values print")
    );
}
