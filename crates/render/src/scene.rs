//! Scenes: several layouts drawn into one target, the way an app builds a screen.

use alloc::vec::Vec;

use lytkit_format::{Rgba, Vec2};
use lytkit_runtime::{Layout, Resources, StereoView};

use crate::draw::Renderer;
use crate::raster::ColorRounding;
use crate::target::Target;

/// One layout of a scene and where its files come from.
#[derive(Debug)]
pub struct Layer<'a> {
    /// The layout. A scene sets its offset and works out its matrices before drawing it.
    pub layout: Layout,
    /// Where its textures and fonts come from.
    pub resources: &'a Resources,
    /// Where the layout sits, in layout units with Y up, from the screen centre.
    pub offset: Vec2,
}

/// Layouts drawn in order over a clear colour.
#[derive(Debug, Default)]
pub struct Scene<'a> {
    /// The colour the target is filled with first; `None` draws over what is there.
    pub clear: Option<Rgba>,
    /// The colour bounding panes are outlined with; `None`, the default, leaves them out.
    pub bounding_outline: Option<Rgba>,
    /// How vertex colours are rounded; nearest by default.
    pub color_rounding: ColorRounding,
    /// The eye to draw for; one image without shifts by default.
    pub view: StereoView,
    /// The layouts, drawn first to last.
    pub layers: Vec<Layer<'a>>,
}

impl<'a> Scene<'a> {
    /// An empty scene over opaque black.
    pub fn new() -> Scene<'a> {
        Scene {
            clear: Some(Rgba::new(0, 0, 0, 255)),
            bounding_outline: None,
            color_rounding: ColorRounding::Nearest,
            view: StereoView::default(),
            layers: Vec::new(),
        }
    }

    /// Adds a layout at `offset`, drawn after the ones before it. Returns its index.
    pub fn push(&mut self, layout: Layout, resources: &'a Resources, offset: Vec2) -> usize {
        self.layers.push(Layer {
            layout,
            resources,
            offset,
        });
        self.layers.len() - 1
    }

    /// Draws every layer into `target`, then makes it opaque, as a screen shows it.
    pub fn render(&mut self, target: &mut Target) {
        if let Some(c) = self.clear {
            target.clear(c);
        }
        let mut renderers: Vec<Renderer<'a>> = Vec::new();
        for layer in &mut self.layers {
            layer.layout.set_offset(layer.offset);
            layer.layout.calculate();
            let at = renderers
                .iter()
                .position(|r| core::ptr::eq(r.resources(), layer.resources));
            let renderer = match at {
                Some(i) => &mut renderers[i],
                None => {
                    renderers.push(Renderer::new(layer.resources));
                    renderers.last_mut().expect("just pushed")
                }
            };
            renderer.bounding_outline = self.bounding_outline;
            renderer.color_rounding = self.color_rounding;
            renderer.view = self.view;
            renderer.render(&layer.layout, target);
        }
        target.make_opaque();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::Screen;
    use alloc::sync::Arc;
    use lytkit_runtime::{DarcAccessor, Eye};
    use lytkit_testkit::fixtures;

    fn resources() -> Resources {
        let data = fixtures::all()
            .into_iter()
            .find(|(n, _)| n == "archive_LZ.bin")
            .unwrap()
            .1;
        Resources::new(DarcAccessor::read(&data).unwrap())
    }

    fn layout() -> Layout {
        let mut file = fixtures::layout();
        let m = &mut file.materials_mut().unwrap()[1];
        m.tev_stages.clear();
        m.alpha_compare = None;
        Layout::new(Arc::new(file), "layout")
    }

    #[test]
    fn clears_and_stacks_in_order() {
        let res = resources();
        let mut t = Target::for_screen(Screen::Top);
        let mut empty = Scene::new();
        empty.clear = Some(Rgba::new(1, 2, 3, 4));
        empty.render(&mut t);
        assert_eq!(t.pixel(0, 0), [1, 2, 3, 255]);

        let mut one = Scene::new();
        one.push(layout(), &res, Vec2::default());
        let mut a = Target::for_screen(Screen::Top);
        one.render(&mut a);

        // The same layout moved right draws the same picture shifted.
        let mut moved = Scene::new();
        moved.push(layout(), &res, Vec2::new(10.0, 0.0));
        let mut b = Target::for_screen(Screen::Top);
        moved.render(&mut b);
        assert_ne!(a, b);
        let left = |t: &Target| {
            (0..t.width())
                .find(|&x| (0..t.height()).any(|y| t.pixel(x, y)[..3] != [0, 0, 0]))
                .unwrap()
        };
        assert!(left(&b).abs_diff(left(&a) + 10) <= 1);

        // A second layer draws over the first.
        let mut two = Scene::new();
        two.push(layout(), &res, Vec2::default());
        two.push(layout(), &res, Vec2::new(10.0, 0.0));
        let mut c = Target::for_screen(Screen::Top);
        two.render(&mut c);
        assert_ne!(c, a);
        assert_ne!(c, b);
    }

    #[test]
    fn eyes_shift_panes_by_depth() {
        let res = resources();
        // The picture alone, at a depth and moved sideways.
        let draw = |z: f32, x: f32, eye: Eye| {
            let mut lyt = layout();
            for name in ["T_Text", "W_Window"] {
                lyt.find_pane_mut(name).unwrap().visible = false;
            }
            let pic = lyt.find_pane_mut("P_Picture").unwrap();
            pic.translate.z = z;
            pic.translate.x += x;
            // The root turns its children, so sideways here is sideways on the screen only when upright.
            lyt.panes_mut()[0].rotate = Default::default();
            let mut scene = Scene::new();
            scene.view = StereoView::new(eye, 1.0);
            scene.push(lyt, &res, Vec2::default());
            let mut target = Target::for_screen(Screen::Top);
            scene.render(&mut target);
            target
        };
        let worst = |a: &Target, b: &Target| {
            let pairs = a.pixels().iter().zip(b.pixels());
            pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
        };
        let plain = draw(5.0, 0.0, Eye::None);
        // At Z = 5 and a full slider, each eye moves the pane by 1.2866 units.
        assert!(worst(&draw(5.0, 0.0, Eye::Left), &draw(5.0, 1.2866, Eye::None)) <= 1);
        assert!(worst(&draw(5.0, 0.0, Eye::Right), &draw(5.0, -1.2866, Eye::None)) <= 1);
        assert_ne!(draw(5.0, 0.0, Eye::Left), plain);
        assert_eq!(draw(0.0, 0.0, Eye::Left), plain);
    }

    #[test]
    fn outlines_bounding_panes_on_request() {
        let res = resources();
        let mut lyt = layout();
        for name in ["P_Picture", "T_Text", "W_Window"] {
            let i = lyt.pane_index(name).unwrap();
            lyt.panes_mut()[i].alpha = 0;
        }
        let mut scene = Scene::new();
        scene.clear = Some(Rgba::new(0, 0, 0, 0));
        scene.push(lyt, &res, Vec2::default());
        let mut off = Target::for_screen(Screen::Top);
        scene.render(&mut off);
        assert!(off.pixels().chunks(4).all(|p| p[..3] == [0, 0, 0]));

        scene.bounding_outline = Some(Rgba::new(255, 0, 255, 255));
        let mut on = Target::for_screen(Screen::Top);
        scene.render(&mut on);
        let lit = on
            .pixels()
            .chunks(4)
            .filter(|p| p[..3] == [255, 0, 255])
            .count();
        // A 32 × 32 box has about 4 × 32 outline pixels.
        assert!((100..200).contains(&lit), "{lit}");
    }
}
