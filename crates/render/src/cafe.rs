//! Wii U colour stages and endpoint interpolation.

use crate::raster::to_u8;
use lytkit_format::layout::CafeMaterial;
use lytkit_runtime::Material;

#[derive(Debug, Clone)]
pub(crate) struct Combiner {
    black: [u8; 4],
    white: [u8; 4],
    modes: [[u8; 4]; 2],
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
    pub(crate) fn new(file: &CafeMaterial, state: &Material) -> Self {
        Self {
            black: state.black.to_array(),
            white: state.white.to_array(),
            modes: core::array::from_fn(|i| file.stages.get(i).copied().unwrap_or_default()),
        }
    }
    pub(crate) fn run(&self, vertex: [u8; 4], textures: &[[u8; 4]]) -> [u8; 4] {
        let mut colors = textures.iter().map(|t| t.map(|v| f32::from(v) / 255.0));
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
#[cfg(test)]
mod tests {
    use super::*;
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
            black: [10, 50, 200, 0],
            white: [250, 10, 0, 255],
            modes: [[0; 4]; 2],
        };
        assert_eq!(c.run([255, 255, 255, 128], &[]), [250, 10, 0, 128]);
        assert_eq!(
            c.run([255, 255, 255, 128], &[[0, 255, 128, 128]]),
            [10, 10, 100, 64]
        );
    }
}
