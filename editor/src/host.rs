//! Files from outside the editor: dialogs, dropped files and files on disk.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;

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

/// The answer to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// An archive to edit.
    Opened(OpenedFile),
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
}

/// The dialogs of the desktop or the browser.
#[derive(Debug, Default)]
pub struct SystemHost;

impl Host for SystemHost {
    fn open(&mut self, replies: Replies) {
        // The dialog has to be made on the main thread, but not waited for there.
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("Layout archives", ARCHIVES)
            .add_filter("All files", &["*"])
            .pick_file();
        run(async move {
            let Some(file) = dialog.await else {
                return;
            };
            let name = file.file_name();
            #[cfg(not(target_arch = "wasm32"))]
            replies.send(read(file.path().to_path_buf(), name));
            #[cfg(target_arch = "wasm32")]
            replies.send(Reply::Opened(OpenedFile {
                name,
                path: None,
                data: file.read().await,
            }));
        });
    }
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
    match std::fs::read(&path) {
        Ok(data) => Reply::Opened(OpenedFile {
            name,
            path: Some(path),
            data,
        }),
        Err(error) => Reply::Failed(format!("{}: {error}", path.display())),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run(task: impl Future<Output = ()> + Send + 'static) {
    std::thread::spawn(move || pollster::block_on(task));
}

#[cfg(target_arch = "wasm32")]
fn run(task: impl Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(task);
}
