//! Wii U colour stages and endpoint interpolation.

use crate::{Fragment, Gradient, Sampler, raster::to_u8};
use lytkit_format::layout::CafeMaterial;
use lytkit_format::{TextureFormat, Vec2};
use lytkit_runtime::Layout;
use lytkit_runtime::Material;

#[derive(Debug, Clone)]
pub(crate) struct Combiner {
    black: [u8; 4],
    white: [u8; 4],
    modes: [[u8; 4]; 2],
    displacement_maps: [bool; 3],
    projections: [Option<Projection>; 3],
    indirect: [[f32; 2]; 2],
}

fn combine(a: [f32; 4], b: [f32; 4], mode: [u8; 4]) -> [f32; 4] {
    core::array::from_fn(|i| {
        if i == 3 {
            return if mode[1] == 1 {
                a[i].min(b[i])
            } else {
                a[i].max(b[i])
            };
        }
        let (x, y) = (a[i], b[i]);
        let (p, q) = (x * a[3], y * b[3]);
        match mode[0] {
            1 => x * y,
            2 => p + q,
            3 => q * (1.0 - p) + p * (1.0 - q),
            5 => p - q,
            6 => (x / (1.0 - q)).min(1.0),
            7 => (1.0 - (1.0 - x) / y).max(0.0),
            8 if x < 0.5 => 2.0 * x * y,
            8 => 1.0 - 2.0 * (1.0 - x) * (1.0 - y),
            _ => x * (1.0 - b[3]) + q,
        }
    })
}

impl Combiner {
    pub(crate) fn new(
        file: &CafeMaterial,
        state: &Material,
        material: &lytkit_format::layout::Material,
        layout: &Layout,
    ) -> Self {
        let mut records = file.projections.iter();
        let projections = core::array::from_fn(|i| {
            let source = material.tex_coord_gens.get(i)?.source;
            if !matches!(source, 3 | 4) {
                return None;
            }
            let &(params, flags) = records.next()?;
            Some(Projection {
                params,
                relative: source == 4,
                center: Vec2::new(layout.size().x * 0.5, layout.size().y * 0.5),
                scale: Vec2::new(1.0, 1.0),
                screen: layout.size(),
                use_screen: flags & 0x0100_0000 != 0,
            })
        });
        let [rotation, sx, sy] = file.indirect.unwrap_or([0.0, 1.0, 1.0]);
        let (sin, cos) = lytkit_runtime::math::sin_cos(rotation);
        let indirect = [[cos * sx, -sin * sy], [sin * sx, cos * sy]];
        Self {
            indirect,
            displacement_maps: state
                .textures
                .map(|t| t.is_some_and(|index| layout.is_displacement_map(index))),
            projections,
            black: state.black.to_array(),
            white: state.white.to_array(),
            modes: core::array::from_fn(|i| file.stages.get(i).copied().unwrap_or_default()),
        }
    }
    pub(crate) fn run_f32(&self, vertex: [u8; 4], textures: &[[f32; 4]]) -> [u8; 4] {
        let mut colors = textures.iter().copied();
        let mut color = colors.next().unwrap_or([1.0; 4]);
        for (b, mode) in colors.zip(self.modes) {
            color = combine(color, b, mode);
        }
        core::array::from_fn(|i| {
            let black = f32::from(self.black[i]);
            let white = f32::from(self.white[i]);
            to_u8(f32::from(vertex[i]) * (black + color[i] * (white - black)) / 255.0)
        })
    }
}
#[derive(Debug, Clone, Copy)]
struct Projection {
    params: [f32; 4],
    relative: bool,
    center: Vec2,
    scale: Vec2,
    screen: Vec2,
    use_screen: bool,
}

impl Projection {
    fn uv(self, x: f32, y: f32, map: Vec2) -> ([f32; 2], Gradient) {
        let [px, py, sx, sy] = self.params;
        let size = if self.use_screen { self.screen } else { map };
        let du_dx = 1.0 / (sx * size.x * self.scale.x);
        let dv_dy = 1.0 / (sy * size.y * self.scale.y);
        (
            [
                0.5 + ((x - self.center.x) / self.scale.x - px) / (sx * size.x),
                0.5 + ((y - self.center.y) / self.scale.y + py) / (sy * size.y),
            ],
            Gradient {
                du_dx,
                dv_dy,
                ..Gradient::default()
            },
        )
    }
}

fn components([r, g, b, a]: [f32; 4], format: TextureFormat) -> [f32; 4] {
    match (format.to_u32() >> 8) as u8 {
        2 | 3 | 17 => [r, a, 0.0, 1.0],
        5 | 6 | 12 | 25 => [r, g, 0.0, b],
        _ => [r, g, b, a],
    }
}

impl Combiner {
    pub(crate) fn set_centers(&mut self, screen: Vec2, pane: Vec2, scale: Vec2) {
        for p in self.projections.iter_mut().flatten() {
            p.center = if p.relative { pane } else { screen };
            p.scale = scale;
        }
    }

    pub(crate) fn uses_projection(&self) -> bool {
        self.projections[0].is_some()
    }

    pub(crate) fn solid(&self, samplers: &[Sampler]) -> bool {
        match samplers {
            [] => true,
            [map] => {
                !self.uses_projection()
                    && !self.displacement_maps[0]
                    && map.matrix.is_none()
                    && map.image.as_ref().is_some_and(|img| img.is_white())
            }
            _ => false,
        }
    }

    pub(crate) fn shade(&self, frag: &Fragment, samplers: &[Sampler]) -> [u8; 4] {
        let count = samplers.len().min(3);
        let sample = |i: usize, shift| {
            let sampler = &samplers[i];
            let (uv, gradient) = if let (Some(p), Some(img)) = (self.projections[i], &sampler.image)
            {
                p.uv(
                    frag.x as f32 + 0.5,
                    frag.y as f32 + 0.5,
                    Vec2::new(img.width() as f32, img.height() as f32),
                )
            } else {
                let set = sampler.uv_set.min(2);
                (frag.uv[set], frag.gradients[set])
            };
            let rgba = sampler.sample_shifted_f32(uv, gradient, shift);
            if self.displacement_maps[i]
                && let Some(image) = &sampler.image
            {
                return components(rgba, image.format());
            }
            rgba
        };
        if count == 1 {
            return self.run_f32(frag.color, &[sample(0, [0.; 2])]);
        }
        let indirect = (0..count.saturating_sub(1)).find(|&i| matches!(self.modes[i][0], 9..=11));
        let mut tex = [[0.0; 4]; 3];
        for (i, t) in tex[..count].iter_mut().enumerate() {
            // The shifted samples below replace these maps.
            if indirect.is_some_and(|stage| i == stage || (i < stage && self.modes[stage][0] == 11))
            {
                continue;
            }
            *t = sample(i, [0.; 2]);
        }
        let Some(stage) = indirect else {
            return self.run_f32(frag.color, &tex[..count]);
        };
        let vector = |i: usize| {
            let [r, g, _, a] = tex[i];
            [2.0 * r - 1.0, 2.0 * g - 1.0, 0.0, a]
        };
        let mode = self.modes[stage][0];
        let mut d = vector(stage + 1);
        let both = mode == 10 && stage == 0 && count == 3;
        if both {
            let other = vector(2);
            let alpha = d[3] * other[3];
            d = combine(d, other, self.modes[1]);
            d[3] = alpha;
        }
        let shift = self.indirect.map(|row| row[0] * d[0] + row[1] * d[1]);
        let start = if mode == 11 { 0 } else { stage };
        for (i, t) in tex.iter_mut().enumerate().take(stage + 1).skip(start) {
            *t = sample(i, shift);
            t[3] = t[3].min(d[3]);
        }
        if both || count == 2 {
            return self.run_f32(frag.color, &tex[..1]);
        }
        if stage == 0 {
            let mut rest = self.clone();
            rest.modes[0] = self.modes[1];
            rest.run_f32(frag.color, &[tex[0], tex[2]])
        } else {
            self.run_f32(frag.color, &tex[..2])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indirect_samples_change_the_source_column() {
        use crate::TextureImage;
        use alloc::sync::Arc;
        use lytkit_format::layout::{Filter, Wrap};
        use lytkit_texture::{Image, encode};
        let sampler = |pixels: [[u8; 4]; 2]| {
            let image = Image {
                width: 2,
                height: 1,
                pixels: pixels.concat(),
            };
            let bytes = encode(&image, TextureFormat::Rgba8).unwrap();
            let image = TextureImage::from_data(&bytes, 2, 1, TextureFormat::Rgba8).unwrap();
            Sampler {
                image: Some(Arc::new(image)),
                wrap: [Wrap::Clamp; 2],
                min_filter: Filter::Near,
                mag_filter: Filter::Near,
                uv_set: 0,
                matrix: None,
            }
        };
        let frag = Fragment {
            x: 0,
            y: 0,
            color: [255; 4],
            uv: [[0.25, 0.5]; 3],
            gradients: [Gradient::default(); 3],
        };
        let base = sampler([[0, 20, 50, 255], [200, 100, 60, 255]]);
        let offset = sampler([[255, 128, 0, 255]; 2]);
        let mut c = Combiner {
            indirect: [[0.5, 0.], [0., 0.]],
            projections: [None; 3],
            displacement_maps: [false; 3],
            black: [0; 4],
            white: [255; 4],
            modes: [[9, 1, 0, 0], [1, 1, 0, 0]],
        };
        assert_eq!(
            c.shade(&frag, &[base.clone(), offset.clone()]),
            [200, 100, 60, 255]
        );
        c.modes[0][0] = 10;
        assert_eq!(
            c.shade(&frag, &[base.clone(), offset.clone(), offset.clone()]),
            [200, 100, 60, 255]
        );
        c.modes = [[1, 1, 0, 0], [11, 1, 0, 0]];
        assert_eq!(
            c.shade(&frag, &[base.clone(), base, offset]),
            [157, 39, 14, 255]
        );
    }
    #[test]
    fn projection_and_displacement() {
        let p = Projection {
            params: [10., -20., 2., 1.],
            screen: Vec2::new(640., 480.),
            center: Vec2::new(100., 50.),
            scale: Vec2::new(1., 1.),
            relative: true,
            use_screen: false,
        };
        let (uv, g) = p.uv(142., 54., Vec2::new(64., 64.));
        assert_eq!(uv, [0.75, 0.25]);
        assert_eq!(g.du_dx, 1. / 128.);
        assert_eq!(g.dv_dy, 1. / 64.);
        let scaled = Projection {
            center: Vec2::new(150., 75.),
            scale: Vec2::new(1.5, 1.5),
            ..p
        };
        let (uv_scaled, g_scaled) = scaled.uv(213., 81., Vec2::new(64., 64.));
        assert_eq!(uv_scaled, [0.75, 0.25]);
        assert!((g_scaled.du_dx - 1. / 192.).abs() < 1e-6);
        assert!((g_scaled.dv_dy - 1. / 96.).abs() < 1e-6);
        assert_eq!(
            components([0., 0., 0., 1.], TextureFormat::Other(17 << 8)),
            [0., 1., 0., 1.]
        );
    }
    #[test]
    fn rgb_and_alpha() {
        let a = [0.25, 0.75, 0.5, 0.75];
        let b = [0.5, 0.25, 0.125, 0.5];
        for (mode, expected) in [
            0.375,
            0.125,
            0.4375,
            0.34375,
            0.375,
            -0.0625,
            1.0 / 3.0,
            0.0,
            0.25,
        ]
        .into_iter()
        .enumerate()
        {
            let out = combine(a, b, [mode as u8, 1, 0, 0]);
            assert!((out[0] - expected).abs() < 0.00001);
            assert_eq!(out[3], 0.5);
        }
        assert_eq!(combine(a, b, [8, 0, 0, 0])[1], 0.625);
        assert_eq!(combine(a, b, [0; 4])[3], 0.75);
    }
    #[test]
    fn vertex_and_endpoints() {
        let c = Combiner {
            indirect: [[0.; 2]; 2],
            projections: [None; 3],
            displacement_maps: [false; 3],
            black: [10, 50, 200, 0],
            white: [250, 10, 0, 255],
            modes: [[0; 4]; 2],
        };
        assert_eq!(c.run_f32([255, 255, 255, 128], &[]), [250, 10, 0, 128]);
        assert_eq!(
            c.run_f32([255, 255, 255, 128], &[[0., 1., 128. / 255., 128. / 255.]]),
            [10, 10, 100, 64]
        );
    }
}
