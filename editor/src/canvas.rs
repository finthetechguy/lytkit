//! The picture of the layout, with zoom, outlines and selection.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Key as Button, PointerButton, Pos2, Rect, Sense, Shape, Stroke, TextureFilter,
    TextureHandle, TextureOptions, Vec2, WidgetInfo, vec2,
};
use lytkit_session::{Frame, Preview, Request, Screen, Shared, View};

use crate::Document;
use crate::worker::Worker;

const ZOOM: std::ops::RangeInclusive<f32> = 0.1..=32.0;
/// Room around the screen when it fits the window.
const MARGIN: f32 = 16.0;
const SELECTED: Color32 = Color32::from_rgb(255, 170, 40);
const HOVERED: Color32 = Color32::from_rgb(90, 190, 255);
const OUTLINE: Color32 = Color32::from_gray(130);

/// Names a picture, so that it is drawn again only if something changed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    place: Place,
    state: u64,
}

/// What the canvas shows, without the edits.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    document: u64,
    layout: String,
    screen: Screen,
}

struct Job {
    key: Key,
    request: Request,
}

/// Where the screen is in the window.
#[derive(Debug, Clone, Copy)]
struct Placed {
    corner: Pos2,
    scale: f32,
}

impl Placed {
    fn to_window(self, [x, y]: [f32; 2]) -> Pos2 {
        self.corner + vec2(x, y) * self.scale
    }

    fn to_pixels(self, p: Pos2) -> [f32; 2] {
        let p = (p - self.corner) / self.scale;
        [p.x, p.y]
    }
}

/// Draws the layout and shows the picture.
pub(crate) struct Canvas {
    worker: Worker<Job, Frame>,
    shared: Arc<Shared>,
    asked: Option<Key>,
    drawn: Option<(Key, Result<Frame, String>)>,
    texture: Option<TextureHandle>,
    // No zoom means that the screen fits the window.
    zoom: Option<f32>,
    pan: Vec2,
    placed: Option<Placed>,
    outlines: bool,
    // Where the last click was in the picture, since a click there again selects the pane below.
    clicked: Option<[f32; 2]>,
    menu: Vec<String>,
}

impl Canvas {
    pub(crate) fn new(context: &egui::Context) -> Canvas {
        let draw = |preview: &mut Preview, job: &Job| preview.draw(&job.request);
        Canvas {
            worker: Worker::new(context.clone(), draw),
            shared: Arc::default(),
            asked: None,
            drawn: None,
            texture: None,
            zoom: None,
            pan: Vec2::ZERO,
            placed: None,
            outlines: false,
            clicked: None,
            menu: Vec::new(),
        }
    }

    /// The last picture.
    pub(crate) fn frame(&self) -> Option<&Frame> {
        self.drawn.as_ref()?.1.as_ref().ok()
    }

    /// True if a newer picture is on its way.
    pub(crate) fn is_drawing(&self) -> bool {
        self.asked.as_ref() != self.drawn.as_ref().map(|(key, _)| key)
    }

    /// The place in the window of a pixel of the picture.
    pub(crate) fn window_position(&self, pixel: [f32; 2]) -> Option<Pos2> {
        Some(self.placed?.to_window(pixel))
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, id: u64, document: &mut Document) {
        let Some(layout) = document.layout.clone() else {
            (self.asked, self.drawn) = (None, None);
            ui.centered_and_justified(|ui| ui.label("This archive has no layouts."));
            return;
        };
        let place = Place {
            document: id,
            layout,
            screen: document.screen,
        };
        self.draw(ui, place, document);
        self.toolbar(ui, document);
        match &self.drawn {
            Some((_, Ok(_))) => self.picture(ui, document),
            Some((_, Err(error))) => {
                ui.centered_and_justified(|ui| ui.label(error));
            }
            None => {
                ui.centered_and_justified(|ui| ui.label("Drawing…"));
            }
        }
    }

    /// Asks for a new picture if something changed, and takes a finished one.
    fn draw(&mut self, ui: &egui::Ui, place: Place, document: &Document) {
        if self.asked.as_ref().is_none_or(|key| key.place != place) {
            self.drawn = None;
            (self.zoom, self.pan, self.clicked) = (None, Vec2::ZERO, None);
        }
        let key = Key {
            place,
            state: document.session.state(),
        };
        if self.asked.as_ref() != Some(&key) {
            self.asked = Some(key.clone());
            let view = View::new(key.place.screen);
            let session = &document.session;
            match session.request(&key.place.layout, view, &self.shared) {
                Ok(request) => self.worker.send(Job { key, request }),
                Err(error) => self.drawn = Some((key, Err(error.to_string()))),
            }
        }
        while let Some((job, frame)) = self.worker.receive() {
            let asked = self.asked.as_ref();
            if asked.is_none_or(|key| key.place != job.key.place) {
                continue;
            }
            let frame = frame.ok_or_else(|| "The layout cannot be drawn.".into());
            if let Ok(frame) = &frame {
                self.upload(ui.ctx(), frame);
            }
            self.drawn = Some((job.key, frame));
        }
    }

    fn upload(&mut self, context: &egui::Context, frame: &Frame) {
        let size = [frame.width, frame.height];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &frame.pixels);
        let options = TextureOptions {
            magnification: TextureFilter::Nearest,
            ..TextureOptions::LINEAR
        };
        match &mut self.texture {
            Some(texture) => texture.set(image, options),
            None => self.texture = Some(context.load_texture("canvas", image, options)),
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, document: &mut Document) {
        ui.horizontal(|ui| {
            if let Some(Ok(layout)) = document.current() {
                for screen in Screen::choices(&layout) {
                    ui.selectable_value(&mut document.screen, screen, screen_name(screen));
                }
                ui.separator();
            }
            if ui.selectable_label(self.zoom.is_none(), "Fit").clicked() {
                (self.zoom, self.pan) = (None, Vec2::ZERO);
            }
            if ui
                .selectable_label(self.zoom == Some(1.0), "100%")
                .clicked()
            {
                (self.zoom, self.pan) = (Some(1.0), Vec2::ZERO);
            }
            ui.toggle_value(&mut self.outlines, "Outlines");
            if let Some(placed) = self.placed {
                ui.weak(format!("{:.0}%", placed.scale * 100.0))
                    .on_hover_text("Ctrl and scroll to zoom, scroll or middle drag to move");
            }
            let problems = self.frame().map_or(&[][..], |f| &f.problems);
            if !problems.is_empty() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("Problems: {}", problems.len()),
                )
                .on_hover_text(problems.join("\n"));
            }
        });
    }

    fn picture(&mut self, ui: &mut egui::Ui, document: &mut Document) {
        let Some((_, Ok(frame))) = &self.drawn else {
            return;
        };
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Canvas"));
        let size = vec2(frame.width as f32, frame.height as f32);
        let area = response.rect;
        let fit = ((area.size() - Vec2::splat(MARGIN * 2.0)) / size).min_elem();
        let mut scale = self.zoom.unwrap_or(fit).clamp(*ZOOM.start(), *ZOOM.end());

        let (space, change, scroll) = ui.input(|i| {
            let space = i.key_down(Button::Space);
            (space, i.zoom_delta(), i.smooth_scroll_delta())
        });
        let hover = response.hover_pos();
        if let Some(pointer) = hover {
            self.pan += scroll;
            if change != 1.0 {
                let new = (scale * change).clamp(*ZOOM.start(), *ZOOM.end());
                // The point under the pointer stays where it is.
                let from = area.center() + self.pan - pointer;
                self.pan += from * (new / scale - 1.0);
                scale = new;
                self.zoom = Some(new);
            }
        }
        if response.dragged_by(PointerButton::Middle)
            || (space && response.dragged_by(PointerButton::Primary))
        {
            self.pan += response.drag_delta();
        }
        let rect = Rect::from_center_size(area.center() + self.pan, size * scale);
        let placed = Placed {
            corner: rect.min,
            scale,
        };
        self.placed = Some(placed);

        if let Some(texture) = &self.texture {
            let all = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
            painter.image(texture.id(), rect, all, Color32::WHITE);
        }

        let names = |hits: Vec<usize>| -> Vec<String> {
            let hits = hits.into_iter();
            hits.map(|i| frame.panes[i].name().to_string()).collect()
        };
        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let pixel = placed.to_pixels(pointer);
            let hits = names(frame.pick(pixel));
            let again = self
                .clicked
                .is_some_and(|last| placed.to_window(last).distance(pointer) < 4.0);
            let below = document.pane.as_ref().filter(|_| again);
            let below = below.and_then(|pane| hits.iter().position(|hit| hit == pane));
            let next = below.map_or(0, |i| (i + 1) % hits.len());
            document.select(hits.into_iter().nth(next));
            self.clicked = Some(pixel);
        }
        if response.secondary_clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.menu = names(frame.pick(placed.to_pixels(pointer)));
        }

        let outline = |index: usize, stroke: Stroke| {
            if let Some(corners) = frame.corners(index) {
                let points = corners.map(|p| placed.to_window(p)).to_vec();
                painter.add(Shape::closed_line(points, stroke));
            }
        };
        let screen = Rect::from_min_size(Pos2::ZERO, size).expand(0.5);
        for index in 1..frame.panes.len() {
            let outside = || {
                let mut corners = frame.corners(index).into_iter().flatten();
                corners.any(|[x, y]| !screen.contains(egui::pos2(x, y)))
            };
            if frame.is_visible(index) && (self.outlines || outside()) {
                outline(index, Stroke::new(1.0, OUTLINE));
            }
        }
        if let Some(pointer) = hover
            && let Some(&index) = frame.pick(placed.to_pixels(pointer)).first()
        {
            outline(index, Stroke::new(1.0, HOVERED));
        }
        if let Some(pane) = &document.pane
            && let Some(index) = frame.panes.iter().position(|p| p.name() == pane.as_str())
        {
            outline(index, Stroke::new(2.0, SELECTED));
        }

        response.context_menu(|ui| {
            if self.menu.is_empty() {
                ui.label("No panes here");
            }
            for name in &self.menu {
                let selected = document.pane.as_ref() == Some(name);
                if ui
                    .selectable_label(selected, format!("Select {name}"))
                    .clicked()
                {
                    document.select(Some(name.clone()));
                    ui.close();
                }
            }
        });
    }
}

fn screen_name(screen: Screen) -> &'static str {
    match screen {
        Screen::Top => "Top screen",
        Screen::Bottom => "Bottom screen",
        Screen::Tv => "TV",
        Screen::GamePad => "GamePad",
        _ => "Screen",
    }
}
