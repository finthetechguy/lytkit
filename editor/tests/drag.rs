//! Panes that are moved and resized on the picture.

mod common;

use common::*;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use lytkit_editor::Editor;
use lytkit_format::layout::Pane;
use lytkit_format::{Vec2, Vec3};
use lytkit_session::Session;

const PICTURE: &str = "P_Picture_00";

fn session<'a>(harness: &'a mut Harness<'_, Editor>) -> &'a mut Session {
    &mut harness.state_mut().document_mut().unwrap().session
}

fn pane(harness: &Harness<'_, Editor>, name: &str) -> Pane {
    let document = harness.state().document().unwrap();
    let layout = document.current().unwrap().unwrap();
    layout.pane(name).unwrap().pane.clone()
}

fn change(harness: &mut Harness<'_, Editor>, name: &str, change: impl FnOnce(&mut Pane)) {
    session(harness)
        .edit(LAYOUT, "Change", |layout| {
            change(&mut layout.pane_mut(name).unwrap().pane);
            Ok(())
        })
        .unwrap();
    run(harness);
}

fn button(harness: &mut Harness<'_, Editor>, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    harness.event_modifiers(
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        },
        modifiers,
    );
    run(harness);
}

/// Drags from one pixel of the picture to another in small steps, and lets go unless `hold`.
fn drag(
    harness: &mut Harness<'_, Editor>,
    from: [f32; 2],
    to: [f32; 2],
    modifiers: Modifiers,
    hold: bool,
) {
    let at = |h: &Harness<'_, Editor>, t: f32| {
        let part = |i: usize| from[i] + (to[i] - from[i]) * t;
        position(h, part(0), part(1))
    };
    let start = at(harness, 0.0);
    harness.hover_at(start);
    run(harness);
    button(harness, start, true, modifiers);
    for i in 1..=8 {
        let pos = at(harness, i as f32 / 8.0);
        harness.event_modifiers(Event::PointerMoved(pos), modifiers);
        run(harness);
    }
    if !hold {
        let end = at(harness, 1.0);
        button(harness, end, false, modifiers);
    }
}

fn steps(harness: &mut Harness<'_, Editor>) -> usize {
    let mut count = 0;
    while session(harness).undo().is_some() {
        count += 1;
    }
    count
}

fn corners(harness: &Harness<'_, Editor>, name: &str) -> [[f32; 2]; 4] {
    let frame = harness.state().frame().unwrap();
    let index = frame.panes.iter().position(|p| p.name() == name).unwrap();
    frame.corners(index).unwrap()
}

#[test]
fn a_drag_selects_and_moves_in_one_step() {
    let mut harness = pictures();
    // The first picture is around the centre at (200, 120).
    drag(
        &mut harness,
        [180.0, 120.0],
        [150.0, 140.0],
        Modifiers::NONE,
        false,
    );
    let document = harness.state().document().unwrap();
    assert_eq!(document.pane.as_deref(), Some(PICTURE));
    let moved = pane(&harness, PICTURE).translate;
    assert_eq!(moved, Vec3::new(-30.0, -20.0, 0.0));
    assert_eq!(session(&mut harness).undo_label(), Some("Position"));
    assert_eq!(steps(&mut harness), 1);
    assert_eq!(pane(&harness, PICTURE).translate, Vec3::default());
}

#[test]
fn the_selected_pane_moves_even_below_another() {
    let mut harness = pictures();
    click(&mut harness, PICTURE);
    let other = pane(&harness, "P_Picture_01").translate;
    drag(
        &mut harness,
        [215.0, 120.0],
        [225.0, 120.0],
        Modifiers::NONE,
        false,
    );
    assert_eq!(pane(&harness, PICTURE).translate.x, 10.0);
    assert_eq!(pane(&harness, "P_Picture_01").translate, other);
}

#[test]
fn a_drag_follows_the_pointer_in_a_turned_parent() {
    let mut harness = pictures();
    change(&mut harness, "N_Null_00", |p| {
        p.rotate.z = 40.0;
        p.scale = Vec2::new(-2.0, 0.5);
    });
    let before = corners(&harness, PICTURE);
    click(&mut harness, PICTURE);
    // Alt keeps the parts of a unit.
    drag(
        &mut harness,
        [200.0, 120.0],
        [230.0, 95.0],
        Modifiers::ALT,
        false,
    );
    for (a, b) in corners(&harness, PICTURE).into_iter().zip(before) {
        assert!((a[0] - b[0] - 30.0).abs() < 0.1, "{a:?} {b:?}");
        assert!((a[1] - b[1] + 25.0).abs() < 0.1, "{a:?} {b:?}");
    }
    assert_eq!(steps(&mut harness), 2);
}

#[test]
fn shift_moves_along_one_axis() {
    let mut harness = pictures();
    drag(
        &mut harness,
        [180.0, 120.0],
        [210.0, 128.0],
        Modifiers::SHIFT,
        false,
    );
    assert_eq!(pane(&harness, PICTURE).translate, Vec3::new(30.0, 0.0, 0.0));
    drag(
        &mut harness,
        [210.0, 120.0],
        [214.0, 90.0],
        Modifiers::SHIFT,
        false,
    );
    assert_eq!(
        pane(&harness, PICTURE).translate,
        Vec3::new(30.0, 30.0, 0.0)
    );
}

#[test]
fn handles_resize_and_keep_the_other_side() {
    let mut harness = pictures();
    click(&mut harness, PICTURE);
    let before = corners(&harness, PICTURE);
    // The pane is 64 units wide, from 168 to 232 and from 88 to 152.
    drag(
        &mut harness,
        [232.0, 152.0],
        [242.0, 172.0],
        Modifiers::NONE,
        false,
    );
    assert_eq!(pane(&harness, PICTURE).size, Vec2::new(74.0, 84.0));
    assert_eq!(session(&mut harness).undo_label(), Some("Size"));
    let after = corners(&harness, PICTURE);
    assert_eq!(after[0], before[0]);
    assert_eq!(after[2], [242.0, 172.0]);

    // The middle of the left edge changes only the width.
    drag(
        &mut harness,
        [168.0, 130.0],
        [188.0, 100.0],
        Modifiers::NONE,
        false,
    );
    assert_eq!(pane(&harness, PICTURE).size, Vec2::new(54.0, 84.0));
    assert_eq!(corners(&harness, PICTURE)[2], [242.0, 172.0]);

    // A size cannot become negative.
    drag(
        &mut harness,
        [188.0, 130.0],
        [300.0, 130.0],
        Modifiers::NONE,
        false,
    );
    assert_eq!(pane(&harness, PICTURE).size, Vec2::new(0.0, 84.0));
    assert_eq!(steps(&mut harness), 3);
}

#[test]
fn escape_takes_a_drag_back() {
    let mut harness = pictures();
    let before = pane(&harness, PICTURE);
    drag(
        &mut harness,
        [180.0, 120.0],
        [150.0, 140.0],
        Modifiers::NONE,
        true,
    );
    assert!(pane(&harness, PICTURE) != before);
    harness.key_press(Key::Escape);
    run(&mut harness);
    // The pointer still moves with the button down.
    let pos = position(&harness, 100.0, 100.0);
    harness.event(Event::PointerMoved(pos));
    run(&mut harness);
    button(&mut harness, pos, false, Modifiers::NONE);
    assert!(pane(&harness, PICTURE) == before);
    assert!(!session(&mut harness).is_changed());
    assert_eq!(session(&mut harness).redo_label(), None);
}

#[test]
fn undo_during_a_drag_ends_it() {
    let mut harness = pictures();
    let before = pane(&harness, PICTURE);
    drag(
        &mut harness,
        [180.0, 120.0],
        [150.0, 140.0],
        Modifiers::NONE,
        true,
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    run(&mut harness);
    let pos = position(&harness, 100.0, 100.0);
    harness.event(Event::PointerMoved(pos));
    run(&mut harness);
    button(&mut harness, pos, false, Modifiers::NONE);
    assert!(pane(&harness, PICTURE) == before);
}

#[test]
fn arrow_keys_nudge_in_one_step() {
    let mut harness = pictures();
    click_at(&mut harness, PointerButton::Primary, 180.0, 120.0);
    for _ in 0..3 {
        harness.key_down(Key::ArrowRight);
        run(&mut harness);
    }
    harness.key_up(Key::ArrowRight);
    run(&mut harness);
    assert_eq!(pane(&harness, PICTURE).translate, Vec3::new(3.0, 0.0, 0.0));
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    run(&mut harness);
    run(&mut harness);
    assert_eq!(
        pane(&harness, PICTURE).translate,
        Vec3::new(3.0, -10.0, 0.0)
    );
    assert_eq!(steps(&mut harness), 2);
}

#[test]
fn arrow_keys_in_a_field_do_not_move_the_pane() {
    let mut harness = pictures();
    click(&mut harness, PICTURE);
    click(&mut harness, "Width");
    harness.key_press(Key::ArrowLeft);
    run(&mut harness);
    assert!(!session(&mut harness).is_changed());
}

#[test]
fn the_root_pane_is_not_dragged() {
    let mut harness = pictures();
    click(&mut harness, "RootPane");
    drag(
        &mut harness,
        [20.0, 20.0],
        [60.0, 60.0],
        Modifiers::NONE,
        false,
    );
    harness.key_press(Key::ArrowLeft);
    run(&mut harness);
    assert!(!session(&mut harness).is_changed());
}

#[test]
fn space_and_drag_moves_the_picture_only() {
    let mut harness = pictures();
    let before = position(&harness, 0.0, 0.0);
    harness.key_down(Key::Space);
    run(&mut harness);
    let start = position(&harness, 180.0, 120.0);
    harness.hover_at(start);
    run(&mut harness);
    button(&mut harness, start, true, Modifiers::NONE);
    let end = start + eframe::egui::vec2(40.0, 10.0);
    harness.event(Event::PointerMoved(end));
    run(&mut harness);
    button(&mut harness, end, false, Modifiers::NONE);
    let moved = position(&harness, 0.0, 0.0) - before;
    assert!((moved.x - 40.0).abs() < 0.1 && (moved.y - 10.0).abs() < 0.1);
    assert!(!session(&mut harness).is_changed());
}

#[test]
fn a_slow_picture_waits_for_the_end_of_the_drag() {
    let mut harness = pictures();
    harness
        .state_mut()
        .set_slow_drawing(Some(std::time::Duration::ZERO));
    click(&mut harness, "P_Picture_01");
    let before = harness.state().frame().unwrap().clone();
    let index = before.panes.iter().position(|p| p.name() == "P_Picture_01");
    let index = index.unwrap();
    let corners = before.corners(index).unwrap();
    let middle = |c: [[f32; 2]; 4]| [0, 1].map(|i| c.iter().map(|p| p[i]).sum::<f32>() / 4.0);
    let [x, y] = middle(corners);
    let from = position(&harness, x, y);
    let scale = position(&harness, 1.0, 0.0).x - position(&harness, 0.0, 0.0).x;
    let to = from + eframe::egui::vec2(20.0 * scale, 0.0);
    harness.hover_at(from);
    run(&mut harness);
    harness.drag_at(from);
    run(&mut harness);
    harness.hover_at(from + (to - from) * 0.5);
    run(&mut harness);
    harness.hover_at(to);
    run(&mut harness);
    // The outline is at its new place, and the picture is the old one.
    let frame = harness.state().frame().unwrap();
    let moved = middle(frame.corners(index).unwrap());
    assert!((moved[0] - x - 20.0).abs() < 1.1, "{moved:?}");
    assert!(frame.pixels == before.pixels);
    harness.drop_at(to);
    run(&mut harness);
    let frame = harness.state().frame().unwrap();
    assert_eq!(middle(frame.corners(index).unwrap()), moved);
    assert!(frame.pixels != before.pixels);
}
