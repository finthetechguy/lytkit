//! Drawing a layout instance.
//!
//! The pane tree is walked parents first. A hidden pane hides its children, and a pane whose alpha
//! after inheriting is zero is not drawn, though its children still are.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use lytkit_format::layout::{Filter, PaneNode, Wrap};
use lytkit_format::{Font, Rgba, TexCoords, Vec2};
use lytkit_runtime::{Layout, Mtx34, Pane, PaneType, Resources, StereoView};
use lytkit_texture::gpu_format;

use crate::blend::BlendState;
use crate::raster::{ColorRounding, Fragment, Shader, Vertex, draw_quad};
use crate::target::Target;
use crate::tev::TevProgram;
use crate::texture::{Sampler, TextureImage};

/// A material ready to colour fragments: its texture maps, TEV program and blend state.
#[derive(Debug, Clone)]
pub struct MaterialShader {
    samplers: Vec<Sampler>,
    tev: TevProgram,
    cafe: Option<crate::cafe::Combiner>,
    blend: BlendState,
    rounding: ColorRounding,
}

impl MaterialShader {
    /// A shader from its parts. Texture maps past the third are ignored.
    pub fn new(samplers: Vec<Sampler>, tev: TevProgram, blend: BlendState) -> MaterialShader {
        MaterialShader {
            samplers,
            cafe: None,
            tev,
            blend,
            rounding: ColorRounding::Nearest,
        }
    }

    /// The same shader with values rounded as `rounding` says.
    pub fn with_color_rounding(self, rounding: ColorRounding) -> MaterialShader {
        MaterialShader { rounding, ..self }
    }
}

impl Shader for MaterialShader {
    fn color_rounding(&self) -> ColorRounding {
        self.rounding
    }

    fn shade(&self, frag: &Fragment, dst: [u8; 4]) -> Option<[u8; 4]> {
        let out = if let Some(c) = &self.cafe {
            c.shade(frag, &self.samplers)
        } else {
            let mut tex = [[0u8; 4]; 3];
            for (slot, sampler) in tex.iter_mut().zip(&self.samplers) {
                *slot = sampler.sample_rounded(frag, self.rounding);
            }
            self.tev.run(frag.color, &tex)
        };
        self.blend
            .passes(out[3])
            .then(|| self.blend.blend(out, dst))
    }
}

/// A font and its decoded glyph sheets.
type FontSheets = (Arc<Font>, Vec<Option<Arc<TextureImage>>>);

/// Textures and glyph sheets decoded from one set of resources.
#[derive(Debug, Default)]
pub(crate) struct Cache {
    textures: BTreeMap<String, Option<Arc<TextureImage>>>,
    // Keyed by the font's address; holding the font keeps that address from being reused.
    sheets: BTreeMap<usize, FontSheets>,
}

/// Draws layouts, keeping decoded textures between draws.
#[derive(Debug)]
pub struct Renderer<'r> {
    /// The colour bounding panes are outlined with; `None`, the default, leaves them out as the console
    /// does.
    pub bounding_outline: Option<Rgba>,
    /// How vertex colours are rounded; nearest by default.
    pub color_rounding: ColorRounding,
    /// The eye to draw for; one image without shifts by default.
    pub view: StereoView,
    nvidia_bc5: bool,
    resources: &'r Resources,
    pub(crate) cache: Cache,
}

impl<'r> Renderer<'r> {
    /// A renderer that finds textures and fonts through `resources`.
    pub fn new(resources: &'r Resources) -> Renderer<'r> {
        Renderer {
            nvidia_bc5: false,
            bounding_outline: None,
            color_rounding: ColorRounding::Nearest,
            view: StereoView::default(),
            resources,
            cache: Cache::default(),
        }
    }

    /// Selects NVIDIA BC5 interpolation for Wii U textures and resets cached textures.
    pub fn with_nvidia_bc5(mut self) -> Self {
        self.nvidia_bc5 = true;
        self.cache.textures.clear();
        self
    }

    /// The resources it draws from.
    pub fn resources(&self) -> &'r Resources {
        self.resources
    }

    /// A decoded texture, or `None` if it is missing or does not decode.
    pub fn texture(&mut self, name: &str) -> Option<Arc<TextureImage>> {
        let key = name.to_ascii_lowercase();
        if let Some(t) = self.cache.textures.get(&key) {
            return t.clone();
        }
        let image = self
            .resources
            .texture(name)
            .ok()
            .and_then(|t| TextureImage::for_renderer(&t, self.nvidia_bc5).ok())
            .map(Arc::new);
        self.cache.textures.insert(key, image.clone());
        image
    }

    /// A decoded glyph sheet of a font, or `None` if it is missing or does not decode.
    pub fn glyph_sheet(&mut self, font: &Arc<Font>, sheet: usize) -> Option<Arc<TextureImage>> {
        let key = Arc::as_ptr(font) as usize;
        let entry = self.cache.sheets.entry(key).or_insert_with(|| {
            let sheets = font.glyphs().map_or(Vec::new(), |g| {
                (0..usize::from(g.sheet_count))
                    .map(|i| decode_sheet(font, i).map(Arc::new))
                    .collect()
            });
            (font.clone(), sheets)
        });
        entry.1.get(sheet).cloned().flatten()
    }

    /// Drops every decoded texture and glyph sheet, so changed files are read again.
    pub fn clear_cache(&mut self) {
        self.cache = Cache::default();
    }

    /// Draws `layout` into `target`, using the matrices and alpha from its last
    /// [`Layout::calculate`].
    pub fn render(&mut self, layout: &Layout, target: &mut Target) {
        let mut order = Vec::new();
        add_visible(layout.panes(), 0, &mut order);
        self.draw_panes(layout, &order, target);
    }

    /// Draws the given panes without their children, in order.
    pub(crate) fn draw_panes(&mut self, layout: &Layout, panes: &[usize], target: &mut Target) {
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
        for pane in panes.iter().filter_map(|&p| layout.panes().get(p)) {
            draw.pane(pane);
            if let Some(child) = layout.part(pane.index()) {
                draw.renderer.render(child, draw.target);
            }
        }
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
        let mut shader = MaterialShader::new(
            samplers,
            tev,
            BlendState::for_layout(file, layout.resource()),
        )
        .with_color_rounding(self.color_rounding);
        shader.cafe = layout
            .resource()
            .cafe_materials()
            .and_then(|v| v.extra.get(index))
            .map(|c| crate::cafe::Combiner::new(c, state, file, layout));
        Some(shader)
    }
}

/// Adds a pane and its descendants in drawing order, leaving out hidden panes with their children.
fn add_visible(panes: &[Pane], index: usize, out: &mut Vec<usize>) {
    if let Some(pane) = panes.get(index).filter(|p| p.visible) {
        out.push(index);
        for &child in pane.children() {
            add_visible(panes, child, out);
        }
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
    fn pane(&mut self, pane: &Pane) {
        if let (PaneType::Bounding, Some(color)) = (pane.kind(), self.renderer.bounding_outline) {
            self.outline(pane, color);
        }
        if pane.global_alpha() > 0.0 {
            match pane.kind() {
                PaneType::Picture => self.picture(pane),
                PaneType::Window => self.window(pane),
                PaneType::Text => self.text(pane),
                _ => {}
            }
        }
    }

    fn quad(&mut self, material: usize, quad: &[Vertex; 4]) {
        if !self.shaders.contains_key(&material) {
            let shader = self.renderer.material_shader(self.layout, material);
            self.shaders.insert(material, shader);
        }
        if let Some(Some(shader)) = self.shaders.get_mut(&material) {
            if let Some(c) = &mut shader.cafe {
                let screen = Vec2::new(
                    self.target.width() as f32 * 0.5,
                    self.target.height() as f32 * 0.5,
                );
                let layout_size = self.layout.size();
                let scale = Vec2::new(
                    if layout_size.x > 0.0 {
                        self.target.width() as f32 / layout_size.x
                    } else {
                        1.0
                    },
                    if layout_size.y > 0.0 {
                        self.target.height() as f32 / layout_size.y
                    } else {
                        1.0
                    },
                );
                let pane = Vec2::new(
                    (quad[0].pos[0] + quad[2].pos[0]) * 0.5,
                    (quad[0].pos[1] + quad[2].pos[1]) * 0.5,
                );
                c.set_centers(screen, pane, scale);
                if draw_rect(self.target, quad, c, &shader.samplers, &shader.blend) {
                    return;
                }
            }
            draw_quad(self.target, shader, quad);
        }
    }

    fn picture(&mut self, pane: &Pane) {
        let Some(material) = pane.material() else {
            return;
        };
        let sets: Vec<TexCoords> = match self.files.get(pane.index()).map(|p| p.kind.content()) {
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
            &self.renderer.view,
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

    fn outline(&mut self, pane: &Pane, color: Rgba) {
        let tl = pane.top_left();
        let (w, h) = (pane.size.x, pane.size.y);
        let m = eye_matrix(pane, &self.renderer.view);
        let corners = [(0.0, 0.0), (w, 0.0), (w, -h), (0.0, -h)].map(|(x, y)| {
            self.target
                .project(m.transform_2d(Vec2::new(tl.x + x, tl.y + y)))
        });
        for i in 0..4 {
            line(self.target, corners[i], corners[(i + 1) % 4], color);
        }
    }

    fn text(&mut self, pane: &Pane) {
        let layout = self.layout;
        let Some(material) = pane.material() else {
            return;
        };
        let (Some(file), Some(state)) = (
            layout.resource().materials().get(material),
            layout.materials().get(material),
        ) else {
            return;
        };
        let Some(font) = layout.text_font(self.renderer.resources, pane.index()) else {
            return;
        };
        let mut glyphs = pane.layout_text(&font);
        glyphs.sort_by_key(|g| g.sheet);
        let (top, bottom) = (pane.vertex_color(0), pane.vertex_color(2));
        let blend = BlendState::for_layout(file, layout.resource());
        let mut shader: Option<(usize, Option<MaterialShader>)> = None;
        for g in glyphs {
            if shader.as_ref().is_none_or(|(sheet, _)| *sheet != g.sheet) {
                let made = self.renderer.glyph_sheet(&font, g.sheet).map(|image| {
                    let tev = TevProgram::for_text(
                        file,
                        state,
                        image.is_luminance(),
                        image.is_alpha_only(),
                    );
                    let sampler = Sampler {
                        image: Some(image),
                        wrap: [Wrap::Clamp; 2],
                        min_filter: Filter::Linear,
                        mag_filter: Filter::Linear,
                        uv_set: 0,
                        matrix: None,
                    };
                    MaterialShader::new(alloc::vec![sampler], tev, blend)
                        .with_color_rounding(self.renderer.color_rounding)
                });
                shader = Some((g.sheet, made));
            }
            let Some((_, Some(s))) = &shader else {
                continue;
            };
            let uv = |u: f32, v: f32| [[u, v]; 3];
            let quad = rect_quad(
                self.target,
                &self.renderer.view,
                pane,
                Rect {
                    left: g.left,
                    top: g.top,
                    width: g.right - g.left,
                    height: g.top - g.bottom,
                },
                [top, top, bottom, bottom],
                [
                    uv(g.u0, g.v0),
                    uv(g.u1, g.v0),
                    uv(g.u0, g.v1),
                    uv(g.u1, g.v1),
                ],
            );
            draw_quad(self.target, s, &quad);
        }
    }

    fn window(&mut self, pane: &Pane) {
        let Some(lytkit_format::layout::PaneKind::Window(win)) =
            self.files.get(pane.index()).map(|p| p.kind.content())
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
            let quad = rect_quad(
                self.target,
                &self.renderer.view,
                pane,
                piece.rect,
                piece.colors,
                piece.uv,
            );
            self.quad(piece.material, &quad);
        }
    }
}

// Flat rectangles with solid or screen-projected textures need no triangle interpolation.
fn draw_rect(
    target: &mut Target,
    quad: &[Vertex; 4],
    combiner: &crate::cafe::Combiner,
    samplers: &[Sampler],
    blend: &BlendState,
) -> bool {
    let [tl, tr, br, bl] = quad;
    let [left, top] = tl.pos;
    let [right, bottom] = br.pos;
    if *blend != BlendState::default()
        || tr.pos != [right, top]
        || bl.pos != [left, bottom]
        || left >= right
        || top >= bottom
        // Keep the products of pixel coordinates exact in both triangles.
        || [left, top, right, bottom]
            .iter()
            .any(|&v| v.abs() > 2048.0 || v != v as i32 as f32)
        || quad.iter().any(|v| v.color != tl.color)
        || tl.color.iter().any(|&v| v != v as u8 as f32)
    {
        return false;
    }
    let color = tl.color.map(|v| v as u8);
    let solid = combiner.solid(samplers);
    if !(solid || samplers.len() == 1 && combiner.uses_projection()) {
        return false;
    }
    if solid
        && !samplers.is_empty()
        && quad
            .iter()
            .flat_map(|v| v.uv)
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 4096.)
    {
        return false;
    }
    let flat = combiner.run_f32(color, &[]);
    let width = target.width();
    let start = (left as usize).min(width);
    let end = (right as usize).min(width);
    for y in top as usize..(bottom as usize).min(target.height()) {
        let row = &mut target.pixels_mut()[(y * width + start) * 4..(y * width + end) * 4];
        let pixels = row.as_chunks_mut::<4>().0;
        if solid {
            for dst in pixels {
                *dst = crate::blend::alpha_blend(flat, *dst);
            }
        } else {
            for (i, dst) in pixels.iter_mut().enumerate() {
                let frag = Fragment {
                    x: start + i,
                    y,
                    color,
                    uv: [[0.; 2]; 3],
                    gradients: Default::default(),
                };
                *dst = crate::blend::alpha_blend(combiner.shade(&frag, samplers), *dst);
            }
        }
    }
    true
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

/// A pane's global matrix, moved sideways for the eye being drawn.
fn eye_matrix(pane: &Pane, view: &StereoView) -> Mtx34 {
    let mut m = *pane.global_matrix();
    m.m[0][3] += view.shift(m.m[2][3]);
    m
}

/// The screen quad of a rectangle in a pane's space. Colours and texture coordinates are given for
/// the top left, top right, bottom left and bottom right corners.
fn rect_quad(
    target: &Target,
    view: &StereoView,
    pane: &Pane,
    r: Rect,
    colors: [lytkit_format::Rgba; 4],
    uv: [[[f32; 2]; 3]; 4],
) -> [Vertex; 4] {
    let m = eye_matrix(pane, view);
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

/// Draws a line one pixel wide, reaching half a pixel past each end so corners close.
fn line(target: &mut Target, a: [f32; 2], b: [f32; 2], color: Rgba) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = libm::sqrtf(dx * dx + dy * dy);
    if !len.is_finite() || len <= 0.0 {
        return;
    }
    let (ux, uy) = (dx / len * 0.5, dy / len * 0.5);
    let corner = |p: [f32; 2], along: f32, side: f32| Vertex {
        pos: [p[0] + ux * along - uy * side, p[1] + uy * along + ux * side],
        color: [0.0; 4],
        uv: [[0.0; 2]; 3],
    };
    let quad = [
        corner(a, -1.0, -1.0),
        corner(b, 1.0, -1.0),
        corner(b, 1.0, 1.0),
        corner(a, -1.0, 1.0),
    ];
    draw_quad(target, &Solid(color), &quad);
}

/// Fills with one colour, blended over the target by its alpha.
struct Solid(Rgba);

impl Shader for Solid {
    fn shade(&self, _frag: &Fragment, dst: [u8; 4]) -> Option<[u8; 4]> {
        let c = self.0;
        Some(BlendState::default().blend([c.r, c.g, c.b, c.a], dst))
    }
}

fn decode_sheet(font: &Font, index: usize) -> Option<TextureImage> {
    let glyphs = font.glyphs()?;
    let size = glyphs.sheet_size as usize;
    let start = index.checked_mul(size)?;
    let data = glyphs.data.get(start..start.checked_add(size)?)?;
    if let Some(cafe) = font.cafe_glyphs() {
        let image = lytkit_texture::gx2::decode_sheet(data, cafe, index).ok()?;
        return TextureImage::from_gx2(
            image,
            lytkit_format::TextureFormat::Other(glyphs.sheet_format.into()),
        )
        .ok();
    }
    TextureImage::from_data(
        data,
        usize::from(glyphs.sheet_width),
        usize::from(glyphs.sheet_height),
        gpu_format(glyphs.sheet_format),
    )
    .ok()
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
    use lytkit_format::font::{CafeGlyphSheets, FontBlock, GlyphSheets};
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
    fn flat_rectangles_match_triangles() {
        use lytkit_format::TextureFormat;
        use lytkit_texture::Image;

        let res = resources();
        let mut file = fixtures::cafe_layout(0x0502_0000);
        for projected in [false, true] {
            let material = &mut file.materials_mut().unwrap()[1];
            material.tex_coord_gens[0].source = if projected { 3 } else { 0 };
            let extra = &mut file.cafe_materials_mut().unwrap().extra[1];
            extra.projections = alloc::vec![([2., 1., 2., 1.], 0)];
            let layout = Layout::new(Arc::new(file.clone()), "layout");
            let mut shader = Renderer::new(&res).material_shader(&layout, 1).unwrap();
            shader.blend = BlendState::default();
            shader.samplers.truncate(1);
            let mut image = Image {
                width: 2,
                height: 2,
                pixels: alloc::vec![255; 16],
            };
            if projected {
                image.pixels[..4].fill(0);
            }
            let image = TextureImage::from_gx2(image, TextureFormat::Rgba8).unwrap();
            shader.samplers[0].image = Some(Arc::new(image));
            shader.samplers[0].matrix = None;
            let c = shader.cafe.as_mut().unwrap();
            c.set_centers(Vec2::new(15., 10.), Vec2::default(), Vec2::new(1., 1.));
            let mut quad = [[-2., 3.], [25., 3.], [25., 21.], [-2., 21.]].map(|pos| Vertex {
                pos,
                color: [255., 120., 45., 180.],
                uv: [[0.; 2]; 3],
            });
            let mut target = Target::new(30, 20);
            target.clear(Rgba::new(10, 122, 230, 170));
            let mut reference = target.clone();
            assert!(draw_rect(
                &mut target,
                &quad,
                c,
                &shader.samplers,
                &shader.blend
            ));
            draw_quad(&mut reference, &shader, &quad);
            assert_eq!(target, reference);
            assert_ne!(target.pixel(13, 9), target.pixel(28, 9));
            quad[0].color[1] = 0.;
            assert!(!draw_rect(
                &mut target,
                &quad,
                shader.cafe.as_ref().unwrap(),
                &shader.samplers,
                &shader.blend
            ));
        }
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
    fn draws_text() {
        let res = resources();
        let mut file = fixtures::layout();
        file.materials_mut().unwrap()[2].tev_stages.clear();
        let mut lyt = Layout::new(Arc::new(file), "layout");
        for name in ["P_Picture", "W_Window"] {
            lyt.find_pane_mut(name).unwrap().visible = false;
        }
        lyt.calculate();
        let drawn = draw(&lyt, &res);
        assert!(drawn.pixels().iter().any(|&b| b != 0));

        let text = lyt.pane_index("T_Text").unwrap();
        lyt.panes_mut()[text].text_mut().unwrap().set_text("");
        assert!(draw(&lyt, &res).pixels().iter().all(|&b| b == 0));

        // Without its font, a text box draws nothing.
        let empty = Resources::new(lytkit_runtime::MultiAccessor::new());
        lyt.panes_mut()[text].text_mut().unwrap().set_text("0123");
        assert!(draw(&lyt, &empty).pixels().iter().all(|&b| b == 0));
    }

    #[test]
    fn cafe_bc4_glyph_on_second_sheet() {
        let mut data = alloc::vec![0; 8192];
        // The top left block on sheet one sits in lane three, with rows stored bottom up.
        let start = 4096 + 2960;
        data[start] = 255;
        let mut indices = 0u64;
        for (i, pixel) in b"#...##..#...####".iter().enumerate() {
            if *pixel == b'.' {
                indices |= 1 << (3 * i);
            }
        }
        data[start + 2..start + 8].copy_from_slice(&indices.to_le_bytes()[..6]);
        let sheets = GlyphSheets {
            cell_width: 4,
            cell_height: 4,
            baseline: 3,
            max_char_width: 4,
            sheet_size: 4096,
            sheet_count: 2,
            sheet_format: 12,
            columns: 25,
            rows: 12,
            sheet_width: 128,
            sheet_height: 64,
            data,
        };
        let mut font = fixtures::font();
        font.blocks = alloc::vec![FontBlock::CafeGlyphs(CafeGlyphSheets {
            sheets,
            baseline: 3,
            alignment: 8192,
        })];
        let image = decode_sheet(&font, 1).unwrap();
        for (i, pixel) in b"#####...##..#...".iter().enumerate() {
            let alpha = if *pixel == b'#' { 255 } else { 0 };
            assert_eq!(image.texel(i % 4, i / 4), [255, 255, 255, alpha]);
        }
        assert_eq!(decode_sheet(&font, 0).unwrap().texel(0, 0)[3], 0);
        assert!(decode_sheet(&font, 2).is_none());
    }

    #[test]
    fn caches_glyph_sheets() {
        let font = Arc::new(fixtures::font());
        let res = resources();
        let mut r = Renderer::new(&res);
        let a = r.glyph_sheet(&font, 0).unwrap();
        assert!(a.is_alpha_only());
        assert_eq!((a.width(), a.height()), (32, 32));
        assert!(Arc::ptr_eq(&a, &r.glyph_sheet(&font, 0).unwrap()));
        assert!(r.glyph_sheet(&font, 1).is_none());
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
