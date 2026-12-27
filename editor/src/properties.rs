//! The fields of the selected pane.

use eframe::egui;
use lytkit_format::layout::{Pane, PaneKind, TextBox};
use lytkit_format::{Flavor, Layout, Rgba, Vec2};

use crate::material::{self, Edit};
use crate::textures::{Ask, Textures};
use crate::{Document, fields, tree};

/// Groups the changes of one drag, or of typing in one field, into one undo step.
#[derive(Default)]
pub(crate) struct Properties {
    // The pane and the field of the open step.
    open: Option<(String, &'static str)>,
    // The material that is shown, if the pane has several.
    material: Option<u16>,
    textures: Textures,
    ask: Option<Ask>,
}

impl Properties {
    /// Ends the open undo step.
    pub(crate) fn finish(&mut self, document: &mut Document) {
        if self.open.take().is_some() {
            document.session.end_gesture();
        }
    }

    /// What the user asked to do with a texture, once.
    pub(crate) fn take_ask(&mut self) -> Option<Ask> {
        self.ask.take()
    }

    /// Shows the fields and applies a change.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        document: &mut Document,
    ) -> Result<(), String> {
        ui.heading("Properties");
        if let Some(path) = &document.texture {
            ui.label(path);
            self.ask = self.textures.show(ui, &document.session, path)?;
            return Ok(());
        }
        let Some(Ok(layout)) = document.current() else {
            return Ok(());
        };
        let Some(node) = document.pane.as_ref().and_then(|name| layout.pane(name)) else {
            ui.label("Select a pane to change it.");
            return Ok(());
        };
        let mut pane = node.pane.clone();
        ui.label(format!("{} ({})", pane.name, tree::kind_name(&pane.kind)));
        let changed = show_pane(ui, &layout, &mut pane);
        let edit = self.show_material(ui, &layout, &pane, document);

        let still = ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input();
        if let Some(label) = changed {
            self.begin(document, pane.name.to_string(), label);
            return document.edit_pane(label, pane);
        }
        match edit? {
            Some((index, Edit::Fields(label, new))) => {
                self.begin(document, format!("material {index}"), label);
                document.edit_material(label, index, *new)
            }
            Some((index, Edit::Texture(map, name))) => {
                self.finish(document);
                let Some(path) = document.layout.clone() else {
                    return Ok(());
                };
                let session = &mut document.session;
                let set = session.set_texture(&path, index.into(), map, &name);
                set.map_err(|error| error.to_string())
            }
            None => {
                if !still {
                    self.finish(document);
                }
                Ok(())
            }
        }
    }

    /// Starts an undo step, unless the one for this field is still open.
    fn begin(&mut self, document: &mut Document, owner: String, label: &'static str) {
        let open = Some((owner, label));
        if self.open != open {
            document.session.end_gesture();
            document.session.begin_gesture();
            self.open = open;
        }
    }

    /// Shows a material of the pane, and returns its index with a change.
    fn show_material(
        &mut self,
        ui: &mut egui::Ui,
        layout: &Layout,
        pane: &Pane,
        document: &Document,
    ) -> Result<Option<(u16, Edit)>, String> {
        let materials = material::materials(pane);
        let Some(&(first, _)) = materials.first() else {
            return Ok(None);
        };
        ui.separator();
        let name = |index: u16| layout.material_name(index.into()).unwrap_or_default();
        let chosen = self
            .material
            .filter(|m| materials.iter().any(|(i, _)| i == m));
        let mut chosen = chosen.unwrap_or(first);
        if materials.len() > 1 {
            ui.label("Material");
            let options = materials.iter();
            let options: Vec<_> = options
                .map(|(index, part)| (*index, format!("{part}: {}", name(*index))))
                .collect();
            fields::choice(ui, "Material", &mut chosen, &options);
            self.material = Some(chosen);
        } else {
            ui.label(format!("Material: {}", name(chosen)));
        }
        let session = &document.session;
        let textures = &mut self.textures;
        let edit = material::show(ui, layout, chosen, session, textures, &mut self.ask)?;
        Ok(edit.map(|edit| (chosen, edit)))
    }
}

/// Shows all fields and returns the name of the one that changed.
fn show_pane(ui: &mut egui::Ui, layout: &Layout, pane: &mut Pane) -> Option<&'static str> {
    let cafe = layout.flavor() == Flavor::Cafe;
    let mut changed = None;
    let mut set = |label: &'static str, now: bool| {
        if now {
            changed = Some(label);
        }
    };

    let mut visible = pane.visible();
    set("Visible", ui.checkbox(&mut visible, "Visible").changed());
    pane.set_visible(visible);
    egui::Grid::new("pane fields")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Position");
            ui.horizontal(|ui| {
                let v = &mut pane.translate;
                let mut now = fields::number(ui, "Position X", "X ", &mut v.x, 1.0);
                now |= fields::number(ui, "Position Y", "Y ", &mut v.y, 1.0);
                now |= fields::number(ui, "Position Z", "Z ", &mut v.z, 1.0);
                set("Position", now);
            });
            ui.end_row();
            ui.label("Rotation");
            ui.horizontal(|ui| {
                let v = &mut pane.rotate;
                let mut now = fields::number(ui, "Rotation X", "X ", &mut v.x, 1.0);
                now |= fields::number(ui, "Rotation Y", "Y ", &mut v.y, 1.0);
                now |= fields::number(ui, "Rotation Z", "Z ", &mut v.z, 1.0);
                set("Rotation", now);
            });
            ui.end_row();
            ui.label("Scale");
            ui.horizontal(|ui| {
                let v = &mut pane.scale;
                let mut now = fields::number(ui, "Scale X", "X ", &mut v.x, 0.01);
                now |= fields::number(ui, "Scale Y", "Y ", &mut v.y, 0.01);
                set("Scale", now);
            });
            ui.end_row();
            ui.label("Size");
            ui.horizontal(|ui| {
                let v = &mut pane.size;
                let mut now = fields::number(ui, "Width", "W ", &mut v.x, 1.0);
                now |= fields::number(ui, "Height", "H ", &mut v.y, 1.0);
                set("Size", now);
            });
            ui.end_row();
            ui.label("Origin");
            let mut origin = unpack(pane.origin, cafe);
            if fields::point(ui, "Origin", &mut origin) {
                pane.origin = pack(pane.origin, origin, cafe);
                set("Origin", true);
            }
            ui.end_row();
            if cafe {
                ui.label("Anchor")
                    .on_hover_text("The point of the parent that the position starts at");
                let mut anchor = unpack(pane.origin >> 4, true);
                if fields::point(ui, "Anchor", &mut anchor) {
                    pane.origin = pane.origin & 0xf | pack(0, anchor, true) << 4;
                    set("Anchor", true);
                }
                ui.end_row();
            }
            ui.label("Alpha");
            ui.horizontal(|ui| {
                set("Alpha", fields::byte(ui, "Alpha", &mut pane.alpha));
                let mut influences = pane.influences_alpha();
                let field = ui.checkbox(&mut influences, "Applies to children");
                set("Alpha of children", field.changed());
                pane.set_influences_alpha(influences);
            });
            ui.end_row();
        });

    match pane.kind.content_mut() {
        PaneKind::Picture(picture) => set("Colors", corners(ui, &mut picture.vertex_colors)),
        PaneKind::Window(window) => set("Colors", corners(ui, &mut window.content.vertex_colors)),
        PaneKind::Text(text) => {
            if let Some(label) = show_text(ui, layout, text) {
                set(label, true);
            }
        }
        _ => {}
    }
    changed
}

fn corners(ui: &mut egui::Ui, colors: &mut [Rgba; 4]) -> bool {
    ui.separator();
    ui.label("Corner colors");
    let labels = ["Top left", "Top right", "Bottom left", "Bottom right"];
    let mut changed = false;
    let grid = egui::Grid::new("corner colors").num_columns(2);
    grid.show(ui, |ui| {
        for (label, color) in labels.into_iter().zip(colors) {
            ui.label(label);
            ui.horizontal(|ui| changed |= fields::color(ui, &format!("{label} color"), color));
            ui.end_row();
        }
    });
    changed
}

fn show_text(ui: &mut egui::Ui, layout: &Layout, text: &mut TextBox) -> Option<&'static str> {
    let cafe = layout.flavor() == Flavor::Cafe;
    let mut changed = None;
    let mut set = |label: &'static str, now: bool| {
        if now {
            changed = Some(label);
        }
    };
    ui.separator();
    ui.label("Text");
    let old = text.text_string();
    if has_hidden_data(text) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "This text holds data that cannot be shown. A change of the text removes that data.",
        );
    }
    let mut new = old.clone();
    let field = egui::TextEdit::multiline(&mut new)
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    let response = ui.add(field);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label("Text content"));
    if new != old && text.set_text(&new).is_ok() {
        set("Text", true);
    }
    egui::Grid::new("text fields")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Font");
            let fonts = layout.fonts().iter().enumerate();
            let fonts: Vec<_> = fonts.map(|(i, name)| (i as u16, name.clone())).collect();
            set("Font", fields::choice(ui, "Font", &mut text.font, &fonts));
            ui.end_row();
            ui.label("Text size");
            ui.horizontal(|ui| {
                let Vec2 { x, y } = &mut text.font_size;
                let mut now = fields::number(ui, "Text width", "W ", x, 0.5);
                now |= fields::number(ui, "Text height", "H ", y, 0.5);
                set("Text size", now);
            });
            ui.end_row();
            ui.label("Spacing");
            ui.horizontal(|ui| {
                let mut now =
                    fields::number(ui, "Letter spacing", "Letters ", &mut text.char_space, 0.1);
                now |= fields::number(ui, "Line spacing", "Lines ", &mut text.line_space, 0.1);
                set("Spacing", now);
            });
            ui.end_row();
            ui.label("Placed at");
            let mut position = unpack(text.position, cafe);
            if fields::point(ui, "Text at", &mut position) {
                text.position = pack(text.position, position, cafe);
                set("Text position", true);
            }
            ui.end_row();
            ui.label("Lines");
            let lines = ["As placed", "Left", "Center", "Right"].into_iter();
            let lines: Vec<_> = (0..).zip(lines.map(String::from)).collect();
            let field = fields::choice(ui, "Line alignment", &mut text.alignment, &lines);
            set("Line alignment", field);
            ui.end_row();
            for (label, color) in [
                ("Top color", &mut text.top_color),
                ("Bottom color", &mut text.bottom_color),
            ] {
                ui.label(label);
                ui.horizontal(|ui| set(label, fields::color(ui, label, color)));
                ui.end_row();
            }
        });
    changed
}

/// True if the stored text has more than the text that is shown.
fn has_hidden_data(text: &TextBox) -> bool {
    let shown: Vec<u16> = text.text_string().encode_utf16().collect();
    let rest = text.text.strip_prefix(shown.as_slice());
    rest.is_none_or(|rest| rest.iter().any(|&unit| unit != 0))
}

/// Column and row of a stored point. Wii U files use two bits for each, with 0 for the center.
fn unpack(stored: u8, cafe: bool) -> [u8; 2] {
    if cafe {
        [stored, stored >> 2].map(|v| [1, 0, 2, 1][usize::from(v & 3)])
    } else {
        [stored % 3, stored / 3 % 3]
    }
}

/// Stores a column and a row, and keeps the other bits of `old`.
fn pack(old: u8, point: [u8; 2], cafe: bool) -> u8 {
    if cafe {
        let [x, y] = point.map(|v| [1, 0, 2][usize::from(v)]);
        old & 0xf0 | y << 2 | x
    } else {
        point[1] * 3 + point[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_keep_their_place() {
        for x in 0..3 {
            for y in 0..3 {
                assert_eq!(unpack(pack(0, [x, y], false), false), [x, y]);
                let stored = pack(0x90, [x, y], true);
                assert_eq!(unpack(stored, true), [x, y]);
                assert_eq!(stored >> 4, 9);
            }
        }
        assert_eq!(unpack(4, false), [1, 1]);
        assert_eq!(unpack(0, true), [1, 1]);
        assert_eq!(unpack(5, true), [0, 0]);
    }
}
