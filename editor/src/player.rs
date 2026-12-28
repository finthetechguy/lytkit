//! Animations that are shown on the layout. They never change the archive.

use eframe::egui;
use lytkit_format::Layout;
use lytkit_runtime::Binding;
use lytkit_session::{FileKind, Pose, Session};

use crate::{Document, fields};

/// Frames per second on both consoles.
const SPEED: f32 = 60.0;

/// The animations that are shown, and the frame that they are at.
#[derive(Debug, Default)]
pub struct Player {
    shown: Vec<Shown>,
    frame: f32,
    playing: bool,
    repeat: bool,
}

#[derive(Debug)]
struct Shown {
    path: String,
    binding: Binding,
}

/// The number of frames of an animation, and whether it repeats.
fn length(session: &Session, path: &str) -> (f32, bool) {
    let animation = session.animation(path).ok();
    let info = animation.as_ref().and_then(|a| a.info());
    // An animation without a length is one pose.
    info.map_or((1.0, false), |i| {
        (f32::from(i.frame_size.max(1)), i.looped != 0)
    })
}

impl Player {
    /// True if the layout is shown with an animation.
    pub fn is_active(&self) -> bool {
        !self.shown.is_empty()
    }

    /// True if an animation file is shown.
    pub fn shows(&self, path: &str) -> bool {
        self.shown.iter().any(|shown| shown.path == path)
    }

    /// True while the frame moves on by itself.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The whole frame that is shown.
    pub fn frame(&self) -> f32 {
        self.frame.floor()
    }

    /// Shows an animation file as it is made to be used, or stops showing it.
    pub fn toggle(&mut self, session: &Session, path: &str) {
        if self.shows(path) {
            self.shown.retain(|shown| shown.path != path);
        } else {
            if self.shown.is_empty() {
                self.repeat = length(session, path).1;
            }
            self.shown.push(Shown {
                path: path.into(),
                binding: Binding::default(),
            });
        }
        if self.shown.is_empty() {
            (self.frame, self.playing) = (0.0, false);
        }
        self.frame = self.frame.min(self.size(session) - 1.0);
    }

    /// The number of frames of the longest animation.
    fn size(&self, session: &Session) -> f32 {
        let sizes = self
            .shown
            .iter()
            .map(|shown| length(session, &shown.path).0);
        sizes.fold(1.0, f32::max)
    }

    /// What the preview shows at the current frame.
    pub(crate) fn poses(&self, session: &Session) -> Vec<Pose> {
        let poses = self.shown.iter().map(|shown| {
            let (size, repeats) = length(session, &shown.path);
            let frame = self.frame();
            Pose {
                path: shown.path.clone(),
                binding: shown.binding.clone(),
                // A short animation repeats, or stays at its end, while a longer one goes on.
                frame: if repeats {
                    frame % size
                } else {
                    frame.min(size - 1.0)
                },
            }
        });
        poses.collect()
    }

    /// Moves on by the time that has passed.
    pub(crate) fn advance(&mut self, session: &Session, seconds: f32) {
        if !self.playing {
            return;
        }
        let size = self.size(session);
        self.frame += seconds * SPEED;
        if self.repeat {
            self.frame %= size;
        } else if self.frame >= size - 1.0 {
            self.frame = size - 1.0;
            self.playing = false;
        }
    }

    fn play(&mut self, session: &Session) {
        self.playing = !self.playing;
        if self.playing && self.frame() >= self.size(session) - 1.0 {
            self.frame = 0.0;
        }
    }
}

/// Shows the controls, and the animations with what they move.
pub(crate) fn show(ui: &mut egui::Ui, document: &mut Document) {
    let Some(Ok(layout)) = document.current() else {
        return;
    };
    let names = document.files(FileKind::Animation);
    let session = &document.session;
    let player = &mut document.player;
    let layout_path = document.layout.as_deref().unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.menu_button("Animations", |ui| {
            if let Some(path) = menu(ui, player, layout_path, &names) {
                player.toggle(session, &path);
            }
        });
        if !player.is_active() {
            ui.weak("Choose an animation to see it on the layout.");
            return;
        }
        let last = player.size(session) - 1.0;
        let text = if player.playing { "Pause" } else { "Play" };
        if ui
            .add_enabled(last > 0.0, egui::Button::new(text))
            .clicked()
        {
            player.play(session);
        }
        ui.checkbox(&mut player.repeat, "Repeat");
        let mut frame = player.frame().min(last);
        let mut moved = fields::number(ui, "Frame number", "", &mut frame, 1.0);
        ui.label(format!("of {last}"));
        ui.spacing_mut().slider_width = (ui.available_width() - 16.0).max(60.0);
        let slider = egui::Slider::new(&mut frame, 0.0..=last)
            .integer()
            .show_value(false);
        let slider = ui.add_enabled(last > 0.0, slider);
        fields::name(&slider, "Frame");
        moved |= slider.changed();
        if moved {
            player.frame = frame.round().clamp(0.0, last);
            player.playing = false;
        }
    });
    let mut removed = None;
    for shown in &mut player.shown {
        ui.horizontal_wrapped(|ui| {
            let remove = ui.small_button("×");
            fields::name(&remove, &format!("Stop showing {}", shown.path));
            if remove.clicked() {
                removed = Some(shown.path.clone());
            }
            ui.label(file_name(&shown.path)).on_hover_text(&shown.path);
            choose_binding(ui, session, &layout, shown);
        });
    }
    if player.is_active() {
        ui.weak("Panes cannot be dragged while an animation is shown, and saving leaves it out.");
    }
    if let Some(path) = removed {
        player.toggle(session, &path);
    }
}

/// The animations of the archive, those of the layout first. Returns the one that was clicked.
fn menu(ui: &mut egui::Ui, player: &Player, layout: &str, names: &[String]) -> Option<String> {
    let start = format!("{}_", stem(layout));
    let (own, others): (Vec<_>, Vec<_>) = names
        .iter()
        .partition(|path| file_name(path).starts_with(&start));
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .max_height(400.0)
        .show(ui, |ui| {
            let split = !own.is_empty() && !others.is_empty();
            for (i, path) in own.iter().chain(&others).enumerate() {
                if split && i == own.len() {
                    ui.separator();
                    ui.weak("Other animations");
                }
                let mut on = player.shows(path);
                if ui.checkbox(&mut on, file_name(path)).clicked() {
                    clicked = Some(path.to_string());
                }
            }
        });
    clicked
}

fn choose_binding(ui: &mut egui::Ui, session: &Session, layout: &Layout, shown: &mut Shown) {
    let animation = session.animation(&shown.path).ok();
    let made_for = animation.map(|a| a.group_names()).unwrap_or_default();
    let file = match made_for.as_slice() {
        [] => "As in the file (whole layout)".to_string(),
        names => format!("As in the file ({})", names.join(", ")),
    };
    let mut bindings = vec![
        (Binding::default(), file),
        (Binding::whole_layout(), "Whole layout".into()),
    ];
    // The root group holds no panes.
    for group in layout.group_names().into_iter().skip(1) {
        let below = format!("{group} and panes below");
        bindings.push((Binding::group_with_descendants(&group), below));
        bindings.push((Binding::group(&group), group));
    }
    let now = bindings.iter().position(|(b, _)| *b == shown.binding);
    let options = bindings.iter().enumerate();
    let options: Vec<_> = options.map(|(i, (_, text))| (i, text.clone())).collect();
    let mut chosen = now.unwrap_or(0);
    if fields::choice(
        ui,
        &format!("Panes moved by {}", shown.path),
        &mut chosen,
        &options,
    ) {
        shown.binding = bindings.swap_remove(chosen).0;
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn stem(path: &str) -> &str {
    let file = file_name(path);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}
