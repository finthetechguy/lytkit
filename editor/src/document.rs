//! The open archive and what is selected in it.

use std::path::PathBuf;
use std::sync::Arc;

use lytkit_format::Layout;
use lytkit_session::{Error, FileKind, Screen, Session};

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
    /// Path of the layout that is shown.
    pub layout: Option<String>,
    /// Name of the selected pane.
    pub pane: Option<String>,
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
            layout: None,
            pane: None,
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
        if self.layout.as_ref() == Some(&path) {
            return;
        }
        if let Ok(layout) = self.session.layout(&path) {
            self.screen = Screen::of(&layout);
        }
        self.layout = Some(path);
        self.pane = None;
    }

    /// Selects a pane, and shows it in the tree.
    pub fn select(&mut self, pane: Option<String>) {
        self.reveal = pane.is_some();
        self.pane = pane;
    }

    /// The layout that is shown, or why it cannot be read.
    pub fn current(&self) -> Option<Result<Arc<Layout>, Error>> {
        Some(self.session.layout(self.layout.as_ref()?))
    }
}
