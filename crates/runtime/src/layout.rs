//! A layout instance: pane state over a shared parsed layout.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use lytkit_format::layout::{PaneKind, PaneNode};
use lytkit_format::{Rgba, Vec2, Vec3};

use crate::animation::player::Target;
use crate::animation::{Animation, AnimationId, Binding};
use crate::material::Material;
use crate::math::Mtx34;
use crate::text::{GlyphQuad, TextParams, TextState, layout_text};
use crate::{Error, Resources};

/// Where a pane's origin sits across its width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Horizontal {
    /// The left edge.
    Left,
    /// The middle.
    Center,
    /// The right edge.
    Right,
}

/// Where a pane's origin sits along its height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vertical {
    /// The top edge.
    Top,
    /// The middle.
    Center,
    /// The bottom edge.
    Bottom,
}

impl Horizontal {
    /// The position stored as `v % 3`.
    pub fn from_packed(v: u8) -> Self {
        match v % 3 {
            0 => Horizontal::Left,
            1 => Horizontal::Center,
            _ => Horizontal::Right,
        }
    }
}

impl Vertical {
    /// The position stored as `v / 3 % 3`.
    pub fn from_packed(v: u8) -> Self {
        match v / 3 % 3 {
            0 => Vertical::Top,
            1 => Vertical::Center,
            _ => Vertical::Bottom,
        }
    }
}

/// The kind of a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PaneType {
    /// Only groups and moves its children.
    Null,
    /// A textured quad.
    Picture,
    /// A text box.
    Text,
    /// A window with a content area and frames.
    Window,
    /// An area for hit tests.
    Bounding,
    /// A part that places another layout.
    Part,
}

/// The state of one pane in a layout instance.
///
/// The public fields start as the file has them and can be changed freely, by the host or by animations.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    name: String,
    kind: PaneType,
    index: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    material: Option<usize>,
    frame_materials: Vec<usize>,
    text: Option<TextState>,
    origin: u8,
    parent_anchor: Option<u8>,
    /// Shown or hidden. A hidden pane hides its children too.
    pub visible: bool,
    /// Whether this pane's alpha multiplies into its children's.
    pub influences_alpha: bool,
    /// Alpha, 255 for opaque.
    pub alpha: u8,
    /// Position relative to the parent.
    pub translate: Vec3,
    /// Rotation about X, Y and Z, in degrees.
    pub rotate: Vec3,
    /// Scale.
    pub scale: Vec2,
    /// Width and height.
    pub size: Vec2,
    vertex_colors: [Rgba; 4],
    global_matrix: Mtx34,
    global_alpha: f32,
}

impl Pane {
    fn new(node: &PaneNode, index: usize, parent: Option<usize>, materials: usize) -> Pane {
        let p = &node.pane;
        let (kind, material, vertex_colors) = match p.kind.content() {
            PaneKind::Null { .. } => (PaneType::Null, None, [Rgba::WHITE; 4]),
            PaneKind::Picture(v) => (PaneType::Picture, Some(v.material), v.vertex_colors),
            PaneKind::Text(v) => (
                PaneType::Text,
                Some(v.material),
                [v.top_color, v.top_color, v.bottom_color, v.bottom_color],
            ),
            PaneKind::Window(v) => (
                PaneType::Window,
                Some(v.content.material),
                v.content.vertex_colors,
            ),
            PaneKind::Bounding { .. } => (PaneType::Bounding, None, [Rgba::WHITE; 4]),
            PaneKind::Part { .. } => (PaneType::Part, None, [Rgba::WHITE; 4]),
            _ => (PaneType::Null, None, [Rgba::WHITE; 4]),
        };
        let frame_materials = match p.kind.content() {
            PaneKind::Window(w) => w
                .frames
                .iter()
                .map(|f| usize::from(f.material))
                .filter(|&m| m < materials)
                .collect(),
            _ => Vec::new(),
        };
        Pane {
            name: p.name.to_str().to_string(),
            kind,
            index,
            parent,
            children: Vec::new(),
            material: material.map(usize::from).filter(|&m| m < materials),
            frame_materials,
            text: match p.kind.content() {
                PaneKind::Text(t) => Some(TextState::new(t)),
                _ => None,
            },
            origin: p.origin,
            parent_anchor: None,
            visible: p.visible(),
            influences_alpha: p.influences_alpha(),
            alpha: p.alpha,
            translate: p.translate,
            rotate: p.rotate,
            scale: p.scale,
            size: p.size,
            vertex_colors,
            global_matrix: Mtx34::IDENTITY,
            global_alpha: 1.0,
        }
    }

    /// The pane's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The kind of pane.
    pub fn kind(&self) -> PaneType {
        self.kind
    }

    /// Index of the pane in [`Layout::panes`].
    pub fn index(&self) -> usize {
        self.index
    }

    /// Index of the parent pane, `None` for the root.
    pub fn parent(&self) -> Option<usize> {
        self.parent
    }

    /// Indices of the child panes, in drawing order.
    pub fn children(&self) -> &[usize] {
        &self.children
    }

    /// Index of the material: a picture's or text box's, or a window's content material.
    pub fn material(&self) -> Option<usize> {
        self.material
    }

    /// Indices of a window's frame materials, in file order. Empty for other panes.
    pub fn frame_materials(&self) -> &[usize] {
        &self.frame_materials
    }

    /// Where the origin sits across the width.
    pub fn origin_x(&self) -> Horizontal {
        Horizontal::from_packed(self.origin)
    }

    /// Where the origin sits along the height.
    pub fn origin_y(&self) -> Vertical {
        Vertical::from_packed(self.origin)
    }

    /// The top left corner of the pane's rectangle, in its own space with Y up.
    pub fn top_left(&self) -> Vec2 {
        top_left(self.origin_x(), self.origin_y(), self.size)
    }

    /// A text box's text state; `None` for other panes.
    pub fn text(&self) -> Option<&TextState> {
        self.text.as_ref()
    }

    /// A text box's text state for changing.
    pub fn text_mut(&mut self) -> Option<&mut TextState> {
        self.text.as_mut()
    }

    /// What places a text box's glyphs; `None` for other panes.
    pub fn text_params(&self) -> Option<TextParams> {
        let t = self.text.as_ref()?;
        Some(TextParams {
            pane_size: self.size,
            origin_x: self.origin_x(),
            origin_y: self.origin_y(),
            position_x: t.position_x,
            position_y: t.position_y,
            line_alignment: t.line_alignment,
            font_size: t.font_size,
            char_space: t.char_space,
            line_space: t.line_space,
            shrink_to_fit: t.shrink_to_fit,
        })
    }

    /// Places a text box's glyphs with `font`. Empty for other panes.
    pub fn layout_text(&self, font: &lytkit_format::Font) -> Vec<GlyphQuad> {
        match (self.text.as_ref(), self.text_params()) {
            (Some(t), Some(params)) => layout_text(font, &t.text, &params),
            _ => Vec::new(),
        }
    }

    /// The colour of a corner: 0 top left, 1 top right, 2 bottom left, 3 bottom right.
    ///
    /// A text box has a top and a bottom text colour, so corners 0 and 1 share one, and so do 2 and 3.
    pub fn vertex_color(&self, corner: usize) -> Rgba {
        self.vertex_colors[corner & 3]
    }

    /// Sets the colour of a corner. For a text box this sets the top or bottom text colour.
    pub fn set_vertex_color(&mut self, corner: usize, color: Rgba) {
        let corner = corner & 3;
        if self.kind == PaneType::Text {
            let row = corner & 2;
            self.vertex_colors[row] = color;
            self.vertex_colors[row + 1] = color;
        } else {
            self.vertex_colors[corner] = color;
        }
    }

    /// The four corner colours.
    pub fn vertex_colors(&self) -> [Rgba; 4] {
        self.vertex_colors
    }

    /// The transform from the pane's space to the screen, from the last [`Layout::calculate`].
    pub fn global_matrix(&self) -> &Mtx34 {
        &self.global_matrix
    }

    /// The alpha after inheriting from parents, 0 to 1, from the last [`Layout::calculate`].
    pub fn global_alpha(&self) -> f32 {
        self.global_alpha
    }

    /// True if a screen point (Y up, from the screen centre) is inside the pane's rectangle, edges
    /// included. Uses the matrices from the last [`Layout::calculate`].
    pub fn hit_test(&self, point: Vec2) -> bool {
        // Drawing drops Z, so invert only the projected axes.
        let [[a, b, _, tx], [c, d, _, ty], _] = self.global_matrix.m;
        let det = a * d - b * c;
        if det.abs() <= 1e-6 || !det.is_finite() {
            return false;
        }
        let (x, y) = (point.x - tx, point.y - ty);
        let local = Vec2::new((d * x - b * y) / det, (a * y - c * x) / det);
        let tl = self.top_left();
        let (x0, x1) = (tl.x, tl.x + self.size.x);
        let (y0, y1) = (tl.y - self.size.y, tl.y);
        local.x >= x0.min(x1)
            && local.x <= x0.max(x1)
            && local.y >= y0.min(y1)
            && local.y <= y0.max(y1)
    }
}

// Wii U files use two bits for each axis: 0 is the centre, 1 left or top, and 2 right or bottom.
fn unpack_position(v: u8) -> u8 {
    let axis = |v: u8| match v & 3 {
        1 => 0,
        2 => 2,
        _ => 1,
    };
    axis(v) + 3 * axis(v >> 2)
}

/// The top left corner of a rectangle of `size` whose origin sits at `x`, `y`, in its own space with Y up.
pub fn top_left(x: Horizontal, y: Vertical, size: Vec2) -> Vec2 {
    let left = match x {
        Horizontal::Left => 0.0,
        Horizontal::Center => -size.x / 2.0,
        Horizontal::Right => -size.x,
    };
    let top = match y {
        Vertical::Top => 0.0,
        Vertical::Center => size.y / 2.0,
        Vertical::Bottom => size.y,
    };
    Vec2::new(left, top)
}

/// A layout instance: its own pane state over a parsed layout that instances share.
#[derive(Debug, Clone)]
pub struct Layout {
    resource: Arc<lytkit_format::Layout>,
    name: String,
    panes: Vec<Pane>,
    materials: Vec<Material>,
    textures: Vec<String>,
    displacement_maps: Vec<bool>,
    parts: BTreeMap<usize, (Vec2, Layout)>,
    animations: Vec<Animation>,
    next_animation: u32,
    offset: Vec2,
}

impl Layout {
    /// Loads a BCLYT or BFLYT layout; the extension is optional.
    pub fn create(resources: &Resources, name: &str) -> Result<Layout, Error> {
        let (base, resource) = load_named(name, ".bclyt", ".bflyt", |path| resources.layout(path))?;
        let mut layout = Layout::new(resource, base);
        layout.resolve_parts(resources)?;
        Ok(layout)
    }

    /// Loads available Cafe parts, leaving anchors empty when their files are absent.
    pub fn resolve_parts(&mut self, resources: &Resources) -> Result<(), Error> {
        let mut remaining = 4096;
        self.load_parts(resources, &mut Vec::new(), &mut remaining, None)
    }

    /// The layout attached to a Cafe part pane, by pane index.
    pub fn part(&self, index: usize) -> Option<&Layout> {
        self.parts.get(&index).map(|(_, layout)| layout)
    }

    fn load_parts(
        &mut self,
        resources: &Resources,
        path: &mut Vec<String>,
        remaining: &mut usize,
        inherited: Option<(&lytkit_format::layout::Part<'_>, &lytkit_format::Layout)>,
    ) -> Result<(), Error> {
        if self.resource.flavor() != lytkit_format::Flavor::Cafe {
            return Ok(());
        }
        if path.iter().any(|n| n.eq_ignore_ascii_case(&self.name)) {
            return Err(Error::AttachLoop);
        }
        if path.len() >= 32 || *remaining == 0 {
            return Err(Error::PartLimit);
        }
        *remaining -= 1;
        path.push(self.name.clone());
        let mut parts = BTreeMap::new();
        let parse = |error| Error::Parse {
            name: self.name.clone(),
            error,
        };
        for (index, node) in self.resource.panes().enumerate() {
            let Some(part) = node.pane.cafe_part().map_err(parse)? else {
                continue;
            };
            let base = strip_ext(&part.layout, ".bflyt");
            if base.is_empty() {
                continue;
            }
            let mut file = match resources.layout(&alloc::format!("{base}.bflyt")) {
                Ok(file) => file,
                Err(Error::NotFound(_)) => continue,
                Err(error) => return Err(error),
            };
            // A nested replacement uses the resource tables of the file that supplied it.
            let owner = inherited
                .filter(|(outer, _)| {
                    outer.overrides.iter().any(|o| {
                        o.name == node.pane.name
                            && o.pane.as_ref().is_some_and(|s| &s.magic == b"prt1")
                    })
                })
                .map_or(self.resource.as_ref(), |(_, owner)| owner);
            for property in &part.overrides {
                if !property.name.to_str().is_empty() {
                    property
                        .apply(Arc::make_mut(&mut file), owner)
                        .map_err(parse)?;
                }
            }
            let mut child = Layout::new(file, base);
            child.load_parts(resources, path, remaining, Some((&part, owner)))?;
            parts.insert(index, (part.scale, child));
        }
        path.pop();
        self.parts = parts;
        Ok(())
    }

    /// An instance of a parsed layout.
    pub fn new(resource: Arc<lytkit_format::Layout>, name: &str) -> Layout {
        let textures: Vec<String> = resource.textures().to_vec();
        let materials: Vec<Material> = resource
            .materials()
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let mut material = Material::new(m, i, textures.len());
                material.name = resource.material_name(i).unwrap_or_default();
                material
            })
            .collect();
        let mut displacement_maps = Vec::new();
        if let Some(list) = resource.cafe_materials() {
            displacement_maps.resize(textures.len(), false);
            for (m, c) in list.shared.materials.iter().zip(&list.extra) {
                for (i, stage) in c.stages.iter().enumerate() {
                    let count = match stage[0] {
                        9 | 11 => 1,
                        10 => 2,
                        _ => continue,
                    };
                    for map in m.tex_maps.iter().skip(i + 1).take(count) {
                        if let Some(flag) = displacement_maps.get_mut(usize::from(map.texture)) {
                            *flag = true;
                        }
                    }
                }
            }
        }
        let mut panes = Vec::new();
        if let Some(root) = resource.root_pane() {
            add_panes(root, None, materials.len(), &mut panes);
            if resource.flavor() == lytkit_format::Flavor::Cafe {
                for (pane, node) in panes.iter_mut().zip(resource.panes()) {
                    pane.parent_anchor = Some(pane.origin >> 4);
                    pane.origin = unpack_position(pane.origin);
                    if let (Some(state), Some(text)) = (&mut pane.text, node.pane.as_text()) {
                        let position = unpack_position(text.position);
                        state.position_x = Horizontal::from_packed(position);
                        state.position_y = Vertical::from_packed(position);
                    }
                }
            }
        }
        Layout {
            resource,
            name: name.to_string(),
            panes,
            materials,
            textures,
            displacement_maps,
            parts: BTreeMap::new(),
            animations: Vec::new(),
            next_animation: 0,
            offset: Vec2::default(),
        }
    }

    /// Whether the Wii U layout binds this texture as a displacement map.
    pub fn is_displacement_map(&self, index: usize) -> bool {
        self.displacement_maps.get(index).copied().unwrap_or(false)
    }

    /// The name it was made with, without the extension.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The parsed layout.
    pub fn resource(&self) -> &Arc<lytkit_format::Layout> {
        &self.resource
    }

    /// Width and height of the layout's screen.
    pub fn size(&self) -> Vec2 {
        self.resource
            .info()
            .map_or(Vec2::default(), |i| Vec2::new(i.width, i.height))
    }

    /// Every pane, parents before children. The root is first.
    pub fn panes(&self) -> &[Pane] {
        &self.panes
    }

    /// Every pane for changing.
    pub fn panes_mut(&mut self) -> &mut [Pane] {
        &mut self.panes
    }

    /// The root pane.
    pub fn root(&self) -> Option<&Pane> {
        self.panes.first()
    }

    /// Index of the first pane called `name`.
    pub fn pane_index(&self, name: &str) -> Option<usize> {
        self.panes.iter().position(|p| p.name == name)
    }

    /// The first pane called `name`.
    pub fn find_pane(&self, name: &str) -> Option<&Pane> {
        self.panes.iter().find(|p| p.name == name)
    }

    /// The first pane called `name`, for changing.
    pub fn find_pane_mut(&mut self, name: &str) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|p| p.name == name)
    }

    /// The text of the first pane called `name`, or `None` if there is no such pane or it is not a text box.
    pub fn find_text_box(&self, name: &str) -> Option<&TextState> {
        self.find_pane(name)?.text()
    }

    /// The text of the first pane called `name`, for changing.
    pub fn find_text_box_mut(&mut self, name: &str) -> Option<&mut TextState> {
        self.find_pane_mut(name)?.text_mut()
    }

    /// Every material, in file order.
    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    /// Every material for changing.
    pub fn materials_mut(&mut self) -> &mut [Material] {
        &mut self.materials
    }

    /// The first material called `name`.
    pub fn find_material(&self, name: &str) -> Option<&Material> {
        self.materials.iter().find(|m| m.name() == name)
    }

    /// The first material called `name`, for changing.
    pub fn find_material_mut(&mut self, name: &str) -> Option<&mut Material> {
        self.materials.iter_mut().find(|m| m.name() == name)
    }

    /// The material of a pane: a picture's or text box's, or a window's content material.
    pub fn pane_material(&self, pane: usize) -> Option<&Material> {
        self.materials.get(self.panes.get(pane)?.material?)
    }

    /// The font of a text box, found through `resources` by the layout's font list.
    pub fn text_font(
        &self,
        resources: &Resources,
        pane: usize,
    ) -> Option<Arc<lytkit_format::Font>> {
        let index = self.panes.get(pane)?.text.as_ref()?.font;
        resources.font(self.resource.fonts().get(index)?)
    }

    /// Texture names that materials point at: the file's list, then any added later.
    pub fn textures(&self) -> &[String] {
        &self.textures
    }

    /// Index of a texture in [`Layout::textures`], adding the name if it is not there yet.
    pub fn add_texture(&mut self, name: &str) -> usize {
        match self.textures.iter().position(|t| t == name) {
            Some(i) => i,
            None => {
                self.textures.push(name.to_string());
                self.textures.len() - 1
            }
        }
    }

    /// Shows the texture called `name` in map `map` of a material. Returns false if the material has no
    /// such map.
    pub fn set_texture(&mut self, material: &str, map: usize, name: &str) -> bool {
        let Some(index) = self.materials.iter().position(|m| m.name() == material) else {
            return false;
        };
        if map >= self.materials[index].map_count() {
            return false;
        }
        let texture = self.add_texture(name);
        self.materials[index].textures[map] = Some(texture);
        true
    }

    /// Loads a BCLAN or BFLAN animation (the extension is optional) and binds it to this layout.
    ///
    /// Textures the animation names that `resources` cannot find are skipped when it plays.
    pub fn create_animation(
        &mut self,
        resources: &Resources,
        name: &str,
        binding: &Binding,
    ) -> Result<AnimationId, Error> {
        let (base, file) = load_named(name, ".bclan", ".bflan", |path| resources.animation(path))?;
        self.bind_animation(file, base, binding, |t| resources.texture(t).is_ok())
    }

    /// Binds a parsed animation to this layout, taking every texture it names as present.
    pub fn add_animation(
        &mut self,
        file: Arc<lytkit_format::Animation>,
        name: &str,
        binding: &Binding,
    ) -> Result<AnimationId, Error> {
        self.bind_animation(file, name, binding, |_| true)
    }

    fn bind_animation(
        &mut self,
        file: Arc<lytkit_format::Animation>,
        name: &str,
        binding: &Binding,
        exists: impl Fn(&str) -> bool,
    ) -> Result<AnimationId, Error> {
        let names: Vec<String> = file.info().map(|i| i.textures.clone()).unwrap_or_default();
        let textures = names
            .iter()
            .map(|t| {
                let i = self.add_texture(t);
                exists(t).then_some(i)
            })
            .collect();
        let target = Target {
            resource: &self.resource,
            panes: &self.panes,
            materials: &self.materials,
        };
        let id = AnimationId(self.next_animation);
        let anim = Animation::bind(id, file, name, binding, target, textures)?;
        self.next_animation += 1;
        self.animations.push(anim);
        Ok(id)
    }

    /// The animations, in the order they were made.
    pub fn animations(&self) -> &[Animation] {
        &self.animations
    }

    /// The animations for changing, to play or stop them.
    pub fn animations_mut(&mut self) -> &mut [Animation] {
        &mut self.animations
    }

    /// An animation, or `None` once it is destroyed.
    pub fn animation(&self, id: AnimationId) -> Option<&Animation> {
        self.animations.iter().find(|a| a.id() == id)
    }

    /// An animation for changing, to play or stop it.
    pub fn animation_mut(&mut self, id: AnimationId) -> Option<&mut Animation> {
        self.animations.iter_mut().find(|a| a.id() == id)
    }

    /// The first animation called `name`.
    pub fn find_animation(&self, name: &str) -> Option<AnimationId> {
        self.animations
            .iter()
            .find(|a| a.name() == name)
            .map(Animation::id)
    }

    /// Destroys an animation; the pose it applied stays. Returns false if it was already destroyed.
    pub fn destroy_animation(&mut self, id: AnimationId) -> bool {
        let before = self.animations.len();
        self.animations.retain(|a| a.id() != id);
        self.animations.len() != before
    }

    /// Applies each animation at its current frame in the order they were made, so later ones win, then
    /// moves it on by `frames`. Returns the one-shot animations that ended in this update.
    pub fn update(&mut self, frames: f32) -> Vec<AnimationId> {
        let mut finished = Vec::new();
        for anim in &mut self.animations {
            if anim.update(frames, &mut self.panes, &mut self.materials) {
                finished.push(anim.id());
            }
        }
        finished
    }

    /// Where the layout sits, in layout units with Y up, from the screen centre.
    pub fn offset(&self) -> Vec2 {
        self.offset
    }

    /// Moves the whole layout.
    pub fn set_offset(&mut self, offset: Vec2) {
        self.offset = offset;
    }

    /// True if the pane and all its parents are visible.
    pub fn is_visible_in_tree(&self, index: usize) -> bool {
        let mut at = Some(index);
        while let Some(i) = at {
            let Some(pane) = self.panes.get(i) else {
                return false;
            };
            if !pane.visible {
                return false;
            }
            at = pane.parent;
        }
        true
    }

    /// Works out every pane's global matrix and alpha.
    pub fn calculate(&mut self) {
        self.calculate_from(&Mtx34::IDENTITY, 1.0, false);
    }

    /// Works out every pane's global matrix and alpha below a parent transform and alpha.
    pub fn calculate_from(&mut self, parent: &Mtx34, alpha: f32, influences: bool) {
        if self.panes.is_empty() {
            return;
        }
        let mut base = Vec3::new(self.offset.x, self.offset.y, 0.0);
        if !self.resource.info().is_some_and(|i| i.draws_from_center()) {
            let size = self.size();
            base.x -= size.x / 2.0;
            base.y += size.y / 2.0;
        }
        let start = parent.mul(&Mtx34::translate(base));
        self.calculate_pane(0, &start, alpha, influences);
        for (&index, (scale, child)) in &mut self.parts {
            let pane = &self.panes[index];
            let matrix =
                pane.global_matrix
                    .mul(&Mtx34::srt(Vec3::default(), Vec3::default(), *scale));
            child.calculate_from(&matrix, pane.global_alpha, pane.influences_alpha);
        }
    }

    fn calculate_pane(&mut self, index: usize, parent: &Mtx34, alpha: f32, influences: bool) {
        let pane = &self.panes[index];
        let mut position = pane.translate;
        if let (Some(anchor), Some(i)) = (pane.parent_anchor, pane.parent) {
            let parent = &self.panes[i];
            let corner = parent.top_left();
            let factor = |bits: u8| match bits & 3 {
                1 => 0.0,
                2 => 1.0,
                _ => 0.5,
            };
            position.x += corner.x + factor(anchor) * parent.size.x;
            position.y += corner.y - factor(anchor >> 2) * parent.size.y;
        }
        let pane = &mut self.panes[index];
        pane.global_matrix = parent.mul(&Mtx34::srt(position, pane.rotate, pane.scale));
        pane.global_alpha = f32::from(pane.alpha) / 255.0 * if influences { alpha } else { 1.0 };
        let (matrix, alpha, influences) =
            (pane.global_matrix, pane.global_alpha, pane.influences_alpha);
        for i in 0..self.panes[index].children.len() {
            let child = self.panes[index].children[i];
            self.calculate_pane(child, &matrix, alpha, influences);
        }
    }
}

fn add_panes(node: &PaneNode, parent: Option<usize>, materials: usize, out: &mut Vec<Pane>) {
    let index = out.len();
    out.push(Pane::new(node, index, parent, materials));
    if let Some(p) = parent {
        out[p].children.push(index);
    }
    for child in &node.children {
        add_panes(child, Some(index), materials, out);
    }
}

fn load_named<'a, T>(
    name: &'a str,
    ctr: &str,
    cafe: &str,
    load: impl Fn(&str) -> Result<T, Error>,
) -> Result<(&'a str, T), Error> {
    for ext in [ctr, cafe] {
        let base = strip_ext(name, ext);
        if base != name {
            return Ok((base, load(name)?));
        }
    }
    let file = match load(&alloc::format!("{name}{ctr}")) {
        Err(Error::NotFound(_)) => load(&alloc::format!("{name}{cafe}")),
        result => result,
    }?;
    Ok((name, file))
}

/// `name` without `ext` at its end, ignoring ASCII case.
pub(crate) fn strip_ext<'a>(name: &'a str, ext: &str) -> &'a str {
    match name.len().checked_sub(ext.len()) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(ext) => {
            &name[..at]
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DarcAccessor;
    use lytkit_testkit::fixtures;

    fn layout() -> Layout {
        Layout::new(Arc::new(fixtures::layout()), "layout")
    }

    #[test]
    fn creates_from_resources() {
        let data = fixtures::all()
            .into_iter()
            .find(|(n, _)| n == "archive_LZ.bin")
            .unwrap()
            .1;
        let res = Resources::new(DarcAccessor::read(&data).unwrap());
        let a = Layout::create(&res, "layout").unwrap();
        let b = Layout::create(&res, "layout.BCLYT").unwrap();
        assert_eq!(a.name(), "layout");
        assert_eq!(b.name(), "layout");
        assert!(Arc::ptr_eq(a.resource(), b.resource()));
        assert!(Layout::create(&res, "missing").is_err());
    }

    #[test]
    fn cafe_names_and_ctr_precedence() {
        let mut file = fixtures::layout();
        file.blocks.clear();
        file.header.magic = *b"FLYT";
        file.header.endian = lytkit_format::Endian::Big;
        let mut anim = fixtures::animation();
        anim.blocks.clear();
        anim.header.magic = *b"FLAN";
        anim.header.endian = lytkit_format::Endian::Big;
        let mut archive = lytkit_archive::Sarc::new(lytkit_format::Endian::Big);
        archive
            .add("blyt/menu.bflyt", file.write().unwrap())
            .unwrap();
        archive
            .add("anim/open.bflan", anim.write().unwrap())
            .unwrap();
        let resources = |archive: &lytkit_archive::Sarc| {
            Resources::new(DarcAccessor::read(&archive.write().unwrap()).unwrap())
        };
        let res = resources(&archive);
        let mut menu = Layout::create(&res, "menu").unwrap();
        assert_eq!(menu.name(), "menu");
        assert!(Layout::create(&res, "menu.bclyt").is_err());
        for name in ["open", "open.BFLAN"] {
            let id = menu
                .create_animation(&res, name, &Binding::default())
                .unwrap();
            assert_eq!(menu.animation(id).unwrap().name(), "open");
        }
        archive
            .add("menu.bclyt", fixtures::layout().write().unwrap())
            .unwrap();
        archive
            .add("open.bclan", fixtures::animation().write().unwrap())
            .unwrap();
        let res = resources(&archive);
        let mut ctr = Layout::create(&res, "menu").unwrap();
        assert_eq!(ctr.resource().flavor(), lytkit_format::Flavor::Ctr);
        assert_eq!(
            Layout::create(&res, "menu.BFLYT")
                .unwrap()
                .resource()
                .flavor(),
            lytkit_format::Flavor::Cafe
        );
        ctr.create_animation(&res, "open", &Binding::default())
            .unwrap();
    }

    #[test]
    fn pane_tree() {
        let lyt = layout();
        let names: Vec<&str> = lyt.panes().iter().map(Pane::name).collect();
        assert_eq!(
            names,
            [
                "RootPane",
                "P_Picture",
                "B_Hit",
                "T_Text",
                "W_Window",
                "N_Part"
            ]
        );
        let root = lyt.root().unwrap();
        assert_eq!(root.children(), &[1, 3, 4, 5]);
        assert_eq!(lyt.find_pane("B_Hit").unwrap().parent(), Some(1));
        assert_eq!(lyt.pane_index("W_Window"), Some(4));
        assert_eq!(
            lyt.find_pane("P_Picture").unwrap().kind(),
            PaneType::Picture
        );
        assert_eq!(lyt.find_pane("P_Picture").unwrap().material(), Some(1));
        assert_eq!(lyt.find_pane("W_Window").unwrap().material(), Some(3));
        assert!(lyt.find_pane("nope").is_none());
    }

    #[test]
    fn text_colors_follow_rows() {
        let mut lyt = layout();
        let text = lyt.find_pane_mut("T_Text").unwrap();
        assert_eq!(text.vertex_color(1), Rgba::WHITE);
        assert_eq!(text.vertex_color(3), Rgba::new(200, 200, 255, 255));
        text.set_vertex_color(1, Rgba::new(1, 2, 3, 4));
        assert_eq!(text.vertex_color(0), Rgba::new(1, 2, 3, 4));
        assert_eq!(text.vertex_color(2), Rgba::new(200, 200, 255, 255));
        let pic = lyt.find_pane_mut("P_Picture").unwrap();
        let before = pic.vertex_color(0);
        pic.set_vertex_color(1, Rgba::new(9, 9, 9, 9));
        assert_eq!(pic.vertex_color(0), before);
    }

    #[test]
    fn matrices_and_alpha() {
        let mut lyt = layout();
        {
            let panes = lyt.panes_mut();
            panes[0].translate = Vec3::default();
            panes[0].rotate = Vec3::default();
            panes[0].scale = Vec2::new(2.0, 2.0);
            panes[0].alpha = 128;
            panes[0].influences_alpha = true;
            panes[1].rotate = Vec3::default();
        }
        // The fixture layout draws from the centre, so only the offset moves the root.
        lyt.set_offset(Vec2::new(5.0, 0.0));
        lyt.calculate();
        let root = lyt.root().unwrap();
        assert_eq!(
            root.global_matrix().transform_2d(Vec2::default()),
            Vec2::new(5.0, 0.0)
        );
        let pic = lyt.find_pane("P_Picture").unwrap();
        assert_eq!(
            pic.global_matrix().transform_2d(Vec2::default()),
            Vec2::new(5.0 - 200.0, 20.0)
        );
        assert_eq!(root.global_alpha(), 128.0 / 255.0);
        assert_eq!(pic.global_alpha(), 1.0 * (128.0 / 255.0));
        // The picture does not pass its alpha on.
        assert!(!pic.influences_alpha);
        assert_eq!(lyt.find_pane("B_Hit").unwrap().global_alpha(), 1.0);
    }

    #[test]
    fn top_left_corner_origin() {
        let mut file = fixtures::layout();
        if let Some(lytkit_format::layout::Block::Info(i)) = file.blocks.first_mut() {
            i.origin = 0;
        }
        let mut lyt = Layout::new(Arc::new(file), "corner");
        lyt.panes_mut()[0].translate = Vec3::default();
        lyt.panes_mut()[0].rotate = Vec3::default();
        lyt.calculate();
        let m = lyt.root().unwrap().global_matrix();
        assert_eq!(m.transform_2d(Vec2::default()), Vec2::new(-200.0, 120.0));
    }

    #[test]
    fn cafe_text_positions() {
        let mut file = fixtures::cafe_layout(0x0202_0000);
        for (y, row) in [Vertical::Center, Vertical::Top, Vertical::Bottom]
            .into_iter()
            .enumerate()
        {
            for (x, column) in [Horizontal::Center, Horizontal::Left, Horizontal::Right]
                .into_iter()
                .enumerate()
            {
                let pane = &mut file.pane_mut("T_Text").unwrap().pane;
                pane.as_text_mut().unwrap().position = (x + 4 * y) as u8;
                let lyt = Layout::new(Arc::new(file.clone()), "positions");
                let text = lyt.find_text_box("T_Text").unwrap();
                assert_eq!((text.position_x, text.position_y), (column, row));
            }
        }
    }

    #[test]
    fn hit_test_follows_the_projected_rectangle() {
        let mut layout = layout();
        let pane = &mut layout.panes_mut()[0];
        pane.size = Vec2::new(64., 32.);
        let tl = pane.top_left();
        let center = Vec2::new(tl.x + 32., tl.y - 16.);
        for angle in [Vec3::new(60., 0., 12.), Vec3::new(0., 60., 12.)] {
            pane.global_matrix = Mtx34::srt(Vec3::new(25., -10., 150.), angle, Vec2::new(-1., 2.));
            let project = |p| pane.global_matrix.transform_2d(p);
            assert!(pane.hit_test(project(center)));
            assert!(!pane.hit_test(project(Vec2::new(tl.x - 1., center.y))));
            assert!(!pane.hit_test(project(Vec2::new(center.x, tl.y + 1.))));
        }
        pane.global_matrix = Mtx34::srt(Vec3::default(), Vec3::new(90., 0., 0.), Vec2::new(1., 1.));
        assert!(!pane.hit_test(pane.global_matrix.transform_2d(center)));
    }

    #[test]
    fn visibility_and_hits() {
        let mut lyt = layout();
        lyt.calculate();
        let hit = lyt.pane_index("B_Hit").unwrap();
        assert!(lyt.is_visible_in_tree(hit));
        lyt.panes_mut()[1].visible = false;
        assert!(!lyt.is_visible_in_tree(hit));
        assert!(lyt.panes()[hit].visible);

        let pane = &lyt.panes()[hit];
        let centre = pane
            .global_matrix()
            .transform_2d(Vec2::new(pane.top_left().x + 1.0, pane.top_left().y - 1.0));
        assert!(pane.hit_test(centre));
        assert!(!pane.hit_test(Vec2::new(centre.x + 1000.0, centre.y)));
    }

    #[test]
    fn materials_and_textures() {
        let mut lyt = layout();
        assert_eq!(lyt.materials().len(), lyt.resource().materials().len());
        let pic = lyt.pane_index("P_Picture").unwrap();
        let name = lyt.pane_material(pic).unwrap().name().to_string();
        assert_eq!(lyt.find_material(&name).unwrap().index(), 1);
        assert_eq!(lyt.textures(), ["texture_09.bclim", "texture_00.bclim"]);
        assert_eq!(lyt.add_texture("texture_00.bclim"), 1);
        assert_eq!(lyt.add_texture("extra.bclim"), 2);
        let mat = lyt.find_material_mut(&name).unwrap();
        mat.textures[0] = Some(2);
        mat.white = Rgba::new(1, 2, 3, 4);
        assert_eq!(lyt.materials()[1].white, Rgba::new(1, 2, 3, 4));
        assert_ne!(lyt.resource().materials()[1].white, Rgba::new(1, 2, 3, 4));
        assert!(lyt.set_texture(&name, 1, "swapped.bclim"));
        assert_eq!(lyt.materials()[1].textures[1], Some(3));
        assert!(!lyt.set_texture(&name, 2, "swapped.bclim"));
        assert!(!lyt.set_texture("nope", 0, "swapped.bclim"));
    }

    #[test]
    fn text_boxes() {
        let mut lyt = layout();
        let t = lyt.pane_index("T_Text").unwrap();
        assert_eq!(
            lyt.panes()[t].text().unwrap().text_string(),
            "Hello, lytkit!"
        );
        assert!(lyt.root().unwrap().text().is_none());
        assert!(lyt.find_text_box("RootPane").is_none());
        assert!(lyt.find_text_box("nope").is_none());
        let font = fixtures::font();
        let before = lyt.panes()[t].layout_text(&font).len();
        lyt.find_text_box_mut("T_Text").unwrap().set_text("0");
        assert_eq!(lyt.find_text_box("T_Text").unwrap().text_string(), "0");
        assert!(lyt.panes()[t].layout_text(&font).len() < before);
        let data = fixtures::all()
            .into_iter()
            .find(|(n, _)| n == "archive_LZ.bin")
            .unwrap()
            .1;
        let res = Resources::new(DarcAccessor::read(&data).unwrap());
        assert!(lyt.text_font(&res, t).is_some());
        assert!(lyt.text_font(&res, 0).is_none());
    }

    #[test]
    fn origins() {
        assert_eq!(Horizontal::from_packed(4), Horizontal::Center);
        assert_eq!(Vertical::from_packed(4), Vertical::Center);
        assert_eq!(Horizontal::from_packed(8), Horizontal::Right);
        assert_eq!(Vertical::from_packed(8), Vertical::Bottom);
        assert_eq!(strip_ext("a.BCLYT", ".bclyt"), "a");
        assert_eq!(strip_ext("a", ".bclyt"), "a");
    }
}
