//! The picture of the layout, with zoom, outlines and selection.

use std::time::Duration;

use eframe::egui::{
    self, Color32, Key as Button, PointerButton, Pos2, Rect, Sense, Shape, Stroke, TextureFilter,
    TextureHandle, TextureOptions, Vec2, WidgetInfo, vec2,
};
use lytkit_runtime::Pane;
use lytkit_session::{Frame, Pose, Preview, Request, Screen, View};

use crate::Document;
use crate::drag::{self, Drag, handle_at, handles};
use crate::settings::Settings;
use crate::worker::Worker;
use web_time::Instant;

const ZOOM: std::ops::RangeInclusive<f32> = 0.1..=32.0;
/// Room around the screen when it fits the window.
const MARGIN: f32 = 16.0;
const SELECTED: Color32 = Color32::from_rgb(255, 170, 40);
const HOVERED: Color32 = Color32::from_rgb(90, 190, 255);
const OUTLINE: Color32 = Color32::from_gray(130);

/// Names a picture, so that it is drawn again only if something changed.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    place: Place,
    state: u64,
    shared: u64,
    poses: Vec<Pose>,
    // True if only the places of the panes are new.
    outlines: bool,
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

/// A finished job.
enum Done {
    Drawn(Frame, Duration),
    Placed(Vec<Pane>),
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
    worker: Worker<Job, Done>,
    // A drag moves only the outline if a picture takes longer than this.
    pub(crate) slow: Option<Duration>,
    last: Duration,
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
    drag: Option<Drag>,
    nudging: bool,
}

impl Canvas {
    pub(crate) fn new(context: &egui::Context) -> Canvas {
        let draw = |preview: &mut Preview, job: &Job| {
            if job.key.outlines {
                return Done::Placed(preview.place(&job.request));
            }
            let start = Instant::now();
            let frame = preview.draw(&job.request);
            Done::Drawn(frame, start.elapsed())
        };
        Canvas {
            worker: Worker::new(context.clone(), draw),
            // A browser draws on the same thread as the window.
            slow: cfg!(target_arch = "wasm32").then_some(Duration::from_millis(50)),
            last: Duration::ZERO,
            asked: None,
            drawn: None,
            texture: None,
            zoom: None,
            pan: Vec2::ZERO,
            placed: None,
            outlines: false,
            clicked: None,
            menu: Vec::new(),
            drag: None,
            nudging: false,
        }
    }

    /// The last picture.
    pub(crate) fn frame(&self) -> Option<&Frame> {
        self.drawn.as_ref()?.1.as_ref().ok()
    }

    /// Lets go of the pane that is dragged.
    pub(crate) fn let_go(&mut self) {
        self.drag = None;
        self.nudging = false;
    }

    /// True if a newer picture is on its way.
    pub(crate) fn is_drawing(&self) -> bool {
        self.asked.as_ref() != self.drawn.as_ref().map(|(key, _)| key)
    }

    /// The place in the window of a pixel of the picture.
    pub(crate) fn window_position(&self, pixel: [f32; 2]) -> Option<Pos2> {
        Some(self.placed?.to_window(pixel))
    }

    pub(crate) fn prepare(
        &mut self,
        ui: &egui::Ui,
        id: u64,
        document: &Document,
        settings: &Settings,
    ) {
        let Some(layout) = document.layout.clone() else {
            (self.asked, self.drawn) = (None, None);
            return;
        };
        let place = Place {
            document: id,
            layout,
            screen: document.screen,
        };
        self.draw(ui, place, document, settings);
    }

    /// Shows the picture and applies a drag.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        document: &mut Document,
    ) -> Result<(), String> {
        if document.layout.is_none() {
            ui.centered_and_justified(|ui| ui.label("This archive has no layouts."));
            return Ok(());
        }
        self.toolbar(ui, document);
        match &self.drawn {
            Some((_, Ok(_))) => return self.picture(ui, document),
            Some((_, Err(error))) => {
                ui.centered_and_justified(|ui| ui.label(error));
            }
            None => {
                ui.centered_and_justified(|ui| ui.label("Drawing…"));
            }
        }
        Ok(())
    }

    /// Asks for a new picture if something changed, and takes a finished one.
    fn draw(&mut self, ui: &egui::Ui, place: Place, document: &Document, settings: &Settings) {
        if self.asked.as_ref().is_none_or(|key| key.place != place) {
            self.drawn = None;
            self.placed = None;
            (self.zoom, self.pan, self.clicked) = (None, Vec2::ZERO, None);
            self.drag = None;
        }
        let key = Key {
            place,
            state: document.session.state(),
            shared: settings.version(),
            poses: document.player.poses(&document.session),
            outlines: self.drag.is_some() && self.slow.is_some_and(|slow| self.last > slow),
        };
        if self.asked.as_ref() != Some(&key) {
            self.asked = Some(key.clone());
            let mut view = View::new(key.place.screen);
            view.poses.clone_from(&key.poses);
            let session = &document.session;
            match session.request(&key.place.layout, view, settings.shared()) {
                Ok(request) => self.worker.send(Job { key, request }),
                Err(error) => self.drawn = Some((key, Err(error.to_string()))),
            }
        }
        while let Some((job, done)) = self.worker.receive() {
            let asked = self.asked.as_ref();
            if asked.is_none_or(|key| key.place != job.key.place) {
                continue;
            }
            let frame = match done {
                Some(Done::Drawn(frame, time)) => {
                    self.last = time;
                    self.upload(ui.ctx(), &frame);
                    Ok(frame)
                }
                Some(Done::Placed(panes)) => {
                    // The old picture stays until the drag is over.
                    if let Some((key, Ok(frame))) = &mut self.drawn {
                        (*key, frame.panes) = (job.key, panes);
                    }
                    continue;
                }
                None => Err("The layout cannot be drawn.".into()),
            };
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
        ui.horizontal_wrapped(|ui| {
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
        });
    }

    fn picture(&mut self, ui: &mut egui::Ui, document: &mut Document) -> Result<(), String> {
        let Some((key, Ok(frame))) = &self.drawn else {
            return Ok(());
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

        // A drag would store the place that an animation gives a pane.
        let posed = document.player.is_active() || !key.poses.is_empty();
        let grips = |name: &Option<String>| -> Vec<drag::Handle> {
            if posed {
                return Vec::new();
            }
            let index = |name: &String| frame.panes.iter().position(|p| p.name() == name.as_str());
            // The root pane is as large as the screen, so a drag of it would mostly be a mistake.
            let index = name.as_ref().and_then(index).filter(|&i| i > 0);
            let corners = index.and_then(|i| frame.corners(i));
            corners.map_or(Vec::new(), |c| handles(c.map(|p| placed.to_window(p))))
        };
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started_by(PointerButton::Primary)
            && !space
            && let Some(press) = press
        {
            let pixel = placed.to_pixels(press);
            let hits = names(frame.pick(pixel));
            let handle = handle_at(&grips(&document.pane), press);
            let inside = document.pane.as_ref().is_some_and(|p| hits.contains(p));
            if handle.is_none() && !inside {
                document.select(hits.into_iter().next());
            }
            let pane = document.selected().filter(|_| !posed);
            let edge = handle.map(|h| h.edge);
            self.drag = pane.and_then(|pane| Drag::new(frame, pane, pixel, edge));
            if self.drag.is_some() {
                document.session.begin_gesture();
            }
        }
        let mut result = Ok(());
        if let Some(drag) = &self.drag {
            let (cancel, modifiers) = ui.input(|i| (i.key_pressed(Button::Escape), i.modifiers));
            if cancel {
                document.session.cancel_gesture();
                self.drag = None;
            } else {
                if let Some(pointer) = response.interact_pointer_pos()
                    && let to = placed.to_pixels(pointer)
                    && let Some(pane) = drag.pane(to, modifiers.alt, modifiers.shift)
                    && document.selected().is_some_and(|old| old != pane)
                {
                    result = document.edit_pane(drag.label(), pane);
                }
                if result.is_err() || !response.dragged_by(PointerButton::Primary) {
                    document.session.end_gesture();
                    self.drag = None;
                }
            }
        }

        let arrows = [
            (Button::ArrowLeft, [-1.0, 0.0]),
            (Button::ArrowRight, [1.0, 0.0]),
            (Button::ArrowUp, [0.0, -1.0]),
            (Button::ArrowDown, [0.0, 1.0]),
        ];
        // A focused field uses the arrow keys itself.
        if self.drag.is_none() && ui.memory(|m| m.focused().is_none()) {
            for (arrow, [x, y]) in arrows {
                let (times, fast) = ui.input(|i| (i.num_presses(arrow), i.modifiers.shift));
                let far = times as f32 * if fast { 10.0 } else { 1.0 };
                if times > 0
                    && !grips(&document.pane).is_empty()
                    && let Some(pane) = document.selected()
                    && let Some(pane) = drag::nudge(frame, pane, [x * far, y * far])
                {
                    if !self.nudging {
                        document.session.begin_gesture();
                        self.nudging = true;
                    }
                    result = document.edit_pane("Position", pane);
                }
            }
        }
        if self.nudging && !ui.input(|i| arrows.iter().any(|(key, _)| i.key_down(*key))) {
            document.session.end_gesture();
            self.nudging = false;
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
            && self.drag.is_none()
            && let Some(&index) = frame.pick(placed.to_pixels(pointer)).first()
        {
            outline(index, Stroke::new(1.0, HOVERED));
        }
        if let Some(pane) = &document.pane
            && let Some(index) = frame.panes.iter().position(|p| p.name() == pane.as_str())
        {
            outline(index, Stroke::new(2.0, SELECTED));
        }
        let handles = grips(&document.pane);
        for handle in &handles {
            let square = Rect::from_center_size(handle.at, Vec2::splat(7.0));
            painter.rect_filled(square, 1.0, SELECTED);
        }
        let handle = hover.and_then(|pointer| handle_at(&handles, pointer));
        if let Some(handle) = handle.filter(|_| self.drag.is_none()) {
            ui.ctx().set_cursor_icon(handle.cursor);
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
        result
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
