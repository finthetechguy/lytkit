//! The fields of the materials of a pane.

use eframe::egui;
use lytkit_format::layout::{Filter, Material, Pane, PaneKind, Wrap};
use lytkit_format::{Flavor, Layout};
use lytkit_session::{FileKind, Session};

use crate::fields;
use crate::textures::{Ask, Textures};

/// A change of a material.
pub(crate) enum Edit {
    /// New values, and the name of the field that changed.
    Fields(&'static str, Box<Material>),
    /// Another texture file for a texture map.
    Texture(usize, String),
}

/// The parts of a pane that have a material, without repeats.
pub(crate) fn materials(pane: &Pane) -> Vec<(u16, &'static str)> {
    const FRAMES: [&str; 8] = [
        "Top left frame",
        "Top right frame",
        "Bottom left frame",
        "Bottom right frame",
        "Left frame",
        "Right frame",
        "Top frame",
        "Bottom frame",
    ];
    let mut found = Vec::new();
    match pane.kind.content() {
        PaneKind::Picture(picture) => found.push((picture.material, "Picture")),
        PaneKind::Text(text) => found.push((text.material, "Text")),
        PaneKind::Window(window) => {
            found.push((window.content.material, "Content"));
            for (frame, name) in window.frames.iter().zip(FRAMES) {
                if found
                    .iter()
                    .all(|(material, _)| *material != frame.material)
                {
                    found.push((frame.material, name));
                }
            }
        }
        _ => {}
    }
    found
}

/// Shows the fields of a material.
pub(crate) fn show(
    ui: &mut egui::Ui,
    layout: &Layout,
    index: u16,
    session: &Session,
    textures: &mut Textures,
    ask: &mut Option<Ask>,
) -> Result<Option<Edit>, String> {
    let Some(old) = layout.materials().get(usize::from(index)) else {
        ui.label("The layout does not have this material.");
        return Ok(None);
    };
    let panes = layout.panes();
    let users = panes.filter(|n| materials(&n.pane).iter().any(|(m, _)| *m == index));
    let users = users.count();
    if users > 1 {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("{users} panes use this material, and a change shows in all of them."),
        );
    }
    let mut new = old.clone();
    let mut changed = None;
    let mut set = |label: &'static str, now: bool| {
        if now {
            changed = Some(label);
        }
    };
    egui::Grid::new("material colors")
        .num_columns(2)
        .show(ui, |ui| {
            for (label, hint, color) in [
                ("Black color", "Where the texture is black", &mut new.black),
                ("White color", "Where the texture is white", &mut new.white),
            ] {
                ui.label(label).on_hover_text(hint);
                ui.horizontal(|ui| set(label, fields::color(ui, label, color)));
                ui.end_row();
            }
        });
    // Wii U files have no such colors.
    if layout.flavor() == Flavor::Ctr {
        ui.collapsing("Constant colors", |ui| {
            egui::Grid::new("constant colors")
                .num_columns(2)
                .show(ui, |ui| {
                    for (i, color) in new.tev_constants.iter_mut().enumerate() {
                        let label = format!("Constant {}", i + 1);
                        ui.label(&label);
                        let field = |ui: &mut egui::Ui| fields::color(ui, &label, color);
                        set("Constant color", ui.horizontal(field).inner);
                        ui.end_row();
                    }
                });
        });
    }

    let files = session.files().into_iter();
    let files = files.filter(|(_, kind)| *kind == FileKind::Texture);
    let files: Vec<(String, String)> = files
        .map(|(path, _)| (file_name(&path).to_string(), path))
        .collect();
    let listed = layout.textures();
    let others = files.iter().map(|(name, _)| name);
    let others = others.filter(|name| !listed.contains(name));
    let names: Vec<&String> = listed.iter().chain(others).collect();
    let options = names.iter().enumerate();
    let options: Vec<_> = options.map(|(i, n)| (Some(i), n.to_string())).collect();

    let mut texture = None;
    if new.tex_maps.is_empty() {
        ui.separator();
        let mut choice = None;
        ui.horizontal(|ui| {
            ui.label("Texture");
            let options: Vec<_> = std::iter::once((None, "None".into()))
                .chain(options.iter().cloned())
                .collect();
            fields::choice(ui, "Texture 1 file", &mut choice, &options);
        });
        texture = choice.map(|i| (0, names[i].clone()));
    }
    let count = new.tex_maps.len();
    for map in 0..count {
        ui.separator();
        let title = format!("Texture {}", map + 1);
        ui.label(if count > 1 { &title } else { "Texture" });
        let label = |field: &str| format!("{title} {field}");
        let old = usize::from(new.tex_maps[map].texture);
        let mut choice = Some(old);
        if fields::choice(ui, &label("file"), &mut choice, &options)
            && let Some(i) = choice
        {
            texture = Some((map, names[i].clone()));
        }
        let shown = listed.get(old);
        match files.iter().find(|(name, _)| Some(name) == shown) {
            Some((_, path)) => {
                let shown = ui.push_id(map, |ui| textures.show(ui, session, path)).inner;
                if let Some(new) = shown? {
                    *ask = Some(new);
                }
            }
            None => {
                ui.weak("This texture is not in the archive.");
            }
        }
        egui::Grid::new(("texture map", map))
            .num_columns(2)
            .show(ui, |ui| {
                let wraps = [
                    (Wrap::Clamp, "Stretch edge".to_string()),
                    (Wrap::Repeat, "Repeat".into()),
                    (Wrap::Mirror, "Mirror".into()),
                ];
                let filters = [
                    (Filter::Near, "Sharp".to_string()),
                    (Filter::Linear, "Smooth".into()),
                ];
                let v = &mut new.tex_maps[map];
                ui.label("Outside across");
                let field = fields::choice(ui, &label("across"), &mut v.wrap_s, &wraps);
                set("Texture edge", field);
                ui.end_row();
                ui.label("Outside down");
                let field = fields::choice(ui, &label("down"), &mut v.wrap_t, &wraps);
                set("Texture edge", field);
                ui.end_row();
                ui.label("When smaller");
                let field = fields::choice(ui, &label("smaller"), &mut v.min_filter, &filters);
                set("Texture filter", field);
                ui.end_row();
                ui.label("When larger");
                let field = fields::choice(ui, &label("larger"), &mut v.mag_filter, &filters);
                set("Texture filter", field);
                ui.end_row();
                let Some(v) = new.tex_srts.get_mut(map) else {
                    return;
                };
                ui.label("Moved by");
                ui.horizontal(|ui| {
                    let x = &mut v.translate.x;
                    let mut now = fields::number(ui, &label("move X"), "X ", x, 0.01);
                    let y = &mut v.translate.y;
                    now |= fields::number(ui, &label("move Y"), "Y ", y, 0.01);
                    set("Texture position", now);
                });
                ui.end_row();
                ui.label("Rotation");
                let field = fields::number(ui, &label("rotation"), "", &mut v.rotate, 1.0);
                set("Texture rotation", field);
                ui.end_row();
                ui.label("Scale");
                ui.horizontal(|ui| {
                    let x = &mut v.scale.x;
                    let mut now = fields::number(ui, &label("scale X"), "X ", x, 0.01);
                    let y = &mut v.scale.y;
                    now |= fields::number(ui, &label("scale Y"), "Y ", y, 0.01);
                    set("Texture scale", now);
                });
                ui.end_row();
            });
    }
    Ok(match texture {
        Some((map, name)) => Some(Edit::Texture(map, name)),
        None => changed.map(|label| Edit::Fields(label, Box::new(new))),
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
