//! Pane operations on every layout of the corpus.

use std::collections::{BTreeMap, HashSet};
use std::fs;

use lytkit_session::{Error, FileKind, NewPane, Session};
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
