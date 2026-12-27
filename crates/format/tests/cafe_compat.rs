//! Wii U values kept beside the shared types.

use lytkit_format::animation::{AnimBlock, CafeAnimInfo, CafeAnimTag};
use lytkit_format::font::{CafeFontInfo, CafeGlyphSheets, FontBlock};
use lytkit_format::layout::{
    Block, CafeGroupNode, CafeMaterial, CafeMaterials, CafePane, CafeText, PaneKind, PaneNode,
};
use lytkit_format::{Animation, Endian, FileHeader, FixedName, Font, Layout};
use lytkit_testkit::fixtures;

const MATERIAL: &str = "P_LongMaterialName_0000_A";
const GROUP: &str = "G_LongGroupName_00_Animated";
const PANE: &str = "P_LongPaneName_00000_B";

fn cafe(header: &mut FileHeader, magic: [u8; 4], version: u32) {
    header.magic = magic;
    header.endian = Endian::Big;
    header.version = version;
}

fn wrap(node: &mut PaneNode) {
    let kind = std::mem::replace(&mut node.pane.kind, PaneKind::Null { extra: vec![] });
    let text = matches!(kind, PaneKind::Text(_)).then(|| CafeText {
        italic: 0.5,
        has_id: false,
        settings: vec![0; 28],
        suffix: vec![],
    });
    let user = [7; 8];
    node.pane.kind = PaneKind::Cafe(Box::new(CafePane { user, kind, text }));
    node.children.iter_mut().for_each(wrap);
}

fn layout(version: u32) -> Layout {
    let mut file = fixtures::layout();
    cafe(&mut file.header, *b"FLYT", version);
    for block in &mut file.blocks {
        *block = match block.clone() {
            Block::Materials(shared) => {
                let extra = shared.materials.iter().map(|m| CafeMaterial {
                    name: FixedName::new(&m.name.to_str()).unwrap(),
                    ..Default::default()
                });
                Block::CafeMaterials(CafeMaterials {
                    extra: extra.collect(),
                    shared,
                })
            }
            Block::Groups(root) => Block::CafeGroups(root.into()),
            Block::Panes(mut root) => {
                wrap(&mut root);
                Block::Panes(root)
            }
            other => other,
        };
    }
    file
}

#[test]
fn layout_keeps_wide_values() {
    for version in [0x0202_0000, 0x0502_0000] {
        let mut file = layout(version);
        let name = FixedName::new(MATERIAL).unwrap();
        let list = file.cafe_materials_mut().unwrap();
        list.extra[0].name = name;
        list.shared.materials[0].name = FixedName::new(&MATERIAL[..20]).unwrap();
        file.cafe_root_group_mut()
            .unwrap()
            .children
            .push(CafeGroupNode {
                name: FixedName::new(&GROUP[..24]).unwrap(),
                ..Default::default()
            });
        file.add_group_member(&GROUP[..24], PANE).unwrap();
        assert!(file.add_group_member(&GROUP[..24], PANE).is_err());

        let bytes = file.write().unwrap();
        let mut back = Layout::read(&bytes).unwrap();
        assert_eq!(back.write().unwrap(), bytes);
        assert_eq!(back.material_name(0).unwrap(), MATERIAL);
        assert_eq!(back.material_index(MATERIAL), Some(0));
        assert!(back.material(&MATERIAL[..20]).is_none());
        assert_eq!(back.group_panes(&GROUP[..24]).unwrap(), [PANE]);
        assert!(back.group_names().iter().any(|n| n == &GROUP[..24]));
        for node in back.panes() {
            assert!(matches!(&node.pane.kind, PaneKind::Cafe(c) if c.user == [7; 8]));
        }

        // A changed short name replaces the full name.
        back.material_mut(MATERIAL)
            .unwrap()
            .set_name("M_New")
            .unwrap();
        assert!(back.remove_group_member(&GROUP[..24], PANE).unwrap());
        let removed = back.remove_cafe_group(&GROUP[..24]).unwrap();
        assert!(removed.panes.is_empty());
        let again = Layout::read(&back.write().unwrap()).unwrap();
        assert_eq!(again.material_name(0).unwrap(), "M_New");
        assert!(again.group_panes(&GROUP[..24]).is_none());
    }
}

#[test]
fn material_edits_keep_records_paired() {
    let mut file = layout(0x0502_0000);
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
    let mut file = fixtures::animation();
    cafe(&mut file.header, *b"FLAN", 0x0502_0000);
    for block in &mut file.blocks {
        *block = match block.clone() {
            AnimBlock::Tag(tag) => {
                let mut names: Vec<FixedName<32>> = tag
                    .groups
                    .iter()
                    .map(|g| FixedName::new(&g.name.to_str()).unwrap())
                    .collect();
                let mut tag = tag;
                names[0] = FixedName::new(GROUP).unwrap();
                tag.groups[0].name = FixedName::new(&GROUP[..16]).unwrap();
                AnimBlock::CafeTag(CafeAnimTag { tag, names })
            }
            AnimBlock::Info(info) => {
                let mut names: Vec<FixedName<28>> = info
                    .entries
                    .iter()
                    .map(|e| FixedName::new(&e.name.to_str()).unwrap())
                    .collect();
                let mut info = info;
                names[0] = FixedName::new(PANE).unwrap();
                info.entries[0].name = FixedName::new(&PANE[..20]).unwrap();
                AnimBlock::CafeInfo(CafeAnimInfo { info, names })
            }
            other => other,
        };
    }
    let bytes = file.write().unwrap();
    let mut back = Animation::read(&bytes).unwrap();
    assert_eq!(back.write().unwrap(), bytes);
    assert_eq!(back.group_names()[0], GROUP);
    assert_eq!(back.entry_names()[0], PANE);
    back.info_mut().unwrap().entries[0].name = FixedName::new("P_New").unwrap();
    assert_eq!(back.entry_names()[0], "P_New");
    back.info_mut().unwrap().entries.pop();
    assert!(back.write().is_err(), "an unpaired name");
}

#[test]
fn font_keeps_wide_metrics() {
    let mut font = fixtures::font();
    cafe(&mut font.header, *b"FFNT", 0x0300_0000);
    for block in &mut font.blocks {
        *block = match block.clone() {
            FontBlock::Info(mut info) => {
                info.line_feed = 255;
                FontBlock::CafeInfo(CafeFontInfo {
                    info,
                    line_feed: 300,
                })
            }
            FontBlock::Glyphs(mut sheets) => {
                sheets.baseline = 255;
                FontBlock::CafeGlyphs(CafeGlyphSheets {
                    sheets,
                    baseline: 270,
                    alignment: 8192,
                })
            }
            other => other,
        };
    }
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
    let mut file = layout(0x0502_0000);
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
