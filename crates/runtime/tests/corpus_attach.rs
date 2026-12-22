//! Attaching a System Settings button to a page. Skipped unless `LYTKIT_CORPUS` is set.

use std::rc::Rc;

use lytkit_format::Vec2;
use lytkit_runtime::{DarcAccessor, Error, Resources, Stage};
use lytkit_testkit::require_corpus;

#[test]
fn attached_layouts_follow_their_anchor() {
    let root = require_corpus!();
    let load = |name: &str| {
        let data = std::fs::read(root.join("settings").join(name)).expect("archive exists");
        Rc::new(Resources::new(
            DarcAccessor::read(&data).expect("archive reads"),
        ))
    };
    let mut stage = Stage::new();
    let page = stage
        .create(&load("layout_LZ.bin"), "BasicTop_D_00")
        .unwrap();
    let user = stage.create(&load("button_LZ.bin"), "I_User").unwrap();
    assert!(matches!(
        stage.attach_to(user, page, "NoSuchPane"),
        Err(Error::NoPane(_))
    ));
    stage.attach_to(user, page, "N_I_Button_00").unwrap();
    assert_eq!(
        stage.attach_to(page, user, "Null_00"),
        Err(Error::AttachLoop)
    );
    assert_eq!(stage.parent(user), Some(page));

    // The anchor sits at (0, 44) inside a pane at (0, 5).
    stage.calculate(page);
    let matrix = *stage.layout(user).unwrap().root().unwrap().global_matrix();
    let at = matrix.transform_2d(Vec2::default());
    assert!(at.x.abs() < 1e-4 && (at.y - 49.0).abs() < 1e-4, "{at:?}");

    let both = stage.draw_order(page).len();
    assert!(stage.draw_order(user).is_empty());
    let hit = stage
        .layout(user)
        .unwrap()
        .pane_index("Bounding_00")
        .unwrap();
    assert!(stage.is_visible_in_tree(user, hit));
    let null = stage
        .layout_mut(page)
        .unwrap()
        .find_pane_mut("Null_Page")
        .unwrap();
    null.visible = false;
    assert!(!stage.is_visible_in_tree(user, hit));

    let null = stage
        .layout_mut(page)
        .unwrap()
        .find_pane_mut("Null_Page")
        .unwrap();
    null.visible = true;
    stage.detach(user);
    assert!(stage.draw_order(page).len() < both);

    stage.attach_to(user, page, "N_I_Button_00").unwrap();
    stage.remove(page);
    assert_eq!(stage.parent(user), None);
}
