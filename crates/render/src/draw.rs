//! Drawing a layout instance.
//!
//! The pane tree is walked parents first. A hidden pane hides its children, and a pane whose alpha
//! after inheriting is zero is not drawn, though its children still are.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lytkit_format::layout::PaneNode;
use lytkit_format::{TexCoords, Vec2};
use lytkit_runtime::{Layout, Pane, PaneType, Resources};

use crate::blend::BlendState;
use crate::raster::{Fragment, Shader, Vertex, draw_quad};
use crate::target::Target;
use crate::tev::TevProgram;
use crate::texture::{Sampler, TextureImage};

/// A material ready to colour fragments: its texture maps, TEV program and blend state.
#[derive(Debug, Clone)]
pub struct MaterialShader {
    samplers: Vec<Sampler>,
    tev: TevProgram,
    blend: BlendState,
}

impl MaterialShader {
    /// A shader from its parts. Texture maps past the third are ignored.
    pub fn new(samplers: Vec<Sampler>, tev: TevProgram, blend: BlendState) -> MaterialShader {
        MaterialShader {
            samplers,
            tev,
            blend,
        }
    }
}

impl Shader for MaterialShader {
    fn shade(&self, frag: &Fragment, dst: [u8; 4]) -> Option<[u8; 4]> {
        let mut tex = [[0u8; 4]; 3];
        for (slot, sampler) in tex.iter_mut().zip(&self.samplers) {
            *slot = sampler.sample(frag);
        }
        let out = self.tev.run(frag.color, &tex);
        self.blend
            .passes(out[3])
            .then(|| self.blend.blend(out, dst))
    }
}

/// Draws layouts, keeping decoded textures between draws.
#[derive(Debug)]
pub struct Renderer<'r> {
    resources: &'r Resources,
    textures: BTreeMap<String, Option<Arc<TextureImage>>>,
}

impl<'r> Renderer<'r> {
    /// A renderer that finds textures and fonts through `resources`.
    pub fn new(resources: &'r Resources) -> Renderer<'r> {
        Renderer {
            resources,
            textures: BTreeMap::new(),
        }
    }

    /// The resources it draws from.
    pub fn resources(&self) -> &'r Resources {
        self.resources
    }

    /// A decoded texture, or `None` if it is missing or does not decode.
    pub fn texture(&mut self, name: &str) -> Option<Arc<TextureImage>> {
        let key = name.to_ascii_lowercase();
        if let Some(t) = self.textures.get(&key) {
            return t.clone();
        }
        let image = self
            .resources
            .texture(name)
            .ok()
            .and_then(|t| TextureImage::new(&t).ok())
            .map(Arc::new);
        self.textures.insert(key, image.clone());
        image
    }

    /// Drops every decoded texture, so changed files are read again.
    pub fn clear_cache(&mut self) {
        self.textures.clear();
    }

    /// Draws `layout` into `target`, using the matrices and alpha from its last
    /// [`Layout::calculate`].
    pub fn render(&mut self, layout: &Layout, target: &mut Target) {
        if layout.panes().is_empty() {
            return;
        }
        let mut files = Vec::with_capacity(layout.panes().len());
        if let Some(root) = layout.resource().root_pane() {
            flatten(root, &mut files);
        }
        let mut draw = Draw {
            renderer: self,
            layout,
            files,
            shaders: BTreeMap::new(),
            target,
        };
        draw.pane(0);
    }

    /// The shader of a layout's material, from its current state.
    pub fn material_shader(&mut self, layout: &Layout, index: usize) -> Option<MaterialShader> {
        let file = layout.resource().materials().get(index)?;
        let state = layout.materials().get(index)?;
        let mut samplers = Vec::new();
        for (i, map) in file.tex_maps.iter().take(3).enumerate() {
            let image = state.textures[i]
                .and_then(|t| layout.textures().get(t))
                .and_then(|name| self.texture(name));
            let uv_set = file
                .tex_coord_gens
                .get(i)
                .map_or(0, |g| usize::from(g.source));
            samplers.push(Sampler::new(image, map, uv_set, state.tex_matrix(i)));
        }
        let luminance = samplers
            .first()
            .and_then(|s| s.image.as_ref())
            .is_some_and(|t| t.is_luminance());
        let tev = TevProgram::new(file, state, luminance);
        Some(MaterialShader::new(samplers, tev, BlendState::new(file)))
    }
}

struct Draw<'a, 'r> {
    renderer: &'a mut Renderer<'r>,
    layout: &'a Layout,
    files: Vec<&'a lytkit_format::layout::Pane>,
    shaders: BTreeMap<usize, Option<MaterialShader>>,
    target: &'a mut Target,
}

impl Draw<'_, '_> {
    fn pane(&mut self, index: usize) {
        let Some(pane) = self.layout.panes().get(index) else {
            return;
        };
        if !pane.visible {
            return;
        }
        if pane.global_alpha() > 0.0 {
            match pane.kind() {
                PaneType::Picture => self.picture(pane),
                PaneType::Window => self.window(pane),
                _ => {}
            }
        }
        for &child in pane.children() {
            self.pane(child);
        }
    }

    fn quad(&mut self, material: usize, quad: &[Vertex; 4]) {
        if !self.shaders.contains_key(&material) {
            let shader = self.renderer.material_shader(self.layout, material);
            self.shaders.insert(material, shader);
        }
        if let Some(Some(shader)) = self.shaders.get(&material) {
            draw_quad(self.target, shader, quad);
        }
    }

    fn picture(&mut self, pane: &Pane) {
        let Some(material) = pane.material() else {
            return;
        };
        let sets: Vec<TexCoords> = match self.files.get(pane.index()).map(|p| &p.kind) {
            Some(lytkit_format::layout::PaneKind::Picture(p)) => p.tex_coords.clone(),
            _ => Vec::new(),
        };
        let uv = |corner: usize| -> [[f32; 2]; 3] {
            [0, 1, 2].map(|s| {
                let c = sets.get(s).copied().unwrap_or(UNIT_COORDS);
                let p = match corner {
                    0 => c.top_left,
                    1 => c.top_right,
                    2 => c.bottom_left,
                    _ => c.bottom_right,
                };
                [p.x, p.y]
            })
        };
        let tl = pane.top_left();
        let quad = rect_quad(
            self.target,
            pane,
            Rect {
                left: tl.x,
                top: tl.y,
                width: pane.size.x,
                height: pane.size.y,
            },
            pane.vertex_colors(),
            [uv(0), uv(1), uv(2), uv(3)],
        );
        self.quad(material, &quad);
    }

    fn window(&mut self, pane: &Pane) {
        let Some(lytkit_format::layout::PaneKind::Window(win)) =
            self.files.get(pane.index()).map(|p| &p.kind)
        else {
            return;
        };
        let layout = self.layout;
        let renderer = &mut *self.renderer;
        let mut frame_size = |material: usize| -> Vec2 {
            layout
                .materials()
                .get(material)
                .and_then(|m| m.textures[0])
                .and_then(|t| layout.textures().get(t))
                .and_then(|name| renderer.texture(name))
                .map_or(Vec2::default(), |t| {
                    Vec2::new(t.width() as f32, t.height() as f32)
                })
        };
        let pieces = crate::window::pieces(
            win,
            pane.top_left(),
            pane.size,
            pane.vertex_colors(),
            &mut frame_size,
        );
        for piece in pieces {
            let quad = rect_quad(self.target, pane, piece.rect, piece.colors, piece.uv);
            self.quad(piece.material, &quad);
        }
    }
}

/// Texture coordinates that cover the texture once.
pub(crate) const UNIT_COORDS: TexCoords = TexCoords {
    top_left: Vec2::new(0.0, 0.0),
    top_right: Vec2::new(1.0, 0.0),
    bottom_left: Vec2::new(0.0, 1.0),
    bottom_right: Vec2::new(1.0, 1.0),
};

/// A rectangle in a pane's space with Y up, given by its top left corner and size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// The screen quad of a rectangle in a pane's space. Colours and texture coordinates are given for
/// the top left, top right, bottom left and bottom right corners.
fn rect_quad(
    target: &Target,
    pane: &Pane,
    r: Rect,
    colors: [lytkit_format::Rgba; 4],
    uv: [[[f32; 2]; 3]; 4],
) -> [Vertex; 4] {
    let m = pane.global_matrix();
    let alpha = pane.global_alpha();
    let corner = |x: f32, y: f32, i: usize| {
        let c = colors[i];
        Vertex {
            pos: target.project(m.transform_2d(Vec2::new(x, y))),
            color: [
                f32::from(c.r),
                f32::from(c.g),
                f32::from(c.b),
                f32::from(c.a) * alpha,
            ],
            uv: uv[i],
        }
    };
    let (x0, y0) = (r.left, r.top);
    let (x1, y1) = (r.left + r.width, r.top - r.height);
    [
        corner(x0, y0, 0),
        corner(x1, y0, 1),
        corner(x1, y1, 3),
        corner(x0, y1, 2),
    ]
}

/// The file's panes in the order the runtime numbers them: each pane, then its children.
fn flatten<'a>(node: &'a PaneNode, out: &mut Vec<&'a lytkit_format::layout::Pane>) {
    out.push(&node.pane);
    for child in &node.children {
        flatten(child, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::Screen;
    use lytkit_runtime::DarcAccessor;
    use lytkit_testkit::fixtures;

    fn resources() -> Resources {
        let data = fixtures::all()
            .into_iter()
            .find(|(n, _)| n == "archive_LZ.bin")
            .unwrap()
            .1;
        Resources::new(DarcAccessor::read(&data).unwrap())
    }

    /// The fixture layout with a picture material that runs the default program.
    fn layout() -> Layout {
        let mut file = fixtures::layout();
        let m = &mut file.materials_mut().unwrap()[1];
        m.tev_stages.clear();
        m.alpha_compare = None;
        let mut lyt = Layout::new(Arc::new(file), "layout");
        lyt.calculate();
        lyt
    }

    fn draw(lyt: &Layout, res: &Resources) -> Target {
        let mut t = Target::for_screen(Screen::Top);
        Renderer::new(res).render(lyt, &mut t);
        t
    }

    #[test]
    fn draws_pictures() {
        let res = resources();
        let mut lyt = layout();
        assert!(draw(&lyt, &res).pixels().iter().any(|&b| b != 0));

        let pic = lyt.pane_index("P_Picture").unwrap();
        lyt.panes_mut()[pic].visible = false;
        assert!(draw(&lyt, &res).pixels().iter().all(|&b| b == 0));

        lyt.panes_mut()[pic].visible = true;
        lyt.panes_mut()[pic].alpha = 0;
        lyt.calculate();
        assert!(draw(&lyt, &res).pixels().iter().all(|&b| b == 0));
    }

    #[test]
    fn hidden_root_hides_everything() {
        let res = resources();
        let mut lyt = layout();
        lyt.panes_mut()[0].visible = false;
        assert!(draw(&lyt, &res).pixels().iter().all(|&b| b == 0));
    }

    #[test]
    fn missing_textures_still_draw() {
        let res = Resources::new(lytkit_runtime::MultiAccessor::new());
        let mut lyt = layout();
        // A missing texture samples as zero, which gives the black colour.
        lyt.materials_mut()[1].black = lytkit_format::Rgba::new(10, 20, 30, 255);
        let mut r = Renderer::new(&res);
        assert!(r.texture("texture_09.bclim").is_none());
        let mut t = Target::for_screen(Screen::Top);
        r.render(&lyt, &mut t);
        assert!(t.pixels().iter().any(|&b| b != 0));
    }

    #[test]
    fn caches_textures() {
        let res = resources();
        let mut r = Renderer::new(&res);
        let a = r.texture("texture_09.bclim").unwrap();
        let b = r.texture("TEXTURE_09.BCLIM").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        r.clear_cache();
        assert!(!Arc::ptr_eq(&a, &r.texture("texture_09.bclim").unwrap()));
    }
}
