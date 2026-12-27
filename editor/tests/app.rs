//! The editor, driven through clicks and dropped files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_editor::Editor;
use lytkit_editor::host::{Host, OpenedFile, Replies, Reply};
use lytkit_session::{FileKind, Preview, Screen, Session, View};
use lytkit_testkit::fixtures;

/// Answers each request with the next of some replies, in place of a dialog.
struct FakeHost(Vec<Reply>);

impl Host for FakeHost {
    fn open(&mut self, replies: Replies) {
        if !self.0.is_empty() {
            replies.send(self.0.remove(0));
        }
    }
}

fn opened(name: &str, data: Vec<u8>) -> Reply {
    Reply::Opened(OpenedFile {
        name: name.into(),
        path: None,
        data,
    })
}

fn fixture(name: &str) -> Vec<u8> {
    let files = fixtures::all();
    files.into_iter().find(|(n, _)| n == name).unwrap().1
}

fn start(replies: Vec<Reply>) -> Harness<'static, Editor> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 1000.0))
        .build_eframe(|context| Editor::new(&context.egui_ctx, Box::new(FakeHost(replies))));
    harness.run();
    harness
}

/// An editor that has opened one archive through the start page.
fn open(name: &str, data: Vec<u8>) -> Harness<'static, Editor> {
    let mut harness = start(vec![opened(name, data)]);
    click(&mut harness, "Open archive");
    harness
}

fn click(harness: &mut Harness<'_, Editor>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

#[test]
fn opens_an_archive_and_draws_it() {
    let data = fixtures::visible_archive();
    let harness = open("visible.arc", data.clone());
    harness.get_by_label("visible.arc");
    harness.get_by_label("Canvas");
    let editor = harness.state();
    assert_eq!(editor.error(), None);
    let document = editor.document().unwrap();
    let path = document.layout.clone().unwrap();
    assert_eq!(path, "blyt/layout.bclyt");

    let session = Session::open(&data).unwrap();
    let request = session.request(&path, View::new(Screen::Top), &Arc::default());
    let expected = Preview::new().draw(&request.unwrap());
    assert!(*editor.frame().unwrap() == expected);
}

#[test]
fn lists_files_and_panes() {
    let mut harness = open("visible.arc", fixtures::visible_archive());
    let document = harness.state().document().unwrap();
    let textures = document.files(FileKind::Texture);
    let layout = document.current().unwrap().unwrap();
    let mut names = Vec::new();
    let mut nodes = vec![layout.root_pane().unwrap()];
    while let Some(node) = nodes.pop() {
        names.push(node.pane.name.to_string());
        nodes.extend(&node.children);
    }
    assert!(names.len() > 3);
    for name in &names {
        harness.get_by_label(name);
    }
    assert!(harness.query_by_label(&textures[0]).is_none());
    click(&mut harness, &format!("Textures ({})", textures.len()));
    harness.get_by_label(&textures[0]);
}

#[test]
fn selects_a_pane_in_the_tree() {
    let mut harness = open("visible.arc", fixtures::visible_archive());
    assert_eq!(harness.state().document().unwrap().pane, None);
    click(&mut harness, "P_Picture");
    let document = harness.state().document().unwrap();
    assert_eq!(document.pane.as_deref(), Some("P_Picture"));
    assert!(!document.session.is_changed());
}

#[test]
fn shows_another_layout_and_archive() {
    let mut harness = start(vec![
        opened("archive.szs", fixture("archive.szs")),
        opened("visible.arc", fixtures::visible_archive()),
    ]);
    click(&mut harness, "Open archive");
    let document = harness.state().document().unwrap();
    let layouts = document.files(FileKind::Layout);
    assert!(layouts.len() > 1);
    assert_eq!(document.layout.as_ref(), Some(&layouts[0]));

    click(&mut harness, "P_Picture");
    click(&mut harness, &layouts[1]);
    let document = harness.state().document().unwrap();
    assert_eq!(document.layout.as_ref(), Some(&layouts[1]));
    assert_eq!(document.pane, None);
    let screen = Screen::of(&document.current().unwrap().unwrap());
    let frame = harness.state().frame().unwrap();
    assert_eq!((frame.width, frame.height), screen.size());

    click(&mut harness, "File");
    click(&mut harness, "Open…");
    let editor = harness.state();
    assert_eq!(editor.document().unwrap().name, "visible.arc");
    let frame = editor.frame().unwrap();
    assert_eq!((frame.width, frame.height), Screen::Top.size());
}

#[test]
fn a_bad_file_keeps_the_open_archive() {
    let mut harness = start(vec![
        opened("visible.arc", fixtures::visible_archive()),
        opened("bad.arc", b"not an archive".to_vec()),
        Reply::Failed("gone.arc: not found".into()),
    ]);
    click(&mut harness, "Open archive");
    click(&mut harness, "File");
    click(&mut harness, "Open…");
    let editor = harness.state();
    assert!(editor.error().unwrap().starts_with("bad.arc: "));
    assert_eq!(editor.document().unwrap().name, "visible.arc");

    click(&mut harness, "File");
    click(&mut harness, "Open…");
    assert_eq!(harness.state().error(), Some("gone.arc: not found"));
    click(&mut harness, "Dismiss");
    assert_eq!(harness.state().error(), None);
}

#[test]
fn a_cancelled_dialog_changes_nothing() {
    let mut harness = start(Vec::new());
    click(&mut harness, "Open archive");
    assert!(harness.state().document().is_none());
    assert_eq!(harness.state().error(), None);
}

#[test]
fn an_archive_without_layouts_says_so() {
    let data = lytkit_archive::Darc::new().write().unwrap();
    let harness = open("empty.arc", data);
    harness.get_by_label("This archive has no layouts.");
    assert!(harness.state().frame().is_none());
}

#[derive(Debug)]
struct Dropped(PathBuf, Result<Vec<u8>, String>);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        self.1.clone()
    }
}

#[test]
fn opens_a_dropped_file() {
    let mut harness = start(Vec::new());
    let path = PathBuf::from("folder").join("dropped.arc");
    let mut drop = |data| {
        let file = Arc::new(Dropped(path.clone(), data));
        harness.input_mut().dropped_files.push(file);
        harness.run();
        let editor = harness.state();
        let name = editor.document().map(|d| (d.name.clone(), d.path.clone()));
        (name, editor.error().map(String::from))
    };
    let (document, error) = drop(Err("no access".into()));
    assert_eq!(document, None);
    assert_eq!(error.unwrap(), "dropped.arc: no access");
    let (document, error) = drop(Ok(fixtures::visible_archive()));
    assert_eq!(document, Some(("dropped.arc".into(), Some(path.clone()))));
    assert_eq!(error, None);
}
