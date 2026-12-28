//! Drawing a layout of an open archive, and finding panes in the picture.

use std::collections::BTreeSet;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use lytkit_format::{Flavor, Layout, Rgba, Vec2};
use lytkit_render::{StageRenderer, Target};
use lytkit_runtime::{Binding, LayoutId, MultiAccessor, Pane, PaneType, Resources, Stage};

use crate::files::{Changed, SharedArchive, Stored, same};
use crate::history::Files;
use crate::ops::stem;
use crate::{Error, Session, Shared};

/// A console screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Screen {
    /// The top screen of the 3DS.
    Top,
    /// The bottom screen of the 3DS.
    Bottom,
    /// A TV.
    Tv,
    /// The screen of the Wii U GamePad.
    GamePad,
}

impl Screen {
    /// Width and height in pixels.
    pub fn size(self) -> (usize, usize) {
        match self {
            Screen::Top => (400, 240),
            Screen::Bottom => (320, 240),
            Screen::Tv => (1280, 720),
            Screen::GamePad => (854, 480),
        }
    }

    /// The screens of the console that a layout is for.
    pub fn choices(layout: &Layout) -> [Screen; 2] {
        match layout.flavor() {
            Flavor::Ctr => [Screen::Top, Screen::Bottom],
            _ => [Screen::Tv, Screen::GamePad],
        }
    }

    /// The smallest screen of the console that holds the layout, or else the largest.
    pub fn of(layout: &Layout) -> Screen {
        let [large, small] = Screen::choices(layout);
        let (width, height) = small.size();
        let fits = layout
            .info()
            .is_some_and(|i| i.width <= width as f32 && i.height <= height as f32);
        if fits { small } else { large }
    }
}

/// An animation to show in a preview.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    /// Path of the animation in the archive.
    pub path: String,
    /// What the animation moves.
    pub binding: Binding,
    /// The frame to show.
    pub frame: f32,
}

/// How to draw a layout.
#[derive(Debug, Clone)]
pub struct View {
    /// The screen to draw on.
    pub screen: Screen,
    /// Animations to apply, in order.
    pub poses: Vec<Pose>,
    /// Colour behind the layout.
    pub background: Rgba,
}

impl View {
    /// A view of a layout at rest, on a black screen.
    pub fn new(screen: Screen) -> View {
        View {
            screen,
            poses: Vec::new(),
            background: Rgba::new(0, 0, 0, 255),
        }
    }
}

/// All that is needed to draw one picture. It can be sent to another thread.
#[derive(Clone)]
pub struct Request {
    path: String,
    layout: Arc<Layout>,
    view: View,
    stored: Arc<Stored>,
    // The changed files apart from the layout.
    changed: Files,
    shared: Arc<Shared>,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("path", &self.path)
            .field("view", &self.view)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// What [`Preview::draw`] needs to draw a layout as it is now.
    pub fn request(&self, path: &str, view: View, shared: &Arc<Shared>) -> Result<Request, Error> {
        let mut changed = self.changed.clone();
        changed.remove(path);
        Ok(Request {
            path: path.into(),
            layout: self.layout(path)?,
            view,
            stored: self.stored.clone(),
            changed,
            shared: shared.clone(),
        })
    }
}

/// Draws layouts, and keeps decoded textures from one picture to the next.
#[derive(Debug, Default)]
pub struct Preview {
    renderer: StageRenderer,
    last: Option<(Request, Rc<Resources>)>,
}

impl Preview {
    /// A preview that has drawn nothing yet.
    pub fn new() -> Preview {
        Preview::default()
    }

    /// Draws a layout. Files that are missing or broken are listed in [`Frame::problems`].
    pub fn draw(&mut self, request: &Request) -> Frame {
        let (stage, id, problems) = self.prepare(request);
        let (width, height) = request.view.screen.size();
        let mut target = Target::new(width, height);
        target.clear(request.view.background);
        self.renderer.render(&stage, id, &mut target);
        target.make_opaque();
        Frame {
            width,
            height,
            pixels: target.into_pixels(),
            panes: panes_of(&stage, id),
            problems: problems.into_iter().collect(),
        }
    }

    /// The panes as [`Preview::draw`] would draw them, without the work of drawing.
    pub fn place(&mut self, request: &Request) -> Vec<Pane> {
        let (stage, id, _) = self.prepare(request);
        panes_of(&stage, id)
    }

    fn prepare(&mut self, request: &Request) -> (Stage, LayoutId, BTreeSet<String>) {
        let resources = self.resources(request);
        let mut problems = BTreeSet::new();
        let name = stem(&request.path);
        let mut layout = lytkit_runtime::Layout::new(request.layout.clone(), name);
        if let Err(error) = layout.resolve_parts(&resources) {
            problems.insert(error.to_string());
        }
        find_missing(&layout, &resources, &mut problems);
        for pose in &request.view.poses {
            match layout.create_animation(&resources, &pose.path, &pose.binding) {
                Ok(id) => {
                    if let Some(animation) = layout.animation_mut(id) {
                        animation.stop();
                        animation.set_frame(pose.frame);
                    }
                }
                Err(error) => {
                    problems.insert(error.to_string());
                }
            }
        }
        layout.update(0.0);

        let mut stage = Stage::new();
        let id = stage.add(layout, resources);
        stage.calculate(id);
        (stage, id, problems)
    }

    // The files of the last picture, if they are the same, since they keep the decoded textures.
    fn resources(&mut self, request: &Request) -> Rc<Resources> {
        if let Some((last, resources)) = &self.last
            && last.has_same_files(request)
        {
            return resources.clone();
        }
        let mut files = MultiAccessor::new();
        files.push(Changed {
            stored: request.stored.clone(),
            files: request.changed.clone(),
        });
        for archive in &request.shared.archives {
            files.push(SharedArchive(archive.clone()));
        }
        let resources = Resources::new(files);
        for (name, font) in &request.shared.fonts {
            resources.register_font(name, font.clone());
        }
        resources.set_system_font(request.shared.system_font.clone());
        let resources = Rc::new(resources);
        self.renderer.clear_cache();
        self.last = Some((request.clone(), resources.clone()));
        resources
    }
}

impl Request {
    /// Path of the layout.
    pub fn path(&self) -> &str {
        &self.path
    }

    fn has_same_files(&self, other: &Request) -> bool {
        Arc::ptr_eq(&self.stored, &other.stored)
            && Arc::ptr_eq(&self.shared, &other.shared)
            && self.changed.len() == other.changed.len()
            && self
                .changed
                .iter()
                .zip(&other.changed)
                .all(|((a, x), (b, y))| a == b && same(x, y))
    }
}

/// A drawn layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Red, green, blue and alpha of each pixel, by rows from the top.
    pub pixels: Vec<u8>,
    /// The panes as they were drawn, parents before children.
    pub panes: Vec<Pane>,
    /// Files that are missing or cannot be used.
    pub problems: Vec<String>,
}

impl Frame {
    /// The corners of a pane in pixels: top left, top right, bottom right, bottom left.
    pub fn corners(&self, pane: usize) -> Option<[[f32; 2]; 4]> {
        let pane = self.panes.get(pane)?;
        let start = pane.top_left();
        let (w, h) = (pane.size.x, pane.size.y);
        Some([(0.0, 0.0), (w, 0.0), (w, -h), (0.0, -h)].map(|(x, y)| {
            let p = Vec2::new(start.x + x, start.y + y);
            self.to_pixels(pane.global_matrix().transform_2d(p))
        }))
    }

    /// The pixel position of a layout point.
    pub fn to_pixels(&self, p: Vec2) -> [f32; 2] {
        [
            self.width as f32 / 2.0 + p.x,
            self.height as f32 / 2.0 - p.y,
        ]
    }

    /// The layout point at a pixel position.
    pub fn to_layout(&self, [x, y]: [f32; 2]) -> Vec2 {
        Vec2::new(x - self.width as f32 / 2.0, self.height as f32 / 2.0 - y)
    }

    /// True if a pane and all its parents are visible.
    pub fn is_visible(&self, pane: usize) -> bool {
        let mut at = Some(pane);
        while let Some(pane) = at {
            match self.panes.get(pane) {
                Some(p) if p.visible => at = p.parent(),
                _ => return false,
            }
        }
        true
    }

    /// The visible panes at a pixel position, best match first.
    ///
    /// Panes that draw something come before the others, and panes on top before those below. The root
    /// pane is left out.
    pub fn pick(&self, position: [f32; 2]) -> Vec<usize> {
        let point = self.to_layout(position);
        let hits = (1..self.panes.len())
            .rev()
            .filter(|&i| self.panes[i].hit_test(point) && self.is_visible(i));
        let (mut drawn, others): (Vec<usize>, Vec<usize>) = hits
            .partition(|&i| !matches!(self.panes[i].kind(), PaneType::Null | PaneType::Bounding));
        drawn.extend(others);
        drawn
    }
}

fn panes_of(stage: &Stage, id: LayoutId) -> Vec<Pane> {
    let layout = stage.layout(id);
    layout.map(|l| l.panes().to_vec()).unwrap_or_default()
}

fn find_missing(
    layout: &lytkit_runtime::Layout,
    resources: &Resources,
    problems: &mut BTreeSet<String>,
) {
    let file = layout.resource();
    for name in file.textures() {
        if let Err(error) = resources.texture(name) {
            problems.insert(error.to_string());
        }
    }
    for name in file.fonts() {
        if resources.font(name).is_none() {
            problems.insert(format!("{name}: not found"));
        }
    }
    if file.flavor() != Flavor::Cafe {
        return;
    }
    for (index, node) in file.panes().enumerate() {
        if let Some(part) = layout.part(index) {
            find_missing(part, resources, problems);
        } else if let Ok(Some(part)) = node.pane.cafe_part()
            && !part.layout_base().is_empty()
        {
            let name = format!("{}.bflyt", part.layout_base());
            if resources.find(&name).is_none() {
                problems.insert(format!("{name}: not found"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_testkit::fixtures;

    #[test]
    fn textures_are_kept_until_a_file_changes() {
        let path = "blyt/layout.bclyt";
        let mut session = Session::open(&fixtures::visible_archive()).unwrap();
        let mut shared = Arc::new(Shared::new());
        let mut preview = Preview::new();
        let mut files = |session: &Session, shared: &Arc<Shared>| {
            let request = session.request(path, View::new(Screen::Top), shared);
            preview.draw(&request.unwrap());
            Rc::as_ptr(&preview.last.as_ref().unwrap().1)
        };
        let first = files(&session, &shared);
        session.delete_pane(path, "T_Text").unwrap();
        assert_eq!(files(&session, &shared), first);

        let texture = "timg/texture_09.bclim";
        let data = session.bytes(texture).unwrap().to_vec();
        session
            .change("Texture", |c| {
                let mut data = data.clone();
                data[0] ^= 1;
                c.set_bytes(texture, data)
            })
            .unwrap();
        let kept = files(&session, &shared);
        assert_ne!(kept, first);
        assert_eq!(files(&session, &shared), kept);
        Arc::make_mut(&mut shared);
        shared = Arc::new((*shared).clone());
        assert_ne!(files(&session, &shared), kept);
    }
}
