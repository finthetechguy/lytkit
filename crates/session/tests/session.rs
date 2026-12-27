//! Edits, undo and writing on synthetic archives.

use lytkit_archive::Compression;
use lytkit_format::Layout;
use lytkit_session::{Error, FileKind, Session};
use lytkit_testkit::fixtures;

const CTR: (&str, &str) = ("archive_LZ.bin", "blyt/layout.bclyt");
const CAFE: (&str, &str) = ("archive.szs", "blyt/layout_5.bflyt");

fn fixture(name: &str) -> Vec<u8> {
    let files = fixtures::all();
    files.into_iter().find(|(n, _)| n == name).unwrap().1
}

fn move_by(session: &mut Session, path: &str, x: f32) {
    session
        .edit(path, "Move pane", |layout| {
            layout.pane_mut("T_Text").unwrap().pane.translate.x += x;
            Ok(())
        })
        .unwrap();
}

fn x_of(session: &Session, path: &str) -> f32 {
    let layout = session.layout(path).unwrap();
    layout.pane("T_Text").unwrap().pane.translate.x
}

#[test]
fn files_have_kinds() {
    let session = Session::open(&fixture(CTR.0)).unwrap();
    let files = session.files();
    assert!(files.contains(&(CTR.1.into(), FileKind::Layout)));
    for kind in [FileKind::Animation, FileKind::Texture, FileKind::Font] {
        assert!(files.iter().any(|(_, k)| *k == kind), "{kind:?}");
    }
    assert_eq!(FileKind::of("a/B.BFLAN"), FileKind::Animation);
    assert_eq!(FileKind::of("readme"), FileKind::Other);
}

#[test]
fn an_edit_changes_its_own_file() {
    for (name, path) in [CTR, CAFE] {
        let data = fixture(name);
        let mut session = Session::open(&data).unwrap();
        assert_eq!(session.write().unwrap(), data);
        move_by(&mut session, path, 8.0);

        let written = session.write().unwrap();
        assert_eq!(Compression::detect(&written), Compression::detect(&data));
        let back = Session::open(&written).unwrap();
        assert_eq!(back.layout(path).unwrap(), session.layout(path).unwrap());
        for (file, _) in session.files() {
            let same =
                back.bytes(&file).unwrap() == Session::open(&data).unwrap().bytes(&file).unwrap();
            assert_eq!(same, file != path, "{file}");
        }
        let changes = session.changes().unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].path, path);
    }
}

#[test]
fn undo_and_redo_bring_back_equal_contents() {
    for (name, path) in [CTR, CAFE] {
        let data = fixture(name);
        let mut session = Session::open(&data).unwrap();
        let start = x_of(&session, path);
        move_by(&mut session, path, 8.0);
        move_by(&mut session, path, 4.0);
        let end = session.write().unwrap();
        assert_eq!(session.undo_label(), Some("Move pane"));
        assert_eq!(session.redo_label(), None);

        assert_eq!(session.undo().as_deref(), Some("Move pane"));
        assert_eq!(x_of(&session, path), start + 8.0);
        session.undo();
        assert_eq!(session.write().unwrap(), data);
        assert_eq!((session.undo(), session.state()), (None, 0));

        session.redo();
        session.redo();
        assert_eq!(session.redo(), None);
        assert_eq!(session.write().unwrap(), end);

        // A new edit forgets the undone steps.
        session.undo();
        move_by(&mut session, path, 1.0);
        assert_eq!(session.redo_label(), None);
        assert_eq!(x_of(&session, path), start + 9.0);
    }
}

#[test]
fn a_failed_edit_changes_nothing() {
    let data = fixture(CTR.0);
    let mut session = Session::open(&data).unwrap();
    let error = session.edit(CTR.1, "Delete pane", |layout| {
        layout.pane_mut("T_Text").unwrap().pane.alpha = 1;
        Ok(layout.remove_pane("RootPane")?)
    });
    assert_eq!(error.unwrap_err().to_string(), "cannot remove root pane");
    assert!(!session.is_changed());
    assert_eq!(session.undo_label(), None);
    assert_eq!(session.write().unwrap(), data);

    // All files of a change are dropped together.
    let error = session.change("Two files", |change| {
        change.layout_mut(CTR.1)?.remove_pane("T_Text")?;
        change.layout_mut("blyt/none.bclyt").map(|_| ())
    });
    assert!(matches!(error, Err(Error::NoFile(_))));
    assert_eq!(session.write().unwrap(), data);
}

#[test]
fn a_change_that_cannot_be_written_is_refused() {
    let data = fixture(CTR.0);
    let mut session = Session::open(&data).unwrap();
    let error = session.edit(CTR.1, "Break", |layout| {
        layout.header.magic = *b"FLYT";
        layout.header.endian = lytkit_format::Endian::Big;
        Ok(())
    });
    assert!(matches!(error, Err(Error::File { .. })), "{error:?}");
    assert_eq!(session.write().unwrap(), data);
}

#[test]
fn an_edit_with_no_effect_is_no_step() {
    let mut session = Session::open(&fixture(CTR.0)).unwrap();
    move_by(&mut session, CTR.1, 0.0);
    assert_eq!((session.undo_label(), session.is_changed()), (None, false));
    move_by(&mut session, CTR.1, 1.0);
    session.undo();
    move_by(&mut session, CTR.1, 0.0);
    assert_eq!(session.redo_label(), Some("Move pane"));
}

#[test]
fn a_gesture_is_one_step() {
    let mut session = Session::open(&fixture(CTR.0)).unwrap();
    let start = x_of(&session, CTR.1);
    move_by(&mut session, CTR.1, 100.0);
    session.begin_gesture();
    for _ in 0..5 {
        move_by(&mut session, CTR.1, 1.0);
    }
    session.end_gesture();
    move_by(&mut session, CTR.1, 10.0);
    assert_eq!(x_of(&session, CTR.1), start + 115.0);
    session.undo();
    session.undo();
    assert_eq!(x_of(&session, CTR.1), start + 100.0);
    session.redo();
    assert_eq!(x_of(&session, CTR.1), start + 105.0);

    session.begin_gesture();
    move_by(&mut session, CTR.1, 1.0);
    move_by(&mut session, CTR.1, 1.0);
    session.cancel_gesture();
    assert_eq!(x_of(&session, CTR.1), start + 105.0);
    assert_eq!(session.redo_label(), None);

    // A gesture without edits leaves the last step alone.
    session.begin_gesture();
    session.cancel_gesture();
    assert_eq!(x_of(&session, CTR.1), start + 105.0);
}

#[test]
fn saved_state_follows_undo_and_redo() {
    let mut session = Session::open(&fixture(CTR.0)).unwrap();
    move_by(&mut session, CTR.1, 1.0);
    assert!(session.is_changed());
    session.mark_saved();
    assert!(!session.is_changed());
    session.undo();
    assert!(session.is_changed());
    session.redo();
    assert!(!session.is_changed());

    // Other contents at the same depth are not the saved ones.
    session.undo();
    move_by(&mut session, CTR.1, 2.0);
    assert!(session.is_changed());

    // Saving in a gesture keeps the saved contents within reach of undo.
    session.begin_gesture();
    move_by(&mut session, CTR.1, 1.0);
    session.mark_saved();
    move_by(&mut session, CTR.1, 1.0);
    session.end_gesture();
    assert!(session.is_changed());
    session.undo();
    assert!(!session.is_changed());
}

#[test]
fn a_change_sees_its_own_edits() {
    let mut session = Session::open(&fixture(CTR.0)).unwrap();
    let animation = session.files();
    let (animation, _) = animation
        .iter()
        .find(|(_, k)| *k == FileKind::Animation)
        .unwrap();
    session
        .change("Edit two files", |change| {
            change
                .layout_mut(CTR.1)?
                .pane_mut("T_Text")
                .unwrap()
                .pane
                .alpha = 7;
            let read = change.layout(CTR.1)?;
            assert_eq!(read.pane("T_Text").unwrap().pane.alpha, 7);
            assert_eq!(Layout::read(&change.bytes(CTR.1)?).unwrap(), *read);
            let info = change.animation_mut(animation)?.info_mut().unwrap();
            info.textures.push("more.bclim".into());
            Ok(())
        })
        .unwrap();
    assert_eq!(session.changes().unwrap().len(), 2);
    let read = session.animation(animation).unwrap();
    assert!(
        read.info()
            .unwrap()
            .textures
            .iter()
            .any(|t| t == "more.bclim")
    );
    session.undo();
    assert!(session.changes().unwrap().is_empty());
}

#[test]
fn raw_bytes_can_be_set_and_read_as_a_layout() {
    let mut session = Session::open(&fixture(CTR.0)).unwrap();
    let mut layout = (*session.layout(CTR.1).unwrap()).clone();
    layout.pane_mut("T_Text").unwrap().pane.alpha = 9;
    let data = layout.write().unwrap();
    session
        .change("Set", |change| change.set_bytes(CTR.1, data.clone()))
        .unwrap();
    assert_eq!(*session.layout(CTR.1).unwrap(), layout);
    assert_eq!(*session.bytes(CTR.1).unwrap(), *data);
    let missing = session.change("Set", |change| change.set_bytes("no/file", vec![1]));
    assert!(matches!(missing, Err(Error::NoFile(_))));
}

#[test]
fn wrong_files_are_errors() {
    assert!(matches!(Session::open(b"text"), Err(Error::Archive(_))));
    let session = Session::open(&fixture(CTR.0)).unwrap();
    assert!(session.animation(CTR.1).is_err());
    session.layout(CTR.1).unwrap();
    let error = session.animation(CTR.1).unwrap_err().to_string();
    assert!(error.contains("is not an animation"), "{error}");
}
