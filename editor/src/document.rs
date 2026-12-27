//! The open archive and what is selected in it.

use std::path::PathBuf;
use std::sync::Arc;

use lytkit_format::Layout;
use lytkit_format::layout::{Material, Pane};
use lytkit_session::{Error, FileKind, Screen, Session};

use crate::Player;
use crate::host::OpenedFile;

/// An open archive.
#[derive(Debug)]
pub struct Document {
    /// The archive.
    pub session: Session,
    /// The file name.
    pub name: String,
    /// Where the file is on disk.
    pub path: Option<PathBuf>,
    /// The file as it was last read or written.
    pub(crate) stored: Arc<[u8]>,
    /// Path of the layout that is shown.
    pub layout: Option<String>,
    /// Name of the selected pane.
    pub pane: Option<String>,
    /// Path of the texture that is shown in place of a pane.
    pub texture: Option<String>,
    /// The animations that are shown on the layout.
    pub player: Player,
    /// The screen to draw on.
    pub screen: Screen,
    /// True until the tree has scrolled to the selected pane.
    pub(crate) reveal: bool,
}

impl Document {
    /// Opens an archive and shows its first layout.
    pub fn open(file: OpenedFile) -> Result<Document, Error> {
        let mut document = Document {
            session: Session::open(&file.data)?,
            name: file.name,
            path: file.path,
            stored: file.data.into(),
            layout: None,
            pane: None,
            texture: None,
            player: Player::default(),
            screen: Screen::Top,
            reveal: false,
        };
        if let Some(layout) = document.files(FileKind::Layout).into_iter().next() {
            document.show_layout(layout);
        }
        Ok(document)
    }

    /// The files of one kind.
    pub fn files(&self, kind: FileKind) -> Vec<String> {
        let files = self.session.files().into_iter();
        files.filter(|(_, k)| *k == kind).map(|(p, _)| p).collect()
    }

    /// Shows a layout, on the screen that fits.
    pub fn show_layout(&mut self, path: String) {
        self.texture = None;
        if self.layout.as_ref() == Some(&path) {
            return;
        }
        if let Ok(layout) = self.session.layout(&path) {
            self.screen = Screen::of(&layout);
        }
        self.layout = Some(path);
        self.player = Player::default();
        self.pane = None;
    }

    /// The archive file with all edits, after a check that it opens again.
    pub fn write(&self) -> Result<Vec<u8>, Error> {
        let data = self.session.write()?;
        Session::open(&data)?;
        Ok(data)
    }

    /// The files that are larger than in the archive that was opened.
    pub fn grown(&self) -> Vec<String> {
        let changes = self.session.changes().unwrap_or_default().into_iter();
        let grown = changes.filter(|file| file.old.is_some_and(|old| file.new > old));
        grown.map(|file| file.to_string()).collect()
    }

    /// Selects a pane, and shows it in the tree.
    pub fn select(&mut self, pane: Option<String>) {
        self.reveal = pane.is_some();
        self.pane = pane;
        self.texture = None;
    }

    /// Shows a texture file, and selects no pane.
    pub fn show_texture(&mut self, path: String) {
        self.pane = None;
        self.texture = Some(path);
    }

    /// The selected pane as it is now.
    pub fn selected(&self) -> Option<Pane> {
        let layout = self.current()?.ok()?;
        Some(layout.pane(self.pane.as_ref()?)?.pane.clone())
    }

    /// Replaces the pane of the same name in the layout that is shown.
    pub fn edit_pane(&mut self, label: &str, new: Pane) -> Result<(), String> {
        let Some(path) = &self.layout else {
            return Ok(());
        };
        let edited = self.session.edit(path, label, |layout| {
            let name = new.name.to_string();
            if layout.panes().filter(|n| n.pane.name == new.name).count() > 1 {
                let message = format!("several panes are named `{name}`");
                return Err(Error::Refused(message));
            }
            if let Some(node) = layout.pane_mut(&name) {
                node.pane = new;
            }
            Ok(())
        });
        edited.map_err(|error| error.to_string())
    }

    /// Replaces a material of the layout that is shown.
    pub(crate) fn edit_material(
        &mut self,
        label: &str,
        index: u16,
        new: Material,
    ) -> Result<(), String> {
        let Some(path) = &self.layout else {
            return Ok(());
        };
        let edited = self.session.edit(path, label, |layout| {
            let materials = layout.materials_mut();
            if let Some(material) = materials.and_then(|m| m.get_mut(usize::from(index))) {
                *material = new;
            }
            Ok(())
        });
        edited.map_err(|error| error.to_string())
    }

    /// The layout that is shown, or why it cannot be read.
    pub fn current(&self) -> Option<Result<Arc<Layout>, Error>> {
        Some(self.session.layout(self.layout.as_ref()?))
    }
}
