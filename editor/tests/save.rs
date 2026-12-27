//! Saving to real files, undo, and the questions before changes are lost.

mod common;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use common::*;
use eframe::egui::{self, Key, Modifiers, ViewportCommand, ViewportEvent, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_editor::Editor;
use lytkit_editor::host::{Host, OpenedFile, Replies, Reply, Save, read, write};
use lytkit_session::Session;
use lytkit_testkit::fixtures;

const LAYOUT: &str = "blyt/layout.bclyt";
const SAVE_AS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

/// A folder of its own for each test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Folder {
        let name = format!("lytkit-editor-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Folder(folder)
    }

    fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, data).unwrap();
        path
    }

    fn names(&self) -> Vec<String> {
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

fn load(path: &Path) -> Reply {
    let name = path.file_name().unwrap().to_str().unwrap();
    read(path.to_path_buf(), name.into())
}

/// An editor that has opened a file from disk.
fn open_path(path: &Path, places: Vec<Option<PathBuf>>) -> Harness<'static, Editor> {
    let mut harness = start_with(FakeHost {
        open: vec![load(path)],
        places,
    });
    click(&mut harness, "Open archive");
    harness
}

fn press(harness: &mut Harness<'_, Editor>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    run(harness);
}

fn session<'a>(harness: &'a mut Harness<'_, Editor>) -> &'a mut Session {
    &mut harness.state_mut().document_mut().unwrap().session
}

/// Moves the picture through the session.
fn edit(harness: &mut Harness<'_, Editor>, x: f32) {
    session(harness)
        .edit(LAYOUT, "Position", |layout| {
            layout.pane_mut("P_Picture").unwrap().pane.translate.x = x;
            Ok(())
        })
        .unwrap();
    run(harness);
}

fn saved_x(path: &Path) -> f32 {
    let session = Session::open(&fs::read(path).unwrap()).unwrap();
    let layout = session.layout(LAYOUT).unwrap();
    layout.pane("P_Picture").unwrap().pane.translate.x
}

fn asks(harness: &Harness<'_, Editor>, button: &str) -> bool {
    harness.query_by_label(button).is_some()
}

#[test]
fn saving_without_an_edit_keeps_the_bytes() {
    let folder = Folder::new("same");
    let mut count = 0;
    for (name, data) in fixtures::all() {
        if !name.starts_with("archive") {
            continue;
        }
        count += 1;
        let source = folder.file(&name, &data);
        let copy = folder.0.join(format!("copy-{name}"));
        let mut harness = open_path(&source, vec![Some(copy.clone())]);
        press(&mut harness, Modifiers::COMMAND, Key::S);
        press(&mut harness, SAVE_AS, Key::S);
        assert_eq!(harness.state().error(), None);
        assert!(fs::read(&copy).unwrap() == data, "{name}");
        let document = harness.state().document().unwrap();
        assert_eq!(document.path.as_ref(), Some(&copy));
    }
    assert!(count >= 3);
}

#[test]
fn saving_an_edit_changes_only_its_file() {
    let folder = Folder::new("edit");
    let data = fixtures::visible_archive();
    let path = folder.file("visible.arc", &data);
    let mut harness = open_path(&path, Vec::new());
    edit(&mut harness, 33.0);
    harness.get_by_label("Not saved");
    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert_eq!(harness.state().error(), None);
    assert!(!session(&mut harness).is_changed());
    assert!(harness.query_by_label("Not saved").is_none());

    let new = fs::read(&path).unwrap();
    assert!(new == session(&mut harness).write().unwrap());
    assert_eq!(folder.names(), ["visible.arc"]);
    let (old, new) = (Session::open(&data).unwrap(), Session::open(&new).unwrap());
    assert_eq!(old.files(), new.files());
    for (file, _) in old.files() {
        let same = old.bytes(&file).unwrap() == new.bytes(&file).unwrap();
        assert_eq!(same, file != LAYOUT, "{file}");
    }

    // The next save knows the file that the first one wrote.
    edit(&mut harness, 34.0);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert_eq!(harness.state().error(), None);
    assert_eq!(saved_x(&path), 34.0);

    // Undo after a save leaves an unsaved change.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(session(&mut harness).is_changed());
    press(&mut harness, Modifiers::COMMAND, Key::Y);
    assert!(!session(&mut harness).is_changed());
}

#[test]
fn undo_and_redo_by_key_and_menu() {
    let mut harness = open("visible.arc", fixtures::visible_archive());
    let x = |h: &mut Harness<'_, Editor>| {
        let layout = session(h).layout(LAYOUT).unwrap();
        layout.pane("P_Picture").unwrap().pane.translate.x
    };
    let start = x(&mut harness);
    edit(&mut harness, 1.0);
    edit(&mut harness, 2.0);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(x(&mut harness), 1.0);
    press(&mut harness, SAVE_AS, Key::Z);
    assert_eq!(x(&mut harness), 2.0);
    for (item, value) in [
        ("Undo: Position", 1.0),
        ("Undo: Position", start),
        ("Redo: Position", 1.0),
    ] {
        click(&mut harness, "Edit");
        harness.get_by_label_contains(item).click();
        run(&mut harness);
        assert_eq!(x(&mut harness), value);
    }
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(!session(&mut harness).is_changed());
    // There is nothing more to undo.
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(x(&mut harness), start);
}

#[test]
fn undo_while_typing_does_not_write_the_text_again() {
    let mut harness = open("visible.arc", fixtures::visible_archive());
    click(&mut harness, "P_Picture");
    harness.get_by_label("Position X").click();
    run(&mut harness);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    for digit in ["4", "2"] {
        harness.event(egui::Event::Text(digit.into()));
        run(&mut harness);
    }
    assert!(session(&mut harness).is_changed());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(!session(&mut harness).is_changed());
    click(&mut harness, "T_Text");
    run(&mut harness);
    assert!(!session(&mut harness).is_changed());
}

#[test]
fn a_file_that_changed_on_disk_is_not_replaced_unasked() {
    let folder = Folder::new("conflict");
    let path = folder.file("visible.arc", &fixtures::visible_archive());
    let other = folder.0.join("other.arc");
    let mut harness = open_path(&path, vec![Some(other.clone())]);
    edit(&mut harness, 5.0);
    fs::write(&path, b"someone else").unwrap();

    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(asks(&harness, "Replace the file"));
    click(&mut harness, "Cancel");
    assert!(!asks(&harness, "Replace the file"));
    assert_eq!(fs::read(&path).unwrap(), b"someone else");
    assert!(session(&mut harness).is_changed());

    press(&mut harness, Modifiers::COMMAND, Key::S);
    click(&mut harness, "Save to another file…");
    assert_eq!(fs::read(&path).unwrap(), b"someone else");
    assert_eq!(saved_x(&other), 5.0);
    assert!(!session(&mut harness).is_changed());

    edit(&mut harness, 6.0);
    fs::write(&other, b"someone else").unwrap();
    press(&mut harness, Modifiers::COMMAND, Key::S);
    click(&mut harness, "Replace the file");
    assert_eq!(saved_x(&other), 6.0);
}

#[test]
fn opening_asks_before_changes_are_lost() {
    let folder = Folder::new("open");
    let first = folder.file("first.arc", &fixtures::visible_archive());
    let second = folder.file("second.arc", &fixtures::visible_archive());
    let mut harness = start_with(FakeHost {
        open: vec![load(&first), load(&second), load(&second), load(&first)],
        places: Vec::new(),
    });
    let name = |h: &Harness<'_, Editor>| h.state().document().unwrap().name.clone();
    press(&mut harness, Modifiers::COMMAND, Key::O);
    edit(&mut harness, 7.0);

    press(&mut harness, Modifiers::COMMAND, Key::O);
    click(&mut harness, "Cancel");
    assert_eq!(name(&harness), "first.arc");
    assert!(session(&mut harness).is_changed());

    press(&mut harness, Modifiers::COMMAND, Key::O);
    click(&mut harness, "Save changes");
    assert_eq!(name(&harness), "second.arc");
    assert_eq!(saved_x(&first), 7.0);

    let before = fs::read(&second).unwrap();
    edit(&mut harness, 8.0);
    press(&mut harness, Modifiers::COMMAND, Key::O);
    click(&mut harness, "Discard changes");
    assert_eq!(name(&harness), "first.arc");
    assert!(fs::read(&second).unwrap() == before);
}

/// Asks the window to close, and returns the commands that the editor answers with.
fn close(harness: &mut Harness<'_, Editor>) -> Vec<ViewportCommand> {
    let window = harness.input_mut().viewports.entry(ViewportId::ROOT);
    window.or_default().events.push(ViewportEvent::Close);
    harness.step();
    let commands = commands(harness);
    run(harness);
    commands
}

fn commands(harness: &Harness<'_, Editor>) -> Vec<ViewportCommand> {
    let output = harness.output().viewport_output.get(&ViewportId::ROOT);
    output.map(|o| o.commands.clone()).unwrap_or_default()
}

/// Clicks a button and collects the commands of the frames after it.
fn click_for_commands(harness: &mut Harness<'_, Editor>, label: &str) -> Vec<ViewportCommand> {
    harness.get_by_label(label).click();
    let mut all = Vec::new();
    for _ in 0..10 {
        harness.step();
        all.extend(commands(harness));
    }
    all
}

#[test]
fn closing_asks_before_changes_are_lost() {
    let folder = Folder::new("close");
    let path = folder.file("visible.arc", &fixtures::visible_archive());
    for (button, closes, x) in [
        ("Cancel", false, None),
        ("Discard changes", true, None),
        ("Save changes", true, Some(9.0)),
    ] {
        let mut harness = open_path(&path, Vec::new());
        assert!(!close(&mut harness).contains(&ViewportCommand::CancelClose));
        let old = saved_x(&path);
        edit(&mut harness, 9.0);
        assert!(close(&mut harness).contains(&ViewportCommand::CancelClose));
        let commands = click_for_commands(&mut harness, button);
        assert_eq!(
            commands.contains(&ViewportCommand::Close),
            closes,
            "{button}"
        );
        assert_eq!(saved_x(&path), x.unwrap_or(old));
    }
}

#[test]
fn a_failed_save_keeps_everything() {
    let folder = Folder::new("failed");
    let path = folder.file("visible.arc", &fixtures::visible_archive());
    let gone = folder.0.join("gone").join("visible.arc");
    let mut harness = open_path(&path, vec![Some(gone), None]);
    edit(&mut harness, 3.0);
    let old = fs::read(&path).unwrap();
    press(&mut harness, SAVE_AS, Key::S);
    assert!(harness.state().error().unwrap().contains("gone"));
    let document = harness.state().document().unwrap();
    assert!(document.session.is_changed());
    assert_eq!(document.path.as_ref(), Some(&path));

    // A save that is cancelled does not close the window later.
    click(&mut harness, "Dismiss");
    close(&mut harness);
    harness.state_mut().document_mut().unwrap().path = None;
    let commands = click_for_commands(&mut harness, "Save changes");
    assert!(!commands.contains(&ViewportCommand::Close));
    assert!(session(&mut harness).is_changed());
    assert!(fs::read(&path).unwrap() == old);
    assert_eq!(folder.names(), ["visible.arc"]);
}

type Asked = Rc<RefCell<Vec<(Save, Replies)>>>;

/// Keeps the requests to save, like a dialog that is still open.
struct SlowHost(Reply, Asked);

impl Host for SlowHost {
    fn open(&mut self, replies: Replies) {
        replies.send(self.0.clone());
    }

    fn save(&mut self, save: Save, replies: Replies) {
        self.1.borrow_mut().push((save, replies));
    }
}

#[test]
fn an_edit_during_the_dialog_stays_unsaved() {
    let folder = Folder::new("slow");
    let path = folder.file("visible.arc", &fixtures::visible_archive());
    let asked = Asked::default();
    let host = SlowHost(load(&path), asked.clone());
    let mut harness = Harness::builder()
        .with_max_steps(100)
        .build_eframe(|context| Editor::new(&context.egui_ctx, Box::new(host)));
    click(&mut harness, "Open archive");
    edit(&mut harness, 1.0);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    edit(&mut harness, 2.0);
    let (save, replies) = asked.borrow_mut().remove(0);
    replies.send(write(save));
    run(&mut harness);
    assert_eq!(saved_x(&path), 1.0);
    assert!(session(&mut harness).is_changed());

    press(&mut harness, Modifiers::COMMAND, Key::S);
    let (save, replies) = asked.borrow_mut().remove(0);
    replies.send(write(save));
    run(&mut harness);
    assert_eq!(saved_x(&path), 2.0);
    assert!(!session(&mut harness).is_changed());
}

#[test]
fn larger_files_are_listed() {
    let folder = Folder::new("larger");
    let path = folder.file("visible.arc", &fixtures::visible_archive());
    let mut harness = open_path(&path, Vec::new());
    edit(&mut harness, 1.0);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(harness.query_by_label_contains("are now larger").is_none());
    session(&mut harness)
        .edit(LAYOUT, "Text", |layout| {
            let text = "a much longer text ".repeat(9);
            Ok(layout.pane_mut("T_Text").unwrap().pane.set_text(&text)?)
        })
        .unwrap();
    run(&mut harness);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    harness.get_by_label_contains("are now larger");
    harness.get_by_label_contains(&format!("{LAYOUT}: "));
    assert_eq!(harness.state().error(), None);
}

#[test]
fn a_dropped_file_waits_for_the_answer() {
    let folder = Folder::new("drop");
    let path = folder.file("visible.arc", &fixtures::visible_archive());
    let mut harness = open_path(&path, Vec::new());
    edit(&mut harness, 1.0);
    let replies = harness.state().replies();
    for name in ["b.arc", "c.arc"] {
        replies.send(Reply::Opened(OpenedFile {
            name: name.into(),
            path: None,
            data: fixtures::visible_archive(),
        }));
    }
    run(&mut harness);
    assert_eq!(harness.state().document().unwrap().name, "visible.arc");
    click(&mut harness, "Discard changes");
    assert_eq!(harness.state().document().unwrap().name, "c.arc");
}

#[cfg(unix)]
#[test]
fn links_and_permissions_are_kept() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = Folder::new("link");
    let path = folder.file("visible.arc", &fixtures::visible_archive());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    let link = folder.0.join("link.arc");
    symlink(&path, &link).unwrap();
    let mut harness = open_path(&link, Vec::new());
    edit(&mut harness, 11.0);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(saved_x(&path), 11.0);
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}
