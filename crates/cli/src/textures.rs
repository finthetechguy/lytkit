//! `textures list|decode|encode`.

use std::fs;
use std::path::Path;

use clap::Subcommand;
use lytkit_convert::{bclim_to_png, png_to_bclim};
use lytkit_format::{Texture, TextureFormat};

use crate::Input;

#[derive(Debug, Subcommand)]
pub(crate) enum TexturesCmd {
    /// List BCLIM textures in an archive.
    List {
        /// The `.arc` or `*_LZ.bin` archive.
        archive: std::path::PathBuf,
    },
    /// Decode a BCLIM file, or every BCLIM texture in an archive, to PNG.
    Decode {
        /// A `.bclim` file or an archive containing `.bclim` files.
        input: std::path::PathBuf,
        /// Output PNG file (for a single texture) or directory (for an archive).
        #[arg(short, long)]
        out: std::path::PathBuf,
    },
    /// Encode a PNG file as BCLIM.
    Encode {
        /// Input PNG file.
        input: std::path::PathBuf,
        /// Output `.bclim` file.
        #[arg(short, long)]
        out: std::path::PathBuf,
        /// Texture format (for example `rgba8`, `rgb8`, `rgba5551`, `rgb565`, `rgba4`, `la8`, `hilo8`, `l8`, `a8`, `la4`, `l4`, `a4`).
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
        if !is_bclim(&name) {
            continue;
        }
        let tex = Texture::read(&file.data).map_err(|e| format!("{name}: {e}"))?;
        println!(
            "{:>4}x{:<4}  {:<10}  {:>8}  {name}",
            tex.width,
            tex.height,
            format!("{:?}", tex.format),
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
            if !is_bclim(&name) {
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
        println!("decoded {count} textures to {}", out.display());
        Ok(())
    } else {
        let png = bclim_to_png(&loaded.data).map_err(|e| format!("{}: {e}", input.display()))?;
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(out, &png).map_err(|e| format!("{}: {e}", out.display()))?;
        println!("wrote {}", out.display());
        Ok(())
    }
}

fn encode(input: &Path, out: &Path, format_name: &str) -> Result<(), String> {
    let format = parse_format(format_name)?;
    let png = fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let bclim = png_to_bclim(&png, format).map_err(|e| format!("{}: {e}", input.display()))?;
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::write(out, &bclim).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("wrote {} ({} bytes)", out.display(), bclim.len());
    Ok(())
}

pub(crate) fn is_bclim(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".bclim")
}

pub(crate) fn parse_format(s: &str) -> Result<TextureFormat, String> {
    match s.to_ascii_lowercase().as_str() {
        "l8" => Ok(TextureFormat::L8),
        "a8" => Ok(TextureFormat::A8),
        "la4" => Ok(TextureFormat::La4),
        "la8" => Ok(TextureFormat::La8),
        "hilo8" => Ok(TextureFormat::HiLo8),
        "rgb565" => Ok(TextureFormat::Rgb565),
        "rgb8" => Ok(TextureFormat::Rgb8),
        "rgba5551" => Ok(TextureFormat::Rgba5551),
        "rgba4" => Ok(TextureFormat::Rgba4),
        "rgba8" => Ok(TextureFormat::Rgba8),
        "l4" => Ok(TextureFormat::L4),
        "a4" => Ok(TextureFormat::A4),
        "etc1" => Ok(TextureFormat::Etc1),
        "etc1a4" => Ok(TextureFormat::Etc1A4),
        _ => Err(format!("unknown texture format `{s}`")),
    }
}
