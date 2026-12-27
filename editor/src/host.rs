//! Files from outside the editor: dialogs, dropped files and files on disk.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;
use lytkit_format::TextureFormat;

/// A file that was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedFile {
    /// The file name.
    pub name: String,
    /// Where the file is on disk. A browser does not tell.
    pub path: Option<PathBuf>,
    /// The contents.
    pub data: Vec<u8>,
}

/// An archive to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Save {
    /// The new file. Without a path, the user chooses where it goes.
    pub file: OpenedFile,
    /// What the file on disk should still hold. Without this, any file is replaced.
    pub expected: Option<Arc<[u8]>>,
    /// Names the archive and the state of its edits.
    pub ticket: Ticket,
}

/// Names an open archive and the state of its edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    pub(crate) document: u64,
    pub(crate) state: u64,
}

/// What a chosen file is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// A PNG image that replaces a texture.
    Texture {
        /// Counts the opened archives, to find the one that the texture is in.
        document: u64,
        /// The path of the texture.
        path: String,
        /// The new format, if it changes.
        format: Option<TextureFormat>,
    },
    /// The font of the console, for the settings.
    SystemFont,
    /// An archive or a font that layouts use, for the settings.
    Shared,
}

/// The answer to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// An archive to edit.
    Opened(OpenedFile),
    /// A file for another purpose.
    Imported(OpenedFile, Wanted),
    /// A file that is not the archive was written. Holds its name.
    Exported(String),
    /// An archive was written.
    Saved(OpenedFile, Ticket),
    /// Nothing was written, since the file on disk is not the expected one.
    Conflict(Save),
    /// The user chose no place to save to.
    Cancelled,
    /// A file could not be read or written.
    Failed(String),
}

/// Sends replies to the editor from any thread, and wakes the editor up.
#[derive(Debug, Clone)]
pub struct Replies {
    sender: Sender<Reply>,
    context: egui::Context,
}

impl Replies {
    /// A sender for the editor in `context`, and the end that the editor reads.
    pub fn new(context: egui::Context) -> (Replies, Receiver<Reply>) {
        let (sender, receiver) = channel();
        (Replies { sender, context }, receiver)
    }

    /// Sends a reply. Does nothing if the editor was closed.
    pub fn send(&self, reply: Reply) {
        if self.sender.send(reply).is_ok() {
            self.context.request_repaint();
        }
    }
}

/// What the editor asks of the system it runs on.
pub trait Host {
    /// Lets the user choose an archive to edit.
    fn open(&mut self, replies: Replies);

    /// Writes an archive, and lets the user choose where if it has no path.
    fn save(&mut self, save: Save, replies: Replies);

    /// Lets the user choose a file for another purpose.
    fn import(&mut self, wanted: Wanted, replies: Replies);

    /// Lets the user choose where to write a file that is not the archive.
    fn export(&mut self, file: OpenedFile, replies: Replies);

    /// Learns whether the archive has changes that are not saved.
    fn set_changed(&mut self, changed: bool) {
        let _ = changed;
    }
}

/// The dialogs of the desktop or the browser.
#[derive(Debug, Default)]
pub struct SystemHost;

impl Host for SystemHost {
    fn open(&mut self, replies: Replies) {
        // The dialog has to be made on the main thread, but not waited for there.
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("Layout archives", ARCHIVES)
            .add_filter("All files", &["*"]);
        pick(dialog, replies, Reply::Opened);
    }

    fn import(&mut self, wanted: Wanted, replies: Replies) {
        let dialog = match wanted {
            Wanted::Texture { .. } => {
                rfd::AsyncFileDialog::new().add_filter("PNG images", &["png"])
            }
            // Fonts can be compressed and have any ending.
            Wanted::SystemFont | Wanted::Shared => rfd::AsyncFileDialog::new(),
        };
        pick(dialog, replies, |file| Reply::Imported(file, wanted));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export(&mut self, file: OpenedFile, replies: Replies) {
        let dialog = rfd::AsyncFileDialog::new()
            .set_file_name(&file.name)
            .save_file();
        run(async move {
            let Some(target) = dialog.await else {
                return;
            };
            replies.send(export(target.path().to_path_buf(), &file.data));
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save(&mut self, mut save: Save, replies: Replies) {
        if save.file.path.is_some() {
            replies.send(write(save));
            return;
        }
        let dialog = rfd::AsyncFileDialog::new()
            .set_file_name(&save.file.name)
            .save_file();
        run(async move {
            let Some(target) = dialog.await else {
                replies.send(Reply::Cancelled);
                return;
            };
            // The dialog asked before it replaced a file.
            save.file.name = target.file_name();
            save.file.path = Some(target.path().to_path_buf());
            save.expected = None;
            replies.send(write(save));
        });
    }

    #[cfg(target_arch = "wasm32")]
    fn save(&mut self, save: Save, replies: Replies) {
        replies.send(match download(&save.file) {
            Ok(()) => Reply::Saved(save.file, save.ticket),
            Err(error) => Reply::Failed(error),
        });
    }

    #[cfg(target_arch = "wasm32")]
    fn export(&mut self, file: OpenedFile, replies: Replies) {
        replies.send(match download(&file) {
            Ok(()) => Reply::Exported(file.name),
            Err(error) => Reply::Failed(error),
        });
    }

    /// Lets the browser ask before the page is left.
    #[cfg(target_arch = "wasm32")]
    fn set_changed(&mut self, changed: bool) {
        let page = web_sys::window().and_then(|window| window.document());
        if let Some(root) = page.and_then(|page| page.document_element()) {
            let _ = root.toggle_attribute_with_force("data-changed", changed);
        }
    }
}

/// Hands a file to the browser as a download.
#[cfg(target_arch = "wasm32")]
fn download(file: &OpenedFile) -> Result<(), String> {
    use web_sys::js_sys::{Array, Uint8Array};
    use web_sys::wasm_bindgen::{JsCast, JsValue};
    let start = || -> Result<(), JsValue> {
        let parts = Array::of1(&Uint8Array::from(&*file.data));
        let blob = web_sys::Blob::new_with_u8_array_sequence(&parts)?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)?;
        let page = web_sys::window().and_then(|window| window.document());
        let link = page.ok_or("no page")?.create_element("a")?;
        let link: web_sys::HtmlAnchorElement = link.dyn_into()?;
        link.set_href(&url);
        link.set_download(&file.name);
        link.click();
        web_sys::Url::revoke_object_url(&url)
    };
    start().map_err(|error| format!("{}: {error:?}", file.name))
}

/// Shows a dialog to choose a file, and sends the reply for that file.
fn pick(
    dialog: rfd::AsyncFileDialog,
    replies: Replies,
    reply: impl FnOnce(OpenedFile) -> Reply + Send + 'static,
) {
    let dialog = dialog.pick_file();
    run(async move {
        let Some(file) = dialog.await else {
            return;
        };
        let name = file.file_name();
        #[cfg(not(target_arch = "wasm32"))]
        let opened = read_file(file.path().to_path_buf(), name);
        #[cfg(target_arch = "wasm32")]
        let opened = Ok(OpenedFile {
            name,
            path: None,
            data: file.read().await,
        });
        replies.send(opened.map_or_else(Reply::Failed, reply));
    });
}

const ARCHIVES: &[&str] = &["arc", "darc", "bin", "lz", "szs", "sarc", "lyarc", "pack"];

/// Reads a dropped file and sends it as an archive to open.
pub(crate) fn read_dropped(file: egui::DroppedFileHandle, replies: Replies) {
    let name = |file: &egui::DroppedFileHandle| {
        let name = file.path().file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = Some(file.path().to_path_buf());
        let name = name(&file);
        replies.send(match file.bytes() {
            Ok(data) => Reply::Opened(OpenedFile { name, path, data }),
            Err(error) => Reply::Failed(format!("{name}: {error}")),
        });
    }
    #[cfg(target_arch = "wasm32")]
    run(async move {
        let name = name(&file);
        let read = file.bytes_async().await;
        replies.send(match read {
            Ok(data) => Reply::Opened(OpenedFile {
                name,
                path: None,
                data,
            }),
            Err(error) => Reply::Failed(format!("{name}: {error}")),
        });
    });
}

/// Reads an archive from disk.
#[cfg(not(target_arch = "wasm32"))]
pub fn read(path: PathBuf, name: String) -> Reply {
    read_file(path, name).map_or_else(Reply::Failed, Reply::Opened)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_file(path: PathBuf, name: String) -> Result<OpenedFile, String> {
    match std::fs::read(&path) {
        Ok(data) => Ok(OpenedFile {
            name,
            path: Some(path),
            data,
        }),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Writes a file that is not the archive.
#[cfg(not(target_arch = "wasm32"))]
pub fn export(path: PathBuf, data: &[u8]) -> Reply {
    match replace(&path, data) {
        Ok(()) => {
            let name = path.file_name().unwrap_or_default();
            Reply::Exported(name.to_string_lossy().into_owned())
        }
        Err(error) => Reply::Failed(format!("{}: {error}", path.display())),
    }
}

/// Writes an archive to its path, unless the file there is not the expected one.
#[cfg(not(target_arch = "wasm32"))]
pub fn write(save: Save) -> Reply {
    let Some(path) = &save.file.path else {
        return Reply::Failed(format!("{}: no path to save to", save.file.name));
    };
    if let Some(expected) = &save.expected {
        match std::fs::read(path) {
            Ok(data) if data != **expected => return Reply::Conflict(save),
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Reply::Failed(format!("{}: {error}", path.display()));
            }
            _ => {}
        }
    }
    match replace(path, &save.file.data) {
        Ok(()) => Reply::Saved(save.file, save.ticket),
        Err(error) => Reply::Failed(format!("{}: {error}", path.display())),
    }
}

/// Replaces a file in one step, so that a failure leaves the old file as it was.
#[cfg(not(target_arch = "wasm32"))]
fn replace(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::{Error, Write};
    // A link stays a link, and the file that it names is replaced.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = path
        .file_name()
        .ok_or_else(|| Error::other("not a file name"))?;
    let mut temporary = std::ffi::OsString::from(".");
    temporary.push(name);
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(temporary);
    let mut file = std::fs::File::create_new(&temporary)?;
    let written = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        if std::fs::read(&temporary)? != data {
            return Err(Error::other(
                "the written file does not hold the saved data",
            ));
        }
        if let Ok(old) = std::fs::metadata(&path) {
            std::fs::set_permissions(&temporary, old.permissions())?;
        }
        std::fs::rename(&temporary, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

#[cfg(not(target_arch = "wasm32"))]
fn run(task: impl Future<Output = ()> + Send + 'static) {
    std::thread::spawn(move || pollster::block_on(task));
}

#[cfg(target_arch = "wasm32")]
fn run(task: impl Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(task);
}
