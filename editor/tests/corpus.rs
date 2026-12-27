//! Opens real archives in the whole editor. Skipped unless `LYTKIT_CORPUS` is set.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use common::*;
use eframe::egui::MissingGlyphPolicy;
use lytkit_session::{FileKind, Session};
use lytkit_testkit::{files_with_ext, require_corpus};

// Only some archives and panes, to keep the time short.
const ARCHIVE_STEP: usize = 25;
const PANES: usize = 6;

#[test]
fn real_archives_open_edit_and_undo() {
    let dir = require_corpus!();
    let files = files_with_ext(&dir, &["arc", "bin", "sarc", "szs", "lyarc"]);
    let files: Vec<_> = files.into_iter().step_by(ARCHIVE_STEP).collect();
    let (next, opened) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let data = std::fs::read(file).unwrap();
                    let name = file.display().to_string();
                    if Session::open(&data).is_ok() {
                        println!("{name}");
                        opened.fetch_add(1, Ordering::Relaxed);
                        use_archive(&name, data);
                    }
                }
            });
        }
    });
    assert!(opened.into_inner() > 0);
}

fn use_archive(name: &str, data: Vec<u8>) {
    let mut harness = start_with(FakeHost {
        open: vec![opened("real.arc", data.clone())],
        ..FakeHost::default()
    });
    // The test has no fonts of the system for names in Japanese.
    let policy = MissingGlyphPolicy::Tofu;
    harness.ctx.set_missing_glyph_policy(policy);
    click(&mut harness, "Open archive");
    assert_eq!(harness.state().error(), None, "{name}");

    let files = harness.state().document().unwrap().session.files();
    let layouts = files.into_iter().filter(|(_, k)| *k == FileKind::Layout);
    for (path, _) in layouts.take(3) {
        let document = harness.state_mut().document_mut().unwrap();
        document.show_layout(path.clone());
        let layout = document.session.layout(&path).unwrap();
        run(&mut harness);
        let names: Vec<_> = layout.panes().map(|n| n.pane.name.to_string()).collect();
        for pane in names.iter().step_by(names.len().div_ceil(PANES)) {
            let document = harness.state_mut().document_mut().unwrap();
            document.select(Some(pane.clone()));
            run(&mut harness);
            let document = harness.state_mut().document_mut().unwrap();
            // Showing the properties of a pane must not change the file.
            assert!(!document.session.is_changed(), "{name} {path} {pane}");
            let mut moved = document.selected().unwrap();
            moved.translate.y += 8.0;
            document.edit_pane("Move pane", moved).unwrap();
            run(&mut harness);
            let session = &mut harness.state_mut().document_mut().unwrap().session;
            assert!(session.undo().is_some(), "{name} {path} {pane}");
        }
        assert_eq!(harness.state().error(), None, "{name} {path}");
    }
    let document = harness.state().document().unwrap();
    assert!(document.write().unwrap() == data, "{name}");
}
