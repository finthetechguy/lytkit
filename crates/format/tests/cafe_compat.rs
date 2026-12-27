//! Wii U values kept beside the shared types.

use lytkit_format::font::FontBlock;
use lytkit_format::layout::{CafeGroupNode, PaneKind};
use lytkit_format::{Animation, FixedName, Font, Layout};
use lytkit_testkit::fixtures::{CAFE_GROUP, CAFE_PANE, cafe_animation, cafe_font, cafe_layout};

const MATERIAL: &str = "P_LongMaterialName_0000_A";

#[test]
fn layout_keeps_wide_values() {
    for version in [0x0202_0000, 0x0502_0000] {
        let mut file = cafe_layout(version);
        let name = FixedName::new(MATERIAL).unwrap();
        let list = file.cafe_materials_mut().unwrap();
        list.extra[0].name = name;
        list.shared.materials[0].name = FixedName::new(&MATERIAL[..20]).unwrap();
        file.cafe_root_group_mut()
            .unwrap()
            .children
            .push(CafeGroupNode {
                name: FixedName::new(&CAFE_GROUP[..24]).unwrap(),
                ..Default::default()
            });
        file.add_group_member(&CAFE_GROUP[..24], CAFE_PANE).unwrap();
        assert!(file.add_group_member(&CAFE_GROUP[..24], CAFE_PANE).is_err());

        let bytes = file.write().unwrap();
        let mut back = Layout::read(&bytes).unwrap();
        assert_eq!(back.write().unwrap(), bytes);
        assert_eq!(back.material_name(0).unwrap(), MATERIAL);
        assert_eq!(back.material_index(MATERIAL), Some(0));
        assert!(back.material(&MATERIAL[..20]).is_none());
        assert_eq!(back.group_panes(&CAFE_GROUP[..24]).unwrap(), [CAFE_PANE]);
        assert!(back.group_names().iter().any(|n| n == &CAFE_GROUP[..24]));
        for node in back.panes() {
            assert!(matches!(&node.pane.kind, PaneKind::Cafe(c) if c.user == [7; 8]));
        }

        // A changed short name replaces the full name.
        back.material_mut(MATERIAL)
            .unwrap()
            .set_name("M_New")
            .unwrap();
        assert!(
            back.remove_group_member(&CAFE_GROUP[..24], CAFE_PANE)
                .unwrap()
        );
        let removed = back.remove_cafe_group(&CAFE_GROUP[..24]).unwrap();
        assert!(removed.panes.is_empty());
        let again = Layout::read(&back.write().unwrap()).unwrap();
        assert_eq!(again.material_name(0).unwrap(), "M_New");
        assert!(again.group_panes(&CAFE_GROUP[..24]).is_none());
    }
}

#[test]
fn material_edits_keep_records_paired() {
    let mut file = cafe_layout(0x0502_0000);
    let mut material = file.materials()[0].clone();
    material.set_name("M_Added").unwrap();
    let at = usize::from(file.add_material(material).unwrap());
    let list = file.cafe_materials().unwrap();
    assert_eq!(list.extra.len(), list.shared.materials.len());
    file.write().unwrap();
    file.remove_material(at).unwrap();
    let list = file.cafe_materials().unwrap();
    assert_eq!(list.extra.len(), list.shared.materials.len());
    file.materials_mut().unwrap().pop();
    assert!(file.write().is_err(), "an unpaired record");
}

#[test]
fn animation_keeps_full_names() {
    let file = cafe_animation();
    let bytes = file.write().unwrap();
    let mut back = Animation::read(&bytes).unwrap();
    assert_eq!(back.write().unwrap(), bytes);
    assert_eq!(back.group_names()[0], CAFE_GROUP);
    assert_eq!(back.entry_names()[0], CAFE_PANE);
    back.info_mut().unwrap().entries[0].name = FixedName::new("P_New").unwrap();
    assert_eq!(back.entry_names()[0], "P_New");
    back.info_mut().unwrap().entries.pop();
    assert!(back.write().is_err(), "an unpaired name");
}

#[test]
fn font_keeps_wide_metrics() {
    let font = cafe_font();
    let bytes = font.write().unwrap();
    let mut back = Font::read(&bytes).unwrap();
    assert_eq!(back.write().unwrap(), bytes);
    assert_eq!((back.line_feed(), back.baseline()), (Some(300), Some(270)));
    assert_eq!(back.info().unwrap().line_feed, 255);
    for block in &mut back.blocks {
        if let FontBlock::CafeInfo(v) = block {
            v.info.line_feed = 20;
        }
    }
    assert_eq!(back.line_feed(), Some(20));
}

#[test]
fn text_at_an_odd_offset_is_stable() {
    let mut file = cafe_layout(0x0502_0000);
    let node = file.pane_mut("T_Text").unwrap();
    let PaneKind::Cafe(c) = &mut node.pane.kind else {
        panic!("Wii U pane");
    };
    c.text.as_mut().unwrap().settings = vec![0; 29];
    node.pane.set_text("odd").unwrap();
    let first = Layout::read(&file.write().unwrap()).unwrap();
    let bytes = first.write().unwrap();
    assert_eq!(Layout::read(&bytes).unwrap().write().unwrap(), bytes);
}
