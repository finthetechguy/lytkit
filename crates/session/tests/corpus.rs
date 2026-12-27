//! Pane operations and previews on the layouts of the corpus.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::Arc;

use lytkit_format::Vec2;
use lytkit_render::{Scene, Target};
use lytkit_runtime::{DarcAccessor, Layout, Resources};
use lytkit_session::{Error, FileKind, NewPane, Preview, Screen, Session, View};
use lytkit_testkit::{files_with_ext, require_corpus};

type Operation = fn(&mut Session, &str, &str) -> Result<(), Error>;

const OPERATIONS: [(&str, Operation); 6] = [
    ("add picture", |s, path, _| {
        s.add_pane(path, "RootPane", NewPane::Picture).map(drop)
    }),
    ("add text", |s, path, _| {
        s.add_pane(path, "RootPane", NewPane::Text).map(drop)
    }),
    ("duplicate", |s, path, pane| {
        s.duplicate_pane(path, pane).map(drop)
    }),
    ("delete", |s, path, pane| s.delete_pane(path, pane)),
    ("move", |s, path, pane| {
        s.move_pane(path, pane, "RootPane", Some(0))
    }),
    ("rename", |s, path, pane| {
        let animations = s.animations_of(pane);
        s.rename_pane(path, pane, "P_Renamed", &animations)
    }),
];

#[test]
fn operations_on_every_layout() {
    let dir = require_corpus!();
    let exts = ["arc", "bin", "sarc", "szs", "lyarc"];
    let (mut layouts, mut seen) = (0, HashSet::new());
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    for file in files_with_ext(&dir, &exts) {
        let data = fs::read(&file).unwrap();
        let Ok(mut session) = Session::open(&data) else {
            continue;
        };
        let original = session.write().unwrap();
        assert!(original == data, "{}", file.display());
        let paths = session.files().into_iter();
        for (path, _) in paths.filter(|(_, k)| *k == FileKind::Layout) {
            if !seen.insert(session.bytes(&path).unwrap()) {
                continue;
            }
            layouts += 1;
            let layout = session.layout(&path).unwrap();
            // The first and last panes below the root stand for the others.
            let names: Vec<String> = layout.panes().map(|n| n.pane.name.to_string()).collect();
            for pane in [names.get(1), names.last()].into_iter().flatten() {
                for (what, run) in OPERATIONS {
                    let place = format!("{} {path} {pane}: {what}", file.display());
                    let before = session.state();
                    match run(&mut session, &path, pane) {
                        Ok(()) => {
                            for (changed, _) in session.files() {
                                let bytes = session.bytes(&changed).unwrap();
                                match FileKind::of(&changed) {
                                    FileKind::Layout => assert!(
                                        lytkit_format::Layout::read(&bytes).unwrap()
                                            == *session.layout(&changed).unwrap(),
                                        "{place}"
                                    ),
                                    FileKind::Animation => {
                                        session.animation(&changed).unwrap();
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Err(Error::Refused(message)) => {
                            let reason = message.split('`').step_by(2).collect::<Vec<_>>();
                            *refused
                                .entry(format!("{what}: {}", reason.join("…")))
                                .or_default() += 1;
                        }
                        Err(error) => panic!("{place}: {error}"),
                    }
                    if session.state() != before {
                        session.undo();
                    }
                    assert_eq!(session.state(), before, "{place}");
                }
            }
        }
        assert!(session.write().unwrap() == data, "{}", file.display());
    }
    println!("{layouts} layouts, refused: {refused:#?}");
    assert!(layouts > 0);
}

#[test]
fn previews_equal_direct_renders() {
    let dir = require_corpus!();
    let exts = ["arc", "bin", "sarc", "szs", "lyarc"];
    let mut drawn = 0;
    let mut preview = Preview::new();
    // A sample keeps the time short.
    for file in files_with_ext(&dir, &exts).iter().step_by(40) {
        let data = fs::read(file).unwrap();
        let Ok(session) = Session::open(&data) else {
            continue;
        };
        let resources = Resources::new(DarcAccessor::read(&data).unwrap());
        let paths = session.files().into_iter();
        let layouts = paths.filter(|(_, k)| *k == FileKind::Layout);
        for (path, _) in layouts.take(3) {
            let screen = Screen::of(&session.layout(&path).unwrap());
            let request = session.request(&path, View::new(screen), &Arc::default());
            let frame = preview.draw(&request.unwrap());
            let mut scene = Scene::new();
            let layout = Layout::create(&resources, &path).unwrap();
            scene.push(layout, &resources, Vec2::default());
            let mut target = Target::new(frame.width, frame.height);
            scene.render(&mut target);
            assert!(target.pixels() == frame.pixels, "{} {path}", file.display());
            drawn += 1;
        }
    }
    println!("{drawn} layouts drawn");
    assert!(drawn > 0);
}
