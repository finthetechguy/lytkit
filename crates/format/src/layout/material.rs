//! The `mat1` section: materials that say how panes are coloured and textured.
//!
//! The body is a count, a reserved field and one offset per material from the start of the section
//! (including its 8-byte header). Each material is a fixed part and then optional parts, present as the
//! flags word says:
//!
//! | Flags bits | Part | Size |
//! |---|---|---|
//! | 0–1 | texture maps | 4 each |
//! | 2–3 | texture transforms | 20 each |
//! | 4–5 | texture coordinate generators | 4 each |
//! | 6–8 | TEV stages | 12 each |
//! | 9 | alpha compare | 8 |
//! | 10 | blend mode | 4 |
//! | 12 | separate alpha blend mode | 4 |
//!
//! Bit 11 marks a material that only uses its texture.

use alloc::vec::Vec;

use crate::error::{Context, Error, Result};
use crate::reader::Reader;
use crate::section::SECTION_HEADER_SIZE;
use crate::text::FixedName;
use crate::types::{Rgba, Vec2};
use crate::writer::Writer;

/// The `mat1` section.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Materials {
    /// The materials in order. Panes refer to them by index.
    pub materials: Vec<Material>,
    /// Field after the count, normally zero.
    pub reserved: u16,
}

/// How a texture axis behaves outside the 0 to 1 range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wrap {
    /// The edge texel repeats.
    Clamp,
    /// The texture tiles.
    Repeat,
    /// The texture tiles, every other copy flipped.
    Mirror,
    /// A value with no known meaning.
    Other(u8),
}

impl Wrap {
    fn from_bits(v: u8) -> Self {
        match v {
            0 => Wrap::Clamp,
            1 => Wrap::Repeat,
            2 => Wrap::Mirror,
            v => Wrap::Other(v),
        }
    }

    fn bits(self) -> u8 {
        match self {
            Wrap::Clamp => 0,
            Wrap::Repeat => 1,
            Wrap::Mirror => 2,
            Wrap::Other(v) => v & 3,
        }
    }
}

/// How a texture is sampled between texels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Filter {
    /// The nearest texel.
    Near,
    /// A blend of the four nearest texels.
    Linear,
    /// A value with no known meaning.
    Other(u8),
}

impl Filter {
    fn from_bits(v: u8) -> Self {
        match v {
            0 => Filter::Near,
            1 => Filter::Linear,
            v => Filter::Other(v),
        }
    }

    fn bits(self) -> u8 {
        match self {
            Filter::Near => 0,
            Filter::Linear => 1,
            Filter::Other(v) => v & 3,
        }
    }
}

/// One texture a material samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TexMap {
    /// Index into the layout's texture list.
    pub texture: u16,
    /// Wrap mode along S.
    pub wrap_s: Wrap,
    /// Wrap mode along T.
    pub wrap_t: Wrap,
    /// Filter when the texture is shrunk.
    pub min_filter: Filter,
    /// Filter when the texture is enlarged.
    pub mag_filter: Filter,
    /// The high 4 bits of the two flag bytes, normally zero.
    pub high_bits: [u8; 2],
}

impl TexMap {
    const SIZE: usize = 4;

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let texture = r.u16()?;
        let [s, t] = r.array::<2>()?;
        Ok(TexMap {
            texture,
            wrap_s: Wrap::from_bits(s & 3),
            min_filter: Filter::from_bits(s >> 2 & 3),
            wrap_t: Wrap::from_bits(t & 3),
            mag_filter: Filter::from_bits(t >> 2 & 3),
            high_bits: [s >> 4, t >> 4],
        })
    }

    fn write(&self, w: &mut Writer) {
        w.u16(self.texture);
        w.u8(self.high_bits[0] << 4 | self.min_filter.bits() << 2 | self.wrap_s.bits());
        w.u8(self.high_bits[1] << 4 | self.mag_filter.bits() << 2 | self.wrap_t.bits());
    }
}

/// A texture coordinate transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TexSrt {
    /// Translation along S and T.
    pub translate: Vec2,
    /// Rotation in degrees.
    pub rotate: f32,
    /// Scale along S and T.
    pub scale: Vec2,
}

impl TexSrt {
    const SIZE: usize = 20;

    /// The transform that changes nothing.
    pub const IDENTITY: TexSrt = TexSrt {
        translate: Vec2::new(0.0, 0.0),
        rotate: 0.0,
        scale: Vec2::new(1.0, 1.0),
    };

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(TexSrt {
            translate: Vec2::read(r)?,
            rotate: r.f32()?,
            scale: Vec2::read(r)?,
        })
    }

    fn write(&self, w: &mut Writer) {
        self.translate.write(w);
        w.f32(self.rotate);
        self.scale.write(w);
    }
}

/// A texture coordinate generator: where a texture map gets its coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TexCoordGen {
    /// Kind of generator matrix, normally 0.
    pub kind: u8,
    /// Source: 0–2 take the pane's texture coordinate set of that index.
    pub source: u8,
    /// Bytes after the source, normally zero.
    pub reserved: [u8; 2],
}

impl TexCoordGen {
    const SIZE: usize = 4;

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(TexCoordGen {
            kind: r.u8()?,
            source: r.u8()?,
            reserved: r.array()?,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.u8(self.kind);
        w.u8(self.source);
        w.bytes(&self.reserved);
    }
}

/// One half of a TEV stage: how the colour or the alpha is combined.
///
/// Sources are 0–3 for texture maps, 4 the constant colour, 5 the vertex colour, 6 the previous stage and
/// 7 the combiner buffer. Modes are 0 replace, 1 modulate, 2 add, 3 add signed, 4 interpolate, 5 subtract,
/// 6 add then multiply, 7 multiply then add.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TevCombiner {
    /// The three inputs.
    pub sources: [u8; 3],
    /// How each input is read (for example inverted, or one channel).
    pub operands: [u8; 3],
    /// How the inputs are combined.
    pub mode: u8,
    /// Output scale: 0 for 1×, 1 for 2×, 2 for 4×.
    pub scale: u8,
    /// True if the result is also saved to the combiner buffer.
    pub save_to_buffer: bool,
    /// The top bit of the word, normally clear.
    pub high_bit: bool,
}

impl TevCombiner {
    /// Splits a combiner word.
    pub fn from_bits(w: u32) -> Self {
        let nibble = |shift: u32| (w >> shift & 0xf) as u8;
        TevCombiner {
            sources: [nibble(0), nibble(4), nibble(8)],
            operands: [nibble(12), nibble(16), nibble(20)],
            mode: nibble(24),
            scale: (w >> 28 & 3) as u8,
            save_to_buffer: w >> 30 & 1 != 0,
            high_bit: w >> 31 != 0,
        }
    }

    /// Joins the fields into a combiner word.
    pub fn bits(&self) -> u32 {
        let n = |v: u8, shift: u32| u32::from(v & 0xf) << shift;
        n(self.sources[0], 0)
            | n(self.sources[1], 4)
            | n(self.sources[2], 8)
            | n(self.operands[0], 12)
            | n(self.operands[1], 16)
            | n(self.operands[2], 20)
            | n(self.mode, 24)
            | u32::from(self.scale & 3) << 28
            | u32::from(self.save_to_buffer) << 30
            | u32::from(self.high_bit) << 31
    }
}

/// One TEV stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TevStage {
    /// How the colour is combined.
    pub color: TevCombiner,
    /// How the alpha is combined.
    pub alpha: TevCombiner,
    /// Which material colour gives the constant's RGB: 0 black, 1 white, 2–6 TEV constants 0–4.
    pub konst_color: u8,
    /// Which material colour gives the constant's alpha, with the same numbering.
    pub konst_alpha: u8,
    /// Bits 8–31 of the constant word, normally zero.
    pub konst_high: u32,
}

impl TevStage {
    const SIZE: usize = 12;

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let color = TevCombiner::from_bits(r.u32()?);
        let alpha = TevCombiner::from_bits(r.u32()?);
        let k = r.u32()?;
        Ok(TevStage {
            color,
            alpha,
            konst_color: (k & 0xf) as u8,
            konst_alpha: (k >> 4 & 0xf) as u8,
            konst_high: k >> 8,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.u32(self.color.bits());
        w.u32(self.alpha.bits());
        w.u32(
            self.konst_high << 8
                | u32::from(self.konst_alpha & 0xf) << 4
                | u32::from(self.konst_color & 0xf),
        );
    }
}

/// The alpha test.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlphaCompare {
    /// Compare function: 0 never, 1 less, 2 less or equal, 3 equal, 4 not equal, 5 greater or equal,
    /// 6 greater, 7 always.
    pub function: u8,
    /// Bytes after the function, normally zero.
    pub reserved: [u8; 3],
    /// Reference value from 0 to 1.
    pub reference: f32,
}

impl AlphaCompare {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(AlphaCompare {
            function: r.u8()?,
            reserved: r.array()?,
            reference: r.f32()?,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.u8(self.function);
        w.bytes(&self.reserved);
        w.f32(self.reference);
    }
}

/// A blend equation.
///
/// Ops are 0 off, 1 add, 2 subtract, 3 reverse subtract, 4 min, 5 max. Factors are 0 zero, 1 one, 2 target
/// colour, 3 one minus target colour, 4 source alpha, 5 one minus source alpha, 6 target alpha, 7 one minus
/// target alpha, 8 source colour, 9 one minus source colour.
///
/// Factors 2 and 3 are the source colour instead in `dst` of 3DS layouts, and in both factors of Wii U
/// layouts of version 2. These files have no factors 8 and 9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlendMode {
    /// The operation.
    pub op: u8,
    /// Factor for the source.
    pub src: u8,
    /// Factor for the target.
    pub dst: u8,
    /// Logic operation.
    pub logic_op: u8,
}

impl BlendMode {
    /// The usual alpha blend: add, source alpha, one minus source alpha.
    pub const DEFAULT: BlendMode = BlendMode {
        op: 1,
        src: 4,
        dst: 5,
        logic_op: 0,
    };

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let [op, src, dst, logic_op] = r.array()?;
        Ok(BlendMode {
            op,
            src,
            dst,
            logic_op,
        })
    }

    fn write(&self, w: &mut Writer) {
        w.bytes(&[self.op, self.src, self.dst, self.logic_op]);
    }
}

/// Extra Wii U material records.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CafeMaterial {
    /// Full name, used unless the name of the shared material was changed.
    pub name: FixedName<28>,
    /// Extra word per coordinate generator.
    pub generator_data: Vec<u32>,
    /// Colour mode, alpha mode and two reserved bytes per stage.
    pub stages: Vec<[u8; 4]>,
    /// Rotation and scale for indirect sampling.
    pub indirect: Option<[f32; 3]>,
    /// Projection position, scale and flags.
    pub projections: Vec<([f32; 4], u32)>,
    /// Font shadow endpoints.
    pub shadow: Option<[Rgba; 2]>,
}

/// The Wii U `mat1` section.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CafeMaterials {
    /// The shared fields, with names cut to 20 bytes.
    pub shared: Materials,
    /// The Wii U records, one per shared material in the same order.
    pub extra: Vec<CafeMaterial>,
}

/// One material.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// Name of the material.
    pub name: FixedName<0x14>,
    /// Colour where the texture is 0.
    pub black: Rgba,
    /// Colour where the texture is 1.
    pub white: Rgba,
    /// The five TEV constant colours.
    pub tev_constants: [Rgba; 5],
    /// Texture maps, at most 3.
    pub tex_maps: Vec<TexMap>,
    /// Texture transforms, at most 3.
    pub tex_srts: Vec<TexSrt>,
    /// Texture coordinate generators, at most 3.
    pub tex_coord_gens: Vec<TexCoordGen>,
    /// TEV stages, at most 7.
    pub tev_stages: Vec<TevStage>,
    /// The alpha test, if the material has one.
    pub alpha_compare: Option<AlphaCompare>,
    /// The blend mode, if the material has one.
    pub blend: Option<BlendMode>,
    /// A separate blend mode for alpha, if the material has one.
    pub blend_alpha: Option<BlendMode>,
    /// True if the material only uses its texture.
    pub texture_only: bool,
    /// Flag bits 13–31, normally zero.
    pub high_flags: u32,
}

fn limit(len: usize, max: usize, what: &'static str) -> Result<u32> {
    if len > max {
        Err(Error::invalid(what, 0))
    } else {
        Ok(len as u32)
    }
}

const FIXED_SIZE: usize = 0x34;
const CAFE_FIXED_SIZE: usize = 0x28;
const KNOWN_FLAGS: u32 = 0x1fff;

impl Material {
    /// Sets the material name.
    pub fn set_name(&mut self, name: &str) -> Result<()> {
        self.name =
            FixedName::new(name).ok_or_else(|| Error::invalid("invalid material name", 0))?;
        Ok(())
    }

    /// Sets the black colour.
    pub fn set_black(&mut self, color: Rgba) {
        self.black = color;
    }

    /// Sets the white colour.
    pub fn set_white(&mut self, color: Rgba) {
        self.white = color;
    }

    /// Sets one of the five TEV constant colours.
    pub fn set_tev_constant(&mut self, index: usize, color: Rgba) -> Result<()> {
        let slot = self
            .tev_constants
            .get_mut(index)
            .ok_or_else(|| Error::invalid("TEV constant index out of range", 0))?;
        *slot = color;
        Ok(())
    }

    /// Replaces a texture map at `index`.
    pub fn set_tex_map(&mut self, index: usize, map: TexMap) -> Result<()> {
        let slot = self
            .tex_maps
            .get_mut(index)
            .ok_or_else(|| Error::invalid("texture map index out of range", 0))?;
        *slot = map;
        Ok(())
    }

    /// Replaces a texture transform at `index`.
    pub fn set_tex_srt(&mut self, index: usize, srt: TexSrt) -> Result<()> {
        let slot = self
            .tex_srts
            .get_mut(index)
            .ok_or_else(|| Error::invalid("texture transform index out of range", 0))?;
        *slot = srt;
        Ok(())
    }

    /// Reads one material.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Self::read_parts(r, None)
    }

    // Fills `cafe` and leaves out the TEV fields when the material is a Wii U one.
    fn read_parts(r: &mut Reader<'_>, mut cafe: Option<&mut CafeMaterial>) -> Result<Self> {
        let name = if let Some(c) = &mut cafe {
            c.name = FixedName::read(r)?;
            c.name.resize()
        } else {
            FixedName::read(r)?
        };
        let black = Rgba::read(r)?;
        let white = Rgba::read(r)?;
        let mut tev_constants = [Rgba::default(); 5];
        if cafe.is_none() {
            for c in &mut tev_constants {
                *c = Rgba::read(r)?;
            }
        }
        let flags = r.u32()?;
        let count = |shift: u32, mask: u32| (flags >> shift & mask) as usize;
        let bit = |shift: u32| flags >> shift & 1 != 0;
        let tex_maps = read_list(r, count(0, 3), TexMap::SIZE, TexMap::read).context("tex_map")?;
        let tex_srts = read_list(r, count(2, 3), TexSrt::SIZE, TexSrt::read).context("tex_srt")?;
        let (tex_coord_gens, tev_stages) = if let Some(c) = &mut cafe {
            let mut gens = Vec::new();
            for _ in 0..count(4, 3) {
                gens.push(TexCoordGen::read(r).context("tex_coord_gen")?);
                c.generator_data.push(r.u32()?);
            }
            for _ in 0..count(6, 7) {
                c.stages.push(r.array()?);
            }
            (gens, Vec::new())
        } else {
            (
                read_list(r, count(4, 3), TexCoordGen::SIZE, TexCoordGen::read)
                    .context("tex_coord_gen")?,
                read_list(r, count(6, 7), TevStage::SIZE, TevStage::read).context("tev")?,
            )
        };
        let alpha_compare = bit(9)
            .then(|| AlphaCompare::read(r))
            .transpose()
            .context("alpha_compare")?;
        let blend = bit(10)
            .then(|| BlendMode::read(r))
            .transpose()
            .context("blend")?;
        let blend_alpha = bit(12)
            .then(|| BlendMode::read(r))
            .transpose()
            .context("blend_alpha")?;
        if let Some(c) = cafe {
            if bit(14) {
                c.indirect = Some([r.f32()?, r.f32()?, r.f32()?]);
            }
            for _ in 0..count(15, 3) {
                c.projections
                    .push(([r.f32()?, r.f32()?, r.f32()?, r.f32()?], r.u32()?));
            }
            if bit(17) {
                c.shadow = Some([Rgba::read(r)?, Rgba::read(r)?]);
            }
        }
        Ok(Material {
            name,
            black,
            white,
            tev_constants,
            tex_maps,
            tex_srts,
            tex_coord_gens,
            tev_stages,
            alpha_compare,
            blend,
            blend_alpha,
            texture_only: bit(11),
            high_flags: flags & !KNOWN_FLAGS,
        })
    }

    /// The flags word, built from the parts the material holds.
    pub fn flags(&self) -> Result<u32> {
        self.flags_with(self.tev_stages.len(), self.high_flags)
    }

    fn flags_with(&self, stages: usize, high_flags: u32) -> Result<u32> {
        Ok(limit(self.tex_maps.len(), 3, "more than 3 texture maps")?
            | limit(self.tex_srts.len(), 3, "more than 3 texture transforms")? << 2
            | limit(
                self.tex_coord_gens.len(),
                3,
                "more than 3 texture coordinate generators",
            )? << 4
            | limit(stages, 7, "more than 7 TEV stages")? << 6
            | u32::from(self.alpha_compare.is_some()) << 9
            | u32::from(self.blend.is_some()) << 10
            | u32::from(self.texture_only) << 11
            | u32::from(self.blend_alpha.is_some()) << 12
            | high_flags & !KNOWN_FLAGS)
    }

    /// Writes one material.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        let flags = self.flags().map_err(|e| e.shifted(w.pos()))?;
        self.name.write(w);
        self.black.write(w);
        self.white.write(w);
        for c in &self.tev_constants {
            c.write(w);
        }
        w.u32(flags);
        self.write_parts(w, None);
        Ok(())
    }

    fn write_cafe(&self, w: &mut Writer, name: FixedName<28>, c: &CafeMaterial) -> Result<()> {
        let high = (self.high_flags & !0x3c000)
            | u32::from(c.indirect.is_some()) << 14
            | limit(c.projections.len(), 3, "too many projections")? << 15
            | u32::from(c.shadow.is_some()) << 17;
        let flags = self
            .flags_with(c.stages.len(), high)
            .map_err(|e| e.shifted(w.pos()))?;
        name.write(w);
        self.black.write(w);
        self.white.write(w);
        w.u32(flags);
        self.write_parts(w, Some(c));
        for x in c.indirect.into_iter().flatten() {
            w.f32(x);
        }
        for (record, flags) in &c.projections {
            record.iter().for_each(|&x| w.f32(x));
            w.u32(*flags);
        }
        for color in c.shadow.into_iter().flatten() {
            color.write(w);
        }
        Ok(())
    }

    fn write_parts(&self, w: &mut Writer, cafe: Option<&CafeMaterial>) {
        self.tex_maps.iter().for_each(|v| v.write(w));
        self.tex_srts.iter().for_each(|v| v.write(w));
        for (i, g) in self.tex_coord_gens.iter().enumerate() {
            g.write(w);
            if let Some(c) = cafe {
                w.u32(c.generator_data.get(i).copied().unwrap_or_default());
            }
        }
        if let Some(c) = cafe {
            c.stages.iter().for_each(|v| w.bytes(v));
        } else {
            self.tev_stages.iter().for_each(|v| v.write(w));
        }
        if let Some(v) = &self.alpha_compare {
            v.write(w);
        }
        if let Some(v) = &self.blend {
            v.write(w);
        }
        if let Some(v) = &self.blend_alpha {
            v.write(w);
        }
    }
}

fn read_list<T>(
    r: &mut Reader<'_>,
    count: usize,
    size: usize,
    read: impl Fn(&mut Reader<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let count = r.check_count(count, size)?;
    (0..count).map(|_| read(r)).collect()
}

impl Materials {
    /// The section magic.
    pub const MAGIC: [u8; 4] = *b"mat1";

    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let (materials, reserved) = read_table(r, FIXED_SIZE, Material::read)?;
        Ok(Materials {
            materials,
            reserved,
        })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        write_table(w, self, |w, _, m| m.write(w))
    }
}

impl CafeMaterials {
    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut extra = Vec::new();
        let (materials, reserved) = read_table(r, CAFE_FIXED_SIZE, |m| {
            let mut cafe = CafeMaterial::default();
            let material = Material::read_parts(m, Some(&mut cafe))?;
            extra.push(cafe);
            Ok(material)
        })?;
        Ok(CafeMaterials {
            shared: Materials {
                materials,
                reserved,
            },
            extra,
        })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        if self.extra.len() != self.shared.materials.len() {
            return Err(Error::invalid(
                "each Wii U material needs one extra record",
                w.pos(),
            ));
        }
        write_table(w, &self.shared, |w, i, m| {
            m.write_cafe(w, self.name(i), &self.extra[i])
        })
    }

    /// The full name of a material, or an empty name past the end.
    pub fn name(&self, index: usize) -> FixedName<28> {
        let Some(short) = self.shared.materials.get(index).map(|m| m.name) else {
            return FixedName::default();
        };
        match self.extra.get(index) {
            Some(c) if c.name.resize() == short => c.name,
            _ => short.resize(),
        }
    }
}

fn read_table(
    r: &mut Reader<'_>,
    fixed_size: usize,
    mut read: impl FnMut(&mut Reader<'_>) -> Result<Material>,
) -> Result<(Vec<Material>, u16)> {
    let count = usize::from(r.u16()?);
    let reserved = r.u16()?;
    let table = r.pos();
    let count = r.check_count(count, 4)?;
    let mut materials = Vec::with_capacity(count);
    for i in 0..count {
        let offset = r.peek_u32(table + i * 4).context(("Material", i))? as usize;
        let Some(at) = offset.checked_sub(SECTION_HEADER_SIZE) else {
            return Err(r.invalid_at(
                table + i * 4,
                "material offset is inside the section header",
            ))
            .context(("Material", i));
        };
        let mut m = r.at(at).context(("Material", i))?;
        if m.remaining() < fixed_size {
            return Err(m.invalid_at(at, "material is cut short")).context(("Material", i));
        }
        materials.push(read(&mut m).context(("Material", i))?);
    }
    Ok((materials, reserved))
}

fn write_table(
    w: &mut Writer,
    list: &Materials,
    write: impl Fn(&mut Writer, usize, &Material) -> Result<()>,
) -> Result<()> {
    let count = u16::try_from(list.materials.len())
        .map_err(|_| Error::invalid("too many materials", w.pos()))?;
    let start = w.pos();
    w.u16(count);
    w.u16(list.reserved);
    let slots: Vec<_> = list.materials.iter().map(|_| w.reserve_u32()).collect();
    for (i, (slot, m)) in slots.into_iter().zip(&list.materials).enumerate() {
        w.patch_usize(slot, w.pos() - start + SECTION_HEADER_SIZE)?;
        write(w, i, m).context(("Material", i))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Endian;
    use alloc::vec;

    fn sample() -> Materials {
        let plain = Material {
            name: FixedName::new("Text_00").unwrap(),
            black: Rgba::new(0, 0, 0, 0),
            white: Rgba::WHITE,
            tev_constants: [Rgba::new(1, 2, 3, 4); 5],
            tex_maps: vec![],
            tex_srts: vec![],
            tex_coord_gens: vec![],
            tev_stages: vec![],
            alpha_compare: None,
            blend: None,
            blend_alpha: None,
            texture_only: false,
            high_flags: 0,
        };
        let full = Material {
            name: FixedName::new("P_Coin_00").unwrap(),
            tex_maps: vec![TexMap {
                texture: 2,
                wrap_s: Wrap::Mirror,
                wrap_t: Wrap::Repeat,
                min_filter: Filter::Linear,
                mag_filter: Filter::Other(3),
                high_bits: [0, 1],
            }],
            tex_srts: vec![TexSrt {
                translate: Vec2::new(2.0, 0.0),
                rotate: -45.0,
                scale: Vec2::new(2.0, 2.0),
            }],
            tex_coord_gens: vec![TexCoordGen {
                kind: 0,
                source: 1,
                reserved: [0, 0],
            }],
            tev_stages: vec![TevStage {
                color: TevCombiner::from_bits(0x1234_5678),
                alpha: TevCombiner::from_bits(0xc000_0001),
                konst_color: 6,
                konst_alpha: 1,
                konst_high: 0,
            }],
            alpha_compare: Some(AlphaCompare {
                function: 6,
                reserved: [0; 3],
                reference: 0.5,
            }),
            blend: Some(BlendMode::DEFAULT),
            blend_alpha: Some(BlendMode::DEFAULT),
            texture_only: true,
            high_flags: 0x8000_0000,
            ..plain.clone()
        };
        Materials {
            materials: vec![plain, full],
            reserved: 0,
        }
    }

    #[test]
    fn round_trip() {
        for endian in [Endian::Little, Endian::Big] {
            let mats = sample();
            let mut w = Writer::new(endian);
            mats.write(&mut w).unwrap();
            let bytes = w.into_inner();
            let back = Materials::read(&mut Reader::new(&bytes, endian)).unwrap();
            assert_eq!(back, mats);
            let mut w = Writer::new(endian);
            back.write(&mut w).unwrap();
            assert_eq!(w.into_inner(), bytes);
        }
    }

    #[test]
    fn layout_of_parts() {
        let mut w = Writer::new(Endian::Little);
        sample().write(&mut w).unwrap();
        let bytes = w.into_inner();
        // Offsets count the 8-byte section header.
        assert_eq!(&bytes[4..8], (8 + 12u32).to_le_bytes());
        assert_eq!(&bytes[8..12], (8 + 12 + 0x34u32).to_le_bytes());
        let full = &bytes[12 + 0x34..];
        let flags = u32::from_le_bytes(full[0x30..0x34].try_into().unwrap());
        assert_eq!(flags, 0x8000_1e55);
        assert_eq!(full.len(), 0x34 + 4 + 20 + 4 + 12 + 8 + 4 + 4);
        assert_eq!(full[0x36], 0b0110);
        assert_eq!(full[0x37], 0b1_1101);
    }

    #[test]
    fn combiner_bits_round_trip() {
        for w in [0, u32::MAX, 0x1234_5678, 0x8765_4321] {
            assert_eq!(TevCombiner::from_bits(w).bits(), w);
        }
    }

    #[test]
    fn bad_tables_are_errors() {
        let mut w = Writer::new(Endian::Little);
        sample().write(&mut w).unwrap();
        let bytes = w.into_inner();
        let read = |b: &[u8]| Materials::read(&mut Reader::new(b, Endian::Little));
        let mut low = bytes.clone();
        low[4..8].copy_from_slice(&4u32.to_le_bytes());
        assert!(read(&low).is_err());
        let mut high = bytes.clone();
        high[4..8].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
        assert!(read(&high).is_err());
        for len in 0..bytes.len() {
            let _ = read(&bytes[..len]);
        }
        let mut too_many = sample();
        too_many.materials[0].tex_maps = vec![too_many.materials[1].tex_maps[0]; 4];
        assert!(too_many.write(&mut Writer::new(Endian::Little)).is_err());
    }
}
