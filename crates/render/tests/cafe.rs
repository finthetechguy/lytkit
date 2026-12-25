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
