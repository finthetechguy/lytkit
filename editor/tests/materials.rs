//! Materials of panes, and texture files.

mod common;

use common::*;
use eframe::egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_convert::{bclim_to_png, decode_png, encode_png, pixel_format};
use lytkit_editor::Editor;
use lytkit_format::layout::{Filter, Material, PaneKind, Wrap};
use lytkit_format::{Rgba, TextureFormat};
use lytkit_session::{NewPane, Session};
use lytkit_testkit::fixtures;

const CAFE: &str = "blyt/layout_5.bflyt";

/// The archive and the layout to test on each console.
fn consoles() -> [(&'static str, Vec<u8>, &'static str); 2] {
    [
        ("visible.arc", fixtures::visible_archive(), LAYOUT),
        ("archive.szs", fixture("archive.szs"), CAFE),
    ]
}

fn session<'a>(harness: &'a mut Harness<'_, Editor>) -> &'a mut Session {
    &mut harness.state_mut().document_mut().unwrap().session
}

/// The first material of the selected pane.
fn material(harness: &Harness<'_, Editor>) -> Material {
    let document = harness.state().document().unwrap();
    let layout = document.current().unwrap().unwrap();
    let pane = document.selected().unwrap();
    let index = match pane.kind.content() {
        PaneKind::Picture(p) => p.material,
        PaneKind::Text(t) => t.material,
        PaneKind::Window(w) => w.content.material,
        _ => panic!("no material"),
    };
    layout.materials()[usize::from(index)].clone()
}

fn choose(harness: &mut Harness<'_, Editor>, list: &str, option: &str) {
    field(harness, list).scroll_to_me();
    run(harness);
    field(harness, list).click();
    run(harness);
    // A long list has to be scrolled first.
    let item = harness.get_all_by_label(option).last().unwrap();
    item.scroll_to_me();
    run(harness);
    harness.get_all_by_label(option).last().unwrap().click();
    run(harness);
}

fn type_in(harness: &mut Harness<'_, Editor>, label: &str, text: &str) {
    field(harness, label).click();
    run(harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    run(harness);
    harness.event(Event::Text(text.into()));
    run(harness);
    harness.key_press(Key::Escape);
    run(harness);
    run(harness);
}

/// Checks that one change makes one undo step that restores everything.
fn changes(
    harness: &mut Harness<'_, Editor>,
    label: &str,
    change: impl FnOnce(&mut Harness<'_, Editor>),
    check: impl Fn(&Material) -> bool,
) {
    let before = material(harness);
    assert!(!check(&before), "{label} is set before the change");
    change(harness);
    run(harness);
    assert!(check(&material(harness)), "{label} did not change");
    assert_eq!(harness.state().error(), None);
    assert_eq!(session(harness).undo_label(), Some(label));
    session(harness).undo();
    run(harness);
    assert!(!session(harness).is_changed(), "{label} took several steps");
    assert!(material(harness) == before);
}

#[test]
fn every_field_of_a_material() {
    for (name, data, path) in consoles() {
        let mut harness = open(name, data);
        click(&mut harness, path);
        click(&mut harness, "P_Picture");
        let h = &mut harness;
        let color = Rgba::new(1, 2, 3, 4);
        let typed = "01020304";
        changes(
            h,
            "Black color",
            |h| type_in(h, "Black color", typed),
            |m| m.black == color,
        );
        changes(
            h,
            "White color",
            |h| type_in(h, "White color", typed),
            |m| m.white == color,
        );
        let choice =
            |h: &mut Harness<'_, Editor>, label, list, option, check: fn(&Material) -> bool| {
                changes(h, label, |h| choose(h, list, option), check);
            };
        choice(h, "Texture edge", "Texture 1 across", "Mirror", |m| {
            m.tex_maps[0].wrap_s == Wrap::Mirror
        });
        choice(h, "Texture edge", "Texture 1 down", "Repeat", |m| {
            m.tex_maps[0].wrap_t == Wrap::Repeat
        });
        choice(h, "Texture filter", "Texture 1 smaller", "Sharp", |m| {
            m.tex_maps[0].min_filter == Filter::Near
        });
        choice(h, "Texture filter", "Texture 1 larger", "Sharp", |m| {
            m.tex_maps[0].mag_filter == Filter::Near
        });
        let number = |h: &mut Harness<'_, Editor>, label, name, get: fn(&Material) -> f32| {
            let set = |h: &mut Harness<'_, Editor>| {
                field(h, name).set_value_accesskit(2.5);
                run(h);
            };
            changes(h, label, set, |m| get(m) == 2.5);
        };
        number(h, "Texture position", "Texture 1 move X", |m| {
            m.tex_srts[0].translate.x
        });
        number(h, "Texture position", "Texture 1 move Y", |m| {
            m.tex_srts[0].translate.y
        });
        number(h, "Texture rotation", "Texture 1 rotation", |m| {
            m.tex_srts[0].rotate
        });
        number(h, "Texture scale", "Texture 1 scale X", |m| {
            m.tex_srts[0].scale.x
        });
        number(h, "Texture scale", "Texture 1 scale Y", |m| {
            m.tex_srts[0].scale.y
        });
    }
}

#[test]
fn constant_colors_are_only_on_the_3ds() {
    for (name, data, path) in consoles() {
        let mut harness = open(name, data);
        click(&mut harness, path);
        click(&mut harness, "P_Picture");
        if path == CAFE {
            assert!(harness.query_by_label("Constant colors").is_none());
            continue;
        }
        click(&mut harness, "Constant colors");
        for (i, label) in ["Constant 1", "Constant 5"]
            .into_iter()
            .zip([0, 4])
            .map(|(l, i)| (i, l))
        {
            let color = Rgba::new(9, 8, 7, 6);
            changes(
                &mut harness,
                "Constant color",
                |h| type_in(h, label, "09080706"),
                |m| m.tev_constants[i] == color,
            );
        }
    }
}

#[test]
fn a_color_changes_the_picture() {
    let mut harness = open("visible.arc", fixtures::visible_archive());
    click(&mut harness, "P_Picture");
    let before = harness.state().frame().unwrap().pixels.clone();
    type_in(&mut harness, "White color", "FF0000FF");
    assert!(harness.state().frame().unwrap().pixels != before);
}

#[test]
fn materials_of_a_window() {
    let mut session = Session::open(&fixtures::visible_archive()).unwrap();
    // One frame gets the material of the picture.
    let set = |layout: &mut lytkit_format::Layout| {
        let pane = &mut layout.pane_mut("W_Window").unwrap().pane;
        let PaneKind::Window(window) = pane.kind.content_mut() else {
            panic!("not a window");
        };
        window.frames[2].material = 1;
        Ok(())
    };
    session.edit(LAYOUT, "Set up", set).unwrap();
    let names: Vec<_> = {
        let layout = session.layout(LAYOUT).unwrap();
        (0..4).map(|i| layout.material_name(i).unwrap()).collect()
    };
    let mut harness = open("window.arc", session.write().unwrap());
    click(&mut harness, "W_Window");
    choose(
        &mut harness,
        "Material",
        &format!("Bottom left frame: {}", names[1]),
    );
    // The picture uses it too.
    harness.get_by_label_contains("2 panes use this material");
    type_in(&mut harness, "White color", "01020304");
    let layout = harness.state().document().unwrap().current();
    let layout = layout.unwrap().unwrap();
    assert_eq!(layout.materials()[1].white, Rgba::new(1, 2, 3, 4));
    assert_ne!(layout.materials()[3].white, Rgba::new(1, 2, 3, 4));
}

#[test]
fn give_a_new_picture_a_texture() {
    for (name, data, path) in consoles() {
        let mut data = Session::open(&data).unwrap();
        let pane = data.add_pane(path, "RootPane", NewPane::Picture).unwrap();
        let mut harness = open(name, data.write().unwrap());
        click(&mut harness, path);
        click(&mut harness, &pane);
        assert!(harness.query_by_label("Texture 1 across").is_none());
        let layout = harness.state().document().unwrap().current();
        let textures = layout.unwrap().unwrap().textures().to_vec();
        changes(
            &mut harness,
            "Change texture",
            |h| choose(h, "Texture 1 file", &textures[1]),
            |m| m.tex_maps.first().is_some_and(|map| map.texture == 1),
        );
        choose(&mut harness, "Texture 1 file", &textures[1]);
        choose(&mut harness, "Texture 1 file", &textures[0]);
        assert_eq!(material(&harness).tex_maps[0].texture, 0);
        field(&harness, "Texture 1 across");
    }
}

/// The first texture file of an archive.
fn first_texture(data: &[u8]) -> String {
    let session = Session::open(data).unwrap();
    let mut files = session.files().into_iter();
    files
        .find(|(_, k)| *k == lytkit_session::FileKind::Texture)
        .unwrap()
        .0
}

/// An editor that shows a texture file, with a red image to choose.
fn texture(
    name: &str,
    data: Vec<u8>,
    places: Vec<Option<std::path::PathBuf>>,
) -> Harness<'static, Editor> {
    let path = first_texture(&data);
    let image = lytkit_texture::Image {
        width: 40,
        height: 24,
        pixels: [255, 0, 0, 255].repeat(40 * 24),
    };
    let mut harness = start_with(FakeHost {
        open: vec![opened(name, data)],
        image: Some(encode_png(&image).unwrap()),
        places,
        ..FakeHost::default()
    });
    click(&mut harness, "Open archive");
    harness.get_by_label_contains("Textures (").click();
    run(&mut harness);
    click(&mut harness, &path);
    harness
}

#[test]
fn replace_and_export_a_texture() {
    for (name, data, _) in consoles() {
        let path = first_texture(&data);
        let file = path.rsplit('/').next().unwrap();
        let folder = Folder::new(&format!("export-{name}"));
        let place = folder
            .0
            .join(format!("{}.png", file.rsplit_once('.').unwrap().0));
        let mut harness = texture(name, data, vec![Some(place.clone()), None]);
        choose(&mut harness, &format!("Format of {path}"), "rgba5551");
        click(&mut harness, &format!("Replace {path}"));
        assert_eq!(harness.state().error(), None);
        harness.get_by_label_contains("40 × 24, rgba5551");
        let bytes = session(&mut harness).bytes(&path).unwrap();
        assert_eq!(
            pixel_format(&session(&mut harness).texture(&path).unwrap()),
            TextureFormat::Rgba5551
        );

        click(&mut harness, &format!("Export {path}"));
        let written = std::fs::read(&place).unwrap();
        assert_eq!(written, bclim_to_png(&bytes).unwrap());
        let image = decode_png(&written).unwrap();
        assert_eq!((image.width, image.height), (40, 24));
        assert_eq!(image.pixel(39, 23), [255, 0, 0, 255]);
        harness.get_by_label_contains("Saved ");
        // Cancelling the dialog changes nothing.
        click(&mut harness, &format!("Export {path}"));
        assert_eq!(folder.names().len(), 1);

        assert_eq!(
            session(&mut harness).undo().as_deref(),
            Some("Replace texture")
        );
        assert!(!session(&mut harness).is_changed());
        run(&mut harness);
        assert!(
            harness
                .query_by_label_contains("40 × 24, rgba5551")
                .is_none()
        );
    }
}

#[test]
fn a_format_without_color_warns() {
    for (name, data, _) in consoles() {
        let path = first_texture(&data);
        let mut harness = texture(name, data, Vec::new());
        choose(&mut harness, &format!("Format of {path}"), "la8");
        click(&mut harness, &format!("Replace {path}"));
        harness.get_by_label_contains("`la8` has no colour");
        // The warning is not an error, and the texture is replaced.
        assert_eq!(harness.state().error(), None);
        assert!(session(&mut harness).is_changed());
        choose(&mut harness, &format!("Format of {path}"), "rgba8");
        click(&mut harness, &format!("Replace {path}"));
        assert!(harness.query_by_label_contains("has no colour").is_none());
    }
}

#[test]
fn a_bad_image_is_refused() {
    let data = fixtures::visible_archive();
    let path = first_texture(&data);
    let mut harness = start_with(FakeHost {
        open: vec![opened("visible.arc", data)],
        image: Some(b"no image".to_vec()),
        ..FakeHost::default()
    });
    click(&mut harness, "Open archive");
    harness.get_by_label_contains("Textures (").click();
    run(&mut harness);
    click(&mut harness, &path);
    click(&mut harness, &format!("Replace {path}"));
    assert!(harness.state().error().unwrap().starts_with("image.png: "));
    assert!(!session(&mut harness).is_changed());
}

#[test]
fn a_texture_takes_the_place_of_the_pane() {
    let data = fixtures::visible_archive();
    let path = first_texture(&data);
    let mut harness = texture("visible.arc", data, Vec::new());
    let document = harness.state().document().unwrap();
    assert_eq!(document.texture.as_ref(), Some(&path));
    click(&mut harness, "P_Picture");
    let document = harness.state().document().unwrap();
    assert_eq!(
        (&document.texture, document.pane.as_deref()),
        (&None, Some("P_Picture"))
    );
    harness.get_by_label("Position X");
    click(&mut harness, &path);
    assert_eq!(harness.state().document().unwrap().pane, None);
    // A click on the layout goes back to it.
    click(&mut harness, LAYOUT);
    assert_eq!(harness.state().document().unwrap().texture, None);
}
