//! Speed of the steps between an edit and the new picture.

use std::hint::black_box;
use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use lytkit_session::{Preview, Screen, Session, View};
use lytkit_testkit::fixtures;

const LAYOUTS: [(&str, &str, Screen); 3] = [
    ("3DS", "layout.bclyt", Screen::Top),
    ("GamePad", "layout_5.bflyt", Screen::GamePad),
    ("TV", "layout_5.bflyt", Screen::Tv),
];

fn session(layout: &str) -> (Session, String) {
    let data = if layout.ends_with(".bclyt") {
        fixtures::visible_archive()
    } else {
        let mut files = fixtures::all().into_iter();
        files.find(|(name, _)| name == "archive.szs").unwrap().1
    };
    let session = Session::open(&data).unwrap();
    let mut files = session.files().into_iter().map(|(path, _)| path);
    let path = files.find(|path| path.ends_with(layout)).unwrap();
    (session, path)
}

fn bench(c: &mut Criterion) {
    for (name, layout, screen) in LAYOUTS {
        let (mut session, path) = session(layout);
        let shared = Arc::default();
        let mut preview = Preview::new();
        let mut group = c.benchmark_group(name);
        group.bench_function("first picture", |b| {
            let request = session.request(&path, View::new(screen), &shared).unwrap();
            b.iter(|| black_box(Preview::new().draw(&request)))
        });
        group.bench_function("move a pane and draw", |b| {
            session.begin_gesture();
            let mut step = 1.0;
            b.iter(|| {
                // Back and forth, so that the pane stays on the screen.
                step = -step;
                let moved = session.edit(&path, "Move pane", |layout| {
                    let pane = layout.pane_mut("P_Picture").unwrap();
                    pane.pane.translate.x += step;
                    Ok(())
                });
                moved.unwrap();
                black_box(
                    preview.draw(&session.request(&path, View::new(screen), &shared).unwrap()),
                )
            });
            session.end_gesture();
        });
        group.bench_function("place", |b| {
            let request = session.request(&path, View::new(screen), &shared).unwrap();
            b.iter(|| black_box(preview.place(&request)))
        });
        group.finish();
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
