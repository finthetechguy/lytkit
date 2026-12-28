//! Operations on panes, groups and textures.

use std::collections::{BTreeMap, BTreeSet};

use lytkit_convert::{decode_png, format_name, loses_colour, pixel_format, replace_bclim};
use lytkit_format::animation::{AnimBlock, AnimTarget};
use lytkit_format::layout::{
    Block, CafeGroupNode, CafePane, CafeText, Filter, GroupNode, Material, OwnedControl, OwnedPart,
    Pane, PaneKind, PaneNode, Picture, TexCoordGen, TexMap, TexSrt, TextBox, Wrap,
};
use lytkit_format::{Animation, FixedName, Flavor, Layout, Rgba, TextureFormat, Vec2, Vec3};

use crate::{Change, Error, FileKind, Session};

/// A kind of pane that [`Session::add_pane`] can make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NewPane {
    /// A pane that only groups and moves its children.
    Null,
    /// A picture with a material of its own, and no texture.
    Picture,
    /// A text box with a material of its own, in the first font of the layout.
    Text,
    /// An area used for hit tests.
    Bounding,
}

impl NewPane {
    fn base_name(self) -> &'static str {
        match self {
            NewPane::Null => "N_Null_00",
            NewPane::Picture => "P_Picture_00",
            NewPane::Text => "T_Text_00",
            NewPane::Bounding => "B_Bounding_00",
        }
    }
}

impl Session {
    /// Adds a pane at the end of `parent` and returns its name.
    pub fn add_pane(&mut self, path: &str, parent: &str, kind: NewPane) -> Result<String, Error> {
        self.edit(path, "Add pane", |layout| {
            only_pane(layout, parent)?;
            let name = free_name(kind.base_name(), pane_limit(layout), |n| {
                layout.pane(n).is_some()
            });
            let node = new_pane(layout, kind, &name)?;
            layout.add_pane(parent, None, node)?;
            Ok(name)
        })
    }

    /// Copies a pane with everything below it, places the copy after it, and returns the new name.
    ///
    /// The copies have materials of their own and are in no group.
    pub fn duplicate_pane(&mut self, path: &str, name: &str) -> Result<String, Error> {
        self.edit(path, "Duplicate pane", |layout| {
            let mut node = only_pane(layout, name)?.clone();
            let (parent, index) = place_of(layout, name)
                .ok_or_else(|| Error::Refused("the root pane cannot be copied".into()))?;
            rename_copies(
                layout,
                &mut node,
                &mut BTreeSet::new(),
                &mut BTreeMap::new(),
            )?;
            let copy = node.pane.name.to_string();
            layout.add_pane(&parent, Some(index + 1), node)?;
            Ok(copy)
        })
    }

    /// Removes a pane with everything below it, and takes the panes out of all groups.
    ///
    /// Materials that no pane uses any more are removed too, unless the layout has parts that replace
    /// panes, because those name materials by index.
    pub fn delete_pane(&mut self, path: &str, name: &str) -> Result<(), Error> {
        self.edit(path, "Delete pane", |layout| {
            let node = only_pane(layout, name)?;
            let names: Vec<String> = node.iter().map(|n| n.pane.name.to_string()).collect();
            let all: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some((_, control)) = controls_with(layout, &all)?.first() {
                let used = all.iter().find(|n| control.panes.iter().any(|p| p == **n));
                return Err(Error::Refused(format!(
                    "pane `{}` is used by the control `{}`",
                    used.unwrap_or(&name),
                    control.instance.as_deref().unwrap_or(&control.name)
                )));
            }
            let removed = layout.remove_pane(name)?;
            for group in layout.group_names() {
                for pane in &names {
                    while layout.remove_group_member(&group, pane)? {}
                }
            }
            let has_overrides = layout.panes().any(|n| replaces_panes(&n.pane));
            if !has_overrides && !replaces_panes(&removed.pane) {
                let used: BTreeSet<u16> = removed
                    .iter()
                    .flat_map(|n| materials_of(&n.pane.kind))
                    .collect();
                for index in used.into_iter().rev() {
                    let in_use = |n: &PaneNode| materials_of(&n.pane.kind).contains(&index);
                    if !layout.panes().any(in_use) {
                        layout.remove_material(index.into())?;
                    }
                }
            }
            Ok(())
        })
    }

    /// Moves a pane to `index` in `parent`, or to the end when `None`.
    ///
    /// `index` counts the children of `parent` without the moved pane.
    pub fn move_pane(
        &mut self,
        path: &str,
        name: &str,
        parent: &str,
        index: Option<usize>,
    ) -> Result<(), Error> {
        self.edit(path, "Move pane in tree", |layout| {
            only_pane(layout, name)?;
            only_pane(layout, parent)?;
            Ok(layout.reparent_pane(name, parent, index)?)
        })
    }

    /// The animations of the archive that have a curve for the pane `name`.
    pub fn animations_of(&self, name: &str) -> Vec<String> {
        self.files()
            .into_iter()
            .filter(|(path, kind)| {
                *kind == FileKind::Animation
                    && self.animation(path).is_ok_and(|a| animates(&a, name))
            })
            .map(|(path, _)| path)
            .collect()
    }

    /// Renames a pane, also in the groups, controls and parts that name it.
    ///
    /// Renames the pane in the animations listed in `animations` too. See [`Session::animations_of`].
    pub fn rename_pane(
        &mut self,
        path: &str,
        old: &str,
        new: &str,
        animations: &[String],
    ) -> Result<(), Error> {
        let layouts: Vec<String> = self
            .files()
            .into_iter()
            .filter(|(_, kind)| *kind == FileKind::Layout)
            .map(|(path, _)| path)
            .collect();
        self.change("Rename pane", |change| {
            let layout = change.layout_mut(path)?;
            only_pane(layout, old)?;
            if layout.root_pane().is_some_and(|r| r.pane.name == old) {
                return Err(Error::Refused("the root pane cannot be renamed".into()));
            }
            if new.is_empty() {
                return Err(Error::Refused("a pane needs a name".into()));
            }
            if layout.pane(new).is_some() {
                return Err(Error::Refused(format!("pane `{new}` already exists")));
            }
            if let Some(node) = layout.pane_mut(old) {
                node.pane.name = fixed(new, "a pane")?;
            }
            for block in &mut layout.blocks {
                match block {
                    Block::Groups(root) => rename_in_groups(root, old, new)?,
                    Block::CafeGroups(root) => rename_in_cafe_groups(root, old, new)?,
                    _ => {}
                }
            }
            let version = layout.header.version;
            for (index, mut control) in controls_with(layout, &[old])? {
                rename_in(&mut control.panes, old, new, "a control")?;
                layout.blocks[index] = Block::Raw(control.write(version)?);
            }
            if layout.flavor() == Flavor::Cafe {
                for other in &layouts {
                    rename_in_parts(change, other, stem(path), old, new)?;
                }
            }
            for animation in animations {
                rename_in_animation(change.animation_mut(animation)?, old, new)?;
            }
            Ok(())
        })
    }

    /// Adds a pane to a group.
    pub fn add_to_group(&mut self, path: &str, group: &str, pane: &str) -> Result<(), Error> {
        self.edit(path, "Add to group", |layout| {
            only_pane(layout, pane)?;
            if layout.flavor() == Flavor::Ctr {
                fixed::<0x10>(pane, "a group")?;
            }
            Ok(layout.add_group_member(group, pane)?)
        })
    }

    /// Takes a pane out of a group.
    pub fn remove_from_group(&mut self, path: &str, group: &str, pane: &str) -> Result<(), Error> {
        self.edit(path, "Remove from group", |layout| {
            if layout.remove_group_member(group, pane)? {
                Ok(())
            } else {
                Err(Error::Refused(format!("`{pane}` is not in `{group}`")))
            }
        })
    }

    /// Makes a texture map of a material show the texture file with the name `texture`.
    ///
    /// Adds the first texture map to a material that has none.
    pub fn set_texture(
        &mut self,
        path: &str,
        material: usize,
        map: usize,
        texture: &str,
    ) -> Result<(), Error> {
        let files = self.files();
        let in_archive = files.iter().any(|(path, kind)| {
            *kind == FileKind::Texture && path.rsplit('/').next() == Some(texture)
        });
        self.edit(path, "Change texture", |layout| {
            let index = match layout.textures().iter().position(|t| t == texture) {
                Some(index) => index as u16,
                None if in_archive => layout.add_texture(texture)?,
                None => return Err(Error::Refused(format!("no texture `{texture}`"))),
            };
            let materials = layout.materials_mut();
            let Some(changed) = materials.and_then(|m| m.get_mut(material)) else {
                return Err(Error::Refused(format!("no material {material}")));
            };
            if let Some(map) = changed.tex_maps.get_mut(map) {
                map.texture = index;
                return Ok(());
            }
            if map > 0 || !changed.tex_maps.is_empty() {
                return Err(Error::Refused(format!("the material has no texture {map}")));
            }
            changed.tex_maps.push(TexMap {
                texture: index,
                wrap_s: Wrap::Clamp,
                wrap_t: Wrap::Clamp,
                min_filter: Filter::Linear,
                mag_filter: Filter::Linear,
                high_bits: [0; 2],
            });
            changed.tex_srts = vec![TexSrt::IDENTITY];
            changed.tex_coord_gens = vec![TexCoordGen {
                kind: 0,
                source: 0,
                reserved: [0; 2],
            }];
            // Wii U files have one more word for each generator.
            let extra = layout.cafe_materials_mut().map(|m| &mut m.extra);
            if let Some(extra) = extra.and_then(|e| e.get_mut(material)) {
                extra.generator_data = vec![0];
            }
            if let Some(root) = layout.root_pane_mut() {
                add_tex_coords(root, material);
            }
            Ok(())
        })
    }

    /// Replaces a texture with a PNG image, in its own format when `format` is `None`.
    ///
    /// Returns a warning if the format cannot hold the colour of the image.
    pub fn replace_texture(
        &mut self,
        path: &str,
        png: &[u8],
        format: Option<TextureFormat>,
    ) -> Result<Option<String>, Error> {
        let original = self.texture(path)?;
        self.change("Replace texture", |change| {
            let old = change.bytes(path)?;
            let target = format.unwrap_or_else(|| pixel_format(&original));
            let refused = |e: lytkit_convert::Error| Error::Refused(e.to_string());
            let image = decode_png(png).map_err(refused)?;
            change.set_bytes(path, replace_bclim(&old, png, format).map_err(refused)?)?;
            Ok(loses_colour(&image, target).then(|| {
                let target = format_name(target).unwrap_or("this format");
                format!("`{target}` has no colour, so the colour of the image is lost")
            }))
        })
    }
}

// Gives the panes with a material the texture coordinates of a whole texture, if they have none.
fn add_tex_coords(node: &mut PaneNode, material: usize) {
    let sets = match node.pane.kind.content_mut() {
        PaneKind::Picture(p) if usize::from(p.material) == material => Some(&mut p.tex_coords),
        PaneKind::Window(w) if usize::from(w.content.material) == material => {
            Some(&mut w.content.tex_coords)
        }
        _ => None,
    };
    if let Some(sets) = sets.filter(|sets| sets.is_empty()) {
        sets.push(lytkit_format::TexCoords {
            top_left: Vec2::new(0.0, 0.0),
            top_right: Vec2::new(1.0, 0.0),
            bottom_left: Vec2::new(0.0, 1.0),
            bottom_right: Vec2::new(1.0, 1.0),
        });
    }
    for child in &mut node.children {
        add_tex_coords(child, material);
    }
}

// The pane with `name`, unless several panes share the name.
fn only_pane<'a>(layout: &'a Layout, name: &str) -> Result<&'a PaneNode, Error> {
    let mut found = layout.panes().filter(|n| n.pane.name == name);
    match (found.next(), found.next()) {
        (Some(node), None) => Ok(node),
        (Some(_), Some(_)) => Err(Error::Refused(format!("several panes are named `{name}`"))),
        _ => Err(Error::Refused(format!("no pane `{name}` in the layout"))),
    }
}

fn place_of(layout: &Layout, name: &str) -> Option<(String, usize)> {
    layout.panes().find_map(|n| {
        let index = n.children.iter().position(|c| c.pane.name == name)?;
        Some((n.pane.name.to_string(), index))
    })
}

// The first name of the form `stem_NN` that is free and fits in `limit` bytes.
fn free_name(base: &str, limit: usize, taken: impl Fn(&str) -> bool) -> String {
    let stem = match base.rsplit_once('_') {
        Some((stem, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => stem,
        _ => base,
    };
    let mut number = 0;
    loop {
        let end = format!("_{number:02}");
        let mut cut = stem.len().min(limit - end.len());
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        let name = format!("{}{end}", &stem[..cut]);
        if !taken(&name) {
            return name;
        }
        number += 1;
    }
}

// Names of this length also fit in groups and animations.
fn pane_limit(layout: &Layout) -> usize {
    match layout.flavor() {
        Flavor::Ctr => 0x10,
        _ => 0x18,
    }
}

fn free_material(layout: &Layout, base: &str) -> String {
    // The Wii U holds longer names, but finds some materials by the first 20 bytes.
    free_name(base, 0x14, |n| layout.material_index(n).is_some())
}

fn new_pane(layout: &mut Layout, kind: NewPane, name: &str) -> Result<PaneNode, Error> {
    let cafe = layout.flavor() == Flavor::Cafe;
    let mut size = Vec2::new(64.0, 64.0);
    let content = match kind {
        NewPane::Null => PaneKind::Null { extra: Vec::new() },
        NewPane::Bounding => PaneKind::Bounding { extra: Vec::new() },
        NewPane::Picture => PaneKind::Picture(Picture {
            vertex_colors: [Rgba::WHITE; 4],
            material: new_material(layout, name)?,
            reserved: 0,
            tex_coords: Vec::new(),
            extra: Vec::new(),
        }),
        NewPane::Text => {
            if layout.fonts().is_empty() {
                return Err(Error::Refused("the layout has no font for a text".into()));
            }
            let sizes = layout.panes().filter_map(|n| n.pane.as_text());
            let font_size = sizes.map(|t| t.font_size).next();
            let font_size = font_size.unwrap_or(Vec2::new(16.0, 16.0));
            size = Vec2::new(font_size.x * 8.0, font_size.y * 1.5);
            let mut text = TextBox {
                buffer_size: 0,
                material: new_material(layout, name)?,
                font: 0,
                position: if cafe { 0 } else { 4 },
                alignment: 0,
                flags: 0,
                reserved: 0,
                top_color: Rgba::WHITE,
                bottom_color: Rgba::WHITE,
                font_size,
                char_space: 0.0,
                line_space: 0.0,
                text: Vec::new(),
            };
            text.set_text("Text")?;
            PaneKind::Text(text)
        }
    };
    let text = (cafe && kind == NewPane::Text).then(|| CafeText {
        italic: 0.0,
        has_id: false,
        settings: vec![
            0;
            if layout.header.version < 0x0500_0000 {
                28
            } else {
                32
            }
        ],
        suffix: Vec::new(),
    });
    let kind = if cafe {
        PaneKind::Cafe(Box::new(CafePane {
            user: [0; 8],
            kind: content,
            text,
        }))
    } else {
        content
    };
    Ok(PaneNode::new(Pane {
        flags: 1,
        // The centre on each console.
        origin: if cafe { 0 } else { 4 },
        alpha: 255,
        mag_flags: 0,
        name: fixed(name, "a pane")?,
        translate: Vec3::default(),
        rotate: Vec3::default(),
        scale: Vec2::new(1.0, 1.0),
        size,
        kind,
    }))
}

fn new_material(layout: &mut Layout, base: &str) -> Result<u16, Error> {
    let name = free_material(layout, base);
    let constant = match layout.flavor() {
        Flavor::Ctr => Rgba::WHITE,
        _ => Rgba::default(),
    };
    let index = layout.add_material(Material {
        name: cut(&name),
        black: Rgba::default(),
        white: Rgba::WHITE,
        // Wii U files have no such colours.
        tev_constants: [constant; 5],
        tex_maps: Vec::new(),
        tex_srts: Vec::new(),
        tex_coord_gens: Vec::new(),
        tev_stages: Vec::new(),
        alpha_compare: None,
        blend: None,
        blend_alpha: None,
        texture_only: false,
        high_flags: 0,
    })?;
    set_full_name(layout, index, &name);
    Ok(index)
}

// Material names over 20 bytes are kept apart from the shared fields.
fn set_full_name(layout: &mut Layout, index: u16, name: &str) {
    let extra = layout.cafe_materials_mut().map(|m| &mut m.extra);
    if let Some(extra) = extra.and_then(|e| e.get_mut(usize::from(index))) {
        extra.name = cut(name);
    }
}

// Gives every pane of a copied tree a free name and its own materials.
fn rename_copies(
    layout: &mut Layout,
    node: &mut PaneNode,
    names: &mut BTreeSet<String>,
    materials: &mut BTreeMap<u16, u16>,
) -> Result<(), Error> {
    let old = node.pane.name.to_string();
    let name = free_name(&old, pane_limit(layout), |n| {
        names.contains(n) || layout.pane(n).is_some()
    });
    node.pane.name = fixed(&name, "a pane")?;
    names.insert(name);
    for index in materials_mut(&mut node.pane.kind) {
        *index = match materials.get(index) {
            Some(copy) => *copy,
            None => {
                let copy = copy_material(layout, *index)?;
                materials.insert(*index, copy);
                copy
            }
        };
    }
    node.children
        .iter_mut()
        .try_for_each(|c| rename_copies(layout, c, names, materials))
}

fn copy_material(layout: &mut Layout, index: u16) -> Result<u16, Error> {
    let at = usize::from(index);
    let missing = || Error::Refused(format!("the layout has no material {index}"));
    let mut material = layout.materials().get(at).cloned().ok_or_else(missing)?;
    let base = layout.material_name(at).ok_or_else(missing)?;
    let name = free_material(layout, &base);
    material.name = cut(&name);
    let copy = layout.add_material(material)?;
    if let Some(cafe) = layout.cafe_materials_mut()
        && let Some(extra) = cafe.extra.get(at).cloned()
    {
        cafe.extra[usize::from(copy)] = extra;
    }
    set_full_name(layout, copy, &name);
    Ok(copy)
}

fn materials_of(kind: &PaneKind) -> Vec<u16> {
    match kind.content() {
        PaneKind::Picture(p) => vec![p.material],
        PaneKind::Text(t) => vec![t.material],
        PaneKind::Window(w) => std::iter::once(w.content.material)
            .chain(w.frames.iter().map(|f| f.material))
            .collect(),
        _ => Vec::new(),
    }
}

fn materials_mut(kind: &mut PaneKind) -> Vec<&mut u16> {
    match kind.content_mut() {
        PaneKind::Picture(p) => vec![&mut p.material],
        PaneKind::Text(t) => vec![&mut t.material],
        PaneKind::Window(w) => std::iter::once(&mut w.content.material)
            .chain(w.frames.iter_mut().map(|f| &mut f.material))
            .collect(),
        _ => Vec::new(),
    }
}

// True for a part with replacement panes, or with a body that cannot be read.
fn replaces_panes(pane: &Pane) -> bool {
    match pane.cafe_part() {
        Ok(Some(part)) => part.overrides.iter().any(|o| o.pane.is_some()),
        Ok(None) => false,
        Err(_) => matches!(pane.kind, PaneKind::Cafe(_)),
    }
}

// The controls of a Wii U layout that use one of `panes`, with the index of their block.
fn controls_with(layout: &Layout, panes: &[&str]) -> Result<Vec<(usize, OwnedControl)>, Error> {
    let mut out = Vec::new();
    if layout.flavor() != Flavor::Cafe {
        return Ok(out);
    }
    for (index, block) in layout.blocks.iter().enumerate() {
        let Block::Raw(section) = block else {
            continue;
        };
        if section.magic != OwnedControl::MAGIC {
            continue;
        }
        match OwnedControl::read(&section.body, layout.header.version) {
            Ok(control) => {
                if control.panes.iter().any(|p| panes.iter().any(|n| p == *n)) {
                    out.push((index, control));
                }
            }
            Err(_) => {
                let holds = |n: &&str| section.body.windows(n.len()).any(|w| w == n.as_bytes());
                if let Some(name) = panes.iter().find(|n| holds(n)) {
                    return Err(Error::Refused(format!(
                        "pane `{name}` is used by a control that cannot be read"
                    )));
                }
            }
        }
    }
    Ok(out)
}

fn animates(animation: &Animation, name: &str) -> bool {
    let entries = animation.info().map(|i| i.entries.as_slice());
    let entries = entries.unwrap_or_default().iter();
    entries
        .zip(animation.entry_names())
        .any(|(e, n)| e.target == AnimTarget::Pane && n == name)
}

pub(crate) fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

fn fixed<const N: usize>(name: &str, holder: &str) -> Result<FixedName<N>, Error> {
    FixedName::new(name).ok_or_else(|| {
        Error::Refused(format!(
            "`{name}` does not fit in {holder}, which holds {N} bytes"
        ))
    })
}

// The first bytes of a name that fit.
fn cut<const N: usize>(name: &str) -> FixedName<N> {
    let mut out = FixedName([0; N]);
    let len = name.len().min(N);
    out.0[..len].copy_from_slice(&name.as_bytes()[..len]);
    out
}

fn rename_in<const N: usize>(
    names: &mut [FixedName<N>],
    old: &str,
    new: &str,
    holder: &str,
) -> Result<bool, Error> {
    let mut found = false;
    for name in names.iter_mut().filter(|n| **n == *old) {
        *name = fixed(new, holder)?;
        found = true;
    }
    Ok(found)
}

fn rename_in_groups(node: &mut GroupNode, old: &str, new: &str) -> Result<(), Error> {
    rename_in(&mut node.group.panes, old, new, "a group")?;
    let mut children = node.children.iter_mut();
    children.try_for_each(|c| rename_in_groups(c, old, new))
}

fn rename_in_cafe_groups(node: &mut CafeGroupNode, old: &str, new: &str) -> Result<(), Error> {
    rename_in(&mut node.panes, old, new, "a group")?;
    let mut children = node.children.iter_mut();
    children.try_for_each(|c| rename_in_cafe_groups(c, old, new))
}

// Renames the pane in the parts of the layout at `path` that place the layout `placed`.
fn rename_in_parts(
    change: &mut Change<'_>,
    path: &str,
    placed: &str,
    old: &str,
    new: &str,
) -> Result<(), Error> {
    let names_pane = |pane: &Pane| {
        pane.cafe_part().ok().flatten().is_some_and(|part| {
            part.layout_base()
                .rsplit('/')
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(placed))
                && part.overrides.iter().any(|o| o.name == *old)
        })
    };
    // A layout that cannot be read is not shown in an editor, so its parts stay as they are.
    let Ok(layout) = change.layout(path) else {
        return Ok(());
    };
    let panes: Vec<String> = layout
        .panes()
        .filter(|n| names_pane(&n.pane))
        .map(|n| n.pane.name.to_string())
        .collect();
    for pane in panes {
        only_pane(&layout, &pane)?;
        let layout = change.layout_mut(path)?;
        let version = layout.header.version;
        let node = layout.pane_mut(&pane);
        if let Some(PaneKind::Part { body }) = node.map(|n| n.pane.kind.content_mut()) {
            let mut part = OwnedPart::read(body, version).map_err(|_| {
                Error::Refused(format!(
                    "part `{pane}` in {path} changes `{old}`, but cannot be read"
                ))
            })?;
            for change in part.overrides.iter_mut().filter(|o| o.name == *old) {
                change.name = fixed(new, "a part")?;
            }
            *body = part.write(version)?;
        }
    }
    Ok(())
}

fn rename_in_animation(animation: &mut Animation, old: &str, new: &str) -> Result<(), Error> {
    let names = animation.entry_names();
    let exists = animates(animation, new);
    for block in &mut animation.blocks {
        let (info, full) = match block {
            AnimBlock::Info(info) => (info, None),
            AnimBlock::CafeInfo(cafe) => (&mut cafe.info, Some(&mut cafe.names)),
            _ => continue,
        };
        let found: Vec<usize> = (0..info.entries.len().min(names.len()))
            .filter(|&i| info.entries[i].target == AnimTarget::Pane && names[i] == old)
            .collect();
        if !found.is_empty() && exists {
            return Err(Error::Refused(format!(
                "an animation already has a curve for `{new}`"
            )));
        }
        match full {
            Some(full) => {
                for i in found {
                    full[i] = fixed(new, "an animation")?;
                    info.entries[i].name = cut(new);
                }
            }
            None => {
                for i in found {
                    info.entries[i].name = fixed(new, "an animation")?;
                }
            }
        }
    }
    Ok(())
}
