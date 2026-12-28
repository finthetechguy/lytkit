//! The editor window.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use lytkit_session::{FileKind, Frame};

use crate::canvas::Canvas;
use crate::host::{Host, OpenedFile, Replies, Reply, Save, Ticket, Wanted, read_dropped};
use crate::player;
use crate::problems::Problems;
use crate::properties::Properties;
use crate::settings::Settings;
use crate::textures::Ask;
use crate::tree::{self, Tree};
use crate::{Document, sample};

const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SAVE_AS: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const REDO_2: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);

/// What the user can do from a menu or with a shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Open,
    Save,
    SaveAs,
    Undo,
    Redo,
}

/// What happens after the unsaved changes are saved or given up.
#[derive(Debug, Clone)]
enum Next {
    Open(OpenedFile),
    Close,
}

/// A question that has to be answered first.
#[derive(Debug, Clone)]
enum Question {
    Unsaved(Next),
    Conflict(Save),
}

/// A message at the bottom of the window.
#[derive(Debug, Clone)]
struct Message {
    text: String,
    error: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Browse,
    Preview,
    Inspect,
}

/// The editor.
pub struct Editor {
    host: Box<dyn Host>,
    replies: Replies,
    received: Receiver<Reply>,
    document: Option<Document>,
    // Counts the opened archives, so that the pictures of one are not used for the next.
    opened: u64,
    canvas: Canvas,
    tab: Tab,
    properties: Properties,
    tree: Tree,
    settings: Settings,
    problems: Problems,
    message: Option<Message>,
    question: Option<Question>,
    // What to do once the save that was asked for is done.
    after_save: Option<Next>,
    closing: bool,
    // What the host was told last.
    told_changed: bool,
    title: String,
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
            tab: Tab::Preview,
            properties: Properties::default(),
            tree: Tree::default(),
            settings: Settings::default(),
            problems: Problems::default(),
            message: None,
            question: None,
            after_save: None,
            closing: false,
            told_changed: false,
            title: String::new(),
        }
    }

    /// Takes up the settings of the last time that the editor ran.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn restore(&mut self, storage: &dyn eframe::Storage) {
        self.settings.restore(storage);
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

    /// A short text that is the same for equal pictures, once the last picture is ready.
    pub fn picture_hash(&self) -> Option<String> {
        let frame = self.frame().filter(|_| !self.is_drawing())?;
        let hash = frame
            .pixels
            .iter()
            .fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
            });
        Some(format!("{}x{} {hash:016x}", frame.width, frame.height))
    }

    /// True if a newer picture of the layout is on its way.
    pub fn is_drawing(&self) -> bool {
        self.canvas.is_drawing()
    }

    /// Lets a drag move only the outline of a pane, if a picture takes longer than `limit` to draw.
    pub fn set_slow_drawing(&mut self, limit: Option<Duration>) {
        self.canvas.slow = limit;
    }

    /// Opens a small archive to try the editor with.
    pub fn open_sample(&mut self) {
        match sample() {
            Ok(data) => self.replies.send(Reply::Opened(OpenedFile {
                name: "sample.arc".into(),
                path: None,
                data,
            })),
            Err(error) => self.fail(error.to_string()),
        }
    }

    /// The place in the window of a pixel of the picture.
    pub fn window_position(&self, pixel: [f32; 2]) -> Option<egui::Pos2> {
        self.canvas.window_position(pixel)
    }

    /// The error that is shown.
    pub fn error(&self) -> Option<&str> {
        let message = self.message.as_ref().filter(|m| m.error);
        message.map(|m| m.text.as_str())
    }

    fn fail(&mut self, text: String) {
        self.message = Some(Message { text, error: true });
    }

    fn is_changed(&self) -> bool {
        self.document
            .as_ref()
            .is_some_and(|d| d.session.is_changed())
    }

    fn open(&mut self, file: OpenedFile) {
        let name = file.name.clone();
        match Document::open(file) {
            Ok(document) => {
                if let Some(path) = &document.path {
                    self.settings.add_recent(path);
                }
                self.tab = Tab::Preview;
                self.document = Some(document);
                self.properties = Properties::default();
                self.tree.reset();
                self.opened += 1;
                self.message = None;
            }
            Err(error) => self.fail(format!("{name}: {error}")),
        }
    }

    fn receive(&mut self, ui: &egui::Ui) {
        for file in ui.input(|i| i.raw.dropped_files.clone()) {
            read_dropped(file, self.replies.clone());
        }
        // A file waits until the open question is answered.
        while self.question.is_none()
            && let Ok(reply) = self.received.try_recv()
        {
            match reply {
                Reply::Opened(file) => self.ask_if_changed(ui, Next::Open(file)),
                Reply::Imported(file, wanted) => self.import(file, wanted),
                Reply::Exported(name) => {
                    let text = format!("Saved {name}.");
                    self.message = Some(Message { text, error: false });
                }
                Reply::Saved(file, ticket) => self.saved(ui, file, ticket),
                Reply::Conflict(save) => self.question = Some(Question::Conflict(save)),
                Reply::Cancelled => self.after_save = None,
                Reply::Failed(text) => {
                    self.after_save = None;
                    self.fail(text);
                }
            }
        }
    }

    /// Uses a file that was chosen for the open archive.
    fn import(&mut self, file: OpenedFile, wanted: Wanted) {
        let (opened, path, format) = match wanted {
            Wanted::Texture {
                document,
                path,
                format,
            } => (document, path, format),
            Wanted::SystemFont => {
                let set = self.settings.set_system_font(file);
                return self.show_result(set);
            }
            Wanted::Shared => {
                let added = self.settings.add_file(file);
                return self.show_result(added);
            }
        };
        // Another archive can be open by now.
        let Some(document) = self.document.as_mut().filter(|_| opened == self.opened) else {
            return;
        };
        self.properties.finish(document);
        self.canvas.let_go();
        document.session.end_gesture();
        let replaced = document.session.replace_texture(&path, &file.data, format);
        match replaced {
            Ok(None) => self.message = None,
            Ok(Some(warning)) => {
                let text = format!("{path}: {warning}.");
                self.message = Some(Message { text, error: false });
            }
            Err(error) => self.fail(format!("{}: {error}", file.name)),
        }
    }

    fn show_result(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.message = None,
            Err(error) => self.fail(error),
        }
    }

    fn ask_if_changed(&mut self, ui: &egui::Ui, next: Next) {
        if self.is_changed() {
            self.question = Some(Question::Unsaved(next));
        } else {
            self.go_on(ui, next);
        }
    }

    fn go_on(&mut self, ui: &egui::Ui, next: Next) {
        match next {
            Next::Open(file) => self.open(file),
            Next::Close => {
                self.closing = true;
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// Saves to the file that was opened, or to a place that the user chooses.
    fn save(&mut self, choose: bool) {
        let Some(document) = &mut self.document else {
            return;
        };
        self.properties.finish(document);
        let data = match document.write() {
            Ok(data) => data,
            Err(error) => {
                self.after_save = None;
                self.fail(format!("The archive was not saved: {error}"));
                return;
            }
        };
        let path = document.path.clone().filter(|_| !choose);
        let save = Save {
            expected: path.as_ref().map(|_| document.stored.clone()),
            file: OpenedFile {
                name: document.name.clone(),
                path,
                data,
            },
            ticket: Ticket {
                document: self.opened,
                state: document.session.state(),
            },
        };
        self.host.save(save, self.replies.clone());
    }

    fn saved(&mut self, ui: &egui::Ui, file: OpenedFile, ticket: Ticket) {
        let next = self.after_save.take();
        let Some(document) = &mut self.document else {
            return;
        };
        if ticket.document != self.opened {
            return;
        }
        let mut text = format!("Saved {}.", file.name);
        (document.name, document.path) = (file.name, file.path);
        if let Some(path) = &document.path {
            self.settings.add_recent(path);
        }
        document.stored = file.data.into();
        // An edit made while the user chose a place is not saved.
        if document.session.state() == ticket.state {
            document.session.mark_saved();
        }
        let grown = document.grown();
        if !grown.is_empty() {
            text += " These files are now larger, and some software has a fixed amount of memory for them:\n";
            text += &grown.join("\n");
        }
        self.message = Some(Message { text, error: false });
        if let Some(next) = next {
            self.ask_if_changed(ui, next);
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Open => self.host.open(self.replies.clone()),
            Action::Save if self.is_changed() => self.save(false),
            Action::Save => {}
            Action::SaveAs => self.save(true),
            Action::Undo | Action::Redo => {
                let Some(document) = &mut self.document else {
                    return;
                };
                self.properties.finish(document);
                self.canvas.let_go();
                document.session.end_gesture();
                if action == Action::Undo {
                    document.session.undo();
                } else {
                    document.session.redo();
                }
            }
        }
    }

    fn shortcuts(&mut self, ui: &egui::Ui) {
        // The longer shortcuts come first, since the others ignore the shift key.
        for (shortcut, action) in [
            (SAVE_AS, Action::SaveAs),
            (REDO, Action::Redo),
            (REDO_2, Action::Redo),
            (OPEN, Action::Open),
            (SAVE, Action::Save),
            (UNDO, Action::Undo),
        ] {
            if ui.input_mut(|i| i.consume_shortcut(&shortcut)) {
                self.act(action);
            }
        }
        if let Some(document) = &mut self.document
            && let Err(error) = self.tree.shortcuts(ui, document)
        {
            self.fail(error);
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        let (mut recent, mut forget, mut settings) = (None::<PathBuf>, false, false);
        let mut chosen = None;
        let mut item = |ui: &mut egui::Ui, text: String, shortcut, enabled, action| {
            let button = egui::Button::new(text).shortcut_text(ui.ctx().format_shortcut(shortcut));
            if ui.add_enabled(enabled, button).clicked() {
                chosen = Some(action);
                ui.close();
            }
        };
        let session = self.document.as_ref().map(|d| &d.session);
        let changed = session.is_some_and(|s| s.is_changed());
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                item(ui, "Open…".into(), &OPEN, true, Action::Open);
                if !self.settings.recent().is_empty() {
                    ui.menu_button("Open recent", |ui| {
                        for path in self.settings.recent() {
                            if ui.button(path.display().to_string()).clicked() {
                                recent = Some(path.clone());
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Clear the list").clicked() {
                            forget = true;
                            ui.close();
                        }
                    });
                }
                item(ui, "Save".into(), &SAVE, changed, Action::Save);
                let any = session.is_some();
                item(ui, "Save as…".into(), &SAVE_AS, any, Action::SaveAs);
            });
            ui.menu_button("Edit", |ui| {
                let undo = session.and_then(|s| s.undo_label());
                let redo = session.and_then(|s| s.redo_label());
                let text = |verb: &str, label: Option<&str>| match label {
                    Some(label) => format!("{verb}: {label}"),
                    None => verb.into(),
                };
                item(ui, text("Undo", undo), &UNDO, undo.is_some(), Action::Undo);
                item(ui, text("Redo", redo), &REDO, redo.is_some(), Action::Redo);
            });
            settings = ui.button("Settings").clicked();
            if let Some(document) = &self.document {
                let count = self.problems.count();
                let text = format!("Problems: {count}");
                let color = ui.visuals().warn_fg_color;
                let text = egui::RichText::new(text);
                let text = if count > 0 { text.color(color) } else { text };
                ui.toggle_value(&mut self.problems.is_open, text);
                ui.separator();
                if changed {
                    ui.weak("Not saved");
                }
                ui.add(egui::Label::new(&document.name).truncate())
                    .on_hover_text(&document.name);
            }
        });
        if let Some(action) = chosen {
            self.act(action);
        }
        if forget {
            self.settings.forget_all();
        }
        self.settings.is_open |= settings;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = recent {
            let name = path.file_name().unwrap_or_default();
            let name = name.to_string_lossy().into_owned();
            let reply = crate::host::read(path.clone(), name);
            if matches!(reply, Reply::Failed(_)) {
                self.settings.forget(&path);
            }
            self.replies.send(reply);
        }
    }

    fn update_title(&mut self, ui: &egui::Ui) {
        let changed = self.is_changed();
        if self.told_changed != changed {
            self.host.set_changed(changed);
            self.told_changed = changed;
        }
        let mark = if changed { "*" } else { "" };
        let title = match &self.document {
            Some(document) => format!("{}{mark} - lytkit editor", document.name),
            None => "lytkit editor".into(),
        };
        if self.title != title {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn ask(&mut self, ui: &egui::Ui) {
        let Some(question) = self.question.clone() else {
            return;
        };
        let (text, choices) = match &question {
            Question::Unsaved(_) => (
                "The archive has changes that are not saved.",
                ["Save changes", "Discard changes", "Cancel"],
            ),
            Question::Conflict(_) => (
                "Another program changed this file since it was opened.",
                ["Replace the file", "Save to another file…", "Cancel"],
            ),
        };
        let modal = egui::Modal::new(egui::Id::unique("question")).show(ui.ctx(), |ui| {
            ui.set_max_width(420.0);
            ui.label(text);
            ui.add_space(8.0);
            let buttons = ui.horizontal(|ui| choices.map(|text| ui.button(text).clicked()));
            buttons.inner.iter().position(|&clicked| clicked)
        });
        let answer = match modal.inner {
            None if modal.should_close() => 2,
            None => return,
            Some(answer) => answer,
        };
        self.question = None;
        match (question, answer) {
            (Question::Unsaved(next), 0) => {
                self.after_save = Some(next);
                self.save(false);
            }
            (Question::Unsaved(next), 1) => self.go_on(ui, next),
            (Question::Conflict(mut save), 0) => {
                save.expected = None;
                self.host.save(save, self.replies.clone());
            }
            (Question::Conflict(_), 1) => self.save(true),
            _ => self.after_save = None,
        }
        ui.ctx().request_repaint();
    }

    fn show_message(&mut self, ui: &mut egui::Ui) {
        let Some(message) = self.message.clone() else {
            return;
        };
        egui::Panel::bottom("message").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Dismiss").clicked() {
                    self.message = None;
                }
                let text = egui::RichText::new(message.text);
                let color = ui.visuals().error_fg_color;
                ui.label(if message.error {
                    text.color(color)
                } else {
                    text
                });
            });
        });
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive(ui);
        let close = ui.input(|i| i.viewport().close_requested());
        if close && !self.closing && self.is_changed() {
            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
            self.question = Some(Question::Unsaved(Next::Close));
        }
        if self.question.is_none() && !self.tree.is_asking() && !self.settings.is_open {
            self.shortcuts(ui);
        }
        self.update_title(ui);
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        self.show_message(ui);
        self.show_document(ui);
        if let Some(wanted) = self.settings.show(ui) {
            self.host.import(wanted, self.replies.clone());
        }
        self.ask(ui);
    }

    #[cfg(target_arch = "wasm32")]
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.settings.store(storage);
    }
}

impl Editor {
    fn show_document(&mut self, ui: &mut egui::Ui) {
        let Some(document) = &mut self.document else {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() / 3.0);
                    ui.heading("Open a layout archive, or drop one here");
                    if ui.button("Open archive").clicked() {
                        self.host.open(self.replies.clone());
                    }
                    if ui.button("Try a sample").clicked() {
                        self.open_sample();
                    }
                    if cfg!(target_arch = "wasm32") {
                        ui.add_space(8.0);
                        ui.weak(
                            "Files are opened and edited in this browser, and never sent anywhere.",
                        );
                    }
                });
            });
            return;
        };
        let narrow = ui.available_width() < 860.;
        if narrow {
            let before = self.tab;
            egui::Panel::top("views").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, Tab::Browse, "Browse");
                    ui.selectable_value(&mut self.tab, Tab::Preview, "Preview");
                    ui.selectable_value(&mut self.tab, Tab::Inspect, "Inspect");
                });
            });
            if before != self.tab {
                self.properties.finish(document);
                self.canvas.let_go();
                document.session.end_gesture();
            }
        }
        let preview = !narrow || self.tab == Tab::Preview;
        self.tree.dialog(ui, document);
        let mut failed = None;
        if !narrow {
            failed = egui::Panel::left("files")
                .default_size(260.0)
                .show(ui, |ui| browse(ui, &mut self.tree, document))
                .inner
                .err();
        }
        if preview {
            document
                .player
                .advance(&document.session, ui.input(|i| i.stable_dt));
            if document.player.is_playing() {
                ui.ctx().request_repaint();
            }
            if document.layout.is_some() && !document.files(FileKind::Animation).is_empty() {
                egui::Panel::bottom("animations").show(ui, |ui| player::show(ui, document));
            }
        }
        let picture = self.canvas.frame().map_or(&[][..], |f| &f.problems);
        let shared = (&**self.settings.shared(), self.settings.version());
        self.problems
            .update(ui, self.opened, document, shared, picture);
        if self.problems.is_open {
            egui::Panel::bottom("problems").show(ui, |ui| self.problems.show(ui, document));
        }
        if !narrow {
            let result = egui::Panel::right("properties")
                .default_size(300.0)
                .show(ui, |ui| inspect(ui, &mut self.properties, document));
            failed = failed.or(result.inner.err());
        }
        let center = egui::CentralPanel::default().show(ui, |ui| {
            let result = match (narrow, self.tab) {
                (true, Tab::Browse) => browse(ui, &mut self.tree, document),
                (true, Tab::Inspect) => inspect(ui, &mut self.properties, document),
                _ => Ok(()),
            };
            self.canvas
                .prepare(ui, self.opened, document, &self.settings);
            if preview {
                self.canvas.show(ui, document)
            } else {
                result
            }
        });
        match self.properties.take_ask() {
            Some(Ask::Replace(path, format)) => {
                let document = self.opened;
                let wanted = Wanted::Texture {
                    document,
                    path,
                    format,
                };
                self.host.import(wanted, self.replies.clone());
            }
            Some(Ask::Export(file)) => self.host.export(file, self.replies.clone()),
            None => {}
        }
        failed = failed.or(center.inner.err());
        if let Some(error) = failed {
            self.fail(error);
        }
    }
}

fn browse(ui: &mut egui::Ui, tree: &mut Tree, document: &mut Document) -> Result<(), String> {
    egui::ScrollArea::both()
        .id_salt("files")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            tree::files(ui, document);
            ui.separator();
            tree.show(ui, document)
        })
        .inner
}

fn inspect(
    ui: &mut egui::Ui,
    properties: &mut Properties,
    document: &mut Document,
) -> Result<(), String> {
    egui::ScrollArea::vertical()
        .id_salt("properties")
        .auto_shrink([false, false])
        .show(ui, |ui| properties.show(ui, document))
        .inner
}
