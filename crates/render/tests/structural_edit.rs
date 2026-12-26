use std::sync::Arc;

use lytkit_format::Vec2;
use lytkit_format::layout::{PaneKind, PaneNode, Picture};
use lytkit_format::{FixedName, Rgba, TexCoords, Vec3};
use lytkit_render::{Scene, Screen, Target};
use lytkit_runtime::{DarcAccessor, Layout, Resources};
use lytkit_testkit::fixtures;

#[test]
fn structurally_edited_layout_renders() {
    let data = fixtures::all()
        .into_iter()
        .find(|(n, _)| n == "archive_LZ.bin")
        .expect("fixture archive")
        .1;
    let res = Resources::new(DarcAccessor::read(&data).expect("fixture archive reads"));

    let mut file = fixtures::layout();
    for m in file.materials_mut().expect("fixture materials") {
        m.tev_stages.clear();
        m.alpha_compare = None;
    }

    let root_name = file.root_pane().unwrap().pane.name.to_str().into_owned();
    let new_pane = PaneNode::new(lytkit_format::layout::Pane {
        cafe_data: [0; 8],
        flags: 1,
        origin: 4,
        alpha: 255,
        mag_flags: 0,
        name: FixedName::new("AddedPic").unwrap(),
        translate: Vec3::new(0.0, 0.0, 0.0),
        rotate: Vec3::new(0.0, 0.0, 0.0),
        scale: Vec2::new(1.0, 1.0),
        size: Vec2::new(40.0, 40.0),
        kind: PaneKind::Picture(Picture {
            vertex_colors: [Rgba::new(255, 0, 0, 255); 4],
            material: 0,
            reserved: 0,
            tex_coords: vec![TexCoords {
                top_left: Vec2::new(0.0, 0.0),
                top_right: Vec2::new(1.0, 0.0),
                bottom_left: Vec2::new(0.0, 1.0),
                bottom_right: Vec2::new(1.0, 1.0),
            }],
            extra: vec![],
        }),
    });
    file.add_pane(&root_name, None, new_pane).unwrap();
    let bytes = file.write().unwrap();
    let round_tripped = lytkit_format::Layout::read(&bytes).unwrap();

    let mut scene = Scene::new();
    scene.push(
        Layout::new(Arc::new(round_tripped), "edited"),
        &res,
        Vec2::default(),
    );
    let mut target = Target::for_screen(Screen::Top);
    scene.render(&mut target);
    assert!(target.pixels().iter().any(|&b| b != 0));
}
