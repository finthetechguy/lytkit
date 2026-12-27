//! The list of files and the tree of panes.

use eframe::egui::collapsing_header::CollapsingState;
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, Sense};
use lytkit_format::Layout;
use lytkit_format::layout::{CafeGroupNode, GroupNode, PaneKind, PaneNode};
use lytkit_session::{FileKind, NewPane};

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
                    match kind {
                        FileKind::Texture => {
                            let shown = document.texture.as_ref() == Some(&path);
                            if ui.selectable_label(shown, &path).clicked() {
                                document.show_texture(path);
                            }
                        }
                        FileKind::Animation => {
                            let shown = document.player.shows(&path);
                            if ui.selectable_label(shown, &path).clicked() {
                                document.player.toggle(&document.session, &path);
                            }
                        }
                        _ => {
                            ui.label(path);
                        }
                    }
                }
            });
        }
    }
}

/// A change that a menu, a key or a drag asks for.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    Add(String, NewPane),
    Duplicate(String),
    Delete(String),
    Rename(String),
    /// Moves a pane to a place among the children of another.
    Move(String, String, Option<usize>),
    Join(String, String),
    Leave(String, String),
}

/// The name of the pane that is dragged in the tree.
struct Dragged(String);

/// A pane that gets a new name.
#[derive(Debug)]
struct Rename {
    layout: String,
    old: String,
    new: String,
    // The animations with a curve for the pane, and whether they are changed too.
    animations: Vec<(String, bool)>,
    error: Option<String>,
    // The name field takes the focus when the dialog opens, and after an error.
    focus: bool,
}

/// The tree of panes, the groups, and the changes made there.
#[derive(Debug, Default)]
pub(crate) struct Tree {
    rename: Option<Rename>,
}

/// A group with its panes.
struct GroupRow {
    depth: usize,
    name: String,
    panes: Vec<String>,
}

/// What the rows of the tree need to know.
struct Rows<'a> {
    root: &'a PaneNode,
    groups: &'a [GroupRow],
    selected: Option<String>,
    reveal: bool,
    clicked: Option<String>,
    act: Option<Act>,
}

impl Tree {
    /// True while a dialog is open.
    pub(crate) fn is_asking(&self) -> bool {
        self.rename.is_some()
    }

    /// Forgets the open dialog.
    pub(crate) fn reset(&mut self) {
        self.rename = None;
    }

    /// Shows the panes and groups of the layout, and applies a change.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        document: &mut Document,
    ) -> Result<(), String> {
        let layout = match document.current() {
            Some(Ok(layout)) => layout,
            Some(Err(error)) => {
                ui.label(error.to_string());
                return Ok(());
            }
            None => return Ok(()),
        };
        let Some(root) = layout.root_pane() else {
            return Ok(());
        };
        let groups = groups(&layout);
        let mut rows = Rows {
            root,
            groups: &groups,
            selected: document.pane.clone(),
            reveal: document.reveal,
            clicked: None,
            act: None,
        };
        ui.horizontal(|ui| {
            ui.heading("Panes");
            let parent = rows.selected.clone().filter(|name| contains(root, name));
            let parent = parent.unwrap_or_else(|| root.pane.name.to_string());
            ui.menu_button("Add", |ui| rows.act = add_menu(ui, &parent))
                .response
                .on_hover_text(format!("Adds a pane below {parent}"));
        });
        rows.pane(ui, root, None, 0);
        document.reveal = false;
        if !groups.is_empty() {
            ui.separator();
            ui.heading("Groups");
            for (index, group) in groups.iter().enumerate() {
                rows.group(ui, index, group);
            }
        }
        if rows.clicked.is_some() {
            document.pane = rows.clicked;
            document.texture = None;
        }
        match rows.act {
            Some(act) => self.apply(document, act),
            None => Ok(()),
        }
    }

    /// Handles the keys for the selected pane.
    pub(crate) fn shortcuts(
        &mut self,
        ui: &egui::Ui,
        document: &mut Document,
    ) -> Result<(), String> {
        let Some(name) = document.pane.clone() else {
            return Ok(());
        };
        // A focused field uses these keys itself.
        if ui.memory(|m| m.focused().is_some()) || document.selected().is_none() {
            return Ok(());
        }
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
        let act = if pressed(Modifiers::COMMAND, Key::D) {
            Act::Duplicate(name)
        } else if pressed(Modifiers::NONE, Key::Delete) {
            Act::Delete(name)
        } else if pressed(Modifiers::NONE, Key::F2) {
            Act::Rename(name)
        } else {
            return Ok(());
        };
        self.apply(document, act)
    }

    fn apply(&mut self, document: &mut Document, act: Act) -> Result<(), String> {
        let Some(path) = document.layout.clone() else {
            return Ok(());
        };
        let session = &mut document.session;
        let select = match act {
            Act::Add(parent, kind) => session.add_pane(&path, &parent, kind).map(Some),
            Act::Duplicate(name) => session.duplicate_pane(&path, &name).map(Some),
            Act::Delete(name) => session.delete_pane(&path, &name).map(|()| None),
            Act::Move(name, parent, index) => session
                .move_pane(&path, &name, &parent, index)
                .map(|()| Some(name)),
            Act::Join(group, pane) => session
                .add_to_group(&path, &group, &pane)
                .map(|()| Some(pane)),
            Act::Leave(group, pane) => session
                .remove_from_group(&path, &group, &pane)
                .map(|()| Some(pane)),
            Act::Rename(name) => {
                let animations = session.animations_of(&name).into_iter();
                let own = format!("{}_", stem(&path));
                self.rename = Some(Rename {
                    new: name.clone(),
                    old: name,
                    // Another layout can have a pane of the same name and animations of its own.
                    animations: animations
                        .map(|animation| {
                            let own = format!("{}_", stem(&animation)).starts_with(&own);
                            (animation, own)
                        })
                        .collect(),
                    layout: path,
                    error: None,
                    focus: true,
                });
                return Ok(());
            }
        };
        document.select(select.map_err(|error| error.to_string())?);
        Ok(())
    }

    /// Shows the open dialog.
    pub(crate) fn dialog(&mut self, ui: &egui::Ui, document: &mut Document) {
        let Some(rename) = &mut self.rename else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::unique("rename")).show(ui.ctx(), |ui| {
            ui.set_width(360.0);
            ui.heading(format!("Rename {}", rename.old));
            let field = ui.text_edit_singleline(&mut rename.new);
            ui.ctx()
                .accesskit_node_builder(field.id, |node| node.set_label("New name"));
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if std::mem::take(&mut rename.focus) {
                field.request_focus();
            }
            if !rename.animations.is_empty() {
                ui.label("Also rename the pane in these animations:");
                egui::ScrollArea::vertical()
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for (path, change) in &mut rename.animations {
                            ui.checkbox(change, path.as_str());
                        }
                    });
            }
            if let Some(error) = &rename.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal(|ui| {
                let rename = ui.button("Rename").clicked() || enter;
                let cancel = ui.button("Cancel").clicked();
                (rename, cancel)
            })
            .inner
        });
        let (accept, cancel) = modal.inner;
        if cancel || (!accept && modal.should_close()) {
            self.rename = None;
        } else if accept {
            if rename.new == rename.old {
                self.rename = None;
                return;
            }
            let chosen = rename.animations.iter().filter(|(_, change)| *change);
            let chosen: Vec<String> = chosen.map(|(path, _)| path.clone()).collect();
            let session = &mut document.session;
            match session.rename_pane(&rename.layout, &rename.old, &rename.new, &chosen) {
                Ok(()) => {
                    document.select(Some(rename.new.clone()));
                    self.rename = None;
                }
                Err(error) => {
                    rename.error = Some(error.to_string());
                    rename.focus = true;
                }
            }
        }
    }
}

impl Rows<'_> {
    fn pane(
        &mut self,
        ui: &mut egui::Ui,
        node: &PaneNode,
        place: Option<(&PaneNode, usize)>,
        same: usize,
    ) {
        let id = ui.make_persistent_id((node.pane.name.to_string(), same));
        if node.children.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent);
                self.row(ui, node, place);
            });
            return;
        }
        let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, true);
        if self.reveal
            && let Some(selected) = &self.selected
            && node.children.iter().any(|child| contains(child, selected))
        {
            state.set_open(true);
        }
        state
            .show_header(ui, |ui| self.row(ui, node, place))
            .body(|ui| {
                for (i, child) in node.children.iter().enumerate() {
                    let before = node.children[..i].iter();
                    let same = before.filter(|c| c.pane.name == child.pane.name).count();
                    self.pane(ui, child, Some((node, i)), same);
                }
            });
    }

    fn row(&mut self, ui: &mut egui::Ui, node: &PaneNode, place: Option<(&PaneNode, usize)>) {
        let name = node.pane.name.to_string();
        let selected = self.selected.as_ref() == Some(&name);
        let text = egui::RichText::new(&name);
        let text = if node.pane.visible() {
            text
        } else {
            text.weak()
        };
        let button = egui::Button::selectable(selected, text).sense(Sense::click_and_drag());
        let label = ui.add(button).on_hover_text(kind_name(&node.pane.kind));
        if selected && self.reveal {
            label.scroll_to_me(None);
        }
        if label.clicked() || label.secondary_clicked() {
            self.clicked = Some(name.clone());
        }
        if place.is_some() {
            label.dnd_set_drag_payload(Dragged(name.clone()));
        }
        self.drop(ui, &label, node, place);
        label.context_menu(|ui| {
            ui.menu_button("Add below", |ui| {
                if let Some(act) = add_menu(ui, &name) {
                    self.act = Some(act);
                }
            });
            if place.is_none() {
                return;
            }
            let mut item = |ui: &mut egui::Ui, text: &str, key: &str, act: fn(String) -> Act| {
                let button = egui::Button::new(text).shortcut_text(key);
                if ui.add(button).clicked() {
                    self.act = Some(act(name.clone()));
                    ui.close();
                }
            };
            let copy = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);
            item(
                ui,
                "Duplicate",
                &ui.ctx().format_shortcut(&copy),
                Act::Duplicate,
            );
            item(ui, "Rename…", "F2", Act::Rename);
            item(ui, "Delete", "Delete", Act::Delete);
            let others = self.groups.iter().filter(|g| !g.panes.contains(&name));
            let others: Vec<&GroupRow> = others.collect();
            if !others.is_empty() {
                ui.menu_button("Add to group", |ui| {
                    for group in others {
                        if ui.button(&group.name).clicked() {
                            self.act = Some(Act::Join(group.name.clone(), name.clone()));
                            ui.close();
                        }
                    }
                });
            }
        });
    }

    /// Shows where a dragged pane would go, and moves it there when it is let go.
    fn drop(
        &mut self,
        ui: &egui::Ui,
        label: &egui::Response,
        node: &PaneNode,
        place: Option<(&PaneNode, usize)>,
    ) {
        let Some(dragged) = label.dnd_hover_payload::<Dragged>() else {
            return;
        };
        let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        // A pane cannot go into itself or into a pane below it.
        let moved = self.root.find(&dragged.0);
        if moved.is_none_or(|m| holds(m, node)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            return;
        }
        let rect = label.rect;
        let part = (pointer.y - rect.top()) / rect.height();
        let stroke = egui::Stroke::new(2.0, ui.visuals().selection.stroke.color);
        let line = |y: f32| ui.painter().hline(rect.x_range(), y, stroke);
        let beside = place.filter(|_| !(0.25..=0.75).contains(&part));
        let (parent, index) = match beside {
            Some((parent, index)) => {
                line(if part < 0.5 {
                    rect.top()
                } else {
                    rect.bottom()
                });
                let index = index + usize::from(part > 0.5);
                // The place counts the other children only.
                let earlier = parent.children[..index].iter();
                let index = earlier
                    .filter(|c| c.pane.name != dragged.0.as_str())
                    .count();
                (parent, Some(index))
            }
            None => {
                let kind = egui::StrokeKind::Outside;
                ui.painter().rect_stroke(rect, 3.0, stroke, kind);
                (node, None)
            }
        };
        if let Some(dragged) = label.dnd_release_payload::<Dragged>() {
            let parent = parent.pane.name.to_string();
            self.act = Some(Act::Move(dragged.0.clone(), parent, index));
        }
    }

    fn group(&mut self, ui: &mut egui::Ui, index: usize, group: &GroupRow) {
        let title = format!("{} ({})", group.name, group.panes.len());
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent * group.depth as f32);
            egui::CollapsingHeader::new(title)
                .id_salt(("group", index))
                .show(ui, |ui| {
                    for (row, pane) in group.panes.iter().enumerate() {
                        ui.push_id(row, |ui| self.member(ui, group, pane));
                    }
                    let selected = self.selected.as_ref();
                    if let Some(pane) = selected.filter(|p| !group.panes.contains(p))
                        && self.root.pane.name != pane.as_str()
                        && contains(self.root, pane)
                        && ui.button(format!("Add {pane}")).clicked()
                    {
                        self.act = Some(Act::Join(group.name.clone(), pane.clone()));
                    }
                });
        });
    }

    fn member(&mut self, ui: &mut egui::Ui, group: &GroupRow, pane: &String) {
        ui.horizontal(|ui| {
            let remove = ui.small_button("×");
            let label = format!("Remove {pane} from {}", group.name);
            ui.ctx()
                .accesskit_node_builder(remove.id, |node| node.set_label(label.as_str()));
            if remove.on_hover_text(&label).clicked() {
                self.act = Some(Act::Leave(group.name.clone(), pane.clone()));
            }
            let selected = self.selected.as_ref() == Some(pane);
            let member = ui.selectable_label(selected, pane);
            if member.clicked() {
                self.clicked = Some(pane.clone());
            }
        });
    }
}

/// The kinds of panes that can be added below `parent`.
fn add_menu(ui: &mut egui::Ui, parent: &str) -> Option<Act> {
    let mut act = None;
    for (text, kind) in [
        ("Picture", NewPane::Picture),
        ("Text", NewPane::Text),
        ("Null pane", NewPane::Null),
        ("Bounding pane", NewPane::Bounding),
    ] {
        if ui.button(text).clicked() {
            act = Some(Act::Add(parent.into(), kind));
            ui.close();
        }
    }
    act
}

fn groups(layout: &Layout) -> Vec<GroupRow> {
    fn ctr(node: &GroupNode, depth: usize, out: &mut Vec<GroupRow>) {
        out.push(GroupRow {
            depth,
            name: node.group.name.to_string(),
            panes: node.group.panes.iter().map(|p| p.to_string()).collect(),
        });
        node.children.iter().for_each(|c| ctr(c, depth + 1, out));
    }
    fn cafe(node: &CafeGroupNode, depth: usize, out: &mut Vec<GroupRow>) {
        out.push(GroupRow {
            depth,
            name: node.name.to_string(),
            panes: node.panes.iter().map(|p| p.to_string()).collect(),
        });
        node.children.iter().for_each(|c| cafe(c, depth + 1, out));
    }
    let mut out = Vec::new();
    // The root group has no panes and only holds the others.
    if let Some(root) = layout.root_group() {
        root.children.iter().for_each(|c| ctr(c, 0, &mut out));
    }
    if let Some(root) = layout.cafe_root_group() {
        root.children.iter().for_each(|c| cafe(c, 0, &mut out));
    }
    out
}

fn contains(node: &PaneNode, name: &str) -> bool {
    node.find(name).is_some()
}

/// True if `inner` is `outer` or below it.
fn holds(outer: &PaneNode, inner: &PaneNode) -> bool {
    outer.iter().any(|node| std::ptr::eq(node, inner))
}

fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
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
