//! An open archive.

use std::cell::RefCell;
use std::sync::Arc;

use lytkit_archive::Darc;
use lytkit_build::{Archive, FileSize, Warning};
use lytkit_format::{Animation, Layout, Texture};

use crate::change::encode;
use crate::files::Stored;
use crate::history::{Content, Files, History, Step};
use crate::{Change, Error, Shared};

/// What a file in an archive holds, going by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum FileKind {
    /// A layout.
    Layout,
    /// An animation.
    Animation,
    /// A texture.
    Texture,
    /// A font.
    Font,
    /// Another kind of file.
    Other,
}

impl FileKind {
    /// The kind of a file with this name or path.
    pub fn of(path: &str) -> FileKind {
        let ext = path.rsplit('.').next().unwrap_or_default();
        match ext.to_ascii_lowercase().as_str() {
            "bclyt" | "bflyt" => FileKind::Layout,
            "bclan" | "bflan" => FileKind::Animation,
            "bclim" | "bflim" => FileKind::Texture,
            "bcfnt" | "bffnt" => FileKind::Font,
            _ => FileKind::Other,
        }
    }
}

/// An open archive with its changes and undo steps.
///
/// ```
/// # let files = lytkit_testkit::fixtures::all();
/// # let data = files.iter().find(|(n, _)| n == "archive_LZ.bin").map(|(_, d)| d).unwrap();
/// use lytkit_session::Session;
///
/// // `data` holds the bytes of an archive file.
/// let mut session = Session::open(data)?;
/// session.edit("blyt/layout.bclyt", "Move pane", |layout| {
///     layout.pane_mut("T_Text").expect("the pane exists").pane.translate.x += 8.0;
///     Ok(())
/// })?;
/// assert!(session.is_changed());
///
/// session.undo();
/// assert_eq!(session.write()?, *data);
/// # Ok::<(), lytkit_session::Error>(())
/// ```
#[derive(Debug)]
pub struct Session {
    archive: Archive,
    pub(crate) stored: Arc<Stored>,
    pub(crate) changed: Files,
    history: History,
    // Layouts and animations from the archive that were read before.
    read: RefCell<Files>,
}

impl Session {
    /// Opens an archive file, plain or compressed.
    pub fn open(data: &[u8]) -> Result<Session, Error> {
        let archive = Archive::read(data)?;
        Ok(Session {
            stored: Arc::new(Stored::new(&archive.files)),
            archive,
            changed: Files::new(),
            history: History::default(),
            read: RefCell::default(),
        })
    }

    /// The archive as it was opened, without the changes.
    pub fn archive(&self) -> &Archive {
        &self.archive
    }

    /// The path and kind of every file, in the order of the archive.
    pub fn files(&self) -> Vec<(String, FileKind)> {
        let files = self.archive.files.files().into_iter();
        files
            .map(|(path, _)| {
                let kind = FileKind::of(&path);
                (path, kind)
            })
            .collect()
    }

    /// The current bytes of a file.
    pub fn bytes(&self, path: &str) -> Result<Arc<[u8]>, Error> {
        match self.changed.get(path) {
            Some(content) => encode(path, content),
            None => self.stored(path).cloned(),
        }
    }

    /// The current contents of a layout.
    pub fn layout(&self, path: &str) -> Result<Arc<Layout>, Error> {
        let read = |data: &[u8]| Layout::read(data).map(|l| Content::Layout(Arc::new(l)));
        match self.content(path, read)? {
            Content::Layout(layout) => Ok(layout),
            _ => Err(Error::Refused(format!("`{path}` is not a layout"))),
        }
    }

    /// The current contents of an animation.
    pub fn animation(&self, path: &str) -> Result<Arc<Animation>, Error> {
        let read = |data: &[u8]| Animation::read(data).map(|a| Content::Animation(Arc::new(a)));
        match self.content(path, read)? {
            Content::Animation(animation) => Ok(animation),
            _ => Err(Error::Refused(format!("`{path}` is not an animation"))),
        }
    }

    /// The current contents of a texture.
    pub fn texture(&self, path: &str) -> Result<Texture, Error> {
        Texture::read(&self.bytes(path)?).map_err(|error| Error::File {
            path: path.into(),
            error,
        })
    }

    /// The current files.
    pub fn darc(&self) -> Result<Darc, Error> {
        let mut files = self.archive.files.clone();
        for (path, content) in &self.changed {
            let file = files
                .file_mut(path)
                .ok_or_else(|| Error::NoFile(path.clone()))?;
            file.data = encode(path, content)?.to_vec();
        }
        Ok(files)
    }

    /// Finds broken names and unreadable files, also with the files that layouts share.
    pub fn check(&self, shared: &Shared) -> Result<Vec<Warning>, Error> {
        Ok(lytkit_build::check_with(&self.darc()?, &[&shared.names]))
    }

    /// Changes a layout as one undo step and returns what `edit` returns.
    ///
    /// The session stays as it was if `edit` fails or the result cannot be written.
    pub fn edit<T>(
        &mut self,
        path: &str,
        label: &str,
        edit: impl FnOnce(&mut Layout) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.change(label, |change| edit(change.layout_mut(path)?))
    }

    /// Changes any number of files as one undo step and returns what `edit` returns.
    ///
    /// The session stays as it was if `edit` fails or a result cannot be written. No step is added if
    /// nothing changed.
    pub fn change<T>(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Change<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut change = Change {
            session: self,
            files: Files::new(),
        };
        let out = edit(&mut change)?;
        let mut files = Vec::new();
        for (path, after) in change.files {
            if encode(&path, &after)? != self.bytes(&path)? {
                files.push((path.clone(), self.changed.get(&path).cloned(), after));
            }
        }
        if !files.is_empty() {
            for (path, _, after) in &files {
                self.changed.insert(path.clone(), after.clone());
            }
            self.history.push(label.into(), files);
        }
        Ok(out)
    }

    /// Puts all following edits in one undo step, up to [`Session::end_gesture`].
    pub fn begin_gesture(&mut self) {
        self.history.begin_gesture();
    }

    /// Ends the gesture, so the next edit is a step of its own.
    pub fn end_gesture(&mut self) {
        self.history.end_gesture();
    }

    /// Ends the gesture and takes back its edits.
    pub fn cancel_gesture(&mut self) {
        let Some(start) = self.history.end_gesture() else {
            return;
        };
        if self.history.steps() > start {
            while self.history.steps() > start {
                self.undo();
            }
            self.history.clear_undone();
        }
    }

    /// Takes back the last step and returns its label.
    pub fn undo(&mut self) -> Option<String> {
        let step = self.history.undo()?;
        apply(&mut self.changed, step, |(before, _)| before);
        Some(step.label.clone())
    }

    /// Does the last undone step again and returns its label.
    pub fn redo(&mut self) -> Option<String> {
        let step = self.history.redo()?;
        apply(&mut self.changed, step, |(_, after)| after);
        Some(step.label.clone())
    }

    /// The label of the step that [`Session::undo`] takes back.
    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    /// The label of the step that [`Session::redo`] does again.
    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    /// A number that names the current contents. Undo and redo bring old numbers back.
    pub fn state(&self) -> u64 {
        self.history.state()
    }

    /// True if there are changes since the archive was opened or last marked as saved.
    pub fn is_changed(&self) -> bool {
        !self.history.is_saved()
    }

    /// Marks the current contents as saved.
    pub fn mark_saved(&mut self) {
        self.mark_saved_state(self.state());
    }

    /// Marks the state written by a save that finished after more edits.
    ///
    /// Use the value of [`Session::state`] from the same session when the save began.
    pub fn mark_saved_state(&mut self, state: u64) {
        self.history.mark_saved(state);
    }

    /// Every file that differs from the archive as it was opened, with its old and new size.
    pub fn changes(&self) -> Result<Vec<FileSize>, Error> {
        Ok(self.with_changes()?.changes())
    }

    /// The archive file with the current files, which has the original bytes if nothing changed.
    pub fn write(&self) -> Result<Vec<u8>, Error> {
        Ok(self.with_changes()?.write()?)
    }

    fn with_changes(&self) -> Result<Archive, Error> {
        let mut archive = self.archive.clone();
        archive.files = self.darc()?;
        Ok(archive)
    }

    fn stored(&self, path: &str) -> Result<&Arc<[u8]>, Error> {
        self.stored
            .get(path)
            .ok_or_else(|| Error::NoFile(path.into()))
    }

    fn content(
        &self,
        path: &str,
        read: impl Fn(&[u8]) -> lytkit_format::Result<Content>,
    ) -> Result<Content, Error> {
        let read = |data: &[u8]| {
            read(data).map_err(|error| Error::File {
                path: path.into(),
                error,
            })
        };
        match self.changed.get(path) {
            Some(Content::Bytes(data)) => read(data),
            Some(content) => Ok(content.clone()),
            None => {
                if let Some(content) = self.read.borrow().get(path) {
                    return Ok(content.clone());
                }
                let content = read(self.stored(path)?)?;
                self.read.borrow_mut().insert(path.into(), content.clone());
                Ok(content)
            }
        }
    }
}

fn apply(
    files: &mut Files,
    step: &Step,
    side: impl Fn(&(Option<Content>, Option<Content>)) -> &Option<Content>,
) {
    for (path, contents) in &step.files {
        match side(contents) {
            Some(content) => files.insert(path.clone(), content.clone()),
            None => files.remove(path),
        };
    }
}
