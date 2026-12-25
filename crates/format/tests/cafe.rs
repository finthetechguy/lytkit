use lytkit_format::{Animation, Layout, Texture};
use lytkit_testkit::{require_corpus, visit_cafe};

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
