//! Fields of the properties panel, changed one at a time.

mod common;

use common::*;
use eframe::egui::accesskit::Role;
use eframe::egui::{self, Key, Modifiers, PointerButton};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, Node};
use lytkit_editor::Editor;
use lytkit_format::layout::{Pane, TextBox};
use lytkit_format::{Rgba, Vec2, Vec3};
use lytkit_session::Session;
use lytkit_testkit::fixtures;

const CAFE: &str = "blyt/layout_5.bflyt";

/// The 3DS fixture with a pane selected.
fn ctr(pane: &str) -> Harness<'static, Editor> {
    let mut harness = open("visible.arc", fixtures::visible_archive());
    click(&mut harness, pane);
    harness
}

fn cafe(pane: &str) -> Harness<'static, Editor> {
    let mut harness = open("archive.szs", fixture("archive.szs"));
    click(&mut harness, CAFE);
    click(&mut harness, pane);
    harness
}

fn pane(harness: &Harness<'_, Editor>) -> Pane {
    let document = harness.state().document().unwrap();
    let layout = document.current().unwrap().unwrap();
    let name = document.pane.as_ref().unwrap();
    layout.pane(name).unwrap().pane.clone()
}

fn text(harness: &Harness<'_, Editor>) -> TextBox {
    pane(harness).as_text().unwrap().clone()
}

fn session<'a>(harness: &'a Harness<'_, Editor>) -> &'a Session {
    &harness.state().document().unwrap().session
}

/// The field with a name, and not the text beside it.
fn field<'a>(harness: &'a Harness<'_, Editor>, label: &'a str) -> Node<'a> {
    let fields = harness.get_all_by_label(label);
    let mut fields = fields.filter(|n| n.accesskit_node().role() != Role::Label);
    let field = fields.next().unwrap_or_else(|| panic!("no field {label}"));
    assert!(fields.next().is_none(), "several fields {label}");
    field
}

fn set_number(harness: &mut Harness<'_, Editor>, label: &str, value: f64) {
    field(harness, label).set_value_accesskit(value);
    run(harness);
}

/// Replaces the text of a field one key at a time, as if typed.
fn type_in(harness: &mut Harness<'_, Editor>, label: &str, text: &str) {
    field(harness, label).click();
    run(harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    run(harness);
    for letter in text.chars() {
        harness.event(egui::Event::Text(letter.to_string()));
        run(harness);
    }
}

fn leave_field(harness: &mut Harness<'_, Editor>) {
    harness.key_press(Key::Escape);
    run(harness);
    run(harness);
}

/// Checks that one change makes one undo step that restores everything.
fn changes(
    mut harness: Harness<'static, Editor>,
    label: &str,
    change: impl FnOnce(&mut Harness<'static, Editor>),
    check: impl Fn(&Pane) -> bool,
) {
    let before = pane(&harness);
    assert!(!check(&before), "{label} is set before the change");
    change(&mut harness);
    leave_field(&mut harness);
    assert!(check(&pane(&harness)), "{label} did not change");
    assert_eq!(harness.state().error(), None);
    assert_eq!(session(&harness).undo_label(), Some(label));
    let document = harness.state_mut().document_mut().unwrap();
    assert!(document.session.undo().is_some());
    assert!(!document.session.is_changed());
    assert!(pane(&harness) == before);
}

fn number(pane: &str, field: &str, label: &str, value: f32, get: impl Fn(&Pane) -> f32) {
    changes(
        ctr(pane),
        label,
        |h| set_number(h, field, value.into()),
        |p| get(p) == value,
    );
}

#[test]
fn numbers_of_all_panes() {
    let pane = "P_Picture";
    number(pane, "Position X", "Position", 12.5, |p| p.translate.x);
    number(pane, "Position Y", "Position", -7.0, |p| p.translate.y);
    number(pane, "Position Z", "Position", 3.0, |p| p.translate.z);
    number(pane, "Rotation X", "Rotation", 15.0, |p| p.rotate.x);
    number(pane, "Rotation Y", "Rotation", 25.0, |p| p.rotate.y);
    number(pane, "Rotation Z", "Rotation", 45.0, |p| p.rotate.z);
    number(pane, "Scale X", "Scale", 2.25, |p| p.scale.x);
    number(pane, "Scale Y", "Scale", 0.5, |p| p.scale.y);
    number(pane, "Width", "Size", 77.0, |p| p.size.x);
    number(pane, "Height", "Size", 33.0, |p| p.size.y);
    number(pane, "Alpha", "Alpha", 99.0, |p| p.alpha.into());
}

#[test]
fn numbers_of_a_text() {
    let get = |p: &Pane| p.as_text().unwrap().clone();
    let pane = "T_Text";
    number(pane, "Text width", "Text size", 21.0, |p| {
        get(p).font_size.x
    });
    number(pane, "Text height", "Text size", 22.0, |p| {
        get(p).font_size.y
    });
    number(pane, "Letter spacing", "Spacing", 1.5, |p| {
        get(p).char_space
    });
    number(pane, "Line spacing", "Spacing", 2.5, |p| get(p).line_space);
}

#[test]
fn flags() {
    let start = pane(&ctr("P_Picture"));
    let press = |label: &'static str| move |h: &mut Harness<'static, Editor>| click(h, label);
    changes(ctr("P_Picture"), "Visible", press("Visible"), |p| {
        p.visible() != start.visible()
    });
    let label = "Applies to children";
    changes(ctr("P_Picture"), "Alpha of children", press(label), |p| {
        p.influences_alpha() != start.influences_alpha()
    });
}

#[test]
fn origins_and_text_points() {
    let press = |label: &'static str| move |h: &mut Harness<'static, Editor>| click(h, label);
    changes(
        ctr("P_Picture"),
        "Origin",
        press("Origin bottom left"),
        |p| p.origin == 6,
    );
    changes(
        ctr("T_Text"),
        "Text position",
        press("Text at top right"),
        |p| p.as_text().unwrap().position == 2,
    );
    // Two bits for each axis on Wii U, and the anchor in the upper half.
    let start = pane(&cafe("P_Picture")).origin;
    changes(
        cafe("P_Picture"),
        "Origin",
        press("Origin bottom left"),
        |p| p.origin == start & 0xf0 | 0b1001,
    );
    changes(
        cafe("P_Picture"),
        "Anchor",
        press("Anchor top right"),
        |p| p.origin == start & 0xf | 0b0110 << 4,
    );
    changes(
        cafe("T_Text"),
        "Text position",
        press("Text at bottom right"),
        |p| p.as_text().unwrap().position == 0b1010,
    );
    assert!(
        ctr("P_Picture")
            .query_by_label("Anchor top right")
            .is_none()
    );
}

#[test]
fn corner_colors() {
    let labels = ["Top left", "Top right", "Bottom left", "Bottom right"];
    for (corner, label) in labels.into_iter().enumerate() {
        for name in ["P_Picture", "W_Window"] {
            let label = format!("{label} color");
            changes(
                ctr(name),
                "Colors",
                |h| type_in(h, &label, "0A141EC8"),
                |p| {
                    let colors = match p.as_picture() {
                        Some(picture) => picture.vertex_colors,
                        None => p.as_window().unwrap().content.vertex_colors,
                    };
                    colors[corner] == Rgba::new(10, 20, 30, 200)
                },
            );
        }
    }
}

#[test]
fn text_colors() {
    let color = Rgba::new(255, 128, 0, 255);
    changes(
        ctr("T_Text"),
        "Top color",
        |h| type_in(h, "Top color", "FF8000"),
        |p| p.as_text().unwrap().top_color == color,
    );
    changes(
        ctr("T_Text"),
        "Bottom color",
        |h| type_in(h, "Bottom color", "#FF8000"),
        |p| p.as_text().unwrap().bottom_color == color,
    );
}

#[test]
fn a_half_typed_color_changes_nothing() {
    let mut harness = ctr("P_Picture");
    type_in(&mut harness, "Top left color", "12345");
    assert!(!session(&harness).is_changed());
    leave_field(&mut harness);
    let color = pane(&harness).as_picture().unwrap().vertex_colors[0];
    let field = field(&harness, "Top left color");
    assert!(field.rect().width() > 70.0);
    let shown = field.value().unwrap();
    let Rgba { r, g, b, a } = color;
    assert_eq!(shown, format!("{r:02X}{g:02X}{b:02X}{a:02X}"));
}

#[test]
fn a_color_can_be_picked() {
    let mut harness = ctr("P_Picture");
    let policy = egui::MissingGlyphPolicy::Tofu;
    harness.ctx.set_missing_glyph_policy(policy);
    let before = pane(&harness);
    click(&mut harness, "Top left color picker");
    // The picker opens below its button and to the left, with the color square inside.
    let button = field(&harness, "Top left color picker").rect();
    let at = button.right_bottom() + egui::vec2(-100.0, 100.0);
    press_at(&mut harness, at, PointerButton::Primary);
    let after = pane(&harness);
    let colors = |p: &Pane| p.as_picture().unwrap().vertex_colors;
    assert_ne!(colors(&after)[0], colors(&before)[0]);
    assert_eq!(colors(&after)[1..], colors(&before)[1..]);
}

#[test]
fn text_content_is_one_step() {
    let mut harness = ctr("T_Text");
    let policy = egui::MissingGlyphPolicy::Tofu;
    harness.ctx.set_missing_glyph_policy(policy);
    let before = session(&harness).state();
    type_in(&mut harness, "Text content", "Größe 大");
    assert_eq!(text(&harness).text_string(), "Größe 大");
    leave_field(&mut harness);
    assert_eq!(session(&harness).undo_label(), Some("Text"));
    let document = harness.state_mut().document_mut().unwrap();
    assert!(document.session.undo().is_some());
    assert_eq!(document.session.state(), before);
}

#[test]
fn font_and_line_alignment() {
    let mut data = Session::open(&fixtures::visible_archive()).unwrap();
    data.edit("blyt/layout.bclyt", "Font", |l| {
        Ok(l.add_font("other.bcfnt")?)
    })
    .unwrap();
    let mut harness = open("fonts.arc", data.write().unwrap());
    click(&mut harness, "T_Text");
    field(&harness, "Font").click();
    run(&mut harness);
    click(&mut harness, "other.bcfnt");
    assert_eq!(text(&harness).font, 1);
    assert_eq!(session(&harness).undo_label(), Some("Font"));

    field(&harness, "Line alignment").click();
    run(&mut harness);
    click(&mut harness, "Right");
    assert_eq!(text(&harness).alignment, 3);
    assert_eq!(session(&harness).undo_label(), Some("Line alignment"));
}

#[test]
fn a_drag_is_one_step_and_shows_at_once() {
    let mut harness = ctr("P_Picture");
    let before = pane(&harness).translate;
    let start = field(&harness, "Position X").rect().center();
    let old = harness.state().frame().unwrap().pixels.clone();
    harness.hover_at(start);
    harness.run();
    harness.drag_at(start);
    harness.run();
    for i in 1..=5 {
        harness.hover_at(start + egui::vec2(10.0 * i as f32, 0.0));
        run(&mut harness);
    }
    assert!(harness.state().frame().unwrap().pixels != old);
    harness.drop_at(start + egui::vec2(50.0, 0.0));
    run(&mut harness);
    let moved = pane(&harness).translate;
    assert!(moved.x > before.x + 20.0, "{}", moved.x - before.x);

    // A second drag is a step of its own.
    set_number(&mut harness, "Position Y", 5.0);
    run(&mut harness);
    let session = &mut harness.state_mut().document_mut().unwrap().session;
    assert!(session.undo().is_some());
    run(&mut harness);
    assert_eq!(pane(&harness).translate, moved);
    let session = &mut harness.state_mut().document_mut().unwrap().session;
    assert!(session.undo().is_some() && session.undo().is_none());
    run(&mut harness);
    assert_eq!(pane(&harness).translate, before);
}

#[test]
fn hidden_data_in_a_text_is_mentioned() {
    let warning =
        "This text holds data that cannot be shown. A change of the text removes that data.";
    assert!(ctr("T_Text").query_by_label(warning).is_none());
    let mut data = Session::open(&fixtures::visible_archive()).unwrap();
    data.edit("blyt/layout.bclyt", "Tag", |layout| {
        let pane = &mut layout.pane_mut("T_Text").unwrap().pane;
        pane.as_text_mut().unwrap().text = vec![0x41, 0xe, 0, 3, 0x42, 0];
        Ok(())
    })
    .unwrap();
    let mut harness = open("tag.arc", data.write().unwrap());
    click(&mut harness, "T_Text");
    harness.get_by_label(warning);
    // Another field leaves the text as it is.
    set_number(&mut harness, "Letter spacing", 4.0);
    assert_eq!(text(&harness).text, [0x41, 0xe, 0, 3, 0x42, 0]);
}

#[test]
fn panes_with_the_same_name_are_not_changed() {
    let mut data = Session::open(&fixtures::visible_archive()).unwrap();
    data.edit("blyt/layout.bclyt", "Name", |layout| {
        let root = layout.root_pane_mut().unwrap();
        let mut node = root.find("P_Picture").unwrap().clone();
        node.children.clear();
        root.children.push(node);
        Ok(())
    })
    .unwrap();
    let mut harness = open("same.arc", data.write().unwrap());
    let first = harness.get_all_by_label("P_Picture").next().unwrap();
    first.click();
    run(&mut harness);
    set_number(&mut harness, "Position X", 5.0);
    assert!(harness.state().error().unwrap().contains("P_Picture"));
    assert!(!session(&harness).is_changed());
}

#[test]
fn values_that_are_not_numbers_are_ignored() {
    let mut harness = ctr("P_Picture");
    for value in [f64::NAN, f64::INFINITY] {
        set_number(&mut harness, "Position X", value);
    }
    let Vec3 { x, .. } = pane(&harness).translate;
    let Vec2 { x: scale, .. } = pane(&harness).scale;
    assert!(x.is_finite() && scale.is_finite());
    assert!(!session(&harness).is_changed());
}
