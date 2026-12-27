//! Compares the built web page with the desktop. Needs the page in `LYTKIT_WEB` and a browser.

mod common;

use std::process::Command;

use common::*;
use eframe::egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_editor::{Editor, sample};
use lytkit_format::layout::PaneKind;
use lytkit_session::{NewPane, Session};
use lytkit_testkit::fixtures::visible_archive;
use lytkit_testkit::{corpus_dir, files_with_ext};

fn hash(harness: &Harness<'_, Editor>) -> String {
    let pixels = &harness.state().frame().unwrap().pixels;
    let blank = pixels.chunks(4).all(|pixel| pixel == &pixels[..4]);
    assert!(!blank, "a blank picture proves nothing");
    harness.state().picture_hash().unwrap()
}

/// Some archives of the corpus, or none if there is no corpus.
fn real_archives() -> Vec<Vec<u8>> {
    let Some(dir) = corpus_dir() else {
        return Vec::new();
    };
    let files = files_with_ext(&dir, &["arc", "bin", "szs"]);
    let files = files.iter().step_by(400);
    let files = files.map(|file| std::fs::read(file).unwrap());
    files.filter(|data| Session::open(data).is_ok()).collect()
}

/// The Wii U fixture with a pane that can be seen.
fn wii_u() -> Vec<u8> {
    let mut session = Session::open(&fixture("archive.szs")).unwrap();
    let layout = "blyt/layout_5.bflyt";
    let name = session
        .add_pane(layout, "RootPane", NewPane::Picture)
        .unwrap();
    let edited = session.layout(layout).unwrap();
    let pane = &edited.pane(&name).unwrap().pane;
    let PaneKind::Cafe(cafe) = &pane.kind else {
        panic!("not a Wii U pane");
    };
    let PaneKind::Picture(picture) = &cafe.kind else {
        panic!("not a picture");
    };
    let material = picture.material.into();
    let mut files = session.files().into_iter().map(|(path, _)| path);
    let texture = files.rfind(|path| path.ends_with(".bflim"));
    let texture = texture.unwrap();
    let texture = texture.rsplit('/').next().unwrap();
    session.set_texture(layout, material, 0, texture).unwrap();
    session.write().unwrap()
}

#[test]
fn the_page_shows_the_same_pictures() {
    let Some(dist) = std::env::var_os("LYTKIT_WEB") else {
        eprintln!("skipped, since LYTKIT_WEB does not name a built page");
        return;
    };
    let browser = std::env::var_os("LYTKIT_BROWSER").unwrap_or("chromium".into());
    let folder = Folder::new("web");
    let mut archives = Vec::new();
    let mut add = |name: &str, data: Vec<u8>, hash: String| {
        folder.file(name, &data);
        archives.push(format!(r#"{{"name": "{name}", "hash": "{hash}"}}"#));
    };
    // The second name also shows if the browser has the letters.
    for (name, data) in [("visible.arc", visible_archive()), ("日本語.szs", wii_u())] {
        let hash = hash(&open("archive", data.clone()));
        add(name, data, hash);
    }
    for (i, data) in real_archives().into_iter().enumerate() {
        let harness = open_real(data.clone());
        // A real layout may be empty until an animation is chosen.
        let Some(hash) = harness.state().picture_hash() else {
            continue;
        };
        add(&format!("real-{i}.arc"), data, hash);
    }

    let host = FakeHost {
        open: vec![opened("sample.arc", sample().unwrap())],
        ..FakeHost::default()
    };
    let mut harness = start_sized(host, vec2(1280.0, 800.0));
    let button = harness.get_by_label("Open archive").rect().center();
    click(&mut harness, "Open archive");
    let frame = harness.state().frame().unwrap();
    let star = frame.panes.iter().position(|p| p.name() == "P_Star");
    let corners = frame.corners(star.unwrap()).unwrap();
    let [x, y] = [0, 1].map(|i| corners.iter().map(|c| c[i]).sum::<f32>() / 4.0);
    let star = position(&harness, x, y);
    let first = hash(&harness);
    let session = &mut harness.state_mut().document_mut().unwrap().session;
    session.delete_pane("blyt/sample.bclyt", "P_Star").unwrap();
    run(&mut harness);
    let expected = format!(
        r#"{{"sample": "{first}", "changed": "{}", "star": [{}, {}], "open": [{}, {}], "archives": [{}]}}"#,
        hash(&harness),
        star.x.round(),
        star.y.round(),
        button.x.round(),
        button.y.round(),
        archives.join(", ")
    );
    folder.file("expected.json", expected.as_bytes());

    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/web/smoke.mjs");
    let mut command = Command::new("node");
    let status = command.args([script.as_ref(), dist.as_os_str()]);
    let status = status.arg(&folder.0).arg(browser).status().unwrap();
    if let Some(keep) = std::env::var_os("LYTKIT_WEB_SHOTS") {
        for name in [
            "start.png",
            "sample.png",
            "archive.png",
            "changed.png",
            "error.png",
        ] {
            let _ = std::fs::copy(folder.0.join(name), std::path::Path::new(&keep).join(name));
        }
    }
    assert!(status.success());
}
