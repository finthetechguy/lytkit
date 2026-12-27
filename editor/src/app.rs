//! The editor window.

use std::sync::mpsc::Receiver;

use eframe::egui;
use lytkit_session::Frame;

use crate::canvas::Canvas;
use crate::host::{Host, OpenedFile, Replies, Reply, read_dropped};
use crate::properties::Properties;
use crate::{Document, tree};

/// The editor.
pub struct Editor {
    host: Box<dyn Host>,
    replies: Replies,
    received: Receiver<Reply>,
    document: Option<Document>,
    // Counts the opened archives, so that the pictures of one are not used for the next.
    opened: u64,
    canvas: Canvas,
    properties: Properties,
    error: Option<String>,
}

impl Editor {
    /// An editor with no open archive.
    pub fn new(context: &egui::Context, host: Box<dyn Host>) -> Editor {
        let (replies, received) = Replies::new(context.clone());
        Editor {
            host,
            replies,
            received,
            document: None,
            opened: 0,
            canvas: Canvas::new(context),
            properties: Properties::default(),
            error: None,
        }
    }

    /// Where to send files that were asked for elsewhere, like on the command line.
    pub fn replies(&self) -> Replies {
        self.replies.clone()
    }

    /// The open archive.
    pub fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    /// The open archive, for changing.
    pub fn document_mut(&mut self) -> Option<&mut Document> {
        self.document.as_mut()
    }

    /// The last picture of the layout.
    pub fn frame(&self) -> Option<&Frame> {
        self.canvas.frame()
    }

    /// True if a newer picture of the layout is on its way.
    pub fn is_drawing(&self) -> bool {
        self.canvas.is_drawing()
    }

    /// The place in the window of a pixel of the picture.
    pub fn window_position(&self, pixel: [f32; 2]) -> Option<egui::Pos2> {
        self.canvas.window_position(pixel)
    }

    /// The message that is shown.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn open(&mut self, file: OpenedFile) {
        let name = file.name.clone();
        match Document::open(file) {
            Ok(document) => {
                self.document = Some(document);
                self.properties = Properties::default();
                self.opened += 1;
                self.error = None;
            }
            Err(error) => self.error = Some(format!("{name}: {error}")),
        }
    }

    fn receive(&mut self, ui: &egui::Ui) {
        for file in ui.input(|i| i.raw.dropped_files.clone()) {
            read_dropped(file, self.replies.clone());
        }
        while let Ok(reply) = self.received.try_recv() {
            match reply {
                Reply::Opened(file) => self.open(file),
                Reply::Failed(message) => self.error = Some(message),
            }
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("Open…").clicked() {
                    self.host.open(self.replies.clone());
                    ui.close();
                }
            });
            if let Some(document) = &self.document {
                ui.separator();
                ui.label(&document.name);
            }
        });
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive(ui);
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        if let Some(error) = self.error.clone() {
            egui::Panel::bottom("error").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Dismiss").clicked() {
                        self.error = None;
                    }
                    ui.colored_label(ui.visuals().error_fg_color, error);
                });
            });
        }
        let Some(document) = &mut self.document else {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() / 3.0);
                    ui.heading("Open a layout archive, or drop one here");
                    if ui.button("Open archive").clicked() {
                        self.host.open(self.replies.clone());
                    }
                });
            });
            return;
        };
        egui::Panel::left("files")
            .default_size(260.0)
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        tree::files(ui, document);
                        ui.separator();
                        tree::panes(ui, document);
                    });
            });
        egui::Panel::right("properties")
            .default_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Err(error) = self.properties.show(ui, document) {
                            self.error = Some(error);
                        }
                    });
            });
        egui::CentralPanel::default().show(ui, |ui| self.canvas.show(ui, self.opened, document));
    }
}
