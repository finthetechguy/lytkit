//! The texture environment (TEV): up to six combiner stages that mix textures, colours and earlier
//! results into a fragment colour.
//!
//! Each stage combines three inputs for colour and three for alpha. Every step works on bytes, and
//! divisions by 255 round to the nearest value.

use alloc::vec;
use alloc::vec::Vec;

use lytkit_format::layout::{Material as MaterialFile, TevCombiner, TevStage};
use lytkit_runtime::Material;

/// Most stages the GPU runs.
pub const MAX_STAGES: usize = 6;

/// Input sources, as `mat1` numbers them.
pub mod source {
    /// Texture map 0.
    pub const TEX0: u8 = 0;
    /// Texture map 1.
    pub const TEX1: u8 = 1;
    /// Texture map 2.
    pub const TEX2: u8 = 2;
    /// The stage's constant colour.
    pub const CONSTANT: u8 = 4;
    /// The vertex colour.
    pub const PRIMARY: u8 = 5;
    /// The previous stage's output.
    pub const PREVIOUS: u8 = 6;
    /// The combiner buffer.
    pub const REGISTER: u8 = 7;
}

/// Combine modes, as `mat1` numbers them.
pub mod mode {
    /// `a`.
    pub const REPLACE: u8 = 0;
    /// `a · b`.
    pub const MODULATE: u8 = 1;
    /// `a + b`.
    pub const ADD: u8 = 2;
    /// `a + b − 0.5`.
    pub const ADD_SIGNED: u8 = 3;
    /// `a · c + b · (1 − c)`.
    pub const INTERPOLATE: u8 = 4;
    /// `a − b`.
    pub const SUBTRACT: u8 = 5;
    /// `(a + b) · c`.
    pub const ADD_MULTIPLY: u8 = 6;
    /// `a · b + c`.
    pub const MULTIPLY_ADD: u8 = 7;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stage {
    color: TevCombiner,
    alpha: TevCombiner,
    konst: [u8; 4],
}

/// A material's TEV stages with their constant colours, ready to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TevProgram {
    stages: Vec<Stage>,
    buffer: [u8; 4],
}

impl TevProgram {
    /// The program of a material: its own stages, or the default program when it has none.
    ///
    /// `tex0_luminance` tells the default program that texture map 0 holds luminance, which then also
    /// gives the alpha.
    pub fn new(file: &MaterialFile, state: &Material, tex0_luminance: bool) -> TevProgram {
        let stages = if file.tev_stages.is_empty() {
            default_stages(!file.tex_maps.is_empty(), file.texture_only, tex0_luminance)
        } else {
            file.tev_stages.clone()
        };
        TevProgram::from_stages(&stages, state)
    }

    /// The program of a text box's material for one glyph sheet, which is bound as texture map 0.
    ///
    /// Glyph coverage blends the material from black to white, so an alpha-only sheet reads its colour
    /// as 1 by inverting each colour operand on texture map 0.
    pub fn for_text(
        file: &MaterialFile,
        state: &Material,
        sheet_luminance: bool,
        sheet_alpha_only: bool,
    ) -> TevProgram {
        let mut stages = if file.tev_stages.is_empty() {
            default_stages(true, false, sheet_luminance)
        } else {
            file.tev_stages.clone()
        };
        if sheet_alpha_only {
            for s in &mut stages {
                *s = whiten_tex0(s);
            }
        }
        TevProgram::from_stages(&stages, state)
    }

    /// A program from explicit stages. Stages past [`MAX_STAGES`] are dropped.
    pub fn from_stages(stages: &[TevStage], state: &Material) -> TevProgram {
        let stages = stages
            .iter()
            .take(MAX_STAGES)
            .map(|s| {
                let rgb = state.konst_color(s.konst_color);
                let a = state.konst_color(s.konst_alpha);
                Stage {
                    color: s.color,
                    alpha: s.alpha,
                    konst: [rgb.r, rgb.g, rgb.b, a.a],
                }
            })
            .collect();
        let b = state.black;
        TevProgram {
            stages,
            buffer: [b.r, b.g, b.b, b.a],
        }
    }

    /// Number of stages.
    pub fn len(&self) -> usize {
        self.stages.len()
    }

    /// True if there are no stages, so the output is always transparent black.
    pub fn is_empty(&self) -> bool {
        self.stages.is_empty()
    }

    /// Runs the stages for a fragment with vertex colour `primary` and texture samples `tex`.
    pub fn run(&self, primary: [u8; 4], tex: &[[u8; 4]; 3]) -> [u8; 4] {
        // Each stage reads the buffer, then the buffer takes the value queued by the stage before. A stage
        // whose save bit is set queues the previous stage's output, so stage n + 1 reads it.
        let mut prev = [0u8; 4];
        let mut buffer = [0u8; 4];
        let mut next_buffer = self.buffer;
        for (i, st) in self.stages.iter().enumerate() {
            let input = |src: u8| -> [u8; 4] {
                match src {
                    source::TEX0 => tex[0],
                    source::TEX1 => tex[1],
                    source::TEX2 => tex[2],
                    source::CONSTANT => st.konst,
                    source::PRIMARY => primary,
                    source::PREVIOUS => prev,
                    source::REGISTER => buffer,
                    _ => [0; 4],
                }
            };
            let c = st.color;
            let a = st.alpha;
            let rgb = [0, 1, 2].map(|n| color_operand(input(c.sources[n]), c.operands[n]));
            let alpha = [0, 1, 2].map(|n| alpha_operand(input(a.sources[n]), a.operands[n]));
            let out_rgb = [0, 1, 2]
                .map(|ch| scale(combine(c.mode, rgb[0][ch], rgb[1][ch], rgb[2][ch]), c.scale));
            let out_a = scale(combine(a.mode, alpha[0], alpha[1], alpha[2]), a.scale);
            prev = [out_rgb[0], out_rgb[1], out_rgb[2], out_a];

            buffer = next_buffer;
            if i < 4 {
                if let Some(next) = self.stages.get(i + 1) {
                    if next.color.save_to_buffer {
                        next_buffer[..3].copy_from_slice(&out_rgb);
                    }
                    if next.alpha.save_to_buffer {
                        next_buffer[3] = out_a;
                    }
                }
            }
        }
        prev
    }
}

/// The stages a material without its own TEV data runs.
///
/// With a texture: fetch texture 0, blend from the white constant to the black colour in the buffer by
/// the texture, then multiply by the vertex colour. A luminance texture also gives the alpha. A
/// texture-only material multiplies the texture by the vertex colour, and a material without textures
/// draws white times the vertex colour.
pub fn default_stages(
    has_texture: bool,
    texture_only: bool,
    tex0_luminance: bool,
) -> Vec<TevStage> {
    use source::*;
    if !has_texture {
        return vec![stage(CONSTANT, PRIMARY, PRIMARY, 0, mode::MODULATE)];
    }
    if texture_only {
        return vec![stage(TEX0, PRIMARY, PRIMARY, 0, mode::MODULATE)];
    }
    let mut fetch = stage(TEX0, TEX0, TEX0, 0, mode::REPLACE);
    if tex0_luminance {
        fetch.alpha.operands[0] = 2;
    }
    vec![
        fetch,
        stage(CONSTANT, REGISTER, PREVIOUS, 0, mode::INTERPOLATE),
        stage(PREVIOUS, PRIMARY, PRIMARY, 0, mode::MODULATE),
    ]
}

fn stage(s0: u8, s1: u8, s2: u8, op0: u8, mode: u8) -> TevStage {
    let combiner = TevCombiner {
        sources: [s0, s1, s2],
        operands: [op0, 0, 0],
        mode,
        scale: 0,
        save_to_buffer: false,
        high_bit: false,
    };
    TevStage {
        color: TevCombiner {
            operands: [0; 3],
            ..combiner
        },
        alpha: combiner,
        konst_color: 1,
        konst_alpha: 1,
        konst_high: 0,
    }
}

/// Inverts each operand that reads a colour channel of texture map 0, so a sample of (0, 0, 0, A)
/// reads as (1, 1, 1, A).
pub fn whiten_tex0(stage: &TevStage) -> TevStage {
    let mut out = *stage;
    for i in 0..3 {
        // Colour operands 2 and 3 read alpha, and so do alpha operands 0 and 1; the rest come in pairs
        // whose low bit inverts.
        if out.color.sources[i] == source::TEX0 && !matches!(out.color.operands[i], 2 | 3) {
            out.color.operands[i] ^= 1;
        }
        if out.alpha.sources[i] == source::TEX0 && out.alpha.operands[i] >= 2 {
            out.alpha.operands[i] ^= 1;
        }
    }
    out
}

fn color_operand(v: [u8; 4], op: u8) -> [u8; 3] {
    let inv = |x: u8| 255 - x;
    match op {
        1 => [inv(v[0]), inv(v[1]), inv(v[2])],
        2 => [v[3]; 3],
        3 => [inv(v[3]); 3],
        4 => [v[0]; 3],
        5 => [inv(v[0]); 3],
        6 => [v[1]; 3],
        7 => [inv(v[1]); 3],
        8 => [v[2]; 3],
        9 => [inv(v[2]); 3],
        _ => [v[0], v[1], v[2]],
    }
}

fn alpha_operand(v: [u8; 4], op: u8) -> u8 {
    match op {
        1 => 255 - v[3],
        2 => v[0],
        3 => 255 - v[0],
        4 => v[1],
        5 => 255 - v[1],
        6 => v[2],
        7 => 255 - v[2],
        _ => v[3],
    }
}

/// `x / 255`, rounded to the nearest whole number.
pub(crate) fn div255(x: u32) -> u32 {
    (x + 127) / 255
}

fn combine(mode: u8, a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (u32::from(a), u32::from(b), u32::from(c));
    let v = match mode {
        mode::MODULATE => div255(a * b),
        mode::ADD => a + b,
        mode::ADD_SIGNED => (a + b).saturating_sub(128),
        mode::INTERPOLATE => div255(a * c + b * (255 - c)),
        mode::SUBTRACT => a.saturating_sub(b),
        mode::ADD_MULTIPLY => div255((a + b).min(255) * c),
        mode::MULTIPLY_ADD => div255(a * b + 255 * c),
        _ => a,
    };
    v.min(255) as u8
}

fn scale(v: u8, s: u8) -> u8 {
    match s {
        1 => v.saturating_mul(2),
        2 => v.saturating_mul(4),
        _ => v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_format::Rgba;
    use lytkit_testkit::fixtures;

    fn state(black: Rgba, white: Rgba) -> Material {
        let mut file = fixtures::layout();
        let m = &mut file.materials_mut().unwrap()[0];
        m.black = black;
        m.white = white;
        m.tev_constants = [
            Rgba::new(10, 20, 30, 40),
            Rgba::new(50, 60, 70, 80),
            Rgba::new(90, 100, 110, 120),
            Rgba::new(130, 140, 150, 160),
            Rgba::new(170, 180, 190, 200),
        ];
        Material::new(m, 0, 2)
    }

    fn plain() -> Material {
        state(Rgba::new(0, 0, 0, 0), Rgba::WHITE)
    }

    fn combiner(sources: [u8; 3], operands: [u8; 3], mode: u8) -> TevCombiner {
        TevCombiner {
            sources,
            operands,
            mode,
            scale: 0,
            save_to_buffer: false,
            high_bit: false,
        }
    }

    fn one(mode: u8, a: [u8; 4], b: [u8; 4], c: [u8; 4]) -> [u8; 4] {
        let k = combiner([0, 1, 2], [0; 3], mode);
        let s = TevStage {
            color: k,
            alpha: k,
            konst_color: 0,
            konst_alpha: 0,
            konst_high: 0,
        };
        TevProgram::from_stages(&[s], &plain()).run([0; 4], &[a, b, c])
    }

    #[test]
    fn combine_modes() {
        let a = [200, 100, 0, 255];
        let b = [100, 200, 255, 128];
        let c = [128, 0, 255, 64];
        assert_eq!(one(mode::REPLACE, a, b, c), a);
        assert_eq!(one(mode::MODULATE, a, b, c), [78, 78, 0, 128]);
        assert_eq!(one(mode::ADD, a, b, c), [255, 255, 255, 255]);
        assert_eq!(one(mode::ADD_SIGNED, a, b, c), [172, 172, 127, 255]);
        assert_eq!(one(mode::INTERPOLATE, a, b, c), [150, 200, 0, 160]);
        assert_eq!(one(mode::SUBTRACT, a, b, c), [100, 0, 0, 127]);
        assert_eq!(one(mode::ADD_MULTIPLY, a, b, c), [128, 0, 255, 64]);
        assert_eq!(one(mode::MULTIPLY_ADD, a, b, c), [206, 78, 255, 192]);
        assert_eq!(one(9, a, b, c), a);
    }

    #[test]
    fn add_signed_and_subtract_clamp_at_zero() {
        assert_eq!(one(mode::ADD_SIGNED, [10; 4], [20; 4], [0; 4]), [0; 4]);
        assert_eq!(one(mode::SUBTRACT, [10; 4], [20; 4], [0; 4]), [0; 4]);
    }

    #[test]
    fn operands() {
        let v = [10, 20, 30, 40];
        assert_eq!(color_operand(v, 0), [10, 20, 30]);
        assert_eq!(color_operand(v, 1), [245, 235, 225]);
        assert_eq!(color_operand(v, 2), [40; 3]);
        assert_eq!(color_operand(v, 3), [215; 3]);
        assert_eq!(color_operand(v, 4), [10; 3]);
        assert_eq!(color_operand(v, 7), [235; 3]);
        assert_eq!(color_operand(v, 8), [30; 3]);
        assert_eq!(color_operand(v, 15), [10, 20, 30]);
        assert_eq!(alpha_operand(v, 0), 40);
        assert_eq!(alpha_operand(v, 1), 215);
        assert_eq!(alpha_operand(v, 2), 10);
        assert_eq!(alpha_operand(v, 5), 235);
        assert_eq!(alpha_operand(v, 6), 30);
        assert_eq!(alpha_operand(v, 12), 40);
    }

    #[test]
    fn scale_saturates() {
        let mut k = combiner([5, 0, 0], [0; 3], mode::REPLACE);
        k.scale = 1;
        let mut s = TevStage {
            color: k,
            alpha: k,
            konst_color: 0,
            konst_alpha: 0,
            konst_high: 0,
        };
        s.alpha.scale = 2;
        let out = TevProgram::from_stages(&[s], &plain()).run([100, 200, 10, 70], &[[0; 4]; 3]);
        assert_eq!(out, [200, 255, 20, 255]);
    }

    #[test]
    fn constants_take_rgb_and_alpha_from_two_selectors() {
        let k = combiner([4, 0, 0], [0; 3], mode::REPLACE);
        let s = TevStage {
            color: k,
            alpha: k,
            konst_color: 3,
            konst_alpha: 6,
            konst_high: 0,
        };
        let out = TevProgram::from_stages(&[s], &plain()).run([0; 4], &[[0; 4]; 3]);
        assert_eq!(out, [50, 60, 70, 200]);
    }

    #[test]
    fn buffer_timing() {
        // Stage 1 saves stage 0's output, which stage 2 reads; stage 1 itself still reads black.
        let rep = |src| combiner([src, 0, 0], [0; 3], mode::REPLACE);
        let s0 = TevStage {
            color: rep(source::PRIMARY),
            alpha: rep(source::PRIMARY),
            konst_color: 0,
            konst_alpha: 0,
            konst_high: 0,
        };
        let mut s1 = TevStage {
            color: rep(source::REGISTER),
            alpha: rep(source::REGISTER),
            ..s0
        };
        s1.color.save_to_buffer = true;
        s1.alpha.save_to_buffer = true;
        let s2 = s1;
        let black = Rgba::new(1, 2, 3, 4);
        let m = state(black, Rgba::WHITE);
        let p = [100, 110, 120, 130];
        let tex = [[0; 4]; 3];
        assert_eq!(
            TevProgram::from_stages(&[s0, s1], &m).run(p, &tex),
            [1, 2, 3, 4]
        );
        assert_eq!(TevProgram::from_stages(&[s0, s1, s2], &m).run(p, &tex), p);
        // Stage 0 reads an empty buffer.
        let first = TevStage {
            color: rep(source::REGISTER),
            alpha: rep(source::REGISTER),
            ..s0
        };
        assert_eq!(TevProgram::from_stages(&[first], &m).run(p, &tex), [0; 4]);
    }

    #[test]
    fn default_program() {
        let m = state(Rgba::new(0, 0, 255, 0), Rgba::new(255, 0, 0, 255));
        let mut f = fixtures::layout().materials()[0].clone();
        f.tev_stages.clear();
        let primary = [255, 255, 255, 128];

        // No texture: white times the vertex colour.
        f.tex_maps.clear();
        assert_eq!(
            TevProgram::new(&f, &m, false).run(primary, &[[0; 4]; 3]),
            [255, 0, 0, 128]
        );

        // A texture blends from black to white by its value.
        f.tex_maps = fixtures::layout().materials()[1].tex_maps.clone();
        let tex = [[255, 0, 128, 255], [0; 4], [0; 4]];
        let p = TevProgram::new(&f, &m, false);
        assert_eq!(p.len(), 3);
        assert_eq!(p.run(primary, &tex), [255, 0, 127, 128]);

        // Luminance also gives the alpha.
        let lum = [[64, 64, 64, 255], [0; 4], [0; 4]];
        assert_eq!(
            TevProgram::new(&f, &m, true).run([255; 4], &lum),
            [64, 0, 191, 64]
        );

        // Texture only.
        f.texture_only = true;
        assert_eq!(
            TevProgram::new(&f, &m, false).run(primary, &tex),
            [255, 0, 128, 128]
        );
    }

    #[test]
    fn text_reads_alpha_sheets_as_white() {
        let m = state(Rgba::new(0, 0, 0, 0), Rgba::new(255, 128, 0, 255));
        let mut f = fixtures::layout().materials()[2].clone();
        f.tev_stages.clear();
        let glyph = [[0, 0, 0, 200], [0; 4], [0; 4]];
        let p = TevProgram::for_text(&f, &m, false, true);
        assert_eq!(p.run([255; 4], &glyph), [255, 128, 0, 200]);
        let unwhitened = TevProgram::for_text(&f, &m, false, false);
        assert_eq!(unwhitened.run([255; 4], &glyph), [0, 0, 0, 200]);
    }

    #[test]
    fn whiten_flips_colour_reads_of_tex0_only() {
        let s = TevStage {
            color: combiner([0, 0, 1], [0, 2, 1], mode::REPLACE),
            alpha: combiner([0, 0, 5], [0, 3, 2], mode::REPLACE),
            konst_color: 0,
            konst_alpha: 0,
            konst_high: 0,
        };
        let w = whiten_tex0(&s);
        assert_eq!(w.color.operands, [1, 2, 1]);
        assert_eq!(w.alpha.operands, [0, 2, 2]);
    }

    #[test]
    fn stops_after_six_stages() {
        let k = combiner([5, 0, 0], [0; 3], mode::REPLACE);
        let s = TevStage {
            color: k,
            alpha: k,
            konst_color: 0,
            konst_alpha: 0,
            konst_high: 0,
        };
        assert_eq!(TevProgram::from_stages(&[s; 7], &plain()).len(), 6);
        assert!(TevProgram::from_stages(&[], &plain()).is_empty());
    }
}
