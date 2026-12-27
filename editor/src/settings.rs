//! Files that the editor uses besides the open archive, and the archives that were open before.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::{Storage, egui};
use lytkit_session::Shared;

use crate::host::{OpenedFile, Wanted};

const RECENT: usize = 10;

/// The settings, which stay when the editor is closed.
#[derive(Default)]
pub(crate) struct Settings {
    recent: Vec<PathBuf>,
    system_font: Option<Extra>,
    files: Vec<Extra>,
    shared: Arc<Shared>,
    version: u64,
    pub(crate) is_open: bool,
}

/// An archive or a font that layouts use from outside their own archive.
struct Extra {
    file: OpenedFile,
    // False if the file could not be read when the editor started.
    is_read: bool,
    error: Option<String>,
}

impl Extra {
    fn new(file: OpenedFile) -> Extra {
        Extra {
            file,
            is_read: true,
            error: None,
        }
    }
}

impl Settings {
    /// The files for a preview.
    pub(crate) fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Counts the changes of [`Settings::shared`].
    pub(crate) fn version(&self) -> u64 {
        self.version
    }

    /// The archives that were open before, newest first.
    pub(crate) fn recent(&self) -> &[PathBuf] {
        &self.recent
    }

    /// Puts an archive first in the list.
    pub(crate) fn add_recent(&mut self, path: &Path) {
        // The editor can start in another folder next time.
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.forget(&path);
        self.recent.insert(0, path);
        self.recent.truncate(RECENT);
    }

    /// Takes an archive out of the list.
    pub(crate) fn forget(&mut self, path: &Path) {
        self.recent.retain(|recent| recent != path);
    }

    pub(crate) fn forget_all(&mut self) {
        self.recent.clear();
    }

    /// Uses a font as the system font. An unusable file is not kept.
    pub(crate) fn set_system_font(&mut self, file: OpenedFile) -> Result<(), String> {
        let old = self.system_font.replace(Extra::new(file));
        self.load();
        let failed = self.system_font.as_ref().and_then(|e| e.error.clone());
        match failed {
            Some(error) => {
                self.system_font = old;
                self.load();
                Err(error)
            }
            None => Ok(()),
        }
    }

    /// Uses an archive or a font for all layouts. An unusable file is not kept.
    pub(crate) fn add_file(&mut self, file: OpenedFile) -> Result<(), String> {
        let same = |extra: &Extra| match (&extra.file.path, &file.path) {
            (Some(a), Some(b)) => a == b,
            _ => extra.file.name == file.name,
        };
        let old = self.files.iter().position(same);
        let old = old.map(|i| (i, self.files.remove(i)));
        self.files.push(Extra::new(file));
        self.load();
        let failed = self.files.last().and_then(|e| e.error.clone());
        match failed {
            Some(error) => {
                self.files.pop();
                if let Some((i, old)) = old {
                    self.files.insert(i, old);
                }
                self.load();
                Err(error)
            }
            None => Ok(()),
        }
    }

    /// Reads all files again into [`Settings::shared`].
    fn load(&mut self) {
        let mut shared = Shared::new();
        for extra in &mut self.files {
            if extra.is_read {
                let added = shared.add(&extra.file.name, &extra.file.data);
                extra.error = added.err().map(|error| error.to_string());
            }
        }
        if let Some(extra) = &mut self.system_font
            && extra.is_read
        {
            let set = shared.set_system_font(&extra.file.name, &extra.file.data);
            extra.error = set.err().map(|error| error.to_string());
        }
        self.shared = Arc::new(shared);
        self.version += 1;
    }

    /// Stores the paths, one on each line.
    pub(crate) fn store(&self, storage: &mut dyn Storage) {
        let extras = |extras: &mut dyn Iterator<Item = &Extra>| {
            lines(&mut extras.filter_map(|extra| extra.file.path.as_deref()))
        };
        let recent = lines(&mut self.recent.iter().map(PathBuf::as_path));
        storage.set_string("recent", recent);
        storage.set_string("system_font", extras(&mut self.system_font.iter()));
        storage.set_string("shared_files", extras(&mut self.files.iter()));
    }

    /// Reads the paths, and the files that they name.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn restore(&mut self, storage: &dyn Storage) {
        let paths = |key: &str| -> Vec<PathBuf> {
            let text = storage.get_string(key).unwrap_or_default();
            text.lines().map(PathBuf::from).collect()
        };
        let extra = |path: PathBuf| {
            let name = path.file_name().unwrap_or_default();
            let name = name.to_string_lossy().into_owned();
            // A file that is gone stays in the list, since its drive can come back.
            match crate::host::read_file(path.clone(), name.clone()) {
                Ok(file) => Extra::new(file),
                Err(error) => Extra {
                    file: OpenedFile {
                        name,
                        path: Some(path),
                        data: Vec::new(),
                    },
                    is_read: false,
                    error: Some(error),
                },
            }
        };
        self.recent = paths("recent");
        self.system_font = paths("system_font").into_iter().next().map(extra);
        self.files = paths("shared_files").into_iter().map(extra).collect();
        self.load();
    }

    /// Shows the window, and returns the file that the user wants to choose.
    pub(crate) fn show(&mut self, ui: &egui::Ui) -> Option<Wanted> {
        if !self.is_open {
            return None;
        }
        let mut wanted = None;
        let mut changed = false;
        let modal = egui::Modal::new(egui::Id::unique("settings")).show(ui.ctx(), |ui| {
            ui.set_width(460.0);
            ui.heading("Settings");
            ui.add_space(8.0);
            ui.strong("System font");
            ui.label(
                "3DS layouts can use a font that is part of the console. \
                 Without the font file, its text is not shown.",
            );
            changed |= list(ui, &mut self.system_font);
            if ui.button("Choose system font…").clicked() {
                wanted = Some(Wanted::SystemFont);
            }
            ui.add_space(8.0);
            ui.strong("Shared files");
            ui.label("Archives and fonts that layouts use from outside their own archive.");
            let mut files: Vec<_> = self.files.drain(..).map(Some).collect();
            for file in &mut files {
                changed |= list(ui, file);
            }
            self.files = files.into_iter().flatten().collect();
            if ui.button("Add archive or font…").clicked() {
                wanted = Some(Wanted::Shared);
            }
            if cfg!(target_arch = "wasm32") {
                ui.weak("Files stay in this browser tab, and have to be chosen again next time.");
            }
            ui.add_space(8.0);
            ui.button("Close").clicked()
        });
        if changed {
            self.load();
        }
        if modal.inner || modal.should_close() {
            self.is_open = false;
        }
        wanted
    }
}

/// Shows a file, and takes it out if the user removes it.
fn list(ui: &mut egui::Ui, slot: &mut Option<Extra>) -> bool {
    let Some(extra) = slot else {
        return false;
    };
    let mut removed = false;
    ui.horizontal(|ui| {
        let remove = ui.small_button("×");
        crate::fields::name(&remove, &format!("Remove {}", extra.file.name));
        removed = remove.clicked();
        let label = ui.label(&extra.file.name);
        if let Some(path) = &extra.file.path {
            label.on_hover_text(path.display().to_string());
        }
    });
    if let Some(error) = &extra.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if removed {
        *slot = None;
    }
    removed
}

/// Paths that are not plain text are left out.
fn lines(paths: &mut dyn Iterator<Item = &Path>) -> String {
    let paths = paths.filter_map(Path::to_str);
    let paths: Vec<&str> = paths.filter(|path| !path.contains('\n')).collect();
    paths.join("\n")
}
