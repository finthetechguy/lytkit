use lytkit_format::animation::{
    AnimBlock, AnimEntry, AnimInfo, AnimTag, AnimTagCurves, AnimTarget, AnimTrack, HermiteKey,
    Keys, StepKey,
};
use lytkit_format::layout::{
    Block, Filter, Layout, LayoutInfo, Material, Materials, NameList, Pane, PaneKind, PaneNode,
    Picture, TexMap, TexSrt, TextBox, Window, WindowContent, WindowFrame, Wrap,
};
use lytkit_format::{Animation, Endian, FileHeader, FixedName, Rgba, TexCoords, Vec2, Vec3};

fn diff_positions(a: &[u8], b: &[u8]) -> Vec<usize> {
    assert_eq!(
        a.len(),
        b.len(),
        "length changed: {} vs {}",
        a.len(),
        b.len()
    );
    a.iter()
        .zip(b.iter())
        .enumerate()
        .filter_map(|(i, (x, y))| (x != y).then_some(i))
        .collect()
}

fn find_section(data: &[u8], magic: &[u8; 4]) -> usize {
    data.windows(4).position(|w| w == magic).unwrap()
}

fn sample_layout() -> Layout {
    let quad = TexCoords {
        top_left: Vec2::new(0.0, 0.0),
        top_right: Vec2::new(1.0, 0.0),
        bottom_left: Vec2::new(0.0, 1.0),
        bottom_right: Vec2::new(1.0, 1.0),
    };
    let make_pane = |name: &str, kind: PaneKind| Pane {
        cafe_data: [0; 8],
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
    };
    let mut text = TextBox {
        cafe: None,
        buffer_size: 4,
        material: 0,
        font: 0,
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
    text.set_text("Hi").unwrap();
    let mat = Material {
        name: FixedName::new("M_Main").unwrap(),
        black: Rgba::new(0, 0, 0, 0),
        white: Rgba::WHITE,
        tev_constants: [Rgba::new(10, 20, 30, 40); 5],
        tex_maps: vec![TexMap {
            texture: 0,
            wrap_s: Wrap::Clamp,
            wrap_t: Wrap::Clamp,
            min_filter: Filter::Linear,
            mag_filter: Filter::Linear,
            high_bits: [0, 0],
        }],
        tex_srts: vec![TexSrt::IDENTITY],
        tex_coord_gens: vec![],
        tev_stages: vec![],
        alpha_compare: None,
        blend: None,
        blend_alpha: None,
        texture_only: false,
        cafe: None,
        high_flags: 0,
    };
    let mut root = PaneNode::new(make_pane("RootPane", PaneKind::Null { extra: vec![] }));
    root.children.push(PaneNode::new(make_pane(
        "P_Pic",
        PaneKind::Picture(Picture {
            vertex_colors: [Rgba::WHITE; 4],
            material: 0,
            reserved: 0,
            tex_coords: vec![quad],
            extra: vec![],
        }),
    )));
    root.children
        .push(PaneNode::new(make_pane("T_Text", PaneKind::Text(text))));
    root.children.push(PaneNode::new(make_pane(
        "W_Win",
        PaneKind::Window(Window {
            inflation: [0.0; 4],
            flags: 0,
            reserved: [0; 2],
            content: WindowContent {
                vertex_colors: [Rgba::WHITE; 4],
                material: 0,
                reserved: 0,
                tex_coords: vec![quad],
            },
            frames: vec![WindowFrame {
                material: 0,
                flip: 0,
                reserved: 0,
            }],
        }),
    )));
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
                names: vec!["a.bclim".into(), "b.bclim".into()],
                reserved: 0,
            }),
            Block::Fonts(NameList {
                names: vec!["font0.bcfnt".into(), "font1.bcfnt".into()],
                reserved: 0,
            }),
            Block::Materials(Materials {
                materials: vec![mat],
                reserved: 0,
            }),
            Block::Panes(root),
        ],
    }
}

fn sample_anim() -> Animation {
    Animation {
        header: FileHeader {
            magic: *b"CLAN",
            endian: Endian::Little,
            version: 0x0202_0000,
            reserved: 0,
            extra: vec![],
        },
        blocks: vec![
            AnimBlock::Tag(AnimTag {
                order: 0,
                name: "Test".into(),
                groups: vec![],
                start_frame: 0,
                end_frame: 10,
                flags: 0,
                reserved: [0; 3],
            }),
            AnimBlock::Info(AnimInfo {
                frame_size: 10,
                looped: 0,
                reserved: 0,
                textures: vec![],
                entries: vec![AnimEntry {
                    name: FixedName::new("P_Pic").unwrap(),
                    target: AnimTarget::Pane,
                    reserved: [0; 2],
                    tags: vec![
                        AnimTagCurves {
                            magic: *b"CLPA",
                            reserved: [0; 3],
                            tracks: vec![AnimTrack {
                                index: 0,
                                target: 0,
                                reserved: 0,
                                reserved2: 0,
                                keys: Keys::Hermite(vec![HermiteKey {
                                    frame: 0.0,
                                    value: 1.0,
                                    slope: 0.5,
                                }]),
                            }],
                        },
                        AnimTagCurves {
                            magic: *b"CLVI",
                            reserved: [0; 3],
                            tracks: vec![AnimTrack {
                                index: 0,
                                target: 0,
                                reserved: 0,
                                reserved2: 0,
                                keys: Keys::Step(vec![StepKey {
                                    frame: 2.0,
                                    value: 1,
                                    reserved: 0,
                                }]),
                            }],
                        },
                    ],
                }],
            }),
        ],
    }
}

#[test]
fn edit_pane_fields_changes_only_target_bytes() {
    let base = sample_layout();
    let base_bytes = base.write().unwrap();

    let mut edited = base.clone();
    let pane = &mut edited.pane_mut("P_Pic").unwrap().pane;
    pane.set_alpha(128);
    pane.set_visible(false);
    pane.set_translate(Vec3::new(12.5, 0.0, 0.0));
    let out = edited.write().unwrap();
    let diff = diff_positions(&base_bytes, &out);
    let pic_at = find_section(&base_bytes, b"pic1") + 8;
    // flags (+0), alpha (+2), translate.x (+0x1c..0x20)
    assert!(diff.iter().all(|&i| {
        i == pic_at || i == pic_at + 2 || (pic_at + 0x1c..pic_at + 0x20).contains(&i)
    }));
    let back = Layout::read(&out).unwrap();
    let p = &back.pane("P_Pic").unwrap().pane;
    assert_eq!(p.alpha, 128);
    assert!(!p.visible());
    assert_eq!(p.translate.x, 12.5);
}

#[test]
fn edit_vertex_colors_changes_only_color_bytes() {
    let base = sample_layout();
    let base_bytes = base.write().unwrap();

    let mut edited = base.clone();
    let colors = [Rgba::new(1, 2, 3, 4), Rgba::WHITE, Rgba::WHITE, Rgba::WHITE];
    edited
        .pane_mut("P_Pic")
        .unwrap()
        .pane
        .set_vertex_colors(colors)
        .unwrap();
    let out = edited.write().unwrap();
    let diff = diff_positions(&base_bytes, &out);
    let pic_body = find_section(&base_bytes, b"pic1") + 8;
    assert_eq!(
        diff,
        vec![
            pic_body + 0x44,
            pic_body + 0x45,
            pic_body + 0x46,
            pic_body + 0x47
        ]
    );
    let back = Layout::read(&out).unwrap();
    assert_eq!(
        back.pane("P_Pic")
            .unwrap()
            .pane
            .as_picture()
            .unwrap()
            .vertex_colors,
        colors
    );
}

#[test]
fn edit_material_colors_map_and_srt() {
    let base = sample_layout();
    let base_bytes = base.write().unwrap();

    let mut edited = base.clone();
    let mat = edited.material_mut("M_Main").unwrap();
    mat.set_black(Rgba::new(5, 6, 7, 8));
    mat.set_white(Rgba::new(9, 10, 11, 12));
    mat.set_tev_constant(0, Rgba::new(1, 2, 3, 4)).unwrap();
    mat.set_tex_map(
        0,
        TexMap {
            texture: 1,
            wrap_s: Wrap::Repeat,
            wrap_t: Wrap::Clamp,
            min_filter: Filter::Linear,
            mag_filter: Filter::Linear,
            high_bits: [0, 0],
        },
    )
    .unwrap();
    mat.set_tex_srt(
        0,
        TexSrt {
            translate: Vec2::new(0.5, 0.0),
            rotate: 0.0,
            scale: Vec2::new(1.0, 1.0),
        },
    )
    .unwrap();
    let out = edited.write().unwrap();
    let diff = diff_positions(&base_bytes, &out);
    let mat_at = find_section(&base_bytes, b"mat1") + 8 + 8;
    // All diffs must lie inside the single material record.
    let mat_end = mat_at + 0x34 + 4 + 20;
    assert!(diff.iter().all(|&i| i >= mat_at && i < mat_end));

    let back = Layout::read(&out).unwrap();
    let m = back.material("M_Main").unwrap();
    assert_eq!(m.black, Rgba::new(5, 6, 7, 8));
    assert_eq!(m.white, Rgba::new(9, 10, 11, 12));
    assert_eq!(m.tev_constants[0], Rgba::new(1, 2, 3, 4));
    assert_eq!(m.tex_maps[0].texture, 1);
    assert_eq!(m.tex_maps[0].wrap_s, Wrap::Repeat);
    assert_eq!(m.tex_srts[0].translate.x, 0.5);
}

#[test]
fn edit_text_resizes_section_and_grows_buffer_only() {
    let base = sample_layout();
    let base_bytes = base.write().unwrap();
    let txt_at = find_section(&base_bytes, b"txt1");
    let wnd_at = find_section(&base_bytes, b"wnd1");

    let mut edited = base.clone();
    edited
        .pane_mut("T_Text")
        .unwrap()
        .pane
        .set_text("Hello!")
        .unwrap();
    let out = edited.write().unwrap();
    assert!(out.len() > base_bytes.len());
    let delta = out.len() - base_bytes.len();
    // Bytes before txt1 header stay identical except the total file size field at 0x0c..0x10.
    assert_eq!(&out[..0x0c], &base_bytes[..0x0c]);
    assert_eq!(&out[0x10..txt_at], &base_bytes[0x10..txt_at]);
    // Bytes from wnd1 onward shift by delta and stay identical.
    assert_eq!(&out[wnd_at + delta..], &base_bytes[wnd_at..]);

    let back = Layout::read(&out).unwrap();
    let tb = back.pane("T_Text").unwrap().pane.as_text().unwrap();
    assert_eq!(tb.text_string(), "Hello!");
    assert_eq!(tb.buffer_size, 14); // 7 UTF-16 units * 2

    // Shrinking text does not shrink buffer_size.
    let mut shrunk = back.clone();
    shrunk
        .pane_mut("T_Text")
        .unwrap()
        .pane
        .set_text("A")
        .unwrap();
    let tb2 = shrunk.pane("T_Text").unwrap().pane.as_text().unwrap();
    assert_eq!(tb2.text_string(), "A");
    assert_eq!(tb2.buffer_size, 14);
}

#[test]
fn edit_font_index_changes_only_font_bytes() {
    let base = sample_layout();
    let base_bytes = base.write().unwrap();
    let mut edited = base.clone();
    edited.pane_mut("T_Text").unwrap().pane.set_font(1).unwrap();
    let out = edited.write().unwrap();
    let diff = diff_positions(&base_bytes, &out);
    let txt_body = find_section(&base_bytes, b"txt1") + 8;
    assert_eq!(diff, vec![txt_body + 0x4a]);
    let back = Layout::read(&out).unwrap();
    assert_eq!(back.pane("T_Text").unwrap().pane.as_text().unwrap().font, 1);
}

#[test]
fn edit_animation_keyframes() {
    let base = sample_anim();
    let base_bytes = base.write().unwrap();

    let mut edited = base.clone();
    let entry = &mut edited.info_mut().unwrap().entries[0];
    let hermite = &mut entry.tags[0].tracks[0];
    hermite.set_key_frame(0, 1.5).unwrap();
    hermite.set_hermite_value(0, 42.0).unwrap();
    hermite.set_hermite_slope(0, -1.0).unwrap();
    let step = &mut entry.tags[1].tracks[0];
    step.set_key_frame(0, 4.0).unwrap();
    step.set_step_value(0, 0).unwrap();

    let out = edited.write().unwrap();
    let diff = diff_positions(&base_bytes, &out);
    let pai_at = find_section(&base_bytes, b"pai1");
    assert!(diff.iter().all(|&i| i > pai_at));

    let back = Animation::read(&out).unwrap();
    let entry = &back.info().unwrap().entries[0];
    match &entry.tags[0].tracks[0].keys {
        Keys::Hermite(k) => {
            assert_eq!(k[0].frame, 1.5);
            assert_eq!(k[0].value, 42.0);
            assert_eq!(k[0].slope, -1.0);
        }
        _ => panic!("expected Hermite keys"),
    }
    match &entry.tags[1].tracks[0].keys {
        Keys::Step(k) => {
            assert_eq!(k[0].frame, 4.0);
            assert_eq!(k[0].value, 0);
        }
        _ => panic!("expected Step keys"),
    }
}
