use lytkit_format::{Animation, Layout, Texture};
use lytkit_testkit::{fixtures, require_corpus, visit_cafe};

#[test]
fn cafe_identity() {
    let root = require_corpus!().join("wiiu");
    if !root.is_dir() {
        return;
    }
    let mut counts = [0; 3];
    visit_cafe(&root, |data| {
        let written = if data.starts_with(b"FLYT") {
            counts[0] += 1;
            let layout = Layout::read(data).unwrap();
            layout.cafe_control().unwrap();
            for node in layout.panes() {
                node.pane.cafe_part().unwrap();
            }
            layout.write()
        } else if data.starts_with(b"FLAN") {
            counts[1] += 1;
            Animation::read(data).unwrap().write()
        } else if data.len() >= 40 && data[data.len() - 40..].starts_with(b"FLIM") {
            counts[2] += 1;
            let texture = Texture::read(data).unwrap();
            assert!(texture.gx2().is_some());
            texture.write()
        } else {
            return;
        };
        assert!(written.unwrap() == data);
    });
    eprintln!("Cafe layouts, animations and textures {counts:?}");
    assert!(counts.into_iter().all(|n| n > 0));
}

#[test]
fn cafe_control_versions() {
    for version in [0x0202_0000, 0x0303_0000, 0x0400_0000, 0x0502_0000] {
        let data = fixtures::cafe_layout(version).write().unwrap();
        let control = Layout::read(&data).unwrap().cafe_control().unwrap();
        let control = control.unwrap();
        assert_eq!(control.name, "C_Button");
        assert_eq!(control.instance.is_some(), version >= 0x0300_0000);
        assert_eq!(control.panes[0], "P_Picture");
        assert_eq!(control.animations, ["Push"]);
    }
}
