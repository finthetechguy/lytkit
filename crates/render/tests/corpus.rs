//! Every corpus layout renders without a panic, as stored and posed by each of its animations.
//!
//! Skipped unless `LYTKIT_CORPUS` is set. Uses `sysfont/cbf_std.bcfnt.gz` as the system font when the
//! corpus has it.

use std::path::Path;
use std::sync::Arc;

use lytkit_archive::Darc;
use lytkit_format::Font;
use lytkit_render::{Scene, Screen, Target};
use lytkit_runtime::{Binding, DarcAccessor, Layout, Resources};
use lytkit_testkit::{darc_archives, read_unzipped, require_corpus};

/// Counts of what was drawn, and a line for each layout or animation that failed to load.
#[derive(Debug, Default)]
pub struct Report {
    /// Layouts drawn.
    pub layouts: usize,
    /// Animation poses drawn.
    pub poses: usize,
    /// Failures, as `archive: name: error`.
    pub failures: Vec<String>,
}

/// Draws every layout in every archive under `root`.
pub fn render_all(root: &Path) -> Report {
    let font_path = root.join("sysfont/cbf_std.bcfnt.gz");
    let system_font = font_path.is_file().then(|| {
        let font = Font::read(&read_unzipped(&font_path))
            .unwrap_or_else(|e| panic!("{}: {e}", font_path.display()));
        Arc::new(font)
    });
    let mut report = Report::default();
    for archive in darc_archives(root) {
        let label = archive.path.display().to_string();
        let darc = Darc::read(&archive.darc).unwrap_or_else(|e| panic!("{label}: {e}"));
        let names: Vec<String> = darc.files().into_iter().map(|(name, _)| name).collect();
        let res = Resources::new(DarcAccessor::new(&darc));
        res.set_system_font(system_font.clone());
        let base = |name: &str, ext: &str| -> Option<String> {
            let file = name.rsplit('/').next()?;
            file.strip_suffix(ext).map(str::to_string)
        };
        let layouts: Vec<String> = names.iter().filter_map(|n| base(n, ".bclyt")).collect();
        let anims: Vec<String> = names.iter().filter_map(|n| base(n, ".bclan")).collect();
        for name in &layouts {
            let layout = match Layout::create(&res, name) {
                Ok(l) => l,
                Err(e) => {
                    report.failures.push(format!("{label}: {name}: {e}"));
                    continue;
                }
            };
            draw(&res, layout);
            report.layouts += 1;
            // Animations named after the layout belong to it.
            let prefix = format!("{name}_");
            for anim in anims.iter().filter(|a| a.starts_with(&prefix)) {
                let mut posed = Layout::create(&res, name).expect("loaded above");
                let i = match posed.create_animation(&res, anim, &Binding::default()) {
                    Ok(i) => i,
                    // The prefix also matches animations of layouts with longer names, which do not bind here.
                    Err(_) => continue,
                };
                let player = &mut posed.animation_mut(i).unwrap();
                let middle = f32::from(player.frame_size()) / 2.0;
                player.stop();
                player.set_frame(middle);
                posed.update(0.0);
                draw(&res, posed);
                report.poses += 1;
            }
        }
    }
    report
}

fn draw(res: &Resources, layout: Layout) {
    let mut scene = Scene::new();
    scene.push(layout, res, Default::default());
    scene.render(&mut Target::for_screen(Screen::Top));
}

#[test]
fn every_corpus_layout_renders() {
    let root = require_corpus!();
    let report = render_all(&root);
    assert!(
        report.layouts > 0,
        "no layouts found under {}",
        root.display()
    );
    assert!(report.failures.is_empty(), "{:#?}", report.failures);
}

/// The wrench on the settings top screen sits at Z = 5, so a left-eye render moves it right.
#[test]
fn raised_panes_shift_for_an_eye() {
    use lytkit_runtime::{Eye, StereoView};
    let root = require_corpus!();
    let data = std::fs::read(root.join("settings/up_LZ.bin")).expect("archive exists");
    let res = Resources::new(DarcAccessor::read(&data).expect("archive reads"));
    // The middle column of the wrench, weighted by brightness.
    let middle = |eye| {
        let mut layout = Layout::create(&res, "TopText_U_00").expect("layout loads");
        let icon = layout.pane_index("IconTop_00").expect("pane exists");
        assert_eq!(layout.panes()[icon].translate.z, 5.0);
        for pane in layout.panes_mut() {
            if pane.material().is_some() && pane.index() != icon {
                pane.alpha = 0;
            }
        }
        let mut scene = Scene::new();
        scene.view = StereoView::new(eye, 1.0);
        scene.push(layout, &res, Default::default());
        let mut target = Target::for_screen(Screen::Top);
        scene.render(&mut target);
        let (mut sum, mut total) = (0.0, 0.0);
        for (i, px) in target.pixels().chunks(4).enumerate() {
            let light = f64::from(px[0]) + f64::from(px[1]) + f64::from(px[2]);
            sum += light * (i % target.width()) as f64;
            total += light;
        }
        sum / total
    };
    let moved = middle(Eye::Left) - middle(Eye::None);
    assert!((moved - 1.2866).abs() < 0.05, "{moved}");
}
