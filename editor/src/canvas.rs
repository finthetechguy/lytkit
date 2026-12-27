//! The picture of the layout.

use std::sync::Arc;

use eframe::egui::{self, Color32, Rect, Sense, TextureHandle, TextureOptions, WidgetInfo, vec2};
use lytkit_session::{Frame, Preview, Screen, Shared, View};

use crate::Document;

/// Names a picture, so that it is drawn again only if something changed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    document: u64,
    layout: String,
    state: u64,
    screen: Screen,
}

/// Draws the layout and shows the picture.
#[derive(Default)]
pub(crate) struct Canvas {
    preview: Preview,
    shared: Arc<Shared>,
    drawn: Option<(Key, Frame, TextureHandle)>,
}

impl Canvas {
    /// The last picture.
    pub(crate) fn frame(&self) -> Option<&Frame> {
        self.drawn.as_ref().map(|(_, frame, _)| frame)
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, id: u64, document: &Document) {
        let Some(layout) = &document.layout else {
            ui.centered_and_justified(|ui| ui.label("This archive has no layouts."));
            return;
        };
        let key = Key {
            document: id,
            layout: layout.clone(),
            state: document.session.state(),
            screen: document.screen,
        };
        if self.drawn.as_ref().is_none_or(|(k, _, _)| *k != key) {
            let view = View::new(document.screen);
            match document.session.request(layout, view, &self.shared) {
                Ok(request) => {
                    let frame = self.preview.draw(&request);
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [frame.width, frame.height],
                        &frame.pixels,
                    );
                    let options = TextureOptions::NEAREST;
                    let texture = ui.ctx().load_texture("canvas", image, options);
                    self.drawn = Some((key, frame, texture));
                }
                Err(error) => {
                    self.drawn = None;
                    ui.centered_and_justified(|ui| ui.label(error.to_string()));
                    return;
                }
            }
        }
        let Some((_, frame, texture)) = &self.drawn else {
            return;
        };
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Canvas"));
        let size = vec2(frame.width as f32, frame.height as f32);
        let room = response.rect.size() / size;
        let scale = room.min_elem().max(0.1);
        let rect = Rect::from_center_size(response.rect.center(), size * scale);
        let all = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture.id(), rect, all, Color32::WHITE);
    }
}
