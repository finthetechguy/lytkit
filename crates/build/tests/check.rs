//! Broken names are reported.

use lytkit_archive::{Darc, read_files};
use lytkit_build::{check, check_with};
use lytkit_format::{Animation, FixedName, Layout};
use lytkit_testkit::fixtures;

fn archive() -> Darc {
    let (_, data) = fixtures::all()
        .into_iter()
        .find(|(n, _)| *n == "archive_LZ.bin")
        .unwrap();
    Darc::read_container(&data).unwrap().0
}

fn cafe_archive() -> Darc {
    let files = fixtures::all();
    let (_, data) = files.iter().find(|(n, _)| n == "archive.sarc").unwrap();
    read_files(data).unwrap()
}

fn messages(darc: &Darc) -> Vec<String> {
    check(darc).iter().map(ToString::to_string).collect()
}

fn paths(darc: &Darc, ext: &str) -> Vec<String> {
    darc.files()
        .into_iter()
        .map(|(p, _)| p)
        .filter(|p| p.ends_with(ext))
        .collect()
}

#[test]
fn missing_texture_and_font_names_warn() {
    let mut darc = archive();
    let path = paths(&darc, ".bclyt")[0].clone();
    let mut layout = Layout::read(&darc.file(&path).unwrap().data).unwrap();
    layout.add_texture("no_texture.bclim").unwrap();
    layout.add_font("no_font.bcfnt").unwrap();
    layout.add_font("cbf_std.bcfnt").unwrap();
    darc.replace(&path, layout.write().unwrap()).unwrap();

    let all = messages(&darc);
    for name in ["no_texture.bclim", "no_font.bcfnt"] {
        assert!(all.iter().any(|m| m.contains(name)), "{all:?}");
    }
    assert!(!all.iter().any(|m| m.contains("cbf_std")), "{all:?}");
}

#[test]
fn missing_animation_targets_warn() {
    let mut darc = archive();
    let path = paths(&darc, ".bclan")[0].clone();
    let mut animation = Animation::read(&darc.file(&path).unwrap().data).unwrap();
    let info = animation.info_mut().unwrap();
    info.textures.push("no_pattern.bclim".into());
    info.entries[0].name = FixedName::new("no_pane").unwrap();
    info.entries[0].target = lytkit_format::animation::AnimTarget::Pane;
    darc.replace(&path, animation.write().unwrap()).unwrap();

    let all = messages(&darc);
    for name in ["no_pattern.bclim", "no_pane"] {
        assert!(all.iter().any(|m| m.contains(name)), "{all:?}");
    }
}

#[test]
fn a_file_that_does_not_parse_warns() {
    let mut darc = Darc::new();
    darc.add("blyt/bad.bclyt", vec![1]).unwrap();
    assert_eq!(check(&darc).len(), 1);
}

#[test]
fn a_missing_group_warns() {
    let mut darc = archive();
    let name = paths(&darc, ".bclan")
        .iter()
        .find_map(|p| {
            let animation = Animation::read(&darc.file(p).unwrap().data).unwrap();
            Some(animation.tag()?.groups.first()?.name.to_string())
        })
        .unwrap();
    for path in paths(&darc, ".bclyt") {
        let mut layout = Layout::read(&darc.file(&path).unwrap().data).unwrap();
        if layout.remove_group(&name).is_ok() {
            darc.replace(&path, layout.write().unwrap()).unwrap();
        }
    }
    let all = messages(&darc);
    let expected = format!("group `{name}`");
    assert!(all.iter().any(|m| m.contains(&expected)), "{all:?}");
}

#[test]
fn cafe_names_are_checked() {
    let mut darc = cafe_archive();
    let before = messages(&darc);
    let path = paths(&darc, ".bflyt")[0].clone();
    let mut layout = Layout::read(&darc.file(&path).unwrap().data).unwrap();
    layout.add_texture("no_texture^t.bflim").unwrap();
    layout.add_font("no_font.bffnt").unwrap();
    // This texture is in the archive.
    let known = paths(&darc, ".bflim")[0].clone();
    let known = known.rsplit('/').next().unwrap();
    if !layout.textures().iter().any(|n| n == known) {
        layout.add_texture(known).unwrap();
    }
    darc.replace(&path, layout.write().unwrap()).unwrap();

    let path = paths(&darc, ".bflan")[0].clone();
    let mut animation = Animation::read(&darc.file(&path).unwrap().data).unwrap();
    let info = animation.info_mut().unwrap();
    info.entries[0].name = FixedName::new("no_pane").unwrap();
    info.entries[0].target = lytkit_format::animation::AnimTarget::Pane;
    darc.replace(&path, animation.write().unwrap()).unwrap();

    let all = messages(&darc);
    for name in ["no_texture^t.bflim", "no_font.bffnt", "no_pane"] {
        assert!(!before.iter().any(|m| m.contains(name)), "{before:?}");
        assert!(all.iter().any(|m| m.contains(name)), "{all:?}");
    }
    assert!(!all.iter().any(|m| m.contains(known)), "{all:?}");

    // Shared archives hold the texture and the font, but panes come from the archive itself.
    let mut textures = Darc::new();
    textures.add("timg/No_Texture^t.bflim", vec![0]).unwrap();
    let mut fonts = Darc::new();
    fonts.add("font/no_font.bffnt", vec![0]).unwrap();
    let left = check_with(&darc, &[&textures, &fonts]);
    let left: Vec<_> = left.iter().map(ToString::to_string).collect();
    assert!(left.iter().any(|m| m.contains("no_pane")), "{left:?}");
    for name in ["no_texture", "no_font"] {
        assert!(!left.iter().any(|m| m.contains(name)), "{left:?}");
    }
}

#[test]
fn a_cafe_file_that_does_not_parse_warns() {
    let mut darc = Darc::new();
    darc.add("blyt/bad.bflyt", vec![1]).unwrap();
    darc.add("anim/bad.bflan", vec![1]).unwrap();
    assert_eq!(check(&darc).len(), 2);
}

#[test]
fn cafe_animations_are_checked_by_full_name() {
    let mut darc = cafe_archive();
    let long = [fixtures::CAFE_PANE, fixtures::CAFE_GROUP];
    let all = messages(&darc);
    for name in long {
        let quoted = format!("`{name}`");
        assert!(all.iter().any(|m| m.contains(&quoted)), "{all:?}");
    }
    let path = paths(&darc, ".bflyt")[0].clone();
    let mut layout = Layout::read(&darc.file(&path).unwrap().data).unwrap();
    let pane = &mut layout.pane_mut("P_Picture").unwrap().pane;
    pane.set_name(fixtures::CAFE_PANE).unwrap();
    layout.cafe_root_group_mut().unwrap().children[0].name =
        FixedName::new(fixtures::CAFE_GROUP).unwrap();
    darc.replace(&path, layout.write().unwrap()).unwrap();
    let all = messages(&darc);
    for name in ["P_LongPaneName", "G_LongGroupName"] {
        assert!(!all.iter().any(|m| m.contains(name)), "{all:?}");
    }
}
