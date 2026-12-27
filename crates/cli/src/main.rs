//! The `lytkit` command.

#![forbid(unsafe_code)]

macro_rules! outln {
    ($($arg:tt)*) => {
        crate::write_line(std::io::stdout(), format_args!($($arg)*))
    };
}

macro_rules! errln {
    ($($arg:tt)*) => {
        crate::write_line(std::io::stderr(), format_args!($($arg)*))
    };
}

mod archive;
mod edit;
mod font;
mod info;
mod project;
mod render;
mod textures;
mod tree;

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use lytkit_archive::{Compression, Darc, darc};
use lytkit_format::Texture;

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
        /// A plain file or a BLZ, LZ10, LZ11 or Yaz0 stream.
        file: PathBuf,
        /// Print JSON.
        #[arg(long)]
        json: bool,
    },
    /// List the files in an archive with their sizes.
    List {
        /// A darc or SARC archive, plain or compressed.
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
        /// A darc or SARC archive, plain or compressed.
        archive: PathBuf,
        /// Folder to write into; created if needed.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Write an archive as an editable project: TOML layouts and animations, PNG textures.
    Unpack {
        /// A darc or SARC archive, plain or compressed.
        archive: PathBuf,
        /// Project folder to write; must be new or empty.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Build an archive from a project written by `unpack`.
    Build {
        /// The `project.toml` file or the project folder.
        project: PathBuf,
        /// Where to write the archive.
        #[arg(short, long)]
        out: PathBuf,
        /// Fail when a file inside the archive grows.
        #[arg(long)]
        strict_size: bool,
    },
    /// Edit an archive in place of a full unpack, and report size changes.
    Patch {
        /// A darc or SARC archive, plain or compressed.
        archive: PathBuf,
        /// Replace a file, as `PATH=file`. Repeat for more.
        #[arg(long = "replace")]
        replacements: Vec<String>,
        /// A `patch.toml` with a list of edits, applied before `--replace`.
        #[arg(long)]
        patch: Option<PathBuf>,
        /// Where to write the patched archive.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Look for names in layouts and animations that point at nothing.
    Check {
        /// An archive, a `project.toml` file or a project folder.
        source: PathBuf,
    },
    /// Compress a file as LZ11, LZ10, Yaz0 or BLZ.
    Compress {
        /// The file to compress.
        input: PathBuf,
        /// Where to write the compressed data.
        #[arg(short, long)]
        out: PathBuf,
        /// Write LZ10 in place of LZ11.
        #[arg(long)]
        lz10: bool,
        /// Write backward LZ data.
        #[arg(long, conflicts_with = "lz10")]
        blz: bool,
        /// Write Yaz0 data.
        #[arg(long, conflicts_with_all = ["lz10","blz"])]
        yaz0: bool,
    },
    /// Decompress BLZ, LZ10, Yaz0 or LZ11 data.
    Decompress {
        /// The compressed file.
        input: PathBuf,
        /// Where to write the plain data.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Draw a layout to a PNG.
    Render {
        /// The `.arc`, `.szs` or `*_LZ.bin` archive, or a folder with `blyt/`, `timg/`, `anim/` and `font/`.
        source: PathBuf,
        /// Additional archive or folder for parts and other resources, searched after the source.
        #[arg(long = "resource")]
        extra_sources: Vec<PathBuf>,
        /// Name of the layout, with or without `.bclyt` or `.bflyt`.
        layout: String,
        /// The PNG to write. With `--frames`, each frame goes to `<name>_<frame>.png` next to it.
        #[arg(short, long)]
        out: PathBuf,
        /// Animation to pose the layout with. Repeat to add more; later ones win where they overlap.
        #[arg(long = "anim")]
        anims: Vec<String>,
        /// Animation frame to draw.
        #[arg(long, default_value_t = 0.0)]
        frame: f32,
        /// Frames to draw as a numbered sequence: `START..END` leaves END out, `START..=END` keeps it.
        #[arg(long)]
        frames: Option<String>,
        /// What the animations drive: a group name, `NAME+` for the group with its panes' descendants,
        /// or `all`. By default, the first group the animation names.
        #[arg(long)]
        bind: Option<String>,
        /// Screen size to draw at.
        #[arg(long, value_enum, default_value_t = render::Screen::Top)]
        screen: render::Screen,
        /// Size to draw at, as `WIDTHxHEIGHT`, in place of the screen size.
        #[arg(long)]
        size: Option<String>,
        /// A font for a name the layout uses, as `NAME=path`. Repeat for more. A `cbf_*` name also
        /// becomes the system font.
        #[arg(long = "font")]
        fonts: Vec<String>,
        /// Outline bounding panes.
        #[arg(long)]
        bounds: bool,
        /// Round colours and texture positions down as the console does, not as emulators do.
        #[arg(long)]
        console_rounding: bool,
    },
    /// List, decode and encode BCLIM and BFLIM textures.
    Textures {
        #[command(subcommand)]
        command: textures::TexturesCmd,
    },
    /// Export a BCFNT or BFFNT font's glyph sheets as PNGs and a character list with widths.
    Font {
        /// The `.bcfnt` or `.bffnt` font file.
        file: PathBuf,
        /// Output directory; created if needed.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Replace one or more textures inside an archive with PNG images.
    Retexture {
        /// A darc or SARC archive, plain or compressed.
        archive: PathBuf,
        /// Replacements as `NAME=file.png`.
        replacements: Vec<String>,
        /// Optional output format override.
        #[arg(long)]
        format: Option<String>,
        /// Output archive path; overwrites the input when omitted.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Set a material's white and/or black colour inside an archive.
    Recolor {
        /// A darc or SARC archive, plain or compressed.
        archive: PathBuf,
        /// Name of the layout, with or without `.bclyt` or `.bflyt`.
        layout: String,
        /// Name of the material.
        material: String,
        /// White colour as `#RRGGBB`, `#RRGGBBAA`, or `R,G,B[,A]`. Alpha is kept when left out.
        #[arg(long)]
        white: Option<String>,
        /// Black colour as `#RRGGBB`, `#RRGGBBAA`, or `R,G,B[,A]`. Alpha is kept when left out.
        #[arg(long)]
        black: Option<String>,
        /// Output archive path; overwrites the input when omitted.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Set a text box pane's string inside an archive.
    SetText {
        /// A darc or SARC archive, plain or compressed.
        archive: PathBuf,
        /// Name of the layout, with or without `.bclyt` or `.bflyt`.
        layout: String,
        /// Name of the text box pane.
        pane: String,
        /// New text string.
        text: String,
        /// Output archive path; overwrites the input when omitted.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Cmd::Info { file, json } => info::run(&file, json),
        Cmd::List { archive } => archive::list(&archive),
        Cmd::Tree { file, layout, json } => tree::run(&file, layout.as_deref(), json),
        Cmd::Extract { archive, out } => archive::extract(&archive, &out),
        Cmd::Unpack { archive, out } => project::unpack(&archive, &out),
        Cmd::Build {
            project,
            out,
            strict_size,
        } => project::build(&project, &out, strict_size),
        Cmd::Patch {
            archive,
            replacements,
            patch,
            out,
        } => project::patch(&archive, &replacements, patch.as_deref(), &out),
        Cmd::Check { source } => project::check(&source),
        Cmd::Compress {
            input,
            out,
            lz10,
            blz,
            yaz0,
        } => archive::compress(&input, &out, lz10, blz, yaz0),
        Cmd::Decompress { input, out } => archive::decompress(&input, &out),
        Cmd::Render {
            source,
            extra_sources,
            layout,
            out,
            anims,
            frame,
            frames,
            bind,
            screen,
            size,
            fonts,
            bounds,
            console_rounding,
        } => render::run(&render::Options {
            source,
            extra_sources,
            layout,
            out,
            anims,
            frame,
            frames,
            bind,
            screen,
            size,
            fonts,
            bounds,
            console_rounding,
        }),
        Cmd::Textures { command } => textures::run(command),
        Cmd::Font { file, out } => font::run(&file, &out),
        Cmd::Retexture {
            archive,
            replacements,
            format,
            out,
        } => edit::retexture(&archive, &replacements, format.as_deref(), out.as_deref()),
        Cmd::Recolor {
            archive,
            layout,
            material,
            white,
            black,
            out,
        } => edit::recolor(
            &archive,
            &layout,
            &material,
            white.as_deref(),
            black.as_deref(),
            out.as_deref(),
        ),
        Cmd::SetText {
            archive,
            layout,
            pane,
            text,
            out,
        } => edit::set_text(&archive, &layout, &pane, &text, out.as_deref()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            errln!("lytkit: {e}");
            ExitCode::FAILURE
        }
    }
}

// A closed pipe is not an error, and the command still has to write its files.
fn write_line(mut to: impl Write, line: fmt::Arguments<'_>) {
    if let Err(e) = writeln!(to, "{line}")
        && e.kind() != io::ErrorKind::BrokenPipe
    {
        panic!("cannot write output: {e}");
    }
}

/// A file read from disk, with any compression removed.
#[derive(Debug)]
pub(crate) struct Input {
    pub(crate) data: Vec<u8>,
    pub(crate) compression: Compression,
    /// The first bytes of the file as stored.
    pub(crate) start: Vec<u8>,
}

impl Input {
    pub(crate) fn load(path: &Path) -> Result<Input, String> {
        let raw = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        // A texture starts with pixel data, which can look like a compression byte.
        let compression = match Compression::detect(&raw) {
            Compression::None => Compression::None,
            _ if Texture::read(&raw).is_ok() => Compression::None,
            found => found,
        };
        let start = raw[..raw.len().min(16)].to_vec();
        let data = match compression {
            Compression::None => raw,
            found => found
                .decode(&raw)
                .map_err(|e| format!("{}: {e}", path.display()))?
                .into_owned(),
        };
        Ok(Input {
            data,
            compression,
            start,
        })
    }

    pub(crate) fn is_archive(&self) -> bool {
        darc::is_darc(&self.data) || self.data.starts_with(b"SARC")
    }

    pub(crate) fn archive(&self, path: &Path) -> Result<Darc, String> {
        if !self.is_archive() {
            return Err(format!("{}: not a darc archive or SARC", path.display()));
        }
        lytkit_archive::read_files(&self.data).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// A version field as four dotted bytes, like `2.2.0.0`.
pub(crate) fn version_string(v: u32) -> String {
    let [a, b, c, d] = v.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}

pub(crate) fn print_json(value: &serde_json::Value) {
    outln!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON values print")
    );
}
