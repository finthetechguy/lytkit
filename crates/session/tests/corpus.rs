//! Pane operations and previews on the layouts of the corpus.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

/// What the threads of [`every_layout_previews_moves_and_saves`] found.
#[derive(Default)]
struct Seen {
    layouts: HashSet<Arc<[u8]>>,
    moved: usize,
    slowest: (Duration, String),
}

#[test]
fn every_layout_previews_moves_and_saves() {
    let dir = require_corpus!();
    let files = files_with_ext(&dir, &["arc", "bin", "sarc", "szs", "lyarc"]);
    let (next, seen) = (AtomicUsize::new(0), Mutex::new(Seen::default()));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut preview = Preview::new();
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let data = fs::read(file).unwrap();
                    let name = file.display().to_string();
                    preview_move_and_save(&mut preview, &name, &data, &seen);
                }
            });
        }
    });
    let seen = seen.into_inner().unwrap();
    let (time, slowest) = seen.slowest;
    println!(
        "{} layouts drawn, {} with a moved pane, slowest {time:?}: {slowest}",
        seen.layouts.len(),
        seen.moved
    );
    assert!(seen.moved > 0);
}

fn preview_move_and_save(preview: &mut Preview, name: &str, data: &[u8], seen: &Mutex<Seen>) {
    let Ok(mut session) = Session::open(data) else {
        return;
    };
    let mut moved = Vec::new();
    for (path, _) in session.files() {
        let new = FileKind::of(&path) == FileKind::Layout
            && (seen.lock().unwrap().layouts).insert(session.bytes(&path).unwrap());
        if !new {
            continue;
        }
        let place = format!("{name} {path}");
        let layout = session.layout(&path).unwrap();
        let screen = Screen::of(&layout);
        let request = |s: &Session| {
            let request = s.request(&path, View::new(screen), &Arc::default());
            request.unwrap()
        };
        let start = Instant::now();
        let frame = preview.draw(&request(&session));
        let time = start.elapsed();
        let (width, height) = screen.size();
        assert_eq!(frame.pixels.len(), width * height * 4, "{place}");
        {
            let mut seen = seen.lock().unwrap();
            if time > seen.slowest.0 {
                seen.slowest = (time, place.clone());
            }
        }
        assert!(preview.place(&request(&session)) == frame.panes, "{place}");

        // A pane right below the root moves by as much as its position changes.
        let Some(pane) = layout.panes().nth(1).map(|n| n.pane.name.to_string()) else {
            continue;
        };
        let changed = session.edit(&path, "Move pane", |layout| {
            let node = layout.pane_mut(&pane).unwrap();
            node.pane.translate.x += 16.0;
            Ok(())
        });
        changed.unwrap_or_else(|error| panic!("{place}: {error}"));
        let panes = preview.place(&request(&session));
        assert!(panes != frame.panes, "{place} {pane}");
        moved.push((path, session.state(), frame.panes));
    }
    if moved.is_empty() {
        return;
    }
    seen.lock().unwrap().moved += moved.len();

    let saved = Session::open(&session.write().unwrap()).unwrap();
    for (path, _) in session.files() {
        let same = saved.bytes(&path).unwrap() == session.bytes(&path).unwrap();
        assert!(same, "{name} {path}");
    }
    let sizes = session.changes().unwrap();
    assert!(
        sizes.iter().all(|f| f.old == Some(f.new)),
        "{name}: {sizes:?}"
    );
    while let Some((path, state, panes)) = moved.pop() {
        assert_eq!(session.state(), state, "{name} {path}");
        session.undo();
        let view = View::new(Screen::of(&session.layout(&path).unwrap()));
        let request = session.request(&path, view, &Arc::default()).unwrap();
        assert!(preview.place(&request) == panes, "{name} {path}");
    }
    assert!(!session.is_changed(), "{name}");
    assert!(session.write().unwrap() == data, "{name}");
}
