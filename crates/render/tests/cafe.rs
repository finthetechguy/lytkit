//! Compare Wii U projection and indirect texture stages with captured output.

use lytkit_format::Vec2;
use lytkit_render::{Renderer, Target};
use lytkit_runtime::{DarcAccessor, Layout, Resources};
use lytkit_testkit::{read_png, require_captures};

#[test]
fn cafe_materials() {
    let dir = require_captures!().join("cafe");
    if !dir.is_dir() {
        return;
    }
    let data = std::fs::read(dir.join("probes.arc")).unwrap();
    let resources = Resources::new(DarcAccessor::read(&data).unwrap());
    let file = resources.layout("ConfigTvBase_00.bflyt").unwrap();
    let mut layout = Layout::new(file, "ConfigTvBase_00");
    layout.set_offset(Vec2::new(0., -53.25));
    layout.calculate();
    let mut target = Target::new(1280, 720);
    Renderer::new(&resources).render(&layout, &mut target);
    let (w, h, capture) = read_png(&dir.join("probes.png"));
    assert_eq!(w, target.width());
    let top = h - target.height();
    // Each 64-pixel square has a two-pixel border outside the comparison.
    for (i, case) in [
        "tint",
        "screen",
        "pane",
        "multiply",
        "indirect",
        "second map",
        "both maps",
        "two offsets",
    ]
    .iter()
    .enumerate()
    {
        let mut max = 0;
        let left = 375 + 94 * i;
        for y in 383..443 {
            for x in left..left + 60 {
                let offset = ((y + top) * w + x) * 4;
                for (a, b) in target.pixel(x, y)[..3]
                    .iter()
                    .zip(&capture[offset..offset + 3])
                {
                    max = max.max(a.abs_diff(*b));
                }
            }
        }
        assert!(max <= 2, "{case} maximum channel difference {max}");
    }
}

#[test]
fn cafe_bc5_edges() {
    let dir = require_captures!().join("cafe");
    if !dir.is_dir() {
        return;
    }
    let data = std::fs::read(dir.join("numbers.arc")).unwrap();
    let resources = Resources::new(DarcAccessor::read(&data).unwrap());
    let mut file = (*resources.layout("ConfigTvBase_00.bflyt").unwrap()).clone();
    file.root_pane_mut().unwrap().pane.scale = Vec2::new(1.5, 1.5);
    let mut layout = Layout::new(file.into(), "ConfigTvBase_00");
    // The native TV frame places the top edge at 572 + 26/256 pixels.
    layout.set_offset(Vec2::new(0., -80. - 26. / 256.));
    layout.calculate();
    let mut target = Target::new(1920, 1080);
    Renderer::new(&resources)
        .with_nvidia_bc5()
        .render(&layout, &mut target);
    let (w, h, capture) = read_png(&dir.join("numbers.png"));
    assert_eq!(w, 1280);
    let top = h - 720;
    for i in 0..6 {
        let mut max = 0;
        let left = 375 + 94 * i;
        for y in 383..443 {
            for x in left..left + 60 {
                let offset = ((y + top) * w + x) * 4;
                for (a, b) in tv_pixel(&target, x, y)
                    .iter()
                    .zip(&capture[offset..offset + 3])
                {
                    max = max.max(a.abs_diff(*b));
                }
            }
        }
        eprintln!("panel {i} maximum channel difference {max}");
        assert!(max <= 2, "panel {i} maximum channel difference {max}");
    }
}

// At 3:2 downscale the sample centres alternate between quarter and three-quarter texels.
fn tv_pixel(target: &Target, x: usize, y: usize) -> [u8; 3] {
    let taps = |i: usize| {
        if i.is_multiple_of(2) {
            [3u16, 1]
        } else {
            [1, 3]
        }
    };
    let mut sum = [0u16; 3];
    for (j, wy) in taps(y).into_iter().enumerate() {
        for (i, wx) in taps(x).into_iter().enumerate() {
            let pixel = target.pixel(x * 3 / 2 + i, y * 3 / 2 + j);
            for (s, c) in sum.iter_mut().zip(pixel) {
                *s += u16::from(c) * wx * wy;
            }
        }
    }
    sum.map(|s| ((s + 8) / 16) as u8)
}
