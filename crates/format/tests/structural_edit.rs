use lytkit_format::layout::{
    Block, Filter, Group, GroupNode, Layout, LayoutInfo, Material, Materials, NameList, Pane,
    PaneKind, PaneNode, Picture, TexMap, TextBox, Wrap,
};
use lytkit_format::{Endian, FileHeader, FixedName, Rgba, TexCoords, Vec2, Vec3};

fn make_pane(name: &str, kind: PaneKind) -> Pane {
    Pane {
        flags: 1,
        origin: 4,
        alpha: 255,
        mag_flags: 0,
        name: FixedName::new(name).unwrap(),
        translate: Vec3::new(0.0, 0.0, 0.0),
        rotate: Vec3::new(0.0, 0.0, 0.0),
        scale: Vec2::new(1.0, 1.0),
        size: Vec2::new(32.0, 16.0),
        kind,
    }
}

fn make_material(name: &str, texture: u16) -> Material {
    Material {
        name: FixedName::new(name).unwrap(),
        black: Rgba::new(0, 0, 0, 0),
        white: Rgba::WHITE,
        tev_constants: [Rgba::default(); 5],
        tex_maps: vec![TexMap {
            texture,
            wrap_s: Wrap::Clamp,
            wrap_t: Wrap::Clamp,
            min_filter: Filter::Linear,
            mag_filter: Filter::Linear,
            high_bits: [0, 0],
        }],
        tex_srts: vec![],
        tex_coord_gens: vec![],
        tev_stages: vec![],
        alpha_compare: None,
        blend: None,
        blend_alpha: None,
        texture_only: false,
        high_flags: 0,
    }
}

fn make_picture(name: &str, material: u16) -> PaneNode {
    let quad = TexCoords {
        top_left: Vec2::new(0.0, 0.0),
        top_right: Vec2::new(1.0, 0.0),
        bottom_left: Vec2::new(0.0, 1.0),
        bottom_right: Vec2::new(1.0, 1.0),
    };
    PaneNode::new(make_pane(
        name,
        PaneKind::Picture(Picture {
            vertex_colors: [Rgba::WHITE; 4],
            material,
            reserved: 0,
            tex_coords: vec![quad],
            extra: vec![],
        }),
    ))
}

fn make_text(name: &str, material: u16, font: u16) -> PaneNode {
    let mut tb = TextBox {
        buffer_size: 4,
        material,
        font,
        position: 4,
        alignment: 0,
        flags: 0,
        reserved: 0,
        top_color: Rgba::WHITE,
        bottom_color: Rgba::WHITE,
        font_size: Vec2::new(16.0, 16.0),
        char_space: 0.0,
        line_space: 0.0,
        text: vec![],
    };
    tb.set_text("Hi").unwrap();
    PaneNode::new(make_pane(name, PaneKind::Text(tb)))
}

fn base_layout() -> Layout {
    let mut root = PaneNode::new(make_pane("RootPane", PaneKind::Null { extra: vec![] }));
    root.children.push(make_picture("P_A", 0));
    root.children.push(make_picture("P_B", 1));
    root.children.push(make_text("T_0", 1, 1));
    let root_group = GroupNode {
        group: Group {
            name: FixedName::new("RootGroup").unwrap(),
            panes: vec![],
            reserved: 0,
        },
        children: vec![],
    };
    Layout {
        header: FileHeader {
            magic: *b"CLYT",
            endian: Endian::Little,
            version: 0x0202_0000,
            reserved: 0,
            extra: vec![],
        },
        blocks: vec![
            Block::Info(LayoutInfo {
                origin: 0,
                reserved: [0; 3],
                width: 400.0,
                height: 240.0,
                extra: vec![],
            }),
            Block::Textures(NameList {
                names: vec!["t0.bclim".into(), "t1.bclim".into()],
                reserved: 0,
            }),
            Block::Fonts(NameList {
                names: vec!["f0.bcfnt".into(), "f1.bcfnt".into()],
                reserved: 0,
            }),
            Block::Materials(Materials {
                materials: vec![make_material("M_0", 0), make_material("M_1", 1)],
                reserved: 0,
            }),
            Block::Panes(root),
            Block::Groups(root_group),
        ],
    }
}

fn count_magics(bytes: &[u8], magic: &[u8; 4]) -> usize {
    bytes.windows(4).filter(|w| *w == magic).count()
}

#[test]
fn add_remove_reparent_reorder_panes() {
    let mut lyt = base_layout();
    // Duplicate and empty names rejected.
    assert!(
        lyt.add_pane("RootPane", None, make_picture("P_A", 0))
            .is_err()
    );
    assert!(lyt.add_pane("RootPane", None, make_picture("", 0)).is_err());

    lyt.add_pane("RootPane", Some(1), make_picture("P_Mid", 0))
        .unwrap();
    let names: Vec<_> = lyt
        .root_pane()
        .unwrap()
        .children
        .iter()
        .map(|c| c.pane.name.to_str().into_owned())
        .collect();
    assert_eq!(names, ["P_A", "P_Mid", "P_B", "T_0"]);

    lyt.reorder_pane("P_Mid", 0).unwrap();
    assert_eq!(lyt.root_pane().unwrap().children[0].pane.name, "P_Mid");

    // Reparent P_Mid under P_A; now two pas1/pae1 pairs exist.
    lyt.reparent_pane("P_Mid", "P_A", None).unwrap();
    let bytes = lyt.write().unwrap();
    assert_eq!(count_magics(&bytes, b"pas1"), 2);
    assert_eq!(count_magics(&bytes, b"pae1"), 2);
    assert!(lyt.reparent_pane("P_A", "P_Mid", None).is_err());
    assert!(lyt.reparent_pane("RootPane", "P_A", None).is_err());

    // Remove P_Mid; back to one pas1/pae1 pair.
    let removed = lyt.remove_pane("P_Mid").unwrap();
    assert_eq!(removed.pane.name, "P_Mid");
    let bytes2 = lyt.write().unwrap();
    assert_eq!(count_magics(&bytes2, b"pas1"), 1);
    assert_eq!(count_magics(&bytes2, b"pae1"), 1);
    assert!(lyt.remove_pane("RootPane").is_err());
    let back = Layout::read(&bytes2).unwrap();
    assert!(back.pane("P_Mid").is_none());
}

#[test]
fn failed_reparent_keeps_the_layout() {
    let mut lyt = base_layout();
    let before = lyt.clone();
    assert!(lyt.reparent_pane("P_A", "P_B", Some(1)).is_err());
    assert_eq!(lyt, before);

    // The index counts the children without the moved pane.
    let count = lyt.root_pane().unwrap().children.len();
    assert!(lyt.reparent_pane("P_A", "RootPane", Some(count)).is_err());
    assert_eq!(lyt, before);
    lyt.reparent_pane("P_A", "RootPane", Some(count - 1))
        .unwrap();
    let last = lyt.root_pane().unwrap().children.last().unwrap();
    assert_eq!(last.pane.name, "P_A");
}

#[test]
fn add_and_remove_materials_with_index_fixup() {
    let mut lyt = base_layout();
    assert!(lyt.add_material(make_material("M_0", 0)).is_err());
    assert!(lyt.add_material(make_material("", 0)).is_err());
    assert_eq!(lyt.add_material(make_material("M_2", 0)).unwrap(), 2);

    // M_0 is still used by P_A.
    assert!(lyt.remove_material(0).is_err());
    lyt.remove_pane("P_A").unwrap();
    let removed = lyt.remove_material(0).unwrap();
    assert_eq!(removed.name, "M_0");
    // P_B and T_0 shifted from material 1 -> 0.
    assert_eq!(
        lyt.pane("P_B").unwrap().pane.as_picture().unwrap().material,
        0
    );
    assert_eq!(lyt.pane("T_0").unwrap().pane.as_text().unwrap().material, 0);
    let back = Layout::read(&lyt.write().unwrap()).unwrap();
    assert_eq!(back.materials().len(), 2);
}

#[test]
fn add_and_remove_groups_and_members() {
    let mut lyt = base_layout();
    let g = Group {
        name: FixedName::new("G_Test").unwrap(),
        panes: vec![],
        reserved: 0,
    };
    lyt.add_group("RootGroup", g.clone()).unwrap();
    assert!(lyt.add_group("RootGroup", g).is_err());

    lyt.add_group_member("G_Test", "P_A").unwrap();
    assert!(lyt.add_group_member("G_Test", "P_A").is_err());
    assert!(
        lyt.add_group_member("G_Test", "NameWayTooLongFor16Bytes")
            .is_err()
    );
    assert!(lyt.remove_group_member("G_Test", "P_A").unwrap());
    assert!(!lyt.remove_group_member("G_Test", "P_A").unwrap());

    assert!(lyt.remove_group("RootGroup").is_err());
    let removed = lyt.remove_group("G_Test").unwrap();
    assert_eq!(removed.group.name, "G_Test");
    let back = Layout::read(&lyt.write().unwrap()).unwrap();
    assert!(back.group("G_Test").is_none());
}

#[test]
fn add_and_remove_textures_and_fonts_with_fixup() {
    let mut lyt = base_layout();
    assert!(lyt.add_texture("t0.bclim").is_err());
    assert!(lyt.add_texture("").is_err());
    assert_eq!(lyt.add_texture("t2.bclim").unwrap(), 2);

    assert!(lyt.remove_texture(0).is_err());
    lyt.remove_pane("P_A").unwrap();
    lyt.remove_material(0).unwrap();
    assert_eq!(lyt.remove_texture(0).unwrap(), "t0.bclim");
    assert_eq!(lyt.material("M_1").unwrap().tex_maps[0].texture, 0);

    assert!(lyt.add_font("f0.bcfnt").is_err());
    assert_eq!(lyt.add_font("f2.bcfnt").unwrap(), 2);
    assert!(lyt.remove_font(1).is_err());
    assert_eq!(lyt.remove_font(0).unwrap(), "f0.bcfnt");
    assert_eq!(lyt.pane("T_0").unwrap().pane.as_text().unwrap().font, 0);

    let back = Layout::read(&lyt.write().unwrap()).unwrap();
    assert_eq!(back.textures(), ["t1.bclim", "t2.bclim"]);
    assert_eq!(back.fonts(), ["f1.bcfnt", "f2.bcfnt"]);
}

#[test]
fn part_replacements_keep_their_material_and_font() {
    for depth in 1..=3 {
        check_replacement_indices(depth);
    }
}

fn check_replacement_indices(depth: usize) {
    use lytkit_format::layout::{OwnedOverride, OwnedPart};

    let version = 0x0502_0000;
    let mut file = lytkit_testkit::fixtures::cafe_layout(version);
    let font = file.add_font("extra.bffnt").unwrap();
    let mut replacement = file.pane("T_Text").unwrap().pane.clone();
    let PaneKind::Text(text) = replacement.kind.content_mut() else {
        unreachable!()
    };
    text.font = font;
    text.material = 2;
    let wrap = |replacement: Pane| OwnedPart {
        layout: "label".into(),
        scale: Vec2::new(1., 1.),
        overrides: vec![OwnedOverride {
            name: replacement.name,
            flags: [0; 4],
            pane: Some(replacement),
            user_data: None,
            properties: None,
        }],
    };
    let root = file.root_pane_mut().unwrap();
    root.children.clear();
    for _ in 0..depth {
        let mut parent = root.pane.clone();
        *parent.kind.content_mut() = PaneKind::Part {
            body: wrap(replacement).write(version).unwrap(),
        };
        replacement = parent;
    }
    root.pane = replacement;
    let before = file.write().unwrap();
    assert!(file.remove_material(2).is_err());
    assert!(file.remove_font(1).is_err());
    assert_eq!(file.write().unwrap(), before);

    file.remove_material(1).unwrap();
    file.remove_font(0).unwrap();
    let back = Layout::read(&file.write().unwrap()).unwrap();
    let mut pane = back.root_pane().unwrap().pane.clone();
    for _ in 0..depth {
        let PaneKind::Part { body } = pane.kind.content() else {
            unreachable!()
        };
        let mut read = OwnedPart::read(body, version).unwrap();
        pane = read.overrides[0].pane.take().unwrap();
    }
    let text = pane.as_text().unwrap();
    assert_eq!((text.material, text.font), (1, 0));
    assert_eq!(back.materials()[1].name.to_str(), "T_Text");
    assert_eq!(back.fonts()[0], "extra.bffnt");
}
