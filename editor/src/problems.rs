//! Broken names in the archive, and files that the picture needs.

use eframe::egui;
use lytkit_session::{Shared, Warning};

use crate::Document;

/// The problems of the archive as it was last checked.
#[derive(Default)]
pub(crate) struct Problems {
    checked: Option<(u64, u64, u64)>,
    warnings: Vec<Warning>,
    // Problems of the picture that no warning names.
    picture: Vec<String>,
    pub(crate) is_open: bool,
}

impl Problems {
    /// Checks the archive if it changed, but not in the middle of a drag or of typing.
    pub(crate) fn update(
        &mut self,
        ui: &egui::Ui,
        id: u64,
        document: &Document,
        shared: (&Shared, u64),
        picture: &[String],
    ) {
        let before = self.count();
        let key = Some((id, document.session.state(), shared.1));
        let busy = ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input();
        let first = self.checked.is_none_or(|(old, ..)| old != id);
        if self.checked != key && (first || !busy) {
            self.warnings = document.session.check(shared.0).unwrap_or_default();
            self.checked = key;
        }
        let known = |problem: &&String| {
            let name = problem.split(": ").next().unwrap_or(problem);
            let named = format!("`{name}`");
            !self.warnings.iter().any(|w| w.message.contains(&named))
        };
        self.picture = picture.iter().filter(known).cloned().collect();
        // The menu above shows the number and is already drawn.
        if self.count() != before {
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn count(&self) -> usize {
        self.warnings.len() + self.picture.len()
    }

    /// Lists the problems. A click on one shows its layout.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, document: &mut Document) {
        ui.horizontal(|ui| {
            ui.strong("Problems");
            if ui.button("Close problems").clicked() {
                self.is_open = false;
            }
        });
        if self.count() == 0 {
            ui.label("No problems found.");
            return;
        }
        let row = ui.text_style_height(&egui::TextStyle::Body);
        let count = self.count();
        egui::ScrollArea::vertical()
            .max_height(140.0)
            .auto_shrink([false, true])
            .show_rows(ui, row, count, |ui, rows| {
                for index in rows {
                    let Some(text) = self.picture.get(index) else {
                        let warning = &self.warnings[index - self.picture.len()];
                        let label = egui::Label::new(warning.to_string())
                            .truncate()
                            .sense(egui::Sense::click());
                        let is_layout = lytkit_session::FileKind::of(&warning.path)
                            == lytkit_session::FileKind::Layout;
                        if ui.add(label).clicked() && is_layout {
                            document.show_layout(warning.path.clone());
                        }
                        continue;
                    };
                    ui.add(egui::Label::new(text).truncate());
                }
            });
    }
}
