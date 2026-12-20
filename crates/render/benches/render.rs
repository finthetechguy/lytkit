//! Render speed of a synthetic scene on each screen size.

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use lytkit_format::Vec2;
use lytkit_render::{Scene, Screen, Target};
use lytkit_runtime::{DarcAccessor, Layout, Resources};
use lytkit_testkit::fixtures;

fn resources() -> Resources {
    let data = fixtures::all()
        .into_iter()
        .find(|(n, _)| n == "archive_LZ.bin")
        .expect("fixture archive")
        .1;
    Resources::new(DarcAccessor::read(&data).expect("fixture archive reads"))
}

/// The fixture layout with materials that run the default program, so every pane draws.
fn layout() -> Layout {
    let mut file = fixtures::layout();
    for m in file.materials_mut().expect("fixture materials") {
        m.tev_stages.clear();
        m.alpha_compare = None;
    }
    Layout::new(Arc::new(file), "layout")
}

fn bench(c: &mut Criterion) {
    let res = resources();
    for (name, screen) in [
        ("top 400x240", Screen::Top),
        ("bottom 320x240", Screen::Bottom),
    ] {
        let mut scene = Scene::new();
        for x in [-60.0, 0.0, 60.0] {
            scene.push(layout(), &res, Vec2::new(x, 0.0));
        }
        let mut target = Target::for_screen(screen);
        c.bench_function(name, |b| {
            b.iter(|| {
                scene.render(&mut target);
                black_box(target.pixels());
            })
        });
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
