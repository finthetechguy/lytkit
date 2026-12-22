//! One hash over many frames of the synthetic fixtures, so CI on each OS shows whether the pixels match.
//!
//! Frames step by fractions so curve values, rotations and texture coordinates land between pixels,
//! where float differences between platforms would show first.

use std::sync::Arc;

use lytkit_format::Vec2;
use lytkit_render::{Scene, Screen, Target};
use lytkit_runtime::{Binding, DarcAccessor, Layout, Resources};
use lytkit_testkit::fixtures;

/// The hash every OS must give.
const EXPECTED: u64 = 0x596b_c382_b316_1457;

fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |h, &b| {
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

/// The fixture layout on the default program, with the fixture animation bound to every pane.
fn animated() -> Layout {
    let mut file = fixtures::layout();
    for m in file.materials_mut().expect("fixture materials") {
        m.tev_stages.clear();
        m.alpha_compare = None;
    }
    let mut layout = Layout::new(Arc::new(file), "layout");
    let i = layout
        .add_animation(
            Arc::new(fixtures::animation()),
            "animation",
            &Binding::whole_layout(),
        )
        .expect("fixture animation binds");
    layout.animation_mut(i).unwrap().stop();
    layout
}

/// Renders every pose and folds all the pixels into one hash.
fn render_all() -> u64 {
    let res = resources();
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for (screen, offset) in [
        (Screen::Top, Vec2::new(0.25, -0.5)),
        (Screen::Bottom, Vec2::new(-30.75, 12.125)),
    ] {
        let mut scene = Scene::new();
        scene.bounding_outline = Some(lytkit_format::Rgba::new(255, 0, 255, 128));
        scene.push(animated(), &res, offset);
        scene.push(
            animated(),
            &res,
            Vec2::new(offset.x + 40.5, offset.y - 20.0),
        );
        let mut target = Target::for_screen(screen);
        for step in 0..=24 {
            let frame = step as f32 * 1.25;
            for layer in &mut scene.layers {
                layer.layout.animations_mut()[0].set_frame(frame);
                layer.layout.update(0.0);
            }
            scene.render(&mut target);
            hash = fnv1a(hash, target.pixels());
        }
    }
    hash
}

#[test]
fn renders_match_on_every_os() {
    let hash = render_all();
    assert_eq!(
        hash, EXPECTED,
        "render hash {hash:#018x} differs from the pinned one"
    );
}
