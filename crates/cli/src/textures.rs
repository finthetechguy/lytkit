//! `textures list|decode|encode`.

use std::fs;
use std::path::Path;

use clap::Subcommand;
use lytkit_convert::{
    bclim_to_png, format_from_name, format_name, pixel_format, png_to_bclim, png_to_bflim,
};
use lytkit_format::{Texture, TextureFormat};

use crate::Input;

#[derive(Debug, Subcommand)]
pub(crate) enum TexturesCmd {
    /// List BCLIM and BFLIM textures in an archive.
    List {
        /// The `.arc` or `*_LZ.bin` archive.
        archive: std::path::PathBuf,
    },
    /// Decode a BCLIM or BFLIM file, or every such texture in an archive, to PNG.
    Decode {
        /// A `.bclim` or `.bflim` file, or an archive that holds them.
        input: std::path::PathBuf,
        /// Output PNG file (for a single texture) or directory (for an archive).
        #[arg(short, long)]
        out: std::path::PathBuf,
    },
    /// Encode a PNG file as BCLIM, or as BFLIM when the output name ends in `.bflim`.
    Encode {
        /// Input PNG file.
        input: std::path::PathBuf,
        /// Output `.bclim` or `.bflim` file.
        #[arg(short, long)]
        out: std::path::PathBuf,
        /// Texture format (for example `rgba8`, `rgb8`, `rgba5551`, `rgb565`, `rgba4`, `la8`, `hilo8`, `l8`, `a8`, `la4`, `l4`, `a4`, or for BFLIM `bc1`, `bc2`, `bc3`, `bc4l`, `bc4a`, `bc5`).
        #[arg(long)]
        format: String,
    },
}

pub(crate) fn run(cmd: TexturesCmd) -> Result<(), String> {
    match cmd {
        TexturesCmd::List { archive } => list(&archive),
        TexturesCmd::Decode { input, out } => decode(&input, &out),
        TexturesCmd::Encode { input, out, format } => encode(&input, &out, &format),
    }
}

fn list(path: &Path) -> Result<(), String> {
    let darc = Input::load(path)?.archive(path)?;
    for (name, file) in darc.files() {
        if !is_texture(&name) {
            continue;
        }
        let tex = Texture::read(&file.data).map_err(|e| format!("{name}: {e}"))?;
        outln!(
            "{:>4}x{:<4}  {:<10}  {:>8}  {name}",
            tex.width,
            tex.height,
            format_label(&tex),
            file.data.len()
        );
    }
    Ok(())
}

fn decode(input: &Path, out: &Path) -> Result<(), String> {
    let loaded = Input::load(input)?;
    if loaded.is_archive() {
        let darc = loaded.archive(input)?;
        fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let mut count = 0usize;
        for (name, file) in darc.files() {
            if !is_texture(&name) {
                continue;
            }
            let png = bclim_to_png(&file.data).map_err(|e| format!("{name}: {e}"))?;
            let stem = Path::new(&name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("texture");
            let dest = out.join(format!("{stem}.png"));
            fs::write(&dest, &png).map_err(|e| format!("{}: {e}", dest.display()))?;
            count += 1;
        }
        outln!("decoded {count} textures to {}", out.display());
        Ok(())
    } else {
        let png = bclim_to_png(&loaded.data).map_err(|e| format!("{}: {e}", input.display()))?;
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(out, &png).map_err(|e| format!("{}: {e}", out.display()))?;
        outln!("wrote {}", out.display());
        Ok(())
    }
}

fn encode(input: &Path, out: &Path, format: &str) -> Result<(), String> {
    let format = parse_format(format)?;
    let png = fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let is_bflim = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("bflim"));
    let texture = if is_bflim {
        png_to_bflim(&png, format)
    } else {
        png_to_bclim(&png, format)
    }
    .map_err(|e| format!("{}: {e}", input.display()))?;
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(out, &texture).map_err(|e| format!("{}: {e}", out.display()))?;
    outln!("wrote {} ({} bytes)", out.display(), texture.len());
    Ok(())
}

pub(crate) fn is_texture(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".bclim") || name.ends_with(".bflim")
}

/// The pixel format of a texture as text.
pub(crate) fn format_label(texture: &Texture) -> String {
    let format = pixel_format(texture);
    match (format, format_name(format)) {
        (TextureFormat::Other(_), Some(name)) => name.to_ascii_uppercase(),
        _ => format!("{format:?}"),
    }
}

pub(crate) fn parse_format(s: &str) -> Result<TextureFormat, String> {
    format_from_name(s).ok_or_else(|| format!("unknown texture format `{s}`"))
}
