//! Material state of a layout instance, and texture matrices.

use alloc::string::{String, ToString};

use lytkit_format::Rgba;
use lytkit_format::layout::{Material as MaterialFile, TexSrt};

use crate::math::sin_cos;

/// Most texture maps a material can have.
pub const MAX_TEX_MAPS: usize = 3;

/// The state of one material in a layout instance.
///
/// The public fields start as the file has them and can be changed freely, by the host or by animations.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub(crate) name: String,
    index: usize,
    maps: usize,
    srts: usize,
    /// The colour a texture value of 0 maps to.
    pub black: Rgba,
    /// The colour a texture value of 1 maps to.
    pub white: Rgba,
    /// TEV constant colours 0 to 4.
    pub tev_constants: [Rgba; 5],
    /// Texture transform of each map.
    pub tex_srts: [TexSrt; MAX_TEX_MAPS],
    /// Index into [`crate::Layout::textures`] of each map's texture.
    pub textures: [Option<usize>; MAX_TEX_MAPS],
}

impl Material {
    /// The state a material starts with. `textures` is the length of the layout's texture list.
    pub fn new(file: &MaterialFile, index: usize, textures: usize) -> Material {
        let mut tex_srts = [TexSrt::IDENTITY; MAX_TEX_MAPS];
        for (slot, srt) in tex_srts.iter_mut().zip(&file.tex_srts) {
            *slot = *srt;
        }
        let mut maps = [None; MAX_TEX_MAPS];
        for (slot, map) in maps.iter_mut().zip(&file.tex_maps) {
            *slot = Some(usize::from(map.texture)).filter(|&t| t < textures);
        }
        Material {
            name: file.name.to_str().to_string(),
            index,
            maps: file.tex_maps.len().min(MAX_TEX_MAPS),
            srts: file.tex_srts.len().min(MAX_TEX_MAPS),
            black: file.black,
            white: file.white,
            tev_constants: file.tev_constants,
            tex_srts,
            textures: maps,
        }
    }

    /// The material's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Index of the material in [`crate::Layout::materials`].
    pub fn index(&self) -> usize {
        self.index
    }

    /// Number of texture maps the file gives the material.
    pub fn map_count(&self) -> usize {
        self.maps
    }

    /// Number of texture transforms the file gives the material.
    pub fn srt_count(&self) -> usize {
        self.srts
    }

    /// The colour a TEV constant selector picks: 0 black, 1 white, 2 to 6 TEV constants 0 to 4.
    pub fn konst_color(&self, select: u8) -> Rgba {
        match select {
            0 => self.black,
            1 => self.white,
            2..=6 => self.tev_constants[usize::from(select - 2)],
            _ => Rgba::WHITE,
        }
    }

    /// The texture matrix of map `map`, from its current transform.
    pub fn tex_matrix(&self, map: usize) -> TexMtx {
        TexMtx::from_srt(&self.tex_srts[map.min(MAX_TEX_MAPS - 1)])
    }
}

/// A 2×3 texture coordinate transform: `s' = m[0][0] s + m[0][1] t + m[0][2]`, and the same for `t'`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TexMtx {
    /// Rows.
    pub m: [[f32; 3]; 2],
}

impl TexMtx {
    /// The identity.
    pub const IDENTITY: TexMtx = TexMtx {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    };

    /// Scales and rotates about the texture centre, then translates.
    pub fn from_srt(srt: &TexSrt) -> TexMtx {
        let (s, c) = sin_cos(srt.rotate);
        let a00 = c * srt.scale.x;
        let a01 = -s * srt.scale.y;
        let a10 = s * srt.scale.x;
        let a11 = c * srt.scale.y;
        TexMtx {
            m: [
                [a00, a01, srt.translate.x + 0.5 - a00 * 0.5 - a01 * 0.5],
                [a10, a11, srt.translate.y + 0.5 - a10 * 0.5 - a11 * 0.5],
            ],
        }
    }

    /// Transforms one texture coordinate.
    pub fn apply(&self, st: lytkit_format::Vec2) -> lytkit_format::Vec2 {
        let m = &self.m;
        lytkit_format::Vec2::new(
            m[0][0] * st.x + m[0][1] * st.y + m[0][2],
            m[1][0] * st.x + m[1][1] * st.y + m[1][2],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_format::Vec2;

    fn srt(t: (f32, f32), r: f32, s: (f32, f32)) -> TexSrt {
        TexSrt {
            translate: Vec2::new(t.0, t.1),
            rotate: r,
            scale: Vec2::new(s.0, s.1),
        }
    }

    #[test]
    fn identity_srt() {
        assert_eq!(TexMtx::from_srt(&TexSrt::IDENTITY), TexMtx::IDENTITY);
    }

    #[test]
    fn pivots_on_the_centre() {
        let m = TexMtx::from_srt(&srt((0.0, 0.0), 0.0, (2.0, 2.0)));
        assert_eq!(m.apply(Vec2::new(0.5, 0.5)), Vec2::new(0.5, 0.5));
        assert_eq!(m.apply(Vec2::new(1.0, 1.0)), Vec2::new(1.5, 1.5));
        let t = TexMtx::from_srt(&srt((0.25, -1.0), 0.0, (1.0, 1.0)));
        assert_eq!(t.apply(Vec2::new(0.0, 0.0)), Vec2::new(0.25, -1.0));
        let r = TexMtx::from_srt(&srt((0.0, 0.0), 90.0, (1.0, 1.0)));
        let p = r.apply(Vec2::new(1.0, 0.5));
        assert!((p.x - 0.5).abs() < 1e-6 && (p.y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn konst_selectors() {
        let mut file = lytkit_testkit::fixtures::layout();
        let m = &mut file.materials_mut().unwrap()[0];
        m.black = Rgba::new(1, 1, 1, 1);
        m.white = Rgba::new(2, 2, 2, 2);
        m.tev_constants[4] = Rgba::new(7, 7, 7, 7);
        let mat = Material::new(m, 0, 2);
        assert_eq!(mat.konst_color(0), Rgba::new(1, 1, 1, 1));
        assert_eq!(mat.konst_color(1), Rgba::new(2, 2, 2, 2));
        assert_eq!(mat.konst_color(6), Rgba::new(7, 7, 7, 7));
        assert_eq!(mat.konst_color(9), Rgba::WHITE);
    }
}
