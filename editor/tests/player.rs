//! Animations that are shown on the layout.

mod common;

use common::*;
use eframe::egui::{Key, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_editor::{Editor, Player};
use lytkit_format::{Animation, Vec2};
use lytkit_render::{Scene, Target};
use lytkit_runtime::{Binding, DarcAccessor, Resources};
use lytkit_session::{Screen, Session};
use lytkit_testkit::fixtures;

const ANIMATION: &str = "anim/animation.bclan";
/// Ten frames that repeat, for a layout that is named `layout`.
const SHORT: &str = "anim/layout_short.bclan";

/// The 3DS fixture with a second animation, and an animation of another layout.
fn archive() -> Vec<u8> {
    let session = Session::open(&fixtures::visible_archive()).unwrap();
    let mut files = session.darc().unwrap();
    let mut short = Animation::read(&session.bytes(ANIMATION).unwrap()).unwrap();
    let info = short.info_mut().unwrap();
    (info.frame_size, info.looped) = (10, 1);
    files.add(SHORT, short.write().unwrap()).unwrap();
    let layout = session.bytes(LAYOUT).unwrap().to_vec();
    files.add("blyt/other.bclyt", layout).unwrap();
    files.write().unwrap()
}

fn shown(animations: &[&str]) -> Harness<'static, Editor> {
    let mut harness = open("visible.arc", archive());
    harness.get_by_label_contains("Animations (").click();
    run(&mut harness);
    for animation in animations {
        click(&mut harness, animation);
    }
    harness
}

fn player<'a>(harness: &'a Harness<'_, Editor>) -> &'a Player {
    &harness.state().document().unwrap().player
}

fn pixels(harness: &Harness<'_, Editor>) -> Vec<u8> {
    harness.state().frame().unwrap().pixels.clone()
}

fn scrub(harness: &mut Harness<'_, Editor>, frame: f64) {
    field(harness, "Frame").set_value_accesskit(frame);
    run(harness);
    assert_eq!(player(harness).frame(), frame as f32);
}

/// Draws animations at a frame from archive bytes, without the editor and the session.
fn direct(data: &[u8], animations: &[(&str, Binding, f32)]) -> Vec<u8> {
    let resources = Resources::new(DarcAccessor::read(data).unwrap());
    let mut layout = lytkit_runtime::Layout::create(&resources, LAYOUT).unwrap();
    for (path, binding, frame) in animations {
        let id = layout.create_animation(&resources, path, binding).unwrap();
        let animation = layout.animation_mut(id).unwrap();
        animation.stop();
        animation.set_frame(*frame);
    }
    layout.update(0.0);
    let mut scene = Scene::new();
    scene.push(layout, &resources, Vec2::default());
    let (width, height) = Screen::Top.size();
    let mut target = Target::new(width, height);
    scene.render(&mut target);
    target.into_pixels()
}

#[test]
fn a_scrubbed_frame_equals_a_direct_render() {
    let data = archive();
    let mut harness = shown(&[ANIMATION]);
    let mut seen = Vec::new();
    for frame in [0.0, 7.0, 21.0, 25.0] {
        scrub(&mut harness, frame);
        let expected = direct(&data, &[(ANIMATION, Binding::default(), frame as f32)]);
        assert!(pixels(&harness) == expected, "frame {frame}");
        assert!(!seen.contains(&expected));
        seen.push(expected);
    }
    assert_eq!(harness.state().error(), None);
}

#[test]
fn a_binding_is_chosen_from_the_groups() {
    let data = archive();
    let mut harness = shown(&[ANIMATION]);
    scrub(&mut harness, 12.0);
    let list = format!("Panes moved by {ANIMATION}");
    for (text, binding) in [
        ("Whole layout", Binding::whole_layout()),
        ("G_Window", Binding::group("G_Window")),
        (
            "G_Show and panes below",
            Binding::group_with_descendants("G_Show"),
        ),
        ("As in the file (G_Show)", Binding::default()),
    ] {
        field(&harness, &list).click();
        run(&mut harness);
        let options = harness.get_all_by_label(text);
        options.last().unwrap().click();
        run(&mut harness);
        let expected = direct(&data, &[(ANIMATION, binding, 12.0)]);
        assert!(pixels(&harness) == expected, "{text}");
    }
}

#[test]
fn a_short_animation_repeats_beside_a_longer_one() {
    let data = archive();
    let mut harness = shown(&[ANIMATION, SHORT]);
    scrub(&mut harness, 24.0);
    let poses = [
        (ANIMATION, Binding::default(), 24.0),
        (SHORT, Binding::default(), 4.0),
    ];
    assert!(pixels(&harness) == direct(&data, &poses));
    // Without the long one, the frame has to fit the short one.
    click(&mut harness, &format!("Stop showing {ANIMATION}"));
    assert_eq!(player(&harness).frame(), 9.0);
    let poses = [(SHORT, Binding::default(), 9.0)];
    assert!(pixels(&harness) == direct(&data, &poses));
}

#[test]
fn saving_never_stores_the_pose() {
    let mut harness = shown(&[ANIMATION]);
    scrub(&mut harness, 20.0);
    let document = harness.state_mut().document_mut().unwrap();
    assert!(!document.session.is_changed());
    assert_eq!(document.write().unwrap(), archive());

    // An edit changes its own field, and the fields that the animation moves keep their place.
    click(&mut harness, "P_Picture");
    let before = harness.state().document().unwrap().selected().unwrap();
    field(&harness, "Position Y").set_value_accesskit(33.0);
    run(&mut harness);
    let document = harness.state().document().unwrap();
    let saved = Session::open(&document.write().unwrap()).unwrap();
    let layout = saved.layout(LAYOUT).unwrap();
    let mut expected = before;
    expected.translate.y = 33.0;
    assert_eq!(layout.pane("P_Picture").unwrap().pane, expected);
}

#[test]
fn panes_stay_in_place_while_an_animation_is_shown() {
    let mut harness = shown(&[ANIMATION]);
    let drag = |harness: &mut Harness<'_, Editor>| {
        click(harness, "W_Window");
        let frame = harness.state().frame().unwrap();
        let index = frame.panes.iter().position(|p| p.name() == "W_Window");
        let corners = frame.corners(index.unwrap()).unwrap();
        let [x, y] = [0, 1].map(|i| corners.iter().map(|c| c[i]).sum::<f32>() / 4.0);
        let from = position(harness, x, y);
        harness.hover_at(from);
        run(harness);
        harness.drag_at(from);
        run(harness);
        for step in [10.0, 20.0] {
            harness.hover_at(from + eframe::egui::vec2(step, 0.0));
            run(harness);
        }
        harness.drop_at(from + eframe::egui::vec2(20.0, 0.0));
        run(harness);
        harness.key_press_modifiers(Modifiers::NONE, Key::ArrowRight);
        run(harness);
    };
    drag(&mut harness);
    assert!(!harness.state().document().unwrap().session.is_changed());
    // A click still selects.
    let frame = harness.state().frame().unwrap();
    let text = frame.panes.iter().position(|p| p.name() == "T_Text");
    let [x, y] = frame.corners(text.unwrap()).unwrap()[0];
    click_at(&mut harness, PointerButton::Primary, x + 3.0, y + 3.0);
    let pane = harness.state().document().unwrap().pane.clone();
    assert_eq!(pane.as_deref(), Some("T_Text"));

    click(&mut harness, &format!("Stop showing {ANIMATION}"));
    assert!(!player(&harness).is_active());
    drag(&mut harness);
    assert!(harness.state().document().unwrap().session.is_changed());
}

/// Runs a part of a second, in steps of one frame.
fn wait(harness: &mut Harness<'_, Editor>, frames: usize) {
    for _ in 0..frames {
        harness.step();
    }
}

#[test]
fn play_to_the_end_and_again() {
    let mut harness = shown(&[ANIMATION]);
    harness.get_by_label("Play").click();
    wait(&mut harness, 12);
    assert!(player(&harness).is_playing());
    let frame = player(&harness).frame();
    assert!((5.0..=14.0).contains(&frame), "frame {frame}");
    // The file does not repeat, so it stops at its last frame.
    wait(&mut harness, 40);
    run(&mut harness);
    assert!(!player(&harness).is_playing());
    assert_eq!(player(&harness).frame(), 30.0);
    let data = archive();
    let end = direct(&data, &[(ANIMATION, Binding::default(), 30.0)]);
    assert!(pixels(&harness) == end);

    // Playing again starts at the first frame, and can be paused.
    harness.get_by_label("Play").click();
    wait(&mut harness, 6);
    assert!(player(&harness).is_playing());
    assert!(player(&harness).frame() < 20.0);
    harness.get_by_label("Pause").click();
    wait(&mut harness, 3);
    run(&mut harness);
    let frame = player(&harness).frame();
    wait(&mut harness, 5);
    assert_eq!(player(&harness).frame(), frame);
}

#[test]
fn a_repeating_animation_goes_on() {
    let mut harness = shown(&[SHORT]);
    harness.get_by_label("Play").click();
    let mut last = 0.0;
    let mut starts = 0;
    for _ in 0..45 {
        harness.step();
        let frame = player(&harness).frame();
        assert!(frame < 10.0);
        starts += usize::from(frame < last);
        last = frame;
    }
    assert!((3..=5).contains(&starts), "{starts} starts");
    assert!(player(&harness).is_playing());
    // A drag of the slider pauses.
    field(&harness, "Frame").set_value_accesskit(4.0);
    wait(&mut harness, 3);
    run(&mut harness);
    assert_eq!(player(&harness).frame(), 4.0);
    assert!(!player(&harness).is_playing());
}

#[test]
fn animations_from_the_menu_belong_to_one_layout() {
    let mut harness = open("visible.arc", archive());
    let still = pixels(&harness);
    click(&mut harness, "Animations");
    harness.get_by_label("Other animations");
    click(&mut harness, "layout_short.bclan");
    assert!(player(&harness).shows(SHORT));
    assert!(pixels(&harness) != still);
    harness.key_press(Key::Escape);
    run(&mut harness);
    click(&mut harness, "blyt/other.bclyt");
    assert!(!player(&harness).is_active());
    assert!(pixels(&harness) == still);
    // A click on a file that is shown stops it.
    harness.get_by_label_contains("Animations (").click();
    run(&mut harness);
    click(&mut harness, SHORT);
    assert!(player(&harness).is_active());
    harness.get_all_by_label(SHORT).next().unwrap().click();
    run(&mut harness);
    assert!(!player(&harness).is_active());
    assert!(pixels(&harness) == still);
}
