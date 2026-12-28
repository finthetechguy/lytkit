//! Previews compared with direct renders, and panes found by position.

use std::sync::Arc;

use lytkit_archive::{Compression, Darc, Sarc, read_files};
use lytkit_format::layout::{Block, OwnedPart, PaneKind};
use lytkit_format::{Layout, Rgba, Vec2, Vec3};
use lytkit_render::{Scene, Target};
use lytkit_runtime::{Binding, DarcAccessor, Resources};
use lytkit_session::{FileKind, Frame, NewPane, Pose, Preview, Screen, Session, Shared, View};
use lytkit_testkit::fixtures;

const CTR: &str = "blyt/layout.bclyt";
const CAFE_2: &str = "blyt/layout_2.bflyt";
const CAFE_5: &str = "blyt/layout_5.bflyt";

fn ctr() -> Session {
    Session::open(&fixtures::visible_archive()).unwrap()
}

/// The Wii U fixture with Wii U file names, and materials that draw.
fn cafe_loop() -> Session {
    let files = fixtures::all();
    let file = |name: &str| &files.iter().find(|(n, _)| n == name).unwrap().1;
    let mut sarc = Sarc::read(file("archive.sarc")).unwrap();
    sarc.add("font/font.bffnt", file("font.bffnt").clone())
        .unwrap();
    let mut session = Session::open(&sarc.write().unwrap()).unwrap();
    let textures = session.files().into_iter();
    let textures: Vec<String> = textures
        .filter(|(_, k)| *k == FileKind::Texture)
        .map(|(p, _)| p.rsplit('/').next().unwrap().into())
        .collect();
    for path in [CAFE_2, CAFE_5] {
        session
            .edit(path, "Set up", |layout| {
                for block in &mut layout.blocks {
                    match block {
                        Block::Textures(list) => list.names = textures[..2].to_vec(),
                        Block::Fonts(list) => list.names = vec!["font.bffnt".into()],
                        _ => {}
                    }
                }
                for material in layout.materials_mut().unwrap() {
                    material.alpha_compare = None;
                }
                let part = OwnedPart {
                    layout: "layout_2".into(),
                    scale: Vec2::new(0.5, 0.5),
                    overrides: Vec::new(),
                };
                let body = part.write(layout.header.version)?;
                let pane = &mut layout.pane_mut("N_Part").unwrap().pane;
                *pane.kind.content_mut() = PaneKind::Part { body };
                Ok(())
            })
            .unwrap();
    }
    Session::open(&session.write().unwrap()).unwrap()
}

/// The same with no part in `layout_2`, which `layout_5` places.
fn cafe() -> Session {
    let mut session = cafe_loop();
    session.delete_pane(CAFE_2, "N_Part").unwrap();
    Session::open(&session.write().unwrap()).unwrap()
}

fn draw(session: &Session, path: &str) -> Frame {
    let view = View::new(Screen::of(&session.layout(path).unwrap()));
    let request = session.request(path, view, &Arc::default()).unwrap();
    Preview::new().draw(&request)
}

/// Draws a layout from archive bytes without the session.
fn direct(data: &[u8], path: &str, screen: Screen, pose: Option<(&str, f32)>) -> Vec<u8> {
    let resources = Resources::new(DarcAccessor::read(data).unwrap());
    let mut layout = lytkit_runtime::Layout::create(&resources, path).unwrap();
    if let Some((animation, frame)) = pose {
        let binding = Binding::whole_layout();
        let id = layout
            .create_animation(&resources, animation, &binding)
            .unwrap();
        let animation = layout.animation_mut(id).unwrap();
        animation.stop();
        animation.set_frame(frame);
        layout.update(0.0);
    }
    let mut scene = Scene::new();
    scene.push(layout, &resources, Vec2::default());
    let (width, height) = screen.size();
    let mut target = Target::new(width, height);
    scene.render(&mut target);
    target.into_pixels()
}

fn index(frame: &Frame, name: &str) -> usize {
    frame.panes.iter().position(|p| p.name() == name).unwrap()
}

fn picked(frame: &Frame, x: f32, y: f32) -> Vec<&str> {
    let panes = frame.pick([x, y]).into_iter();
    panes.map(|i| frame.panes[i].name()).collect()
}

#[test]
fn pixels_equal_a_direct_render() {
    for (mut session, path) in [(ctr(), CTR), (cafe(), CAFE_2), (cafe(), CAFE_5)] {
        let screen = Screen::of(&session.layout(path).unwrap());
        let before = draw(&session, path);
        assert!(before.problems.is_empty(), "{:?}", before.problems);
        assert!(before.pixels == direct(&session.write().unwrap(), path, screen, None));
        assert_eq!((before.width, before.height), screen.size());

        // An edit shows without writing the archive.
        session
            .edit(path, "Move", |layout| {
                let pane = &mut layout.pane_mut("P_Picture").unwrap().pane;
                pane.translate.x += 40.0;
                pane.rotate.z = 30.0;
                Ok(())
            })
            .unwrap();
        session
            .add_pane(path, "RootPane", NewPane::Picture)
            .unwrap();
        session.add_pane(path, "RootPane", NewPane::Text).unwrap();
        let after = draw(&session, path);
        assert!(after.pixels != before.pixels);
        assert!(after.pixels == direct(&session.write().unwrap(), path, screen, None));
    }
}

#[test]
fn a_part_shows_edits_of_its_own_layout() {
    let mut session = cafe();
    let before = draw(&session, CAFE_5);
    session
        .edit(CAFE_2, "Scale", |layout| {
            layout.root_pane_mut().unwrap().pane.scale = Vec2::new(0.25, 0.25);
            Ok(())
        })
        .unwrap();
    let after = draw(&session, CAFE_5);
    assert!(after.pixels != before.pixels);
    let data = session.write().unwrap();
    let screen = Screen::of(&session.layout(CAFE_5).unwrap());
    assert!(after.pixels == direct(&data, CAFE_5, screen, None));
}

#[test]
fn a_replaced_texture_shows_in_the_same_preview() {
    let mut session = ctr();
    let mut preview = Preview::new();
    let shared = Arc::new(Shared::new());
    let mut draw = |session: &Session| {
        let request = session.request(CTR, View::new(Screen::Top), &shared);
        preview.draw(&request.unwrap()).pixels
    };
    let before = draw(&session);
    assert!(draw(&session) == before);
    let old = session.bytes("timg/texture_09.bclim").unwrap();
    let png = lytkit_convert::bclim_to_png(&old).unwrap();
    let mut image = lytkit_convert::decode_png(&png).unwrap();
    image.pixels.fill(200);
    let png = lytkit_convert::encode_png(&image).unwrap();
    let texture = "timg/texture_09.bclim";
    session.replace_texture(texture, &png, None).unwrap();
    let after = draw(&session);
    assert!(after != before);
    assert!(after == direct(&session.write().unwrap(), CTR, Screen::Top, None));
    session.undo();
    assert!(draw(&session) == before);
}

#[test]
fn a_pose_equals_a_direct_render_and_is_not_saved() {
    let session = ctr();
    let animations: Vec<String> = session
        .files()
        .into_iter()
        .filter(|(_, k)| *k == FileKind::Animation)
        .map(|(p, _)| p)
        .collect();
    let data = session.write().unwrap();
    let still = draw(&session, CTR).pixels;
    let mut moved = false;
    for frame in [0.0, 7.5, 20.0] {
        let mut view = View::new(Screen::Top);
        view.poses.push(Pose {
            path: animations[0].clone(),
            binding: Binding::whole_layout(),
            frame,
        });
        let request = session.request(CTR, view, &Arc::default()).unwrap();
        let drawn = Preview::new().draw(&request);
        assert_eq!(Preview::new().place(&request), drawn.panes);
        let pose = Some((animations[0].as_str(), frame));
        assert!(drawn.pixels == direct(&data, CTR, Screen::Top, pose));
        moved |= drawn.pixels != still;
    }
    assert!(moved);
    assert_eq!(session.write().unwrap(), data);
}

#[test]
fn shared_files_fill_the_gaps() {
    let data = fixtures::visible_archive();
    let full = draw(&Session::open(&data).unwrap(), CTR);
    let files = read_files(&Compression::detect(&data).decode(&data).unwrap()).unwrap();
    let (mut own, mut textures, mut fonts) = (Darc::new(), Darc::new(), Vec::new());
    for (path, file) in files.files() {
        match FileKind::of(&path) {
            FileKind::Texture => textures.add(&path, file.data.clone()).unwrap(),
            FileKind::Font => fonts.push((path, file.data.clone())),
            _ => own.add(&path, file.data.clone()).unwrap(),
        }
    }
    let session = Session::open(&own.write().unwrap()).unwrap();
    let mut preview = Preview::new();
    let mut shared = Shared::new();
    let mut run = |shared: &Shared| {
        let shared = Arc::new(shared.clone());
        let request = session.request(CTR, View::new(Screen::Top), &shared);
        preview.draw(&request.unwrap())
    };
    let alone = run(&shared);
    assert_eq!(
        alone.problems,
        [
            "font.bcfnt: not found",
            "texture_00.bclim: not found",
            "texture_09.bclim: not found"
        ]
    );
    let packed = Compression::Lz11.encode(textures.write().unwrap()).unwrap();
    shared.add("Common_LZ.bin", &packed).unwrap();
    assert_eq!(run(&shared).problems, ["font.bcfnt: not found"]);
    shared.add("font.bcfnt", &fonts[0].1).unwrap();
    assert_eq!(run(&shared), full);

    assert!(shared.add("text.txt", b"text").is_err());
    assert!(shared.add("bad.bcfnt", b"CFNT").is_err());
}

#[test]
fn a_system_font_answers_to_its_names() {
    let mut session = ctr();
    session
        .edit(CTR, "System font", |layout| {
            let font = layout.add_font("cbf_std.bcfnt")?;
            Ok(layout.pane_mut("T_Text").unwrap().pane.set_font(font)?)
        })
        .unwrap();
    assert_eq!(draw(&session, CTR).problems, ["cbf_std.bcfnt: not found"]);
    let font = session.bytes("font/font.bcfnt").unwrap();
    let mut shared = Shared::new();
    shared.add("cbf_zh-Hans-CN.bcfnt", &font).unwrap();
    let request = session.request(CTR, View::new(Screen::Top), &Arc::new(shared));
    let frame = Preview::new().draw(&request.unwrap());
    assert!(frame.problems.is_empty(), "{:?}", frame.problems);
}

#[test]
fn any_font_can_be_the_system_font() {
    let mut session = ctr();
    let font = session.bytes("font/font.bcfnt").unwrap().to_vec();
    session
        .edit(CTR, "System font", |layout| {
            let font = layout.add_font("cbf_std.bcfnt")?;
            Ok(layout.pane_mut("T_Text").unwrap().pane.set_font(font)?)
        })
        .unwrap();
    let mut shared = Shared::new();
    let packed = Compression::Lz11.encode(font).unwrap();
    shared.set_system_font("dump.bin", &packed).unwrap();
    assert!(shared.set_system_font("bad.bin", b"text").is_err());
    let request = session.request(CTR, View::new(Screen::Top), &Arc::new(shared));
    let frame = Preview::new().draw(&request.unwrap());
    assert!(frame.problems.is_empty(), "{:?}", frame.problems);
}

#[test]
fn a_check_knows_the_shared_files() {
    let mut session = ctr();
    let start = session.check(&Shared::new()).unwrap();
    session
        .edit(CTR, "Outside", |layout| {
            layout.add_font("title.bcfnt")?;
            Ok(layout.add_texture("title.bclim")?)
        })
        .unwrap();
    let found = session.check(&Shared::new()).unwrap();
    assert_eq!(found.len(), start.len() + 2);
    assert!(found.iter().all(|w| w.path == CTR));

    let mut shared = Shared::new();
    let mut files = Darc::new();
    files.add("timg/title.bclim", b"texture".to_vec()).unwrap();
    shared.add("title.arc", &files.write().unwrap()).unwrap();
    assert_eq!(session.check(&shared).unwrap().len(), start.len() + 1);
    let font = session.bytes("font/font.bcfnt").unwrap();
    shared.add("title.bcfnt", &font).unwrap();
    assert_eq!(session.check(&shared).unwrap(), start);
}

#[test]
fn a_layout_that_holds_itself_draws_without_parts() {
    let frame = draw(&cafe_loop(), CAFE_2);
    assert_eq!(frame.problems, ["layouts cannot be attached in a loop"]);
    assert_eq!(frame.pixels, draw(&cafe(), CAFE_2).pixels);
}

#[test]
fn a_bad_animation_is_a_problem() {
    let session = ctr();
    let mut view = View::new(Screen::Top);
    view.poses.push(Pose {
        path: "anim/none.bclan".into(),
        binding: Binding::default(),
        frame: 0.0,
    });
    let request = session.request(CTR, view, &Arc::default()).unwrap();
    let frame = Preview::new().draw(&request);
    assert_eq!(frame.problems, ["anim/none.bclan: not found"]);
    assert_eq!(frame.pixels, draw(&session, CTR).pixels);
}

#[test]
fn a_request_can_be_drawn_on_another_thread() {
    let session = ctr();
    let view = View::new(Screen::Top);
    let request = session.request(CTR, view, &Arc::default()).unwrap();
    let frame = std::thread::spawn(move || Preview::new().draw(&request));
    assert_eq!(frame.join().unwrap(), draw(&session, CTR));
}

/// A layout with only the panes that `build` adds, all below a root without a transform.
fn picking(build: impl FnOnce(&mut Session)) -> Frame {
    let mut session = ctr();
    session
        .edit(CTR, "Clear", |layout| {
            let root = layout.root_pane_mut().unwrap();
            root.children.clear();
            root.pane.translate = Vec3::default();
            root.pane.rotate = Vec3::default();
            Ok(())
        })
        .unwrap();
    build(&mut session);
    draw(&session, CTR)
}

fn place(session: &mut Session, name: &str, change: impl FnOnce(&mut lytkit_format::layout::Pane)) {
    session
        .edit(CTR, "Place", |layout: &mut Layout| {
            change(&mut layout.pane_mut(name).unwrap().pane);
            Ok(())
        })
        .unwrap();
}

#[test]
fn pick_plain_and_overlapping_panes() {
    let frame = picking(|s| {
        for (name, x) in [("P_Picture_00", 0.0), ("P_Picture_01", 40.0)] {
            assert_eq!(s.add_pane(CTR, "RootPane", NewPane::Picture).unwrap(), name);
            place(s, name, |p| p.translate.x = x);
        }
        s.add_pane(CTR, "RootPane", NewPane::Null).unwrap();
    });
    // The panes are 64 pixels wide, around the screen centre at (200, 120).
    assert_eq!(picked(&frame, 175.0, 120.0), ["P_Picture_00", "N_Null_00"]);
    assert_eq!(picked(&frame, 260.0, 120.0), ["P_Picture_01"]);
    // The last pane is on top, and the null pane comes after the ones that draw.
    let all = ["P_Picture_01", "P_Picture_00", "N_Null_00"];
    assert_eq!(picked(&frame, 220.0, 120.0), all);
    assert!(picked(&frame, 220.0, 20.0).is_empty());
    let corners = frame.corners(index(&frame, "P_Picture_01")).unwrap();
    assert_eq!(
        corners,
        [[208.0, 88.0], [272.0, 88.0], [272.0, 152.0], [208.0, 152.0]]
    );
}

#[test]
fn pick_rotated_and_scaled_panes() {
    let frame = picking(|s| {
        s.add_pane(CTR, "RootPane", NewPane::Picture).unwrap();
        place(s, "P_Picture_00", |p| {
            p.rotate.z = 45.0;
            p.scale = Vec2::new(2.0, 0.5);
        });
    });
    // The pane is a bar of 128x32 pixels that rises to the right.
    assert_eq!(picked(&frame, 240.0, 80.0), ["P_Picture_00"]);
    assert_eq!(picked(&frame, 160.0, 160.0), ["P_Picture_00"]);
    assert!(picked(&frame, 240.0, 160.0).is_empty());
    assert!(picked(&frame, 160.0, 80.0).is_empty());
}

#[test]
fn pick_nested_and_hidden_panes() {
    let build = |visible: bool| {
        picking(move |s| {
            s.add_pane(CTR, "RootPane", NewPane::Null).unwrap();
            place(s, "N_Null_00", |p| {
                p.translate.x = 100.0;
                p.scale = Vec2::new(0.5, 0.5);
                p.set_visible(visible);
            });
            s.add_pane(CTR, "N_Null_00", NewPane::Picture).unwrap();
            place(s, "P_Picture_00", |p| p.translate.y = 100.0);
        })
    };
    let frame = build(true);
    // 100 units up in a parent of half size is 50 pixels up.
    assert_eq!(picked(&frame, 300.0, 70.0), ["P_Picture_00"]);
    assert!(picked(&frame, 300.0, 20.0).is_empty());

    // A hidden parent hides the picture, which keeps its place.
    let hidden = build(false);
    let picture = index(&hidden, "P_Picture_00");
    assert!(picked(&hidden, 300.0, 70.0).is_empty());
    assert!(hidden.panes[picture].visible && !hidden.is_visible(picture));
    assert_eq!(hidden.corners(picture), frame.corners(picture));
}

#[test]
fn a_pane_without_size_or_scale_is_not_picked() {
    let frame = picking(|s| {
        s.add_pane(CTR, "RootPane", NewPane::Picture).unwrap();
        place(s, "P_Picture_00", |p| p.scale = Vec2::new(0.0, 1.0));
    });
    assert!(picked(&frame, 200.0, 120.0).is_empty());
}

#[test]
fn positions_convert_both_ways() {
    let frame = draw(&ctr(), CTR);
    for p in [[0.0, 0.0], [200.0, 120.0], [399.5, 3.25]] {
        assert_eq!(frame.to_pixels(frame.to_layout(p)), p);
    }
}

#[test]
fn screens_follow_the_layout() {
    let screen = |session: &Session, path: &str, width: f32, height: f32| {
        let mut layout = (*session.layout(path).unwrap()).clone();
        for block in &mut layout.blocks {
            if let Block::Info(info) = block {
                (info.width, info.height) = (width, height);
            }
        }
        Screen::of(&layout)
    };
    assert_eq!(screen(&ctr(), CTR, 400.0, 240.0), Screen::Top);
    assert_eq!(screen(&ctr(), CTR, 320.0, 240.0), Screen::Bottom);
    assert_eq!(screen(&cafe(), CAFE_5, 1280.0, 720.0), Screen::Tv);
    assert_eq!(screen(&cafe(), CAFE_5, 854.0, 480.0), Screen::GamePad);
}

#[test]
fn the_background_shows_behind_the_layout() {
    let session = ctr();
    let mut view = View::new(Screen::Top);
    view.background = Rgba::new(10, 20, 30, 255);
    let request = session.request(CTR, view, &Arc::default()).unwrap();
    let frame = Preview::new().draw(&request);
    assert_eq!(frame.pixels[..4], [10, 20, 30, 255]);
}

#[test]
fn an_archive_without_layouts_has_no_picture() {
    let data = Sarc::new(lytkit_archive::Endian::Big).write().unwrap();
    let session = Session::open(&data).unwrap();
    let view = View::new(Screen::Tv);
    assert!(session.request("a.bflyt", view, &Arc::default()).is_err());
}

#[test]
fn missing_part_names_have_one_extension() {
    let mut session = cafe();
    for name in ["label.v2", "label.v2.bflyt", "label.v2.BFLYT"] {
        session
            .edit(CAFE_5, "Missing part", |layout| {
                let part = OwnedPart {
                    layout: name.into(),
                    scale: Vec2::new(1., 1.),
                    overrides: Vec::new(),
                };
                let body = part.write(layout.header.version)?;
                let pane = &mut layout.pane_mut("N_Part").unwrap().pane;
                *pane.kind.content_mut() = PaneKind::Part { body };
                Ok(())
            })
            .unwrap();
        assert_eq!(
            draw(&session, CAFE_5).problems,
            ["label.v2.bflyt: not found"]
        );
    }
}
