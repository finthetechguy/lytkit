//! The list of files and the tree of panes.

use eframe::egui::{self, collapsing_header::CollapsingState};
use lytkit_format::layout::{PaneKind, PaneNode};
use lytkit_session::FileKind;

use crate::Document;

/// The layouts of the archive, and the names of its other files.
pub(crate) fn files(ui: &mut egui::Ui, document: &mut Document) {
    ui.heading("Files");
    for path in document.files(FileKind::Layout) {
        let shown = document.layout.as_ref() == Some(&path);
        if ui.selectable_label(shown, &path).clicked() {
            document.show_layout(path);
        }
    }
    for (kind, title) in [
        (FileKind::Animation, "Animations"),
        (FileKind::Texture, "Textures"),
        (FileKind::Font, "Fonts"),
        (FileKind::Other, "Other files"),
    ] {
        let files = document.files(kind);
        if !files.is_empty() {
            ui.collapsing(format!("{title} ({})", files.len()), |ui| {
                for path in files {
                    ui.label(path);
                }
            });
        }
    }
}

/// The panes of the layout that is shown.
pub(crate) fn panes(ui: &mut egui::Ui, document: &mut Document) {
    ui.heading("Panes");
    let layout = match document.current() {
        Some(Ok(layout)) => layout,
        Some(Err(error)) => {
            ui.label(error.to_string());
            return;
        }
        None => return,
    };
    if let Some(root) = layout.root_pane() {
        pane(ui, root, document, 0);
    }
    document.reveal = false;
}

fn pane(ui: &mut egui::Ui, node: &PaneNode, document: &mut Document, same: usize) {
    let id = ui.make_persistent_id((node.pane.name.to_string(), same));
    if node.children.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent);
            row(ui, node, document);
        });
        return;
    }
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, true);
    if document.reveal
        && let Some(selected) = &document.pane
        && node.children.iter().any(|child| contains(child, selected))
    {
        state.set_open(true);
    }
    state
        .show_header(ui, |ui| row(ui, node, document))
        .body(|ui| {
            for (i, child) in node.children.iter().enumerate() {
                let before = node.children[..i].iter();
                let same = before.filter(|c| c.pane.name == child.pane.name).count();
                pane(ui, child, document, same);
            }
        });
}

fn row(ui: &mut egui::Ui, node: &PaneNode, document: &mut Document) {
    let name = node.pane.name.to_string();
    let selected = document.pane.as_ref() == Some(&name);
    let text = egui::RichText::new(&name);
    let text = if node.pane.visible() {
        text
    } else {
        text.weak()
    };
    let label = ui.selectable_label(selected, text);
    if selected && document.reveal {
        label.scroll_to_me(None);
    }
    if label.on_hover_text(kind_name(&node.pane.kind)).clicked() {
        document.pane = Some(name);
    }
}

fn contains(node: &PaneNode, name: &str) -> bool {
    node.pane.name == name || node.children.iter().any(|child| contains(child, name))
}

pub(crate) fn kind_name(kind: &PaneKind) -> &'static str {
    match kind.content() {
        PaneKind::Picture(_) => "Picture",
        PaneKind::Text(_) => "Text",
        PaneKind::Window(_) => "Window",
        PaneKind::Bounding { .. } => "Bounding",
        PaneKind::Part { .. } => "Part",
        _ => "Null",
    }
}
