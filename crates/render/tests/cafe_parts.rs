//! Cafe part instances, transforms and property overrides.

use lytkit_archive::Sarc;
use lytkit_format::layout::{Block, CafeMaterial, CafeMaterials, PaneKind};
use lytkit_format::{Endian, Layout as File, Rgba, Vec2, Vec3};
use lytkit_render::{Renderer, Target};
use lytkit_runtime::{DarcAccessor, Error, Layout, Resources};
use lytkit_testkit::fixtures;

fn picture(color: Rgba) -> File {
    let mut file = fixtures::layout();
    file.header.magic = *b"FLYT";
    file.header.endian = Endian::Big;
    file.blocks
        .retain(|b| matches!(b, Block::Info(_) | Block::Materials(_) | Block::Panes(_)));
    for block in &mut file.blocks {
        if let Block::Materials(v) = block {
            let mut shared = std::mem::take(v);
            shared.materials.truncate(1);
            shared.materials[0].white = color;
            let extra = vec![CafeMaterial::default()];
            *block = Block::CafeMaterials(CafeMaterials { shared, extra });
        }
    }
    let root = file.root_pane_mut().unwrap();
    root.children.truncate(1);
    root.children[0].children.clear();
    root.pane.origin = 0;
    root.pane.translate = Vec3::default();
    root.pane.rotate = Vec3::default();
    let pane = &mut root.children[0].pane;
    pane.origin = 0;
    pane.translate = Vec3::default();
    pane.rotate = Vec3::default();
    pane.size = Vec2::new(4., 4.);
    let PaneKind::Picture(pic) = &mut pane.kind else {
        unreachable!()
    };
    pic.material = 0;
    pic.vertex_colors = [Rgba::WHITE; 4];
    file
}

fn parent(name: &str, mask: u8) -> File {
    let mut file = picture(Rgba::new(255, 0, 0, 255));
    let bytes = file.write().unwrap();
    let pos = bytes.windows(4).position(|s| s == b"pic1").unwrap();
    let len = u32::from_be_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
    let mut body = vec![0; 52];
    body[0..4].copy_from_slice(&1u32.to_be_bytes());
    body[4..8].copy_from_slice(&2f32.to_be_bytes());
    body[8..12].copy_from_slice(&1f32.to_be_bytes());
    body[12..21].copy_from_slice(b"P_Picture");
    body[37] = mask;
    body.extend_from_slice(name.as_bytes());
    body.push(0);
    body.resize(body.len().next_multiple_of(4), 0);
    let offset = 84 + body.len() as u32;
    body[48..52].copy_from_slice(&offset.to_be_bytes());
    body[40..44].copy_from_slice(&(offset + 52).to_be_bytes());
    let mut common = [0; 52];
    common[8..12].copy_from_slice(&3f32.to_be_bytes());
    body.extend_from_slice(&common);
    body.extend_from_slice(&bytes[pos..pos + len]);
    let pane = &mut file.root_pane_mut().unwrap().children[0].pane;
    pane.kind = PaneKind::Part { body };
    pane.translate.x = 4.;
    file
}

fn resources(files: &[(&str, File)]) -> Resources {
    let mut archive = Sarc::new(Endian::Big);
    for (name, file) in files {
        archive
            .add(&format!("{name}.bflyt"), file.write().unwrap())
            .unwrap();
    }
    Resources::new(DarcAccessor::read(&archive.write().unwrap()).unwrap())
}

#[test]
fn part_draws_with_local_overrides() {
    let res = resources(&[
        ("parent", parent("leaf", 8)),
        ("hidden", parent("leaf.bflyt", 9)),
        ("leaf", picture(Rgba::new(0, 255, 0, 255))),
    ]);
    let mut layout = Layout::create(&res, "parent").unwrap();
    layout.calculate();
    let mut target = Target::new(64, 64);
    Renderer::new(&res).render(&layout, &mut target);
    assert_eq!(target.pixel(42, 32), [255, 0, 0, 255]);
    assert_eq!(target.pixel(39, 32), [255, 0, 0, 255]);
    assert_eq!(target.pixel(37, 32), [0; 4]);
    let hidden = Layout::create(&res, "hidden").unwrap();
    assert!(!hidden.part(1).unwrap().panes()[1].visible);
    let leaf = Layout::create(&res, "leaf").unwrap();
    assert_eq!(leaf.panes()[1].translate.x, 0.);
    assert_eq!(leaf.materials()[0].white, Rgba::new(0, 255, 0, 255));
    layout.panes_mut()[1].visible = false;
    target.clear(Rgba::new(0, 0, 0, 0));
    Renderer::new(&res).render(&layout, &mut target);
    assert_eq!(target.pixel(42, 32), [0; 4]);
}

#[test]
fn nested_parts_and_cycles() {
    let res = resources(&[
        ("a", parent("b", 8)),
        ("b", parent("A", 8)),
        ("top", parent("middle", 8)),
        ("middle", parent("leaf", 8)),
        ("leaf", picture(Rgba::WHITE)),
    ]);
    assert!(matches!(Layout::create(&res, "a"), Err(Error::AttachLoop)));
    let top = Layout::create(&res, "top").unwrap();
    assert_eq!(top.part(1).unwrap().part(1).unwrap().name(), "leaf");
}
