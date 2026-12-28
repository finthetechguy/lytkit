//! Pane, group and texture operations on synthetic archives.

use lytkit_archive::Sarc;
use lytkit_format::layout::{Block, OwnedControl, OwnedOverride, OwnedPart, PaneKind};
use lytkit_format::{Animation, Endian, FixedName, Layout, Texture, TextureFormat, Vec2};
use lytkit_session::{Error, FileKind, NewPane, Session};
use lytkit_testkit::fixtures;

const CTR: &str = "blyt/layout.bclyt";
const CAFE_2: &str = "blyt/layout_2.bflyt";
const CAFE_5: &str = "blyt/layout_5.bflyt";
const NEW: [NewPane; 4] = [
    NewPane::Null,
    NewPane::Picture,
    NewPane::Text,
    NewPane::Bounding,
];

fn fixture(name: &str) -> Vec<u8> {
    let files = fixtures::all();
    files.into_iter().find(|(n, _)| n == name).unwrap().1
}

fn sessions() -> [(Session, &'static str); 3] {
    let ctr = Session::open(&fixture("archive_LZ.bin")).unwrap();
    [(ctr, CTR), (cafe(), CAFE_2), (cafe(), CAFE_5)]
}

/// The Wii U fixture with a part and a control that can be edited.
fn cafe() -> Session {
    let mut session = Session::open(&fixture("archive.szs")).unwrap();
    for path in [CAFE_2, CAFE_5] {
        session
            .edit(path, "Set up", |layout| {
                let version = layout.header.version;
                let part = OwnedPart {
                    layout: if path == CAFE_2 {
                        "layout_2"
                    } else {
                        "Layout_2.BFLYT"
                    }
                    .into(),
                    scale: Vec2::new(1.0, 1.0),
                    overrides: vec![OwnedOverride {
                        name: FixedName::new("P_Picture").unwrap(),
                        flags: [1, 0, 0, 0],
                        pane: None,
                        user_data: None,
                        properties: None,
                    }],
                };
                let pane = &mut layout.pane_mut("N_Part").unwrap().pane;
                pane.kind.content_mut().clone_from(&PaneKind::Part {
                    body: part.write(version)?,
                });
                let named = version >= 0x0300_0000;
                let slots = |name: &str| if named { vec![name.into()] } else { Vec::new() };
                let control = OwnedControl {
                    name: "C_Button".into(),
                    instance: named.then(|| "Button0".into()),
                    panes: vec![FixedName::new("P_Picture").unwrap()],
                    animations: vec!["Push".into()],
                    pane_slots: slots("Pane"),
                    animation_slots: slots("Anim"),
                };
                *layout.blocks.last_mut().unwrap() = Block::Raw(control.write(version)?);
                Ok(())
            })
            .unwrap();
    }
    Session::open(&session.write().unwrap()).unwrap()
}

fn names(layout: &Layout) -> Vec<String> {
    layout.panes().map(|n| n.pane.name.to_string()).collect()
}

/// Runs an operation, then checks that it is one step that can be undone, redone and written.
fn applies<T>(
    session: &mut Session,
    path: &str,
    run: impl FnOnce(&mut Session) -> Result<T, Error>,
) -> T {
    let before = session.write().unwrap();
    let out = run(session).unwrap();
    let after = session.write().unwrap();
    assert_ne!(before, after);
    session.undo().unwrap();
    assert_eq!(session.write().unwrap(), before);
    session.redo().unwrap();
    assert_eq!(session.write().unwrap(), after);
    let back = Session::open(&after).unwrap();
    assert!(back.layout(path).unwrap() == session.layout(path).unwrap());
    out
}

fn refused<T: std::fmt::Debug>(
    session: &mut Session,
    run: impl FnOnce(&mut Session) -> Result<T, Error>,
) -> String {
    let (before, label) = (session.state(), session.undo_label().map(String::from));
    let error = run(session).unwrap_err().to_string();
    assert_eq!(session.state(), before);
    assert_eq!(session.undo_label(), label.as_deref());
    error
}

#[test]
fn add_every_kind_of_pane() {
    for (mut session, path) in sessions() {
        for kind in NEW {
            let first = applies(&mut session, path, |s| s.add_pane(path, "RootPane", kind));
            let second = applies(&mut session, path, |s| s.add_pane(path, "P_Picture", kind));
            assert_ne!(first, second);
            let layout = session.layout(path).unwrap();
            let last = layout.root_pane().unwrap().children.last().unwrap();
            assert_eq!(last.pane.name, *first.as_str());
            assert_eq!(
                layout
                    .pane("P_Picture")
                    .unwrap()
                    .children
                    .last()
                    .unwrap()
                    .pane
                    .name,
                *second.as_str()
            );
        }
        let error = refused(&mut session, |s| s.add_pane(path, "None", NewPane::Null));
        assert_eq!(error, "no pane `None` in the layout");
    }
}

#[test]
fn a_new_picture_has_its_own_material() {
    for (mut session, path) in sessions() {
        let count = session.layout(path).unwrap().materials().len();
        let name = session
            .add_pane(path, "RootPane", NewPane::Picture)
            .unwrap();
        let layout = session.layout(path).unwrap();
        let material = layout
            .pane(&name)
            .unwrap()
            .pane
            .as_picture()
            .unwrap()
            .material;
        assert_eq!(usize::from(material), count);
        assert_eq!(layout.material_name(count).unwrap(), name);
    }
}

#[test]
fn a_copy_has_new_names_and_materials() {
    for (mut session, path) in sessions() {
        let old = session.layout(path).unwrap();
        let copy = applies(&mut session, path, |s| s.duplicate_pane(path, "P_Picture"));
        let layout = session.layout(path).unwrap();
        let root = layout.root_pane().unwrap();
        assert_eq!(root.children[1].pane.name, *copy.as_str());
        assert_eq!(layout.panes().count(), old.panes().count() + 2);
        let mut all = names(&layout);
        all.sort();
        all.dedup();
        assert_eq!(all.len(), layout.panes().count());

        // The copy looks the same, but its material can be changed alone.
        let material = |name: &str| {
            let pane = &layout.pane(name).unwrap().pane;
            usize::from(pane.as_picture().unwrap().material)
        };
        let (a, b) = (material("P_Picture"), material(&copy));
        assert_ne!(a, b);
        assert_ne!(layout.material_name(a), layout.material_name(b));
        assert_eq!(
            layout.materials()[a].tex_maps,
            layout.materials()[b].tex_maps
        );

        // All frames of a window share one copied material.
        let count = layout.materials().len();
        let copy = session.duplicate_pane(path, "W_Window").unwrap();
        let layout = session.layout(path).unwrap();
        assert_eq!(layout.materials().len(), count + 1);
        let window = layout.pane(&copy).unwrap().pane.as_window().unwrap();
        assert!(
            window
                .frames
                .iter()
                .all(|f| f.material == window.content.material)
        );

        let error = refused(&mut session, |s| s.duplicate_pane(path, "RootPane"));
        assert_eq!(error, "the root pane cannot be copied");
    }
}

#[test]
fn copies_of_long_names_fit() {
    for (mut session, path) in sessions() {
        let long = if path == CTR {
            "P_LongName_12345"
        } else {
            fixtures::CAFE_PANE
        };
        session
            .edit(path, "Long names", |layout| {
                if let Some(cafe) = layout.cafe_materials_mut() {
                    cafe.extra[2].name = FixedName::new("T_Text_long_material_name").unwrap();
                    cafe.shared.materials[2].name = FixedName::new("T_Text_long_material").unwrap();
                }
                Ok(layout.pane_mut("T_Text").unwrap().pane.set_name(long)?)
            })
            .unwrap();
        let first = session.duplicate_pane(path, long).unwrap();
        let second = session.duplicate_pane(path, &first).unwrap();
        assert_ne!(first, second);
        let limit = if path == CTR { 16 } else { 24 };
        assert!(first.len() <= limit && second.len() <= limit);
        session.write().unwrap();
    }
}

#[test]
fn delete_takes_the_pane_out_of_groups() {
    for (mut session, path) in sessions() {
        let count = session.layout(path).unwrap().materials().len();
        applies(&mut session, path, |s| s.delete_pane(path, "T_Text"));
        let layout = session.layout(path).unwrap();
        assert!(layout.pane("T_Text").is_none());
        assert_eq!(layout.group_panes("G_Show").unwrap(), ["P_Picture"]);
        assert!(layout.material("T_Text").is_none());
        assert_eq!(layout.materials().len(), count - 1);
        // Higher material indexes moved down.
        let window = layout.pane("W_Window").unwrap().pane.as_window().unwrap();
        let name = layout.material_name(window.content.material.into());
        assert_eq!(name.unwrap(), "W_Window");
        refused(&mut session, |s| s.delete_pane(path, "RootPane"));
        refused(&mut session, |s| s.delete_pane(path, "T_Text"));
    }
}

#[test]
fn a_shared_material_stays_after_a_delete() {
    let (mut session, path) = sessions().into_iter().next().unwrap();
    session
        .edit(path, "Share", |layout| {
            let text = layout.pane_mut("T_Text").unwrap().pane.as_text_mut();
            text.unwrap().material = 1;
            Ok(())
        })
        .unwrap();
    session.delete_pane(path, "T_Text").unwrap();
    assert!(
        session
            .layout(path)
            .unwrap()
            .material("P_Picture")
            .is_some()
    );
}

#[test]
fn a_pane_of_a_control_is_not_deleted() {
    let mut session = cafe();
    for (path, control) in [(CAFE_2, "C_Button"), (CAFE_5, "Button0")] {
        let error = refused(&mut session, |s| s.delete_pane(path, "P_Picture"));
        assert_eq!(
            error,
            format!("pane `P_Picture` is used by the control `{control}`")
        );
    }
}

#[test]
fn names_in_data_that_cannot_be_read_are_not_changed() {
    // The control of this fixture has no slot names, and its part has short properties.
    let mut session = Session::open(&fixture("archive.szs")).unwrap();
    let message = "pane `P_Picture` is used by a control that cannot be read";
    let error = refused(&mut session, |s| s.delete_pane(CAFE_5, "P_Picture"));
    assert_eq!(error, message);
    let error = refused(&mut session, |s| {
        s.rename_pane(CAFE_5, "P_Picture", "P_New", &[])
    });
    assert_eq!(error, message);
    let error = refused(&mut session, |s| {
        s.rename_pane(CAFE_2, "P_Picture", "P_New", &[])
    });
    assert!(
        error.contains("changes `P_Picture`, but cannot be read"),
        "{error}"
    );
    session.delete_pane(CAFE_5, "T_Text").unwrap();
}

#[test]
fn materials_stay_if_a_part_replaces_panes() {
    let mut session = cafe();
    session
        .edit(CAFE_5, "Add override", |layout| {
            let picture = layout.pane("P_Picture").unwrap().pane.clone();
            let version = layout.header.version;
            let part = layout.pane_mut("N_Part").unwrap().pane.kind.content_mut();
            let PaneKind::Part { body } = part else {
                unreachable!()
            };
            let mut part = OwnedPart::read(body, version)?;
            part.overrides[0].pane = Some(picture);
            *body = part.write(version)?;
            Ok(())
        })
        .unwrap();
    let count = session.layout(CAFE_5).unwrap().materials().len();
    session.delete_pane(CAFE_5, "T_Text").unwrap();
    assert_eq!(session.layout(CAFE_5).unwrap().materials().len(), count);
}

#[test]
fn move_in_the_tree() {
    for (mut session, path) in sessions() {
        applies(&mut session, path, |s| {
            s.move_pane(path, "W_Window", "P_Picture", Some(0))
        });
        let layout = session.layout(path).unwrap();
        assert_eq!(
            layout.pane("P_Picture").unwrap().children[0].pane.name,
            "W_Window"
        );
        let error = refused(&mut session, |s| {
            s.move_pane(path, "P_Picture", "W_Window", None)
        });
        assert_eq!(error, "cannot reparent pane into itself");
        refused(&mut session, |s| {
            s.move_pane(path, "T_Text", "RootPane", Some(9))
        });
    }
}

#[test]
fn rename_updates_groups_and_animations() {
    for (mut session, path) in sessions() {
        let animation = {
            let files = session.files();
            let mut found = files.iter().filter(|(_, k)| *k == FileKind::Animation);
            found.next().unwrap().0.clone()
        };
        // Give the animation a curve for the pane.
        session
            .change("Set up", |change| {
                let file = change.animation_mut(&animation)?;
                let info = file.info_mut().unwrap();
                info.entries[0].target = lytkit_format::animation::AnimTarget::Pane;
                info.entries[0].name = FixedName::new("P_Picture").unwrap();
                Ok(())
            })
            .unwrap();
        assert_eq!(
            session.animations_of("P_Picture"),
            std::slice::from_ref(&animation)
        );

        let new = if path == CTR {
            "P_Renamed"
        } else {
            "P_Renamed_long_name_0000"
        };
        let list = [animation.clone()];
        applies(&mut session, path, |s| {
            s.rename_pane(path, "P_Picture", new, &list)
        });
        let layout = session.layout(path).unwrap();
        assert!(layout.pane("P_Picture").is_none() && layout.pane(new).is_some());
        assert_eq!(layout.group_panes("G_Show").unwrap(), [new, "T_Text"]);
        assert_eq!(session.animations_of(new), list);
        assert!(session.animations_of("P_Picture").is_empty());
        let data = session.bytes(&animation).unwrap();
        assert!(
            Animation::read(&data)
                .unwrap()
                .entry_names()
                .iter()
                .any(|n| n == new)
        );

        // Undo is one step for all files.
        session.undo();
        assert_eq!(session.animations_of("P_Picture"), list);
        assert!(session.layout(path).unwrap().pane("P_Picture").is_some());

        // Animations that are not chosen stay as they are.
        session.rename_pane(path, "P_Picture", new, &[]).unwrap();
        assert_eq!(session.animations_of("P_Picture"), list);
    }
}

#[test]
fn rename_updates_controls_and_parts() {
    let mut session = cafe();
    // Both layouts place `layout_2` as a part and change its pane `P_Picture`.
    applies(&mut session, CAFE_2, |s| {
        s.rename_pane(CAFE_2, "P_Picture", "P_New", &[])
    });
    for path in [CAFE_2, CAFE_5] {
        let layout = session.layout(path).unwrap();
        let part = layout.pane("N_Part").unwrap().pane.cafe_part().unwrap();
        assert_eq!(part.unwrap().overrides[0].name, "P_New", "{path}");
        let control = layout.blocks.iter().find_map(|b| match b {
            Block::Raw(s) if s.magic == OwnedControl::MAGIC => {
                Some(OwnedControl::read(&s.body, layout.header.version).unwrap())
            }
            _ => None,
        });
        let expected = if path == CAFE_2 { "P_New" } else { "P_Picture" };
        assert_eq!(control.unwrap().panes[0], *expected, "{path}");
    }
    // The parts name `layout_2`, so a rename in `layout_5` leaves them alone.
    session
        .rename_pane(CAFE_5, "P_Picture", "P_Other", &[])
        .unwrap();
    let layout = session.layout(CAFE_2).unwrap();
    let part = layout.pane("N_Part").unwrap().pane.cafe_part().unwrap();
    assert_eq!(part.unwrap().overrides[0].name, "P_New");
}

#[test]
fn bad_names_are_refused() {
    let (mut session, path) = sessions().into_iter().next().unwrap();
    for (old, new, message) in [
        ("P_Picture", "", "a pane needs a name"),
        ("P_Picture", "T_Text", "pane `T_Text` already exists"),
        ("P_None", "P_New", "no pane `P_None` in the layout"),
        ("RootPane", "P_New", "the root pane cannot be renamed"),
        (
            "P_Picture",
            "P_Seventeen_bytes",
            "`P_Seventeen_bytes` does not fit in a group, which holds 16 bytes",
        ),
    ] {
        let error = refused(&mut session, |s| s.rename_pane(path, old, new, &[]));
        assert_eq!(error, message);
    }
    // The pane is in no group, so the longer name fits.
    session
        .rename_pane(path, "B_Hit", "B_Seventeen_bytes", &[])
        .unwrap();
    let error = refused(&mut session, |s| {
        s.add_to_group(path, "G_Show", "B_Seventeen_bytes")
    });
    assert!(error.contains("does not fit in a group"), "{error}");
}

#[test]
fn panes_that_share_a_name_are_refused() {
    let (mut session, path) = sessions().into_iter().next().unwrap();
    session
        .edit(path, "Same names", |layout| {
            Ok(layout.pane_mut("B_Hit").unwrap().pane.set_name("T_Text")?)
        })
        .unwrap();
    let message = "several panes are named `T_Text`";
    assert_eq!(
        refused(&mut session, |s| s.delete_pane(path, "T_Text")),
        message
    );
    assert_eq!(
        refused(&mut session, |s| s.duplicate_pane(path, "T_Text")),
        message
    );
    assert_eq!(
        refused(&mut session, |s| s.rename_pane(
            path,
            "T_Text",
            "T_New",
            &[]
        )),
        message
    );
}

#[test]
fn group_members() {
    for (mut session, path) in sessions() {
        applies(&mut session, path, |s| {
            s.add_to_group(path, "G_Window", "T_Text")
        });
        let members = |s: &Session| s.layout(path).unwrap().group_panes("G_Window").unwrap();
        assert_eq!(members(&session), ["W_Window", "T_Text"]);
        refused(&mut session, |s| s.add_to_group(path, "G_Window", "T_Text"));
        refused(&mut session, |s| s.add_to_group(path, "G_Window", "None"));
        applies(&mut session, path, |s| {
            s.remove_from_group(path, "G_Window", "W_Window")
        });
        assert_eq!(members(&session), ["T_Text"]);
        refused(&mut session, |s| {
            s.remove_from_group(path, "G_Window", "W_Window")
        });
    }
}

#[test]
fn replace_a_texture() {
    let mut image = lytkit_convert::decode_png(
        &lytkit_convert::bclim_to_png(&fixture("texture_09.bclim")).unwrap(),
    )
    .unwrap();
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        *pixel = [255, 0, 0, 255];
    }
    let png = lytkit_convert::encode_png(&image).unwrap();
    for (mut session, path) in sessions() {
        let textures: Vec<String> = session
            .files()
            .into_iter()
            .filter(|(_, k)| *k == FileKind::Texture)
            .map(|(p, _)| p)
            .collect();
        let texture = &textures[0];
        let format = Some(TextureFormat::Rgba8);
        let warning = applies(&mut session, path, |s| {
            s.replace_texture(texture, &png, format)
        });
        assert_eq!(warning, None);
        let data = session.bytes(texture).unwrap();
        Texture::read(&data).unwrap();
        let back = lytkit_convert::decode_png(&lytkit_convert::bclim_to_png(&data).unwrap());
        assert_eq!(back.unwrap().pixels, image.pixels);

        let warning = session.replace_texture(texture, &png, Some(TextureFormat::L8));
        assert!(warning.unwrap().unwrap().contains("has no colour"));
        refused(&mut session, |s| {
            s.replace_texture(texture, b"no image", None)
        });
        refused(&mut session, |s| s.replace_texture(path, &png, None));
        refused(&mut session, |s| s.replace_texture("none", &png, None));
    }
}

#[test]
fn set_the_texture_of_a_material() {
    for (mut session, path) in sessions() {
        let files = session.files().into_iter();
        let mut textures = files.filter(|(_, k)| *k == FileKind::Texture);
        let texture = textures.next().unwrap().0;
        let texture = texture.rsplit('/').next().unwrap();
        let material = |s: &Session, pane: &str| {
            let layout = s.layout(path).unwrap();
            let kind = layout.pane(pane).unwrap().pane.kind.content().clone();
            let PaneKind::Picture(picture) = kind else {
                panic!("not a picture");
            };
            let index = usize::from(picture.material);
            (index, layout.materials()[index].clone(), picture)
        };
        // A map that is there keeps its other settings.
        let (index, before, _) = material(&session, "P_Picture");
        assert!(!before.tex_maps.is_empty());
        applies(&mut session, path, |s| {
            s.set_texture(path, index, 0, texture)
        });
        let listed = session.layout(path).unwrap().textures().to_vec();
        let place = listed.iter().position(|t| t == texture).unwrap();
        let (_, mut after, _) = material(&session, "P_Picture");
        assert_eq!(usize::from(after.tex_maps[0].texture), place);
        after.tex_maps[0].texture = before.tex_maps[0].texture;
        assert_eq!(after, before);

        // A new picture gets its first map.
        let name = session.add_pane(path, "RootPane", NewPane::Picture);
        let name = name.unwrap();
        let (index, _, _) = material(&session, &name);
        applies(&mut session, path, |s| {
            s.set_texture(path, index, 0, texture)
        });
        let (_, new, picture) = material(&session, &name);
        assert_eq!(usize::from(new.tex_maps[0].texture), place);
        assert_eq!((new.tex_srts.len(), new.tex_coord_gens.len()), (1, 1));
        assert_eq!(picture.tex_coords.len(), 1);
        assert_eq!(picture.tex_coords[0].bottom_right, Vec2::new(1.0, 1.0));
        assert_eq!(session.layout(path).unwrap().textures(), listed);

        refused(&mut session, |s| s.set_texture(path, index, 1, texture));
        refused(&mut session, |s| s.set_texture(path, 999, 0, texture));
        refused(&mut session, |s| {
            s.set_texture(path, index, 0, "none.bclim")
        });
    }
}

#[test]
fn an_empty_archive_opens() {
    let data = Sarc::new(Endian::Big).write().unwrap();
    let mut session = Session::open(&data).unwrap();
    assert!(session.files().is_empty());
    refused(&mut session, |s| {
        s.add_pane("a.bflyt", "RootPane", NewPane::Null)
    });
}

#[test]
fn new_text_is_centered() {
    for (mut session, path) in sessions() {
        let name = session.add_pane(path, "RootPane", NewPane::Text).unwrap();
        let layout = session.layout(path).unwrap();
        let layout = lytkit_runtime::Layout::new(layout, "layout");
        let text = layout.find_text_box(&name).unwrap();
        assert_eq!(text.position_x, lytkit_runtime::Horizontal::Center);
        assert_eq!(text.position_y, lytkit_runtime::Vertical::Center);
    }
}
