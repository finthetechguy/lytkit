//! An editor without dialogs, and ways to use it.

#![allow(dead_code, reason = "each test program uses some of these")]

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, Node};
use lytkit_editor::Editor;
use lytkit_editor::host::{Host, OpenedFile, Replies, Reply, Save, Wanted, export, write};
use lytkit_session::{NewPane, Session};
use lytkit_testkit::fixtures;

/// Answers in place of the dialogs, and writes to the disk like the desktop.
#[derive(Default)]
pub(crate) struct FakeHost {
    /// The replies to requests to open a file, in order.
    pub(crate) open: Vec<Reply>,
    /// The places that the user chooses to save to, in order. `None` cancels.
    pub(crate) places: Vec<Option<PathBuf>>,
    /// The image that the user chooses, if any.
    pub(crate) image: Option<Vec<u8>>,
    /// The files that the user chooses for the settings, in order.
    pub(crate) files: Vec<PathBuf>,
    /// What the editor told about unsaved changes, in order.
    pub(crate) told: Rc<RefCell<Vec<bool>>>,
}

impl Host for FakeHost {
    fn open(&mut self, replies: Replies) {
        if !self.open.is_empty() {
            replies.send(self.open.remove(0));
        }
    }

    fn save(&mut self, mut save: Save, replies: Replies) {
        if save.file.path.is_none() {
            let Some(place) = self.places.remove(0) else {
                return replies.send(Reply::Cancelled);
            };
            save.file.name = place.file_name().unwrap().to_str().unwrap().into();
            save.file.path = Some(place);
        }
        replies.send(write(save));
    }

    fn import(&mut self, wanted: Wanted, replies: Replies) {
        if !matches!(wanted, Wanted::Texture { .. }) {
            let path = self.files.remove(0);
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            let data = fs::read(&path).unwrap();
            let path = Some(path);
            return replies.send(Reply::Imported(OpenedFile { name, path, data }, wanted));
        }
        if let Some(data) = &self.image {
            let file = OpenedFile {
                name: "image.png".into(),
                path: None,
                data: data.clone(),
            };
            replies.send(Reply::Imported(file, wanted));
        }
    }

    fn set_changed(&mut self, changed: bool) {
        self.told.borrow_mut().push(changed);
    }

    fn export(&mut self, file: OpenedFile, replies: Replies) {
        if let Some(place) = self.places.remove(0) {
            assert_eq!(place.file_name().unwrap().to_str(), Some(&*file.name));
            replies.send(export(place, &file.data));
        }
    }
}

pub(crate) fn opened(name: &str, data: Vec<u8>) -> Reply {
    Reply::Opened(OpenedFile {
        name: name.into(),
        path: None,
        data,
    })
}

pub(crate) fn fixture(name: &str) -> Vec<u8> {
    let files = fixtures::all();
    files.into_iter().find(|(n, _)| n == name).unwrap().1
}

pub(crate) fn start(open: Vec<Reply>) -> Harness<'static, Editor> {
    start_with(FakeHost {
        open,
        ..FakeHost::default()
    })
}

pub(crate) fn start_with(host: FakeHost) -> Harness<'static, Editor> {
    start_sized(host, egui::vec2(1000.0, 1000.0))
}

pub(crate) fn start_sized(host: FakeHost, size: egui::Vec2) -> Harness<'static, Editor> {
    let mut harness = Harness::builder()
        .with_size(size)
        .with_max_steps(100)
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|context| Editor::new(&context.egui_ctx, Box::new(host)));
    run(&mut harness);
    harness
}

/// Opens an archive whose names can have letters that the test has no font for.
pub(crate) fn open_real(data: Vec<u8>) -> Harness<'static, Editor> {
    let mut harness = start_with(FakeHost {
        open: vec![opened("real.arc", data)],
        ..FakeHost::default()
    });
    let policy = egui::MissingGlyphPolicy::Tofu;
    harness.ctx.set_missing_glyph_policy(policy);
    click(&mut harness, "Open archive");
    harness
}

/// Runs the editor until the picture is ready and nothing moves.
pub(crate) fn run(harness: &mut Harness<'_, Editor>) {
    let start = Instant::now();
    loop {
        harness.run();
        if !harness.state().is_drawing() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "no picture");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A folder of its own for each test, removed at the end.
pub(crate) struct Folder(pub(crate) PathBuf);

impl Folder {
    pub(crate) fn new(test: &str) -> Folder {
        let name = format!("lytkit-editor-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Folder(folder)
    }

    pub(crate) fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, data).unwrap();
        path
    }

    pub(crate) fn names(&self) -> Vec<String> {
        let files = fs::read_dir(&self.0).unwrap();
        let names = files.map(|f| f.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The field with a name, and not the text beside it.
pub(crate) fn field<'a>(harness: &'a Harness<'_, Editor>, label: &'a str) -> Node<'a> {
    let fields = harness.get_all_by_label(label);
    let mut fields = fields.filter(|n| n.accesskit_node().role() != Role::Label);
    let field = fields.next().unwrap_or_else(|| panic!("no field {label}"));
    assert!(fields.next().is_none(), "several fields {label}");
    field
}

/// An editor that has opened one archive through the start page.
pub(crate) fn open(name: &str, data: Vec<u8>) -> Harness<'static, Editor> {
    let mut harness = start(vec![opened(name, data)]);
    click(&mut harness, "Open archive");
    harness
}

pub(crate) fn click(harness: &mut Harness<'_, Editor>, label: &str) {
    harness.get_by_label(label).click();
    run(harness);
}

pub(crate) fn position(harness: &Harness<'_, Editor>, x: f32, y: f32) -> egui::Pos2 {
    harness.state().window_position([x, y]).unwrap()
}

/// Presses and releases a button at a pixel of the picture.
pub(crate) fn click_at(
    harness: &mut Harness<'_, Editor>,
    button: egui::PointerButton,
    x: f32,
    y: f32,
) {
    let pos = position(harness, x, y);
    press_at(harness, pos, button);
}

/// Presses and releases a button at a place in the window.
pub(crate) fn press_at(
    harness: &mut Harness<'_, Editor>,
    pos: egui::Pos2,
    button: egui::PointerButton,
) {
    harness.hover_at(pos);
    harness.run();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
    }
    run(harness);
}

/// Clicks a menu item, whose name ends with its shortcut.
pub(crate) fn click_item(harness: &mut Harness<'_, Editor>, label: &str) {
    harness.get_by_label_contains(label).click();
    run(harness);
}

pub(crate) const LAYOUT: &str = "blyt/layout.bclyt";

/// A layout with two pictures 40 pixels apart, the first one below the null pane `N_Null_00`.
pub(crate) fn pictures() -> Harness<'static, Editor> {
    let mut session = Session::open(&fixtures::visible_archive()).unwrap();
    session
        .edit(LAYOUT, "Clear", |layout| {
            let root = layout.root_pane_mut().unwrap();
            root.children.clear();
            root.pane.translate = Default::default();
            root.pane.rotate = Default::default();
            Ok(())
        })
        .unwrap();
    session.add_pane(LAYOUT, "RootPane", NewPane::Null).unwrap();
    for parent in ["N_Null_00", "RootPane"] {
        session.add_pane(LAYOUT, parent, NewPane::Picture).unwrap();
    }
    session
        .edit(LAYOUT, "Move", |layout| {
            let pane = &mut layout.pane_mut("P_Picture_01").unwrap().pane;
            pane.translate.x = 40.0;
            Ok(())
        })
        .unwrap();
    open("pictures.arc", session.write().unwrap())
}
