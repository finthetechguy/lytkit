//! `lytkit render`: draw a layout to PNG.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::ValueEnum;
use lytkit_format::{Font, Rgba, Vec2};
use lytkit_render::{ColorRounding, Scene, Target};
use lytkit_runtime::{Binding, DarcAccessor, FolderAccessor, Layout, MultiAccessor, Resources};

use crate::Input;

/// A console screen size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Screen {
    /// 400x240.
    Top,
    /// 320x240.
    Bottom,
    /// 1280x720.
    Tv,
    /// 854x480.
    Drc,
}

/// What to draw and where to write it.
#[derive(Debug)]
pub(crate) struct Options {
    pub(crate) source: PathBuf,
    pub(crate) extra_sources: Vec<PathBuf>,
    pub(crate) layout: String,
    pub(crate) out: PathBuf,
    pub(crate) anims: Vec<String>,
    pub(crate) frame: f32,
    pub(crate) frames: Option<String>,
    pub(crate) bind: Option<String>,
    pub(crate) screen: Screen,
    pub(crate) size: Option<String>,
    pub(crate) fonts: Vec<String>,
    pub(crate) bounds: bool,
    pub(crate) console_rounding: bool,
}

pub(crate) fn run(opts: &Options) -> Result<(), String> {
    let mut files = MultiAccessor::new();
    for source in std::iter::once(&opts.source).chain(&opts.extra_sources) {
        if source.is_dir() {
            files.push(FolderAccessor::new(source));
        } else {
            let raw = fs::read(source).map_err(|e| format!("{}: {e}", source.display()))?;
            files.push(DarcAccessor::read(&raw).map_err(|e| format!("{}: {e}", source.display()))?);
        }
    }
    let res = Resources::new(files);
    for spec in &opts.fonts {
        let (name, path) = spec
            .split_once('=')
            .ok_or_else(|| format!("--font {spec}: expected NAME=path"))?;
        let path = Path::new(path);
        let input = Input::load(path)?;
        let font =
            Arc::new(Font::read(&input.data).map_err(|e| format!("{}: {e}", path.display()))?);
        if name.to_ascii_lowercase().starts_with("cbf_") {
            res.set_system_font(Some(font.clone()));
        }
        res.register_font(name, font);
    }

    let (width, height) = match &opts.size {
        Some(s) => parse_size(s)?,
        None => match opts.screen {
            Screen::Top => lytkit_render::Screen::Top.size(),
            Screen::Bottom => lytkit_render::Screen::Bottom.size(),
            Screen::Tv => (1280, 720),
            Screen::Drc => (854, 480),
        },
    };

    let mut layout = Layout::create(&res, &opts.layout).map_err(|e| e.to_string())?;
    let mut missing = std::collections::BTreeSet::new();
    missing_parts(&layout, &mut missing);
    for name in missing {
        errln!("warning: missing part {name}, supply its archive or folder with --resource");
    }
    let binding = parse_binding(opts.bind.as_deref());
    for name in &opts.anims {
        layout
            .create_animation(&res, name, &binding)
            .map_err(|e| e.to_string())?;
    }

    let mut scene = Scene::new();
    if opts.bounds {
        scene.bounding_outline = Some(Rgba::new(255, 0, 255, 255));
    }
    if opts.console_rounding {
        scene.color_rounding = ColorRounding::Truncate;
    }
    scene.push(layout, &res, Vec2::default());
    let mut target = Target::new(width, height);

    match &opts.frames {
        None => {
            pose(&mut scene.layers[0].layout, opts.frame);
            scene.render(&mut target);
            write_png(&opts.out, &target)
        }
        Some(range) => {
            let (start, end) = parse_range(range)?;
            for frame in start..end {
                pose(&mut scene.layers[0].layout, frame as f32);
                scene.render(&mut target);
                write_png(&numbered(&opts.out, frame), &target)?;
            }
            Ok(())
        }
    }
}

fn missing_parts(layout: &Layout, missing: &mut std::collections::BTreeSet<String>) {
    if layout.resource().flavor() != lytkit_format::Flavor::Cafe {
        return;
    }
    for (index, node) in layout.resource().panes().enumerate() {
        if let Some(child) = layout.part(index) {
            missing_parts(child, missing);
        } else if let Ok(Some(part)) = node.pane.cafe_part()
            && !part.layout.is_empty()
        {
            missing.insert(part.layout);
        }
    }
}

/// Moves every animation of `layout` to `frame` and applies the poses in order.
fn pose(layout: &mut Layout, frame: f32) {
    for anim in layout.animations_mut() {
        anim.stop();
        anim.set_frame(frame);
    }
    layout.update(0.0);
}

/// `all` binds every pane, `NAME+` a group with the descendants of its panes, and `NAME` a group.
fn parse_binding(spec: Option<&str>) -> Binding {
    match spec {
        None => Binding::default(),
        Some("all") => Binding::whole_layout(),
        Some(s) => match s.strip_suffix('+') {
            Some(group) => Binding::group_with_descendants(group),
            None => Binding::group(s),
        },
    }
}

fn parse_size(s: &str) -> Result<(usize, usize), String> {
    let bad = || format!("--size {s}: expected WIDTHxHEIGHT, each from 1 to 4096");
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(bad)?;
    let w: usize = w.trim().parse().map_err(|_| bad())?;
    let h: usize = h.trim().parse().map_err(|_| bad())?;
    if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
        return Err(bad());
    }
    Ok((w, h))
}

/// `a..b` leaves out `b`; `a..=b` takes it in.
fn parse_range(s: &str) -> Result<(u32, u32), String> {
    let bad = || format!("--frames {s}: expected START..END or START..=END");
    let (a, b, inclusive) = match s.split_once("..=") {
        Some((a, b)) => (a, b, true),
        None => {
            let (a, b) = s.split_once("..").ok_or_else(bad)?;
            (a, b, false)
        }
    };
    let a: u32 = a.trim().parse().map_err(|_| bad())?;
    let b: u32 = b.trim().parse().map_err(|_| bad())?;
    let end = if inclusive {
        b.checked_add(1).ok_or_else(bad)?
    } else {
        b
    };
    if a >= end {
        return Err(bad());
    }
    Ok((a, end))
}

/// `out.png` becomes `out_0007.png` for frame 7.
fn numbered(out: &Path, frame: u32) -> PathBuf {
    let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or("frame");
    let ext = out.extension().and_then(|s| s.to_str()).unwrap_or("png");
    out.with_file_name(format!("{stem}_{frame:04}.{ext}"))
}

fn write_png(path: &Path, target: &Target) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = fs::File::create(path).map_err(|e| err(&e))?;
    let mut enc = png::Encoder::new(
        BufWriter::new(file),
        target.width() as u32,
        target.height() as u32,
    );
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| err(&e))?;
    w.write_image_data(target.pixels()).map_err(|e| err(&e))?;
    w.finish().map_err(|e| err(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("64x32"), Ok((64, 32)));
        assert_eq!(parse_size("8X8"), Ok((8, 8)));
        assert!(parse_size("0x8").is_err());
        assert!(parse_size("64").is_err());
        assert!(parse_size("5000x1").is_err());
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("0..3"), Ok((0, 3)));
        assert_eq!(parse_range("2..=4"), Ok((2, 5)));
        assert!(parse_range("3..3").is_err());
        assert!(parse_range("a..b").is_err());
        assert!(parse_range("7").is_err());
    }

    #[test]
    fn bindings() {
        assert_eq!(parse_binding(None), Binding::default());
        assert_eq!(parse_binding(Some("all")), Binding::whole_layout());
        assert_eq!(
            parse_binding(Some("G_A+")),
            Binding::group_with_descendants("G_A")
        );
        assert_eq!(parse_binding(Some("G_A")), Binding::group("G_A"));
    }

    #[test]
    fn numbering() {
        assert_eq!(
            numbered(Path::new("dir/out.png"), 7),
            PathBuf::from("dir/out_0007.png")
        );
        assert_eq!(
            numbered(Path::new("shot"), 12),
            PathBuf::from("shot_0012.png")
        );
    }
}
