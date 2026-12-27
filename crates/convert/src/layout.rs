//! Lossless conversion between [`Layout`] files and TOML.

use std::collections::HashMap;

use lytkit_format::layout::{
    AlphaCompare, BlendMode, Block, CafeGroupNode, CafeMaterial, CafeMaterials, CafePane, CafeText,
    Filter, Group, GroupNode, LayoutInfo, Material, Materials, NameList, OwnedControl,
    OwnedOverride, OwnedPart, Pane, PaneKind, PaneNode, PartProperties, Picture, TevCombiner,
    TevStage, TexCoordGen, TexMap, TexSrt, TextBox, UserData, UserDataEntry, UserDataValue, Window,
    WindowContent, WindowFrame, Wrap,
};
use lytkit_format::{FixedName, Flavor, Layout, RawSection};
use serde::{Deserialize, Serialize};

use crate::common::{
    Float32, HeaderDoc, NameDoc, RawSectionDoc, TexCoordsDoc, arr_to_rgba, arr_to_vec2,
    arr_to_vec3, cut_name, hex_bytes, hex_u32, is_false, is_zero_bytes, is_zero_u8, is_zero_u16,
    is_zero_u32, rgba_to_arr, vec2_to_arr, vec3_to_arr,
};
use crate::{Error, from_toml, to_toml};

/// Converts a binary layout (`CLYT` or Wii U `FLYT`) into lossless TOML text.
pub fn bclyt_to_toml(data: &[u8]) -> Result<String, Error> {
    let layout = Layout::read(data)?;
    layout_to_toml(&layout)
}

/// Converts lossless TOML text into a binary layout (`CLYT` or Wii U `FLYT`).
pub fn toml_to_bclyt(text: &str) -> Result<Vec<u8>, Error> {
    let layout = layout_from_toml(text)?;
    Ok(layout.write()?)
}

/// Converts a [`Layout`] into lossless TOML text.
pub fn layout_to_toml(layout: &Layout) -> Result<String, Error> {
    let doc = LayoutDoc::from_layout(layout)?;
    to_toml(&doc)
}

/// Parses lossless TOML text into a [`Layout`].
pub fn layout_from_toml(text: &str) -> Result<Layout, Error> {
    let doc: LayoutDoc = from_toml(text)?;
    doc.to_layout()
}

/// Lookup tables for writing unique names instead of raw indices.
struct NameMaps {
    textures: Vec<String>,
    texture_counts: HashMap<String, usize>,
    fonts: Vec<String>,
    font_counts: HashMap<String, usize>,
    materials: Vec<Option<String>>,
    material_counts: HashMap<String, usize>,
    cafe: Option<u32>,
}

impl NameMaps {
    fn from_layout(layout: &Layout) -> Self {
        let textures = layout.textures().to_vec();
        let mut texture_counts = HashMap::new();
        for name in &textures {
            *texture_counts.entry(name.clone()).or_insert(0) += 1;
        }
        let fonts = layout.fonts().to_vec();
        let mut font_counts = HashMap::new();
        for name in &fonts {
            *font_counts.entry(name.clone()).or_insert(0) += 1;
        }
        let mut materials = Vec::new();
        let mut material_counts = HashMap::new();
        for (i, m) in layout.materials().iter().enumerate() {
            let doc = match layout.cafe_materials() {
                Some(v) => NameDoc::from_fixed(&v.name(i)),
                None => NameDoc::from_fixed(&m.name),
            };
            let name = doc.as_text().map(str::to_owned);
            if let Some(ref s) = name {
                *material_counts.entry(s.clone()).or_insert(0) += 1;
            }
            materials.push(name);
        }
        NameMaps {
            textures,
            texture_counts,
            fonts,
            font_counts,
            materials,
            material_counts,
            cafe: (layout.flavor() == Flavor::Cafe).then_some(layout.header.version),
        }
    }

    fn texture_ref(&self, index: u16) -> NameRef {
        if let Some(name) = self.textures.get(usize::from(index))
            && self.texture_counts.get(name) == Some(&1)
        {
            return NameRef::Name(name.clone());
        }
        NameRef::Index(index)
    }

    fn font_ref(&self, index: u16) -> NameRef {
        if let Some(name) = self.fonts.get(usize::from(index))
            && self.font_counts.get(name) == Some(&1)
        {
            return NameRef::Name(name.clone());
        }
        NameRef::Index(index)
    }

    fn material_ref(&self, index: u16) -> NameRef {
        if let Some(Some(name)) = self.materials.get(usize::from(index))
            && self.material_counts.get(name) == Some(&1)
        {
            return NameRef::Name(name.clone());
        }
        NameRef::Index(index)
    }
}

/// Resolves name references back to table indices.
struct IndexMaps {
    textures: HashMap<String, u16>,
    fonts: HashMap<String, u16>,
    materials: HashMap<String, u16>,
    cafe: Option<u32>,
}

impl IndexMaps {
    fn from_doc(doc: &LayoutDoc) -> Self {
        let mut textures = HashMap::new();
        if let Some(ref txl) = doc.textures {
            for (i, name) in txl.names.iter().enumerate() {
                if let Ok(idx) = u16::try_from(i) {
                    textures.entry(name.clone()).or_insert(idx);
                }
            }
        }
        let mut fonts = HashMap::new();
        if let Some(ref fnl) = doc.fonts {
            for (i, name) in fnl.names.iter().enumerate() {
                if let Ok(idx) = u16::try_from(i) {
                    fonts.entry(name.clone()).or_insert(idx);
                }
            }
        }
        let mut materials = HashMap::new();
        if let Some(ref mats) = doc.materials {
            for (i, m) in mats.iter().enumerate() {
                if let (Some(name), Ok(idx)) = (m.name.as_text(), u16::try_from(i)) {
                    materials.entry(name.to_owned()).or_insert(idx);
                }
            }
        }
        IndexMaps {
            textures,
            fonts,
            materials,
            cafe: doc.header.is_cafe().then_some(doc.header.version),
        }
    }

    fn resolve(map: &HashMap<String, u16>, r: &NameRef, kind: &str) -> Result<u16, Error> {
        match r {
            NameRef::Index(i) => Ok(*i),
            NameRef::Name(name) => map
                .get(name)
                .copied()
                .ok_or_else(|| Error::InvalidToml(format!("unknown {kind} '{name}'"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum NameRef {
    Name(String),
    Index(u16),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LayoutDoc {
    header: HeaderDoc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    block_order: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    info: Option<LayoutInfoDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    textures: Option<NameListDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fonts: Option<NameListDoc>,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    materials_reserved: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    materials: Option<Vec<MaterialDoc>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    panes: Vec<PaneDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<GroupDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    user_data: Vec<UserDataDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    raw_sections: Vec<RawSectionDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    controls: Vec<ControlDoc>,
}

const CANONICAL_ORDER: &[&str] = &[
    "info",
    "textures",
    "fonts",
    "materials",
    "panes",
    "groups",
    "user_data",
    "raw",
    "control",
];

impl LayoutDoc {
    fn from_layout(layout: &Layout) -> Result<Self, Error> {
        if layout.flavor() == Flavor::Nx {
            return Err(Error::Unsupported("Switch layout".into()));
        }
        let maps = NameMaps::from_layout(layout);
        let mut info = None;
        let mut textures = None;
        let mut fonts = None;
        let mut materials_reserved = 0;
        let mut materials = None;
        let mut panes = Vec::new();
        let mut groups = Vec::new();
        let mut user_data = Vec::new();
        let mut raw_sections = Vec::new();
        let mut controls = Vec::new();
        let mut order = Vec::new();
        let mut non_canonical = false;

        for block in &layout.blocks {
            match block {
                Block::Info(v) => {
                    if info.is_some() {
                        non_canonical = true;
                    } else {
                        info = Some(LayoutInfoDoc::from_info(v));
                    }
                    order.push("info".to_owned());
                }
                Block::Textures(v) => {
                    if textures.is_some() {
                        non_canonical = true;
                    } else {
                        textures = Some(NameListDoc::from_list(v));
                    }
                    order.push("textures".to_owned());
                }
                Block::Fonts(v) => {
                    if fonts.is_some() {
                        non_canonical = true;
                    } else {
                        fonts = Some(NameListDoc::from_list(v));
                    }
                    order.push("fonts".to_owned());
                }
                Block::Materials(v) => {
                    if materials.is_some() {
                        non_canonical = true;
                    } else {
                        materials_reserved = v.reserved;
                        materials = Some(
                            v.materials
                                .iter()
                                .map(|m| MaterialDoc::from_material(m, &maps))
                                .collect(),
                        );
                    }
                    order.push("materials".to_owned());
                }
                Block::CafeMaterials(v) => {
                    if materials.is_some() {
                        non_canonical = true;
                    } else {
                        materials_reserved = v.shared.reserved;
                        let pairs = v.shared.materials.iter().zip(&v.extra).enumerate();
                        materials = Some(
                            pairs
                                .map(|(i, (m, c))| MaterialDoc::from_cafe(m, v.name(i), c, &maps))
                                .collect(),
                        );
                    }
                    order.push("materials".to_owned());
                }
                Block::Panes(root) => {
                    if !panes.is_empty() {
                        non_canonical = true;
                    } else {
                        flatten_panes(root, None, &maps, &mut panes)?;
                    }
                    order.push("panes".to_owned());
                }
                Block::Groups(root) => {
                    if !groups.is_empty() {
                        non_canonical = true;
                    } else {
                        flatten_groups(root, None, &mut groups);
                    }
                    order.push("groups".to_owned());
                }
                Block::CafeGroups(root) => {
                    if !groups.is_empty() {
                        non_canonical = true;
                    } else {
                        flatten_groups(root, None, &mut groups);
                    }
                    order.push("groups".to_owned());
                }
                Block::UserData(v) => {
                    non_canonical = true;
                    user_data.push(UserDataDoc::from_data(v));
                    order.push("user_data".to_owned());
                }
                Block::Raw(v) => {
                    non_canonical = true;
                    if let Some(control) = ControlDoc::from_raw(v, maps.cafe) {
                        controls.push(control);
                        order.push("control".to_owned());
                        continue;
                    }
                    raw_sections.push(RawSectionDoc::from_raw(v));
                    order.push("raw".to_owned());
                }
                _ => return Err(Error::Unsupported("layout section".into())),
            }
        }

        if !non_canonical && !is_canonical_order(&order) {
            non_canonical = true;
        }

        Ok(LayoutDoc {
            header: HeaderDoc::from_header(&layout.header),
            block_order: non_canonical.then_some(order),
            info,
            textures,
            fonts,
            materials_reserved,
            materials,
            panes,
            groups,
            user_data,
            raw_sections,
            controls,
        })
    }

    fn to_layout(&self) -> Result<Layout, Error> {
        let header = self.header.to_header()?;
        let maps = IndexMaps::from_doc(self);
        let cafe = maps.cafe.is_some();

        let mut info = self.info.as_ref().map(LayoutInfoDoc::to_info);
        let mut textures = self.textures.as_ref().map(NameListDoc::to_list);
        let mut fonts = self.fonts.as_ref().map(NameListDoc::to_list);
        let mut materials = match &self.materials {
            Some(list) if cafe => {
                let mut shared = Materials {
                    materials: Vec::with_capacity(list.len()),
                    reserved: self.materials_reserved,
                };
                let mut extra = Vec::with_capacity(list.len());
                for m in list {
                    let (material, record) = m.to_cafe(&maps)?;
                    shared.materials.push(material);
                    extra.push(record);
                }
                Some(Block::CafeMaterials(CafeMaterials { shared, extra }))
            }
            Some(list) => Some(Block::Materials(Materials {
                materials: list
                    .iter()
                    .map(|m| m.to_ctr(&maps))
                    .collect::<Result<_, _>>()?,
                reserved: self.materials_reserved,
            })),
            None => None,
        };
        let mut panes = if !self.panes.is_empty() {
            Some(rebuild_panes(&self.panes, &maps)?)
        } else {
            None
        };
        let mut groups = if !self.groups.is_empty() {
            Some(if cafe {
                Block::CafeGroups(rebuild_groups(&self.groups)?)
            } else {
                Block::Groups(rebuild_groups(&self.groups)?)
            })
        } else {
            None
        };
        let mut user_data = self.user_data.iter().map(UserDataDoc::to_data);
        let mut raw_sections = self.raw_sections.iter().map(RawSectionDoc::to_raw);
        let mut controls = self.controls.iter().map(|c| c.to_raw(maps.cafe));

        let mut blocks = Vec::new();
        let order: Vec<&str> = match &self.block_order {
            Some(list) => list.iter().map(String::as_str).collect(),
            None => CANONICAL_ORDER.to_vec(),
        };

        for tag in order {
            match tag {
                "info" => {
                    if let Some(v) = info.take() {
                        blocks.push(Block::Info(v));
                    }
                }
                "textures" => {
                    if let Some(v) = textures.take() {
                        blocks.push(Block::Textures(v));
                    }
                }
                "fonts" => {
                    if let Some(v) = fonts.take() {
                        blocks.push(Block::Fonts(v));
                    }
                }
                "materials" => {
                    if let Some(v) = materials.take() {
                        blocks.push(v);
                    }
                }
                "panes" => {
                    if let Some(v) = panes.take() {
                        blocks.push(Block::Panes(v));
                    }
                }
                "groups" => {
                    if let Some(v) = groups.take() {
                        blocks.push(v);
                    }
                }
                "user_data" => {
                    if let Some(v) = user_data.next() {
                        blocks.push(Block::UserData(v));
                    } else if self.block_order.is_some() {
                        return Err(Error::InvalidToml("missing user_data entry".into()));
                    }
                }
                "raw" => {
                    if let Some(v) = raw_sections.next() {
                        blocks.push(Block::Raw(v?));
                    } else if self.block_order.is_some() {
                        return Err(Error::InvalidToml("missing raw_sections entry".into()));
                    }
                }
                "control" => {
                    if let Some(v) = controls.next() {
                        blocks.push(Block::Raw(v?));
                    } else if self.block_order.is_some() {
                        return Err(Error::InvalidToml("missing controls entry".into()));
                    }
                }
                other => {
                    return Err(Error::InvalidToml(format!("unknown block '{other}'")));
                }
            }
        }

        Ok(Layout { header, blocks })
    }
}

fn is_canonical_order(order: &[String]) -> bool {
    let mut last_idx = None;
    for item in order {
        let Some(idx) = CANONICAL_ORDER.iter().position(|&c| c == item) else {
            return false;
        };
        if let Some(prev) = last_idx
            && idx <= prev
        {
            return false;
        }
        last_idx = Some(idx);
    }
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct LayoutInfoDoc {
    origin: u8,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 3],
    width: Float32,
    height: Float32,
    #[serde(default, with = "hex_bytes", skip_serializing_if = "Vec::is_empty")]
    extra: Vec<u8>,
}

impl LayoutInfoDoc {
    fn from_info(v: &LayoutInfo) -> Self {
        LayoutInfoDoc {
            origin: v.origin,
            reserved: v.reserved,
            width: Float32(v.width),
            height: Float32(v.height),
            extra: v.extra.clone(),
        }
    }

    fn to_info(&self) -> LayoutInfo {
        LayoutInfo {
            origin: self.origin,
            reserved: self.reserved,
            width: self.width.0,
            height: self.height.0,
            extra: self.extra.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct NameListDoc {
    #[serde(default)]
    names: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    reserved: u16,
}

impl NameListDoc {
    fn from_list(v: &NameList) -> Self {
        NameListDoc {
            names: v.names.clone(),
            reserved: v.reserved,
        }
    }

    fn to_list(&self) -> NameList {
        NameList {
            names: self.names.clone(),
            reserved: self.reserved,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum WrapDoc {
    Named(WrapNamed),
    Other(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WrapNamed {
    Clamp,
    Repeat,
    Mirror,
}

impl From<Wrap> for WrapDoc {
    fn from(w: Wrap) -> Self {
        match w {
            Wrap::Clamp => WrapDoc::Named(WrapNamed::Clamp),
            Wrap::Repeat => WrapDoc::Named(WrapNamed::Repeat),
            Wrap::Mirror => WrapDoc::Named(WrapNamed::Mirror),
            Wrap::Other(v) => WrapDoc::Other(v),
        }
    }
}

impl From<WrapDoc> for Wrap {
    fn from(w: WrapDoc) -> Self {
        match w {
            WrapDoc::Named(WrapNamed::Clamp) => Wrap::Clamp,
            WrapDoc::Named(WrapNamed::Repeat) => Wrap::Repeat,
            WrapDoc::Named(WrapNamed::Mirror) => Wrap::Mirror,
            WrapDoc::Other(v) => Wrap::Other(v),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum FilterDoc {
    Named(FilterNamed),
    Other(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum FilterNamed {
    Near,
    Linear,
}

impl From<Filter> for FilterDoc {
    fn from(f: Filter) -> Self {
        match f {
            Filter::Near => FilterDoc::Named(FilterNamed::Near),
            Filter::Linear => FilterDoc::Named(FilterNamed::Linear),
            Filter::Other(v) => FilterDoc::Other(v),
        }
    }
}

impl From<FilterDoc> for Filter {
    fn from(f: FilterDoc) -> Self {
        match f {
            FilterDoc::Named(FilterNamed::Near) => Filter::Near,
            FilterDoc::Named(FilterNamed::Linear) => Filter::Linear,
            FilterDoc::Other(v) => Filter::Other(v),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MaterialDoc {
    name: NameDoc,
    black: [u8; 4],
    white: [u8; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tev_constants: Option<[[u8; 4]; 5]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tex_maps: Vec<TexMapDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tex_srts: Vec<TexSrtDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tex_coord_gens: Vec<TexCoordGenDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tev_stages: Vec<TevStageDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    combine_stages: Vec<CombineStageDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alpha_compare: Option<AlphaCompareDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blend: Option<BlendModeDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blend_alpha: Option<BlendModeDoc>,
    #[serde(default, skip_serializing_if = "is_false")]
    texture_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    indirect: Option<IndirectDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    projections: Vec<ProjectionDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    font_shadow: Option<FontShadowDoc>,
    #[serde(default, with = "hex_u32", skip_serializing_if = "is_zero_u32")]
    high_flags: u32,
}

/// Flag bits that count the Wii U records of a material.
const CAFE_RECORD_FLAGS: u32 = 0x3c000;

impl MaterialDoc {
    fn from_material(m: &Material, maps: &NameMaps) -> Self {
        MaterialDoc {
            name: NameDoc::from_fixed(&m.name),
            black: rgba_to_arr(m.black),
            white: rgba_to_arr(m.white),
            tev_constants: Some(m.tev_constants.map(rgba_to_arr)),
            tex_maps: m
                .tex_maps
                .iter()
                .map(|t| TexMapDoc {
                    texture: maps.texture_ref(t.texture),
                    wrap_s: t.wrap_s.into(),
                    wrap_t: t.wrap_t.into(),
                    min_filter: t.min_filter.into(),
                    mag_filter: t.mag_filter.into(),
                    high_bits: t.high_bits,
                })
                .collect(),
            tex_srts: m
                .tex_srts
                .iter()
                .map(|s| TexSrtDoc {
                    translate: vec2_to_arr(s.translate),
                    rotate: Float32(s.rotate),
                    scale: vec2_to_arr(s.scale),
                })
                .collect(),
            tex_coord_gens: m
                .tex_coord_gens
                .iter()
                .map(|g| TexCoordGenDoc {
                    kind: g.kind,
                    source: g.source,
                    reserved: g.reserved,
                    data: 0,
                })
                .collect(),
            tev_stages: m
                .tev_stages
                .iter()
                .map(|s| TevStageDoc {
                    color: TevCombinerDoc::from_combiner(s.color),
                    alpha: TevCombinerDoc::from_combiner(s.alpha),
                    konst_color: s.konst_color,
                    konst_alpha: s.konst_alpha,
                    konst_high: s.konst_high,
                })
                .collect(),
            alpha_compare: m.alpha_compare.map(|a| AlphaCompareDoc {
                function: a.function,
                reserved: a.reserved,
                reference: Float32(a.reference),
            }),
            blend: m.blend.map(BlendModeDoc::from_mode),
            blend_alpha: m.blend_alpha.map(BlendModeDoc::from_mode),
            texture_only: m.texture_only,
            combine_stages: Vec::new(),
            indirect: None,
            projections: Vec::new(),
            font_shadow: None,
            high_flags: m.high_flags,
        }
    }

    fn from_cafe(m: &Material, name: FixedName<28>, c: &CafeMaterial, maps: &NameMaps) -> Self {
        let mut doc = Self::from_material(m, maps);
        doc.name = NameDoc::from_fixed(&name);
        doc.tev_constants = None;
        for (g, data) in doc.tex_coord_gens.iter_mut().zip(&c.generator_data) {
            g.data = *data;
        }
        doc.combine_stages = c
            .stages
            .iter()
            .map(|&[color, alpha, a, b]| CombineStageDoc {
                color,
                alpha,
                reserved: [a, b],
            })
            .collect();
        doc.indirect = c.indirect.map(|[rotate, x, y]| IndirectDoc {
            rotate: Float32(rotate),
            scale: [Float32(x), Float32(y)],
        });
        doc.projections = c
            .projections
            .iter()
            .map(|&([x, y, w, h], flags)| ProjectionDoc {
                translate: [Float32(x), Float32(y)],
                scale: [Float32(w), Float32(h)],
                flags,
            })
            .collect();
        doc.font_shadow = c.shadow.map(|[black, white]| FontShadowDoc {
            black: rgba_to_arr(black),
            white: rgba_to_arr(white),
        });
        doc.high_flags &= !CAFE_RECORD_FLAGS;
        doc
    }

    fn to_ctr(&self, maps: &IndexMaps) -> Result<Material, Error> {
        if self.tev_constants.is_none() {
            return Err(Error::InvalidToml(
                "material is missing `tev_constants`".into(),
            ));
        }
        self.to_material(self.name.to_fixed()?, maps)
    }

    fn to_cafe(&self, maps: &IndexMaps) -> Result<(Material, CafeMaterial), Error> {
        let name = self.name.to_fixed()?;
        let mut material = self.to_material(cut_name(&name), maps)?;
        material.high_flags = material.high_flags & !CAFE_RECORD_FLAGS
            | u32::from(self.indirect.is_some()) << 14
            | (self.projections.len() as u32 & 3) << 15
            | u32::from(self.font_shadow.is_some()) << 17;
        let record = CafeMaterial {
            name,
            generator_data: self.tex_coord_gens.iter().map(|g| g.data).collect(),
            stages: self
                .combine_stages
                .iter()
                .map(|s| [s.color, s.alpha, s.reserved[0], s.reserved[1]])
                .collect(),
            indirect: self
                .indirect
                .map(|v| [v.rotate.0, v.scale[0].0, v.scale[1].0]),
            projections: self
                .projections
                .iter()
                .map(|p| {
                    let [x, y] = p.translate;
                    let [w, h] = p.scale;
                    ([x.0, y.0, w.0, h.0], p.flags)
                })
                .collect(),
            shadow: self
                .font_shadow
                .map(|s| [arr_to_rgba(s.black), arr_to_rgba(s.white)]),
        };
        Ok((material, record))
    }

    fn to_material(&self, name: FixedName<0x14>, maps: &IndexMaps) -> Result<Material, Error> {
        let mut tex_maps = Vec::with_capacity(self.tex_maps.len());
        for t in &self.tex_maps {
            tex_maps.push(TexMap {
                texture: IndexMaps::resolve(&maps.textures, &t.texture, "texture")?,
                wrap_s: t.wrap_s.into(),
                wrap_t: t.wrap_t.into(),
                min_filter: t.min_filter.into(),
                mag_filter: t.mag_filter.into(),
                high_bits: t.high_bits,
            });
        }
        Ok(Material {
            name,
            black: arr_to_rgba(self.black),
            white: arr_to_rgba(self.white),
            tev_constants: self.tev_constants.unwrap_or_default().map(arr_to_rgba),
            tex_maps,
            tex_srts: self
                .tex_srts
                .iter()
                .map(|s| TexSrt {
                    translate: arr_to_vec2(s.translate),
                    rotate: s.rotate.0,
                    scale: arr_to_vec2(s.scale),
                })
                .collect(),
            tex_coord_gens: self
                .tex_coord_gens
                .iter()
                .map(|g| TexCoordGen {
                    kind: g.kind,
                    source: g.source,
                    reserved: g.reserved,
                })
                .collect(),
            tev_stages: self
                .tev_stages
                .iter()
                .map(|s| TevStage {
                    color: s.color.to_combiner(),
                    alpha: s.alpha.to_combiner(),
                    konst_color: s.konst_color,
                    konst_alpha: s.konst_alpha,
                    konst_high: s.konst_high,
                })
                .collect(),
            alpha_compare: self.alpha_compare.map(|a| AlphaCompare {
                function: a.function,
                reserved: a.reserved,
                reference: a.reference.0,
            }),
            blend: self.blend.map(BlendModeDoc::to_mode),
            blend_alpha: self.blend_alpha.map(BlendModeDoc::to_mode),
            texture_only: self.texture_only,
            high_flags: self.high_flags,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TexMapDoc {
    texture: NameRef,
    wrap_s: WrapDoc,
    wrap_t: WrapDoc,
    min_filter: FilterDoc,
    mag_filter: FilterDoc,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    high_bits: [u8; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct TexSrtDoc {
    translate: [Float32; 2],
    rotate: Float32,
    scale: [Float32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TexCoordGenDoc {
    kind: u8,
    source: u8,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 2],
    #[serde(default, with = "hex_u32", skip_serializing_if = "is_zero_u32")]
    data: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct CombineStageDoc {
    color: u8,
    alpha: u8,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct IndirectDoc {
    rotate: Float32,
    scale: [Float32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct ProjectionDoc {
    translate: [Float32; 2],
    scale: [Float32; 2],
    #[serde(default, with = "hex_u32", skip_serializing_if = "is_zero_u32")]
    flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct FontShadowDoc {
    black: [u8; 4],
    white: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TevCombinerDoc {
    sources: [u8; 3],
    operands: [u8; 3],
    mode: u8,
    scale: u8,
    #[serde(default, skip_serializing_if = "is_false")]
    save_to_buffer: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    high_bit: bool,
}

impl TevCombinerDoc {
    fn from_combiner(c: TevCombiner) -> Self {
        TevCombinerDoc {
            sources: c.sources,
            operands: c.operands,
            mode: c.mode,
            scale: c.scale,
            save_to_buffer: c.save_to_buffer,
            high_bit: c.high_bit,
        }
    }

    fn to_combiner(self) -> TevCombiner {
        TevCombiner {
            sources: self.sources,
            operands: self.operands,
            mode: self.mode,
            scale: self.scale,
            save_to_buffer: self.save_to_buffer,
            high_bit: self.high_bit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct TevStageDoc {
    color: TevCombinerDoc,
    alpha: TevCombinerDoc,
    konst_color: u8,
    konst_alpha: u8,
    #[serde(default, with = "hex_u32", skip_serializing_if = "is_zero_u32")]
    konst_high: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct AlphaCompareDoc {
    function: u8,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 3],
    reference: Float32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct BlendModeDoc {
    op: u8,
    src: u8,
    dst: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    logic_op: u8,
}

impl BlendModeDoc {
    fn from_mode(m: BlendMode) -> Self {
        BlendModeDoc {
            op: m.op,
            src: m.src,
            dst: m.dst,
            logic_op: m.logic_op,
        }
    }

    fn to_mode(self) -> BlendMode {
        BlendMode {
            op: self.op,
            src: self.src,
            dst: self.dst,
            logic_op: self.logic_op,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PaneDoc {
    name: NameDoc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<NameDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_index: Option<usize>,
    flags: u8,
    origin: u8,
    alpha: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    mag_flags: u8,
    translate: [Float32; 3],
    rotate: [Float32; 3],
    scale: [Float32; 2],
    size: [Float32; 2],
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    user_bytes: [u8; 8],
    #[serde(flatten)]
    kind: PaneKindDoc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user_data: Option<UserDataDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum PaneKindDoc {
    Null {
        #[serde(default, with = "hex_bytes", skip_serializing_if = "Vec::is_empty")]
        extra: Vec<u8>,
    },
    Picture(PictureDoc),
    Text(TextBoxDoc),
    Window(WindowDoc),
    Bounding {
        #[serde(default, with = "hex_bytes", skip_serializing_if = "Vec::is_empty")]
        extra: Vec<u8>,
    },
    Part {
        #[serde(default, with = "hex_bytes", skip_serializing_if = "Vec::is_empty")]
        body: Vec<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part: Option<PartDoc>,
    },
}

/// A Wii U part and its overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PartDoc {
    layout: String,
    scale: [Float32; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    overrides: Vec<OverrideDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct OverrideDoc {
    name: NameDoc,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    usage: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    applies: Vec<PropertyName>,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    other_flags: [u8; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    properties: Option<PropertiesDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pane: Option<Box<PaneDoc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user_data: Option<UserDataDoc>,
}

/// The common properties that an override can apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PropertyName {
    UserBytes,
    Translate,
    Size,
    Scale,
    Rotate,
    Alpha,
}

const PROPERTY_BITS: [(PropertyName, u8); 6] = [
    (PropertyName::UserBytes, 4),
    (PropertyName::Translate, 8),
    (PropertyName::Size, 16),
    (PropertyName::Scale, 32),
    (PropertyName::Rotate, 64),
    (PropertyName::Alpha, 128),
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct PropertiesDoc {
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    user_bytes: [u8; 8],
    translate: [Float32; 3],
    rotate: [Float32; 3],
    scale: [Float32; 2],
    size: [Float32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alpha: Option<u8>,
}

/// How deep parts inside overrides are written as fields.
const MAX_PART_DEPTH: usize = 8;

impl PartDoc {
    // Returns `None` for a body that these fields cannot give back exactly.
    fn from_body(body: &[u8], maps: &NameMaps, depth: usize) -> Option<Self> {
        let version = maps.cafe.filter(|_| depth < MAX_PART_DEPTH)?;
        let part = OwnedPart::read(body, version).ok()?;
        // Bit 1 is the visible state and only has a meaning with bit 0.
        if part.overrides.iter().any(|o| o.flags[1] & 3 == 2) || part.write(version).ok()? != body {
            return None;
        }
        let overrides = part.overrides.iter().map(|o| {
            let [usage, mask, a, b] = o.flags;
            Some(OverrideDoc {
                name: NameDoc::from_fixed(&o.name),
                usage,
                visible: (mask & 1 != 0).then_some(mask & 2 != 0),
                applies: PROPERTY_BITS
                    .iter()
                    .filter(|(_, bit)| mask & bit != 0)
                    .map(|(name, _)| *name)
                    .collect(),
                other_flags: [a, b],
                properties: o.properties.map(|p| PropertiesDoc {
                    user_bytes: p.user,
                    translate: vec3_to_arr(p.translate),
                    rotate: vec3_to_arr(p.rotate),
                    scale: vec2_to_arr(p.scale),
                    size: vec2_to_arr(p.size),
                    alpha: p.alpha,
                }),
                pane: match &o.pane {
                    Some(p) => Some(Box::new(PaneDoc::from_pane(p, maps, depth + 1).ok()?)),
                    None => None,
                },
                user_data: o.user_data.as_ref().map(UserDataDoc::from_data),
            })
        });
        Some(PartDoc {
            overrides: overrides.collect::<Option<_>>()?,
            layout: part.layout,
            scale: vec2_to_arr(part.scale),
        })
    }

    fn to_body(&self, maps: &IndexMaps) -> Result<Vec<u8>, Error> {
        let version = maps
            .cafe
            .ok_or_else(|| Error::InvalidToml("only Wii U layouts can hold `part`".into()))?;
        let mut overrides = Vec::with_capacity(self.overrides.len());
        for o in &self.overrides {
            let mut mask = match o.visible {
                Some(visible) => 1 | u8::from(visible) << 1,
                None => 0,
            };
            for (name, bit) in PROPERTY_BITS {
                if o.applies.contains(&name) {
                    mask |= bit;
                }
            }
            let missing = match &o.properties {
                None => mask & 0xfc != 0,
                Some(p) => mask & 0x80 != 0 && p.alpha.is_none(),
            };
            if missing {
                return Err(Error::InvalidToml(format!(
                    "override of {:?} applies a property without a value",
                    o.name
                )));
            }
            overrides.push(OwnedOverride {
                name: o.name.to_fixed()?,
                flags: [o.usage, mask, o.other_flags[0], o.other_flags[1]],
                pane: o.pane.as_ref().map(|p| p.to_pane(maps)).transpose()?,
                user_data: o.user_data.as_ref().map(UserDataDoc::to_data),
                properties: o.properties.map(|p| PartProperties {
                    user: p.user_bytes,
                    translate: arr_to_vec3(p.translate),
                    rotate: arr_to_vec3(p.rotate),
                    scale: arr_to_vec2(p.scale),
                    size: arr_to_vec2(p.size),
                    alpha: p.alpha,
                }),
            });
        }
        let part = OwnedPart {
            layout: self.layout.clone(),
            scale: arr_to_vec2(self.scale),
            overrides,
        };
        Ok(part.write(version)?)
    }
}

/// A Wii U control and what its slots hold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ControlDoc {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instance: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    panes: Vec<PaneSlotDoc>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    animations: Vec<AnimationSlotDoc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PaneSlotDoc {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slot: Option<String>,
    pane: NameDoc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct AnimationSlotDoc {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slot: Option<String>,
    animation: String,
}

impl ControlDoc {
    // Returns `None` for a section that these fields cannot give back exactly.
    fn from_raw(section: &RawSection, version: Option<u32>) -> Option<Self> {
        let version = version.filter(|_| section.magic == OwnedControl::MAGIC)?;
        let c = OwnedControl::read(&section.body, version).ok()?;
        if c.write(version).ok()? != *section {
            return None;
        }
        Some(ControlDoc {
            panes: c
                .panes
                .iter()
                .enumerate()
                .map(|(i, pane)| PaneSlotDoc {
                    slot: c.pane_slots.get(i).cloned(),
                    pane: NameDoc::from_fixed(pane),
                })
                .collect(),
            animations: c
                .animations
                .iter()
                .enumerate()
                .map(|(i, animation)| AnimationSlotDoc {
                    slot: c.animation_slots.get(i).cloned(),
                    animation: animation.clone(),
                })
                .collect(),
            name: c.name,
            instance: c.instance,
        })
    }

    fn to_raw(&self, version: Option<u32>) -> Result<RawSection, Error> {
        let version = version
            .ok_or_else(|| Error::InvalidToml("only Wii U layouts can hold `controls`".into()))?;
        let control = OwnedControl {
            name: self.name.clone(),
            instance: self.instance.clone(),
            panes: self
                .panes
                .iter()
                .map(|p| p.pane.to_fixed())
                .collect::<Result<_, _>>()?,
            animations: self
                .animations
                .iter()
                .map(|a| a.animation.clone())
                .collect(),
            pane_slots: self.panes.iter().filter_map(|p| p.slot.clone()).collect(),
            animation_slots: self
                .animations
                .iter()
                .filter_map(|a| a.slot.clone())
                .collect(),
        };
        Ok(control.write(version)?)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PictureDoc {
    vertex_colors: [[u8; 4]; 4],
    material: NameRef,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    reserved: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tex_coords: Vec<TexCoordsDoc>,
    #[serde(default, with = "hex_bytes", skip_serializing_if = "Vec::is_empty")]
    extra: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TextBoxDoc {
    buffer_size: u16,
    material: NameRef,
    font: NameRef,
    position: u8,
    alignment: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    text_flags: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    reserved: u8,
    top_color: [u8; 4],
    bottom_color: [u8; 4],
    font_size: [Float32; 2],
    char_space: Float32,
    line_space: Float32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_raw: Option<Vec<u16>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    extension: Option<TextExtensionDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TextExtensionDoc {
    italic: Float32,
    #[serde(default, skip_serializing_if = "is_false")]
    has_id: bool,
    #[serde(with = "hex_bytes")]
    settings: Vec<u8>,
    #[serde(default, with = "hex_bytes", skip_serializing_if = "Vec::is_empty")]
    suffix: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct WindowDoc {
    inflation: [Float32; 4],
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    window_flags: u8,
    #[serde(default, skip_serializing_if = "is_zero_bytes")]
    reserved: [u8; 2],
    content: WindowContentDoc,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    frames: Vec<WindowFrameDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct WindowContentDoc {
    vertex_colors: [[u8; 4]; 4],
    material: NameRef,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    reserved: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tex_coords: Vec<TexCoordsDoc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct WindowFrameDoc {
    material: NameRef,
    flip: u8,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    reserved: u8,
}

fn encode_text_units(units: &[u16]) -> (Option<String>, Option<Vec<u16>>) {
    if units.is_empty() {
        return (Some(String::new()), None);
    }
    if let Some(body) = units.strip_suffix(&[0])
        && !body.is_empty()
        && !body.contains(&0)
        && let Ok(s) = String::from_utf16(body)
    {
        return (Some(s), None);
    }
    (None, Some(units.to_vec()))
}

fn decode_text_units(text: Option<&str>, raw: Option<&[u16]>) -> Result<Vec<u16>, Error> {
    match (text, raw) {
        (Some(s), None) => {
            if s.is_empty() {
                Ok(Vec::new())
            } else {
                let mut units: Vec<u16> = s.encode_utf16().collect();
                units.push(0);
                Ok(units)
            }
        }
        (None, Some(units)) => Ok(units.to_vec()),
        _ => Err(Error::InvalidToml(
            "text box must set exactly one of 'text' or 'text_raw'".into(),
        )),
    }
}

impl PaneDoc {
    fn from_pane(p: &Pane, maps: &NameMaps, depth: usize) -> Result<Self, Error> {
        let cafe = match &p.kind {
            PaneKind::Cafe(c) => Some(c),
            _ => None,
        };
        let kind = match p.kind.content() {
            PaneKind::Null { extra } => PaneKindDoc::Null {
                extra: extra.clone(),
            },
            PaneKind::Bounding { extra } => PaneKindDoc::Bounding {
                extra: extra.clone(),
            },
            PaneKind::Part { body } => match PartDoc::from_body(body, maps, depth) {
                Some(part) => PaneKindDoc::Part {
                    body: Vec::new(),
                    part: Some(part),
                },
                None => PaneKindDoc::Part {
                    body: body.clone(),
                    part: None,
                },
            },
            PaneKind::Picture(pic) => PaneKindDoc::Picture(PictureDoc {
                vertex_colors: pic.vertex_colors.map(rgba_to_arr),
                material: maps.material_ref(pic.material),
                reserved: pic.reserved,
                tex_coords: pic.tex_coords.iter().copied().map(Into::into).collect(),
                extra: pic.extra.clone(),
            }),
            PaneKind::Text(t) => {
                let (text, text_raw) = encode_text_units(&t.text);
                PaneKindDoc::Text(TextBoxDoc {
                    buffer_size: t.buffer_size,
                    material: maps.material_ref(t.material),
                    font: maps.font_ref(t.font),
                    position: t.position,
                    alignment: t.alignment,
                    text_flags: t.flags,
                    reserved: t.reserved,
                    top_color: rgba_to_arr(t.top_color),
                    bottom_color: rgba_to_arr(t.bottom_color),
                    font_size: vec2_to_arr(t.font_size),
                    char_space: Float32(t.char_space),
                    line_space: Float32(t.line_space),
                    text,
                    text_raw,
                    extension: cafe
                        .and_then(|c| c.text.as_ref())
                        .map(|c| TextExtensionDoc {
                            italic: Float32(c.italic),
                            has_id: c.has_id,
                            settings: c.settings.clone(),
                            suffix: c.suffix.clone(),
                        }),
                })
            }
            PaneKind::Window(w) => PaneKindDoc::Window(WindowDoc {
                inflation: w.inflation.map(Float32),
                window_flags: w.flags,
                reserved: w.reserved,
                content: WindowContentDoc {
                    vertex_colors: w.content.vertex_colors.map(rgba_to_arr),
                    material: maps.material_ref(w.content.material),
                    reserved: w.content.reserved,
                    tex_coords: w
                        .content
                        .tex_coords
                        .iter()
                        .copied()
                        .map(Into::into)
                        .collect(),
                },
                frames: w
                    .frames
                    .iter()
                    .map(|f| WindowFrameDoc {
                        material: maps.material_ref(f.material),
                        flip: f.flip,
                        reserved: f.reserved,
                    })
                    .collect(),
            }),
            _ => return Err(Error::Unsupported("pane kind".into())),
        };
        Ok(PaneDoc {
            name: NameDoc::from_fixed(&p.name),
            parent: None,
            parent_index: None,
            flags: p.flags,
            origin: p.origin,
            alpha: p.alpha,
            mag_flags: p.mag_flags,
            translate: vec3_to_arr(p.translate),
            rotate: vec3_to_arr(p.rotate),
            scale: vec2_to_arr(p.scale),
            size: vec2_to_arr(p.size),
            user_bytes: cafe.map_or([0; 8], |c| c.user),
            kind,
            user_data: None,
        })
    }

    fn to_pane(&self, maps: &IndexMaps) -> Result<Pane, Error> {
        let kind = match &self.kind {
            PaneKindDoc::Null { extra } => PaneKind::Null {
                extra: extra.clone(),
            },
            PaneKindDoc::Bounding { extra } => PaneKind::Bounding {
                extra: extra.clone(),
            },
            PaneKindDoc::Part { body, part } => PaneKind::Part {
                body: match part {
                    Some(_) if !body.is_empty() => {
                        return Err(Error::InvalidToml(
                            "part pane must not set both `body` and `part`".into(),
                        ));
                    }
                    Some(part) => part.to_body(maps)?,
                    None => body.clone(),
                },
            },
            PaneKindDoc::Picture(pic) => PaneKind::Picture(Picture {
                vertex_colors: pic.vertex_colors.map(arr_to_rgba),
                material: IndexMaps::resolve(&maps.materials, &pic.material, "material")?,
                reserved: pic.reserved,
                tex_coords: pic.tex_coords.iter().copied().map(Into::into).collect(),
                extra: pic.extra.clone(),
            }),
            PaneKindDoc::Text(t) => PaneKind::Text(TextBox {
                buffer_size: t.buffer_size,
                material: IndexMaps::resolve(&maps.materials, &t.material, "material")?,
                font: IndexMaps::resolve(&maps.fonts, &t.font, "font")?,
                position: t.position,
                alignment: t.alignment,
                flags: t.text_flags,
                reserved: t.reserved,
                top_color: arr_to_rgba(t.top_color),
                bottom_color: arr_to_rgba(t.bottom_color),
                font_size: arr_to_vec2(t.font_size),
                char_space: t.char_space.0,
                line_space: t.line_space.0,
                text: decode_text_units(t.text.as_deref(), t.text_raw.as_deref())?,
            }),
            PaneKindDoc::Window(w) => PaneKind::Window(Window {
                inflation: w.inflation.map(|v| v.0),
                flags: w.window_flags,
                reserved: w.reserved,
                content: WindowContent {
                    vertex_colors: w.content.vertex_colors.map(arr_to_rgba),
                    material: IndexMaps::resolve(&maps.materials, &w.content.material, "material")?,
                    reserved: w.content.reserved,
                    tex_coords: w
                        .content
                        .tex_coords
                        .iter()
                        .copied()
                        .map(Into::into)
                        .collect(),
                },
                frames: w
                    .frames
                    .iter()
                    .map(|f| {
                        Ok(WindowFrame {
                            material: IndexMaps::resolve(&maps.materials, &f.material, "material")?,
                            flip: f.flip,
                            reserved: f.reserved,
                        })
                    })
                    .collect::<Result<_, Error>>()?,
            }),
        };
        let kind = if maps.cafe.is_some() {
            let text = match &self.kind {
                PaneKindDoc::Text(t) => t.extension.as_ref().map(|e| CafeText {
                    italic: e.italic.0,
                    has_id: e.has_id,
                    settings: e.settings.clone(),
                    suffix: e.suffix.clone(),
                }),
                _ => None,
            };
            PaneKind::Cafe(Box::new(CafePane {
                user: self.user_bytes,
                kind,
                text,
            }))
        } else {
            kind
        };
        Ok(Pane {
            flags: self.flags,
            origin: self.origin,
            alpha: self.alpha,
            mag_flags: self.mag_flags,
            name: self.name.to_fixed()?,
            translate: arr_to_vec3(self.translate),
            rotate: arr_to_vec3(self.rotate),
            scale: arr_to_vec2(self.scale),
            size: arr_to_vec2(self.size),
            kind,
        })
    }
}

fn flatten_panes(
    node: &PaneNode,
    parent_idx: Option<usize>,
    maps: &NameMaps,
    out: &mut Vec<PaneDoc>,
) -> Result<(), Error> {
    let (parent, parent_index) = match parent_idx {
        None => (None, None),
        Some(idx) => {
            let parent_name = out[idx].name.clone();
            let unique = out.iter().filter(|d| d.name == parent_name).count() == 1;
            if unique {
                (Some(parent_name), None)
            } else {
                (Some(parent_name), Some(idx))
            }
        }
    };
    let my_idx = out.len();
    out.push(PaneDoc {
        parent,
        parent_index,
        user_data: node.user_data.as_ref().map(UserDataDoc::from_data),
        ..PaneDoc::from_pane(&node.pane, maps, 0)?
    });
    for child in &node.children {
        flatten_panes(child, Some(my_idx), maps, out)?;
    }
    Ok(())
}

fn rebuild_panes(docs: &[PaneDoc], maps: &IndexMaps) -> Result<PaneNode, Error> {
    let mut nodes = Vec::with_capacity(docs.len());
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); docs.len()];
    let mut root = None;

    for (i, d) in docs.iter().enumerate() {
        nodes.push(PaneNode {
            pane: d.to_pane(maps)?,
            user_data: d.user_data.as_ref().map(UserDataDoc::to_data),
            children: Vec::new(),
        });

        let parent_idx = if let Some(idx) = d.parent_index {
            if idx >= docs.len() || idx == i {
                return Err(Error::InvalidToml(format!("invalid parent_index {idx}")));
            }
            Some(idx)
        } else if let Some(ref parent_name) = d.parent {
            let found = docs[..i]
                .iter()
                .rposition(|cand| &cand.name == parent_name)
                .or_else(|| docs.iter().position(|cand| &cand.name == parent_name));
            Some(found.ok_or_else(|| {
                Error::InvalidToml(format!("unknown parent pane '{parent_name:?}'"))
            })?)
        } else {
            None
        };

        match parent_idx {
            None => {
                if root.is_some() {
                    return Err(Error::InvalidToml("more than one root pane".into()));
                }
                root = Some(i);
            }
            Some(p) => children[p].push(i),
        }
    }

    let root_idx = root.ok_or_else(|| Error::InvalidToml("layout has no root pane".into()))?;
    let mut slots: Vec<Option<PaneNode>> = nodes.into_iter().map(Some).collect();
    build_pane_tree(root_idx, &children, &mut slots)
}

fn build_pane_tree(
    idx: usize,
    children: &[Vec<usize>],
    slots: &mut [Option<PaneNode>],
) -> Result<PaneNode, Error> {
    let mut node = slots[idx]
        .take()
        .ok_or_else(|| Error::InvalidToml("cycle in pane parents".into()))?;
    for &child_idx in &children[idx] {
        node.children
            .push(build_pane_tree(child_idx, children, slots)?);
    }
    Ok(node)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct GroupDoc {
    name: NameDoc,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<NameDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    panes: Vec<NameDoc>,
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    reserved: u16,
}

/// The parts of a group tree that differ between consoles.
trait GroupTree: Sized {
    fn to_doc(&self) -> GroupDoc;
    fn from_doc(doc: &GroupDoc) -> Result<Self, Error>;
    fn children(&self) -> &[Self];
    fn add_child(&mut self, child: Self);
}

fn group_doc<const N: usize, const M: usize>(
    name: &FixedName<N>,
    panes: &[FixedName<M>],
    reserved: u16,
) -> GroupDoc {
    GroupDoc {
        name: NameDoc::from_fixed(name),
        parent: None,
        parent_index: None,
        panes: panes.iter().map(NameDoc::from_fixed).collect(),
        reserved,
    }
}

impl GroupTree for GroupNode {
    fn to_doc(&self) -> GroupDoc {
        group_doc(&self.group.name, &self.group.panes, self.group.reserved)
    }

    fn from_doc(doc: &GroupDoc) -> Result<Self, Error> {
        Ok(GroupNode {
            group: Group {
                name: doc.name.to_fixed()?,
                panes: doc
                    .panes
                    .iter()
                    .map(NameDoc::to_fixed)
                    .collect::<Result<_, _>>()?,
                reserved: doc.reserved,
            },
            children: Vec::new(),
        })
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn add_child(&mut self, child: Self) {
        self.children.push(child);
    }
}

impl GroupTree for CafeGroupNode {
    fn to_doc(&self) -> GroupDoc {
        group_doc(&self.name, &self.panes, self.reserved)
    }

    fn from_doc(doc: &GroupDoc) -> Result<Self, Error> {
        Ok(CafeGroupNode {
            name: doc.name.to_fixed()?,
            panes: doc
                .panes
                .iter()
                .map(NameDoc::to_fixed)
                .collect::<Result<_, _>>()?,
            reserved: doc.reserved,
            children: Vec::new(),
        })
    }

    fn children(&self) -> &[Self] {
        &self.children
    }

    fn add_child(&mut self, child: Self) {
        self.children.push(child);
    }
}

fn flatten_groups<T: GroupTree>(node: &T, parent_idx: Option<usize>, out: &mut Vec<GroupDoc>) {
    let (parent, parent_index) = match parent_idx {
        None => (None, None),
        Some(idx) => {
            let parent_name = out[idx].name.clone();
            let unique = out.iter().filter(|d| d.name == parent_name).count() == 1;
            if unique {
                (Some(parent_name), None)
            } else {
                (Some(parent_name), Some(idx))
            }
        }
    };
    let my_idx = out.len();
    out.push(GroupDoc {
        parent,
        parent_index,
        ..node.to_doc()
    });
    for child in node.children() {
        flatten_groups(child, Some(my_idx), out);
    }
}

fn rebuild_groups<T: GroupTree>(docs: &[GroupDoc]) -> Result<T, Error> {
    let mut nodes = Vec::with_capacity(docs.len());
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); docs.len()];
    let mut root = None;

    for (i, d) in docs.iter().enumerate() {
        nodes.push(T::from_doc(d)?);

        let parent_idx = if let Some(idx) = d.parent_index {
            if idx >= docs.len() || idx == i {
                return Err(Error::InvalidToml(format!(
                    "invalid group parent_index {idx}"
                )));
            }
            Some(idx)
        } else if let Some(ref parent_name) = d.parent {
            let found = docs[..i]
                .iter()
                .rposition(|cand| &cand.name == parent_name)
                .or_else(|| docs.iter().position(|cand| &cand.name == parent_name));
            Some(found.ok_or_else(|| {
                Error::InvalidToml(format!("unknown parent group '{parent_name:?}'"))
            })?)
        } else {
            None
        };

        match parent_idx {
            None => {
                if root.is_some() {
                    return Err(Error::InvalidToml("more than one root group".into()));
                }
                root = Some(i);
            }
            Some(p) => children[p].push(i),
        }
    }

    let root_idx = root.ok_or_else(|| Error::InvalidToml("layout has no root group".into()))?;
    let mut slots: Vec<Option<T>> = nodes.into_iter().map(Some).collect();
    build_group_tree(root_idx, &children, &mut slots)
}

fn build_group_tree<T: GroupTree>(
    idx: usize,
    children: &[Vec<usize>],
    slots: &mut [Option<T>],
) -> Result<T, Error> {
    let mut node = slots[idx]
        .take()
        .ok_or_else(|| Error::InvalidToml("cycle in group parents".into()))?;
    for &child_idx in &children[idx] {
        node.add_child(build_group_tree(child_idx, children, slots)?);
    }
    Ok(node)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct UserDataDoc {
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    reserved: u16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    entries: Vec<UserDataEntryDoc>,
}

impl UserDataDoc {
    fn from_data(v: &UserData) -> Self {
        UserDataDoc {
            reserved: v.reserved,
            entries: v
                .entries
                .iter()
                .map(|e| UserDataEntryDoc {
                    name: e.name.clone(),
                    value: match &e.value {
                        UserDataValue::String(s) => UserDataValueDoc::String(s.clone()),
                        UserDataValue::Ints(xs) => UserDataValueDoc::Ints(xs.clone()),
                        UserDataValue::Floats(xs) => {
                            UserDataValueDoc::Floats(xs.iter().copied().map(Float32).collect())
                        }
                    },
                    reserved: e.reserved,
                })
                .collect(),
        }
    }

    fn to_data(&self) -> UserData {
        UserData {
            reserved: self.reserved,
            entries: self
                .entries
                .iter()
                .map(|e| UserDataEntry {
                    name: e.name.clone(),
                    value: match &e.value {
                        UserDataValueDoc::String(s) => UserDataValue::String(s.clone()),
                        UserDataValueDoc::Ints(xs) => UserDataValue::Ints(xs.clone()),
                        UserDataValueDoc::Floats(xs) => {
                            UserDataValue::Floats(xs.iter().map(|v| v.0).collect())
                        }
                    },
                    reserved: e.reserved,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct UserDataEntryDoc {
    name: String,
    #[serde(flatten)]
    value: UserDataValueDoc,
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    reserved: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
enum UserDataValueDoc {
    String(String),
    Ints(Vec<i32>),
    Floats(Vec<Float32>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_testkit::fixtures;

    #[test]
    fn synthetic_layout_round_trip() {
        let layout = fixtures::layout();
        let bytes = layout.write().unwrap();
        let text = bclyt_to_toml(&bytes).unwrap();
        assert!(text.contains("parent = \"RootPane\""));
        assert!(text.contains("material = \""));
        let back = toml_to_bclyt(&text).unwrap();
        assert_eq!(back, bytes);
    }

    #[test]
    fn cafe_layout_round_trip() {
        for version in [0x0202_0000, 0x0502_0000] {
            let mut layout = fixtures::cafe_layout(version);
            let list = layout.cafe_materials_mut().unwrap();
            let name = FixedName::new("P_LongMaterialName_0000_A").unwrap();
            list.extra[1].name = name;
            list.shared.materials[1].name = cut_name(&name);
            list.shared.materials[1].high_flags |= 0x2c000;
            let record = &mut list.extra[1];
            record.stages = vec![[1, 2, 0, 3]];
            record.indirect = Some([45.0, 1.0, 0.5]);
            record.projections = vec![([1.0, 2.0, 3.0, 4.0], 5)];
            record.shadow = Some([lytkit_format::Rgba::WHITE; 2]);
            let bytes = layout.write().unwrap();
            let layout = Layout::read(&bytes).unwrap();
            let text = bclyt_to_toml(&bytes).unwrap();
            assert!(text.contains("material = \"P_LongMaterialName_0000_A\""));
            assert!(!text.contains("tev_constants"));
            assert_eq!(layout_from_toml(&text).unwrap(), layout);
            assert_eq!(toml_to_bclyt(&text).unwrap(), bytes);
        }
    }

    #[test]
    fn cafe_part_fields_round_trip() {
        let mut layout = fixtures::cafe_layout(0x0202_0000);
        let mut pane = layout.pane("P_Picture").unwrap().pane.clone();
        pane.set_name("P_Child").unwrap();
        let part = OwnedPart {
            layout: "Button".into(),
            scale: lytkit_format::Vec2::new(1.0, 1.0),
            overrides: vec![OwnedOverride {
                name: FixedName::new("P_Child").unwrap(),
                flags: [1, 3 | 8 | 128, 0, 0],
                pane: Some(pane),
                user_data: None,
                properties: Some(PartProperties {
                    user: [0; 8],
                    translate: lytkit_format::Vec3::new(1.0, 2.0, 3.0),
                    rotate: lytkit_format::Vec3::new(0.0, 0.0, 0.0),
                    scale: lytkit_format::Vec2::new(1.0, 1.0),
                    size: lytkit_format::Vec2::new(4.0, 4.0),
                    alpha: Some(7),
                }),
            }],
        };
        let node = layout.pane_mut("N_Part").unwrap();
        *node.pane.kind.content_mut() = PaneKind::Part {
            body: part.write(0x0202_0000).unwrap(),
        };
        let bytes = layout.write().unwrap();
        let text = bclyt_to_toml(&bytes).unwrap();
        assert!(!text.contains("body = "), "{text}");
        assert!(text.contains("layout = \"Button\""));
        assert!(text.contains("name = \"C_Button\""));
        assert!(text.contains("animation = \"Push\""));
        assert_eq!(toml_to_bclyt(&text).unwrap(), bytes);

        let edited = text.replace("layout = \"Button\"", "layout = \"LongerButton\"");
        let back = Layout::read(&toml_to_bclyt(&edited).unwrap()).unwrap();
        let part = back
            .pane("N_Part")
            .unwrap()
            .pane
            .cafe_part()
            .unwrap()
            .unwrap();
        assert_eq!(part.layout, "LongerButton");
        assert_eq!(part.overrides[0].name, "P_Child");
        assert!(part.overrides[0].pane.is_some());

        let missing = text.replace("alpha = 7\n", "");
        assert!(toml_to_bclyt(&missing).is_err());
    }

    #[test]
    fn special_floats_and_names_round_trip() {
        let mut layout = fixtures::layout();
        let root = layout.root_pane_mut().unwrap();
        root.pane.translate.x = -0.0;
        root.pane.translate.y = f32::from_bits(0x7fc0_1234);
        root.pane.name.0[10] = b'!';
        let bytes = layout.write().unwrap();
        let text = layout_to_toml(&layout).unwrap();
        let back = layout_from_toml(&text).unwrap();
        assert_eq!(back.write().unwrap(), bytes);
    }
}
