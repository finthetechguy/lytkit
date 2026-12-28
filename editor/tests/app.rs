//! The editor, driven through clicks and dropped files.

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::*;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_editor::Editor;
use lytkit_editor::host::Reply;
use lytkit_session::{FileKind, Preview, Screen, Session, View};
use lytkit_testkit::fixtures;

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
    click_item(&mut harness, "Open…");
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
    click_item(&mut harness, "Open…");
    let editor = harness.state();
    assert!(editor.error().unwrap().starts_with("bad.arc: "));
    assert_eq!(editor.document().unwrap().name, "visible.arc");

    click(&mut harness, "File");
    click_item(&mut harness, "Open…");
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
        run(&mut harness);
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

fn selected(harness: &Harness<'_, Editor>) -> Option<String> {
    harness.state().document().unwrap().pane.clone()
}

/// How many closed lines of a color are drawn.
fn outlines(harness: &Harness<'_, Editor>, color: egui::Color32) -> usize {
    let shapes = harness.output().shapes.iter();
    let is_outline = |shape: &egui::Shape| {
        matches!(shape, egui::Shape::Path(path) if path.closed
            && path.stroke.color == egui::epaint::ColorMode::Solid(color))
    };
    shapes.filter(|s| is_outline(&s.shape)).count()
}

const SELECTED: egui::Color32 = egui::Color32::from_rgb(255, 170, 40);
const OUTLINE: egui::Color32 = egui::Color32::from_gray(130);
const PRIMARY: egui::PointerButton = egui::PointerButton::Primary;

#[test]
fn a_click_on_the_picture_selects_in_the_tree() {
    let mut harness = pictures();
    // Collapse the null pane, so that the first picture is not in the tree.
    let state = harness.get_by_label("N_Null_00").rect();
    let arrow = egui::pos2(state.left() - 10.0, state.center().y);
    harness.hover_at(arrow);
    harness.run();
    harness.drag_at(arrow);
    harness.drop_at(arrow);
    run(&mut harness);
    assert!(harness.query_by_label("P_Picture_00").is_none());

    click_at(&mut harness, PRIMARY, 175.0, 120.0);
    assert_eq!(selected(&harness).as_deref(), Some("P_Picture_00"));
    harness.get_by_label("P_Picture_00");
    assert_eq!(outlines(&harness, SELECTED), 1);

    click_at(&mut harness, PRIMARY, 20.0, 20.0);
    assert_eq!(selected(&harness), None);
    assert_eq!(outlines(&harness, SELECTED), 0);
}

#[test]
fn a_click_in_the_tree_selects_on_the_picture() {
    let mut harness = pictures();
    assert_eq!(outlines(&harness, SELECTED), 0);
    click(&mut harness, "P_Picture_01");
    assert_eq!(outlines(&harness, SELECTED), 1);
}

#[test]
fn clicks_in_one_place_go_through_the_panes() {
    let mut harness = pictures();
    let order = ["P_Picture_01", "P_Picture_00", "N_Null_00", "P_Picture_01"];
    for name in order {
        click_at(&mut harness, PRIMARY, 215.0, 120.0);
        assert_eq!(selected(&harness).as_deref(), Some(name));
    }
    // A click elsewhere starts from the top again.
    click_at(&mut harness, PRIMARY, 215.0, 120.0);
    click_at(&mut harness, PRIMARY, 215.0, 135.0);
    assert_eq!(selected(&harness).as_deref(), Some("P_Picture_01"));
}

#[test]
fn a_menu_lists_the_panes_in_one_place() {
    let mut harness = pictures();
    click_at(&mut harness, egui::PointerButton::Secondary, 215.0, 120.0);
    harness.get_by_label("Select N_Null_00");
    click(&mut harness, "Select P_Picture_00");
    assert_eq!(selected(&harness).as_deref(), Some("P_Picture_00"));
}

#[test]
fn scrolling_zooms_and_moves() {
    let mut harness = pictures();
    let scale = |h: &Harness<'_, Editor>| position(h, 1.0, 0.0).x - position(h, 0.0, 0.0).x;
    let fit = scale(&harness);
    click(&mut harness, "100%");
    assert!((scale(&harness) - 1.0).abs() < 1e-3);

    // Zoom keeps the pixel under the pointer in place.
    let pointer = position(&harness, 100.0, 60.0);
    harness.hover_at(pointer);
    harness.run();
    harness.event(egui::Event::Zoom(3.0));
    run(&mut harness);
    assert!((scale(&harness) - 3.0).abs() < 1e-3);
    assert!(position(&harness, 100.0, 60.0).distance(pointer) < 0.1);

    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Trackpad,
        delta: egui::vec2(12.0, -30.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    run(&mut harness);
    let moved = position(&harness, 100.0, 60.0) - pointer;
    assert!((moved - egui::vec2(12.0, -30.0)).length() < 0.5, "{moved}");

    harness.event(egui::Event::Zoom(1000.0));
    run(&mut harness);
    assert!((scale(&harness) - 32.0).abs() < 1e-3);
    click(&mut harness, "Fit");
    assert!((scale(&harness) - fit).abs() < 1e-3);
}

#[test]
fn a_middle_drag_moves_the_picture() {
    let mut harness = pictures();
    let start = position(&harness, 200.0, 120.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Middle,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let end = start + egui::vec2(50.0, 25.0);
    harness.hover_at(start);
    harness.run();
    harness.event(button(start, true));
    harness.run();
    harness.hover_at(end);
    harness.run();
    harness.event(button(end, false));
    run(&mut harness);
    assert!(position(&harness, 200.0, 120.0).distance(end) < 0.1);
    assert_eq!(selected(&harness), None);
}

#[test]
fn outlines_can_be_shown() {
    let mut harness = pictures();
    assert_eq!(outlines(&harness, OUTLINE), 0);
    click(&mut harness, "Outlines");
    assert_eq!(outlines(&harness, OUTLINE), 3);
    click(&mut harness, "Outlines");
    assert_eq!(outlines(&harness, OUTLINE), 0);
}

#[test]
fn the_screen_can_be_chosen() {
    let mut harness = pictures();
    for (label, screen) in [
        ("Bottom screen", Screen::Bottom),
        ("Top screen", Screen::Top),
    ] {
        click(&mut harness, label);
        let frame = harness.state().frame().unwrap();
        assert_eq!((frame.width, frame.height), screen.size());
    }
}

#[test]
fn a_broken_layout_shows_an_error() {
    let mut session = Session::open(&fixtures::visible_archive()).unwrap();
    session
        .change("Break", |c| {
            let mut data = c.bytes(LAYOUT)?.to_vec();
            data.truncate(40);
            c.set_bytes(LAYOUT, data)
        })
        .unwrap();
    let harness = open("broken.arc", session.write().unwrap());
    assert!(harness.state().frame().is_none());
    let error = harness.state().document().unwrap().current().unwrap();
    let error = error.unwrap_err().to_string();
    assert_eq!(harness.get_all_by_label(&error).count(), 2);
}

#[test]
fn missing_files_are_counted() {
    let mut session = Session::open(&fixtures::visible_archive()).unwrap();
    session
        .change("Break", |c| {
            c.set_bytes("timg/texture_00.bclim", b"broken".to_vec())
        })
        .unwrap();
    let harness = open("broken.arc", session.write().unwrap());
    assert!(harness.state().frame().is_some());
    harness.get_by_label("Problems: 1");
}

#[test]
fn the_sample_opens_and_the_host_learns_of_changes() {
    let host = FakeHost::default();
    let told = host.told.clone();
    let mut harness = start_with(host);
    click(&mut harness, "Try a sample");
    assert_eq!(harness.state().error(), None);
    harness.get_by_label("Problems: 0");
    harness.get_by_label("P_Star");
    let first = harness.state().picture_hash().unwrap();
    assert!(told.borrow().is_empty());
    let star = |harness: &mut Harness<'_, Editor>| {
        let session = &mut harness.state_mut().document_mut().unwrap().session;
        session.delete_pane("blyt/sample.bclyt", "P_Star").unwrap();
        run(harness);
    };
    star(&mut harness);
    assert_ne!(harness.state().picture_hash().unwrap(), first);
    let document = harness.state_mut().document_mut().unwrap();
    document.session.undo();
    run(&mut harness);
    assert_eq!(harness.state().picture_hash().unwrap(), first);
    assert_eq!(*told.borrow(), [true, false]);
}

#[test]
fn narrow_window_keeps_the_canvas_and_editing_controls_reachable() {
    let host = FakeHost {
        open: vec![opened("visible.arc", fixtures::visible_archive())],
        ..FakeHost::default()
    };
    let mut harness = start_sized(host, egui::vec2(360., 720.));
    click(&mut harness, "Open archive");
    let area = harness.get_by_label("Canvas").rect();
    assert!(area.width() > 300. && area.right() <= 360., "{area:?}");
    let picture = harness.state().picture_hash().unwrap();
    click(&mut harness, "Browse");
    click(&mut harness, "P_Picture");
    click(&mut harness, "Inspect");
    click(&mut harness, "Visible");
    click(&mut harness, "Preview");
    assert_ne!(harness.state().picture_hash().unwrap(), picture);
}
