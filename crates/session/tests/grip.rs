//! Panes that are moved and resized by pixels, checked in the next picture.

use std::sync::Arc;

use lytkit_format::layout::Pane;
use lytkit_format::{Vec2, Vec3};
use lytkit_session::{Frame, NewPane, Preview, Screen, Session, View};
use lytkit_testkit::fixtures;

const CTR: &str = "blyt/layout.bclyt";
const CAFE: &str = "blyt/layout_5.bflyt";
const PANE: &str = "P_Picture_00";
const EDGES: [[i8; 2]; 8] = [
    [-1, -1],
    [0, -1],
    [1, -1],
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
    [-1, 0],
];

fn draw(session: &Session, path: &str) -> Frame {
    let view = View::new(Screen::of(&session.layout(path).unwrap()));
    let request = session.request(path, view, &Arc::default()).unwrap();
    Preview::new().draw(&request)
}

fn change(session: &mut Session, path: &str, name: &str, change: impl FnOnce(&mut Pane)) {
    session
        .edit(path, "Change", |layout| {
            change(&mut layout.pane_mut(name).unwrap().pane);
            Ok(())
        })
        .unwrap();
}

/// A turned picture in a turned, stretched and mirrored parent, on both consoles.
fn sessions() -> Vec<(Session, &'static str)> {
    let files = fixtures::all();
    let file = |name: &str| &files.iter().find(|(n, _)| n == name).unwrap().1;
    let mut out = Vec::new();
    for (name, path) in [("archive_LZ.bin", CTR), ("archive.szs", CAFE)] {
        for mirror in [1.0, -1.0] {
            let mut session = Session::open(file(name)).unwrap();
            let parent = session.add_pane(path, "RootPane", NewPane::Null).unwrap();
            change(&mut session, path, &parent, |p| {
                p.translate = Vec3::new(20.0, -10.0, 0.0);
                p.rotate = Vec3::new(20.0, 0.0, 35.0);
                p.scale = Vec2::new(1.5 * mirror, 0.75);
            });
            let child = session.add_pane(path, &parent, NewPane::Picture).unwrap();
            assert_eq!(child, PANE);
            change(&mut session, path, PANE, |p| {
                p.rotate = Vec3::new(0.0, 30.0, -80.0);
                p.scale = Vec2::new(0.8, 1.25);
                p.size = Vec2::new(60.0, 40.0);
            });
            out.push((session, path));
        }
    }
    out
}

fn origins(path: &str) -> Vec<u8> {
    if path == CTR {
        (0..9).collect()
    } else {
        // Each axis has two bits, and the anchor to the parent is in the upper half.
        let axes = [0, 1, 2].into_iter();
        axes.flat_map(|x| [0, 1, 2].map(|y| 0x90 | y << 2 | x))
            .collect()
    }
}

fn corners(session: &Session, path: &str) -> [[f32; 2]; 4] {
    let frame = draw(session, path);
    let index = frame.panes.iter().position(|p| p.name() == PANE).unwrap();
    frame.corners(index).unwrap()
}

#[track_caller]
fn near(a: [f32; 2], b: [f32; 2]) {
    let far = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
    assert!(far < 0.01, "{a:?} is not {b:?}");
}

#[test]
fn a_move_follows_the_pointer() {
    for (mut session, path) in sessions() {
        for origin in origins(path) {
            change(&mut session, path, PANE, |p| p.origin = origin);
            let frame = draw(&session, path);
            let index = frame.panes.iter().position(|p| p.name() == PANE).unwrap();
            let before = frame.corners(index).unwrap();
            let by = [17.0, -9.0];
            let moved = frame.grip(index).unwrap().move_by(by);
            change(&mut session, path, PANE, |p| {
                p.translate.x += moved.x;
                p.translate.y += moved.y;
            });
            for (a, b) in corners(&session, path).into_iter().zip(before) {
                near(a, [b[0] + by[0], b[1] + by[1]]);
            }
        }
    }
}

#[test]
fn a_resize_moves_only_the_dragged_edges() {
    // The corners in the order of `Frame::corners`, as edges.
    let places: [[i8; 2]; 4] = [[-1, -1], [1, -1], [1, 1], [-1, 1]];
    for (mut session, path) in sessions() {
        for origin in origins(path) {
            change(&mut session, path, PANE, |p| p.origin = origin);
            let frame = draw(&session, path);
            let index = frame.panes.iter().position(|p| p.name() == PANE).unwrap();
            let before = frame.corners(index).unwrap();
            let grip = frame.grip(index).unwrap();
            let size = frame.panes[index].size;
            for edge in EDGES {
                let by = [6.0, 4.0];
                let (shift, new) = grip.resize_by(size, edge, by, false).unwrap();
                change(&mut session, path, PANE, |p| {
                    p.translate.x += shift.x;
                    p.translate.y += shift.y;
                    p.size = new;
                });
                let after = corners(&session, path);
                for (i, place) in places.into_iter().enumerate() {
                    if place == edge {
                        // A dragged corner stays under the pointer.
                        near(after[i], [before[i][0] + by[0], before[i][1] + by[1]]);
                    } else if place[0] != edge[0] && place[1] != edge[1] {
                        near(after[i], before[i]);
                    }
                }
                session.undo();
            }
        }
    }
}

#[test]
fn a_size_stays_positive_and_whole() {
    let (session, path) = sessions().remove(0);
    let frame = draw(&session, path);
    let index = frame.panes.iter().position(|p| p.name() == PANE).unwrap();
    let grip = frame.grip(index).unwrap();
    let size = Vec2::new(60.5, 40.0);
    for by in [[500.0, 0.0], [-500.0, 0.0], [0.0, 500.0], [0.0, -500.0]] {
        for edge in EDGES {
            let (_, new) = grip.resize_by(size, edge, by, true).unwrap();
            assert!(new.x >= 0.0 && new.y >= 0.0);
        }
    }
    let (_, new) = grip.resize_by(size, [1, 1], [3.3, 2.2], true).unwrap();
    assert_eq!((new.x.fract(), new.y.fract()), (0.5, 0.0));
}

#[test]
fn flat_panes_have_no_grip() {
    let (mut session, path) = sessions().remove(0);
    let index = |frame: &Frame| frame.panes.iter().position(|p| p.name() == PANE).unwrap();
    change(&mut session, path, PANE, |p| p.scale.x = 0.0);
    let frame = draw(&session, path);
    let grip = frame.grip(index(&frame)).unwrap();
    let size = Vec2::new(10.0, 10.0);
    assert!(grip.resize_by(size, [1, 0], [1.0, 0.0], true).is_none());
    change(&mut session, path, "N_Null_00", |p| p.scale.y = 0.0);
    let frame = draw(&session, path);
    assert!(frame.grip(index(&frame)).is_none());
    assert!(frame.grip(999).is_none());
}
