//! Settings that stay when the editor is closed, and the list of problems.

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::*;
use eframe::{App, Storage};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lytkit_archive::Darc;
use lytkit_editor::Editor;
use lytkit_session::{FileKind, Session};
use lytkit_testkit::fixtures;

/// What the desktop writes to disk when the editor is closed.
#[derive(Default)]
struct Memory(HashMap<String, String>);

impl Storage for Memory {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.into(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {}
}

fn close(mut harness: Harness<'_, Editor>) -> Memory {
    let mut memory = Memory::default();
    harness.state_mut().save(&mut memory);
    memory
}

/// Starts the editor again with the settings of the last time.
fn restart(memory: &Memory, archive: &Path) -> Harness<'static, Editor> {
    let mut harness = start_with(FakeHost::default());
    harness.state_mut().restore(memory);
    open_file(&mut harness, archive);
    harness
}

fn open_file(harness: &mut Harness<'_, Editor>, path: &Path) {
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    let reply = lytkit_editor::host::read(path.into(), name);
    harness.state().replies().send(reply);
    run(harness);
}

/// An archive with only a layout, an archive with its textures, and the font of the console.
fn split(folder: &Folder) -> [PathBuf; 3] {
    let mut session = Session::open(&fixtures::visible_archive()).unwrap();
    session
        .edit(LAYOUT, "Font", |layout| {
            for block in &mut layout.blocks {
                if let lytkit_format::layout::Block::Fonts(fonts) = block {
                    fonts.names = vec!["cbf_std.bcfnt".into()];
                }
            }
            Ok(())
        })
        .unwrap();
    let (mut own, mut textures, mut font) = (Darc::new(), Darc::new(), Vec::new());
    for (path, file) in session.darc().unwrap().files() {
        match FileKind::of(&path) {
            FileKind::Texture => textures.add(&path, file.data.clone()).unwrap(),
            FileKind::Font => font = file.data.clone(),
            _ => own.add(&path, file.data.clone()).unwrap(),
        }
    }
    [
        folder.file("layout.arc", &own.write().unwrap()),
        folder.file("textures.arc", &textures.write().unwrap()),
        folder.file("console font.bin", &font),
    ]
}

fn pixels(harness: &Harness<'_, Editor>) -> Vec<u8> {
    harness.state().frame().unwrap().pixels.clone()
}

fn problems(harness: &Harness<'_, Editor>) -> Vec<String> {
    harness.state().frame().unwrap().problems.clone()
}

#[test]
fn shared_files_survive_a_restart() {
    let folder = Folder::new("restart");
    let [archive, textures, font] = split(&folder);
    let mut harness = start_with(FakeHost {
        files: vec![font.clone(), textures.clone()],
        ..FakeHost::default()
    });
    open_file(&mut harness, &archive);
    let bare = pixels(&harness);
    assert!(problems(&harness).len() > 1);
    assert!(harness.query_by_label("Problems: 0").is_none());
    click(&mut harness, "Settings");
    click(&mut harness, "Choose system font…");
    click(&mut harness, "Add archive or font…");
    assert_eq!(harness.state().error(), None);
    harness.get_by_label("console font.bin");
    harness.get_by_label("textures.arc");
    click(&mut harness, "Close");
    assert_eq!(problems(&harness), [""; 0]);
    let full = pixels(&harness);
    assert!(full != bare);
    let whole = open("visible.arc", fixtures::visible_archive());
    assert!(full == pixels(&whole));
    // The settings are not a change of the archive.
    assert!(!harness.state().document().unwrap().session.is_changed());

    let memory = close(harness);
    let mut harness = restart(&memory, &archive);
    assert_eq!(problems(&harness), [""; 0]);
    assert!(pixels(&harness) == full);

    // Without them, the picture is bare again, also after another restart.
    click(&mut harness, "Settings");
    click(&mut harness, "Remove console font.bin");
    click(&mut harness, "Remove textures.arc");
    click(&mut harness, "Close");
    assert!(pixels(&harness) == bare);
    let harness = restart(&close(harness), &archive);
    assert!(pixels(&harness) == bare);
}

#[test]
fn a_missing_shared_file_stays_in_the_list() {
    let folder = Folder::new("missing");
    let [archive, textures, _] = split(&folder);
    let mut harness = start_with(FakeHost {
        files: vec![textures.clone()],
        ..FakeHost::default()
    });
    click(&mut harness, "Settings");
    click(&mut harness, "Add archive or font…");
    let memory = close(harness);
    let data = fs::read(&textures).unwrap();
    fs::remove_file(&textures).unwrap();
    let mut harness = restart(&memory, &archive);
    let missing = problems(&harness).len();
    click(&mut harness, "Settings");
    harness.get_by_label("Remove textures.arc");
    harness.get_by_label_contains(textures.to_str().unwrap());
    let memory = close(harness);
    // The file is back.
    fs::write(&textures, data).unwrap();
    let harness = restart(&memory, &archive);
    assert!(problems(&harness).len() < missing);
}

#[test]
fn unusable_files_are_refused() {
    let folder = Folder::new("unusable");
    let [archive, textures, font] = split(&folder);
    let empty = folder.file("empty.arc", b"");
    let mut harness = start_with(FakeHost {
        files: vec![archive.clone(), empty, font, textures.clone(), textures],
        ..FakeHost::default()
    });
    click(&mut harness, "Settings");
    // An archive is not a font.
    click(&mut harness, "Choose system font…");
    assert!(harness.state().error().unwrap().contains("layout.arc"));
    assert!(harness.query_by_label("Remove layout.arc").is_none());
    click(&mut harness, "Add archive or font…");
    assert!(harness.state().error().unwrap().contains("empty.arc"));
    assert!(harness.query_by_label("Remove empty.arc").is_none());
    click(&mut harness, "Choose system font…");
    assert_eq!(harness.state().error(), None);
    // The same file twice is one entry.
    click(&mut harness, "Add archive or font…");
    click(&mut harness, "Add archive or font…");
    harness.get_by_label("Remove textures.arc");
}

/// The recent files that would be stored.
fn recent(harness: &mut Harness<'_, Editor>) -> Vec<PathBuf> {
    let mut memory = Memory::default();
    harness.state_mut().save(&mut memory);
    let text = memory.get_string("recent").unwrap();
    text.lines().map(PathBuf::from).collect()
}

#[test]
fn recent_files() {
    let folder = Folder::new("recent");
    let data = fixtures::visible_archive();
    let names = (0..12).map(|i| format!("{i:02}.arc"));
    let files: Vec<PathBuf> = names.map(|n| folder.file(&n, &data)).collect();
    let mut harness = start_with(FakeHost::default());
    click(&mut harness, "File");
    assert!(harness.query_by_label_contains("Open recent").is_none());
    click(&mut harness, "File");
    for file in &files {
        open_file(&mut harness, file);
    }
    let newest: Vec<PathBuf> = files.iter().rev().take(10).cloned().collect();
    assert_eq!(recent(&mut harness), newest);

    // They are still there after a restart, and open from the menu.
    let mut harness = restart(&close(harness), &files[11]);
    let choose = |harness: &mut Harness<'_, Editor>, item: &str| {
        click(harness, "File");
        harness.get_by_label_contains("Open recent").click();
        run(harness);
        click(harness, item);
    };
    choose(&mut harness, files[5].to_str().unwrap());
    assert_eq!(
        harness.state().document().unwrap().path.as_ref(),
        Some(&files[5])
    );
    assert_eq!(
        recent(&mut harness)[..2],
        [files[5].clone(), files[11].clone()]
    );
    assert_eq!(recent(&mut harness).len(), 10);

    // A file that is gone leaves the list.
    fs::remove_file(&files[7]).unwrap();
    choose(&mut harness, files[7].to_str().unwrap());
    assert!(harness.state().error().unwrap().contains("07.arc"));
    assert!(!recent(&mut harness).contains(&files[7]));
    choose(&mut harness, "Clear the list");
    assert!(recent(&mut harness).is_empty());
}

#[test]
fn problems_of_the_archive() {
    let mut session = Session::open(&fixtures::visible_archive()).unwrap();
    let start = session.check(&Default::default()).unwrap().len();
    let mut files = session.darc().unwrap();
    session
        .edit(LAYOUT, "Break", |l| Ok(l.add_texture("gone.bclim")?))
        .unwrap();
    let broken = session.bytes(LAYOUT).unwrap().to_vec();
    files.add("blyt/other.bclyt", broken).unwrap();
    let mut harness = open("visible.arc", files.write().unwrap());
    click(&mut harness, &format!("Problems: {}", start + 1));
    // A click on a problem shows the layout that has it.
    harness
        .get_by_label_contains("texture `gone.bclim`")
        .click();
    run(&mut harness);
    let document = harness.state_mut().document_mut().unwrap();
    assert_eq!(document.layout.as_deref(), Some("blyt/other.bclyt"));
    document
        .session
        .edit("blyt/other.bclyt", "Fix", |l| {
            let index = l.textures().iter().position(|t| t == "gone.bclim");
            Ok(l.remove_texture(index.unwrap())?)
        })
        .unwrap();
    run(&mut harness);
    // The picture of this layout names the same file, but it is not counted twice.
    harness.get_by_label(&format!("Problems: {start}"));
    harness.state_mut().document_mut().unwrap().session.undo();
    run(&mut harness);
    harness.get_by_label(&format!("Problems: {}", start + 1));
    click(&mut harness, "Close problems");
    assert!(harness.query_by_label("Close problems").is_none());
}
