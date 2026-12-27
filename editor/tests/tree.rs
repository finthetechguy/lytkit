//! Panes and groups that are changed in the tree.

mod common;

use common::*;
use eframe::egui::{Key, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use lytkit_editor::Editor;
use lytkit_format::Layout;
use lytkit_session::{FileKind, Session};
use lytkit_testkit::fixtures;

const CAFE: &str = "blyt/layout_5.bflyt";

fn session<'a>(harness: &'a mut Harness<'_, Editor>) -> &'a mut Session {
    &mut harness.state_mut().document_mut().unwrap().session
}

fn layout(harness: &Harness<'_, Editor>) -> std::sync::Arc<Layout> {
    let document = harness.state().document().unwrap();
    document.current().unwrap().unwrap()
}

fn selected(harness: &Harness<'_, Editor>) -> Option<String> {
    harness.state().document().unwrap().pane.clone()
}

/// The names of the panes below a pane, in order.
fn children(harness: &Harness<'_, Editor>, name: &str) -> Vec<String> {
    let layout = layout(harness);
    let node = layout.pane(name).unwrap();
    node.children
        .iter()
        .map(|c| c.pane.name.to_string())
        .collect()
}

fn right_click(harness: &mut Harness<'_, Editor>, label: &str) {
    harness.get_by_label(label).click_secondary();
    run(harness);
}

fn press(harness: &mut Harness<'_, Editor>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    run(harness);
}

fn place(harness: &Harness<'_, Editor>, label: &str, part: f32) -> Pos2 {
    let rect = harness.get_by_label(label).rect();
    pos2(rect.center().x, rect.top() + rect.height() * part)
}

/// Drags a row to a part of another row, from 0 at its top to 1 at its bottom.
fn drag_row(harness: &mut Harness<'_, Editor>, from: &str, to: &str, part: f32) {
    let start = place(harness, from, 0.5);
    harness.hover_at(start);
    run(harness);
    harness.drag_at(start);
    run(harness);
    let end = place(harness, to, part);
    for t in [0.3, 0.7, 1.0] {
        harness.hover_at(start + (end - start) * t);
        run(harness);
    }
    harness.drop_at(end);
    run(harness);
}

#[test]
fn add_below_the_selected_pane() {
    let mut harness = pictures();
    for (item, name, parent) in [
        ("Picture", "P_Picture_02", "RootPane"),
        ("Null pane", "N_Null_01", "P_Picture_02"),
        ("Bounding pane", "B_Bounding_00", "N_Null_01"),
        ("Text", "T_Text_00", "B_Bounding_00"),
    ] {
        click(&mut harness, "Add");
        click(&mut harness, item);
        assert_eq!(harness.state().error(), None);
        assert_eq!(selected(&harness).as_deref(), Some(name));
        assert!(children(&harness, parent).contains(&name.to_string()));
        harness.get_by_label(name);
    }
    // Without a selection, a pane goes below the root.
    let document = harness.state_mut().document_mut().unwrap();
    document.pane = None;
    run(&mut harness);
    click(&mut harness, "Add");
    click(&mut harness, "Null pane");
    assert_eq!(children(&harness, "RootPane").last().unwrap(), "N_Null_02");
}

#[test]
fn add_and_duplicate_from_the_menu_of_a_row() {
    let mut harness = pictures();
    right_click(&mut harness, "N_Null_00");
    harness.get_by_label_contains("Add below").click();
    run(&mut harness);
    click(&mut harness, "Null pane");
    assert_eq!(
        children(&harness, "N_Null_00"),
        ["P_Picture_00", "N_Null_01"]
    );

    right_click(&mut harness, "N_Null_00");
    click_item(&mut harness, "Duplicate");
    assert_eq!(selected(&harness).as_deref(), Some("N_Null_02"));
    let root = ["N_Null_00", "N_Null_02", "P_Picture_01"];
    assert_eq!(children(&harness, "RootPane"), root);
    assert_eq!(children(&harness, "N_Null_02").len(), 2);
}

#[test]
fn the_root_has_a_smaller_menu() {
    let mut harness = pictures();
    right_click(&mut harness, "RootPane");
    harness.get_by_label_contains("Add below");
    assert!(harness.query_by_label_contains("Duplicate").is_none());
    assert!(harness.query_by_label_contains("Rename…").is_none());
}

#[test]
fn delete_and_duplicate_with_keys() {
    let mut harness = pictures();
    click(&mut harness, "P_Picture_01");
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert_eq!(selected(&harness).as_deref(), Some("P_Picture_02"));
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(selected(&harness), None);
    assert!(layout(&harness).pane("P_Picture_02").is_none());
    // Without a selection, the key does nothing.
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(session(&mut harness).undo_label(), Some("Delete pane"));
    session(&mut harness).undo();
    session(&mut harness).undo();
    assert!(!session(&mut harness).is_changed());

    // In a field, the key edits the text.
    run(&mut harness);
    click(&mut harness, "P_Picture_01");
    click(&mut harness, "Width");
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(layout(&harness).pane("P_Picture_01").is_some());
}

#[test]
fn deleting_the_root_is_refused() {
    let mut harness = pictures();
    click(&mut harness, "RootPane");
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(harness.state().error().is_some());
    assert!(!session(&mut harness).is_changed());
}

fn type_name(harness: &mut Harness<'_, Editor>, name: &str) {
    press(harness, Modifiers::COMMAND, Key::A);
    harness.event(eframe::egui::Event::Text(name.into()));
    run(harness);
}

#[test]
fn rename_also_in_animations() {
    let data = fixtures::visible_archive();
    for change in [true, false] {
        let mut harness = open("visible.arc", data.clone());
        let animations = session(&mut harness).animations_of("P_Picture");
        assert!(!animations.is_empty());
        click(&mut harness, "P_Picture");
        press(&mut harness, Modifiers::NONE, Key::F2);
        type_name(&mut harness, "P_New");
        let ticked = harness.get_by_label(&animations[0]);
        let on = ticked.accesskit_node().toggled();
        let on = on == Some(eframe::egui::accesskit::Toggled::True);
        if on != change {
            click(&mut harness, &animations[0]);
        }
        click(&mut harness, "Rename");
        assert_eq!(harness.state().error(), None);
        assert_eq!(selected(&harness).as_deref(), Some("P_New"));
        assert!(layout(&harness).pane("P_Picture").is_none());
        let new = session(&mut harness).animations_of("P_New");
        assert_eq!(new.contains(&animations[0]), change);
        session(&mut harness).undo();
        assert!(!session(&mut harness).is_changed());
    }
}

#[test]
fn only_own_animations_are_ticked() {
    let mut data = Session::open(&fixtures::visible_archive()).unwrap();
    let files = data.files();
    let animation = files.iter().find(|(_, k)| *k == FileKind::Animation);
    let bytes = data.bytes(&animation.unwrap().0).unwrap();
    let mut darc = data.darc().unwrap();
    darc.add("anim/layout_in.bclan", bytes.to_vec()).unwrap();
    darc.add("anim/layoutother_in.bclan", bytes.to_vec())
        .unwrap();
    data = Session::open(&darc.write().unwrap()).unwrap();
    let mut harness = open("visible.arc", data.write().unwrap());
    click(&mut harness, "P_Picture");
    press(&mut harness, Modifiers::NONE, Key::F2);
    for (path, on) in [
        ("anim/layout_in.bclan", true),
        ("anim/layoutother_in.bclan", false),
    ] {
        let toggled = harness.get_by_label(path).accesskit_node().toggled();
        let ticked = toggled == Some(eframe::egui::accesskit::Toggled::True);
        assert_eq!(ticked, on, "{path}");
    }
}

#[test]
fn a_bad_name_keeps_the_dialog_open() {
    let mut harness = pictures();
    right_click(&mut harness, "P_Picture_00");
    click_item(&mut harness, "Rename…");
    type_name(&mut harness, "P_Picture_01");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.get_by_label_contains("already exists");
    assert!(!session(&mut harness).is_changed());
    // Keys of the editor do nothing while the dialog is open.
    press(&mut harness, Modifiers::COMMAND, Key::D);
    assert!(!session(&mut harness).is_changed());
    type_name(&mut harness, "P_Free");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(layout(&harness).pane("P_Free").is_some());
    assert!(harness.query_by_label("New name").is_none());

    // The buttons can be reached with the keyboard.
    press(&mut harness, Modifiers::NONE, Key::F2);
    harness.get_by_label("New name");
    press(&mut harness, Modifiers::NONE, Key::Tab);
    press(&mut harness, Modifiers::NONE, Key::Tab);
    assert!(harness.get_by_label("Cancel").is_focused());
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert!(harness.query_by_label("New name").is_none());
    assert_eq!(session(&mut harness).undo_label(), Some("Rename pane"));
}

#[test]
fn drag_to_reorder_and_reparent() {
    let mut harness = pictures();
    let all = |h: &Harness<'_, Editor>| {
        let null = layout(h).pane("N_Null_00").is_some();
        assert!(null);
        (children(h, "RootPane"), children(h, "N_Null_00"))
    };
    let names = |v: &[&str]| -> Vec<String> { v.iter().map(|s| s.to_string()).collect() };

    // Above the first row.
    drag_row(&mut harness, "P_Picture_01", "N_Null_00", 0.05);
    let root = names(&["P_Picture_01", "N_Null_00"]);
    assert_eq!(all(&harness), (root, names(&["P_Picture_00"])));
    // Below the row after it, so that it has to skip its own old place.
    drag_row(&mut harness, "P_Picture_01", "N_Null_00", 0.95);
    let root = names(&["N_Null_00", "P_Picture_01"]);
    assert_eq!(all(&harness), (root, names(&["P_Picture_00"])));
    // Into a pane.
    drag_row(&mut harness, "P_Picture_01", "N_Null_00", 0.5);
    let inner = names(&["P_Picture_00", "P_Picture_01"]);
    assert_eq!(all(&harness), (names(&["N_Null_00"]), inner));
    // Out again, into the root.
    drag_row(&mut harness, "P_Picture_00", "RootPane", 0.9);
    let root = names(&["N_Null_00", "P_Picture_00"]);
    assert_eq!(all(&harness), (root, names(&["P_Picture_01"])));
    assert_eq!(selected(&harness).as_deref(), Some("P_Picture_00"));
    assert_eq!(harness.state().error(), None);
}

#[test]
fn a_pane_cannot_go_into_itself() {
    let mut harness = pictures();
    drag_row(&mut harness, "N_Null_00", "P_Picture_00", 0.5);
    drag_row(&mut harness, "N_Null_00", "N_Null_00", 0.9);
    drag_row(&mut harness, "RootPane", "P_Picture_00", 0.5);
    assert!(!session(&mut harness).is_changed());
    assert_eq!(harness.state().error(), None);
}

#[test]
fn group_members() {
    for (name, data, path) in [
        ("visible.arc", fixtures::visible_archive(), LAYOUT),
        ("archive.szs", fixture("archive.szs"), CAFE),
    ] {
        let mut harness = open(name, data);
        click(&mut harness, path);
        let members = |h: &Harness<'_, Editor>, group: &str| -> Vec<String> {
            let layout = layout(h);
            let ctr = layout.root_group().and_then(|g| {
                let found = g.children.iter().find(|g| g.group.name == group)?;
                Some(found.group.panes.iter().map(|p| p.to_string()).collect())
            });
            ctr.unwrap_or_else(|| {
                let root = layout.cafe_root_group().unwrap();
                let found = root.children.iter().find(|g| g.name == group).unwrap();
                found.panes.iter().map(|p| p.to_string()).collect()
            })
        };
        let group = layout(&harness).group_names();
        let group = group.iter().find(|g| *g != "RootGroup").unwrap().clone();
        let before = members(&harness, &group);
        let all = layout(&harness);
        let mut others = all.panes().map(|n| n.pane.name.to_string()).skip(1);
        let other = others.find(|n| !before.contains(n)).unwrap();

        // Add from the group, remove, and add from the menu of the row.
        let row = harness.get_all_by_label(&other).next().unwrap();
        row.click();
        run(&mut harness);
        click(&mut harness, &format!("{group} ({})", before.len()));
        click(&mut harness, &format!("Add {other}"));
        assert_eq!(harness.state().error(), None);
        assert_eq!(members(&harness, &group).last(), Some(&other));
        click(&mut harness, &format!("Remove {other} from {group}"));
        assert_eq!(members(&harness, &group), before);
        right_click(&mut harness, &other);
        harness.get_by_label_contains("Add to group").click();
        run(&mut harness);
        click(&mut harness, &group);
        assert_eq!(members(&harness, &group).last(), Some(&other));
        for _ in 0..3 {
            assert!(session(&mut harness).undo().is_some());
        }
        assert!(!session(&mut harness).is_changed());
    }
}

#[test]
fn a_right_click_selects_the_row() {
    let mut harness = pictures();
    click_at(&mut harness, PointerButton::Primary, 260.0, 120.0);
    right_click(&mut harness, "P_Picture_00");
    assert_eq!(selected(&harness).as_deref(), Some("P_Picture_00"));
}
