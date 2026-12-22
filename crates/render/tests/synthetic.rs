//! Renders of the synthetic fixtures, pinned by hash so any change to the output shows up.
//!
//! A change that is meant to alter the output updates the hashes here, after a look at the new images.

use std::sync::Arc;

use lytkit_format::Vec2;
use lytkit_render::{ColorRounding, Scene, Screen, Target};
use lytkit_runtime::{Binding, DarcAccessor, Layout, Resources};
use lytkit_testkit::fixtures;

/// 64-bit FNV-1a, which is the same on every platform.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn resources() -> Resources {
    let data = fixtures::all()
        .into_iter()
        .find(|(n, _)| n == "archive_LZ.bin")
        .expect("fixture archive")
        .1;
    Resources::new(DarcAccessor::read(&data).expect("fixture archive reads"))
}

/// The fixture layout as stored, or with every material on the default program so all panes draw.
fn layout(default_program: bool) -> Layout {
    let mut file = fixtures::layout();
    if default_program {
        for m in file.materials_mut().expect("fixture materials") {
            m.tev_stages.clear();
            m.alpha_compare = None;
        }
    }
    Layout::new(Arc::new(file), "layout")
}

/// The pixels of each synthetic scene, by name.
pub fn renders() -> Vec<(&'static str, Target)> {
    let res = resources();
    let mut out = Vec::new();
    let mut draw = |name, screen, layers: Vec<(Layout, Vec2)>, outline, rounding| {
        let mut scene = Scene::new();
        scene.bounding_outline = outline;
        scene.color_rounding = rounding;
        for (layout, offset) in layers {
            scene.push(layout, &res, offset);
        }
        let mut target = Target::for_screen(screen);
        scene.render(&mut target);
        out.push((name, target));
    };
    draw(
        "stored",
        Screen::Top,
        vec![(layout(false), Vec2::default())],
        None,
        ColorRounding::Nearest,
    );
    draw(
        "default program",
        Screen::Bottom,
        vec![(layout(true), Vec2::default())],
        None,
        ColorRounding::Nearest,
    );
    draw(
        "truncated colours",
        Screen::Bottom,
        vec![(layout(true), Vec2::default())],
        None,
        ColorRounding::Truncate,
    );
    draw(
        "stacked",
        Screen::Top,
        vec![
            (layout(true), Vec2::new(-60.0, 10.0)),
            (layout(true), Vec2::new(60.0, -10.0)),
        ],
        Some(lytkit_format::Rgba::new(255, 0, 255, 255)),
        ColorRounding::Nearest,
    );
    for frame in [0.0, 25.0] {
        let mut posed = layout(true);
        let anim = Arc::new(fixtures::animation());
        let i = posed
            .add_animation(anim, "animation", &Binding::whole_layout())
            .expect("fixture animation binds");
        posed.animation_mut(i).unwrap().stop();
        posed.animation_mut(i).unwrap().set_frame(frame);
        posed.update(0.0);
        let name = if frame == 0.0 { "posed 0" } else { "posed 25" };
        draw(
            name,
            Screen::Top,
            vec![(posed, Vec2::default())],
            None,
            ColorRounding::Nearest,
        );
    }
    out
}

/// Hashes the pixels must keep, by scene name.
const HASHES: &[(&str, u64)] = &[
    ("stored", 0x0f97_342e_324f_bb25),
    ("default program", 0x004e_f06d_1948_d332),
    ("truncated colours", 0x99d3_cf2c_b7e3_ea9c),
    ("stacked", 0x0a4d_4589_92bc_862f),
    ("posed 0", 0x2bb2_d35d_89ff_92dc),
    ("posed 25", 0xe426_4fec_a32d_c2ee),
];

#[test]
fn synthetic_renders_keep_their_hashes() {
    let renders = renders();
    assert_eq!(renders.len(), HASHES.len());
    let got: Vec<_> = renders
        .iter()
        .map(|(name, t)| (*name, fnv1a(t.pixels())))
        .collect();
    let want: Vec<_> = HASHES.to_vec();
    assert_eq!(
        got, want,
        "pixels changed; check the new images before updating the hashes"
    );
}

#[test]
fn synthetic_renders_draw_something() {
    // The stored fixture materials are arbitrary and come out black, so only the hash covers them.
    for (name, target) in renders().into_iter().filter(|(n, _)| *n != "stored") {
        let lit = target
            .pixels()
            .chunks(4)
            .filter(|p| p[..3] != [0, 0, 0])
            .count();
        assert!(lit > 100, "{name}: only {lit} lit pixels");
        assert!(target.pixels().chunks(4).all(|p| p[3] == 255), "{name}");
    }
}
