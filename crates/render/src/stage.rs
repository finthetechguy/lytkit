//! Drawing the layouts of a [`Stage`], with the layouts attached to them.

use alloc::rc::Rc;
use alloc::vec::Vec;

use lytkit_format::Rgba;
use lytkit_runtime::{LayoutId, Resources, Stage, StereoView};

use crate::draw::{Cache, Renderer};
use crate::raster::ColorRounding;
use crate::target::Target;

/// Draws layouts of a stage, keeping decoded textures between draws.
#[derive(Debug, Default)]
pub struct StageRenderer {
    /// The colour bounding panes are outlined with; `None`, the default, leaves them out.
    pub bounding_outline: Option<Rgba>,
    /// How vertex colours are rounded; nearest by default.
    pub color_rounding: ColorRounding,
    /// The eye to draw for; one image without shifts by default.
    pub view: StereoView,
    caches: Vec<(Rc<Resources>, Cache)>,
}

impl StageRenderer {
    /// A renderer with nothing decoded yet.
    pub fn new() -> StageRenderer {
        StageRenderer::default()
    }

    /// Draws a layout and the layouts attached to it into `target`, using the matrices from the last
    /// [`Stage::calculate`]. Does nothing for an attached layout, since its parent draws it.
    pub fn render(&mut self, stage: &Stage, id: LayoutId, target: &mut Target) {
        for run in stage.draw_order(id).chunk_by(|a, b| a.0 == b.0) {
            let id = run[0].0;
            let (Some(layout), Some(resources)) = (stage.layout(id), stage.resources(id)) else {
                continue;
            };
            let panes: Vec<usize> = run.iter().map(|&(_, pane)| pane).collect();
            let cache = self.cache(resources);
            let mut renderer = Renderer::new(resources);
            renderer.cache = core::mem::take(&mut self.caches[cache].1);
            renderer.bounding_outline = self.bounding_outline;
            renderer.color_rounding = self.color_rounding;
            renderer.view = self.view;
            renderer.draw_panes(layout, &panes, target);
            self.caches[cache].1 = renderer.cache;
        }
    }

    /// Drops every decoded texture and glyph sheet, and the resources they came from.
    pub fn clear_cache(&mut self) {
        self.caches.clear();
    }

    fn cache(&mut self, resources: &Rc<Resources>) -> usize {
        let found = self
            .caches
            .iter()
            .position(|(r, _)| Rc::ptr_eq(r, resources));
        found.unwrap_or_else(|| {
            self.caches.push((resources.clone(), Cache::default()));
            self.caches.len() - 1
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::Screen;
    use alloc::sync::Arc;
    use lytkit_format::{Vec2, Vec3};
    use lytkit_runtime::{DarcAccessor, Layout};
    use lytkit_testkit::fixtures;

    fn resources() -> Rc<Resources> {
        let files = fixtures::all();
        let (_, data) = files.iter().find(|(n, _)| n == "archive_LZ.bin").unwrap();
        Rc::new(Resources::new(DarcAccessor::read(data).unwrap()))
    }

    fn layout() -> Layout {
        let mut file = fixtures::layout();
        for m in file.materials_mut().unwrap() {
            m.tev_stages.clear();
            m.alpha_compare = None;
        }
        Layout::new(Arc::new(file), "layout")
    }

    fn draw(stage: &mut Stage, ids: &[LayoutId]) -> Target {
        let mut target = Target::for_screen(Screen::Top);
        let mut renderer = StageRenderer::new();
        stage.calculate_all();
        for &id in ids {
            renderer.render(stage, id, &mut target);
        }
        target
    }

    #[test]
    fn matches_the_plain_renderer() {
        let res = resources();
        let mut plain = layout();
        plain.calculate();
        let mut want = Target::for_screen(Screen::Top);
        Renderer::new(&res).render(&plain, &mut want);

        let mut stage = Stage::new();
        let id = stage.add(layout(), res);
        assert_eq!(draw(&mut stage, &[id]), want);
    }

    #[test]
    fn attached_layouts_draw_in_place() {
        // Separate resources, so each layout keeps its own decoded textures.
        let mut stage = Stage::new();
        let page = stage.add(layout(), resources());
        let button = stage.add(layout(), resources());
        for id in [page, button] {
            let root = &mut stage.layout_mut(id).unwrap().panes_mut()[0];
            root.translate = Vec3::default();
            root.rotate = Vec3::default();
        }
        // The last pane, so the attached layout draws after everything else on the page.
        let part = stage
            .layout_mut(page)
            .unwrap()
            .find_pane_mut("N_Part")
            .unwrap();
        part.translate = Vec3::new(30.0, -20.0, 0.0);
        part.rotate = Vec3::default();
        stage.attach_to(button, page, "N_Part").unwrap();
        let attached = draw(&mut stage, &[page]);
        assert_eq!(
            draw(&mut stage, &[page, button]),
            attached,
            "drawing an attached layout by itself adds nothing"
        );

        stage.detach(button);
        let alone = draw(&mut stage, &[page]);
        assert_ne!(alone, attached);
        stage
            .layout_mut(button)
            .unwrap()
            .set_offset(Vec2::new(30.0, -20.0));
        assert_eq!(draw(&mut stage, &[page, button]), attached);

        stage.attach_to(button, page, "N_Part").unwrap();
        stage
            .layout_mut(button)
            .unwrap()
            .set_offset(Vec2::default());
        let page_layout = stage.layout_mut(page).unwrap();
        page_layout.find_pane_mut("N_Part").unwrap().visible = false;
        assert_eq!(draw(&mut stage, &[page]), alone);
    }
}
